use std::{
    collections::{BTreeMap, HashMap},
    path::{Path, PathBuf},
    sync::{Arc, RwLock},
    time::Instant,
};

use anyhow::Result;
use core_types::JobStatus;
use pipeline::{
    QueueState, QueuedJob, RunScope, Stage,
    pairing::{BatchArcPreview, LocalBatchPairSpec, PairArcOptions, pair_arc_directories},
};
use qa_auditor::audit::{AuditReport, REPORT_FILE};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, State};

use crate::{BridgeResult, Dashboard, bridge, runner, settings};

#[derive(Default)]
pub(crate) struct BatchArcState {
    inner: RwLock<Option<TrackedBatch>>,
}

#[derive(Clone)]
struct TrackedBatch {
    batch_id: String,
    arc: Option<String>,
    studio: String,
    started: Instant,
    started_at_ms: i64,
    cancelled: bool,
    episodes: Vec<TrackedEpisode>,
}

#[derive(Clone)]
struct TrackedEpisode {
    job_id: String,
    episode_id: String,
    arc: String,
    episode_number: i64,
    title: String,
    studio: String,
    started: Option<Instant>,
    finished_secs: Option<f64>,
}

#[derive(Deserialize)]
pub(crate) struct PreviewBatchArcRequest {
    pub onepace_dir: String,
    pub donor_dir: String,
    pub studio: Option<String>,
    pub arc_filter: Option<String>,
    pub start_episode: Option<i64>,
    pub limit: Option<usize>,
}

#[derive(Deserialize)]
pub(crate) struct StartBatchArcPair {
    pub episode_id: String,
    pub studio: Option<String>,
    pub one_pace_path: String,
    pub donor_paths: Vec<String>,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

fn default_true() -> bool {
    true
}

#[derive(Deserialize)]
pub(crate) struct StartBatchArcRequest {
    pub onepace_dir: String,
    pub donor_dir: String,
    pub studio: Option<String>,
    pub arc: Option<String>,
    pub pairs: Vec<StartBatchArcPair>,
    #[serde(default)]
    pub reverify_approved: bool,
}

#[derive(Clone, Serialize)]
pub(crate) struct BatchArcEpisodeProgress {
    pub job_id: String,
    pub episode_id: String,
    pub arc: String,
    pub episode_number: i64,
    pub title: String,
    pub studio: String,
    pub stage: Stage,
    pub progress_pct: f64,
    pub status: JobStatus,
    pub queue_state: QueueState,
    pub qa_score: Option<u8>,
    pub elapsed_secs: f64,
    pub risky_cuts: Vec<String>,
    pub error: Option<String>,
}

#[derive(Clone, Serialize)]
pub(crate) struct BatchArcRunStatus {
    pub active: bool,
    pub cancelled: bool,
    pub batch_id: String,
    pub arc: Option<String>,
    pub studio: String,
    pub started_at_ms: i64,
    pub elapsed_secs: f64,
    pub total: usize,
    pub completed: usize,
    pub approved: usize,
    pub needs_review: usize,
    pub failed: usize,
    pub export_library_dir: Option<String>,
    pub auto_clean_cache_on_approve: bool,
    pub episodes: Vec<BatchArcEpisodeProgress>,
}

impl BatchArcState {
    pub(crate) fn tracks_job(&self, job_id: &str) -> bool {
        self.inner
            .read()
            .ok()
            .and_then(|guard| {
                guard
                    .as_ref()
                    .map(|batch| batch.episodes.iter().any(|ep| ep.job_id == job_id))
            })
            .unwrap_or(false)
    }

