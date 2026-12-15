use std::{
    collections::{BTreeMap, HashSet},
    fs, io,
    path::{Path, PathBuf},
    sync::Mutex,
    time::{Duration, Instant},
};

use anyhow::{Context, Result, bail};
use audio_engine::{
    CalibrationOptions, DonorStreams, OFFSET_QA_FILE,
    assembly::{AssemblyOptions, FINAL_MKV_FILE},
    safe_cut::{SAFE_CUT_EDL_FILE, SAFE_CUT_QA_FILE},
};
use core_types::{AudioOffsetReport, Edl, EdlSegmentKind, JobStatus, Manifest, QaIssue, QaVerdict};
use fetcher::{
    CacheLease, DonorCatalog, DonorDownloadOptions, DonorDownloader, DonorProvider, DonorRelease,
    DownloadProgress, EpisodeRegistry, MediaCacheError, MediaCacheManager, OnePaceArchive,
    OnePaceProvider, TorrentDownloader,
};
use matcher::{
    INGEST_QA_FILE, IngestReport,
    fingerprint::FingerprintExtractor,
    matching::{EDL_FILE, MATCHER_QA_FILE},
};
use pipeline::{
    FinalVerdict, MANIFEST_CHECKPOINT_KEY, ManifestCheckpoint, QueueState, QueuedJob, Stage,
    StageError, StageOutcome, StageProgress, StageRunner,
};
use qa_auditor::{
    CUTS_CONTACT_SHEET_FILE, ContactSheetOptions, MATCH_PLOT_FILE,
    audit::{AuditOptions, QA_REEL_FILE, REPORT_FILE},
    generate_cuts_contact_sheet, generate_match_plot,
};
use serde::{Deserialize, de::DeserializeOwned};
use storage::Repository;
use tokio::sync::OnceCell;
use url::Url;

use crate::{
    job_logs::{JobLog, LogLevel, LogSource, STAGE_LOG},
    log_tools::MediaTools,
};

const WATCHDOG: Duration = Duration::from_secs(600);
const DEFAULT_CATALOG_URL: &str =
    "https://raw.githubusercontent.com/jasanpreetn9/onepace-metadata/main/data/arcs.json";

struct JobLeases {
    _job_sources: Option<CacheLease>,
    _donors: Vec<CacheLease>,
}

pub(super) struct LocalRunner {
    root: PathBuf,
    repository: Repository,
    cache: OnceCell<MediaCacheManager>,
    leases: Mutex<BTreeMap<String, JobLeases>>,
}

#[derive(Deserialize)]
struct Source {
    one_pace: PathBuf,
    donor: PathBuf,
    studio: Option<String>,
    reference_audio_stream: Option<u32>,
    donor_ru_stream: Option<u32>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum JobSourcesFile {
    Direct(Source),
    ByEpisode(BTreeMap<String, Source>),
}

impl LocalRunner {
    pub fn new(root: PathBuf, repository: Repository) -> Self {
        Self {
            root,
            repository,
            cache: OnceCell::new(),
            leases: Mutex::new(BTreeMap::new()),
        }
    }

