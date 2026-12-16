use std::{
    collections::{BTreeMap, HashSet},
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::Duration,
};

use anyhow::{Context, Result, bail};
use audio_engine::{
    DonorStreams, OFFSET_QA_FILE,
    assembly::FINAL_MKV_FILE,
    safe_cut::{SAFE_CUT_EDL_FILE, SAFE_CUT_QA_FILE, refine_edl_file},
};
use clap::{Args, Subcommand};
use core_types::{Edl, JobStatus, Manifest, StageQa};
use fetcher::{
    CacheLease, DonorCatalog, DonorDownloadOptions, DonorDownloader, DonorProvider, DonorRelease,
    DownloadProgress, EpisodeRegistry, MediaCacheError, MediaCacheManager, OnePaceArchive,
    OnePaceProvider, TorrentDownloader,
};
use pipeline::{
    BatchRequest, EpisodeSelection, FinalVerdict, MANIFEST_CHECKPOINT_KEY, ManifestCheckpoint,
    PipelineManager, QueueState, QueuedJob, RunScope, Stage, StageError, StageOutcome,
    StageProgress, StageRunner,
};
use qa_auditor::audit::{AuditOptions, QA_REEL_FILE, REPORT_FILE};
use serde::Deserialize;
use storage::Repository;
use tokio::sync::OnceCell;
use tracing::Instrument;
use url::Url;

use super::{
    BuildAudioArgs, CalibrateArgs, IngestArgs, JobArgs, MatchArgs, audio_options, build_audio,
    calibrate, ingest_report, init_logging, lock_manifest, match_episode, parse_job_id,
    read_optional_json, write_manifest,
};

const DEFAULT_CATALOG_URL: &str =
    "https://raw.githubusercontent.com/jasanpreetn9/onepace-metadata/main/data/arcs.json";

#[derive(Args)]
pub(super) struct RunJobArgs {
    #[arg(long, global = true, default_value = "onepace.db")]
    database: PathBuf,
    #[arg(long, global = true, value_parser = parse_job_id, conflicts_with = "batch_id")]
    job_id: Option<String>,
    #[arg(long, global = true)]
    batch_id: Option<String>,
    /// Local media map keyed by catalog episode ID. Paths are relative to this file.
    #[arg(long, global = true)]
    sources: Option<PathBuf>,
    /// Shared media cache directory used when downloading sources.
    #[arg(long, global = true)]
    cache_dir: Option<PathBuf>,
    /// HTTP(S) URL or local JSON path for the donor release catalog.
    #[arg(long, global = true)]
    donor_catalog: Option<String>,
    /// Russian donor audio stream index to use across the selected job's donors.
    #[arg(long, requires = "job_id")]
    donor_ru_stream: Option<u32>,
    #[arg(long, global = true, default_value_t = 1, value_parser = clap::value_parser!(u8).range(1..=2))]
    cpu_limit: u8,
    #[arg(long, global = true, default_value_t = 600, value_parser = clap::value_parser!(u64).range(1..))]
    watchdog_secs: u64,
    #[command(subcommand)]
    action: Option<Action>,
}

#[derive(Subcommand)]
enum Action {
    /// Enqueue catalog episodes, or all episodes in a catalog arc, for a studio.
    Enqueue {
        #[arg(long, required_unless_present = "arc", conflicts_with = "arc")]
        episode: Vec<String>,
        #[arg(long)]
        arc: Option<String>,
        #[arg(long)]
        studio: String,
        #[arg(long, default_value_t = 0)]
        priority: i64,
    },
    /// List queue state, optionally filtered by job or batch ID.
    Status,
    /// Pause the selected job at its next stage boundary.
    Pause,
    /// Return the selected job to the queue.
    Resume,
    /// Cancel the selected job, interrupting any active stage.
    Cancel,
    /// Change the selected job's priority. Higher values run first.
    Reprioritize { priority: i64 },
}

pub(super) async fn run(args: RunJobArgs) -> Result<()> {
    init_logging(args.job_id.as_deref().unwrap_or("pipeline"))?;
    let manager = PipelineManager::open(
        &args.database,
        Path::new("jobs"),
        usize::from(args.cpu_limit),
    )
    .await?;
    let scope = match (&args.job_id, &args.batch_id) {
        (Some(id), _) => RunScope::Job(id.clone()),
        (_, Some(id)) => RunScope::Batch(id.clone()),
        _ => RunScope::All,
    };
    let job_id = || {
        args.job_id
            .as_deref()
            .context("provide --job-id for this operation")
    };
    match args.action {
        Some(Action::Enqueue {
            episode,
            arc,
            studio,
            priority,
        }) => {
            let episodes = arc.map_or(EpisodeSelection::Episodes(episode), EpisodeSelection::Arc);
            let batch = manager
                .enqueue(BatchRequest {
                    episodes,
                    studio,
                    priority,
                })
                .await?;
            println!("{}", serde_json::to_string_pretty(&batch)?);
        }
        Some(Action::Status) => println!(
            "{}",
            serde_json::to_string_pretty(&manager.jobs(&scope).await?)?
        ),
        Some(Action::Pause) => manager.pause(job_id()?).await?,
        Some(Action::Resume) => manager.resume(job_id()?).await?,
        Some(Action::Cancel) => manager.cancel(job_id()?).await?,
        Some(Action::Reprioritize { priority }) => {
            manager.reprioritize(job_id()?, priority).await?
        }
        None => {
            let selected = manager.jobs(&scope).await?;
            if args.job_id.is_some() && selected.is_empty() {
                bail!("job is missing from the pipeline queue; enqueue its catalog episode first");
            }
            let mut ran: HashSet<_> = selected
                .into_iter()
                .filter(|job| job.event.queue_state == QueueState::Queued)
                .map(|job| job.event.job_id)
                .collect();
            let repository = Repository::open(&args.database).await?;
            let fetcher = FetcherConfig::from_env(args.cache_dir, args.donor_catalog);
            let mut runner = LocalRunner::new(
                repository,
                read_sources(args.sources.as_deref())?,
                fetcher,
                args.watchdog_secs,
            );
            runner.donor_ru_stream = args.donor_ru_stream;
            let runner = Arc::new(runner);
            let mut progress = manager.subscribe();
            let mut log = |event: pipeline::ProgressEvent| {
                if event.status == JobStatus::Running {
                    ran.insert(event.job_id.clone());
                }
                tracing::info!(job_id = %event.job_id, stage = event.stage.name(), progress_pct = event.progress_pct,
                    status = ?event.status, queue_state = ?event.queue_state, "Pipeline progress");
            };
            let worker = manager.run(scope.clone(), runner.clone());
            tokio::pin!(worker);
            loop {
                tokio::select! {
                    result = &mut worker => { result?; break; }
                    event = progress.recv() => match event {
                        Ok(event) => log(event),
                        Err(tokio::sync::broadcast::error::RecvError::Lagged(skipped)) => tracing::warn!(skipped, "Skipped pipeline progress events"),
                        Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
                    }
                }
            }
            while let Ok(event) = progress.try_recv() {
                log(event);
            }
            let remaining = manager.jobs(&scope).await?;
            runner.retain_active_leases(&remaining);
            let failed: Vec<_> = remaining
                .into_iter()
                .filter(|job| {
                    job.event.status == JobStatus::Failed
                        && job.event.queue_state == QueueState::Finished
                        && ran.contains(&job.event.job_id)
                })
                .map(|job| job.event.job_id)
                .collect();
            if !failed.is_empty() {
                bail!("pipeline jobs failed: {}", failed.join(", "));
            }
        }
    }
    Ok(())
}

