#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod batch_arc;
mod donor_check;
mod job_logs;
mod log_tools;
mod player;
mod qa_reel;
mod runner;
mod settings;
mod timeline;

use std::{
    collections::BTreeSet,
    fs,
    path::{Component, Path, PathBuf},
    process::Command,
    sync::Arc,
    time::Duration,
};

use anyhow::{Context, Result, bail, ensure};
use audio_engine::{
    OFFSET_QA_FILE,
    assembly::{
        FINAL_MKV_FILE, TELEGRAM_MP4_FILE, latest_preview_slice,
        render_edl_preview_slice_leveled,
    },
    donor_resolver::{
        DonorResolver, DonorResolverConfig, DonorUrlProbeResult, MissingDonorInfo,
        studio_slug, validate_media_ffprobe,
    },
    safe_cut::{CutAssessment, RiskReason, SAFE_CUT_EDL_FILE, SAFE_CUT_QA_FILE, SafeCutReport},
};
use core_types::{
    AudioOffsetReport, Edl, EdlSegment, EdlSegmentKind, EnvelopePoint, EpisodeCatalogEntry,
    JobStatus, Manifest,
};
use fetcher::{EpisodeRegistry, MediaCacheManager, RegistryError};
use matcher::{INGEST_QA_FILE, IngestReport, matching::EDL_FILE};
use pipeline::{
    Batch, BatchRequest, EpisodeSelection, PipelineError, PipelineManager, ProgressEvent,
    QueueState, QueuedJob, RunScope, Stage,
};
use qa_auditor::{
    CUTS_CONTACT_SHEET_FILE, ContactSheetOptions, MATCH_PLOT_FILE,
    audit::{AuditReport, QA_REEL_FILE, REPORT_FILE},
    generate_cuts_contact_sheet, generate_match_plot,
};
use serde::{Deserialize, Serialize};
use storage::{Repository, StoredQaIssue};
use tauri::{Emitter, Manager, State};
use tokio::sync::{Mutex as AsyncMutex, Notify, broadcast::error::RecvError};

const DEFAULT_CATALOG_URL: &str =
    "https://raw.githubusercontent.com/jasanpreetn9/onepace-metadata/main/data/arcs.json";

struct Dashboard {
    root: PathBuf,
    repository: Repository,
    settings: Arc<settings::SettingsManager>,
    catalog_sync: Arc<AsyncMutex<()>>,
    qa_edit: AsyncMutex<()>,
    preview_render: AsyncMutex<()>,
    pipeline: PipelineManager,
    wake: Arc<Notify>,
}

type BridgeResult<T> = Result<T, String>;

fn bridge<T>(result: Result<T>) -> BridgeResult<T> {
    result.map_err(|error| format!("{error:#}"))
}

async fn query_catalog(repository: &Repository) -> Result<Vec<EpisodeCatalogEntry>> {
    repository
        .list_episodes_with_progress()
        .await
        .context("Could not read the episode catalog")
}

async fn perform_catalog_sync(
    root: &Path,
    repository: &Repository,
    lock: &AsyncMutex<()>,
) -> Result<Vec<EpisodeCatalogEntry>> {
    let _guard = lock.lock().await;
    let catalog_url =
        std::env::var("ONEPACE_CATALOG_URL").unwrap_or_else(|_| DEFAULT_CATALOG_URL.to_owned());
    let override_path = std::env::var_os("ONEPACE_EPISODES_OVERRIDE")
        .map(|path| root.join(path))
        .unwrap_or_else(|| root.join("episodes_override.json"));
    let registry = EpisodeRegistry::with_source(repository.clone(), catalog_url, override_path)?;
    match registry.sync_catalog().await {
        Ok(_) => query_catalog(repository).await,
        Err(error @ (RegistryError::Http(_) | RegistryError::RemoteJson(_))) => {
            let cached = query_catalog(repository).await?;
            if !cached.is_empty() {
                Ok(cached)
            } else {
                Err(error).context("Could not sync the One Pace episode catalog")
            }
        }
        Err(error) => Err(error).context("Could not sync the One Pace episode catalog"),
    }
}

#[tauri::command]
async fn list_catalog(state: State<'_, Dashboard>) -> BridgeResult<Vec<EpisodeCatalogEntry>> {
    bridge(query_catalog(&state.repository).await)
}

#[tauri::command]
async fn sync_catalog(
    app: tauri::AppHandle,
    state: State<'_, Dashboard>,
) -> BridgeResult<Vec<EpisodeCatalogEntry>> {
    bridge(
        async {
            let episodes = perform_catalog_sync(
                &state.root,
                &state.repository,
                &state.catalog_sync,
            )
            .await?;
            let _ = app.emit_to("main", "catalog-updated", &episodes);
            Ok(episodes)
        }
        .await,
    )
}

#[derive(Serialize)]
struct JobView {
    #[serde(flatten)]
    job: QueuedJob,
    qa_score: Option<u8>,
    playable: bool,
    reviewable: bool,
    telegram_ready: bool,
    needs_donor: Option<MissingDonorInfo>,
}

impl JobView {
    fn from_job(root: &Path, mut job: QueuedJob) -> Result<Self> {
        job.manifest_path = resolve_manifest_path(root, &job.manifest_path);
        let directory = job_dir(&job)?;
        let playable = directory.join(FINAL_MKV_FILE).is_file();
        let telegram_ready = directory.join(TELEGRAM_MP4_FILE).is_file();
        let report_path = directory.join(REPORT_FILE);
        let report: Option<AuditReport> = runner::read_json(&report_path).ok().flatten();
        let qa_score = report.as_ref().map(|report| u8::from(report.quality_score));
        let manifest: Option<Manifest> = runner::read_json(&job.manifest_path).ok().flatten();
        let needs_donor = manifest.as_ref().and_then(|m| {
            m.metadata
                .get("needs_donor")
                .and_then(|v| serde_json::from_value::<MissingDonorInfo>(v.clone()).ok())
        });
        let has_edl =
            directory.join(EDL_FILE).is_file() || directory.join(SAFE_CUT_EDL_FILE).is_file();
        Ok(Self {
            job,
            qa_score,
            playable,
            reviewable: report_path.is_file() || has_edl,
            telegram_ready,
            needs_donor,
        })
    }
}

#[tauri::command]
async fn list_jobs(state: State<'_, Dashboard>) -> BridgeResult<Vec<JobView>> {
    bridge(
        async {
            let root = state.root.clone();
            state
                .pipeline
                .jobs(&RunScope::All)
                .await?
                .into_iter()
                .map(|job| JobView::from_job(&root, job))
                .collect()
        }
        .await,
    )
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum Selection {
    Episodes { ids: Vec<String> },
    Arc { name: String },
}

#[tauri::command]
async fn queue_batch(
    selection: Selection,
    studio: String,
    donor_url_template: Option<String>,
    state: State<'_, Dashboard>,
) -> BridgeResult<Batch> {
    bridge(
        async {
            let episodes = match selection {
                Selection::Episodes { ids } => EpisodeSelection::Episodes(ids),
                Selection::Arc { name } => EpisodeSelection::Arc(name),
            };
            let batch = state
                .pipeline
                .enqueue(BatchRequest {
                    episodes,
                    studio,
                    priority: 0,
                })
                .await?;
            if let Some(tpl) = donor_url_template
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                let jobs_root = state.settings.jobs_dir();
                let now = chrono::Utc::now();
                for job_id in &batch.job_ids {
                    let dir = jobs_root.join(job_id);
                    fs::create_dir_all(&dir)?;
                    let manifest_path = dir.join("manifest.json");
                    let mut manifest = runner::read_json::<Manifest>(&manifest_path)?
                        .unwrap_or_else(|| Manifest {
                            job_id: job_id.clone(),
                            metadata: Default::default(),
                            source_paths: Default::default(),
                            stage: Stage::Download.name().into(),
                            status: JobStatus::Pending,
                            artifacts: Default::default(),
                            created_at: now,
                            updated_at: now,
                        });
                    manifest.metadata.insert(
                        "donor_url_template".into(),
                        serde_json::Value::String(tpl.to_owned()),
                    );
                    runner::persist_manifest(&dir, &manifest_path, &mut manifest)?;
                }
            }
            state.wake.notify_one();
            Ok(batch)
        }
        .await,
    )
}

#[tauri::command]
async fn attach_local_donor(
    app: tauri::AppHandle,
    state: State<'_, Dashboard>,
    job_id: String,
    file_path: String,
    episode_number: Option<u32>,
) -> BridgeResult<donor_check::JobDonorsCheckResult> {
    bridge(
        async {
            let trimmed = file_path.trim();
            ensure!(!trimmed.is_empty(), "Укажите путь к файлу донора");
            let src_path = PathBuf::from(trimmed);
            ensure!(
                src_path.is_file(),
                "Файл донора не найден: {}",
                src_path.display()
            );

            let ffprobe = settings::resolve_tool_executable("ffprobe");
            let validation = validate_media_ffprobe(&ffprobe, &src_path)
                .await
                .map_err(|err| {
                    anyhow::anyhow!(
                        "Файл {} не прошёл проверку ffprobe (должен содержать видео/аудио и звук): {err:#}",
                        src_path.display()
                    )
                })?;
            ensure!(
                validation.audio_streams > 0,
                "В файле {} не найдена аудиодорожка",
                src_path.display()
            );

            let job = find_job(&state, job_id.clone()).await?;
            let dir = job_dir(&job)?.to_owned();
            fs::create_dir_all(&dir)?;
            let mut manifest = read_or_default_manifest(&dir, &job)?;

            let missing_ep = match episode_number {
                Some(ep) => ep,
                None => missing_or_first_episode(&state, &job, Some(&manifest)).await?,
            };
            let donor_cache_dir = state.settings.donor_cache_dir();
            let target_dir = donor_cache_dir.join(studio_slug(&job.studio));
            fs::create_dir_all(&target_dir)?;
            let ext = src_path
                .extension()
                .and_then(|e| e.to_str())
                .filter(|e| !e.is_empty())
                .unwrap_or("mkv");
            let cached_target = target_dir.join(format!("ep_{missing_ep:04}.{ext}"));

            let stored_donor_path = if src_path == cached_target {
                cached_target
            } else {
                let _ = fs::remove_file(&cached_target);
                if fs::hard_link(&src_path, &cached_target).is_ok() {
                    cached_target
                } else {
                    tokio::fs::copy(&src_path, &cached_target).await?;
                    cached_target
                }
            };

            let scope = app.asset_protocol_scope();
            let _ = scope.allow_directory(&donor_cache_dir, true);
            if let Some(parent) = src_path.parent() {
                let _ = scope.allow_directory(parent, false);
            }

            finalize_donor_attachment(&app, &state, &job, &dir, &mut manifest, missing_ep, stored_donor_path).await
        }
        .await,
    )
}

#[tauri::command]
async fn probe_donor_url(
    state: State<'_, Dashboard>,
    url: String,
    episode_number: Option<u32>,
    studio: Option<String>,
) -> BridgeResult<DonorUrlProbeResult> {
    bridge(
        async {
            let ext_settings = state.settings.extended_snapshot();
            let http_opts = ext_settings.http_options();
            let resolver = DonorResolver::new(DonorResolverConfig {
                ffmpeg: settings::resolve_tool_executable("ffmpeg"),
                ffprobe: settings::resolve_tool_executable("ffprobe"),
                ..DonorResolverConfig::default()
            })?;
            Ok(resolver
                .probe_url(
                    &url,
                    episode_number.unwrap_or(1),
                    studio.as_deref().unwrap_or(""),
                    Some(&http_opts),
                )
                .await)
        }
        .await,
    )
}