    pub fn retain_active_leases(&self, jobs: &[QueuedJob]) {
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

    fn release_leases(&self, job_id: &str) {
        if let Ok(mut leases) = self.leases.lock() {
            leases.remove(job_id);
        }
    }

    async fn cache(&self) -> Result<&MediaCacheManager> {
        self.cache
            .get_or_try_init(|| async {
                let cache_dir = std::env::var_os("ONEPACE_CACHE_DIR")
                    .map(PathBuf::from)
                    .unwrap_or_else(|| self.root.join("cache"));
                MediaCacheManager::open(&cache_dir, self.repository.clone())
                    .await
                    .map_err(anyhow::Error::from)
            })
            .await
    }

    fn source(&self, job: &QueuedJob, dir: &Path) -> Result<Option<Source>> {
        let job_sources = dir.join("sources.json");
        if let Some(parsed) = read_json::<JobSourcesFile>(&job_sources)? {
            let candidate = match parsed {
                JobSourcesFile::Direct(source) => Some(source),
                JobSourcesFile::ByEpisode(mut map) => map.remove(&job.episode_id),
            };
            if let Some(mut source) = candidate {
                validate_studio(source.studio.as_deref(), &job.studio)?;
                source.one_pace = dir.join(source.one_pace);
                source.donor = dir.join(source.donor);
                return Ok(Some(source));
            }
        }

        let path = self.root.join("sources.json");
        let mut sources: BTreeMap<String, Source> = read_json(&path)?.unwrap_or_default();
        let Some(mut source) = sources.remove(&job.episode_id) else {
            return Ok(None);
        };
        validate_studio(source.studio.as_deref(), &job.studio)?;
        source.one_pace = self.root.join(source.one_pace);
        source.donor = self.root.join(source.donor);
        Ok(Some(source))
    }

    async fn ensure_cached_leases(&self, job: &QueuedJob, manifest: &Manifest) -> Result<()> {
        if self
            .leases
            .lock()
            .is_ok_and(|leases| leases.contains_key(&job.event.job_id))
        {
            return Ok(());
        }
        let Some(episodes) = manifest
            .metadata
            .get("leased_donor_episodes")
            .and_then(|value| serde_json::from_value::<Vec<u32>>(value.clone()).ok())
            .filter(|episodes| !episodes.is_empty())
        else {
            return Ok(());
        };
        let cache = self.cache().await?;
        let job_sources = cache.job_sources(&job.event.job_id).await?;
        let mut donors = Vec::with_capacity(episodes.len());
        for episode_number in episodes {
            let lease = cache
                .acquire_donor(episode_number, &job.studio, |missing| async move {
                    Err(MediaCacheError::InvalidMedia(missing))
                })
                .await?;
            donors.push(lease);
        }
        if let Ok(mut leases) = self.leases.lock() {
            leases.entry(job.event.job_id.clone()).or_insert(JobLeases {
                _job_sources: Some(job_sources),
                _donors: donors,
            });
        }
        Ok(())
    }

    async fn resolve_episode_numbers(&self, episode_id: &str) -> Result<Vec<u32>> {
        let catalog_url =
            std::env::var("ONEPACE_CATALOG_URL").unwrap_or_else(|_| DEFAULT_CATALOG_URL.to_owned());
        let override_path = std::env::var_os("ONEPACE_EPISODES_OVERRIDE")
            .map(PathBuf::from)
            .unwrap_or_else(|| self.root.join("episodes_override.json"));
        let registry =
            EpisodeRegistry::with_source(self.repository.clone(), catalog_url, override_path)?;
        let mut ranges = registry.get(episode_id).await?.unwrap_or_default();
        if ranges.is_empty() {
            ranges = registry.refresh(episode_id).await?.unwrap_or_default();
        }
        let mut numbers = Vec::new();
        for range in ranges {
            for number in range.start..=range.end {
                let number = u32::try_from(number).with_context(|| {
                    format!("Invalid original episode number {number} for {episode_id}")
                })?;
                numbers.push(number);
            }
        }
        if numbers.is_empty() {
            bail!("No original episode mapping found for {episode_id}");
        }
        Ok(numbers)
    }

    async fn donor_releases(
        &self,
        dir: &Path,
        episode_number: u32,
        studio: &str,
    ) -> Result<Vec<DonorRelease>> {
        if let Ok(configured) = std::env::var("ONEPACE_DONOR_CATALOG_URL") {
            if let Ok(url) = Url::parse(&configured)
                && matches!(url.scheme(), "http" | "https")
            {
                let catalog = DonorCatalog::new(url)?;
                return Ok(catalog.releases(episode_number, Some(studio)).await?);
            }
            return read_local_donor_catalog(Path::new(&configured), episode_number, studio);
        }
        for candidate in [
            dir.join("donor_catalog.json"),
            self.root.join("donor_catalog.json"),
        ] {
            if candidate.is_file() {
                return read_local_donor_catalog(&candidate, episode_number, studio);
            }
        }
        bail!(
            "Add local media for {episode_number} ({studio}) to {} or configure ONEPACE_DONOR_CATALOG_URL / donor_catalog.json",
            self.root.join("sources.json").display()
        )
    }

    async fn download_via_fetcher(
        &self,
        job: &QueuedJob,
        dir: &Path,
        manifest: &mut Manifest,
        progress: &StageProgress,
        tools: &MediaTools,
    ) -> Result<()> {
        let cache = self.cache().await?;
        let job_sources = cache.job_sources(&job.event.job_id).await?;
        let episode_numbers = self.resolve_episode_numbers(&job.episode_id).await?;
        let total_steps = 1 + episode_numbers.len();

        progress.report(0.0);
        write_download_checkpoint(dir, &job.manifest_path, manifest, job, 0.0)?;

        let one_pace_path = job_sources.path().join("one_pace.mkv");
        if !nonempty_regular_file(&one_pace_path) {
            tracing::info!("Looking up One Pace releases");
            let archive = match std::env::var("ONEPACE_ARCHIVE_URL") {
                Ok(url) => OnePaceArchive::with_source(url)?,
                Err(_) => OnePaceArchive::new()?,
            };
            let releases = archive.releases(&job.episode_id).await?;
            let downloader = TorrentDownloader::new(WATCHDOG);
            let mut last_saved = Some(0.0);
            let mut transfer_log = TransferLog::new("One Pace");
            downloader
                .download_preferred(&releases, &one_pace_path, |_release, dl| {
                    transfer_log.report(&dl);
                    report_step_progress(
                        0,
                        total_steps,
                        dl,
                        progress,
                        dir,
                        &job.manifest_path,
                        manifest,
                        job,
                        &mut last_saved,
                    );
                })
                .await
                .with_context(|| {
                    format!("Failed to download One Pace media for {}", job.episode_id)
                })?;
        }

        let after_one_pace = 100.0 / total_steps as f64;
        progress.report(after_one_pace);
        write_download_checkpoint(dir, &job.manifest_path, manifest, job, after_one_pace)?;

        let defaults = DonorDownloadOptions::default();
        let watchdog_secs = WATCHDOG.as_secs();
        let donor_downloader = DonorDownloader::new(DonorDownloadOptions {
            ffmpeg: tools.path("ffmpeg"),
            stall_timeout_secs: defaults.stall_timeout_secs.min(watchdog_secs),
            remux_stall_timeout_secs: defaults.remux_stall_timeout_secs.min(watchdog_secs),
            ..defaults
        });

        let mut donor_leases = Vec::with_capacity(episode_numbers.len());
        for (index, &episode_number) in episode_numbers.iter().enumerate() {
            tracing::info!(episode_number, studio = %job.studio, "Resolving donor media");
            let step = 1 + index;
            let candidates = self
                .donor_releases(dir, episode_number, &job.studio)
                .await?;
            if candidates.is_empty() {
                bail!(
                    "No donor release found for episode {episode_number} ({})",
                    job.studio
                );
            }
            let mut last_saved = Some((step as f64 / total_steps as f64) * 100.0);
            let mut acquired = None;
            let mut last_error = None;
            for candidate in &candidates {
                let mut transfer_log = TransferLog::new(format!("Donor episode {episode_number}"));
                match cache
                    .download_donor(&donor_downloader, candidate, |dl| {
                        transfer_log.report(&dl);
                        report_step_progress(
                            step,
                            total_steps,
                            dl,
                            progress,
                            dir,
                            &job.manifest_path,
                            manifest,
                            job,
                            &mut last_saved,
                        );
                    })
                    .await
                {
                    Ok(lease) => {
                        acquired = Some(lease);
                        break;
                    }
                    Err(error) => {
                        tracing::warn!(%error, "Donor release attempt failed");
                        last_error = Some(error);
                    }
                }
            }
            let lease = match acquired {
                Some(lease) => lease,
                None => {
                    return Err(last_error.expect("candidates is nonempty")).with_context(|| {
                        format!(
                            "Failed to download donor episode {episode_number} for {}",
                            job.studio
                        )
                    });
                }
            };
            donor_leases.push(lease);
            let completed_pct = ((step + 1) as f64 / total_steps as f64) * 100.0;
            progress.report(completed_pct);
            write_download_checkpoint(dir, &job.manifest_path, manifest, job, completed_pct)?;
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
        write_download_checkpoint(dir, &job.manifest_path, manifest, job, 100.0)?;

        if let Ok(mut leases) = self.leases.lock() {
            leases.insert(
                job.event.job_id.clone(),
                JobLeases {
                    _job_sources: Some(job_sources),
                    _donors: donor_leases,
                },
            );
        }
        Ok(())
    }

    async fn process(
        &self,
        job: &QueuedJob,
        progress: &StageProgress,
        tools: &MediaTools,
    ) -> Result<StageOutcome> {
        let dir = super::job_dir(job)?;
        fs::create_dir_all(dir)?;
        let now = chrono::Utc::now();
        let mut manifest = read_json::<Manifest>(&job.manifest_path)?.unwrap_or_else(|| Manifest {
            job_id: job.event.job_id.clone(),
            metadata: BTreeMap::new(),
            source_paths: BTreeMap::new(),
            stage: job.event.stage.name().into(),
            status: JobStatus::Running,
            artifacts: BTreeMap::new(),
            created_at: now,
            updated_at: now,
        });
        let stage = job.event.stage;
        if manifest.job_id != job.event.job_id {
            bail!("Job manifest ID does not match the queue");
        }
        let local_source = if matches!(stage, Stage::Download | Stage::Ingest) {
            self.source(job, dir)?
        } else {
            None
        };
        if let Some(source) = &local_source {
            manifest
                .source_paths
                .insert("one_pace".into(), source.one_pace.clone());
            manifest
                .source_paths
                .insert("donor".into(), source.donor.clone());
            for (key, index) in [
                ("reference_audio_stream", source.reference_audio_stream),
                ("donor_ru_stream", source.donor_ru_stream),
            ] {
                if let Some(index) = index {
                    manifest.metadata.insert(key.into(), index.into());
                }
            }
        }

        if stage == Stage::Download {
            if local_source.is_some() {
                tracing::info!("Checking configured local media");
                for key in ["one_pace", "donor"] {
                    let path = manifest
                        .source_paths
                        .get(key)
                        .context("Missing local media source")?;
                    if !path.is_file() {
                        bail!("Media file is unavailable at {}", path.display());
                    }
                }
                manifest.metadata.remove("donors");
                manifest.metadata.remove("leased_donor_episodes");
                progress.report(100.0);
                write_download_checkpoint(dir, &job.manifest_path, &mut manifest, job, 100.0)?;
            } else {
                self.download_via_fetcher(job, dir, &mut manifest, progress, tools)
                    .await?;
            }
            return Ok(StageOutcome::Advance(Vec::new()));
        }

        self.ensure_cached_leases(job, &manifest).await?;

        let source = |key| {
            manifest.source_paths.get(key).cloned().with_context(|| {
                format!(
                    "Add local media for {} to {}",
                    job.episode_id,
                    self.root.join("sources.json").display()
                )
            })
        };
        let reference = source("one_pace")?;
        let donor = source("donor")?;
        let index = |key| {
            manifest
                .metadata
                .get(key)
                .and_then(|value| value.as_u64())
                .and_then(|value| u32::try_from(value).ok())
        };
        let reference_override = index("reference_audio_stream");
        let russian_override = index("donor_ru_stream");
        let raw_edl = manifest
            .artifacts
            .get("edl")
            .cloned()
            .unwrap_or_else(|| dir.join(EDL_FILE));

        let outcome = match stage {
            Stage::Download => unreachable!("handled above"),
            Stage::Ingest => {
                tracing::info!("Probing media and identifying donor audio tracks");
                let mut options = matcher::IngestOptions::new(reference, donor, dir.to_owned());
                options.ffmpeg = tools.path("ffmpeg");
                options.ffprobe = tools.path("ffprobe");
                options.watchdog = WATCHDOG;
                options.reference_audio_stream = reference_override;
                options.donor_ru_stream = russian_override;
                let report = matcher::ingest(&options).await?;
                manifest
                    .artifacts
                    .insert("ingest_qa".into(), dir.join(INGEST_QA_FILE));
                match report.status {
                    JobStatus::Failed => {
                        StageOutcome::Finish(FinalVerdict::Failed, report.qa.issues)
                    }
                    JobStatus::WaitUserTrack => StageOutcome::WaitUserTrack(report.qa.issues),
                    _ => StageOutcome::Advance(report.qa.issues),
                }
            }
            Stage::Match => {
                tracing::info!("Extracting fingerprints and matching frames");
                let donors = manifest
                    .metadata
                    .get("donors")
                    .and_then(|value| serde_json::from_value::<Vec<PathBuf>>(value.clone()).ok())
                    .filter(|paths| !paths.is_empty())
                    .unwrap_or_else(|| vec![donor]);
                let output = matcher::matching::match_media(
                    &FingerprintExtractor {
                        ffmpeg: tools.path("ffmpeg"),
                        ..Default::default()
                    },
                    &reference,
                    &donors,
                    dir,
                    matcher::matching::MatchOptions::default(),
                )
                .await?;
                manifest.artifacts.insert("edl".into(), dir.join(EDL_FILE));
                manifest
                    .artifacts
                    .insert("matcher_qa".into(), dir.join(MATCHER_QA_FILE));
                write_edl_visuals(&output.edl, &reference, dir, &mut manifest, tools).await;
                if output.qa.verdict == QaVerdict::Fail {
                    StageOutcome::Finish(FinalVerdict::Failed, output.qa.issues)
                } else {
                    StageOutcome::Advance(output.qa.issues)
                }
            }
            Stage::Calibrate | Stage::BuildAudio => {
                let document: super::EditableEdl =
                    read_json(&raw_edl)?.context("The matcher EDL is unavailable")?;
                let edl = document.edl;
                let ingest: IngestReport = read_json(&dir.join(INGEST_QA_FILE))?
                    .context("The ingest report is unavailable")?;
                let mut media = CalibrationOptions {
                    ffmpeg: tools.path("ffmpeg"),
                    ffprobe: tools.path("ffprobe"),
                    watchdog: WATCHDOG,
                    reference_japanese_stream: reference_override
                        .or(ingest.audio.reference_japanese_stream),
                    ..Default::default()
                };
                for segment in &edl.segments {
                    if let EdlSegmentKind::Match { donor_file, .. } = &segment.kind {
                        let known = *donor_file == ingest.donor.path;
                        media
                            .donor_streams
                            .entry(donor_file.clone())
                            .or_insert(DonorStreams {
                                russian: russian_override
                                    .or(ingest.audio.donor_russian_stream.filter(|_| known)),
                                japanese: ingest.audio.donor_japanese_stream.filter(|_| known),
                            });
                    }
                }
                if stage == Stage::Calibrate {
                    tracing::info!("Measuring donor audio offset and drift");
                    let report = audio_engine::calibrate(&edl, &reference, dir, &media).await?;
                    manifest
                        .artifacts
                        .insert("offset_qa".into(), dir.join(OFFSET_QA_FILE));
                    StageOutcome::Advance(report.qa.issues)
                } else {
                    tracing::info!("Refining audio cut boundaries");
                    let offset: Option<AudioOffsetReport> = read_json(&dir.join(OFFSET_QA_FILE))?;
                    let refined = dir.join(SAFE_CUT_EDL_FILE);
                    let (edl, safe_cuts) =
                        audio_engine::safe_cut::refine_cuts_with_fixed_boundaries(
                            &edl,
                            &reference,
                            &media,
                            &document.fixed_cut_indices,
                        )
                        .await?;
                    super::write_json_atomic(dir, &refined, &edl)?;
                    super::write_json_atomic(dir, &dir.join(SAFE_CUT_QA_FILE), &safe_cuts)?;
                    progress.report(25.0);
                    tracing::info!("Assembling audio and muxing exports");
                    let output = audio_engine::assembly::assemble(
                        &edl,
                        &reference,
                        offset.as_ref(),
                        dir,
                        &AssemblyOptions {
                            media,
                            ..Default::default()
                        },
                    )
                    .await?;
                    write_edl_visuals(&edl, &reference, dir, &mut manifest, tools).await;
                    manifest.artifacts.extend([
                        ("build_audio_edl".into(), refined),
                        ("safe_cut_qa".into(), dir.join(SAFE_CUT_QA_FILE)),
                        ("final_mkv".into(), output.final_mkv),
                        ("telegram_mp4".into(), output.telegram_mp4),
                    ]);
                    StageOutcome::Advance(Vec::new())
                }
            }
            Stage::Audit => {
                tracing::info!("Checking media integrity and audio quality");
                let edl: Edl = read_json(&dir.join(SAFE_CUT_EDL_FILE))?
                    .context("The refined EDL is unavailable")?;
                let safe_cuts = read_json(&dir.join(SAFE_CUT_QA_FILE))?;
                let report = qa_auditor::audit::audit(
                    &dir.join(FINAL_MKV_FILE),
                    &edl,
                    safe_cuts.as_ref(),
                    dir,
                    &AuditOptions {
                        ffmpeg: tools.path("ffmpeg"),
                        ffprobe: tools.path("ffprobe"),
                        ..Default::default()
                    },
                )
                .await?;
                manifest
                    .artifacts
                    .insert("report".into(), dir.join(REPORT_FILE));
                manifest.artifacts.remove("qa_reel");
                let mut issues: Vec<_> = report.issues().cloned().collect();
                match super::qa_reel::generate(dir, &report).await {
                    Ok(Some(reel)) => {
                        manifest.artifacts.insert("qa_reel".into(), reel);
                    }
                    Ok(None) => {}
                    Err(error) => {
                        let _ = tokio::fs::remove_file(dir.join(super::qa_reel::FILE)).await;
                        if dir.join(QA_REEL_FILE).is_file() {
                            manifest
                                .artifacts
                                .insert("qa_reel".into(), dir.join(QA_REEL_FILE));
                        }
                        issues.push(QaIssue {
                            code: "QA_REEL_VIDEO_UNAVAILABLE".into(),
                            message: format!("{error:#}"),
                            timestamp_ms: None,
                        });
                    }
                }
                let approve_after = manifest
                    .metadata
                    .remove("approve_after_rebuild")
                    .and_then(|value| value.as_bool())
                    .unwrap_or(false);
                let verdict = match report.verdict {
                    JobStatus::AutoApprove => FinalVerdict::AutoApprove,
                    JobStatus::NeedsReview if approve_after => {
                        manifest
                            .metadata
                            .insert("approved".into(), serde_json::Value::Bool(true));
                        FinalVerdict::AutoApprove
                    }
                    JobStatus::NeedsReview => FinalVerdict::NeedsReview,
                    _ => FinalVerdict::Failed,
                };
                if matches!(verdict, FinalVerdict::AutoApprove) && approve_after {
                    manifest
                        .metadata
                        .insert("approved".into(), serde_json::Value::Bool(true));
                }
                StageOutcome::Finish(verdict, issues)
            }
            Stage::Upload => bail!("Telegram upload is unavailable in the desktop local worker"),
        };
        persist_manifest(dir, &job.manifest_path, &mut manifest)?;
        Ok(outcome)
    }
}

impl StageRunner for LocalRunner {
    fn interruptible(&self, stage: Stage) -> bool {
        stage != Stage::Calibrate
    }

    async fn run_stage(
        &self,
        job: QueuedJob,
        progress: StageProgress,
    ) -> Result<StageOutcome, StageError> {
        let job_id = job.event.job_id.clone();
        let log = JobLog::new(&job);
        let result = STAGE_LOG.scope(log.clone(), async {
            tracing::info!(episode = %job.episode_id, "Stage started");
            let tools = MediaTools::for_stage(&log);
            match self.process(&job, &progress, &tools).await {
                Ok(outcome) => {
                    let issues = match &outcome {
                        StageOutcome::Advance(issues) | StageOutcome::WaitUserTrack(issues)
                        | StageOutcome::Finish(_, issues) => issues,
                    };
                    for issue in issues {
                        tracing::warn!(code = %issue.code, time_ms = ?issue.timestamp_ms, "{}", issue.message);
                    }
                    match &outcome {
                        StageOutcome::WaitUserTrack(_) => tracing::warn!("Waiting for audio track selection"),
                        StageOutcome::Finish(FinalVerdict::Failed, _) => tracing::error!("Stage failed validation"),
                        _ => tracing::info!("Stage completed"),
                    }
                    progress.report(100.0);
                    Ok(outcome)
                }
                Err(error) => {
                    tracing::error!(error = %format_args!("{error:#}"), "Stage failed");
                    Err(error.into())
                }
            }
        }).await;
        if matches!(&result, Ok(StageOutcome::Finish(_, _)) | Err(_)) {
            self.release_leases(&job_id);
        }
        result
    }
}

async fn write_edl_visuals(
    edl: &Edl,
    reference: &Path,
    dir: &Path,
    manifest: &mut Manifest,
    tools: &MediaTools,
) {
    if generate_match_plot(edl, dir).is_ok() {
        manifest
            .artifacts
            .insert("match_plot".into(), dir.join(MATCH_PLOT_FILE));
    }
    if generate_cuts_contact_sheet(
        edl,
        reference,
        dir,
        &ContactSheetOptions {
            ffmpeg: tools.path("ffmpeg"),
            ..Default::default()
        },
    )
    .await
    .is_ok()
    {
        manifest.artifacts.insert(
            "cuts_contact_sheet".into(),
            dir.join(CUTS_CONTACT_SHEET_FILE),
        );
    }
}

fn validate_studio(configured: Option<&str>, requested: &str) -> Result<()> {
    if configured.is_some_and(|studio| !studio.eq_ignore_ascii_case(requested)) {
        bail!("The local donor studio does not match {requested}");
    }
    Ok(())
}

fn nonempty_regular_file(path: &Path) -> bool {
    fs::metadata(path).is_ok_and(|meta| meta.is_file() && meta.len() > 0)
}

fn read_local_donor_catalog(
    path: &Path,
    episode_number: u32,
    studio: &str,
) -> Result<Vec<DonorRelease>> {
    let mut releases: Vec<DonorRelease> = read_json(path)?
        .with_context(|| format!("Could not find donor catalog at {}", path.display()))?;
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
    dir: &Path,
    manifest_path: &Path,
    manifest: &mut Manifest,
    job: &QueuedJob,
    last_saved: &mut Option<f64>,
) {
    let fraction = match dl.total_bytes {
        Some(total) if total > 0 => (dl.downloaded_bytes as f64 / total as f64).clamp(0.0, 1.0),
        _ => 0.0,
    };
    let pct = ((step as f64 + fraction) / total_steps as f64 * 100.0).clamp(0.0, 100.0);
    progress.report(pct);
    if last_saved.is_none_or(|previous| pct - previous >= 1.0)
        && write_download_checkpoint(dir, manifest_path, manifest, job, pct).is_ok()
    {
        *last_saved = Some(pct);
    }
}

struct TransferLog {
    name: String,
    last_report: Option<Instant>,
}

impl TransferLog {
    fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            last_report: None,
        }
    }

