#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod player;
mod runner;

use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use anyhow::{Context, Result, bail};
use pipeline::{Batch, BatchRequest, EpisodeSelection, PipelineManager, QueuedJob, RunScope};
use qa_auditor::audit::{AuditReport, REPORT_FILE};
use serde::{Deserialize, Serialize};
use sqlx::{
    SqlitePool,
    sqlite::{SqliteConnectOptions, SqlitePoolOptions},
};
use storage::{Repository, StoredQaIssue};
use tauri::{Emitter, Manager, State};
use tokio::sync::{Notify, broadcast::error::RecvError};

struct Dashboard {
    repository: Repository,
    catalog: SqlitePool,
    pipeline: PipelineManager,
    wake: Arc<Notify>,
}

type BridgeResult<T> = Result<T, String>;

fn bridge<T>(result: Result<T>) -> BridgeResult<T> {
    result.map_err(|error| format!("{error:#}"))
}

#[derive(Serialize, sqlx::FromRow)]
struct CatalogEpisode {
    id: String,
    arc: String,
    episode_number: i64,
    title: String,
}

#[tauri::command]
async fn list_catalog(state: State<'_, Dashboard>) -> BridgeResult<Vec<CatalogEpisode>> {
    bridge(sqlx::query_as("SELECT id, arc, episode_number, title FROM episodes ORDER BY arc COLLATE NOCASE, episode_number, id")
        .fetch_all(&state.catalog).await.context("Could not read the episode catalog"))
}

#[derive(Serialize)]
struct JobView {
    #[serde(flatten)]
    job: QueuedJob,
    qa_score: Option<u8>,
    playable: bool,
    reviewable: bool,
    telegram_ready: bool,
}

impl JobView {
    fn from_job(job: QueuedJob) -> Result<Self> {
        let directory = job_dir(&job)?;
        let playable = directory
            .join(audio_engine::assembly::FINAL_MKV_FILE)
            .is_file();
        let telegram_ready = directory
            .join(audio_engine::assembly::TELEGRAM_MP4_FILE)
            .is_file();
        let report_path = directory.join(REPORT_FILE);
        let report: Option<AuditReport> = runner::read_json(&report_path).ok().flatten();
        let qa_score = report.as_ref().map(|report| u8::from(report.quality_score));
        Ok(Self {
            job,
            qa_score,
            playable,
            reviewable: report_path.is_file(),
            telegram_ready,
        })
    }
}