    pub(crate) fn touch_progress(&self, job_id: &str, status: JobStatus, queue_state: QueueState) {
        if let Ok(mut guard) = self.inner.write()
            && let Some(batch) = guard.as_mut()
            && let Some(ep) = batch.episodes.iter_mut().find(|item| item.job_id == job_id)
        {
            if status == JobStatus::Running && ep.started.is_none() {
                ep.started = Some(Instant::now());
            }
            if matches!(queue_state, QueueState::Finished | QueueState::Cancelled)
                && ep.finished_secs.is_none()
            {
                ep.finished_secs = Some(ep.started.map_or(0.0, |s| s.elapsed().as_secs_f64()));
            }
        }
    }
}

async fn build_status_snapshot(
    state: &Dashboard,
    batch_state: &BatchArcState,
) -> Result<Option<BatchArcRunStatus>> {
    let snapshot = batch_state
        .inner
        .read()
        .ok()
        .and_then(|guard| guard.clone());
    let Some(batch) = snapshot else {
        return Ok(None);
    };

    let active_settings = settings::active_settings();
    let export_dir = active_settings
        .export_library_dir
        .as_deref()
        .map(|raw| settings::resolve_path_from(&state.root, raw).to_string_lossy().into_owned());

    let mut all_jobs = state.pipeline.jobs(&RunScope::All).await?;
    let mut job_map: HashMap<String, QueuedJob> = all_jobs
        .drain(..)
        .map(|mut job| {
            job.manifest_path = crate::resolve_manifest_path(&state.root, &job.manifest_path);
            (job.event.job_id.clone(), job)
        })
        .collect();

    let mut episodes = Vec::with_capacity(batch.episodes.len());
    let mut completed = 0usize;
    let mut approved = 0usize;
    let mut needs_review = 0usize;
    let mut failed = 0usize;
    let mut still_running = false;

    for tracked in &batch.episodes {
        let live = job_map.remove(&tracked.job_id);
        let (stage, progress_pct, status, queue_state, error, qa_score) = match &live {
            Some(job) => {
                let job_dir = job.manifest_path.parent().unwrap_or_else(|| Path::new("."));
                let report: Option<AuditReport> =
                    runner::read_json(&job_dir.join(REPORT_FILE)).ok().flatten();
                (
                    job.event.stage,
                    job.event.progress_pct,
                    job.event.status,
                    job.event.queue_state,
                    job.error.clone(),
                    report.map(|r| u8::from(r.quality_score)),
                )
            }
            None => (
                Stage::Download,
                0.0,
                JobStatus::Failed,
                QueueState::Finished,
                Some("Job no longer in queue".into()),
                None,
            ),
        };

        let mut risky_cuts = Vec::new();
        if matches!(status, JobStatus::NeedsReview | JobStatus::Failed)
            && let Ok(issues) = state.repository.qa_issues(&tracked.job_id).await
        {
            for issue in issues {
                if let Some(ms) = issue.timestamp_ms {
                    risky_cuts.push(format!("{} @ {} ms", issue.code, ms));
                }
            }
        }

        if matches!(queue_state, QueueState::Finished | QueueState::Cancelled) {
            completed += 1;
            match status {
                JobStatus::AutoApprove => approved += 1,
                JobStatus::NeedsReview | JobStatus::WaitUserTrack => needs_review += 1,
                _ => failed += 1,
            }
        } else {
            still_running = true;
        }

        let elapsed_secs = tracked
            .finished_secs
            .unwrap_or_else(|| tracked.started.map_or(0.0, |s| s.elapsed().as_secs_f64()));

        episodes.push(BatchArcEpisodeProgress {
            job_id: tracked.job_id.clone(),
            episode_id: tracked.episode_id.clone(),
            arc: tracked.arc.clone(),
            episode_number: tracked.episode_number,
            title: tracked.title.clone(),
            studio: tracked.studio.clone(),
            stage,
            progress_pct,
            status,
            queue_state,
            qa_score,
            elapsed_secs,
            risky_cuts,
            error,
        });
    }

    Ok(Some(BatchArcRunStatus {
        active: still_running && !batch.cancelled,
        cancelled: batch.cancelled,
        batch_id: batch.batch_id,
        arc: batch.arc,
        studio: batch.studio,
        started_at_ms: batch.started_at_ms,
        elapsed_secs: batch.started.elapsed().as_secs_f64(),
        total: batch.episodes.len(),
        completed,
        approved,
        needs_review,
        failed,
        export_library_dir: export_dir,
        auto_clean_cache_on_approve: active_settings.auto_clean_cache_on_approve,
        episodes,
    }))
}

pub(crate) async fn emit_if_tracked(app: &AppHandle, progress: &pipeline::ProgressEvent) {
    let Some(batch_state) = app.try_state::<Arc<BatchArcState>>() else {
        return;
    };
    if !batch_state.tracks_job(&progress.job_id) {
        return;
    }
    batch_state.touch_progress(&progress.job_id, progress.status, progress.queue_state);
    if let Some(dashboard) = app.try_state::<Dashboard>()
        && let Ok(Some(status)) = build_status_snapshot(&dashboard, &batch_state).await
    {
        let _ = app.emit_to("main", "batch-arc-updated", &status);
    }
}

#[tauri::command]
pub(crate) async fn preview_batch_arc(
    state: State<'_, Dashboard>,
    request: PreviewBatchArcRequest,
) -> BridgeResult<BatchArcPreview> {
    bridge(
        async {
            let active = settings::active_settings();
            let ffprobe = settings::resolve_configured_tool(&state.root, &active.ffprobe_path, "ffprobe");
            let existing = state.pipeline.jobs(&RunScope::All).await?;
            let preview = pair_arc_directories(
                &state.repository,
                &existing,
                Path::new(&request.onepace_dir),
                Path::new(&request.donor_dir),
                &PairArcOptions {
                    studio: request.studio.as_deref(),
                    preferred_studios: &active.preferred_studios,
                    arc_filter: request.arc_filter.as_deref(),
                    start_episode: request.start_episode,
                    limit: request.limit,
                    ffprobe_path: ffprobe.is_file().then_some(ffprobe.as_path()),
                },
            )
            .await?;
            Ok(preview)
        }
        .await,
    )
}

#[tauri::command]
pub(crate) async fn start_batch_arc(
    app: AppHandle,
    state: State<'_, Dashboard>,
    batch_state: State<'_, Arc<BatchArcState>>,
    request: StartBatchArcRequest,
) -> BridgeResult<BatchArcRunStatus> {
    bridge(
        async {
            let active = settings::active_settings();
            let fallback_studio = request
                .studio
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .or_else(|| active.preferred_studios.first().cloned())
                .unwrap_or_else(|| "AniMedia".into());

            let asset_scope = app.asset_protocol_scope();
            let _ = asset_scope.allow_directory(&request.onepace_dir, true);
            let _ = asset_scope.allow_directory(&request.donor_dir, true);

            let selected_pairs: Vec<&StartBatchArcPair> = request
                .pairs
                .iter()
                .filter(|pair| pair.enabled && !pair.donor_paths.is_empty())
                .collect();
            let specs: Vec<LocalBatchPairSpec> = selected_pairs
                .iter()
                .map(|pair| LocalBatchPairSpec {
                    episode_id: pair.episode_id.clone(),
                    studio: pair
                        .studio
                        .as_deref()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .unwrap_or(&fallback_studio)
                        .to_owned(),
                    one_pace_path: PathBuf::from(&pair.one_pace_path),
                    donor_paths: pair.donor_paths.iter().map(PathBuf::from).collect(),
                    reference_audio_stream: None,
                    donor_ru_stream: None,
                })
                .collect();

            let prepared = state
                .pipeline
                .prepare_local_batch(&specs, request.reverify_approved)
                .await?;

            let catalog = state.repository.list_episodes_with_progress().await?;
            let ep_map: BTreeMap<String, core_types::EpisodeCatalogEntry> =
                catalog.into_iter().map(|e| (e.id.clone(), e)).collect();

            let mut tracked_episodes = Vec::with_capacity(prepared.job_ids.len());
            for (index, job_id) in prepared.job_ids.iter().enumerate() {
                let spec = &specs[index];
                let entry = ep_map.get(&spec.episode_id);
                let reused = prepared.reused_approved.contains(job_id);
                tracked_episodes.push(TrackedEpisode {
                    job_id: job_id.clone(),
                    episode_id: spec.episode_id.clone(),
                    arc: entry.map_or_else(
                        || request.arc.clone().unwrap_or_else(|| "Arc".into()),
                        |e| e.arc.clone(),
                    ),
                    episode_number: entry.map_or(0, |e| i64::from(e.episode_number)),
                    title: entry.map_or_else(|| spec.episode_id.clone(), |e| e.title.clone()),
                    studio: spec.studio.clone(),
                    started: Some(Instant::now()),
                    finished_secs: reused.then_some(0.0),
                });
            }

            {
                let mut guard = batch_state
                    .inner
                    .write()
                    .map_err(|_| anyhow::anyhow!("Batch state lock poisoned"))?;
                *guard = Some(TrackedBatch {
                    batch_id: prepared.batch_id.clone(),
                    arc: request.arc.or_else(|| {
                        tracked_episodes.first().map(|ep| ep.arc.clone())
                    }),
                    studio: fallback_studio,
                    started: Instant::now(),
                    started_at_ms: chrono::Utc::now().timestamp_millis(),
                    cancelled: false,
                    episodes: tracked_episodes,
                });
            }

            state.wake.notify_one();
            let status = build_status_snapshot(&state, &batch_state)
                .await?
                .unwrap();
            let _ = app.emit_to("main", "batch-arc-updated", &status);
            Ok(status)
        }
        .await,
    )
}

#[tauri::command]
pub(crate) async fn cancel_batch_arc(
    app: AppHandle,
    state: State<'_, Dashboard>,
    batch_state: State<'_, Arc<BatchArcState>>,
) -> BridgeResult<Option<BatchArcRunStatus>> {
    bridge(
        async {
            let job_ids: Vec<String> = {
                let mut guard = batch_state
                    .inner
                    .write()
                    .map_err(|_| anyhow::anyhow!("Batch state lock poisoned"))?;
                let Some(batch) = guard.as_mut() else {
                    return Ok(None);
                };
                batch.cancelled = true;
                batch.episodes.iter().map(|e| e.job_id.clone()).collect()
            };
            for id in job_ids {
                let _ = state.pipeline.cancel(&id).await;
            }
            let status = build_status_snapshot(&state, &batch_state).await?;
            if let Some(ref s) = status {
                let _ = app.emit_to("main", "batch-arc-updated", s);
            }
            Ok(status)
        }
        .await,
    )
}

#[tauri::command]
pub(crate) async fn get_batch_arc_status(
    state: State<'_, Dashboard>,
    batch_state: State<'_, Arc<BatchArcState>>,
) -> BridgeResult<Option<BatchArcRunStatus>> {
    bridge(build_status_snapshot(&state, &batch_state).await)
}