#[derive(Clone, Deserialize)]
pub(super) struct LocalSources {
    pub one_pace: PathBuf,
    pub donor: PathBuf,
    #[serde(default)]
    pub donors: Vec<PathBuf>,
    pub studio: Option<String>,
    pub reference_audio_stream: Option<u32>,
    pub donor_ru_stream: Option<u32>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum JobSourcesFile {
    Direct(LocalSources),
    ByEpisode(BTreeMap<String, LocalSources>),
}

fn read_sources(path: Option<&Path>) -> Result<BTreeMap<String, LocalSources>> {
    let Some(path) = path else {
        return Ok(BTreeMap::new());
    };
    let base = std::path::absolute(path)?
        .parent()
        .context("source map must be a file")?
        .to_owned();
    let mut sources: BTreeMap<String, LocalSources> =
        read_optional_json(path)?.with_context(|| format!("could not find {}", path.display()))?;
    for source in sources.values_mut() {
        source.one_pace = base.join(&source.one_pace);
        source.donor = base.join(&source.donor);
    }
    Ok(sources)
}

fn read_job_dir_sources(job_dir: &Path, episode_id: &str) -> Result<Option<LocalSources>> {
    let path = job_dir.join("sources.json");
    let Some(parsed): Option<JobSourcesFile> = read_optional_json(&path)? else {
        return Ok(None);
    };
    let source = match parsed {
        JobSourcesFile::Direct(source) => Some(source),
        JobSourcesFile::ByEpisode(mut map) => map.remove(episode_id),
    };
    Ok(source.map(|mut source| {
        source.one_pace = job_dir.join(source.one_pace);
        source.donor = job_dir.join(source.donor);
        source.donors = source
            .donors
            .into_iter()
            .map(|p| job_dir.join(p))
            .collect();
        source
    }))
}

#[derive(Clone)]
pub(super) struct FetcherConfig {
    cache_dir: PathBuf,
    catalog_url: Option<String>,
    episodes_override_path: PathBuf,
    archive_url: Option<String>,
    donor_catalog: Option<String>,
}

impl FetcherConfig {
    pub(super) fn from_env(cache_dir: Option<PathBuf>, donor_catalog: Option<String>) -> Self {
        Self {
            cache_dir: cache_dir
                .or_else(|| std::env::var_os("ONEPACE_CACHE_DIR").map(PathBuf::from))
                .unwrap_or_else(|| PathBuf::from("cache")),
            catalog_url: std::env::var("ONEPACE_CATALOG_URL").ok(),
            episodes_override_path: std::env::var_os("ONEPACE_EPISODES_OVERRIDE")
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from("episodes_override.json")),
            archive_url: std::env::var("ONEPACE_ARCHIVE_URL").ok(),
            donor_catalog: donor_catalog
                .or_else(|| std::env::var("ONEPACE_DONOR_CATALOG_URL").ok()),
        }
    }
}

struct JobLeases {
    _job_sources: Option<CacheLease>,
    _donors: Vec<CacheLease>,
}

pub(super) struct LocalRunner {
    repository: Repository,
    sources: BTreeMap<String, LocalSources>,
    fetcher: FetcherConfig,
    cache: OnceCell<MediaCacheManager>,
    leases: Mutex<BTreeMap<String, JobLeases>>,
    watchdog_secs: u64,
    pub donor_ru_stream: Option<u32>,
    pub reference_audio_stream: Option<u32>,
    data_root: PathBuf,
    settings: core_types::AppSettings,
}

impl StageRunner for LocalRunner {
    fn interruptible(&self, stage: Stage) -> bool {
        // Calibration launches blocking FFT work that outlives a dropped future.
        stage != Stage::Calibrate
    }

    async fn run_stage(
        &self,
        job: QueuedJob,
        progress: StageProgress,
    ) -> Result<StageOutcome, StageError> {
        let job_id = job.event.job_id.clone();
        let stage = job.event.stage;
        let span =
            tracing::info_span!("job", job_id = %job_id, stage = stage.name());
        let result = async move {
            let outcome = self.process(&job, &progress).await?;
            progress.report(100.0);
            Ok(outcome)
        }
        .instrument(span)
        .await;
        if matches!(&result, Ok(StageOutcome::Finish(_, _)) | Err(_)) {
            self.release_leases(&job_id);
            if stage == Stage::Audit || result.is_err() {
                audio_engine::media::clear_episode_caches();
            }
        }
        result
    }
}

impl LocalRunner {
    pub(super) fn new(
        repository: Repository,
        sources: BTreeMap<String, LocalSources>,
        fetcher: FetcherConfig,
        watchdog_secs: u64,
    ) -> Self {
        Self {
            repository,
            sources,
            fetcher,
            cache: OnceCell::new(),
            leases: Mutex::new(BTreeMap::new()),
            watchdog_secs,
            donor_ru_stream: None,
            reference_audio_stream: None,
            data_root: PathBuf::from("."),
            settings: core_types::AppSettings::default(),
        }
    }

    pub(super) fn with_settings(
        mut self,
        data_root: PathBuf,
        settings: core_types::AppSettings,
    ) -> Self {
        self.data_root = data_root;
        self.settings = settings.normalized();
        self
    }

    fn release_leases(&self, job_id: &str) {
        if let Ok(mut leases) = self.leases.lock() {
            leases.remove(job_id);
        }
    }

