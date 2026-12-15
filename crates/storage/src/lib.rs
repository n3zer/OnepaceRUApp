use std::path::Path;

use chrono::{DateTime, Utc};
use core_types::{JobStatus, QaIssue};
use sqlx::{
    Executor, FromRow, Sqlite, SqlitePool,
    migrate::Migrator,
    sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions},
    types::Json,
};
use thiserror::Error;

static MIGRATOR: Migrator = sqlx::migrate!();

#[derive(Debug, Error)]
pub enum StorageError {
    #[error(transparent)]
    Database(#[from] sqlx::Error),
    #[error(transparent)]
    Migration(#[from] sqlx::migrate::MigrateError),
    #[error("job {job_id} is missing or no longer at revision {expected_revision}")]
    CheckpointConflict {
        job_id: String,
        expected_revision: i64,
    },
    #[error("QA timestamp {0} ms exceeds the SQLite integer range")]
    IssueTimestampOutOfRange(u64),
}

#[derive(Debug, Clone, PartialEq, Eq, FromRow)]
pub struct Episode {
    pub id: String,
    pub arc: String,
    pub episode_number: i64,
    pub title: String,
    #[sqlx(json)]
    pub original_episode_numbers: Vec<i64>,
}

#[derive(Debug, Clone, PartialEq, FromRow)]
pub struct JobCheckpoint {
    #[sqlx(json)]
    pub status: JobStatus,
    pub stage: String,
    pub progress_pct: f64,
    pub manifest_path: String,
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, FromRow)]
pub struct Job {
    pub id: String,
    pub batch_id: String,
    pub episode_id: String,
    #[sqlx(flatten)]
    pub checkpoint: JobCheckpoint,
    pub revision: i64,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, PartialEq, Eq, FromRow)]
pub struct StoredQaIssue {
    pub id: i64,
    pub job_id: String,
    pub stage: String,
    pub code: String,
    pub message: String,
    pub timestamp_ms: Option<u64>,
    pub recorded_at: DateTime<Utc>,
}

#[derive(Debug, Clone, PartialEq, Eq, FromRow)]
pub struct TgUpload {
    pub episode_id: String,
    pub chat_id: i64,
    pub message_id: i64,
    pub file_id: String,
    pub file_size_bytes: i64,
    pub uploaded_at: DateTime<Utc>,
}

#[derive(Debug, Clone)]
pub struct Repository {
    pool: SqlitePool,
}

// Keep the mapping in the same read snapshot as the episode.
const EPISODES_SELECT: &str = "
    SELECT e.*, (
        SELECT json_group_array(original_episode_number ORDER BY original_episode_number)
        FROM episode_original_numbers
        WHERE episode_id = e.id
    ) AS original_episode_numbers
    FROM episodes e";

// Store status as plain SQL text and decode it with the shared serde enum.
const JOBS_SELECT: &str = "
    SELECT id, batch_id, episode_id, json_quote(status) AS status, stage,
           progress_pct, manifest_path, error, revision, created_at, updated_at
    FROM jobs";

impl Repository {
    /// Opens or creates a file-backed database and applies the embedded migrations.
    pub async fn open(path: impl AsRef<Path>) -> Result<Self, StorageError> {
        let options = SqliteConnectOptions::new()
            .filename(path)
            .create_if_missing(true)
            .journal_mode(SqliteJournalMode::Wal);
        Self::connect(SqlitePoolOptions::new(), options).await
    }

    /// Opens an isolated in-memory database. SQLite uses a memory journal here.
    pub async fn in_memory() -> Result<Self, StorageError> {
        let options = SqliteConnectOptions::new()
            .filename(":memory:")
            .in_memory(true);
        let pool_options = SqlitePoolOptions::new()
            .max_connections(1)
            .idle_timeout(None)
            .max_lifetime(None)
            .test_before_acquire(false);
        Self::connect(pool_options, options).await
    }