#[tauri::command]
async fn attach_url_donor(
    app: tauri::AppHandle,
    state: State<'_, Dashboard>,
    job_id: String,
    url: String,
    selected_stream_url: Option<String>,
    selected_referer: Option<String>,
    episode_number: Option<u32>,
) -> BridgeResult<donor_check::JobDonorsCheckResult> {
    bridge(
        async {
            let trimmed_url = url.trim().to_owned();
            ensure!(
                trimmed_url.starts_with("http://") || trimmed_url.starts_with("https://"),
                "Укажите корректную HTTP/HTTPS-ссылку на видео, плейлист .m3u8 или страницу плеера"
            );

            let job = find_job(&state, job_id.clone()).await?;
            let dir = job_dir(&job)?.to_owned();
            fs::create_dir_all(&dir)?;
            let mut manifest = read_or_default_manifest(&dir, &job)?;
            manifest.metadata.insert("donor_attached_url".into(), true.into());

            let ext_settings = state.settings.extended_snapshot();
            let http_opts = ext_settings.http_options();
            let donor_cache_dir = state.settings.donor_cache_dir();
            fs::create_dir_all(&donor_cache_dir)?;

            let resolver = DonorResolver::new(DonorResolverConfig {
                ffmpeg: settings::resolve_tool_executable("ffmpeg"),
                ffprobe: settings::resolve_tool_executable("ffprobe"),
                stall_timeout: Duration::from_secs(180),
                validate_ffprobe: true,
                ..DonorResolverConfig::default()
            })?;

            let all_eps = runner::resolve_episode_numbers_from_repo(
                &state.root,
                &state.repository,
                &job.episode_id,
            )
            .await
            .unwrap_or_else(|_| vec![1]);

            let is_template = trimmed_url.contains("{ep") || trimmed_url.contains("{episode");
            let missing_ep = match episode_number {
                Some(ep) => ep,
                None => missing_or_first_episode(&state, &job, Some(&manifest)).await?,
            };

            if !is_template
                && let Some(stream) = selected_stream_url
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| s.starts_with("http://") || s.starts_with("https://"))
            {
                let emit_app = app.clone();
                let emit_job = job_id.clone();
                let mut last_emit = std::time::Instant::now() - Duration::from_secs(2);
                let resolved = resolver
                    .download_explicit_stream(
                        missing_ep,
                        &job.studio,
                        &donor_cache_dir,
                        stream,
                        selected_referer.as_deref().or(Some(trimmed_url.as_str())),
                        Some(&http_opts),
                        &mut |dl| {
                            if last_emit.elapsed() >= Duration::from_millis(250)
                                || dl.total_bytes.is_some_and(|t| dl.downloaded_bytes >= t)
                            {
                                last_emit = std::time::Instant::now();
                                let _ = emit_app.emit_to(
                                    "main",
                                    "donor-recovery-progress",
                                    serde_json::json!({
                                        "job_id": emit_job,
                                        "episode_number": missing_ep,
                                        "downloaded_bytes": dl.downloaded_bytes,
                                        "total_bytes": dl.total_bytes,
                                    }),
                                );
                            }
                        },
                    )
                    .await?;
                return finalize_donor_attachment(
                    &app,
                    &state,
                    &job,
                    &dir,
                    &mut manifest,
                    missing_ep,
                    resolved.path,
                )
                .await;
            }

            let targets: Vec<u32> = if is_template {
                manifest.metadata.insert(
                    "donor_url_template".into(),
                    serde_json::Value::String(trimmed_url.clone()),
                );
                all_eps
            } else {
                vec![missing_ep]
            };

            let mut primary_path = None;
            for target_ep in targets {
                let emit_app = app.clone();
                let emit_job = job_id.clone();
                let mut last_emit = std::time::Instant::now() - Duration::from_secs(2);
                let resolved = resolver
                    .resolve_and_download_direct_url(
                        target_ep,
                        &job.studio,
                        &donor_cache_dir,
                        &trimmed_url,
                        Some(&http_opts),
                        &mut |dl| {
                            if last_emit.elapsed() >= Duration::from_millis(250)
                                || dl.total_bytes.is_some_and(|t| dl.downloaded_bytes >= t)
                            {
                                last_emit = std::time::Instant::now();
                                let _ = emit_app.emit_to(
                                    "main",
                                    "donor-recovery-progress",
                                    serde_json::json!({
                                        "job_id": emit_job,
                                        "episode_number": target_ep,
                                        "downloaded_bytes": dl.downloaded_bytes,
                                        "total_bytes": dl.total_bytes,
                                    }),
                                );
                            }
                        },
                    )
                    .await?;
                if target_ep == missing_ep || primary_path.is_none() {
                    primary_path = Some(resolved.path);
                }
            }

            let primary_path = primary_path.context("Не удалось скачать донора по ссылке")?;
            finalize_donor_attachment(&app, &state, &job, &dir, &mut manifest, missing_ep, primary_path).await
        }
        .await,
    )
}

fn read_or_default_manifest(_dir: &Path, job: &QueuedJob) -> Result<Manifest> {
    if let Some(m) = runner::read_json::<Manifest>(&job.manifest_path)? {
        return Ok(m);
    }
    let now = chrono::Utc::now();
    Ok(Manifest {
        job_id: job.event.job_id.clone(),
        metadata: Default::default(),
        source_paths: Default::default(),
        stage: job.event.stage.name().into(),
        status: JobStatus::Pending,
        artifacts: Default::default(),
        created_at: now,
        updated_at: now,
    })
}

async fn missing_or_first_episode(
    state: &Dashboard,
    job: &QueuedJob,
    manifest: Option<&Manifest>,
) -> Result<u32> {
    if let Some(ep) = manifest
        .and_then(|m| m.metadata.get("needs_donor"))
        .and_then(|v| v.get("episode_number"))
        .and_then(|n| n.as_u64())
        .and_then(|n| u32::try_from(n).ok())
    {
        return Ok(ep);
    }
    let eps = runner::resolve_episode_numbers_from_repo(
        &state.root,
        &state.repository,
        &job.episode_id,
    )
    .await?;
    eps.into_iter().next().context("Missing episode mapping")
}

async fn finalize_donor_attachment(
    app: &tauri::AppHandle,
    state: &Dashboard,
    job: &QueuedJob,
    dir: &Path,
    manifest: &mut Manifest,
    _attached_ep: u32,
    donor_path: PathBuf,
) -> Result<donor_check::JobDonorsCheckResult> {
    let one_pace_path = resolve_preserved_one_pace(state, job, manifest).await;
    manifest.source_paths.insert("donor".into(), donor_path);
    manifest.metadata.remove("leased_donor_episodes");
    if let Some(op) = &one_pace_path {
        manifest.source_paths.insert("one_pace".into(), op.clone());
    }
    runner::persist_manifest(dir, &job.manifest_path, manifest)?;

    let check = donor_check::check_job_donors_inner(state, job).await?;
    if check.can_link_and_resume {
        return donor_check::link_cached_donors_inner(Some(app), state, job).await;
    }

    if let Some(&next_missing) = check.missing_episodes.first() {
        let missing_label = check
            .missing_episodes
            .iter()
            .map(|ep| format!("EP {ep}"))
            .collect::<Vec<_>>()
            .join(", ");
        let updated_missing = MissingDonorInfo {
            job_id: job.event.job_id.clone(),
            episode_id: job.episode_id.clone(),
            episode_number: next_missing,
            studio: job.studio.clone(),
            reason: format!("Не все доноры готовы ({missing_label})"),
        };
        if let Ok(val) = serde_json::to_value(&updated_missing) {
            manifest.metadata.insert("needs_donor".into(), val);
        }
        runner::persist_manifest(dir, &job.manifest_path, manifest)?;
    }

    let _ = app.emit_to("main", "pipeline-refresh", ());
    Ok(check)
}