    fn retain_active_leases(&self, jobs: &[QueuedJob]) {
        let active: HashSet<&str> = jobs
            .iter()
            .filter(|job| {
                !matches!(
                    job.event.queue_state,
                    QueueState::Finished | QueueState::Cancelled
                )
            })
            .map(|job| job.event.job_id.as_str())
            .collect();
        if let Ok(mut leases) = self.leases.lock() {
            leases.retain(|job_id, _| active.contains(job_id.as_str()));
        }
    }

    async fn cache(&self) -> Result<&MediaCacheManager> {
        self.cache
            .get_or_try_init(|| async {
                MediaCacheManager::open(&self.fetcher.cache_dir, self.repository.clone())
                    .await
                    .map_err(anyhow::Error::from)
            })
            .await
    }

    fn local_source(&self, episode_id: &str, directory: &Path) -> Result<Option<LocalSources>> {
        if let Some(source) = read_job_dir_sources(directory, episode_id)? {
            return Ok(Some(source));
        }
        Ok(self.sources.get(episode_id).cloned())
    }

    async fn ensure_cached_leases(
        &self,
        item: &QueuedJob,
        manifest: Option<&Manifest>,
    ) -> Result<()> {
        if self
            .leases
            .lock()
            .is_ok_and(|leases| leases.contains_key(&item.event.job_id))
        {
            return Ok(());
        }
        let Some(episodes) = manifest
            .and_then(|manifest| manifest.metadata.get("leased_donor_episodes"))
            .and_then(|value| serde_json::from_value::<Vec<u32>>(value.clone()).ok())
            .filter(|episodes| !episodes.is_empty())
        else {
            return Ok(());
        };
        let cache = self.cache().await?;
        let job_sources = cache.job_sources(&item.event.job_id).await?;
        let mut donors = Vec::with_capacity(episodes.len());
        for episode_number in episodes {
            let lease = cache
                .acquire_donor(episode_number, &item.studio, |missing| async move {
                    Err(MediaCacheError::InvalidMedia(missing))
                })
                .await?;
            donors.push(lease);
        }
        if let Ok(mut leases) = self.leases.lock() {
            leases.entry(item.event.job_id.clone()).or_insert(JobLeases {
                _job_sources: Some(job_sources),
                _donors: donors,
            });
        }
        Ok(())
    }

    async fn resolve_episode_numbers(&self, episode_id: &str) -> Result<Vec<u32>> {
        let registry = if self.fetcher.catalog_url.is_none()
            && self.fetcher.episodes_override_path == Path::new("episodes_override.json")
        {
            EpisodeRegistry::new(self.repository.clone())?
        } else {
            EpisodeRegistry::with_source(
                self.repository.clone(),
                self.fetcher
                    .catalog_url
                    .as_deref()
                    .unwrap_or(DEFAULT_CATALOG_URL),
                &self.fetcher.episodes_override_path,
            )?
        };
        let mut ranges = registry.get(episode_id).await?.unwrap_or_default();
        if ranges.is_empty() {
            ranges = registry.refresh(episode_id).await?.unwrap_or_default();
        }
        let mut numbers = Vec::new();
        for range in ranges {
            for number in range.start..=range.end {
                let number = u32::try_from(number).with_context(|| {
                    format!("invalid original episode number {number} for {episode_id}")
                })?;
                numbers.push(number);
            }
        }
        if numbers.is_empty() {
            bail!("no original episode mapping found for catalog episode {episode_id}");
        }
        Ok(numbers)
    }

    async fn donor_releases(
        &self,
        directory: &Path,
        episode_number: u32,
        studio: &str,
    ) -> Result<Vec<DonorRelease>> {
        if let Some(configured) = self.fetcher.donor_catalog.as_deref() {
            if let Ok(url) = Url::parse(configured)
                && matches!(url.scheme(), "http" | "https")
            {
                let catalog = DonorCatalog::new(url)?;
                return Ok(catalog.releases(episode_number, Some(studio)).await?);
            }
            return read_local_donor_catalog(Path::new(configured), episode_number, studio);
        }
        for candidate in [
            directory.join("donor_catalog.json"),
            PathBuf::from("donor_catalog.json"),
        ] {
            if candidate.is_file() {
                return read_local_donor_catalog(&candidate, episode_number, studio);
            }
        }
        bail!(
            "donor catalog is not configured; pass --donor-catalog, set ONEPACE_DONOR_CATALOG_URL, or provide sources.json"
        )
    }

    async fn download_via_fetcher(
        &self,
        item: &QueuedJob,
        directory: &Path,
        manifest_path: &Path,
        mut manifest: Manifest,
        progress: &StageProgress,
    ) -> Result<()> {
        let cache = self.cache().await?;
        let job_sources = cache.job_sources(&item.event.job_id).await?;
        let episode_numbers = self.resolve_episode_numbers(&item.episode_id).await?;
        let total_steps = 1 + episode_numbers.len();

        fs::create_dir_all(directory)?;
        progress.report(0.0);
        write_download_checkpoint(directory, manifest_path, &mut manifest, item, 0.0)?;

        let one_pace_path = job_sources.path().join("one_pace.mkv");
        if !nonempty_regular_file(&one_pace_path) {
            let archive = match self.fetcher.archive_url.as_deref() {
                Some(url) => OnePaceArchive::with_source(url)?,
                None => OnePaceArchive::new()?,
            };
            let releases = archive.releases(&item.episode_id).await?;
            let downloader = TorrentDownloader::new(Duration::from_secs(self.watchdog_secs));
            let mut last_saved = Some(0.0);
            downloader
                .download_preferred(&releases, &one_pace_path, |_release, dl| {
                    report_step_progress(
                        0,
                        total_steps,
                        dl,
                        progress,
                        directory,
                        manifest_path,
                        &mut manifest,
                        item,
                        &mut last_saved,
                    );
                })
                .await
                .with_context(|| {
                    format!("failed to download One Pace release for {}", item.episode_id)
                })?;
        }

        let after_one_pace = 100.0 / total_steps as f64;
        progress.report(after_one_pace);
        write_download_checkpoint(
            directory,
            manifest_path,
            &mut manifest,
            item,
            after_one_pace,
        )?;

        let defaults = DonorDownloadOptions::default();
        let donor_downloader = DonorDownloader::new(DonorDownloadOptions {
            stall_timeout_secs: defaults.stall_timeout_secs.min(self.watchdog_secs),
            remux_stall_timeout_secs: defaults.remux_stall_timeout_secs.min(self.watchdog_secs),
            ..defaults
        });

        let mut donor_leases = Vec::with_capacity(episode_numbers.len());
        for (index, &episode_number) in episode_numbers.iter().enumerate() {
            let step = 1 + index;
            let candidates = self
                .donor_releases(directory, episode_number, &item.studio)
                .await?;
            if candidates.is_empty() {
                bail!(
                    "no donor release found for episode {episode_number} and studio {}",
                    item.studio
                );
            }
            let mut last_saved = Some((step as f64 / total_steps as f64) * 100.0);
            let mut acquired = None;
            let mut last_error = None;
            for candidate in &candidates {
                match cache
                    .download_donor(&donor_downloader, candidate, |dl| {
                        report_step_progress(
                            step,
                            total_steps,
                            dl,
                            progress,
                            directory,
                            manifest_path,
                            &mut manifest,
                            item,
                            &mut last_saved,
                        );
                    })
                    .await
                {
                    Ok(lease) => {
                        acquired = Some(lease);
                        break;
                    }
                    Err(error) => last_error = Some(error),
                }
            }
            let lease = match acquired {
                Some(lease) => lease,
                None => {
                    return Err(last_error.expect("candidates is nonempty")).with_context(|| {
                        format!(
                            "failed to download donor episode {episode_number} for {}",
                            item.studio
                        )
                    });
                }
            };
            donor_leases.push(lease);
            let completed_pct = ((step + 1) as f64 / total_steps as f64) * 100.0;
            progress.report(completed_pct);
            write_download_checkpoint(
                directory,
                manifest_path,
                &mut manifest,
                item,
                completed_pct,
            )?;
        }

        let donor_paths: Vec<PathBuf> = donor_leases
            .iter()
            .map(|lease| lease.path().to_path_buf())
            .collect();
        manifest
            .source_paths
            .insert("one_pace".into(), one_pace_path);
        manifest
            .source_paths
            .insert("donor".into(), donor_paths[0].clone());
        manifest
            .metadata
            .insert("donors".into(), serde_json::to_value(&donor_paths)?);
        manifest.metadata.insert(
            "leased_donor_episodes".into(),
            serde_json::to_value(&episode_numbers)?,
        );
        write_download_checkpoint(directory, manifest_path, &mut manifest, item, 100.0)?;

        if let Ok(mut leases) = self.leases.lock() {
            leases.insert(
                item.event.job_id.clone(),
                JobLeases {
                    _job_sources: Some(job_sources),
                    _donors: donor_leases,
                },
            );
        }
        Ok(())
    }