    async fn connect(
        pool_options: SqlitePoolOptions,
        options: SqliteConnectOptions,
    ) -> Result<Self, StorageError> {
        let pool = pool_options
            .connect_with(options.foreign_keys(true))
            .await?;
        MIGRATOR.run(&pool).await?;
        Ok(Self { pool })
    }

    /// Replaces the catalog entry and its original episode mapping together.
    pub async fn upsert_episode(&self, episode: &Episode) -> Result<(), StorageError> {
        let mut tx = self.pool.begin().await?;
        sqlx::query(
            "INSERT INTO episodes (id, arc, episode_number, title) VALUES (?, ?, ?, ?)
             ON CONFLICT(id) DO UPDATE SET arc = excluded.arc,
                 episode_number = excluded.episode_number, title = excluded.title",
        )
        .bind(&episode.id)
        .bind(&episode.arc)
        .bind(episode.episode_number)
        .bind(&episode.title)
        .execute(&mut *tx)
        .await?;
        sqlx::query("DELETE FROM episode_original_numbers WHERE episode_id = ?")
            .bind(&episode.id)
            .execute(&mut *tx)
            .await?;
        for number in &episode.original_episode_numbers {
            sqlx::query(
                "INSERT INTO episode_original_numbers (episode_id, original_episode_number)
                 VALUES (?, ?) ON CONFLICT(episode_id, original_episode_number) DO NOTHING",
            )
            .bind(&episode.id)
            .bind(number)
            .execute(&mut *tx)
            .await?;
        }
        tx.commit().await?;
        Ok(())
    }

    pub async fn get_episode(&self, id: &str) -> Result<Option<Episode>, StorageError> {
        let query = format!("{EPISODES_SELECT} WHERE e.id = ?");
        Ok(sqlx::query_as(&query)
            .bind(id)
            .fetch_optional(&self.pool)
            .await?)
    }

    pub async fn episodes_for_original(
        &self,
        original_episode_number: i64,
    ) -> Result<Vec<Episode>, StorageError> {
        let query = format!(
            "{EPISODES_SELECT}
             JOIN episode_original_numbers mapping ON mapping.episode_id = e.id
             WHERE mapping.original_episode_number = ?
             ORDER BY e.arc, e.episode_number"
        );
        Ok(sqlx::query_as(&query)
            .bind(original_episode_number)
            .fetch_all(&self.pool)
            .await?)
    }

