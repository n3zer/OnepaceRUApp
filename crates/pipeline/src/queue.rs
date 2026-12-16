use std::{
    collections::HashSet,
    fs::{File, OpenOptions},
    path::{Path, PathBuf},
    time::Duration,
};

use sqlx::{
    FromRow, Sqlite, SqlitePool, Transaction,
    sqlite::{SqliteConnectOptions, SqlitePoolOptions, SqliteSynchronous},
    types::Json,
};
use uuid::Uuid;

use super::{
    Batch, BatchRequest, EpisodeSelection, JobStatus, PipelineError, ProgressEvent, QaIssue,
    QueueState, QueuedJob, RunScope, Stage, StageError, StageOutcome, checkpoint as manifest,
};

const SELECT: &str = "SELECT j.id, j.batch_id, j.episode_id, json_quote(j.status) AS status,
    j.progress_pct, j.manifest_path, j.error, q.studio, q.priority, q.stage, q.state, q.active,
    r.last_completed, COALESCE(r.audio_only,0) AS audio_only
    FROM pipeline_queue q JOIN jobs j ON j.id = q.job_id
    LEFT JOIN pipeline_recovery r ON r.job_id=q.job_id";

#[derive(Clone)]
pub(super) struct Queue {
    db: SqlitePool,
    worker_lock: PathBuf,
}

#[derive(FromRow)]
struct Row {
    id: String,
    batch_id: String,
    episode_id: String,
    status: Json<JobStatus>,
    progress_pct: f64,
    manifest_path: String,
    error: Option<String>,
    studio: String,
    priority: i64,
    stage: i64,
    state: QueueState,
    active: bool,
    last_completed: Option<i64>,
    audio_only: bool,
}

impl From<Row> for QueuedJob {
    fn from(row: Row) -> Self {
        Self {
            event: ProgressEvent {
                job_id: row.id,
                stage: Stage::ALL[row.stage as usize],
                progress_pct: row.progress_pct,
                status: row.status.0,
                queue_state: row.state,
            },
            batch_id: row.batch_id,
            episode_id: row.episode_id,
            studio: row.studio,
            priority: row.priority,
            manifest_path: row.manifest_path.into(),
            error: row.error,
            last_completed_stage: row.last_completed.map(|stage| Stage::ALL[stage as usize]),
            audio_only: row.audio_only,
        }
    }
}

#[derive(Clone, Copy)]
pub(super) enum Control {
    Pause,
    Resume,
    Cancel,
    Prioritize(i64),
}

impl Control {
    fn name(self) -> &'static str {
        match self {
            Self::Pause => "pause",
            Self::Resume => "resume",
            Self::Cancel => "cancel",
            Self::Prioritize(_) => "reprioritize",
        }
    }
}

impl Queue {
    pub async fn open(database: &Path) -> Result<Self, PipelineError> {
        // Storage owns the shared catalog, jobs, and QA schema. The scheduler
        // keeps its control fields in its own table in the same database.
        storage::Repository::open(database).await?;
        let database = std::fs::canonicalize(database)?;
        let mut lock = database.as_os_str().to_os_string();
        lock.push(".pipeline.lock");
        let db = SqlitePoolOptions::new()
            .connect_with(
                SqliteConnectOptions::new()
                    .filename(database)
                    .foreign_keys(true)
                    .journal_mode(sqlx::sqlite::SqliteJournalMode::Wal)
                    .synchronous(SqliteSynchronous::Normal)
                    .busy_timeout(Duration::from_secs(10)),
            )
            .await?;
        sqlx::raw_sql(include_str!("queue.sql"))
            .execute(&db)
            .await?;
        Ok(Self {
            db,
            worker_lock: lock.into(),
        })
    }

    pub fn lock_worker(&self) -> Result<File, PipelineError> {
        let file = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(&self.worker_lock)?;
        match file.try_lock() {
            Ok(()) => Ok(file),
            Err(std::fs::TryLockError::WouldBlock) => Err(PipelineError::WorkerBusy),
            Err(std::fs::TryLockError::Error(error)) => Err(error.into()),
        }
    }