    async fn process(&self, item: &QueuedJob, progress: &StageProgress) -> Result<StageOutcome> {
        let job = JobArgs {
            job_id: item.event.job_id.clone(),
        };
        let path = &item.manifest_path;
        let directory = path.parent().context("job manifest needs a directory")?;
        let edl = directory.join(matcher::matching::EDL_FILE);
        let manifest: Option<Manifest> = read_optional_json(path)?;
        let source = self.local_source(&item.episode_id, directory)?;
        if let Some(studio) = source.as_ref().and_then(|source| source.studio.as_deref())
            && !studio.eq_ignore_ascii_case(&item.studio)
        {
            bail!(
                "configured donor studio {studio} does not match requested studio {}",
                item.studio
            );
        }
        let stream = |name| {
            manifest
                .as_ref()?
                .metadata
                .get(name)?
                .as_u64()
                .and_then(|index| u32::try_from(index).ok())
        };
        let reference_audio_stream = self
            .reference_audio_stream
            .or_else(|| source.as_ref().and_then(|source| source.reference_audio_stream))
            .or_else(|| stream("reference_audio_stream"));
        let donor_ru_stream = self
            .donor_ru_stream
            .or_else(|| source.as_ref().and_then(|source| source.donor_ru_stream))
            .or_else(|| stream("donor_ru_stream"));
        let watchdog_secs = self.watchdog_secs;

        if item.event.stage != Stage::Download {
            self.ensure_cached_leases(item, manifest.as_ref()).await?;
        }

        let issues = match item.event.stage {
            Stage::Download => {
                let now = chrono::Utc::now();
                let mut current = manifest.unwrap_or_else(|| Manifest {
                    job_id: job.job_id.clone(),
                    metadata: BTreeMap::new(),
                    source_paths: BTreeMap::new(),
                    artifacts: BTreeMap::new(),
                    stage: "download".into(),
                    status: JobStatus::Running,
                    created_at: now,
                    updated_at: now,
                });
                if current.job_id != job.job_id {
                    bail!("job ID in {} does not match {}", path.display(), job.job_id);
                }

                if let Some(source) = &source {
                    let mut check_paths: Vec<&PathBuf> = vec![&source.one_pace, &source.donor];
                    for extra in &source.donors {
                        check_paths.push(extra);
                    }
                    for media_path in check_paths {
                        if !fs::metadata(media_path)
                            .with_context(|| format!("could not read {}", media_path.display()))?
                            .is_file()
                        {
                            bail!("expected a media file at {}", media_path.display());
                        }
                    }
                    fs::create_dir_all(directory)?;
                    current
                        .source_paths
                        .insert("one_pace".into(), source.one_pace.clone());
                    let primary_donor = source
                        .donors
                        .first()
                        .unwrap_or(&source.donor)
                        .clone();
                    current
                        .source_paths
                        .insert("donor".into(), primary_donor);
                    if !source.donors.is_empty() {
                        current
                            .metadata
                            .insert("donors".into(), serde_json::to_value(&source.donors)?);
                    } else {
                        current.metadata.remove("donors");
                    }
                    current.metadata.remove(pipeline::SELF_HEAL_METADATA_KEY);
                    current.metadata.remove("leased_donor_episodes");
                    if let Some(index) = reference_audio_stream {
                        current
                            .metadata
                            .insert("reference_audio_stream".into(), index.into());
                    }
                    if let Some(index) = donor_ru_stream {
                        current
                            .metadata
                            .insert("donor_ru_stream".into(), index.into());
                    }
                    progress.report(100.0);
                    write_download_checkpoint(directory, path, &mut current, item, 100.0)?;
                } else {
                    if let Some(index) = reference_audio_stream {
                        current
                            .metadata
                            .insert("reference_audio_stream".into(), index.into());
                    }
                    if let Some(index) = donor_ru_stream {
                        current
                            .metadata
                            .insert("donor_ru_stream".into(), index.into());
                    }
                    self.download_via_fetcher(item, directory, path, current, progress)
                        .await?;
                }
                Vec::new()
            }
            Stage::Ingest => {
                let manifest = manifest
                    .as_ref()
                    .context("download stage did not write a manifest")?;
                let one_pace = manifest
                    .source_paths
                    .get("one_pace")
                    .context("missing One Pace media")?
                    .clone();
                let donor = manifest
                    .source_paths
                    .get("donor")
                    .context("missing donor media")?
                    .clone();
                let report = ingest_report(IngestArgs {
                    job,
                    one_pace,
                    donor,
                    reference_audio_stream,
                    donor_ru_stream,
                    watchdog_secs,
                })
                .await?;
                if report.status == JobStatus::Failed {
                    return Ok(StageOutcome::Finish(FinalVerdict::Failed, report.qa.issues));
                }
                if report.status == JobStatus::WaitUserTrack {
                    return Ok(StageOutcome::WaitUserTrack(report.qa.issues));
                }
                if source.is_some() {
                    let _lock = lock_manifest(directory)?;
                    let mut written: Manifest =
                        read_optional_json(path)?.context("missing ingest manifest")?;
                    if let Some(index) = reference_audio_stream {
                        written
                            .metadata
                            .insert("reference_audio_stream".into(), index.into());
                    }
                    write_manifest(path, &written)?;
                }
                report.qa.issues
            }
            Stage::Match => {
                let donors = manifest
                    .as_ref()
                    .and_then(|manifest| manifest.metadata.get("donors"))
                    .and_then(|value| serde_json::from_value::<Vec<PathBuf>>(value.clone()).ok())
                    .unwrap_or_default();
                let preferred_studio = manifest
                    .as_ref()
                    .and_then(|item| item.metadata.get("studio"))
                    .and_then(|value| value.as_str())
                    .map(str::to_string);
                match_episode(MatchArgs {
                    job: job.clone(),
                    one_pace: None,
                    donors: donors.clone(),
                    min_segment_frames: 45,
                })
                .await?;
                if let Some(extra_donors) = maybe_neighbor_donors(
                    directory,
                    &edl,
                    &donors,
                    preferred_studio.as_deref(),
                )? {
                    let _lock = lock_manifest(directory)?;
                    if let Some(mut written) = read_optional_json::<Manifest>(path)? {
                        written
                            .metadata
                            .insert("donors".into(), serde_json::to_value(&extra_donors)?);
                        write_manifest(path, &written)?;
                    }
                    drop(_lock);
                    match_episode(MatchArgs {
                        job,
                        one_pace: None,
                        donors: extra_donors,
                        min_segment_frames: 45,
                    })
                    .await?;
                }
                let ducking = self.settings.default_ducking_db;
                if (ducking - core_types::DEFAULT_DUCKING_DB).abs() > 1e-4
                    && let Some(mut parsed_edl) = read_optional_json::<Edl>(&edl)?
                {
                    for segment in &mut parsed_edl.segments {
                        segment.ducking_db = ducking;
                    }
                    write_manifest(&edl, &parsed_edl)?;
                }
                let qa: StageQa =
                    read_optional_json(&directory.join(matcher::matching::MATCHER_QA_FILE))?
                        .context("missing matcher QA")?;
                if qa.verdict == core_types::QaVerdict::Fail {
                    return Ok(StageOutcome::Finish(FinalVerdict::Failed, qa.issues));
                }
                qa.issues
            }
            Stage::Calibrate => {
                calibrate(CalibrateArgs {
                    job,
                    one_pace: None,
                    edl: Some(edl),
                    reference_audio_stream,
                    donor_jp_stream: None,
                    donor_ru_stream,
                    watchdog_secs,
                })
                .await?;
                let qa: audio_engine::CalibrationReport =
                    read_optional_json(&directory.join(OFFSET_QA_FILE))?
                        .context("missing calibration report")?;
                qa.qa.issues
            }
            Stage::BuildAudio => {
                let manifest = manifest.as_ref().context("missing job manifest")?;
                let reference = manifest
                    .source_paths
                    .get("one_pace")
                    .context("missing One Pace media")?;
                let timeline: Edl = read_optional_json(&edl)?.context("missing matcher EDL")?;
                let ingest = read_optional_json(&directory.join(matcher::INGEST_QA_FILE))?;
                let options = audio_options(
                    &timeline,
                    reference,
                    ingest.as_ref(),
                    reference_audio_stream,
                    DonorStreams {
                        japanese: None,
                        russian: donor_ru_stream,
                    },
                    watchdog_secs,
                );
                refine_edl_file(&edl, reference, directory, &options).await?;
                build_audio(BuildAudioArgs {
                    job,
                    one_pace: None,
                    edl: Some(directory.join(SAFE_CUT_EDL_FILE)),
                    offset_qa: None,
                    reference_audio_stream,
                    donor_ru_stream,
                    watchdog_secs,
                })
                .await?;
                Vec::new()
            }
            Stage::Audit => {
                let _lock = lock_manifest(directory)?;
                let mut manifest: Manifest =
                    read_optional_json(path)?.context("missing job manifest")?;
                let refined_path = directory.join(SAFE_CUT_EDL_FILE);
                let edl: Edl = read_optional_json(&refined_path)?
                    .context("missing refined EDL")?;
                let safe_cuts = read_optional_json(&directory.join(SAFE_CUT_QA_FILE))?;
                let min_auto_score = self.settings.auto_approve_min_score.round() as u8;
                let options = AuditOptions {
                    watchdog: Duration::from_secs(watchdog_secs),
                    auto_approve_min_score: min_auto_score,
                    ..Default::default()
                };
                let model_dir = {
                    let configured = PathBuf::from(self.settings.models_dir.trim());
                    if configured.is_absolute() {
                        configured
                    } else {
                        self.data_root.join(configured)
                    }
                };
                let (_edl, report) = super::run_audit_with_settings(
                    directory,
                    &directory.join(FINAL_MKV_FILE),
                    edl,
                    &refined_path,
                    safe_cuts.as_ref(),
                    Some(&mut manifest),
                    watchdog_secs,
                    &options,
                    &self.settings,
                    &model_dir,
                )
                .await?;
                manifest.stage = Stage::Audit.name().into();
                manifest.status = report.verdict;
                manifest.updated_at = chrono::Utc::now();
                manifest
                    .artifacts
                    .insert("report".into(), directory.join(REPORT_FILE));
                if report.reel_timestamps_ms.is_empty() {
                    manifest.artifacts.remove("qa_reel");
                } else {
                    manifest
                        .artifacts
                        .insert("qa_reel".into(), directory.join(QA_REEL_FILE));
                }
                write_manifest(path, &manifest)?;
                let verdict = pipeline::verdict_from_audit_with_min_score(
                    u8::from(report.quality_score),
                    report.critical_risky_cuts,
                    report.container_ok,
                    min_auto_score,
                );
                if matches!(verdict, FinalVerdict::AutoApprove) {
                    let catalog = self.repository.list_episodes_with_progress().await.unwrap_or_default();
                    if let Err(error) = pipeline::post_approve_housekeeping(
                        &self.data_root,
                        directory,
                        &item.episode_id,
                        &item.studio,
                        &catalog,
                        &self.settings,
                    ) {
                        tracing::warn!(%error, "Post-approval library export/cleanup hit a warning");
                    }
                }
                return Ok(StageOutcome::Finish(
                    verdict,
                    report.issues().cloned().collect(),
                ));
            }
            Stage::Upload => bail!("this local runner has no upload provider"),
        };
        Ok(StageOutcome::Advance(issues))
    }
}