    /// Enqueues a job at revision zero with status Pending and zero progress.
    pub async fn enqueue_job(
        &self,
        id: &str,
        batch_id: &str,
        episode_id: &str,
        stage: &str,
        manifest_path: &str,
    ) -> Result<(), StorageError> {
        sqlx::query(
            "INSERT INTO jobs (id, batch_id, episode_id, stage, manifest_path)
             VALUES (?, ?, ?, ?, ?)",
        )
        .bind(id)
        .bind(batch_id)
        .bind(episode_id)
        .bind(stage)
        .bind(manifest_path)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub async fn get_job(&self, id: &str) -> Result<Option<Job>, StorageError> {
        let query = format!("{JOBS_SELECT} WHERE id = ?");
        Ok(sqlx::query_as(&query)
            .bind(id)
            .fetch_optional(&self.pool)
            .await?)
    }

    pub async fn jobs_in_batch(&self, batch_id: &str) -> Result<Vec<Job>, StorageError> {
        let query = format!("{JOBS_SELECT} WHERE batch_id = ? ORDER BY created_at, rowid");
        Ok(sqlx::query_as(&query)
            .bind(batch_id)
            .fetch_all(&self.pool)
            .await?)
    }

    /// Updates all checkpoint fields if the revision matches, then returns the new revision.
    pub async fn update_checkpoint(
        &self,
        job_id: &str,
        expected_revision: i64,
        checkpoint: &JobCheckpoint,
    ) -> Result<i64, StorageError> {
        write_checkpoint(&self.pool, job_id, expected_revision, checkpoint).await
    }

    /// Updates the checkpoint and replaces findings for the reported stage in one transaction.
    pub async fn update_checkpoint_with_qa(
        &self,
        job_id: &str,
        expected_revision: i64,
        checkpoint: &JobCheckpoint,
        qa_stage: &str,
        issues: &[QaIssue],
    ) -> Result<i64, StorageError> {
        let mut tx = self.pool.begin().await?;
        let revision = write_checkpoint(&mut *tx, job_id, expected_revision, checkpoint).await?;
        sqlx::query("DELETE FROM qa_issues WHERE job_id = ? AND stage = ?")
            .bind(job_id)
            .bind(qa_stage)
            .execute(&mut *tx)
            .await?;

        for issue in issues {
            let timestamp_ms = issue
                .timestamp_ms
                .map(|ms| i64::try_from(ms).map_err(|_| StorageError::IssueTimestampOutOfRange(ms)))
                .transpose()?;
            sqlx::query(
                "INSERT INTO qa_issues (job_id, stage, code, message, timestamp_ms)
                 VALUES (?, ?, ?, ?, ?)",
            )
            .bind(job_id)
            .bind(qa_stage)
            .bind(&issue.code)
            .bind(&issue.message)
            .bind(timestamp_ms)
            .execute(&mut *tx)
            .await?;
        }

        tx.commit().await?;
        Ok(revision)
    }

    pub async fn qa_issues(&self, job_id: &str) -> Result<Vec<StoredQaIssue>, StorageError> {
        Ok(
            sqlx::query_as("SELECT * FROM qa_issues WHERE job_id = ? ORDER BY id")
                .bind(job_id)
                .fetch_all(&self.pool)
                .await?,
        )
    }

    /// Records an upload once per episode, destination chat, and file size.
    /// Returns false if that deduplication key already exists.
    pub async fn record_upload(
        &self,
        episode_id: &str,
        chat_id: i64,
        message_id: i64,
        file_id: &str,
        file_size_bytes: i64,
    ) -> Result<bool, StorageError> {
        let result = sqlx::query(
            "INSERT INTO tg_uploads (episode_id, chat_id, message_id, file_id, file_size_bytes)
             VALUES (?, ?, ?, ?, ?)
             ON CONFLICT(episode_id, chat_id, file_size_bytes) DO NOTHING",
        )
        .bind(episode_id)
        .bind(chat_id)
        .bind(message_id)
        .bind(file_id)
        .bind(file_size_bytes)
        .execute(&self.pool)
        .await?;
        Ok(result.rows_affected() == 1)
    }

    pub async fn find_upload(
        &self,
        episode_id: &str,
        chat_id: i64,
        file_size_bytes: i64,
    ) -> Result<Option<TgUpload>, StorageError> {
        Ok(sqlx::query_as(
            "SELECT * FROM tg_uploads WHERE episode_id = ? AND chat_id = ? AND file_size_bytes = ?",
        )
        .bind(episode_id)
        .bind(chat_id)
        .bind(file_size_bytes)
        .fetch_optional(&self.pool)
        .await?)
    }
}

async fn write_checkpoint<'e>(
    db: impl Executor<'e, Database = Sqlite>,
    job_id: &str,
    expected_revision: i64,
    checkpoint: &JobCheckpoint,
) -> Result<i64, StorageError> {
    let result = sqlx::query(
        "UPDATE jobs
         SET status = json_extract(?, '$'), stage = ?, progress_pct = ?, manifest_path = ?,
             error = ?, revision = revision + 1, updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
         WHERE id = ? AND revision = ?",
    )
    .bind(Json(checkpoint.status))
    .bind(&checkpoint.stage)
    .bind(checkpoint.progress_pct)
    .bind(&checkpoint.manifest_path)
    .bind(&checkpoint.error)
    .bind(job_id)
    .bind(expected_revision)
    .execute(db)
    .await?;
    if result.rows_affected() == 0 {
        return Err(StorageError::CheckpointConflict {
            job_id: job_id.to_owned(),
            expected_revision,
        });
    }
    Ok(expected_revision + 1)
}

#[cfg(test)]
mod tests;
