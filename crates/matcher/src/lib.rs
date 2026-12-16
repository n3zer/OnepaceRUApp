use std::{
    collections::BTreeMap,
    io::{self, Write},
    path::{Path, PathBuf},
    process::{Output, Stdio},
    time::Duration,
};

use core_types::{JobStatus, QaIssue, QaVerdict, StageQa};
use serde::{Deserialize, Serialize};
use thiserror::Error;
use tokio::{fs, process::Command, time};

mod audio;
pub mod fingerprint;
pub mod matching;
mod probe;

pub use audio::{AudioSelection, DonorAudioTrack};
pub use probe::{MediaProbe, MediaStream, StreamTiming};

pub const INGEST_QA_FILE: &str = "ingest_qa.json";

#[derive(Debug, Clone)]
pub struct IngestOptions {
    pub one_pace: PathBuf,
    pub donor: PathBuf,
    pub output_dir: PathBuf,
    pub watchdog: Duration,
    pub reference_audio_stream: Option<u32>,
    pub donor_ru_stream: Option<u32>,
    pub ffprobe: PathBuf,
    pub ffmpeg: PathBuf,
}

impl IngestOptions {
    pub fn new(one_pace: PathBuf, donor: PathBuf, output_dir: PathBuf) -> Self {
        Self {
            one_pace,
            donor,
            output_dir,
            watchdog: Duration::from_secs(180),
            reference_audio_stream: None,
            donor_ru_stream: None,
            ffprobe: "ffprobe".into(),
            ffmpeg: "ffmpeg".into(),
        }
    }
}

#[derive(Debug, Serialize, Deserialize)]
pub struct IngestReport {
    #[serde(flatten)]
    pub qa: StageQa,
    pub status: JobStatus,
    pub needs_cfr_retime: bool,
    pub one_pace: MediaProbe,
    pub donor: MediaProbe,
    pub audio: AudioSelection,
}

#[derive(Debug, Error)]
pub enum IngestError {
    #[error(transparent)]
    Io(#[from] io::Error),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
    #[error("ingest is already writing to {}", .0.display())]
    InUse(PathBuf),
}

/// Validates both sources and writes a QA report even when a source fails inspection.
/// Successful ingest leaves the job running for later stages.
pub async fn ingest(options: &IngestOptions) -> Result<IngestReport, IngestError> {
    fs::create_dir_all(&options.output_dir).await?;
    let output_lock = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(options.output_dir.join(".ingest.lock"))
        .await?
        .into_std()
        .await;
    match output_lock.try_lock() {
        Ok(()) => {}
        Err(std::fs::TryLockError::WouldBlock) => {
            return Err(IngestError::InUse(options.output_dir.clone()));
        }
        Err(std::fs::TryLockError::Error(error)) => return Err(error.into()),
    }
    let one_pace_path = std::path::absolute(&options.one_pace)?;
    let donor_path = std::path::absolute(&options.donor)?;
    let ((one_pace, mut issues), (donor, donor_issues)) = tokio::join!(
        probe::inspect(&one_pace_path, "One Pace", options),
        probe::inspect(&donor_path, "Donor", options),
    );
    issues.extend(donor_issues);
    let audio = audio::analyze(&one_pace, &donor, options, &mut issues).await;
    let ambiguous =
        audio.reference_japanese_stream.is_none() || audio.donor_russian_stream.is_none();
    if ambiguous {
        issues.push(issue(
            "wait_user_track",
            "Choose the Japanese reference or Russian donor track using the audio preview results",
        ));
    }
    let needs_cfr_retime = one_pace.needs_cfr_retime || donor.needs_cfr_retime;
    let preview_failed = audio
        .donor_tracks
        .iter()
        .any(|track| track.preview_path.is_none());
    let (status, verdict) = if !one_pace.integrity_ok || !donor.integrity_ok {
        (JobStatus::Failed, QaVerdict::Fail)
    } else if ambiguous {
        (JobStatus::WaitUserTrack, QaVerdict::Warn)
    } else if preview_failed {
        (JobStatus::Failed, QaVerdict::Fail)
    } else if issues.is_empty() {
        (JobStatus::Running, QaVerdict::Pass)
    } else {
        (JobStatus::Running, QaVerdict::Warn)
    };
    let mut metrics = BTreeMap::new();
    for (name, media) in [("one_pace", &one_pace), ("donor", &donor)] {
        if let Some(duration) = media.duration_secs {
            metrics.insert(format!("{name}_duration_secs"), duration);
        }
        if let Some(fps) = media.fps {
            metrics.insert(format!("{name}_fps"), fps);
        }
        metrics.insert(
            format!("{name}_audio_tracks"),
            media.audio_streams().count() as f64,
        );
    }
    let debug_artifact_paths = audio
        .donor_tracks
        .iter()
        .filter_map(|track| track.preview_path.clone())
        .collect();
    let report = IngestReport {
        qa: StageQa {
            stage: "ingest".into(),
            verdict,
            issues,
            metrics,
            debug_artifact_paths,
        },
        status,
        needs_cfr_retime,
        one_pace,
        donor,
        audio,
    };
    write_artifact(
        &options.output_dir.join(INGEST_QA_FILE),
        &serde_json::to_vec_pretty(&report)?,
    )?;
    Ok(report)
}

fn issue(code: &str, message: impl Into<String>) -> QaIssue {
    QaIssue {
        code: code.into(),
        message: message.into(),
        timestamp_ms: None,
    }
}

async fn run_tool(mut command: Command, watchdog: Duration) -> Result<Output, String> {
    let name = command
        .as_std()
        .get_program()
        .to_string_lossy()
        .into_owned();
    command.stdin(Stdio::null()).kill_on_drop(true);
    time::timeout(watchdog, command.output())
        .await
        .map_err(|_| format!("{name} timed out after {watchdog:?}"))?
        .map_err(|error| format!("could not run {name}: {error}"))
}

fn diagnostics(stderr: &[u8]) -> String {
    String::from_utf8_lossy(stderr)
        .trim()
        .chars()
        .take(1200)
        .collect()
}

fn write_artifact(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let directory = path
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let mut temp = tempfile::NamedTempFile::new_in(directory)?;
    temp.write_all(bytes)?;
    temp.as_file().sync_all()?;
    temp.persist(path).map_err(|error| error.error)?;
    Ok(())
}

#[cfg(test)]
mod tests;
