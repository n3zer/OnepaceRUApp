use std::{
    fs,
    io::{self, Write},
    path::Path,
};

use chrono::Utc;
use core_types::Manifest;
use serde::{Deserialize, Serialize};

use super::{JobStatus, PipelineError, QueueState, QueuedJob, Stage};

pub const MANIFEST_CHECKPOINT_KEY: &str = "pipeline_checkpoint";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ManifestCheckpoint {
    pub last_completed_stage: Option<Stage>,
    pub next_stage: Option<Stage>,
    pub status: JobStatus,
    pub queue_state: QueueState,
    pub progress_pct: f64,
    pub audio_only: bool,
}

pub(super) fn snapshot(job: &QueuedJob) -> Result<String, PipelineError> {
    let now = Utc::now();
    let mut manifest: Manifest = match fs::read(&job.manifest_path) {
        Ok(bytes) => serde_json::from_slice(&bytes)?,
        Err(error) if error.kind() == io::ErrorKind::NotFound => Manifest {
            job_id: job.event.job_id.clone(),
            metadata: Default::default(),
            source_paths: Default::default(),
            artifacts: Default::default(),
            stage: job.event.stage.name().into(),
            status: job.event.status,
            created_at: now,
            updated_at: now,
        },
        Err(error) => return Err(error.into()),
    };
    if manifest.job_id != job.event.job_id {
        return Err(PipelineError::ManifestJobMismatch(
            job.manifest_path.clone(),
        ));
    }
    let next = match job.event.queue_state {
        QueueState::Queued | QueueState::Paused => Some(job.event.stage),
        QueueState::Finished if job.event.status == JobStatus::Failed => Some(job.event.stage),
        QueueState::Finished | QueueState::Cancelled => None,
    };
    let checkpoint = ManifestCheckpoint {
        last_completed_stage: job.last_completed_stage,
        next_stage: next,
        status: job.event.status,
        queue_state: job.event.queue_state,
        progress_pct: job.event.progress_pct,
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
    manifest.stage = job
        .last_completed_stage
        .unwrap_or(job.event.stage)
        .name()
        .into();
    manifest.status = job.event.status;
    manifest.updated_at = now;
    Ok(serde_json::to_string_pretty(&manifest)?)
}

pub(super) fn publish(path: &Path, snapshot: &str) -> io::Result<()> {
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent)?;
    let mut temp = tempfile::Builder::new()
        .suffix(".part")
        .tempfile_in(parent)?;
    writeln!(temp, "{snapshot}")?;
    temp.as_file().sync_all()?;
    temp.persist(path).map_err(|error| error.error)?;
    #[cfg(unix)]
    fs::File::open(parent)?.sync_all()?;
    Ok(())
}