async fn resolve_preserved_one_pace(
    state: &Dashboard,
    job: &QueuedJob,
    manifest: &Manifest,
) -> Option<PathBuf> {
    if let Some(op) = manifest.source_paths.get("one_pace")
        && op.is_file()
    {
        return Some(op.clone());
    }
    if let Ok(cache) = MediaCacheManager::open(&state.settings.cache_dir(), state.repository.clone()).await
        && let Ok(job_sources) = cache.job_sources(&job.event.job_id).await
    {
        let candidate = job_sources.path().join("one_pace.mkv");
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

#[tauri::command]
async fn pause_job(job_id: String, state: State<'_, Dashboard>) -> BridgeResult<()> {
    bridge(
        state
            .pipeline
            .pause(&job_id)
            .await
            .context("Could not pause job"),
    )
}

#[tauri::command]
async fn delete_job(job_id: String, state: State<'_, Dashboard>) -> BridgeResult<()> {
    let _edit = state.qa_edit.lock().await;
    bridge(state.pipeline.delete_job(&job_id).await.map_err(Into::into))
}

#[tauri::command]
async fn retry_job(
    job_id: String,
    state: State<'_, Dashboard>,
    player: State<'_, player::Player>,
) -> BridgeResult<()> {
    bridge(
        async {
            let job = find_job(&state, job_id.clone()).await?;
            if job.event.status == JobStatus::NeedsReview {
                let _edit = state.qa_edit.lock().await;
                player.suspend_for_rebuild(&job_id).await?;
                if let Err(error) = trigger_audio_rebuild(&state, &job_id).await {
                    let fallback = resolve_playable_final_mkv(&state, &job).await.ok();
                    let _ = player.reload_after_rebuild(&job_id, fallback).await;
                    return Err(error);
                }
            } else {
                state.pipeline.resume(&job_id).await?;
                state.wake.notify_one();
            }
            Ok(())
        }
        .await,
    )
}

#[derive(Clone, Serialize)]
pub(crate) struct QaFinding {
    stage: String,
    code: String,
    message: String,
    timestamp_ms: Option<u64>,
}

impl From<StoredQaIssue> for QaFinding {
    fn from(issue: StoredQaIssue) -> Self {
        Self {
            stage: issue.stage,
            code: issue.code,
            message: issue.message,
            timestamp_ms: issue.timestamp_ms,
        }
    }
}

#[derive(Serialize)]
struct TimelineSpan {
    kind: &'static str,
    start_ms: u64,
    end_ms: u64,
    donor_file: Option<String>,
    src_start_ms: Option<u64>,
    src_end_ms: Option<u64>,
    confidence: Option<f64>,
    manual_offset_ms: Option<i64>,
}

#[derive(Clone, Serialize)]
pub(crate) struct CutBoundaryView {
    cut_index: usize,
    raw_ms: u64,
    refined_ms: Option<u64>,
    min_nudge_ms: i64,
    max_nudge_ms: i64,
    outgoing_kind: &'static str,
    incoming_kind: &'static str,
    risky: bool,
    risk_reason: Option<String>,
    pre_rms_50ms: Option<f64>,
    post_rms_50ms: Option<f64>,
}

#[derive(Serialize)]
pub(crate) struct TimelineMarker {
    pub id: String,
    pub stage: String,
    pub code: String,
    pub message: String,
    pub timestamp_ms: u64,
    pub cut_index: Option<usize>,
    pub pre_rms_50ms: Option<f64>,
    pub post_rms_50ms: Option<f64>,
}

#[derive(Serialize)]
struct QaArtifactsView {
    final_mkv: bool,
    qa_reel: bool,
    match_plot: bool,
    cuts_contact_sheet: bool,
}

#[derive(Serialize)]
struct QaView {
    job_id: String,
    title: String,
    status: JobStatus,
    queue_state: QueueState,
    rebuilding: bool,
    duration_ms: u64,
    calibrated_global_offset_ms: f64,
    manual_global_offset_ms: i64,
    spans: Vec<TimelineSpan>,
    markers: Vec<TimelineMarker>,
    reviewed_risks: BTreeSet<u64>,
    cuts: Vec<CutBoundaryView>,
    artifacts: QaArtifactsView,
    report: Option<AuditReport>,
    issues: Vec<QaFinding>,
}

#[derive(Clone, Serialize)]
struct HighlightMarkerEvent {
    job_id: String,
    marker_ms: u64,
    marker_id: Option<String>,
}

#[derive(Deserialize)]
struct CutNudge {
    cut_index: usize,
    delta_ms: i64,
}

#[derive(Deserialize)]
struct EdlAdjustments {
    global_offset_delta_ms: i64,
    nudges: Vec<CutNudge>,
}

#[derive(Deserialize, Serialize)]
struct EditableEdl {
    #[serde(flatten)]
    edl: Edl,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    fixed_cut_indices: BTreeSet<usize>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    transcribed_phrases: bool,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    reviewed_risks: BTreeSet<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    audio_leveling: Option<audio_engine::assembly::Leveling>,
}

const TIMELINE_SAVE_KEY: &str = "timeline_save";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
enum TimelineSave {
    ExistingAudio,
    Mix,
    Rebuild,
}

fn same_mix_layout(left: &[EdlSegment], right: &[EdlSegment]) -> bool {
    left.len() == right.len() && left.iter().zip(right).all(|(left, right)| {
        if left == right {
            return true;
        }
        let mut left = left.clone();
        left.text.clone_from(&right.text);
        left.ducking_db = right.ducking_db;
        left == *right
    })
}

fn timeline_save_kind(edited: &Edl, rendered: &Edl) -> TimelineSave {
    if !same_mix_layout(&edited.segments, &rendered.segments) {
        return TimelineSave::Rebuild;
    }
    let unity = |points: &[EnvelopePoint]| points.iter().all(|point| point.gain == 1.0);
    let same_envelope = edited.jp_volume_envelope == rendered.jp_volume_envelope
        || (unity(&edited.jp_volume_envelope) && unity(&rendered.jp_volume_envelope));
    if same_envelope && edited.segments.iter().zip(&rendered.segments)
        .all(|(left, right)| left.ducking_db == right.ducking_db)
    {
        TimelineSave::ExistingAudio
    } else {
        TimelineSave::Mix
    }
}

#[tauri::command]
async fn inspect_qa(
    job_id: String,
    state: State<'_, Dashboard>,
    player: State<'_, player::Player>,
) -> BridgeResult<QaView> {
    bridge(build_qa_view(&state, &player, job_id).await)
}

#[tauri::command]
async fn get_player_timeline_data(
    job_id: String,
    app: tauri::AppHandle,
    state: State<'_, Dashboard>,
    player: State<'_, player::Player>,
) -> BridgeResult<timeline::PlayerTimelineData> {
    bridge(
        async {
            let progress = timeline::Progress::new(&app, &job_id, "load");
            progress.emit(0, "Чтение таймлайна", "CPU");
            let job = find_job(&state, job_id.clone()).await?;
            let dir = job_dir(&job)?;
            let manifest: Option<Manifest> = runner::read_json(&job.manifest_path)?;
            let started = std::time::Instant::now();
            let view = build_qa_view(&state, &player, job_id.clone()).await?;
            let edl = load_display_edl(dir, manifest.as_ref())?;
            let markers = timeline::merge_markers(
                &view.issues,
                runner::read_json(&dir.join(SAFE_CUT_QA_FILE))?.as_ref(),
                &view.cuts,
            );
            let mut data = job_logs::STAGE_LOG.scope(job_logs::JobLog::new(&job), timeline::load_timeline_data_with_progress(
                job_id.clone(),
                dir,
                manifest.as_ref(),
                edl.as_ref(),
                view.duration_ms,
                markers,
                Some(&progress),
            ))
            .await?;
            let document: Option<EditableEdl> = runner::read_json(&raw_edl_path(dir, manifest.as_ref()))?;
            data.reviewed_risks = view.reviewed_risks;
            let rendered_leveling = manifest.as_ref().and_then(|item| item.metadata.get("rendered_audio_leveling"))
                .and_then(|value| serde_json::from_value(value.clone()).ok());
            data.audio_leveling = document.and_then(|doc| doc.audio_leveling)
                .or(rendered_leveling)
                .unwrap_or_else(|| if view.artifacts.final_mkv {
                    audio_engine::assembly::Leveling::Off
                } else {
                    state.settings.extended_snapshot().audio_leveling
                });
            job_logs::JobLog::new(&job).write(job_logs::LogLevel::Info, job_logs::LogSource::Pipeline,
                &format!("Загрузка QA и таймлайна: {} мс", started.elapsed().as_millis()));
            progress.emit(100, "Таймлайн готов", "CPU");
            Ok(data)
        }
        .await,
    )
}

#[tauri::command]
async fn transcribe_timeline_range(
    job_id: String,
    start_ms: u64,
    end_ms: u64,
    app: tauri::AppHandle,
    state: State<'_, Dashboard>,
) -> BridgeResult<()> {
    bridge(timeline::transcribe(&app, &state, &job_id, Some((start_ms, end_ms))).await)
}

#[tauri::command]
async fn transcribe_full_episode(
    job_id: String,
    app: tauri::AppHandle,
    state: State<'_, Dashboard>,
) -> BridgeResult<()> {
    bridge(timeline::transcribe(&app, &state, &job_id, None).await)
}

#[tauri::command]
async fn audit_timeline_cuts(
    job_id: String,
    cuts: Vec<[EdlSegment; 2]>,
    state: State<'_, Dashboard>,
) -> BridgeResult<Vec<Vec<CutAssessment>>> {
    bridge(async {
        let job = find_job(&state, job_id).await?;
        let dir = job_dir(&job)?;
        let manifest: Manifest = runner::read_json(&job.manifest_path)?
            .context("The job manifest is unavailable")?;
        let reference = manifest.source_paths.get("one_pace")
            .map(|path| core_types::resolve_job_file(dir, path))
            .filter(|path| path.is_file())
            .unwrap_or_else(|| dir.join(FINAL_MKV_FILE));
        let hint = |key: &str| manifest.metadata.get(key)
            .and_then(serde_json::Value::as_u64)
            .and_then(|value| u32::try_from(value).ok());
        let mut options = audio_engine::CalibrationOptions {
            ffmpeg: settings::resolve_tool_executable("ffmpeg"),
            ffprobe: settings::resolve_tool_executable("ffprobe"),
            reference_japanese_stream: hint("reference_audio_stream"),
            ..Default::default()
        };
        let mut results = Vec::with_capacity(cuts.len());
        let fixed = BTreeSet::from([0]);
        for pair in cuts {
            let mut edl = Edl {
                segments: normalize_edited_segments(Vec::from(pair)),
                ..Default::default()
            };
            validate_edl(&edl)?;
            edl.resolve_donors(dir);
            for segment in &edl.segments {
                if let EdlSegmentKind::Match { donor_file, .. } = &segment.kind {
                    options.donor_streams.entry(donor_file.clone()).or_insert(audio_engine::DonorStreams {
                        russian: hint("donor_ru_stream"),
                        japanese: None,
                    });
                }
            }
            let (_, report) = audio_engine::safe_cut::refine_cuts_with_fixed_boundaries(
                &edl, &reference, &options, &fixed
            ).await?;
            results.push(report.cuts);
        }
        Ok(results)
    }.await)
}

#[tauri::command]
async fn preview_edl_edit(
    job_id: String,
    center_ms: u64,
    segments: Vec<EdlSegment>,
    jp_volume_envelope: Option<Vec<EnvelopePoint>>,
    audio_leveling: Option<audio_engine::assembly::Leveling>,
    app: tauri::AppHandle,
    state: State<'_, Dashboard>,
) -> BridgeResult<timeline::PreviewSliceView> {
    bridge(
        async {
            let job = find_job(&state, job_id.clone()).await?;
            let dir = job_dir(&job)?.canonicalize()?;
            let _render = state.preview_render.lock().await;
            let progress = timeline::Progress::new(&app, &job_id, "preview");
            progress.emit(0, "Подготовка прослушивания", "CPU");
            let normalized = normalize_edited_segments(segments);
            let normalized_envelope = jp_volume_envelope
                .map(|points| core_types::normalize_jp_volume_envelope(&points));
            let preview_options = audio_engine::CalibrationOptions {
                ffmpeg: settings::resolve_tool_executable("ffmpeg"),
                ffprobe: settings::resolve_tool_executable("ffprobe"),
                ..Default::default()
            };
            let isolates_voice = normalized.iter().any(|segment| {
                segment.isolate_vocals
                    && segment.dst_start_ms < center_ms.saturating_add(4_000)
                    && segment.dst_end_ms > center_ms.saturating_sub(4_000)
            });
            progress.emit(15, if isolates_voice { "Подготовка дорожки с выделением голоса" } else { "Сведение аудио" }, "CPU");
            let slice = render_edl_preview_slice_leveled(
                &dir,
                center_ms,
                8_000,
                Some(normalized),
                normalized_envelope,
                audio_leveling.unwrap_or_default(),
                &preview_options,
            )
                .await
                .context("Failed to render EDL preview snippet")?;
            let slice_path = slice.path
                .canonicalize()
                .context("Preview slice artifact is unavailable")?;
            ensure!(
                slice_path.starts_with(&dir) && slice_path.is_file(),
                "Invalid preview slice path"
            );
            let payload = timeline::PreviewSliceView {
                job_id: job_id.clone(),
                path: slice_path,
                center_ms,
                window_ms: slice.duration_ms,
                preview_offset_ms: slice.offset_ms,
                total_duration_ms: slice.total_duration_ms,
            };
            write_json_atomic(&dir, &dir.join("preview_timeline.json"), &payload)?;
            let provider = audio_engine::vocal_separation::active_inference_provider();
            progress.emit(100, "Аудио готово", if isolates_voice { &provider } else { "CPU" });
            Ok(payload)
        }
        .await,
    )
}

#[tauri::command]
async fn get_preview_timeline(
    job_id: String,
    state: State<'_, Dashboard>,
) -> BridgeResult<Option<timeline::PreviewSliceView>> {
    bridge(async {
        let job = find_job(&state, job_id).await?;
        let dir = job_dir(&job)?.canonicalize()?;
        let metadata: Option<timeline::PreviewSliceView> = runner::read_json(&dir.join("preview_timeline.json"))?;
        Ok(metadata.filter(|view| latest_preview_slice(&dir).is_ok_and(|path| path == view.path)))
    }.await)
}

#[tauri::command]
async fn apply_edl_and_rebuild(
    job_id: String,
    segments: Vec<EdlSegment>,
    approve_after: bool,
    jp_volume_envelope: Option<Vec<EnvelopePoint>>,
    reviewed_risks: Option<BTreeSet<u64>>,
    audio_leveling: Option<audio_engine::assembly::Leveling>,
    state: State<'_, Dashboard>,
    player: State<'_, player::Player>,
) -> BridgeResult<bool> {
    bridge(
        async {
            let started = std::time::Instant::now();
            let _edit = state.qa_edit.lock().await;
            let job = find_job(&state, job_id.clone()).await?;
            ensure!(
                matches!(
                    job.event.queue_state,
                    QueueState::Finished | QueueState::Paused
                ) && job.event.status != JobStatus::Running,
                "Дождитесь завершения текущей операции"
            );
            let dir = job_dir(&job)?;
            let original_manifest = fs::read(&job.manifest_path)?;
            let mut manifest: Manifest = serde_json::from_slice(&original_manifest)?;
            let raw_edl_path = raw_edl_path(dir, Some(&manifest))
                .canonicalize()
                .context("Не найден edl.json")?;
            ensure!(raw_edl_path.starts_with(dir.canonicalize()?), "Некорректный путь edl.json");
            let original = fs::read(&raw_edl_path)?;
            let previous: EditableEdl = serde_json::from_slice(&original)?;
            let mut edl = Edl {
                segments: normalize_edited_segments(segments),
                jp_volume_envelope: jp_volume_envelope.as_deref()
                    .map(core_types::normalize_jp_volume_envelope)
                    .unwrap_or_else(|| previous.edl.jp_volume_envelope.clone()),
            };
            edl.resolve_donors(dir);
            validate_edl(&edl)?;

            let mut plan = TimelineSave::Rebuild;
            if dir.join(FINAL_MKV_FILE).is_file()
                && let Some(mut rendered) = read_refined_edl(dir)?
            {
                rendered.resolve_donors(dir);
                rendered.segments = normalize_edited_segments(rendered.segments);
                rendered.jp_volume_envelope =
                    core_types::normalize_jp_volume_envelope(&rendered.jp_volume_envelope);
                plan = timeline_save_kind(&edl, &rendered);
            }
            let rendered_leveling = manifest.metadata.get("rendered_audio_leveling")
                .and_then(|value| serde_json::from_value(value.clone()).ok())
                .unwrap_or_default();
            let audio_leveling = audio_leveling.or(previous.audio_leveling);
            if dir.join(FINAL_MKV_FILE).is_file()
                && !manifest.metadata.contains_key(TIMELINE_SAVE_KEY)
                && let Some(displayed) = load_display_edl(dir, Some(&manifest))?
            {
                let display_plan = timeline_save_kind(&edl, &displayed);
                if display_plan != TimelineSave::Rebuild { plan = display_plan; }
            }
            if plan == TimelineSave::ExistingAudio && audio_leveling.is_some_and(|mode| mode != rendered_leveling) {
                plan = TimelineSave::Mix;
            }
            // Approval consumes the existing audit result for a metadata-only edit.
            if approve_after && plan == TimelineSave::ExistingAudio && !dir.join(REPORT_FILE).is_file() {
                plan = TimelineSave::Mix;
            }
            let fixed_cut_indices = (0..edl.segments.len().saturating_sub(1)).collect();
            let document = EditableEdl {
                edl,
                fixed_cut_indices,
                transcribed_phrases: previous.transcribed_phrases && plan != TimelineSave::Rebuild,
                reviewed_risks: reviewed_risks.unwrap_or(previous.reviewed_risks),
                audio_leveling,
            };
            let updated = serde_json::to_vec_pretty(&document)?;
            let log = job_logs::JobLog::new(&job);

            let persist_edl = || -> Result<()> {
                let started = std::time::Instant::now();
                write_atomic(dir, &raw_edl_path, &updated)?;
                log.write(job_logs::LogLevel::Info, job_logs::LogSource::Pipeline,
                    &format!("Атомарная запись edl.json: {} мс", started.elapsed().as_millis()));
                Ok(())
            };
            if plan == TimelineSave::ExistingAudio && !approve_after {
                persist_edl()?;
                log.write(job_logs::LogLevel::Info, job_logs::LogSource::Pipeline,
                    &format!("Правки сохранены без пересборки: {} мс", started.elapsed().as_millis()));
                return Ok(false);
            }

            manifest.metadata.insert(TIMELINE_SAVE_KEY.into(), serde_json::to_value(plan)?);
            if approve_after {
                manifest.metadata.insert("approve_after_rebuild".into(), serde_json::Value::Bool(true));
            } else {
                manifest.metadata.remove("approve_after_rebuild");
            }
            let rebuild = async {
                persist_edl()?;
                if plan != TimelineSave::ExistingAudio {
                    player.suspend_for_rebuild(&job_id).await?;
                }
                write_json_atomic(dir, &job.manifest_path, &manifest)?;
                trigger_audio_rebuild(&state, &job_id).await
            };
            if let Err(error) = rebuild.await {
                let restore_edl = write_atomic(dir, &raw_edl_path, &original);
                let restore_manifest = write_atomic(dir, &job.manifest_path, &original_manifest);
                let fallback = resolve_playable_final_mkv(&state, &job).await.ok();
                let _ = player.reload_after_rebuild(&job_id, fallback).await;
                restore_edl.context("Could not restore edl.json after scheduling failed")?;
                restore_manifest.context("Could not restore manifest after scheduling failed")?;
                return Err(error);
            }
            log.write(job_logs::LogLevel::Info, job_logs::LogSource::Pipeline,
                &format!("Правки сохранены, экспорт поставлен в очередь: {} мс", started.elapsed().as_millis()));
            Ok(plan != TimelineSave::ExistingAudio)
        }
        .await,
    )
}

#[tauri::command]
async fn qa_artifact_image(
    job_id: String,
    kind: String,
    state: State<'_, Dashboard>,
) -> BridgeResult<String> {
    bridge(
        async {
            let job = find_job(&state, job_id).await?;
            let dir = job_dir(&job)?.canonicalize()?;
            let manifest: Option<Manifest> = runner::read_json(&job.manifest_path)?;
            let edl = load_display_edl(&dir, manifest.as_ref())?;

            let (filename, mime) = match kind.as_str() {
                "match_plot" => {
                    let plot_path = dir.join(MATCH_PLOT_FILE);
                    if !plot_path.is_file() {
                        let edl = edl.as_ref().context("EDL is unavailable for match plot")?;
                        generate_match_plot(edl, &dir)
                            .context("Could not render match_plot.png")?;
                    }
                    (MATCH_PLOT_FILE, "image/png")
                }
                "cuts_contact_sheet" => {
                    let sheet_path = dir.join(CUTS_CONTACT_SHEET_FILE);
                    if !sheet_path.is_file() {
                        let edl = edl
                            .as_ref()
                            .context("EDL is unavailable for cuts contact sheet")?;
                        let one_pace = manifest
                            .as_ref()
                            .and_then(|item| item.source_paths.get("one_pace"))
                            .filter(|path| path.is_file())
                            .context("Reference One Pace media is unavailable for contact sheet")?;
                        generate_cuts_contact_sheet(
                            edl,
                            one_pace,
                            &dir,
                            &ContactSheetOptions::default(),
                        )
                        .await
                        .context("Could not render cuts_contact_sheet.jpg")?;
                    }
                    (CUTS_CONTACT_SHEET_FILE, "image/jpeg")
                }
                _ => bail!("Unsupported QA visual artifact"),
            };

            let target = dir
                .join(filename)
                .canonicalize()
                .with_context(|| format!("{filename} is unavailable"))?;
            if !target.starts_with(&dir) || !target.is_file() {
                bail!("Invalid QA artifact path");
            }
            let bytes = tokio::fs::read(&target).await?;
            Ok(format!("data:{mime};base64,{}", encode_base64(&bytes)))
        }
        .await,
    )
}

#[tauri::command]
async fn open_job_folder(job_id: String, state: State<'_, Dashboard>) -> BridgeResult<()> {
    bridge(
        async {
            let job = find_job(&state, job_id.clone()).await?;
            let jobs_root = state.settings.jobs_dir();
            let dir = resolve_job_folder_target(
                &state.root,
                &jobs_root,
                Some(&job.manifest_path),
                &job_id,
            )?;
            open_directory_in_explorer(&dir)
        }
        .await,
    )
}

#[tauri::command]
async fn open_output_folder(state: State<'_, Dashboard>) -> BridgeResult<()> {
    bridge(
        async {
            let output_root = state.settings.output_dir();
            tokio::fs::create_dir_all(&output_root).await?;
            let target = canonicalize_for_explorer(&output_root)?;
            open_directory_in_explorer(&target)
        }
        .await,
    )
}

#[tauri::command]
async fn play_job(
    job_id: String,
    app: tauri::AppHandle,
    state: State<'_, Dashboard>,
    player: State<'_, player::Player>,
) -> BridgeResult<()> {
    bridge(
        open_job_media(
            &app,
            &state,
            &player,
            job_id,
            player::MediaKind::FinalMkv,
            None,
        )
        .await,
    )
}

#[tauri::command]
async fn play_qa_reel(
    job_id: String,
    app: tauri::AppHandle,
    state: State<'_, Dashboard>,
    player: State<'_, player::Player>,
) -> BridgeResult<()> {
    bridge(
        open_job_media(
            &app,
            &state,
            &player,
            job_id,
            player::MediaKind::QaReel,
            None,
        )
        .await,
    )
}

#[tauri::command]
async fn seek_job_marker(
    job_id: String,
    marker_ms: u64,
    marker_id: Option<String>,
    app: tauri::AppHandle,
    state: State<'_, Dashboard>,
    player: State<'_, player::Player>,
) -> BridgeResult<()> {
    bridge(
        async {
            let seek_seconds = marker_ms.saturating_sub(2_000) as f64 / 1_000.0;
            open_job_media(
                &app,
                &state,
                &player,
                job_id.clone(),
                player::MediaKind::FinalMkv,
                Some(player::MarkerSeek {
                    seconds: seek_seconds,
                    id: marker_id.clone(),
                }),
            )
            .await?;
            let payload = HighlightMarkerEvent {
                job_id,
                marker_ms,
                marker_id,
            };
            let _ = app.emit_to("player", "player-highlight-marker", &payload);
            let _ = app.emit_to("main", "player-highlight-marker", &payload);
            Ok(())
        }
        .await,
    )
}

#[tauri::command]
async fn apply_edl_adjustments(
    job_id: String,
    adjustments: EdlAdjustments,
    state: State<'_, Dashboard>,
    player: State<'_, player::Player>,
) -> BridgeResult<QaView> {
    bridge(
        async {
            let _edit = state.qa_edit.lock().await;
            let job = find_job(&state, job_id.clone()).await?;
            ensure!(
                matches!(
                    job.event.queue_state,
                    QueueState::Finished | QueueState::Paused
                ) && job.event.status != JobStatus::Running,
                "Wait for the job to finish or pause before rebuilding audio"
            );
            let dir = job_dir(&job)?;
            let manifest: Option<Manifest> = runner::read_json(&job.manifest_path)?;
            let raw_edl_path = raw_edl_path(dir, manifest.as_ref())
                .canonicalize()
                .context("edl.json is unavailable")?;
            ensure!(
                raw_edl_path.starts_with(dir.canonicalize()?),
                "Invalid editable EDL path"
            );
            let original = fs::read(&raw_edl_path)?;
            let mut document: EditableEdl = serde_json::from_slice(&original)?;
            if !document.transcribed_phrases
                && (adjustments.global_offset_delta_ms != 0
                    || adjustments.nudges.iter().any(|nudge| nudge.delta_ms != 0))
            {
                if let Some(refined) = read_refined_edl(dir)? {
                    ensure!(
                        same_segment_sequence(&document.edl, &refined),
                        "The rendered EDL is stale for this job"
                    );
                    document.edl = refined;
                }
            }
            validate_edl(&document.edl)?;
            let mut submitted = BTreeSet::new();

            for nudge in &adjustments.nudges {
                if nudge.delta_ms == 0 {
                    continue;
                }
                ensure!(
                    (-500..=500).contains(&nudge.delta_ms),
                    "Cut boundary nudge must be between -500ms and +500ms"
                );
                ensure!(
                    nudge.cut_index < document.edl.segments.len().saturating_sub(1),
                    "Cut index {} is out of range",
                    nudge.cut_index
                );
                ensure!(
                    submitted.insert(nudge.cut_index),
                    "Cut {} is listed more than once",
                    nudge.cut_index
                );
                let (left_slice, right_slice) =
                    document.edl.segments.split_at_mut(nudge.cut_index + 1);
                apply_cut_nudge(
                    &mut left_slice[nudge.cut_index],
                    &mut right_slice[0],
                    nudge.delta_ms,
                )?;
                document.fixed_cut_indices.insert(nudge.cut_index);
            }

            if adjustments.global_offset_delta_ms != 0 {
                // A global timing adjustment changes source reads, not the
                // destination cut positions the operator is reviewing.
                document
                    .fixed_cut_indices
                    .extend(0..document.edl.segments.len().saturating_sub(1));
                for segment in &mut document.edl.segments {
                    if let EdlSegmentKind::Match {
                        manual_offset_ms, ..
                    } = &mut segment.kind
                    {
                        let updated = manual_offset_ms
                            .unwrap_or(0)
                            .checked_add(adjustments.global_offset_delta_ms)
                            .context("Global manual offset overflow")?;
                        *manual_offset_ms = (updated != 0).then_some(updated);
                    }
                }
            }

            ensure!(
                !submitted.is_empty() || adjustments.global_offset_delta_ms != 0,
                "No EDL adjustments were supplied"
            );
            validate_edl(&document.edl)?;
            let updated = serde_json::to_vec_pretty(&document)?;

            player.suspend_for_rebuild(&job_id).await?;
            let rebuild = async {
                write_atomic(dir, &raw_edl_path, &updated)?;
                if let Err(error) = trigger_audio_rebuild(&state, &job_id).await {
                    write_atomic(dir, &raw_edl_path, &original)
                        .context("Could not restore edl.json after scheduling failed")?;
                    return Err(error);
                }
                Ok(())
            };
            if let Err(error) = rebuild.await {
                let fallback = resolve_playable_final_mkv(&state, &job).await.ok();
                let _ = player.reload_after_rebuild(&job_id, fallback).await;
                return Err(error);
            }
            build_qa_view(&state, &player, job_id).await
        }
        .await,
    )
}

async fn trigger_audio_rebuild(state: &Dashboard, job_id: &str) -> Result<()> {
    for attempt in 0..15 {
        match state.pipeline.rebuild_audio_only(job_id).await {
            Ok(()) => {
                state.wake.notify_one();
                return Ok(());
            }
            Err(PipelineError::WorkerBusy) if attempt < 14 => {
                tokio::time::sleep(Duration::from_millis(200)).await;
            }
            Err(error) => return Err(error).context("Could not queue audio-only rebuild"),
        }
    }
    bail!("Pipeline worker is busy; try rebuilding again in a moment")
}

async fn open_job_media(
    app: &tauri::AppHandle,
    state: &Dashboard,
    player: &player::Player,
    job_id: String,
    kind: player::MediaKind,
    seek: Option<player::MarkerSeek>,
) -> Result<()> {
    let _edit = state.qa_edit.lock().await;
    let job = find_job(state, job_id.clone()).await?;
    ensure!(
        !player.is_rebuilding(&job_id)
            && !(job.audio_only && job.event.queue_state == QueueState::Queued),
        "Playback will be available after the audio rebuild"
    );
    let directory = job_dir(&job)?.canonicalize()?;
    let (path, suffix) = match kind {
        player::MediaKind::FinalMkv => (directory.join(FINAL_MKV_FILE), None),
        player::MediaKind::PreviewSlice => (latest_preview_slice(&directory)?, Some("Preview Slice")),
        player::MediaKind::QaReel => {
            if !directory.join(qa_reel::FILE).is_file()
                && let Some(report) =
                    runner::read_json::<AuditReport>(&directory.join(REPORT_FILE))?
                && !report.reel_timestamps_ms.is_empty()
            {
                if let Err(error) = qa_reel::generate(&directory, &report).await {
                    if !directory.join(QA_REEL_FILE).is_file() {
                        return Err(error);
                    }
                }
            }
            let filename = if directory.join(qa_reel::FILE).is_file() {
                qa_reel::FILE
            } else {
                QA_REEL_FILE
            };
            (directory.join(filename), Some("QA Reel"))
        }
    };
    let media = path
        .canonicalize()
        .with_context(|| format!("{} is unavailable for this job", path.display()))?;
    if !media.starts_with(&directory) || !media.is_file() {
        bail!("Invalid playback artifact");
    }
    let base_title = episode_title(state, &job).await;
    let title = match suffix {
        Some(tag) => format!("{base_title} · {tag}"),
        None => base_title,
    };
    player
        .open_media(app, job_id, kind, media, title, seek)
        .await
}

async fn resolve_playable_final_mkv(
    state: &Dashboard,
    job: &QueuedJob,
) -> Result<(PathBuf, String)> {
    let directory = job_dir(job)?.canonicalize()?;
    let media = directory
        .join(FINAL_MKV_FILE)
        .canonicalize()
        .context("The final MKV is unavailable")?;
    if !media.starts_with(&directory) || !media.is_file() {
        bail!("Invalid playback artifact");
    }
    Ok((media, episode_title(state, job).await))
}

async fn episode_title(state: &Dashboard, job: &QueuedJob) -> String {
    state
        .repository
        .get_episode(&job.episode_id)
        .await
        .ok()
        .flatten()
        .map(|episode| episode.title)
        .unwrap_or_else(|| job.episode_id.clone())
}

async fn build_qa_view(
    state: &Dashboard,
    player: &player::Player,
    job_id: String,
) -> Result<QaView> {
    let job = find_job(state, job_id).await?;
    let dir = job_dir(&job)?;
    let manifest: Option<Manifest> = runner::read_json(&job.manifest_path)?;
    let report: Option<AuditReport> = runner::read_json(&dir.join(REPORT_FILE))?;
    let safe_cuts: Option<SafeCutReport> = runner::read_json(&dir.join(SAFE_CUT_QA_FILE))?;
    let offset: Option<AudioOffsetReport> = runner::read_json(&dir.join(OFFSET_QA_FILE))?;
    let ingest: Option<IngestReport> = runner::read_json(&dir.join(INGEST_QA_FILE))?;
    let document: Option<EditableEdl> = runner::read_json(&raw_edl_path(dir, manifest.as_ref()))?;
    let raw_edl = document.as_ref().map(|document| &document.edl);
    let transcribed = document.as_ref().is_some_and(|document| document.transcribed_phrases);
    let refined_edl = if transcribed {
        None
    } else {
        read_refined_edl(dir)?
    };
    let edit_pending = manifest.as_ref().is_some_and(|item| item.metadata.contains_key(TIMELINE_SAVE_KEY));
    let display_edl = if edit_pending {
        raw_edl.or(refined_edl.as_ref())
    } else {
        refined_edl.as_ref().or(raw_edl)
    };

    let mut issues: Vec<QaFinding> = state
        .repository
        .qa_issues(&job.event.job_id)
        .await?
        .into_iter()
        .map(Into::into)
        .collect();
    if let Some(audit) = &report {
        for stage_report in &audit.qa.stage_reports {
            for issue in &stage_report.issues {
                issues.retain(|old| {
                    old.stage != stage_report.stage
                        || old.code != issue.code
                        || old.timestamp_ms != issue.timestamp_ms
                });
                issues.push(QaFinding {
                    stage: stage_report.stage.clone(),
                    code: issue.code.clone(),
                    message: issue.message.clone(),
                    timestamp_ms: issue.timestamp_ms,
                });
            }
        }
    }

    let edl_end = display_edl.map_or(0, Edl::duration_ms);
    let media_end = ingest
        .as_ref()
        .and_then(|item| item.one_pace.duration_secs)
        .filter(|secs| secs.is_finite() && *secs > 0.0)
        .map_or(0, |secs| (secs * 1_000.0).ceil() as u64);
    let duration_ms = edl_end.max(media_end);

    let spans = display_edl
        .map(|edl| build_timeline_spans(edl, duration_ms))
        .unwrap_or_default();
    let reviewed_risks = document.as_ref().map(|doc| doc.reviewed_risks.clone()).unwrap_or_default();
    let mut cuts = raw_edl
        .map(|edl| build_cut_views(edl, refined_edl.as_ref(), safe_cuts.as_ref().filter(|_| !transcribed)))
        .unwrap_or_default();
    let markers = build_markers(&issues, safe_cuts.as_ref(), &cuts);
    for cut in &mut cuts {
        if reviewed_risks.contains(&cut.refined_ms.unwrap_or(cut.raw_ms)) {
            cut.risky = false;
        }
    }

    let manual_global_offset_ms = raw_edl
        .as_ref()
        .and_then(|edl| {
            edl.segments.iter().find_map(|segment| match &segment.kind {
                EdlSegmentKind::Match {
                    manual_offset_ms, ..
                } => Some(manual_offset_ms.unwrap_or(0)),
                EdlSegmentKind::Gap => None,
            })
        })
        .unwrap_or(0);

    let has_edl = display_edl.is_some();
    let has_one_pace = manifest
        .as_ref()
        .and_then(|item| item.source_paths.get("one_pace"))
        .is_some_and(|path| path.is_file());

    let artifacts = QaArtifactsView {
        final_mkv: dir.join(FINAL_MKV_FILE).is_file(),
        qa_reel: dir.join(qa_reel::FILE).is_file()
            || dir.join(QA_REEL_FILE).is_file()
            || (dir.join(FINAL_MKV_FILE).is_file()
                && report
                    .as_ref()
                    .is_some_and(|report| !report.reel_timestamps_ms.is_empty())),
        match_plot: dir.join(MATCH_PLOT_FILE).is_file() || has_edl,
        cuts_contact_sheet: dir.join(CUTS_CONTACT_SHEET_FILE).is_file()
            || (has_edl && has_one_pace),
    };

    let rebuilding = player.is_rebuilding(&job.event.job_id)
        || (job.audio_only && job.event.queue_state == QueueState::Queued && job.event.stage != Stage::Audit);

    Ok(QaView {
        title: episode_title(state, &job).await,
        job_id: job.event.job_id,
        status: job.event.status,
        queue_state: job.event.queue_state,
        rebuilding,
        duration_ms,
        calibrated_global_offset_ms: offset.map_or(0.0, |item| item.global_offset_ms),
        manual_global_offset_ms,
        spans,
        markers,
        reviewed_risks,
        cuts,
        artifacts,
        report,
        issues,
    })
}

fn raw_edl_path(dir: &Path, manifest: Option<&Manifest>) -> PathBuf {
    manifest
        .and_then(|item| item.artifacts.get("edl"))
        .map(|path| core_types::resolve_job_file(dir, path))
        .filter(|path| path.is_file())
        .unwrap_or_else(|| dir.join(EDL_FILE))
}

fn load_display_edl(dir: &Path, manifest: Option<&Manifest>) -> Result<Option<Edl>> {
    let document: Option<EditableEdl> = runner::read_json(&raw_edl_path(dir, manifest))?;
    let edit_pending = manifest.is_some_and(|item| item.metadata.contains_key(TIMELINE_SAVE_KEY));
    if !edit_pending
        && !document.as_ref().is_some_and(|document| document.transcribed_phrases)
        && let Some(mut refined) = read_refined_edl(dir)?
    {
        refined.resolve_donors(dir);
        if let Some(mut document) = document {
            document.edl.resolve_donors(dir);
            if same_mix_layout(&refined.segments, &document.edl.segments) {
                return Ok(Some(document.edl));
            }
            refined.jp_volume_envelope = document.edl.jp_volume_envelope;
        }
        return Ok(Some(refined));
    }
    Ok(document.map(|mut document| {
        document.edl.resolve_donors(dir);
        document.edl
    }))
}

pub(crate) fn read_refined_edl(dir: &Path) -> Result<Option<Edl>> {
    match runner::read_json(&dir.join(SAFE_CUT_EDL_FILE))? {
        Some(edl) => Ok(Some(edl)),
        None => runner::read_json(&dir.join("safe_cut_edl.json")),
    }
}

fn same_segment_sequence(raw: &Edl, refined: &Edl) -> bool {
    raw.segments.len() == refined.segments.len()
        && raw
            .segments
            .iter()
            .zip(&refined.segments)
            .all(|(raw, refined)| match (&raw.kind, &refined.kind) {
                (EdlSegmentKind::Gap, EdlSegmentKind::Gap) => true,
                (
                    EdlSegmentKind::Match {
                        donor_file: raw, ..
                    },
                    EdlSegmentKind::Match {
                        donor_file: refined,
                        ..
                    },
                ) => raw == refined,
                _ => false,
            })
}

fn build_timeline_spans(edl: &Edl, timeline_end: u64) -> Vec<TimelineSpan> {
    let mut spans: Vec<TimelineSpan> = Vec::new();
    let mut cursor = 0_u64;

    let push_gap = |spans: &mut Vec<TimelineSpan>, start: u64, end: u64| {
        if start >= end {
            return;
        }
        if let Some(last) = spans.last_mut()
            && last.kind == "gap"
            && last.end_ms == start
        {
            last.end_ms = end;
            return;
        }
        spans.push(TimelineSpan {
            kind: "gap",
            start_ms: start,
            end_ms: end,
            donor_file: None,
            src_start_ms: None,
            src_end_ms: None,
            confidence: None,
            manual_offset_ms: None,
        });
    };

    let mut ordered: Vec<&EdlSegment> = edl.segments.iter().collect();
    ordered.sort_by_key(|segment| (segment.dst_start_ms, segment.track));
    for segment in ordered {
        if cursor < segment.dst_start_ms {
            push_gap(&mut spans, cursor, segment.dst_start_ms);
        }
        match &segment.kind {
            EdlSegmentKind::Gap => push_gap(&mut spans, segment.dst_start_ms, segment.dst_end_ms),
            EdlSegmentKind::Match {
                donor_file,
                src_start_ms,
                src_end_ms,
                confidence,
                manual_offset_ms,
                ..
            } => spans.push(TimelineSpan {
                kind: "match",
                start_ms: segment.dst_start_ms,
                end_ms: segment.dst_end_ms,
                donor_file: donor_file
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned()),
                src_start_ms: Some(*src_start_ms),
                src_end_ms: Some(*src_end_ms),
                confidence: Some(*confidence),
                manual_offset_ms: *manual_offset_ms,
            }),
        }
        cursor = cursor.max(segment.dst_end_ms);
    }

    if cursor < timeline_end {
        push_gap(&mut spans, cursor, timeline_end);
    }
    spans
}

fn segment_kind_label(segment: &EdlSegment) -> &'static str {
    match segment.kind {
        EdlSegmentKind::Match { .. } => "match",
        EdlSegmentKind::Gap => "gap",
    }
}

