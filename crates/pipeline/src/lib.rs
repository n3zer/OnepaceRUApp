//! SQLite-backed orchestration for media jobs.

mod checkpoint;
pub mod housekeeping;
pub mod pairing;
mod process;
mod queue;
#[cfg(test)]
mod tests;

use std::{
    future::Future,
    io,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

pub use checkpoint::{MANIFEST_CHECKPOINT_KEY, ManifestCheckpoint};
pub use core_types::{JobStatus, QaIssue};
pub use housekeeping::{PublishedOutputs, post_approve_housekeeping, publish_job_outputs};
pub use process::{ProcessError, ProcessOutput, run_process_streaming, run_process_with_watchdog};
use serde::{Deserialize, Serialize};
use thiserror::Error;
use tokio::{
    sync::{OwnedSemaphorePermit, Semaphore, broadcast, watch},
    task::JoinSet,
    time,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Stage {
    Download,
    Ingest,
    Match,
    Calibrate,
    BuildAudio,
    Audit,
    Upload,
}

impl Stage {
    const ALL: [Self; 7] = [
        Self::Download,
        Self::Ingest,
        Self::Match,
        Self::Calibrate,
        Self::BuildAudio,
        Self::Audit,
        Self::Upload,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Download => "download",
            Self::Ingest => "ingest",
            Self::Match => "match",
            Self::Calibrate => "calibrate",
            Self::BuildAudio => "build-audio",
            Self::Audit => "audit",
            Self::Upload => "upload",
        }
    }

    fn index(self) -> i64 {
        self as i64
    }
    fn next(self) -> Option<Self> {
        Self::ALL.get(self as usize + 1).copied()
    }
    fn overall(self, progress: f64) -> f64 {
        (self.index() as f64 * 100.0 + progress) / Self::ALL.len() as f64
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, sqlx::Type)]
#[sqlx(type_name = "TEXT")]
pub enum QueueState {
    Queued,
    Paused,
    Cancelled,
    Finished,
}

#[derive(Debug, Clone, Serialize)]
pub struct ProgressEvent {
    pub job_id: String,
    pub stage: Stage,
    /// Overall job completion, from 0 to 100.
    pub progress_pct: f64,
    pub status: JobStatus,
    pub queue_state: QueueState,
}

#[derive(Debug, Clone, Serialize)]
pub struct QueuedJob {
    pub event: ProgressEvent,
    pub batch_id: String,
    pub episode_id: String,
    pub studio: String,
    pub priority: i64,
    pub manifest_path: PathBuf,
    pub error: Option<String>,
    pub last_completed_stage: Option<Stage>,
    pub audio_only: bool,
}

#[derive(Debug, Clone)]
pub enum EpisodeSelection {
    Episodes(Vec<String>),
    Arc(String),
}

#[derive(Debug, Clone)]
pub struct BatchRequest {
    pub episodes: EpisodeSelection,
    pub studio: String,
    /// Higher values run first. Equal priorities are FIFO.
    pub priority: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct Batch {
    pub batch_id: String,
    pub job_ids: Vec<String>,
}

#[derive(Debug, Clone, Default)]
pub enum RunScope {
    #[default]
    All,
    Batch(String),
    Job(String),
}

pub const SELF_HEAL_METADATA_KEY: &str = "self_heal_attempted";

#[derive(Debug, Clone, Copy)]
pub enum FinalVerdict {
    AutoApprove,
    NeedsReview,
    Failed,
}

/// Evaluates final pipeline verdict after audio QA (and any self-healing pass):
/// promotes to `AutoApprove` once `critical_risky_cuts == 0` and score passes threshold.
pub fn verdict_from_audit(
    score: u8,
    critical_risky_cuts: usize,
    container_ok: bool,
) -> FinalVerdict {
    verdict_from_audit_with_min_score(score, critical_risky_cuts, container_ok, 90)
}

/// Evaluates final pipeline verdict against a configurable `min_auto_approve_score`.
pub fn verdict_from_audit_with_min_score(
    score: u8,
    critical_risky_cuts: usize,
    container_ok: bool,
    min_auto_approve_score: u8,
) -> FinalVerdict {
    if !container_ok || score < 70 || critical_risky_cuts > 5 {
        FinalVerdict::Failed
    } else if critical_risky_cuts == 0 && score >= min_auto_approve_score.clamp(50, 100) {
        FinalVerdict::AutoApprove
    } else {
        FinalVerdict::NeedsReview
    }
}

impl From<FinalVerdict> for JobStatus {
    fn from(verdict: FinalVerdict) -> Self {
        match verdict {
            FinalVerdict::AutoApprove => Self::AutoApprove,
            FinalVerdict::NeedsReview => Self::NeedsReview,
            FinalVerdict::Failed => Self::Failed,
        }
    }
}

pub enum StageOutcome {
    Advance(Vec<QaIssue>),
    WaitUserTrack(Vec<QaIssue>),
    Finish(FinalVerdict, Vec<QaIssue>),
}

pub type StageError = Box<dyn std::error::Error + Send + Sync>;

/// Implementations can be run again after interruption. Publish artifacts and
/// external side effects idempotently and let dropped futures release resources.
pub trait StageRunner: Send + Sync {
    /// Return false for stages with work that cannot be stopped by dropping
    /// their future. A cancellation still prevents any later stages.
    fn interruptible(&self, _stage: Stage) -> bool {
        true
    }

    fn run_stage(
        &self,
        job: QueuedJob,
        progress: StageProgress,
    ) -> impl Future<Output = Result<StageOutcome, StageError>> + Send;
}

#[derive(Clone)]
pub struct StageProgress(watch::Sender<f64>);

impl StageProgress {
    /// Report local stage progress. Values are clamped and cannot move backwards.
    pub fn report(&self, progress_pct: f64) {
        if progress_pct.is_finite() {
            self.0.send_if_modified(|current| {
                let next = progress_pct.clamp(0.0, 100.0);
                if next <= *current {
                    return false;
                }
                *current = next;
                true
            });
        }
    }
}

#[derive(Debug, Error)]
pub enum PipelineError {
    #[error(transparent)]
    Io(#[from] io::Error),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
    #[error(transparent)]
    Storage(#[from] storage::StorageError),
    #[error(transparent)]
    Database(#[from] sqlx::Error),
    #[error(transparent)]
    Task(#[from] tokio::task::JoinError),
    #[error("CPU concurrency must be 1 or 2")]
    CpuLimit,
    #[error("studio and episode selection must be nonempty")]
    EmptyBatch,
    #[error("catalog episode {0} does not exist")]
    UnknownEpisode(String),
    #[error("catalog arc {0} has no episodes")]
    UnknownArc(String),
    #[error("pipeline job {0} does not exist")]
    UnknownJob(String),
    #[error(
        "Job is still processing. Pause it and wait for the current stage to stop before deleting it."
    )]
    DeleteActiveJob,
    #[error("cannot {operation} job {job_id} in state {state:?}")]
    InvalidControl {
        job_id: String,
        operation: &'static str,
        state: QueueState,
    },
    #[error("a pipeline worker already owns this database")]
    WorkerBusy,
    #[error("QA timestamp {0} exceeds SQLite's integer range")]
    QaTimestamp(u64),
    #[error("manifest at {} belongs to another job", .0.display())]
    ManifestJobMismatch(PathBuf),
    #[error("job {0} has no completed calibration checkpoint to rebuild from")]
    AudioNotReady(String),
}

#[derive(Clone)]
pub struct PipelineManager {
    queue: queue::Queue,
    jobs_root: PathBuf,
    download_pool: Arc<Semaphore>,
    cpu_pool: Arc<Semaphore>,
    upload_pool: Arc<Semaphore>,
    events: broadcast::Sender<ProgressEvent>,
}

impl PipelineManager {
    pub async fn open(
        database: &Path,
        jobs_root: &Path,
        cpu_limit: usize,
    ) -> Result<Self, PipelineError> {
        if !(1..=4).contains(&cpu_limit) {
            return Err(PipelineError::CpuLimit);
        }
        let queue = queue::Queue::open(database).await?;
        let (events, _) = broadcast::channel(256);
        Ok(Self {
            queue,
            jobs_root: std::path::absolute(jobs_root)?,
            events,
            download_pool: Arc::new(Semaphore::new(2)),
            cpu_pool: Arc::new(Semaphore::new(cpu_limit)),
            upload_pool: Arc::new(Semaphore::new(1)),
        })
    }

    pub fn subscribe(&self) -> broadcast::Receiver<ProgressEvent> {
        self.events.subscribe()
    }

    pub async fn enqueue(&self, request: BatchRequest) -> Result<Batch, PipelineError> {
        let (batch, jobs) = self.queue.enqueue(request, &self.jobs_root).await?;
        for job in jobs {
            self.emit(job.event);
        }
        Ok(batch)
    }

    pub async fn prepare_local_batch(
        &self,
        specs: &[pairing::LocalBatchPairSpec],
        reverify_approved: bool,
    ) -> Result<pairing::PreparedBatchArc, PipelineError> {
        let (prepared, jobs) = self
            .queue
            .prepare_local_batch(specs, &self.jobs_root, reverify_approved)
            .await?;
        for job in jobs {
            self.emit(job.event);
        }
        Ok(prepared)
    }

    pub async fn jobs(&self, scope: &RunScope) -> Result<Vec<QueuedJob>, PipelineError> {
        self.queue.jobs(scope).await
    }

    /// Pause at the next stage boundary. An in-flight stage can finish and checkpoint.
    pub async fn pause(&self, id: &str) -> Result<(), PipelineError> {
        self.control(id, queue::Control::Pause).await
    }
    /// Resume a paused job or retry its failed stage.
    pub async fn resume(&self, id: &str) -> Result<(), PipelineError> {
        self.control(id, queue::Control::Resume).await
    }

    /// Requeue the job at BuildAudio. The next worker pass uses the existing
    /// EDL and calibration, then stops after Audit even if it approves the job.
    pub async fn rebuild_audio_only(&self, job_id: &str) -> Result<(), PipelineError> {
        let _worker = self.queue.lock_worker()?;
        self.queue.sync_manifest(job_id).await?;
        self.queue.recover().await?;
        let job = self.queue.rebuild_audio_only(job_id).await?;
        self.queue.sync_manifest(job_id).await?;
        self.emit(job.event);
        Ok(())
    }
    pub async fn cancel(&self, id: &str) -> Result<(), PipelineError> {
        self.control(id, queue::Control::Cancel).await
    }

    /// Remove an inactive job and its dependent database records from the queue.
    pub async fn delete_job(&self, id: &str) -> Result<(), PipelineError> {
        self.queue.delete_job(id).await
    }

    pub async fn reprioritize(&self, id: &str, priority: i64) -> Result<(), PipelineError> {
        self.control(id, queue::Control::Prioritize(priority)).await
    }

    async fn control(&self, id: &str, operation: queue::Control) -> Result<(), PipelineError> {
        let job = self.queue.control(id, operation).await?;
        self.emit(job.event);
        Ok(())
    }

    /// Drain runnable jobs in the given scope. Paused jobs stay in SQLite. Only
    /// one worker may drain a database, so separate CLI processes share the limits.
    pub async fn run<R: StageRunner + 'static>(
        &self,
        scope: RunScope,
        runner: Arc<R>,
    ) -> Result<(), PipelineError> {
        let _worker = self.queue.lock_worker()?;
        self.queue.sync_pending_manifests().await?;
        self.queue.recover().await?;
        let mut tasks = JoinSet::new();
        loop {
            for job in self.queue.ready(&scope).await? {
                let pool = match job.event.stage {
                    Stage::Download => &self.download_pool,
                    Stage::Upload => &self.upload_pool,
                    _ => &self.cpu_pool,
                };
                let Ok(permit) = pool.clone().try_acquire_owned() else {
                    continue;
                };
                if let Some(job) = self.queue.claim(&job).await? {
                    self.emit(job.event.clone());
                    let manager = self.clone();
                    let runner = Arc::clone(&runner);
                    tasks.spawn(async move { manager.run_stage(job, runner, permit).await });
                }
            }
            if tasks.is_empty() {
                return Ok(());
            }
            tokio::select! {
                result = tasks.join_next() => { if let Some(result) = result { result??; } }
                _ = time::sleep(Duration::from_millis(100)) => {}
            }
        }
    }

    async fn run_stage<R: StageRunner>(
        &self,
        job: QueuedJob,
        runner: Arc<R>,
        _permit: OwnedSemaphorePermit,
    ) -> Result<(), PipelineError> {
        let interruptible = runner.interruptible(job.event.stage);
        let (tx, mut progress) = watch::channel(0.0);
        let stage = runner.run_stage(job.clone(), StageProgress(tx));
        let monitor = async {
            let mut poll = time::interval(Duration::from_millis(100));
            loop {
                tokio::select! {
                    Ok(()) = progress.changed() => {
                        let pct = *progress.borrow_and_update();
                        if let Some(updated) = self.queue.progress(&job, pct).await? {
                            self.emit(updated.event);
                        }
                    }
                    _ = poll.tick(), if interruptible => {
                        if let Some(cancelled) = self.queue.release_cancelled(&job.event.job_id).await? {
                            return Ok::<_, PipelineError>(cancelled);
                        }
                    }
                }
            }
        };
        // Keep polling the runner when queue updates are waiting for a SQLite write lock.
        let event = tokio::select! {
            result = stage => {
                let finished = self.queue.finish(&job, result).await?;
                self.queue.sync_manifest(&job.event.job_id).await?;
                finished.event
            }
            cancelled = monitor => cancelled?.event,
        };
        self.emit(event);
        Ok(())
    }

    fn emit(&self, event: ProgressEvent) {
        let _ = self.events.send(event);
    }
}