fn nonempty_regular_file(path: &Path) -> bool {
    fs::metadata(path).is_ok_and(|meta| meta.is_file() && meta.len() > 0)
}

fn read_local_donor_catalog(
    path: &Path,
    episode_number: u32,
    studio: &str,
) -> Result<Vec<DonorRelease>> {
    let mut releases: Vec<DonorRelease> = read_optional_json(path)?
        .with_context(|| format!("could not find donor catalog at {}", path.display()))?;
    let wanted = studio.trim().to_lowercase();
    releases.retain(|release| {
        release.episode_number == episode_number
            && release.studio.trim().to_lowercase() == wanted
            && (release.torrent_url.is_some()
                || release.http_url.is_some()
                || release.hls_url.is_some())
    });
    releases.sort_by_key(|release| std::cmp::Reverse((release.clean, release.quality)));
    Ok(releases)
}

fn report_step_progress(
    step: usize,
    total_steps: usize,
    dl: DownloadProgress,
    progress: &StageProgress,
    directory: &Path,
    manifest_path: &Path,
    manifest: &mut Manifest,
    item: &QueuedJob,
    last_saved: &mut Option<f64>,
) {
    let fraction = match dl.total_bytes {
        Some(total) if total > 0 => (dl.downloaded_bytes as f64 / total as f64).clamp(0.0, 1.0),
        _ => 0.0,
    };
    let pct = ((step as f64 + fraction) / total_steps as f64 * 100.0).clamp(0.0, 100.0);
    progress.report(pct);
    if last_saved.is_none_or(|previous| pct - previous >= 1.0) {
        if let Err(error) =
            write_download_checkpoint(directory, manifest_path, manifest, item, pct)
        {
            tracing::warn!(%error, "Failed to save download manifest checkpoint");
        } else {
            *last_saved = Some(pct);
        }
    }
}

