use std::{collections::BTreeMap, path::PathBuf};

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use thiserror::Error;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Manifest {
    pub job_id: String,
    pub metadata: BTreeMap<String, Value>,
    pub source_paths: BTreeMap<String, PathBuf>,
    pub stage: String,
    pub status: JobStatus,
    pub artifacts: BTreeMap<String, PathBuf>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum JobStatus {
    Pending,
    Running,
    WaitUserTrack,
    AutoApprove,
    NeedsReview,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Edl {
    pub segments: Vec<EdlSegment>,
}

/// Millisecond ranges include the start and exclude the end.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EdlSegment {
    pub dst_start_ms: u64,
    pub dst_end_ms: u64,
    #[serde(flatten)]
    pub kind: EdlSegmentKind,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind")]
pub enum EdlSegmentKind {
    Match {
        donor_file: PathBuf,
        src_start_ms: u64,
        src_end_ms: u64,
        confidence: f64,
        avg_hamming: f64,
        manual_offset_ms: Option<i64>,
    },
    Gap,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StageQa {
    pub stage: String,
    pub verdict: QaVerdict,
    pub metrics: BTreeMap<String, f64>,
    pub issues: Vec<QaIssue>,
    pub debug_artifact_paths: Vec<PathBuf>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum QaVerdict {
    Pass,
    Warn,
    Fail,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QaIssue {
    pub code: String,
    pub message: String,
    /// Position on the stage's media timeline, if the issue has one.
    pub timestamp_ms: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AudioOffsetReport {
    /// Offset at the start of the reference timeline.
    pub global_offset_ms: f64,
    /// Change in offset per minute of reference time.
    pub drift_ms_per_minute: f64,
    pub tempo_factor: f64,
    pub sample_points: Vec<AudioOffsetSample>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AudioOffsetSample {
    pub timestamp_ms: u64,
    pub offset_ms: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FinalQaReport {
    pub score: QaScore,
    pub verdict: QaVerdict,
    pub coverage_pct: f64,
    pub risky_cuts_count: u64,
    pub gap_pct: f64,
    pub stage_reports: Vec<StageQa>,
}

/// An integer QA score from 0 through 100, serialized as a JSON number.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "u8", into = "u8")]
pub struct QaScore(u8);

impl TryFrom<u8> for QaScore {
    type Error = PipelineError;

    fn try_from(score: u8) -> Result<Self, Self::Error> {
        if score <= 100 {
            Ok(Self(score))
        } else {
            Err(PipelineError::InvalidQaScore(score))
        }
    }
}

impl From<QaScore> for u8 {
    fn from(score: QaScore) -> Self {
        score.0
    }
}

#[derive(Debug, Error)]
pub enum PipelineError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("invalid input: {0}")]
    InvalidInput(String),
    #[error("QA score {0} is outside 0–100")]
    InvalidQaScore(u8),
    #[error("stage {stage} failed: {message}")]
    StageFailed { stage: String, message: String },
}

#[cfg(test)]
mod tests;