    pub async fn enqueue(
        &self,
        request: BatchRequest,
        root: &Path,
    ) -> Result<(Batch, Vec<QueuedJob>), PipelineError> {
        let studio = request.studio.trim();
        if studio.is_empty() {
            return Err(PipelineError::EmptyBatch);
        }
        let mut tx = self.db.begin_with("BEGIN IMMEDIATE").await?;
        let episodes = match request.episodes {
            EpisodeSelection::Episodes(ids) => {
                if ids.is_empty() {
                    return Err(PipelineError::EmptyBatch);
                }
                let mut seen = HashSet::new();
                let mut episodes = Vec::new();
                for id in ids {
                    if !seen.insert(id.clone()) {
                        continue;
                    }
                    let exists: bool =
                        sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM episodes WHERE id=?)")
                            .bind(&id)
                            .fetch_one(&mut *tx)
                            .await?;
                    if !exists {
                        return Err(PipelineError::UnknownEpisode(id));
                    }
                    episodes.push(id);
                }
                episodes
            }
            EpisodeSelection::Arc(arc) => {
                let episodes: Vec<String> = sqlx::query_scalar(
                    "SELECT id FROM episodes WHERE arc=? ORDER BY episode_number, id",
                )
                .bind(arc.trim())
                .fetch_all(&mut *tx)
                .await?;
                if episodes.is_empty() {
                    return Err(PipelineError::UnknownArc(arc));
                }
                episodes
            }
        };
        let batch_id = Uuid::new_v4().to_string();
        let mut job_ids = Vec::new();
        let mut jobs = Vec::new();
        for episode in episodes {
            let id = Uuid::new_v4().to_string();
            let manifest = root.join(&id).join("manifest.json");
            let manifest = manifest.to_str().ok_or_else(|| {
                std::io::Error::new(std::io::ErrorKind::InvalidInput, "job root must be UTF-8")
            })?;
            sqlx::query(
                "INSERT INTO jobs(id,batch_id,episode_id,stage,manifest_path) VALUES(?,?,?,?,?)",
            )
            .bind(&id)
            .bind(&batch_id)
            .bind(episode)
            .bind(Stage::Download.name())
            .bind(manifest)
            .execute(&mut *tx)
            .await?;
            sqlx::query("INSERT INTO pipeline_queue(job_id,studio,priority,stage,state) VALUES(?,?,?,0,'Queued')")
                .bind(&id).bind(studio).bind(request.priority).execute(&mut *tx).await?;
            jobs.push(get(&mut tx, &id).await?.into());
            job_ids.push(id);
        }
        tx.commit().await?;
        Ok((Batch { batch_id, job_ids }, jobs))
    }

    pub async fn prepare_local_batch(
        &self,
        specs: &[super::pairing::LocalBatchPairSpec],
        root: &Path,
        reverify_approved: bool,
    ) -> Result<(super::pairing::PreparedBatchArc, Vec<QueuedJob>), PipelineError> {
        if specs.is_empty() {
            return Err(PipelineError::EmptyBatch);
        }
        let mut tx = self.db.begin_with("BEGIN IMMEDIATE").await?;
        let batch_id = Uuid::new_v4().to_string();
        let mut job_ids = Vec::with_capacity(specs.len());
        let mut created_or_resumed = Vec::new();
        let mut reused_approved = Vec::new();
        let mut queued_jobs = Vec::new();

        for spec in specs {
            let studio = spec.studio.trim();
            if studio.is_empty() {
                return Err(PipelineError::EmptyBatch);
            }
            let exists: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM episodes WHERE id=?)")
                .bind(&spec.episode_id)
                .fetch_one(&mut *tx)
                .await?;
            if !exists {
                return Err(PipelineError::UnknownEpisode(spec.episode_id.clone()));
            }

            let existing_id: Option<String> = sqlx::query_scalar(
                "SELECT j.id FROM jobs j
                 JOIN pipeline_queue q ON q.job_id = j.id
                 WHERE j.episode_id = ? AND lower(q.studio) = lower(?)
                 ORDER BY
                   CASE j.status
                     WHEN 'AutoApprove' THEN 3
                     WHEN 'NeedsReview' THEN 2
                     WHEN 'Running' THEN 2
                     WHEN 'Pending' THEN 2
                     ELSE 1
                   END DESC,
                   j.rowid DESC
                 LIMIT 1",
            )
            .bind(&spec.episode_id)
            .bind(studio)
            .fetch_optional(&mut *tx)
            .await?;

            if let Some(id) = existing_id {
                let row = get(&mut tx, &id).await?;
                let existing_manifest = PathBuf::from(&row.manifest_path);
                let existing_dir = existing_manifest
                    .parent()
                    .map(Path::to_path_buf)
                    .unwrap_or_else(|| root.join(&id));
                let final_mkv_ready = existing_dir.join("final.mkv").is_file();

                if row.status.0 == JobStatus::AutoApprove && !reverify_approved && final_mkv_ready {
                    job_ids.push(id.clone());
                    reused_approved.push(id);
                    continue;
                }

                if !row.active {
                    super::pairing::write_job_sources_file(&existing_dir, spec)?;
                    let reset_to_start = reverify_approved
                        || row.status.0 == JobStatus::AutoApprove
                        || row.status.0 == JobStatus::NeedsReview
                        || row.state == QueueState::Cancelled;
                    if reset_to_start {
                        sqlx::query("DELETE FROM pipeline_recovery WHERE job_id=?")
                            .bind(&id)
                            .execute(&mut *tx)
                            .await?;
                        sqlx::query(
                            "UPDATE pipeline_queue SET state='Queued', stage=0 WHERE job_id=?",
                        )
                        .bind(&id)
                        .execute(&mut *tx)
                        .await?;
                        sqlx::query(
                            "UPDATE jobs SET batch_id=?, stage=?, status=json_extract(?,'$'), progress_pct=0.0, error=NULL, revision=revision+1, updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE id=?",
                        )
                        .bind(&batch_id)
                        .bind(Stage::Download.name())
                        .bind(Json(JobStatus::Pending))
                        .bind(&id)
                        .execute(&mut *tx)
                        .await?;
                    } else {
                        // Resume paused or failed stage checkpoint with updated local sources.
                        sqlx::query("UPDATE pipeline_queue SET state='Queued' WHERE job_id=?")
                            .bind(&id)
                            .execute(&mut *tx)
                            .await?;
                        sqlx::query(
                            "UPDATE jobs SET batch_id=?, status=json_extract(?,'$'), error=NULL, revision=revision+1, updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE id=?",
                        )
                        .bind(&batch_id)
                        .bind(Json(JobStatus::Pending))
                        .bind(&id)
                        .execute(&mut *tx)
                        .await?;
                    }
                    let job = save_manifest_snapshot(&mut tx, &id).await?;
                    queued_jobs.push(job);
                    created_or_resumed.push(id.clone());
                    job_ids.push(id);
                    continue;
                }
            }

            let id = Uuid::new_v4().to_string();
            let job_dir = root.join(&id);
            super::pairing::write_job_sources_file(&job_dir, spec)?;
            let manifest = job_dir.join("manifest.json");
            let manifest = manifest.to_str().ok_or_else(|| {
                std::io::Error::new(std::io::ErrorKind::InvalidInput, "job root must be UTF-8")
            })?;
            sqlx::query(
                "INSERT INTO jobs(id,batch_id,episode_id,stage,manifest_path) VALUES(?,?,?,?,?)",
            )
            .bind(&id)
            .bind(&batch_id)
            .bind(&spec.episode_id)
            .bind(Stage::Download.name())
            .bind(manifest)
            .execute(&mut *tx)
            .await?;
            sqlx::query(
                "INSERT INTO pipeline_queue(job_id,studio,priority,stage,state) VALUES(?,?,0,0,'Queued')",
            )
            .bind(&id)
            .bind(studio)
            .execute(&mut *tx)
            .await?;
            queued_jobs.push(get(&mut tx, &id).await?.into());
            created_or_resumed.push(id.clone());
            job_ids.push(id);
        }

        tx.commit().await?;
        Ok((
            super::pairing::PreparedBatchArc {
                batch_id,
                job_ids,
                created_or_resumed,
                reused_approved,
            },
            queued_jobs,
        ))
    }

    pub async fn recover(&self) -> Result<(), PipelineError> {
        let mut tx = self.db.begin_with("BEGIN IMMEDIATE").await?;
        sqlx::query("UPDATE jobs SET status='Pending', revision=revision+1, updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now')
            WHERE id IN (SELECT job_id FROM pipeline_queue WHERE active=1 AND state IN ('Queued','Paused'))")
            .execute(&mut *tx).await?;
        sqlx::query("UPDATE pipeline_queue SET active=0 WHERE active=1")
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(())
    }

    pub async fn sync_pending_manifests(&self) -> Result<(), PipelineError> {
        let ids: Vec<String> = sqlx::query_scalar(
            "SELECT job_id FROM pipeline_recovery WHERE pending_manifest IS NOT NULL",
        )
        .fetch_all(&self.db)
        .await?;
        for id in ids {
            self.sync_manifest(&id).await?;
        }
        Ok(())
    }

    pub async fn sync_manifest(&self, id: &str) -> Result<(), PipelineError> {
        let pending: Option<(String, String)> = sqlx::query_as(
            "SELECT j.manifest_path,r.pending_manifest FROM pipeline_recovery r
            JOIN jobs j ON j.id=r.job_id WHERE r.job_id=? AND r.pending_manifest IS NOT NULL",
        )
        .bind(id)
        .fetch_optional(&self.db)
        .await?;
        if let Some((path, data)) = pending {
            manifest::publish(Path::new(&path), &data)?;
            sqlx::query("UPDATE pipeline_recovery SET pending_manifest=NULL WHERE job_id=? AND pending_manifest=?")
                .bind(id).bind(data).execute(&self.db).await?;
        }
        Ok(())
    }

    pub async fn rebuild_audio_only(&self, id: &str) -> Result<QueuedJob, PipelineError> {
        let mut tx = self.db.begin_with("BEGIN IMMEDIATE").await?;
        let current = get(&mut tx, id).await?;
        if current.active || current.state == QueueState::Cancelled {
            return Err(PipelineError::InvalidControl {
                job_id: id.into(),
                operation: "rebuild audio for",
                state: current.state,
            });
        }
        // Jobs created before manifest checkpoints used the next stage in the queue.
        let calibrated = current
            .last_completed
            .map_or(current.stage > Stage::Calibrate.index(), |stage| {
                stage >= Stage::Calibrate.index()
            });
        if !calibrated {
            return Err(PipelineError::AudioNotReady(id.into()));
        }

        let stage = Stage::BuildAudio;
        sqlx::query("UPDATE pipeline_queue SET stage=?,state='Queued' WHERE job_id=?")
            .bind(stage.index())
            .bind(id)
            .execute(&mut *tx)
            .await?;
        checkpoint(
            &mut tx,
            id,
            stage,
            JobStatus::Pending,
            stage.overall(0.0),
            None,
        )
        .await?;
        sqlx::query(
            "INSERT INTO pipeline_recovery(job_id,last_completed,audio_only) VALUES(?,?,1)
            ON CONFLICT(job_id) DO UPDATE SET last_completed=excluded.last_completed,audio_only=1",
        )
        .bind(id)
        .bind(Stage::Calibrate.index())
        .execute(&mut *tx)
        .await?;
        let job = save_manifest_snapshot(&mut tx, id).await?;
        tx.commit().await?;
        Ok(job)
    }

    pub async fn jobs(&self, scope: &RunScope) -> Result<Vec<QueuedJob>, PipelineError> {
        self.list(scope, false).await
    }
    pub async fn ready(&self, scope: &RunScope) -> Result<Vec<QueuedJob>, PipelineError> {
        self.list(scope, true).await
    }

    async fn list(&self, scope: &RunScope, ready: bool) -> Result<Vec<QueuedJob>, PipelineError> {
        let (batch, id) = match scope {
            RunScope::All => (None, None),
            RunScope::Batch(batch) => (Some(batch), None),
            RunScope::Job(id) => (None, Some(id)),
        };
        let query = format!(
            "{SELECT} WHERE (? IS NULL OR j.batch_id=?) AND (? IS NULL OR j.id=?)
            AND (NOT ? OR (q.state='Queued' AND q.active=0 AND r.pending_manifest IS NULL)) ORDER BY q.priority DESC,j.rowid"
        );
        let rows: Vec<Row> = sqlx::query_as(&query)
            .bind(batch)
            .bind(batch)
            .bind(id)
            .bind(id)
            .bind(ready)
            .fetch_all(&self.db)
            .await?;
        Ok(rows.into_iter().map(Into::into).collect())
    }

    pub async fn control(&self, id: &str, operation: Control) -> Result<QueuedJob, PipelineError> {
        let mut tx = self.db.begin_with("BEGIN IMMEDIATE").await?;
        let job = get(&mut tx, id).await?;
        use QueueState::{Cancelled, Finished, Paused, Queued};
        let (state, status, error) = match (operation, job.state) {
            (Control::Pause, Queued | Paused) => (Paused, job.status.0, job.error.as_deref()),
            (Control::Resume, Queued | Paused) => (
                Queued,
                if job.active {
                    JobStatus::Running
                } else {
                    JobStatus::Pending
                },
                None,
            ),
            (Control::Resume, Finished) if job.status.0 == JobStatus::Failed => {
                (Queued, JobStatus::Pending, None)
            }
            (Control::Cancel, Queued | Paused | Cancelled) => {
                (Cancelled, JobStatus::Failed, Some("cancelled"))
            }
            (Control::Prioritize(priority), Queued | Paused) => {
                sqlx::query("UPDATE pipeline_queue SET priority=? WHERE job_id=?")
                    .bind(priority)
                    .bind(id)
                    .execute(&mut *tx)
                    .await?;
                (job.state, job.status.0, job.error.as_deref())
            }
            (_, state) => {
                return Err(PipelineError::InvalidControl {
                    job_id: id.into(),
                    operation: operation.name(),
                    state,
                });
            }
        };
        sqlx::query("UPDATE pipeline_queue SET state=? WHERE job_id=?")
            .bind(state)
            .bind(id)
            .execute(&mut *tx)
            .await?;
        if status != job.status.0 || error != job.error.as_deref() {
            checkpoint(
                &mut tx,
                id,
                Stage::ALL[job.stage as usize],
                status,
                job.progress_pct,
                error,
            )
            .await?;
        }
        let updated = get(&mut tx, id).await?.into();
        tx.commit().await?;
        Ok(updated)
    }

    pub async fn delete_job(&self, id: &str) -> Result<(), PipelineError> {
        let mut tx = self.db.begin_with("BEGIN IMMEDIATE").await?;
        if get(&mut tx, id).await?.active {
            return Err(PipelineError::DeleteActiveJob);
        }
        sqlx::query("DELETE FROM jobs WHERE id=?")
            .bind(id)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(())
    }

    pub async fn claim(&self, job: &QueuedJob) -> Result<Option<QueuedJob>, PipelineError> {
        let mut tx = self.db.begin_with("BEGIN IMMEDIATE").await?;
        let id = &job.event.job_id;
        let stage = job.event.stage;
        let changed = sqlx::query("UPDATE pipeline_queue SET active=1 WHERE job_id=? AND state='Queued' AND active=0 AND stage=?")
            .bind(id).bind(stage.index()).execute(&mut *tx).await?;
        if changed.rows_affected() == 0 {
            return Ok(None);
        }
        let existing = get(&mut tx, id).await?;
        checkpoint(
            &mut tx,
            id,
            stage,
            JobStatus::Running,
            existing.progress_pct.max(stage.overall(0.0)),
            None,
        )
        .await?;
        let claimed = get(&mut tx, id).await?.into();
        tx.commit().await?;
        Ok(Some(claimed))
    }

    pub async fn progress(
        &self,
        job: &QueuedJob,
        local: f64,
    ) -> Result<Option<QueuedJob>, PipelineError> {
        let mut tx = self.db.begin_with("BEGIN IMMEDIATE").await?;
        let id = &job.event.job_id;
        let current = get(&mut tx, id).await?;
        let overall = job.event.stage.overall(local);
        if current.state == QueueState::Cancelled || overall <= current.progress_pct {
            return Ok(None);
        }
        checkpoint(
            &mut tx,
            id,
            job.event.stage,
            JobStatus::Running,
            overall,
            None,
        )
        .await?;
        let updated = get(&mut tx, id).await?.into();
        tx.commit().await?;
        Ok(Some(updated))
    }

    pub async fn release_cancelled(&self, id: &str) -> Result<Option<QueuedJob>, PipelineError> {
        let mut tx = self.db.begin_with("BEGIN IMMEDIATE").await?;
        let current = get(&mut tx, id).await?;
        if current.state != QueueState::Cancelled {
            return Ok(None);
        }
        sqlx::query("UPDATE pipeline_queue SET active=0 WHERE job_id=?")
            .bind(id)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(Some(current.into()))
    }

    pub async fn finish(
        &self,
        job: &QueuedJob,
        result: Result<StageOutcome, StageError>,
    ) -> Result<QueuedJob, PipelineError> {
        let id = &job.event.job_id;
        let stage = job.event.stage;
        let mut tx = self.db.begin_with("BEGIN IMMEDIATE").await?;
        let current = get(&mut tx, id).await?;
        if current.state == QueueState::Cancelled {
            sqlx::query("UPDATE pipeline_queue SET active=0 WHERE job_id=?")
                .bind(id)
                .execute(&mut *tx)
                .await?;
            tx.commit().await?;
            return Ok(current.into());
        }
        let completed = matches!(
            &result,
            Ok(StageOutcome::Advance(_) | StageOutcome::Finish(_, _))
        );
        let (next, state, status, pct, error, issues) = match result {
            Ok(StageOutcome::Advance(issues)) => match stage
                .next()
                .filter(|_| !(current.audio_only && stage == Stage::Audit))
            {
                Some(next) => (
                    next,
                    current.state,
                    JobStatus::Pending,
                    stage.overall(100.0),
                    None,
                    issues,
                ),
                None => (
                    stage,
                    QueueState::Finished,
                    JobStatus::AutoApprove,
                    100.0,
                    None,
                    issues,
                ),
            },
            Ok(StageOutcome::WaitUserTrack(issues)) => (
                stage,
                QueueState::Paused,
                JobStatus::WaitUserTrack,
                current.progress_pct,
                None,
                issues,
            ),
            Ok(StageOutcome::Finish(verdict, issues)) => {
                let status = JobStatus::from(verdict);
                let error = (status == JobStatus::Failed)
                    .then(|| format!("{} reported a failing verdict", stage.name()));
                (stage, QueueState::Finished, status, 100.0, error, issues)
            }
            Err(error) => (
                stage,
                QueueState::Finished,
                JobStatus::Failed,
                current.progress_pct,
                Some(error.to_string()),
                Vec::new(),
            ),
        };
        sqlx::query("UPDATE pipeline_queue SET state=?,stage=?,active=0 WHERE job_id=?")
            .bind(state)
            .bind(next.index())
            .bind(id)
            .execute(&mut *tx)
            .await?;
        checkpoint(&mut tx, id, next, status, pct, error.as_deref()).await?;
        replace_issues(&mut tx, id, stage, issues).await?;
        if completed {
            sqlx::query(
                "INSERT INTO pipeline_recovery(job_id,last_completed) VALUES(?,?)
                ON CONFLICT(job_id) DO UPDATE SET last_completed=excluded.last_completed",
            )
            .bind(id)
            .bind(stage.index())
            .execute(&mut *tx)
            .await?;
        }
        let updated = save_manifest_snapshot(&mut tx, id).await?;
        tx.commit().await?;
        Ok(updated)
    }
}