fn write_download_checkpoint(
    directory: &Path,
    manifest_path: &Path,
    manifest: &mut Manifest,
    item: &QueuedJob,
    local_pct: f64,
) -> Result<()> {
    let _lock = lock_manifest(directory)?;
    let clamped = local_pct.clamp(0.0, 100.0);
    let checkpoint = ManifestCheckpoint {
        last_completed_stage: item.last_completed_stage,
        next_stage: Some(Stage::Download),
        status: JobStatus::Running,
        queue_state: item.event.queue_state,
        progress_pct: clamped / 7.0,
        audio_only: item.audio_only,
    };
    manifest.metadata.insert(
        MANIFEST_CHECKPOINT_KEY.into(),
        serde_json::to_value(checkpoint)?,
    );
    manifest
        .metadata
        .insert("episode_id".into(), item.episode_id.clone().into());
    manifest
        .metadata
        .insert("studio".into(), item.studio.clone().into());
    manifest.stage = Stage::Download.name().into();
    manifest.status = JobStatus::Running;
    manifest.updated_at = chrono::Utc::now();
    write_manifest(manifest_path, manifest)
}

fn maybe_neighbor_donors(
    directory: &Path,
    edl_path: &Path,
    donors: &[PathBuf],
    preferred_studio: Option<&str>,
) -> Result<Option<Vec<PathBuf>>> {
    if donors.is_empty() {
        return Ok(None);
    }
    let Some(qa) = read_optional_json::<StageQa>(&directory.join(matcher::matching::MATCHER_QA_FILE))?
    else {
        return Ok(None);
    };
    let coverage = qa
        .metrics
        .get("coverage_pct")
        .copied()
        .unwrap_or(100.0);
    if coverage >= 90.0 {
        return Ok(None);
    }
    let Some(parsed_edl) = read_optional_json::<Edl>(edl_path)? else {
        return Ok(None);
    };
    let has_large_gap = parsed_edl.segments.iter().any(|seg| {
        matches!(seg.kind, core_types::EdlSegmentKind::Gap)
            && seg.dst_end_ms.saturating_sub(seg.dst_start_ms) >= 60_000
    });
    if !has_large_gap {
        return Ok(None);
    }
    let orig_nums: Vec<u32> = donors
        .iter()
        .flat_map(|path| pipeline::pairing::parse_donor_filename(path).0)
        .collect();
    let (Some(&min_ep), Some(&max_ep)) = (orig_nums.iter().min(), orig_nums.iter().max()) else {
        return Ok(None);
    };
    let Some(donor_dir) = donors[0].parent() else {
        return Ok(None);
    };
    let Ok(candidates) = pipeline::pairing::scan_video_files(donor_dir) else {
        return Ok(None);
    };
    let mut expanded = donors.to_vec();
    let targets: Vec<u32> = [min_ep.checked_sub(1), Some(max_ep + 1)]
        .into_iter()
        .flatten()
        .collect();
    for target in targets {
        let mut best: Option<(u8, PathBuf)> = None;
        for cand in &candidates {
            if expanded.contains(cand) {
                continue;
            }
            let (eps, studio) = pipeline::pairing::parse_donor_filename(cand);
            if !eps.contains(&target) {
                continue;
            }
            let score = match (preferred_studio, studio.as_deref()) {
                (Some(want), Some(have)) if want.eq_ignore_ascii_case(have) => 2,
                (_, None) => 1,
                _ => 0,
            };
            if best.as_ref().is_none_or(|(b, _)| score > *b) {
                best = Some((score, cand.clone()));
            }
        }
        if let Some((_, chosen)) = best {
            tracing::info!(
                coverage_pct = coverage,
                target_episode = target,
                donor = %chosen.display(),
                "Low match coverage with large gap; adding adjacent donor episode"
            );
            expanded.push(chosen);
        }
    }
    Ok((expanded.len() > donors.len()).then_some(expanded))
}

#[cfg(test)]
mod tests {
    use fetcher::{CleanupOutcome, UploadConfirmation};
    use librqbit::{CreateTorrentOptions, ListenerOptions, Session, SessionOptions};
    use serde_json::json;
    use storage::Episode;
    use tokio::{
        io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
        net::TcpListener,
    };

    use super::*;