    fn report(&mut self, progress: &DownloadProgress) {
        if self
            .last_report
            .is_some_and(|last| last.elapsed() < Duration::from_secs(1))
            && progress.total_bytes != Some(progress.downloaded_bytes)
        {
            return;
        }
        self.last_report = Some(Instant::now());
        let _ = STAGE_LOG.try_with(|log| {
            let total = progress
                .total_bytes
                .map(|bytes| format!(" / {bytes}"))
                .unwrap_or_default();
            log.write(
                LogLevel::Info,
                LogSource::Download,
                &format!(
                    "{}: {}{total} bytes transferred",
                    self.name, progress.downloaded_bytes
                ),
            );
        });
    }
}

fn write_download_checkpoint(
    dir: &Path,
    manifest_path: &Path,
    manifest: &mut Manifest,
    job: &QueuedJob,
    local_pct: f64,
) -> Result<()> {
    let clamped = local_pct.clamp(0.0, 100.0);
    let checkpoint = ManifestCheckpoint {
        last_completed_stage: job.last_completed_stage,
        next_stage: Some(Stage::Download),
        status: JobStatus::Running,
        queue_state: job.event.queue_state,
        progress_pct: clamped / 7.0,
        audio_only: job.audio_only,
    };
    manifest.metadata.insert(
        MANIFEST_CHECKPOINT_KEY.into(),
        serde_json::to_value(checkpoint)?,
    );
    manifest
        .metadata
        .insert("episode_id".into(), job.episode_id.clone().into());
    manifest
        .metadata
        .insert("studio".into(), job.studio.clone().into());
    manifest.stage = Stage::Download.name().into();
    manifest.status = JobStatus::Running;
    persist_manifest(dir, manifest_path, manifest)
}

fn persist_manifest(dir: &Path, manifest_path: &Path, manifest: &mut Manifest) -> Result<()> {
    manifest.updated_at = chrono::Utc::now();
    let mut temp = tempfile::NamedTempFile::new_in(dir)?;
    serde_json::to_writer_pretty(&mut temp, manifest)?;
    temp.as_file().sync_all()?;
    temp.persist(manifest_path).map_err(|error| error.error)?;
    Ok(())
}

pub(super) fn read_json<T: DeserializeOwned>(path: &Path) -> Result<Option<T>> {
    match fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes)
            .map(Some)
            .with_context(|| format!("Invalid JSON in {}", path.display())),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error).with_context(|| format!("Could not read {}", path.display())),
    }
}