async fn save_manifest_snapshot(
    tx: &mut Transaction<'_, Sqlite>,
    id: &str,
) -> Result<QueuedJob, PipelineError> {
    let job = get(tx, id).await?.into();
    // Commit the desired JSON in the same transaction as the stage and issues.
    let data = manifest::snapshot(&job)?;
    sqlx::query(
        "INSERT INTO pipeline_recovery(job_id,pending_manifest) VALUES(?,?)
        ON CONFLICT(job_id) DO UPDATE SET pending_manifest=excluded.pending_manifest",
    )
    .bind(id)
    .bind(data)
    .execute(&mut **tx)
    .await?;
    Ok(job)
}

async fn get(tx: &mut Transaction<'_, Sqlite>, id: &str) -> Result<Row, PipelineError> {
    sqlx::query_as(&format!("{SELECT} WHERE j.id=?"))
        .bind(id)
        .fetch_optional(&mut **tx)
        .await?
        .ok_or_else(|| PipelineError::UnknownJob(id.into()))
}

async fn checkpoint(
    tx: &mut Transaction<'_, Sqlite>,
    id: &str,
    stage: Stage,
    status: JobStatus,
    pct: f64,
    error: Option<&str>,
) -> Result<(), PipelineError> {
    sqlx::query("UPDATE jobs SET stage=?,status=json_extract(?,'$'),progress_pct=?,error=?,revision=revision+1,
        updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE id=?")
        .bind(stage.name()).bind(Json(status)).bind(pct).bind(error).bind(id).execute(&mut **tx).await?;
    Ok(())
}

async fn replace_issues(
    tx: &mut Transaction<'_, Sqlite>,
    id: &str,
    stage: Stage,
    issues: Vec<QaIssue>,
) -> Result<(), PipelineError> {
    sqlx::query("DELETE FROM qa_issues WHERE job_id=? AND stage=?")
        .bind(id)
        .bind(stage.name())
        .execute(&mut **tx)
        .await?;
    for issue in issues {
        let time = issue
            .timestamp_ms
            .map(|ms| i64::try_from(ms).map_err(|_| PipelineError::QaTimestamp(ms)))
            .transpose()?;
        sqlx::query(
            "INSERT INTO qa_issues(job_id,stage,code,message,timestamp_ms) VALUES(?,?,?,?,?)",
        )
        .bind(id)
        .bind(stage.name())
        .bind(issue.code)
        .bind(issue.message)
        .bind(time)
        .execute(&mut **tx)
        .await?;
    }
    Ok(())
}