fn risk_reason_label(reason: &RiskReason) -> &'static str {
    match reason {
        RiskReason::SpeechEnergyAtCut => "Speech energy remains across the cut boundary",
        RiskReason::SubtitleCollision => "Cut boundary splits an active subtitle cue",
    }
}

fn build_cut_views(
    raw_edl: &Edl,
    refined: Option<&Edl>,
    safe_cuts: Option<&SafeCutReport>,
) -> Vec<CutBoundaryView> {
    let refined = refined.filter(|edl| same_segment_sequence(raw_edl, edl));
    let assessments: &[CutAssessment] = safe_cuts.map_or(&[], |report| &report.cuts);
    let mut assessment_cursor = 0_usize;
    let mut views = Vec::new();

    for (index, pair) in raw_edl.segments.windows(2).enumerate() {
        let left = &pair[0];
        let right = &pair[1];
        if matches!(left.kind, EdlSegmentKind::Gap) && matches!(right.kind, EdlSegmentKind::Gap) {
            continue;
        }
        let raw_ms = left.dst_end_ms;
        let contiguous = left.dst_end_ms == right.dst_start_ms;
        let matched_assessment = if contiguous {
            let found = assessments[assessment_cursor..]
                .iter()
                .position(|item| item.original_ms == raw_ms)
                .map(|offset| assessment_cursor + offset);
            if let Some(pos) = found {
                assessment_cursor = pos + 1;
                assessments.get(pos)
            } else {
                None
            }
        } else {
            None
        };

        let edits = refined
            .map(|edl| &edl.segments[index..=index + 1])
            .unwrap_or(pair);
        let mut min_nudge_ms = 0_i64;
        for delta in (-500..0).rev() {
            let mut l = edits[0].clone();
            let mut r = edits[1].clone();
            if apply_cut_nudge(&mut l, &mut r, delta).is_ok() {
                min_nudge_ms = delta;
            } else {
                break;
            }
        }
        let mut max_nudge_ms = 0_i64;
        for delta in 1..=500 {
            let mut l = edits[0].clone();
            let mut r = edits[1].clone();
            if apply_cut_nudge(&mut l, &mut r, delta).is_ok() {
                max_nudge_ms = delta;
            } else {
                break;
            }
        }

        let risk_reason = matched_assessment
            .and_then(|item| item.issue.as_ref())
            .map(|issue| risk_reason_label(&issue.reason).to_owned());

        views.push(CutBoundaryView {
            cut_index: index,
            raw_ms,
            refined_ms: refined
                .map(|_| edits[0].dst_end_ms)
                .or_else(|| matched_assessment.map(|item| item.refined_ms)),
            min_nudge_ms,
            max_nudge_ms,
            outgoing_kind: segment_kind_label(left),
            incoming_kind: segment_kind_label(right),
            risky: risk_reason.is_some(),
            risk_reason,
            pre_rms_50ms: matched_assessment.and_then(|item| item.pre_rms_50ms),
            post_rms_50ms: matched_assessment.and_then(|item| item.post_rms_50ms),
        });
    }
    views
}