#[tauri::command]
async fn list_jobs(state: State<'_, Dashboard>) -> BridgeResult<Vec<JobView>> {
    bridge(
        async {
            state
                .pipeline
                .jobs(&RunScope::All)
                .await?
                .into_iter()
                .map(JobView::from_job)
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
            state.wake.notify_one();
            Ok(batch)
        }
        .await,
    )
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
async fn retry_job(job_id: String, state: State<'_, Dashboard>) -> BridgeResult<()> {
    bridge(
        async {
            let job = find_job(&state, job_id.clone()).await?;
            if job.event.status == pipeline::JobStatus::NeedsReview {
                state.pipeline.rebuild_audio_only(&job_id).await?;
            } else {
                state.pipeline.resume(&job_id).await?;
            }
            state.wake.notify_one();
            Ok(())
        }
        .await,
    )
}

#[derive(Serialize)]
struct QaFinding {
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
struct QaView {
    report: Option<AuditReport>,
    issues: Vec<QaFinding>,
}

#[tauri::command]
async fn inspect_qa(job_id: String, state: State<'_, Dashboard>) -> BridgeResult<QaView> {
    bridge(
        async {
            let job = find_job(&state, job_id).await?;
            let report = runner::read_json(&job_dir(&job)?.join(REPORT_FILE))?;
            let issues = state
                .repository
                .qa_issues(&job.event.job_id)
                .await?
                .into_iter()
                .map(Into::into)
                .collect();
            Ok(QaView { report, issues })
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
        async {
            let job = find_job(&state, job_id).await?;
            let directory = job_dir(&job)?.canonicalize()?;
            let media = directory
                .join(audio_engine::assembly::FINAL_MKV_FILE)
                .canonicalize()
                .context("The final MKV is still unavailable")?;
            if !media.starts_with(&directory) || !media.is_file() {
                bail!("Invalid playback artifact");
            }
            let title = state
                .repository
                .get_episode(&job.episode_id)
                .await?
                .map(|episode| episode.title)
                .unwrap_or_else(|| job.episode_id.clone());
            player.open(&app, media, title).await
        }
        .await,
    )
}

async fn find_job(state: &Dashboard, id: String) -> Result<QueuedJob> {
    state
        .pipeline
        .jobs(&RunScope::Job(id))
        .await?
        .into_iter()
        .next()
        .context("Pipeline job not found")
}

fn job_dir(job: &QueuedJob) -> Result<&Path> {
    job.manifest_path.parent().context("Invalid job directory")
}

fn data_root(app: &tauri::AppHandle) -> Result<PathBuf> {
    if let Some(home) = std::env::var_os("ONEPACE_SYNC_HOME") {
        return Ok(std::path::absolute(home)?);
    }
    let directory = std::env::current_dir()?;
    if let Some(workspace) = directory
        .ancestors()
        .find(|path| path.join("crates/pipeline/Cargo.toml").is_file())
    {
        return Ok(workspace.to_owned());
    }
    Ok(app.path().app_local_data_dir()?)
}

async fn start(app: tauri::AppHandle, root: PathBuf) -> Result<()> {
    tokio::fs::create_dir_all(&root).await?;
    let database = root.join("onepace.db");
    let repository = Repository::open(&database).await?;
    let catalog = SqlitePoolOptions::new()
        .max_connections(2)
        .connect_with(
            SqliteConnectOptions::new()
                .filename(&database)
                .read_only(true)
                .busy_timeout(Duration::from_secs(5)),
        )
        .await?;
    let pipeline = PipelineManager::open(&database, &root.join("jobs"), 1).await?;
    let wake = Arc::new(Notify::new());
    let mut events = pipeline.subscribe();
    app.manage(Dashboard {
        repository,
        catalog,
        pipeline: pipeline.clone(),
        wake: wake.clone(),
    });
    let event_app = app.clone();
    tauri::async_runtime::spawn(async move {
        loop {
            match events.recv().await {
                Ok(progress) => {
                    let _ = event_app.emit_to("main", "pipeline-progress", progress);
                }
                Err(RecvError::Lagged(_)) => {
                    let _ = event_app.emit_to("main", "pipeline-refresh", ());
                }
                Err(RecvError::Closed) => break,
            }
        }
    });
    let runner = Arc::new(runner::LocalRunner::new(root));
    wake.notify_one();
    tauri::async_runtime::spawn(async move {
        loop {
            wake.notified().await;
            loop {
                match pipeline.run(RunScope::All, runner.clone()).await {
                    Ok(()) => break,
                    Err(pipeline::PipelineError::WorkerBusy) => {
                        tokio::time::sleep(Duration::from_secs(2)).await
                    }
                    Err(error) => {
                        let _ = app.emit_to("main", "pipeline-error", error.to_string());
                        break;
                    }
                }
            }
        }
    });
    Ok(())
}

fn main() {
    tauri::Builder::default()
        .manage(player::Player::default())
        .setup(|app| {
            let handle = app.handle().clone();
            let root = data_root(&handle)?;
            tauri::async_runtime::block_on(start(handle, root))?;
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            list_catalog,
            list_jobs,
            queue_batch,
            pause_job,
            retry_job,
            inspect_qa,
            play_job,
            player::player_attach,
            player::player_state,
            player::player_control
        ])
        .run(tauri::generate_context!())
        .expect("Could not start OnePace Sync desktop");
}