    const EPISODE_ID: &str = "1122135437-001";
    const RECEIPT: UploadConfirmation = UploadConfirmation {
        chat_id: -100,
        message_id: 1,
        file_size_bytes: 128,
    };

    struct DownloadStageHarness {
        inner: Arc<LocalRunner>,
        manager: PipelineManager,
        finish_on_ingest: bool,
    }

    impl StageRunner for DownloadStageHarness {
        fn interruptible(&self, stage: Stage) -> bool {
            self.inner.interruptible(stage)
        }

        async fn run_stage(
            &self,
            job: QueuedJob,
            progress: StageProgress,
        ) -> Result<StageOutcome, StageError> {
            let job_id = job.event.job_id.clone();
            if job.event.stage == Stage::Download {
                if !self.finish_on_ingest {
                    self.manager.pause(&job_id).await?;
                }
                return self.inner.run_stage(job, progress).await;
            }
            let outcome = Ok(StageOutcome::Finish(FinalVerdict::AutoApprove, Vec::new()));
            self.inner.release_leases(&job_id);
            outcome
        }
    }

    #[tokio::test]
    async fn download_uses_job_directory_sources_json_when_present() {
        let temp = tempfile::tempdir().unwrap();
        let db_path = temp.path().join("onepace.db");
        let jobs_dir = temp.path().join("jobs");
        let repository = Repository::open(&db_path).await.unwrap();
        repository
            .upsert_episode(&Episode {
                id: EPISODE_ID.into(),
                arc: "Romance Dawn".into(),
                episode_number: 1,
                title: "Romance Dawn 01".into(),
                original_episode_numbers: Vec::new(),
            })
            .await
            .unwrap();

        let manager = PipelineManager::open(&db_path, &jobs_dir, 1).await.unwrap();
        let batch = manager
            .enqueue(BatchRequest {
                episodes: EpisodeSelection::Episodes(vec![EPISODE_ID.into()]),
                studio: "AniLibria".into(),
                priority: 0,
            })
            .await
            .unwrap();
        let job_id = batch.job_ids[0].clone();
        let job_dir = jobs_dir.join(&job_id);
        fs::create_dir_all(&job_dir).unwrap();

        let one_pace_media = job_dir.join("local-one-pace.mkv");
        let donor_media = job_dir.join("local-donor.mkv");
        fs::write(&one_pace_media, b"local onepace").unwrap();
        fs::write(&donor_media, b"local donor").unwrap();
        fs::write(
            job_dir.join("sources.json"),
            serde_json::to_vec_pretty(&json!({
                "one_pace": "local-one-pace.mkv",
                "donor": "local-donor.mkv",
                "studio": "AniLibria",
                "donor_ru_stream": 2
            }))
            .unwrap(),
        )
        .unwrap();

        let runner = Arc::new(LocalRunner::new(
            repository,
            BTreeMap::new(),
            FetcherConfig {
                cache_dir: temp.path().join("cache"),
                catalog_url: Some("http://127.0.0.1:1/unreachable".into()),
                episodes_override_path: temp.path().join("episodes_override.json"),
                archive_url: Some("http://127.0.0.1:1/unreachable".into()),
                donor_catalog: None,
            },
            5,
        ));
        let harness = Arc::new(DownloadStageHarness {
            inner: runner,
            manager: manager.clone(),
            finish_on_ingest: false,
        });
        manager
            .run(RunScope::Job(job_id.clone()), harness)
            .await
            .unwrap();

        let manifest: Manifest = read_optional_json(&job_dir.join("manifest.json"))
            .unwrap()
            .unwrap();
        assert_eq!(manifest.source_paths.get("one_pace"), Some(&one_pace_media));
        assert_eq!(manifest.source_paths.get("donor"), Some(&donor_media));
        assert_eq!(
            manifest
                .metadata
                .get("donor_ru_stream")
                .and_then(|v| v.as_u64()),
            Some(2)
        );
        assert!(!temp.path().join("cache").exists());
    }