pub(crate) fn build_markers(
    issues: &[QaFinding],
    safe_cuts: Option<&SafeCutReport>,
    cuts: &[CutBoundaryView],
) -> Vec<TimelineMarker> {
    let mut markers = Vec::new();
    let mut seen = BTreeSet::<(String, u64)>::new();

    let nearest_cut = |timestamp_ms: u64| -> Option<&CutBoundaryView> {
        cuts.iter()
            .min_by_key(|cut| cut.refined_ms.unwrap_or(cut.raw_ms).abs_diff(timestamp_ms))
            .filter(|cut| cut.refined_ms.unwrap_or(cut.raw_ms).abs_diff(timestamp_ms) <= 1_500)
    };

    for (index, issue) in issues.iter().enumerate() {
        let Some(timestamp_ms) = issue.timestamp_ms else {
            continue;
        };
        if !seen.insert((issue.code.clone(), timestamp_ms)) {
            continue;
        }
        let linked = nearest_cut(timestamp_ms);
        markers.push(TimelineMarker {
            id: format!("issue-{index}-{timestamp_ms}"),
            stage: issue.stage.clone(),
            code: issue.code.clone(),
            message: issue.message.clone(),
            timestamp_ms,
            cut_index: linked.map(|cut| cut.cut_index),
            pre_rms_50ms: linked.and_then(|cut| cut.pre_rms_50ms),
            post_rms_50ms: linked.and_then(|cut| cut.post_rms_50ms),
        });
    }

    if let Some(report) = safe_cuts {
        for (index, cut) in report.cuts.iter().enumerate() {
            let Some(issue) = &cut.issue else {
                continue;
            };
            let timestamp_ms = cut.refined_ms;
            if !seen.insert(("RISKY_CUT".into(), timestamp_ms)) {
                continue;
            }
            let linked = nearest_cut(timestamp_ms);
            markers.push(TimelineMarker {
                id: format!("safe-cut-{index}-{timestamp_ms}"),
                stage: "safe-cut".into(),
                code: "RISKY_CUT".into(),
                message: risk_reason_label(&issue.reason).into(),
                timestamp_ms,
                cut_index: linked.map(|item| item.cut_index),
                pre_rms_50ms: cut.pre_rms_50ms,
                post_rms_50ms: cut.post_rms_50ms,
            });
        }
    }

    markers.sort_by_key(|marker| marker.timestamp_ms);
    markers
}

