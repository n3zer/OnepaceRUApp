use std::{
    borrow::Cow,
    collections::{BTreeMap, BTreeSet, HashSet},
    fs, io,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use anyhow::{Context, Result, bail};
use audio_engine::{
    CalibrationOptions, DonorStreams, OFFSET_QA_FILE,
    assembly::{AssemblyOptions, FINAL_MKV_FILE},
    donor_resolver::{
        DonorHttpOptions, DonorResolveRequest, DonorResolver, DonorResolverConfig,
        DonorTransferProgress, MissingDonorInfo, TorrentDownloadHook,
        detect_single_untagged_donor_audio_stream, register_job_sources, validate_media_ffprobe,
    },
    safe_cut::{SAFE_CUT_EDL_FILE, SAFE_CUT_QA_FILE},
};
use core_types::{AudioOffsetReport, Edl, EdlSegment, EdlSegmentKind, JobStatus, Manifest, QaIssue, QaVerdict};
use fetcher::{
    CacheLease, DonorDownloadOptions, DonorDownloader, DonorQuality, DonorRelease,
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
    settings: Arc<crate::settings::SettingsManager>,
    cache: OnceCell<MediaCacheManager>,
    donor_resolver: OnceCell<DonorResolver>,
    leases: Mutex<BTreeMap<String, JobLeases>>,
}

#[derive(Deserialize)]
struct Source {
    one_pace: PathBuf,
    donor: PathBuf,
    #[serde(default)]
    donors: Vec<PathBuf>,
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
    pub fn new(
        root: PathBuf,
        repository: Repository,
        settings: Arc<crate::settings::SettingsManager>,
    ) -> Self {
        Self {
            root,
            repository,
            settings,
            cache: OnceCell::new(),
            donor_resolver: OnceCell::new(),
            leases: Mutex::new(BTreeMap::new()),
        }
    }

    async fn resolver(&self, tools: &MediaTools) -> Result<&DonorResolver> {
        self.donor_resolver
            .get_or_try_init(|| async {
                DonorResolver::new(DonorResolverConfig {
                    ffmpeg: tools.path("ffmpeg"),
                    ffprobe: tools.path("ffprobe"),
                    stall_timeout: Duration::from_secs(180),
                    validate_ffprobe: true,
                    ..DonorResolverConfig::default()
                })
            })
            .await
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
                    .unwrap_or_else(|| self.settings.cache_dir());
                MediaCacheManager::open(&cache_dir, self.repository.clone())
                    .await
                    .map_err(anyhow::Error::from)
            })
            .await
    }

    fn source(&self, job: &QueuedJob, dir: &Path) -> Result<Option<Source>> {
        let allow_fallback = self.settings.extended_snapshot().allow_studio_fallback;
        let job_sources = dir.join("sources.json");
        if let Some(parsed) = read_json::<JobSourcesFile>(&job_sources)? {
            let candidate = match parsed {
                JobSourcesFile::Direct(source) => Some(source),
                JobSourcesFile::ByEpisode(mut map) => map.remove(&job.episode_id),
            };
            if let Some(mut source) = candidate {
                if !allow_fallback {
                    validate_studio(source.studio.as_deref(), &job.studio)?;
                }
                source.one_pace = dir.join(source.one_pace);
                source.donor = dir.join(source.donor);
                source.donors = source.donors.into_iter().map(|p| dir.join(p)).collect();
                return Ok(Some(source));
            }
        }

        let path = self.root.join("sources.json");
        let mut sources: BTreeMap<String, Source> = read_json(&path)?.unwrap_or_default();
        let Some(mut source) = sources.remove(&job.episode_id) else {
            return Ok(None);
        };
        if !allow_fallback {
            validate_studio(source.studio.as_deref(), &job.studio)?;
        }
        source.one_pace = self.root.join(source.one_pace);
        source.donor = self.root.join(source.donor);
        source.donors = source.donors.into_iter().map(|p| self.root.join(p)).collect();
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
        resolve_episode_numbers_from_repo(&self.root, &self.repository, episode_id).await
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
        let ext_settings = self.settings.extended_snapshot();
        let donor_cache_dir = self.settings.donor_cache_dir();
        let ffprobe = tools.path("ffprobe");
        let _ = fs::create_dir_all(&donor_cache_dir);

        progress.report(0.0);
        write_download_checkpoint(dir, &job.manifest_path, manifest, job, 0.0)?;

        let one_pace_path = job_sources.path().join("one_pace.mkv");
        let need_one_pace = if nonempty_regular_file(&one_pace_path) {
            match validate_media_ffprobe(&ffprobe, &one_pace_path).await {
                Ok(_) => false,
                Err(error) => {
                    tracing::warn!(%error, path = %one_pace_path.display(), "Re-downloading invalid One Pace cache file");
                    let _ = fs::remove_file(&one_pace_path);
                    true
                }
            }
        } else {
            true
        };

        if need_one_pace {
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
            validate_media_ffprobe(&ffprobe, &one_pace_path)
                .await
                .with_context(|| {
                    format!(
                        "One Pace media failed ffprobe validation: {}",
                        one_pace_path.display()
                    )
                })?;
        }

        manifest
            .source_paths
            .insert("one_pace".into(), one_pace_path.clone());
        let after_one_pace = 100.0 / total_steps as f64;
        progress.report(after_one_pace);
        write_download_checkpoint(dir, &job.manifest_path, manifest, job, after_one_pace)?;

        let direct_url_tpl = manifest
            .metadata
            .get("donor_url_template")
            .and_then(|v| v.as_str())
            .map(str::to_owned)
            .or_else(|| {
                ext_settings
                    .url_template_for_studio(&item_studio_fallback(&job.studio))
                    .map(str::to_owned)
            });
        let http_opts: DonorHttpOptions = ext_settings.http_options();

        let defaults = DonorDownloadOptions::default();
        let watchdog_secs = WATCHDOG.as_secs();
        let donor_downloader = DonorDownloader::new(DonorDownloadOptions {
            ffmpeg: tools.path("ffmpeg"),
            stall_timeout_secs: defaults.stall_timeout_secs.min(watchdog_secs),
            remux_stall_timeout_secs: defaults.remux_stall_timeout_secs.min(watchdog_secs),
            ..defaults
        });
        let resolver = self.resolver(tools).await?;
        let leased_torrents: Arc<tokio::sync::Mutex<Vec<(u32, CacheLease)>>> =
            Arc::new(tokio::sync::Mutex::new(Vec::new()));
        let torrent_hook = DesktopTorrentHook {
            cache: cache.clone(),
            downloader: donor_downloader,
            leases: leased_torrents.clone(),
        };

        let catalog_override = std::env::var("ONEPACE_DONOR_CATALOG_URL")
            .ok()
            .filter(|v| !v.trim().is_empty())
            .or_else(|| ext_settings.donor_catalog_url.clone());

        let mut donor_paths = Vec::with_capacity(episode_numbers.len());
        let mut resolution_records = Vec::with_capacity(episode_numbers.len());
        let mut resolved_studio = job.studio.clone();

        for (index, &episode_number) in episode_numbers.iter().enumerate() {
            tracing::info!(episode_number, studio = %job.studio, "Resolving donor media");
            let step = 1 + index;
            let req = DonorResolveRequest {
                episode_id: &job.episode_id,
                episode_number,
                studio: &job.studio,
                data_root: &self.root,
                job_dir: dir,
                donor_cache_dir: &donor_cache_dir,
                legacy_cache_dir: Some(&self.settings.cache_dir()),
                donor_catalog: catalog_override.as_deref(),
                preferred_studios: &ext_settings.core.preferred_studios,
                allow_studio_fallback: ext_settings.allow_studio_fallback,
                direct_url_template: direct_url_tpl.as_deref(),
                http_options: Some(&http_opts),
            };
            let mut last_saved = Some((step as f64 / total_steps as f64) * 100.0);
            let mut transfer_log = TransferLog::new(format!("Donor episode {episode_number}"));
            let resolved = match resolver
                .resolve_and_download(&req, Some(&torrent_hook), &mut |dl| {
                    let dl_prog = DownloadProgress {
                        downloaded_bytes: dl.downloaded_bytes,
                        total_bytes: dl.total_bytes,
                    };
                    transfer_log.report(&dl_prog);
                    report_step_progress(
                        step,
                        total_steps,
                        dl_prog,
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
                Ok(resolved) => resolved,
                Err(error) => {
                    let reason = format!(
                        "Не удалось скачать донора для серии {episode_number} ({}): {error:#}",
                        job.studio
                    );
                    let missing = MissingDonorInfo {
                        job_id: item_job_id(&job.event.job_id),
                        episode_id: job.episode_id.clone(),
                        episode_number,
                        studio: job.studio.clone(),
                        reason: reason.clone(),
                    };
                    if let Ok(val) = serde_json::to_value(&missing) {
                        manifest.metadata.insert("needs_donor".into(), val);
                    }
                    let _ = write_download_checkpoint(
                        dir,
                        &job.manifest_path,
                        manifest,
                        job,
                        (step as f64 / total_steps as f64) * 100.0,
                    );
                    return Err(anyhow::anyhow!("{reason}"));
                }
            };

            tracing::info!(
                episode_number,
                studio = %resolved.studio_used,
                provider = %resolved.provider,
                origin = ?resolved.origin,
                bytes = resolved.size_bytes,
                "Resolved donor media"
            );
            resolved_studio = resolved.studio_used.clone();
            donor_paths.push(resolved.path.clone());
            resolution_records.push(serde_json::json!({
                "episode_number": resolved.episode_number,
                "studio": resolved.studio_used,
                "provider": resolved.provider,
                "origin": format!("{:?}", resolved.origin),
                "size_bytes": resolved.size_bytes,
                "duration_secs": resolved.duration_secs,
                "path": resolved.path,
            }));

            let completed_pct = ((step + 1) as f64 / total_steps as f64) * 100.0;
            progress.report(completed_pct);
            write_download_checkpoint(dir, &job.manifest_path, manifest, job, completed_pct)?;
        }

        if let Err(error) = register_job_sources(
            dir,
            &job.episode_id,
            &one_pace_path,
            &donor_paths,
            &resolved_studio,
        ) {
            tracing::warn!(%error, "Failed to update resolved job sources.json");
        }

        let locked_leases = std::mem::take(&mut *leased_torrents.lock().await);
        let leased_eps: Vec<u32> = locked_leases.iter().map(|(ep, _)| *ep).collect();
        let donor_leases: Vec<CacheLease> =
            locked_leases.into_iter().map(|(_, lease)| lease).collect();

        manifest
            .source_paths
            .insert("one_pace".into(), one_pace_path);
        manifest
            .source_paths
            .insert("donor".into(), donor_paths[0].clone());
        manifest.metadata.remove("needs_donor");
        manifest
            .metadata
            .insert("donors".into(), serde_json::to_value(&donor_paths)?);
        manifest.metadata.insert(
            "donor_resolution".into(),
            serde_json::Value::Array(resolution_records),
        );
        if leased_eps.is_empty() {
            manifest.metadata.remove("leased_donor_episodes");
        } else {
            manifest.metadata.insert(
                "leased_donor_episodes".into(),
                serde_json::to_value(&leased_eps)?,
            );
        }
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
        let mut resolved = job.clone();
        resolved.manifest_path = super::resolve_manifest_path(&self.root, &job.manifest_path);
        let job = &resolved;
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
        let timeline_save = job.audio_only.then(|| {
            manifest.metadata.get(super::TIMELINE_SAVE_KEY)
                .and_then(|value| serde_json::from_value::<super::TimelineSave>(value.clone()).ok())
        }).flatten();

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
            if let Some(source) = local_source.as_ref() {
                tracing::info!("Checking configured local media");
                let mut check_paths: Vec<&PathBuf> = vec![&source.one_pace, &source.donor];
                for extra in &source.donors {
                    check_paths.push(extra);
                }
                for path in check_paths {
                    if !path.is_file() {
                        bail!("Media file is unavailable at {}", path.display());
                    }
                }
                let primary_donor = source.donors.first().unwrap_or(&source.donor).clone();
                manifest.source_paths.insert("donor".into(), primary_donor);
                if !source.donors.is_empty() {
                    manifest
                        .metadata
                        .insert("donors".into(), serde_json::to_value(&source.donors)?);
                } else {
                    manifest.metadata.remove("donors");
                }
                manifest.metadata.remove(pipeline::SELF_HEAL_METADATA_KEY);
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
            manifest.source_paths.get(key).map(|path| core_types::resolve_job_file(dir, path)).with_context(|| {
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
        let raw_edl = super::raw_edl_path(dir, Some(&manifest));

        let outcome = match stage {
            Stage::Download => unreachable!("handled above"),
            Stage::Ingest => {
                tracing::info!("Probing media and identifying donor audio tracks");
                let trusted_ru_donor = manifest.metadata.contains_key("donor_resolution")
                    || manifest.metadata.contains_key("donor_attached_url");
                let auto_ru = if russian_override.is_none() && trusted_ru_donor {
                    let ffprobe = tools.path("ffprobe");
                    let found = detect_single_untagged_donor_audio_stream(&ffprobe, &donor).await;
                    if let Some(idx) = found {
                        tracing::info!(job_id = %job.event.job_id, stream = idx, "Auto-selected single untagged Russian donor audio track");
                        manifest.metadata.insert("donor_ru_stream".into(), idx.into());
                    }
                    found
                } else {
                    None
                };
                let mut options = matcher::IngestOptions::new(reference, donor, dir.to_owned());
                options.ffmpeg = tools.path("ffmpeg");
                options.ffprobe = tools.path("ffprobe");
                options.watchdog = WATCHDOG;
                options.reference_audio_stream = reference_override;
                options.donor_ru_stream = russian_override.or(auto_ru);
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
                let mut donors = manifest
                    .metadata
                    .get("donors")
                    .and_then(|value| serde_json::from_value::<Vec<PathBuf>>(value.clone()).ok())
                    .filter(|paths| !paths.is_empty())
                    .unwrap_or_else(|| vec![donor]);
                let preferred_studio = manifest
                    .metadata
                    .get("studio")
                    .and_then(|value| value.as_str())
                    .map(str::to_string);
                let mut output = matcher::matching::match_media(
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
                if let Some(extra_donors) = desktop_neighbor_donors(
                    &output.qa,
                    &output.edl,
                    &donors,
                    preferred_studio.as_deref(),
                ) {
                    donors = extra_donors;
                    manifest
                        .metadata
                        .insert("donors".into(), serde_json::to_value(&donors)?);
                    output = matcher::matching::match_media(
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
                }
                let ducking = self.settings.snapshot().default_ducking_db;
                if (ducking - core_types::DEFAULT_DUCKING_DB).abs() > 1e-4 {
                    for segment in &mut output.edl.segments {
                        segment.ducking_db = ducking;
                    }
                    let edl_bytes = serde_json::to_vec_pretty(&output.edl)?;
                    super::write_atomic(dir, &dir.join(EDL_FILE), &edl_bytes)?;
                }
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
                if stage == Stage::BuildAudio && timeline_save == Some(super::TimelineSave::ExistingAudio) {
                    return Ok(StageOutcome::Advance(Vec::new()));
                }
                let document: super::EditableEdl =
                    read_json(&raw_edl)?.context("The matcher EDL is unavailable")?;
                let mut edl = document.edl;
                edl.resolve_donors(dir);
                let ingest: IngestReport = read_json(&dir.join(INGEST_QA_FILE))?
                    .context("The ingest report is unavailable")?;
                let mut media = CalibrationOptions {
                    ffmpeg: crate::settings::resolve_tool_executable("ffmpeg"),
                    ffprobe: crate::settings::resolve_tool_executable("ffprobe"),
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
                    let started = Instant::now();
                    let mix_only = timeline_save == Some(super::TimelineSave::Mix);
                    let leveling = document.audio_leveling.unwrap_or_else(|| self.settings.extended_snapshot().audio_leveling);
                    let refinement_started = Instant::now();
                    let offset: Option<AudioOffsetReport> = read_json(&dir.join(OFFSET_QA_FILE))?;
                    let refined = dir.join(SAFE_CUT_EDL_FILE);
                    let (edl, safe_cuts) = if mix_only {
                        (edl, None)
                    } else {
                        tracing::info!("Refining audio cut boundaries");
                        let (refined_edl, safe_cuts) =
                            audio_engine::safe_cut::refine_cuts_with_fixed_boundaries(
                                &edl,
                                &reference,
                                &media,
                                &document.fixed_cut_indices,
                            )
                            .await?;
                        (refined_edl, Some(safe_cuts))
                    };
                    tracing::info!(executed = !mix_only, elapsed_ms = refinement_started.elapsed().as_millis() as u64, "Уточнение склеек");
                    progress.report(25.0);
                    tracing::info!(mix_only, "Assembling audio and muxing exports");
                    let assembly = AssemblyOptions { media, ..Default::default() };
                    let output = if timeline_save.is_some() {
                        audio_engine::assembly::assemble_timeline(
                            &edl, &reference, offset.as_ref(), dir, &assembly, leveling, mix_only,
                        ).await?
                    } else {
                        audio_engine::assembly::assemble_leveled(
                            &edl, &reference, offset.as_ref(), dir, &assembly, leveling,
                        ).await?
                    };
                    manifest.metadata.insert("rendered_audio_leveling".into(), serde_json::to_value(leveling)?);
                    manifest.metadata.insert("reuse_timeline_waveforms".into(), serde_json::Value::Bool(mix_only));
                    progress.report(90.0);
                    super::write_json_atomic(dir, &refined, &edl)?;
                    if let Some(safe_cuts) = safe_cuts {
                        super::write_json_atomic(dir, &dir.join(SAFE_CUT_QA_FILE), &safe_cuts)?;
                        write_edl_visuals(&edl, &reference, dir, &mut manifest, tools).await;
                    }
                    tracing::info!(mix_only, elapsed_ms = started.elapsed().as_millis() as u64, "Audio and mux rebuild completed");
                    manifest.artifacts.extend([
                        ("build_audio_edl".into(), refined),
                        ("final_mkv".into(), output.final_mkv),
                    ]);
                    if dir.join(SAFE_CUT_QA_FILE).is_file() {
                        manifest.artifacts.insert("safe_cut_qa".into(), dir.join(SAFE_CUT_QA_FILE));
                    }
                    if let Some(tg) = output.telegram_mp4 {
                        manifest.artifacts.insert("telegram_mp4".into(), tg);
                    } else {
                        manifest.artifacts.remove("telegram_mp4");
                    }
                    StageOutcome::Advance(Vec::new())
                }
            }
            Stage::Audit => {
                tracing::info!("Checking media integrity and audio quality");
                let active_settings = self.settings.snapshot();
                let min_auto_score = active_settings.auto_approve_min_score.round() as u8;
                let mut edl: Edl = read_json(&dir.join(SAFE_CUT_EDL_FILE))?
                    .context("The refined EDL is unavailable")?;
                let safe_cuts: Option<audio_engine::safe_cut::SafeCutReport> =
                    read_json(&dir.join(SAFE_CUT_QA_FILE))?;
                let audit_options = AuditOptions {
                    ffmpeg: tools.path("ffmpeg"),
                    ffprobe: tools.path("ffprobe"),
                    auto_approve_min_score: min_auto_score,
                    ..Default::default()
                };
                let approval_only = timeline_save == Some(super::TimelineSave::ExistingAudio);
                let mut report = if approval_only {
                    read_json(&dir.join(REPORT_FILE))?.context("The existing audit is unavailable")?
                } else {
                    qa_auditor::audit::audit(
                        &dir.join(FINAL_MKV_FILE),
                        &audit_timeline(&edl),
                        safe_cuts.as_ref(),
                        dir,
                        &audit_options,
                    )
                    .await?
                };
                let already_healed = manifest
                    .metadata
                    .get(pipeline::SELF_HEAL_METADATA_KEY)
                    .and_then(|value| value.as_bool())
                    .unwrap_or(false);
                if matches!(timeline_save, None | Some(super::TimelineSave::Rebuild))
                    && active_settings.enable_self_healing
                    && !already_healed
                    && report.critical_risky_cuts > 0
                {
                    let targets = report.critical_cut_timestamps();
                    let raw_doc: Option<super::EditableEdl> = read_json(&raw_edl)?;
                    let ingest: Option<IngestReport> = read_json(&dir.join(INGEST_QA_FILE))?;
                    let offset: Option<AudioOffsetReport> = read_json(&dir.join(OFFSET_QA_FILE))?;
                    if !targets.is_empty()
                        && let Some(mut doc) = raw_doc
                    {
                        manifest.metadata.insert(
                            pipeline::SELF_HEAL_METADATA_KEY.into(),
                            serde_json::Value::Bool(true),
                        );
                        let mut media = CalibrationOptions {
                            ffmpeg: tools.path("ffmpeg"),
                            ffprobe: tools.path("ffprobe"),
                            watchdog: WATCHDOG,
                            reference_japanese_stream: reference_override
                                .or_else(|| ingest.as_ref()?.audio.reference_japanese_stream),
                            ..Default::default()
                        };
                        for segment in &doc.edl.segments {
                            if let EdlSegmentKind::Match { donor_file, .. } = &segment.kind {
                                let known = ingest
                                    .as_ref()
                                    .is_some_and(|item| *donor_file == item.donor.path);
                                media.donor_streams.entry(donor_file.clone()).or_insert(
                                    DonorStreams {
                                        russian: russian_override.or_else(|| {
                                            ingest
                                                .as_ref()?
                                                .audio
                                                .donor_russian_stream
                                                .filter(|_| known)
                                        }),
                                        japanese: ingest.as_ref().and_then(|item| {
                                            item.audio.donor_japanese_stream.filter(|_| known)
                                        }),
                                    },
                                );
                            }
                        }
                        let healing_opts = audio_engine::healing::HealingOptions {
                            enable_self_healing: active_settings.enable_self_healing,
                            max_auto_stretch: f64::from(active_settings.max_auto_stretch),
                            max_l_cut_ms: active_settings.max_l_cut_ms,
                        };
                        if let Some(healed) = Box::pin(audio_engine::healing::heal_risky_cuts_with_options(
                            dir,
                            &edl,
                            &reference,
                            &targets,
                            &self.settings.models_dir(),
                            &media,
                            &healing_opts,
                        ))
                        .await?
                        {
                            tracing::info!("Self-healing updated EDL; re-running audio assembly and QA");
                            let (refined_edl, new_safe_cuts) =
                                Box::pin(audio_engine::safe_cut::refine_cuts_with_fixed_boundaries(
                                    &healed,
                                    &reference,
                                    &media,
                                    &BTreeSet::new(),
                                ))
                                .await?;
                            let _ = &mut doc;
                            super::write_json_atomic(dir, &dir.join(SAFE_CUT_EDL_FILE), &refined_edl)?;
                            super::write_json_atomic(dir, &dir.join(SAFE_CUT_QA_FILE), &new_safe_cuts)?;
                            Box::pin(audio_engine::assembly::assemble_leveled(
                                &refined_edl,
                                &reference,
                                offset.as_ref(),
                                dir,
                                &AssemblyOptions {
                                    media,
                                    ..Default::default()
                                },
                                doc.audio_leveling.unwrap_or_else(|| self.settings.extended_snapshot().audio_leveling),
                            ))
                            .await?;
                            Box::pin(write_edl_visuals(&refined_edl, &reference, dir, &mut manifest, tools))
                                .await;
                            edl = refined_edl;
                            report = Box::pin(qa_auditor::audit::audit(
                                &dir.join(FINAL_MKV_FILE),
                                &audit_timeline(&edl),
                                Some(&new_safe_cuts),
                                dir,
                                &audit_options,
                            ))
                            .await?;
                        }
                    }
                }
                manifest
                    .artifacts
                    .insert("report".into(), dir.join(REPORT_FILE));
                let mut issues: Vec<_> = report.issues().cloned().collect();
                if !approval_only {
                    manifest.artifacts.remove("qa_reel");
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
                }
                manifest.metadata.remove(super::TIMELINE_SAVE_KEY);
                let approve_after = manifest
                    .metadata
                    .remove("approve_after_rebuild")
                    .and_then(|value| value.as_bool())
                    .unwrap_or(false);
                let mut verdict = pipeline::verdict_from_audit_with_min_score(
                    u8::from(report.quality_score),
                    report.critical_risky_cuts,
                    report.container_ok,
                    min_auto_score,
                );
                if matches!(verdict, FinalVerdict::NeedsReview) && approve_after {
                    verdict = FinalVerdict::AutoApprove;
                }
                if matches!(verdict, FinalVerdict::AutoApprove) {
                    if approve_after {
                        manifest
                            .metadata
                            .insert("approved".into(), serde_json::Value::Bool(true));
                    }
                    let catalog = self.repository.list_episodes_with_progress().await.unwrap_or_default();
                    if let Err(error) = crate::settings::post_approve_housekeeping(
                        &self.root,
                        dir,
                        &job.episode_id,
                        &job.studio,
                        &catalog,
                        &active_settings,
                    ) {
                        tracing::warn!(%error, "Post-approval library export/cleanup hit a warning");
                    }
                } else if job.audio_only {
                    let catalog = self.repository.list_episodes_with_progress().await.unwrap_or_default();
                    if let Err(error) = pipeline::publish_job_outputs(
                        &self.root,
                        dir,
                        &job.episode_id,
                        &catalog,
                        &active_settings,
                    ) {
                        tracing::warn!(%error, "Could not refresh output directory after audio rebuild");
                    }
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
        use tracing::Instrument;

        let job_id = job.event.job_id.clone();
        let log = JobLog::new(&job);
        let span = STAGE_LOG.sync_scope(log.clone(), || tracing::info_span!("job_stage"));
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
                    Ok(outcome)
                }
                Err(error) => {
                    tracing::error!(error = %format_args!("{error:#}"), "Stage failed");
                    Err(error.into())
                }
            }
        }.instrument(span)).await;
        if matches!(&result, Ok(StageOutcome::Finish(_, _)) | Err(_)) {
            self.release_leases(&job_id);
            if result.is_err() {
                audio_engine::media::clear_episode_caches();
            } else if job.event.stage == Stage::Audit {
                audio_engine::media::clear_analysis_caches();
            }
        }
        result
    }
}

/// The auditor measures single-lane coverage and rendered audio around each boundary.
fn audit_timeline(edl: &Edl) -> Cow<'_, Edl> {
    if edl.segments.iter().all(|segment| segment.track == 0) {
        return Cow::Borrowed(edl);
    }
    let mut events: BTreeMap<u64, Vec<(usize, bool)>> = BTreeMap::new();
    events.entry(edl.duration_ms()).or_default();
    for (index, segment) in edl.segments.iter().enumerate() {
        if matches!(segment.kind, EdlSegmentKind::Match { .. }) {
            events.entry(segment.dst_start_ms).or_default().push((index, true));
            events.entry(segment.dst_end_ms).or_default().push((index, false));
        }
    }
    let mut segments = Vec::new();
    let mut active = BTreeSet::new();
    let mut previous = 0;
    for (time, changes) in events {
        if previous < time {
            let kind = active.first().map_or(EdlSegmentKind::Gap, |&index: &usize| {
                edl.segments[index].kind.clone()
            });
            segments.push(EdlSegment::new(previous, time, kind));
        }
        for (index, starts) in changes {
            if starts {
                active.insert(index);
            } else {
                active.remove(&index);
            }
        }
        previous = time;
    }
    Cow::Owned(Edl {
        segments,
        jp_volume_envelope: edl.jp_volume_envelope.clone(),
    })
}

#[cfg(test)]
#[test]
fn audit_timeline_counts_overlapping_matches_once() {
    let make_clip = |start, end, track| {
        let mut segment = EdlSegment::new(start, end, EdlSegmentKind::Match {
            donor_file: "donor.mkv".into(), src_start_ms: 0, src_end_ms: end - start,
            confidence: 1.0, avg_hamming: 0.0, manual_offset_ms: None,
        });
        segment.track = track;
        segment
    };
    let original = Edl {
        segments: vec![
            make_clip(100, 500, 0),
            make_clip(300, 600, 1),
            EdlSegment::new(600, 800, EdlSegmentKind::Gap),
        ],
        ..Default::default()
    };
    let audit = audit_timeline(&original);
    assert!(audit.first_invalid_segment().is_none());
    assert_eq!(audit.duration_ms(), 800);
    let coverage: u64 = audit.segments.iter()
        .filter(|segment| matches!(segment.kind, EdlSegmentKind::Match { .. }))
        .map(|segment| segment.dst_end_ms - segment.dst_start_ms).sum();
    assert_eq!(coverage, 500);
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

fn item_job_id(id: &str) -> String {
    id.to_owned()
}

fn item_studio_fallback(studio: &str) -> String {
    studio.to_owned()
}

struct DesktopTorrentHook {
    cache: MediaCacheManager,
    downloader: DonorDownloader,
    leases: Arc<tokio::sync::Mutex<Vec<(u32, CacheLease)>>>,
}

impl TorrentDownloadHook for DesktopTorrentHook {
    fn download<'a>(
        &'a self,
        episode_number: u32,
        studio: &'a str,
        url: &'a str,
        torrent_file: Option<&'a str>,
        destination: &'a Path,
        on_progress: &'a mut (dyn FnMut(DonorTransferProgress) + Send),
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<()>> + Send + 'a>> {
        Box::pin(async move {
            let release = DonorRelease {
                episode_number,
                studio: studio.to_owned(),
                torrent_url: Some(Url::parse(url)?),
                torrent_file: torrent_file.map(str::to_owned),
                http_url: None,
                hls_url: None,
                quality: DonorQuality::WebDl,
                clean: false,
            };
            let lease = self
                .cache
                .download_donor(&self.downloader, &release, |dl| {
                    on_progress(DonorTransferProgress {
                        downloaded_bytes: dl.downloaded_bytes,
                        total_bytes: dl.total_bytes,
                    });
                })
                .await?;
            tokio::fs::copy(lease.path(), destination).await?;
            self.leases.lock().await.push((episode_number, lease));
            Ok(())
        })
    }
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

pub(super) async fn resolve_episode_numbers_from_repo(
    root: &Path,
    repository: &Repository,
    episode_id: &str,
) -> Result<Vec<u32>> {
    let catalog_url =
        std::env::var("ONEPACE_CATALOG_URL").unwrap_or_else(|_| DEFAULT_CATALOG_URL.to_owned());
    let override_path = std::env::var_os("ONEPACE_EPISODES_OVERRIDE")
        .map(PathBuf::from)
        .unwrap_or_else(|| root.join("episodes_override.json"));
    let registry = EpisodeRegistry::with_source(repository.clone(), catalog_url, override_path)?;
    let mut ranges = registry.get(episode_id).await?.unwrap_or_default();
    if ranges.is_empty() {
        ranges = registry.refresh(episode_id).await?.unwrap_or_default();
    }
    let mut numbers = Vec::new();
    for range in ranges {
        for number in range.start..=range.end {
            let number = u32::try_from(number)
                .with_context(|| format!("Invalid original episode number {number} for {episode_id}"))?;
            numbers.push(number);
        }
    }
    if numbers.is_empty() {
        bail!("No original episode mapping found for {episode_id}");
    }
    Ok(numbers)
}

pub(super) fn persist_manifest(dir: &Path, manifest_path: &Path, manifest: &mut Manifest) -> Result<()> {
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

fn desktop_neighbor_donors(
    qa: &core_types::StageQa,
    edl: &Edl,
    donors: &[PathBuf],
    preferred_studio: Option<&str>,
) -> Option<Vec<PathBuf>> {
    if donors.is_empty() || qa.metrics.get("coverage_pct").copied().unwrap_or(100.0) >= 90.0 {
        return None;
    }
    let has_large_gap = edl.segments.iter().any(|seg| {
        matches!(seg.kind, EdlSegmentKind::Gap)
            && seg.dst_end_ms.saturating_sub(seg.dst_start_ms) >= 60_000
    });
    if !has_large_gap {
        return None;
    }
    let orig_nums: Vec<u32> = donors
        .iter()
        .flat_map(|path| pipeline::pairing::parse_donor_filename(path).0)
        .collect();
    let (min_ep, max_ep) = (*orig_nums.iter().min()?, *orig_nums.iter().max()?);
    let candidates = pipeline::pairing::scan_video_files(donors[0].parent()?).ok()?;
    let mut expanded = donors.to_vec();
    for target in [min_ep.checked_sub(1), Some(max_ep + 1)].into_iter().flatten() {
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
            expanded.push(chosen);
        }
    }
    (expanded.len() > donors.len()).then_some(expanded)
}