    #[tokio::test]
    async fn download_fetches_sources_propagates_progress_and_holds_donor_lease_until_finish() {
        let temp = tempfile::tempdir().unwrap();
        let db_path = temp.path().join("onepace.db");
        let jobs_dir = temp.path().join("jobs");
        let cache_dir = temp.path().join("cache");
        let seed_dir = temp.path().join("seed");
        fs::create_dir_all(&seed_dir).unwrap();

        // Seed a local One Pace release torrent.
        let one_pace_payload = vec![0x42_u8; 64 * 1024];
        let crc32 = format!("{:08X}", crc32fast::hash(&one_pace_payload));
        let seeded_video = seed_dir.join(format!("[One Pace][1-3] Romance Dawn 01 [1080p][{crc32}].mkv"));
        fs::write(&seeded_video, &one_pace_payload).unwrap();

        let donor_seed_dir = temp.path().join("donor-seed");
        fs::create_dir_all(&donor_seed_dir).unwrap();
        let donor_payload = vec![0x24_u8; 64 * 1024];
        fs::write(donor_seed_dir.join("episode-01.mkv"), &donor_payload).unwrap();

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();

        let make_seeder = |dir: PathBuf, tracker_path: &str| {
            let announce = format!("http://{addr}/{tracker_path}");
            async move {
                let session = Session::new_with_opts(
                    dir.clone(),
                    SessionOptions {
                        dht: None,
                        disable_trackers: true,
                        disable_local_service_discovery: true,
                        listen: Some(ListenerOptions {
                            listen_addr: "127.0.0.1:0".parse().unwrap(),
                            ipv4_only: true,
                            ..Default::default()
                        }),
                        ..Default::default()
                    },
                )
                .await
                .unwrap();
                let (torrent, handle) = session
                    .create_and_serve_torrent(
                        &dir,
                        CreateTorrentOptions {
                            trackers: vec![announce],
                            ..Default::default()
                        },
                    )
                    .await
                    .unwrap();
                tokio::time::timeout(Duration::from_secs(5), handle.wait_until_completed())
                    .await
                    .unwrap()
                    .unwrap();
                let mut reply = b"d8:intervali60e5:peers6:\x7f\x00\x00\x01".to_vec();
                reply.extend_from_slice(&session.listen_addr().unwrap().port().to_be_bytes());
                reply.push(b'e');
                (session, torrent.as_bytes().unwrap(), reply)
            }
        };

        let (op_seed, op_torrent, op_tracker) = make_seeder(seed_dir, "announce-op").await;
        let (donor_seed, donor_torrent, donor_tracker) =
            make_seeder(donor_seed_dir, "announce-donor").await;

        let arcs_body = json!([{
            "title": "Romance Dawn",
            "episodes": [{
                "id": EPISODE_ID,
                "episode": 1,
                "title": "Romance Dawn 01",
                "episodes": "1"
            }]
        }])
        .to_string()
        .into_bytes();

        let archive_body = json!({
            crc32.clone(): {
                "episode_id": EPISODE_ID,
                "is_current": true,
                "file": {
                    "crc32": crc32,
                    "name": "Romance Dawn 01 [1080p].mkv",
                    "resolution": 1080,
                    "torrent_url": format!("http://{addr}/onepace.torrent"),
                    "subtitle_codecs": ["S_TEXT/ASS"]
                }
            }
        })
        .to_string()
        .into_bytes();

        let donors_body = json!([{
            "episode_number": 1,
            "studio": "AniLibria",
            "quality": "BDRip",
            "clean": true,
            "torrent_url": format!("http://{addr}/donor.torrent")
        }])
        .to_string()
        .into_bytes();

        let server = tokio::spawn(async move {
            loop {
                let Ok((socket, _)) = listener.accept().await else {
                    break;
                };
                let mut reader = BufReader::new(socket);
                let mut request_line = String::new();
                if reader.read_line(&mut request_line).await.unwrap_or(0) == 0 {
                    continue;
                }
                let mut line = String::new();
                loop {
                    line.clear();
                    if reader.read_line(&mut line).await.unwrap_or(0) == 0 || line == "\r\n" {
                        break;
                    }
                }
                let body: &[u8] = if request_line.starts_with("GET /arcs.json ") {
                    &arcs_body
                } else if request_line.starts_with("GET /episodes.json ") {
                    &archive_body
                } else if request_line.starts_with("GET /donors.json ") {
                    &donors_body
                } else if request_line.starts_with("GET /onepace.torrent ") {
                    &op_torrent
                } else if request_line.starts_with("GET /donor.torrent ") {
                    &donor_torrent
                } else if request_line.starts_with("GET /announce-op") {
                    &op_tracker
                } else if request_line.starts_with("GET /announce-donor") {
                    &donor_tracker
                } else {
                    b""
                };
                let mut socket = reader.into_inner();
                let header = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = socket.write_all(header.as_bytes()).await;
                let _ = socket.write_all(body).await;
            }
        });

        let repository = Repository::open(&db_path).await.unwrap();
        // Insert catalog entry with empty original_episode_numbers so EpisodeRegistry fetches /arcs.json.
        repository
            .upsert_episode(&Episode {
                id: EPISODE_ID.into(),
                arc: "Romance Dawn".into(),
                episode_number: 1,
                title: "Romance Dawn 01".into(),
                original_episode_numbers: Vec::new(),
            })
            .await
            .unwrap();

        let manager = PipelineManager::open(&db_path, &jobs_dir, 1).await.unwrap();
        let mut events = manager.subscribe();
        let batch = manager
            .enqueue(BatchRequest {
                episodes: EpisodeSelection::Episodes(vec![EPISODE_ID.into()]),
                studio: "AniLibria".into(),
                priority: 0,
            })
            .await
            .unwrap();
        let job_id = batch.job_ids[0].clone();

        let runner = Arc::new(LocalRunner::new(
            repository.clone(),
            BTreeMap::new(),
            FetcherConfig {
                cache_dir: cache_dir.clone(),
                catalog_url: Some(format!("http://{addr}/arcs.json")),
                episodes_override_path: temp.path().join("episodes_override.json"),
                archive_url: Some(format!("http://{addr}/episodes.json")),
                donor_catalog: Some(format!("http://{addr}/donors.json")),
            },
            15,
        ));

        // Phase 1: Run Download stage and pause at the Ingest boundary.
        let harness = Arc::new(DownloadStageHarness {
            inner: runner.clone(),
            manager: manager.clone(),
            finish_on_ingest: false,
        });
        manager
            .run(RunScope::Job(job_id.clone()), harness)
            .await
            .unwrap();

        // Collect emitted progress events during Stage::Download.
        let mut download_pcts = Vec::new();
        while let Ok(event) = events.try_recv() {
            if event.job_id == job_id && event.stage == Stage::Download {
                download_pcts.push(event.progress_pct);
            }
        }
        assert!(
            download_pcts.iter().any(|&pct| pct > 0.0),
            "expected intermediate download progress events, saw {download_pcts:?}"
        );

        let manifest_path = jobs_dir.join(&job_id).join("manifest.json");
        let manifest: Manifest = read_optional_json(&manifest_path).unwrap().unwrap();
        let one_pace_path = manifest.source_paths.get("one_pace").unwrap();
        let donor_path = manifest.source_paths.get("donor").unwrap();
        assert_eq!(fs::read(one_pace_path).unwrap(), one_pace_payload);
        assert_eq!(fs::read(donor_path).unwrap(), donor_payload);

        let checkpoint: ManifestCheckpoint = serde_json::from_value(
            manifest
                .metadata
                .get(MANIFEST_CHECKPOINT_KEY)
                .cloned()
                .expect("manifest checkpoint written"),
        )
        .unwrap();
        assert_eq!(checkpoint.last_completed_stage, Some(Stage::Download));
        assert_eq!(checkpoint.next_stage, Some(Stage::Ingest));
        assert!(checkpoint.progress_pct > 14.0);

        // Verify the donor MediaCacheManager lease is still held while the job has not finished!
        let external_cache = MediaCacheManager::open(&cache_dir, repository.clone())
            .await
            .unwrap();
        assert_eq!(
            external_cache
                .cleanup_donor(&job_id, RECEIPT, 1, "AniLibria")
                .await
                .unwrap(),
            CleanupOutcome::InUse
        );

        // Phase 2: Resume and finish the job; verify the donor lease is released.
        manager.resume(&job_id).await.unwrap();
        let finish_harness = Arc::new(DownloadStageHarness {
            inner: runner.clone(),
            manager: manager.clone(),
            finish_on_ingest: true,
        });
        manager
            .run(RunScope::Job(job_id.clone()), finish_harness)
            .await
            .unwrap();

        repository
            .record_upload(
                EPISODE_ID,
                RECEIPT.chat_id,
                RECEIPT.message_id,
                "tg-file-id",
                RECEIPT.file_size_bytes,
            )
            .await
            .unwrap();
        assert_eq!(
            external_cache
                .cleanup_donor(&job_id, RECEIPT, 1, "AniLibria")
                .await
                .unwrap(),
            CleanupOutcome::Removed
        );

        server.abort();
        tokio::join!(op_seed.stop(), donor_seed.stop());
    }
}