fn apply_cut_nudge(left: &mut EdlSegment, right: &mut EdlSegment, delta_ms: i64) -> Result<()> {
    let contiguous = left.dst_end_ms == right.dst_start_ms;
    let new_left_end = left
        .dst_end_ms
        .checked_add_signed(delta_ms)
        .context("Cut boundary underflow")?;
    ensure!(
        new_left_end > left.dst_start_ms,
        "Cut nudge collapses outgoing segment"
    );

    if contiguous {
        ensure!(
            new_left_end < right.dst_end_ms,
            "Cut nudge collapses incoming segment"
        );
    } else {
        ensure!(
            new_left_end <= right.dst_start_ms,
            "Cut nudge overlaps following segment"
        );
    }

    let left_dst_dur = (left.dst_end_ms - left.dst_start_ms) as f64;
    if let EdlSegmentKind::Match {
        src_start_ms,
        src_end_ms,
        ..
    } = &mut left.kind
    {
        let pace = (*src_end_ms - *src_start_ms) as f64 / left_dst_dur;
        let scaled = (delta_ms as f64 * pace).round() as i64;
        let updated = src_end_ms
            .checked_add_signed(scaled)
            .context("Outgoing donor range underflow")?;
        ensure!(
            updated > *src_start_ms,
            "Cut nudge collapses outgoing donor range"
        );
        *src_end_ms = updated;
    }

    if contiguous {
        let right_dst_dur = (right.dst_end_ms - right.dst_start_ms) as f64;
        if let EdlSegmentKind::Match {
            src_start_ms,
            src_end_ms,
            ..
        } = &mut right.kind
        {
            let pace = (*src_end_ms - *src_start_ms) as f64 / right_dst_dur;
            let scaled = (delta_ms as f64 * pace).round() as i64;
            let updated = src_start_ms
                .checked_add_signed(scaled)
                .context("Incoming donor range underflow")?;
            ensure!(
                updated < *src_end_ms,
                "Cut nudge collapses incoming donor range"
            );
            *src_start_ms = updated;
        }
        right.dst_start_ms = new_left_end;
    }

    left.dst_end_ms = new_left_end;
    Ok(())
}

fn validate_edl(edl: &Edl) -> Result<()> {
    if let Some(index) = edl.first_invalid_segment() {
        anyhow::bail!("Invalid track or range on EDL segment {}", index + 1);
    }
    Ok(())
}

fn normalize_edited_segments(mut segments: Vec<EdlSegment>) -> Vec<EdlSegment> {
    for segment in &mut segments {
        segment.tempo_factor = segment.clamped_tempo_factor();
        let duration = segment.dst_end_ms.saturating_sub(segment.dst_start_ms);
        segment.fade_in_ms = segment.fade_in_ms.min(duration);
        segment.fade_out_ms = segment.fade_out_ms.min(duration);
    }
    segments.sort_by_key(|segment| (segment.dst_start_ms, segment.track));
    segments
}

fn write_atomic(dir: &Path, path: &Path, bytes: &[u8]) -> Result<()> {
    use std::io::Write;
    fs::create_dir_all(dir)?;
    let mut temp = tempfile::NamedTempFile::new_in(dir)?;
    temp.write_all(bytes)?;
    temp.as_file().sync_all()?;
    temp.persist(path).map_err(|error| error.error)?;
    Ok(())
}

pub(crate) fn write_json_atomic<T: Serialize>(dir: &Path, path: &Path, value: &T) -> Result<()> {
    write_atomic(dir, path, &serde_json::to_vec_pretty(value)?)
}

fn encode_base64(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0];
        let b1 = chunk.get(1).copied().unwrap_or(0);
        let b2 = chunk.get(2).copied().unwrap_or(0);
        out.push(TABLE[(b0 >> 2) as usize] as char);
        out.push(TABLE[(((b0 & 0x03) << 4) | (b1 >> 4)) as usize] as char);
        out.push(if chunk.len() > 1 {
            TABLE[(((b1 & 0x0f) << 2) | (b2 >> 6)) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[(b2 & 0x3f) as usize] as char
        } else {
            '='
        });
    }
    out
}

async fn refresh_rebuilt_player(app: &tauri::AppHandle, progress: &ProgressEvent) {
    let finished = matches!(
        progress.queue_state,
        QueueState::Finished | QueueState::Cancelled
    );
    if !finished && progress.stage != Stage::Audit {
        return;
    }
    let Some(state) = app.try_state::<Dashboard>() else {
        return;
    };
    let Some(player) = app.try_state::<player::Player>() else {
        return;
    };
    if !player.is_rebuilding(&progress.job_id) {
        return;
    }
    let started = std::time::Instant::now();
    let job = find_job(&state, progress.job_id.clone()).await.ok();
    if !finished {
        // A mix-only audit cannot replace the mux again, so playback can resume now.
        let plan = job.as_ref()
            .and_then(|job| runner::read_json::<Manifest>(&job.manifest_path).ok().flatten())
            .and_then(|mut manifest| manifest.metadata.remove(TIMELINE_SAVE_KEY))
            .and_then(|value| serde_json::from_value::<TimelineSave>(value).ok());
        if plan != Some(TimelineSave::Mix) {
            return;
        }
    }
    let final_mkv = if let Some(job) = &job {
        resolve_playable_final_mkv(&state, job).await.ok()
    } else {
        None
    };
    if let Ok(true) = player
        .reload_after_rebuild(&progress.job_id, final_mkv)
        .await
    {
        if let Some(job) = &job {
            job_logs::JobLog::new(job).write(job_logs::LogLevel::Info, job_logs::LogSource::Pipeline,
                &format!("Перезагрузка плеера: {} мс", started.elapsed().as_millis()));
        }
        let _ = app.emit_to("player", "player-reloaded", &progress.job_id);
        let _ = app.emit_to("main", "player-reloaded", &progress.job_id);
    }
}

async fn find_job(state: &Dashboard, id: String) -> Result<QueuedJob> {
    let mut job = state
        .pipeline
        .jobs(&RunScope::Job(id))
        .await?
        .into_iter()
        .next()
        .context("Pipeline job not found")?;
    job.manifest_path = resolve_manifest_path(&state.root, &job.manifest_path);
    Ok(job)
}

fn resolve_manifest_path(root: &Path, path: &Path) -> PathBuf {
    if path.is_absolute() {
        return path.to_owned();
    }
    let under_root = root.join(path);
    if under_root.is_file() {
        return under_root;
    }
    let under_jobs = root.join("jobs").join(path);
    if under_jobs.is_file() {
        return under_jobs;
    }
    workspace_root().map(|root| root.join(path)).filter(|path| path.is_file()).unwrap_or(under_root)
}

fn job_dir(job: &QueuedJob) -> Result<&Path> {
    job.manifest_path.parent().context("Invalid job directory")
}

fn is_single_normal_component(value: &str) -> bool {
    let mut components = Path::new(value).components();
    matches!(
        (components.next(), components.next()),
        (Some(Component::Normal(_)), None)
    )
}

fn strip_windows_verbatim_prefix(path: PathBuf) -> PathBuf {
    #[cfg(windows)]
    {
        if let Some(raw) = path.to_str() {
            if let Some(rest) = raw.strip_prefix(r"\\?\UNC\") {
                return PathBuf::from(format!(r"\\{rest}"));
            }
            if let Some(rest) = raw.strip_prefix(r"\\?\") {
                return PathBuf::from(rest);
            }
        }
    }
    path
}

fn canonicalize_for_explorer(path: &Path) -> Result<PathBuf> {
    let canonical = fs::canonicalize(path)
        .with_context(|| format!("Could not resolve directory {}", path.display()))?;
    Ok(strip_windows_verbatim_prefix(canonical))
}

fn resolve_job_folder_target(
    root: &Path,
    jobs_root: &Path,
    manifest_path: Option<&Path>,
    job_id: &str,
) -> Result<PathBuf> {
    let manifest_dir = manifest_path
        .map(|path| resolve_manifest_path(root, path))
        .and_then(|resolved| resolved.parent().map(Path::to_path_buf));
    if let Some(dir) = manifest_dir.as_deref().filter(|dir| dir.is_dir()) {
        return canonicalize_for_explorer(dir);
    }
    if is_single_normal_component(job_id) {
        let candidate = jobs_root.join(job_id);
        if candidate.is_dir() {
            return canonicalize_for_explorer(&candidate);
        }
    }
    if let Some(parent) = manifest_dir
        .as_deref()
        .and_then(Path::parent)
        .filter(|dir| dir.is_dir())
    {
        return canonicalize_for_explorer(parent);
    }
    if jobs_root.is_dir() {
        return canonicalize_for_explorer(jobs_root);
    }
    bail!("Project folder does not exist for job {job_id}")
}

fn open_directory_in_explorer(dir: &Path) -> Result<()> {
    ensure!(dir.is_dir(), "Directory does not exist: {}", dir.display());
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        let mut command = Command::new("explorer");
        command.arg(dir).creation_flags(0x0800_0000);
        command.spawn().context("Could not launch Windows Explorer")?;
    }
    #[cfg(target_os = "macos")]
    {
        Command::new("open")
            .arg(dir)
            .spawn()
            .context("Could not launch Finder")?;
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        Command::new("xdg-open")
            .arg(dir)
            .spawn()
            .context("Could not launch file manager")?;
    }
    Ok(())
}

fn data_root(app: &tauri::AppHandle) -> Result<PathBuf> {
    if let Some(home) = std::env::var_os("ONEPACE_SYNC_HOME") {
        return Ok(std::path::absolute(home)?);
    }
    if let Some(workspace) = workspace_root() {
        return Ok(workspace);
    }
    #[cfg(windows)]
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        return Ok(PathBuf::from(local).join("OnePaceSync"));
    }
    Ok(app.path().app_local_data_dir()?)
}

fn workspace_root() -> Option<PathBuf> {
    let cwd = std::env::current_dir().ok();
    let exe = std::env::current_exe().ok();
    let candidates: Vec<_> = [cwd.as_deref(), exe.as_deref().and_then(Path::parent)]
        .into_iter().flatten().flat_map(Path::ancestors).collect();
    candidates.iter().find(|path| path.join("crates/pipeline/Cargo.toml").is_file())
        .or_else(|| candidates.iter().find(|path| path.join("jobs").is_dir()))
        .or_else(|| candidates.iter().find(|path| {
            fs::read_to_string(path.join("Cargo.toml")).is_ok_and(|manifest| {
                manifest.lines().any(|line| line.trim() == "[workspace]")
                    && !manifest.lines().any(|line| line.trim() == "[package]")
            })
        }))
        .map(|path| path.to_path_buf())
}
async fn start(app: tauri::AppHandle, root: PathBuf) -> Result<()> {
    tokio::fs::create_dir_all(&root).await?;
    // Queue checkpoints can read legacy SQLite paths before the desktop runner sees them.
    std::env::set_current_dir(&root).context("Could not use the project root for legacy job paths")?;
    let settings_mgr = Arc::new(settings::SettingsManager::load_or_init(&app, &root)?);
    let snapshot = settings_mgr.snapshot();
    let cache_dir = settings_mgr.cache_dir();
    let donor_cache_dir = settings_mgr.donor_cache_dir();
    let jobs_dir = settings_mgr.jobs_dir();
    let output_dir = settings_mgr.output_dir();
    let models_dir = settings_mgr.models_dir();
    tokio::fs::create_dir_all(&cache_dir).await?;
    tokio::fs::create_dir_all(&donor_cache_dir).await?;
    tokio::fs::create_dir_all(&jobs_dir).await?;
    tokio::fs::create_dir_all(&output_dir).await?;
    tokio::fs::create_dir_all(&models_dir).await?;
    app.state::<player::Player>()
        .configure(settings_mgr.settings_path.clone(), cache_dir.clone());
    let asset_scope = app.asset_protocol_scope();
    let _ = asset_scope.allow_directory(&jobs_dir, true);
    let _ = asset_scope.allow_directory(&cache_dir, true);
    let _ = asset_scope.allow_directory(&donor_cache_dir, true);
    let _ = asset_scope.allow_directory(&output_dir, true);
    if let Some(export_dir) = snapshot.export_library_dir.as_deref() {
        let export = settings::resolve_path_from(&root, export_dir);
        let _ = tokio::fs::create_dir_all(&export).await;
        let _ = asset_scope.allow_directory(&export, true);
    }
    let database = root.join("onepace.db");
    let repository = Repository::open(&database).await?;
    let pipeline = PipelineManager::open(&database, &jobs_dir, 1).await?;
    let wake = Arc::new(Notify::new());
    let catalog_sync = Arc::new(AsyncMutex::new(()));
    let mut events = pipeline.subscribe();
    app.manage(Dashboard {
        root: root.clone(),
        repository: repository.clone(),
        settings: settings_mgr.clone(),
        catalog_sync: catalog_sync.clone(),
        qa_edit: AsyncMutex::new(()),
        preview_render: AsyncMutex::new(()),
        pipeline: pipeline.clone(),
        wake: wake.clone(),
    });
    {
        let sync_app = app.clone();
        let sync_root = root.clone();
        let sync_repo = repository.clone();
        let sync_lock = catalog_sync;
        tauri::async_runtime::spawn(async move {
            if let Ok(episodes) = perform_catalog_sync(&sync_root, &sync_repo, &sync_lock).await
            {
                let _ = sync_app.emit_to("main", "catalog-updated", &episodes);
            }
        });
    }
    let event_app = app.clone();
    tauri::async_runtime::spawn(async move {
        loop {
            match events.recv().await {
                Ok(progress) => {
                    if event_app.try_state::<player::Player>()
                        .is_some_and(|player| player.is_rebuilding(&progress.job_id))
                    {
                        let phase = (progress.progress_pct * 7.0 - 400.0).clamp(0.0, 200.0);
                        let label = match (progress.queue_state, progress.stage) {
                            (QueueState::Cancelled, _) => "Экспорт остановлен",
                            (QueueState::Finished, _) if progress.status == JobStatus::Failed => "Ошибка экспорта",
                            (QueueState::Finished, _) => "Экспорт завершён",
                            (_, Stage::BuildAudio) if phase < 24.9 => "Проверка границ склеек",
                            (_, Stage::BuildAudio) if phase < 89.9 => "Сведение аудио и сборка MKV",
                            (_, Stage::BuildAudio) => "Обновление материалов проверки",
                            (_, Stage::Audit) => "Проверка качества",
                            _ => "Завершение экспорта",
                        };
                        let percent = if progress.queue_state == QueueState::Finished
                            && progress.status != JobStatus::Failed
                        {
                            100.0
                        } else {
                            phase * 0.5
                        };
                        let _ = event_app.emit_to("player", "timeline-progress", serde_json::json!({
                            "job_id": progress.job_id,
                            "operation": "export",
                            "percent": percent,
                            "label": label,
                            "provider": "CPU",
                        }));
                    }
                    refresh_rebuilt_player(&event_app, &progress).await;
                    if progress.status == JobStatus::Failed
                        && let Some(state) = event_app.try_state::<Dashboard>()
                        && let Ok(job) = find_job(&state, progress.job_id.clone()).await
                        && let Ok(Some(manifest)) = runner::read_json::<Manifest>(&job.manifest_path)
                        && let Some(needs) = manifest
                            .metadata
                            .get("needs_donor")
                            .and_then(|v| serde_json::from_value::<MissingDonorInfo>(v.clone()).ok())
                    {
                        let _ = event_app.emit_to("main", "job-needs-donor", &needs);
                    }
                    batch_arc::emit_if_tracked(&event_app, &progress).await;
                    let _ = event_app.emit_to("main", "pipeline-progress", &progress);
                    let _ = event_app.emit_to("player", "pipeline-progress", &progress);
                }
                Err(RecvError::Lagged(_)) => {
                    let _ = event_app.emit_to("main", "pipeline-refresh", ());
                    let _ = event_app.emit_to("player", "pipeline-refresh", ());
                }
                Err(RecvError::Closed) => break,
            }
        }
    });
    let runner = Arc::new(runner::LocalRunner::new(root, repository, settings_mgr));
    wake.notify_one();
    tauri::async_runtime::spawn(async move {
        loop {
            wake.notified().await;
            loop {
                match pipeline.run(RunScope::All, runner.clone()).await {
                    Ok(()) => {
                        if let Ok(jobs) = pipeline.jobs(&RunScope::All).await {
                            runner.retain_active_leases(&jobs);
                        }
                        break;
                    }
                    Err(PipelineError::WorkerBusy) => {
                        tokio::time::sleep(Duration::from_secs(2)).await
                    }
                    Err(error) => {
                        let msg = error.to_string();
                        let _ = app.emit_to("main", "pipeline-error", &msg);
                        let _ = app.emit_to("player", "pipeline-error", &msg);
                        break;
                    }
                }
            }
        }
    });
    Ok(())
}

fn main() {
    if let Some(code) = log_tools::run_if_proxy() {
        std::process::exit(code);
    }
    job_logs::install_tracing().expect("initialize desktop tracing");
    tauri::Builder::default()
        .manage(player::Player::default())
        .manage(job_logs::LogWatchers::default())
        .manage(Arc::new(batch_arc::BatchArcState::default()))
        .on_window_event(|window, event| {
            if matches!(event, tauri::WindowEvent::Destroyed)
                && let Some(watchers) = window.try_state::<job_logs::LogWatchers>()
            {
                watchers.clear_window(window.label());
            }
        })
        .setup(|app| {
            let handle = app.handle().clone();
            let root = data_root(&handle)?;
            tauri::async_runtime::block_on(start(handle, root))?;
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            list_catalog,
            sync_catalog,
            list_jobs,
            queue_batch,
            probe_donor_url,
            attach_local_donor,
            attach_url_donor,
            donor_check::check_job_donors,
            donor_check::link_cached_donors,
            donor_check::check_all_missing_donors,
            pause_job,
            delete_job,
            retry_job,
            job_logs::get_job_logs,
            job_logs::watch_job_logs,
            job_logs::unwatch_job_logs,
            inspect_qa,
            qa_artifact_image,
            open_job_folder,
            open_output_folder,
            play_job,
            play_qa_reel,
            seek_job_marker,
            apply_edl_adjustments,
            get_player_timeline_data,
            audit_timeline_cuts,
            preview_edl_edit,
            get_preview_timeline,
            transcribe_timeline_range,
            transcribe_full_episode,
            apply_edl_and_rebuild,
            player::player_attach,
            player::player_state,
            player::player_control,
            player::get_player_backend_status,
            player::set_libmpv_path,
            player::browse_libmpv_path,
            player::player_prepare_fallback,
            player::close_player,
            settings::get_app_settings,
            settings::save_app_settings,
            settings::detect_runtime_paths,
            settings::pick_directory_or_file,
            settings::check_required_models,
            settings::download_required_models,
            batch_arc::preview_batch_arc,
            batch_arc::start_batch_arc,
            batch_arc::cancel_batch_arc,
            batch_arc::get_batch_arc_status
        ])
        .run(tauri::generate_context!())
        .expect("error while running OnePace Sync");
}

#[cfg(test)]
mod tests {
    use audio_engine::{
        donor_resolver::register_job_sources,
        safe_cut::{CutIssue, CutIssueCode},
    };

    use super::*;

    fn sample_edl() -> Edl {
        Edl {
            segments: vec![
                EdlSegment::new(
                    1_000,
                    10_000,
                    EdlSegmentKind::Match {
                        donor_file: PathBuf::from("ep01.mkv"),
                        src_start_ms: 5_000,
                        src_end_ms: 14_000,
                        confidence: 0.95,
                        avg_hamming: 2.0,
                        manual_offset_ms: None,
                    },
                ),
                EdlSegment::new(10_000, 14_000, EdlSegmentKind::Gap),
                EdlSegment::new(
                    14_000,
                    25_000,
                    EdlSegmentKind::Match {
                        donor_file: PathBuf::from("ep01.mkv"),
                        src_start_ms: 20_000,
                        src_end_ms: 31_000,
                        confidence: 0.92,
                        avg_hamming: 3.0,
                        manual_offset_ms: Some(40),
                    },
                ),
            ],
            ..Default::default()
        }
    }

    #[test]
    fn timeline_save_reuses_rendered_audio_and_cut_boundaries_when_possible() {
        let rendered = sample_edl();
        let mut edited = rendered.clone();
        edited.segments[0].text = Some("Реплика".into());
        edited.jp_volume_envelope = vec![EnvelopePoint { time_ms: 1_000, gain: 1.0 }];
        assert_eq!(timeline_save_kind(&edited, &rendered), TimelineSave::ExistingAudio);
        edited.jp_volume_envelope[0].gain = 0.2;
        assert_eq!(timeline_save_kind(&edited, &rendered), TimelineSave::Mix);
        edited.jp_volume_envelope.clear();
        edited.segments[0].ducking_db = -20.0;
        assert_eq!(timeline_save_kind(&edited, &rendered), TimelineSave::Mix);
        edited.segments[0].dst_start_ms += 1;
        assert_eq!(timeline_save_kind(&edited, &rendered), TimelineSave::Rebuild);
        let mut edited = rendered.clone();
        if let EdlSegmentKind::Match { donor_file, .. } = &mut edited.segments[0].kind {
            *donor_file = "another-episode.mkv".into();
        }
        assert_eq!(timeline_save_kind(&edited, &rendered), TimelineSave::Rebuild);
    }

    #[test]
    fn reviewed_risks_round_trip_without_changing_the_audio_plan() {
        let edl = sample_edl();
        let mut document: EditableEdl = serde_json::from_value(serde_json::to_value(&edl).unwrap()).unwrap();
        assert!(document.reviewed_risks.is_empty());
        document.reviewed_risks.insert(10_000);
        let saved: EditableEdl = serde_json::from_slice(&serde_json::to_vec(&document).unwrap()).unwrap();
        assert_eq!(saved.reviewed_risks, BTreeSet::from([10_000]));
        assert_eq!(timeline_save_kind(&saved.edl, &edl), TimelineSave::ExistingAudio);
    }

    #[test]
    fn timeline_spans_normalize_matches_and_gaps_across_duration() {
        let spans = build_timeline_spans(&sample_edl(), 30_000);
        let summary: Vec<(&str, u64, u64)> = spans
            .iter()
            .map(|span| (span.kind, span.start_ms, span.end_ms))
            .collect();
        assert_eq!(
            summary,
            vec![
                ("gap", 0, 1_000),
                ("match", 1_000, 10_000),
                ("gap", 10_000, 14_000),
                ("match", 14_000, 25_000),
                ("gap", 25_000, 30_000),
            ]
        );
    }

    #[test]
    fn cut_nudge_updates_destination_and_donor_edges_within_500ms_bounds() {
        let mut edl = sample_edl();
        let safe = SafeCutReport {
            risky_cuts: 1,
            cuts: vec![
                CutAssessment {
                    original_ms: 10_000,
                    refined_ms: 10_000,
                    pre_rms_50ms: Some(0.12),
                    post_rms_50ms: Some(0.0),
                    issue: Some(CutIssue {
                        code: CutIssueCode::RiskyCut,
                        reason: RiskReason::SpeechEnergyAtCut,
                    }),
                },
                CutAssessment {
                    original_ms: 14_000,
                    refined_ms: 14_040,
                    pre_rms_50ms: Some(0.0),
                    post_rms_50ms: Some(0.01),
                    issue: None,
                },
            ],
        };
        let cuts = build_cut_views(&edl, None, Some(&safe));
        assert_eq!(cuts.len(), 2);
        assert!(cuts[0].risky);
        assert_eq!(cuts[0].min_nudge_ms, -500);
        assert_eq!(cuts[0].max_nudge_ms, 500);

        let markers = build_markers(&[], Some(&safe), &cuts);
        assert_eq!(markers.len(), 1);
        assert_eq!(markers[0].code, "RISKY_CUT");
        assert_eq!(markers[0].cut_index, Some(0));

        let (left, right) = edl.segments.split_at_mut(1);
        apply_cut_nudge(&mut left[0], &mut right[0], -250).unwrap();
        validate_edl(&edl).unwrap();
        assert_eq!(edl.segments[0].dst_end_ms, 9_750);
        assert_eq!(edl.segments[1].dst_start_ms, 9_750);
        if let EdlSegmentKind::Match { src_end_ms, .. } = edl.segments[0].kind {
            assert_eq!(src_end_ms, 13_750);
        } else {
            panic!("expected match segment");
        }
    }

    #[test]
    fn base64_encodes_unpadded_and_padded_chunks() {
        assert_eq!(encode_base64(b"PNG"), "UE5H");
        assert_eq!(encode_base64(b"QA"), "UUE=");
        assert_eq!(encode_base64(b"X"), "WA==");
    }

    #[test]
    fn resolve_job_folder_target_prefers_job_dir_and_falls_back_to_jobs_root() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let jobs_root = root.join("jobs");
        let job_sub = jobs_root.join("job-123");
        fs::create_dir_all(&job_sub).unwrap();

        let manifest_rel = Path::new("jobs/job-123/manifest.json");
        let resolved =
            resolve_job_folder_target(root, &jobs_root, Some(manifest_rel), "job-123").unwrap();
        assert_eq!(resolved, canonicalize_for_explorer(&job_sub).unwrap());

        let missing_manifest = Path::new("jobs/failed-job/manifest.json");
        let fallback =
            resolve_job_folder_target(root, &jobs_root, Some(missing_manifest), "failed-job")
                .unwrap();
        assert_eq!(fallback, canonicalize_for_explorer(&jobs_root).unwrap());
    }

    #[cfg(windows)]
    #[test]
    fn strip_windows_verbatim_prefix_handles_drive_and_unc_paths() {
        assert_eq!(
            strip_windows_verbatim_prefix(PathBuf::from(r"\\?\F:\OnepaceApp\jobs\123")),
            PathBuf::from(r"F:\OnepaceApp\jobs\123")
        );
        assert_eq!(
            strip_windows_verbatim_prefix(PathBuf::from(r"\\?\UNC\server\share\jobs\123")),
            PathBuf::from(r"\\server\share\jobs\123")
        );
    }

    #[tokio::test]
    async fn missing_donor_recovery_preserves_one_pace_and_supports_local_and_url() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        use tokio::net::TcpListener;

        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let jobs_dir = root.join("jobs");
        let donor_cache_dir = root.join("cache").join("donors");
        fs::create_dir_all(&jobs_dir).unwrap();
        fs::create_dir_all(&donor_cache_dir).unwrap();

        #[cfg(windows)]
        let mock_ffprobe = {
            let p = root.join("mock_ffprobe.cmd");
            fs::write(
                &p,
                "@echo off\r\necho {\"streams\":[{\"codec_type\":\"video\"},{\"codec_type\":\"audio\"}],\"format\":{\"duration\":\"125.0\"}}\r\n",
            )
            .unwrap();
            p
        };
        #[cfg(not(windows))]
        let mock_ffprobe = {
            use std::os::unix::fs::PermissionsExt;
            let p = root.join("mock_ffprobe.sh");
            fs::write(
                &p,
                "#!/bin/sh\necho '{\"streams\":[{\"codec_type\":\"video\"},{\"codec_type\":\"audio\"}],\"format\":{\"duration\":\"125.0\"}}'\n",
            )
            .unwrap();
            let mut perms = fs::metadata(&p).unwrap().permissions();
            perms.set_mode(0o755);
            fs::set_permissions(&p, perms).unwrap();
            p
        };

        let db_path = root.join("onepace.db");
        let repository = Repository::open(&db_path).await.unwrap();
        repository
            .upsert_episode(&storage::Episode {
                id: "293688544-001".into(),
                arc: "Impel Down".into(),
                episode_number: 1,
                title: "Impel Down 01".into(),
                original_episode_numbers: vec![422],
            })
            .await
            .unwrap();

        let pipeline = PipelineManager::open(&db_path, &jobs_dir, 1).await.unwrap();
        let batch = pipeline
            .enqueue(BatchRequest {
                episodes: EpisodeSelection::Episodes(vec!["293688544-001".into()]),
                studio: "Shachiburi".into(),
                priority: 0,
            })
            .await
            .unwrap();
        let job_id = batch.job_ids[0].clone();
        let job_dir_path = jobs_dir.join(&job_id);
        fs::create_dir_all(&job_dir_path).unwrap();

        // Подготовим сохранённый One Pace файл и состояние `needs_donor`.
        let one_pace_path = root.join("preserved_one_pace.mkv");
        fs::write(&one_pace_path, b"preserved-one-pace-bytes").unwrap();
        let manifest_path = job_dir_path.join("manifest.json");
        let now = chrono::Utc::now();
        let mut manifest = Manifest {
            job_id: job_id.clone(),
            metadata: Default::default(),
            source_paths: Default::default(),
            stage: Stage::Download.name().into(),
            status: JobStatus::Failed,
            artifacts: Default::default(),
            created_at: now,
            updated_at: now,
        };
        manifest.source_paths.insert("one_pace".into(), one_pace_path.clone());
        manifest.metadata.insert(
            "needs_donor".into(),
            serde_json::to_value(MissingDonorInfo {
                job_id: job_id.clone(),
                episode_id: "293688544-001".into(),
                episode_number: 422,
                studio: "Shachiburi".into(),
                reason: "Не найден источник донора".into(),
            })
            .unwrap(),
        );
        runner::persist_manifest(&job_dir_path, &manifest_path, &mut manifest).unwrap();
        pipeline.pause(&job_id).await.unwrap();

        let job = pipeline.jobs(&RunScope::Job(job_id.clone())).await.unwrap().pop().unwrap();
        let view = JobView::from_job(root, job.clone()).unwrap();
        assert_eq!(view.needs_donor.as_ref().map(|n| n.episode_number), Some(422));

        // 1) Восстановление локальным файлом (Drag & Drop путь): валидация ffprobe + sources.json + сохранённый One Pace.
        let local_drop = root.join("dropped_422.mp4");
        fs::write(&local_drop, b"dropped-local-donor-mp4").unwrap();
        let validation = validate_media_ffprobe(&mock_ffprobe, &local_drop).await.unwrap();
        assert!(validation.audio_streams > 0);
        register_job_sources(
            &job_dir_path,
            "293688544-001",
            &one_pace_path,
            &[local_drop.clone()],
            "Shachiburi",
        )
        .unwrap();
        manifest.metadata.remove("needs_donor");
        runner::persist_manifest(&job_dir_path, &manifest_path, &mut manifest).unwrap();
        pipeline.resume(&job_id).await.unwrap();

        let resumed_job = pipeline.jobs(&RunScope::Job(job_id.clone())).await.unwrap().pop().unwrap();
        assert_eq!(resumed_job.event.queue_state, QueueState::Queued);
        assert_eq!(fs::read(&one_pace_path).unwrap(), b"preserved-one-pace-bytes");
        let sources_json: serde_json::Value =
            serde_json::from_slice(&fs::read(job_dir_path.join("sources.json")).unwrap()).unwrap();
        assert_eq!(sources_json["293688544-001"]["studio"], "Shachiburi");

        // 2) Восстановление по URL страницы с плеером (`<video><source src="...">`).
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            while let Ok((mut socket, _)) = listener.accept().await {
                tokio::spawn(async move {
                    let mut buf = [0u8; 2048];
                    let n = socket.read(&mut buf).await.unwrap_or(0);
                    let req = String::from_utf8_lossy(&buf[..n]);
                    let (ct, body): (&str, Vec<u8>) = if req.starts_with("GET /ep/422 ") {
                        (
                            "text/html; charset=utf-8",
                            format!("<html><video><source src=\"http://{addr}/stream/422.mp4\" label=\"Русская\"></video></html>").into_bytes(),
                        )
                    } else {
                        ("video/mp4", b"downloaded-player-donor-mp4".to_vec())
                    };
                    let header = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: {ct}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        body.len()
                    );
                    let _ = socket.write_all(header.as_bytes()).await;
                    let _ = socket.write_all(&body).await;
                });
            }
        });

        let resolver = DonorResolver::with_adapters(
            DonorResolverConfig {
                ffprobe: mock_ffprobe.clone(),
                ..DonorResolverConfig::default()
            },
            Vec::new(),
        )
        .unwrap();
        let resolved = resolver
            .resolve_and_download_direct_url(
                422,
                "Shachiburi",
                &donor_cache_dir,
                &format!("http://{addr}/ep/{{ep}}"),
                None,
                &mut |_| {},
            )
            .await
            .unwrap();
        register_job_sources(
            &job_dir_path,
            "293688544-001",
            &one_pace_path,
            &[resolved.path.clone()],
            "Shachiburi",
        )
        .unwrap();
        let updated_sources: serde_json::Value =
            serde_json::from_slice(&fs::read(job_dir_path.join("sources.json")).unwrap()).unwrap();
        assert!(
            updated_sources["293688544-001"]["donor"]
                .as_str()
                .unwrap()
                .contains("ep_0422.mkv")
        );
        assert_eq!(fs::read(&one_pace_path).unwrap(), b"preserved-one-pace-bytes");
    }
}
