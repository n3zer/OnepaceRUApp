use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use thiserror::Error;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EpisodeCatalogEntry {
    pub id: String,
    pub arc: String,
    /// Upstream story arc position, or `i32::MAX` when unavailable.
    pub arc_order: i32,
    pub episode_number: i32,
    pub title: String,
    pub original_episode_numbers: Vec<i64>,
    pub earliest_original_episode_number: Option<i64>,
    pub is_watched: bool,
    pub watched_at: Option<String>,
}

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

/// Control point on the Japanese reference track volume automation curve.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct EnvelopePoint {
    pub time_ms: u64,
    pub gain: f32,
}

/// Clamps gains into `0.0..=1.0`, sorts points by `time_ms`, and deduplicates identical timestamps.
pub fn normalize_jp_volume_envelope(points: &[EnvelopePoint]) -> Vec<EnvelopePoint> {
    let mut sorted: Vec<EnvelopePoint> = points
        .iter()
        .map(|point| EnvelopePoint {
            time_ms: point.time_ms,
            gain: if point.gain.is_finite() {
                point.gain.clamp(0.0, 1.0)
            } else {
                1.0
            },
        })
        .collect();
    sorted.sort_by_key(|point| point.time_ms);
    let mut deduped: Vec<EnvelopePoint> = Vec::with_capacity(sorted.len());
    for point in sorted {
        if let Some(last) = deduped.last_mut()
            && last.time_ms == point.time_ms
        {
            last.gain = point.gain;
        } else {
            deduped.push(point);
        }
    }
    deduped
}

/// Evaluates the piecewise-linear gain in `0.0..=1.0` at a sub-millisecond timestamp.
pub fn evaluate_envelope_gain(points: &[EnvelopePoint], time_ms: f64) -> f32 {
    if points.is_empty() || !time_ms.is_finite() {
        return 1.0;
    }
    let clamp_gain = |g: f32| if g.is_finite() { g.clamp(0.0, 1.0) } else { 1.0 };
    if points.len() == 1 || time_ms <= points[0].time_ms as f64 {
        return clamp_gain(points[0].gain);
    }
    let last = &points[points.len() - 1];
    if time_ms >= last.time_ms as f64 {
        return clamp_gain(last.gain);
    }
    let idx = points.partition_point(|point| (point.time_ms as f64) <= time_ms);
    let left = &points[idx.saturating_sub(1)];
    let right = &points[idx];
    let span = right.time_ms.saturating_sub(left.time_ms) as f64;
    if span <= 0.0 {
        return clamp_gain(right.gain);
    }
    let t = ((time_ms - left.time_ms as f64) / span).clamp(0.0, 1.0);
    let left_g = f64::from(clamp_gain(left.gain));
    let right_g = f64::from(clamp_gain(right.gain));
    (left_g + (right_g - left_g) * t).clamp(0.0, 1.0) as f32
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Edl {
    pub segments: Vec<EdlSegment>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub jp_volume_envelope: Vec<EnvelopePoint>,
}

impl Edl {
    pub fn duration_ms(&self) -> u64 {
        self.segments
            .iter()
            .map(|segment| segment.dst_end_ms)
            .max()
            .unwrap_or(0)
    }

    /// Tracks are internally ordered and disjoint. Only the main track carries gaps.
    pub fn first_invalid_segment(&self) -> Option<usize> {
        let mut ends = [0; 2];
        self.segments.iter().position(|segment| {
            let Some(end) = ends.get_mut(usize::from(segment.track)) else {
                return true;
            };
            if segment.dst_start_ms < *end || segment.dst_start_ms >= segment.dst_end_ms {
                return true;
            }
            *end = segment.dst_end_ms;
            match segment.kind {
                EdlSegmentKind::Gap => segment.track != 0,
                EdlSegmentKind::Match {
                    src_start_ms,
                    src_end_ms,
                    ..
                } => src_start_ms >= src_end_ms,
            }
        })
    }

    pub fn resolve_donors(&mut self, job_dir: &Path) {
        for segment in &mut self.segments {
            if let EdlSegmentKind::Match { donor_file, .. } = &mut segment.kind {
                *donor_file = resolve_job_file(job_dir, donor_file);
            }
        }
    }
}

/// Legacy manifests may store project-relative paths or paths local to the job.
pub fn resolve_job_file(job_dir: &Path, path: &Path) -> PathBuf {
    if path.is_absolute() {
        return path.to_owned();
    }
    let local = job_dir.join(path);
    let root = job_dir.ancestors().find_map(|directory| {
        (directory.file_name().is_some_and(|name| name == "jobs"))
            .then(|| directory.parent())
            .flatten()
    });
    root.map(|root| root.join(path))
        .filter(|path| path.exists())
        .unwrap_or(local)
}
pub const MIN_SEGMENT_TEMPO: f64 = 0.85;
pub const MAX_SEGMENT_TEMPO: f64 = 1.25;
pub const DEFAULT_DUCKING_DB: f32 = -11.0;

fn default_tempo_factor() -> f64 {
    1.0
}

fn default_ducking_db() -> f32 {
    DEFAULT_DUCKING_DB
}

fn is_default_tempo_factor(value: &f64) -> bool {
    (*value - 1.0).abs() <= 1e-9
}

fn is_default_ducking_db(value: &f32) -> bool {
    (*value - DEFAULT_DUCKING_DB).abs() <= 1e-6
}

fn deserialize_tempo_factor<'de, D>(deserializer: D) -> Result<f64, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let raw = f64::deserialize(deserializer)?;
    Ok(clamp_segment_tempo(raw))
}

/// Clamps a per-segment tempo multiplier to the supported safe range `[0.85, 1.25]`.
pub fn clamp_segment_tempo(factor: f64) -> f64 {
    if factor.is_finite() {
        factor.clamp(MIN_SEGMENT_TEMPO, MAX_SEGMENT_TEMPO)
    } else {
        1.0
    }
}

/// Millisecond ranges include the start and exclude the end.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EdlSegment {
    pub dst_start_ms: u64,
    pub dst_end_ms: u64,
    #[serde(default, skip_serializing_if = "is_zero_track")]
    pub track: u8,
    #[serde(default, skip_serializing_if = "is_zero_ms")]
    pub fade_in_ms: u64,
    #[serde(default, skip_serializing_if = "is_zero_ms")]
    pub fade_out_ms: u64,
    #[serde(default, skip_serializing_if = "is_zero_ms")]
    pub l_cut_tail_ms: u64,
    #[serde(
        default = "default_tempo_factor",
        deserialize_with = "deserialize_tempo_factor",
        skip_serializing_if = "is_default_tempo_factor"
    )]
    pub tempo_factor: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub isolate_vocals: bool,
    #[serde(
        default = "default_ducking_db",
        skip_serializing_if = "is_default_ducking_db"
    )]
    pub ducking_db: f32,
    #[serde(flatten)]
    pub kind: EdlSegmentKind,
}

fn is_zero_track(value: &u8) -> bool {
    *value == 0
}
fn is_zero_ms(value: &u64) -> bool {
    *value == 0
}

impl EdlSegment {
    /// Creates a segment with default tempo, caption, vocal-isolation, and ducking settings.
    pub fn new(dst_start_ms: u64, dst_end_ms: u64, kind: EdlSegmentKind) -> Self {
        Self {
            dst_start_ms,
            dst_end_ms,
            track: 0,
            fade_in_ms: 0,
            fade_out_ms: 0,
            l_cut_tail_ms: 0,
            tempo_factor: 1.0,
            text: None,
            isolate_vocals: false,
            ducking_db: DEFAULT_DUCKING_DB,
            kind,
        }
    }

    /// Returns `tempo_factor` clamped cleanly within `0.85..=1.25`.
    pub fn clamped_tempo_factor(&self) -> f64 {
        clamp_segment_tempo(self.tempo_factor)
    }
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

/// Persistent user configuration stored in `settings.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppSettings {
    // Storage & Paths
    pub jobs_dir: String,
    pub cache_dir: String,
    pub output_dir: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub export_library_dir: Option<String>,
    pub models_dir: String,
    pub ffmpeg_path: String,
    pub ffprobe_path: String,
    pub auto_clean_cache_on_approve: bool,
    pub generate_telegram_mp4: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub libmpv_path: Option<String>,

    // Hardware & Performance
    pub inference_device: String,
    pub render_threads: usize,
    pub pcm_cache_max_mb: usize,

    // Audio & Self-Healing
    pub default_ducking_db: f32,
    pub enable_self_healing: bool,
    pub max_auto_stretch: f32,
    pub max_l_cut_ms: u64,
    pub auto_approve_min_score: f32,

    // Dubbing Defaults
    pub preferred_studios: Vec<String>,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            jobs_dir: "jobs".into(),
            cache_dir: "cache".into(),
            output_dir: "output".into(),
            export_library_dir: None,
            models_dir: "models".into(),
            ffmpeg_path: String::new(),
            ffprobe_path: String::new(),
            auto_clean_cache_on_approve: true,
            generate_telegram_mp4: true,
            libmpv_path: None,
            inference_device: "auto".into(),
            render_threads: 0,
            pcm_cache_max_mb: 4096,
            default_ducking_db: DEFAULT_DUCKING_DB,
            enable_self_healing: true,
            max_auto_stretch: 1.13,
            max_l_cut_ms: 450,
            auto_approve_min_score: 85.0,
            preferred_studios: vec![
                "AniLibria".into(),
                "AniMedia".into(),
                "Shachiburi".into(),
            ],
        }
    }
}

impl AppSettings {
    /// Returns a normalized copy with safe bounds and canonical inference device names.
    pub fn normalized(&self) -> Self {
        let mut next = self.clone();
        let trim_opt = |value: Option<String>| {
            value
                .map(|item| item.trim().to_owned())
                .filter(|item| !item.is_empty())
        };
        next.jobs_dir = if next.jobs_dir.trim().is_empty() {
            "jobs".into()
        } else {
            next.jobs_dir.trim().to_owned()
        };
        next.cache_dir = if next.cache_dir.trim().is_empty() {
            "cache".into()
        } else {
            next.cache_dir.trim().to_owned()
        };
        next.output_dir = if next.output_dir.trim().is_empty() {
            "output".into()
        } else {
            next.output_dir.trim().to_owned()
        };
        next.models_dir = if next.models_dir.trim().is_empty() {
            "models".into()
        } else {
            next.models_dir.trim().to_owned()
        };
        next.export_library_dir = trim_opt(next.export_library_dir);
        next.ffmpeg_path = next.ffmpeg_path.trim().to_owned();
        next.ffprobe_path = next.ffprobe_path.trim().to_owned();
        next.libmpv_path = trim_opt(next.libmpv_path);

        next.inference_device = match next.inference_device.trim().to_ascii_lowercase().as_str() {
            "cuda" | "directml" | "cpu" => next.inference_device.trim().to_ascii_lowercase(),
            _ => "auto".into(),
        };
        next.render_threads = next.render_threads.min(64);
        next.pcm_cache_max_mb = next.pcm_cache_max_mb.clamp(256, 65_536);
        next.default_ducking_db = if next.default_ducking_db.is_finite() {
            next.default_ducking_db.clamp(-30.0, 0.0)
        } else {
            DEFAULT_DUCKING_DB
        };
        next.max_auto_stretch = if next.max_auto_stretch.is_finite() {
            next.max_auto_stretch.clamp(1.02, MAX_SEGMENT_TEMPO as f32)
        } else {
            1.13
        };
        next.max_l_cut_ms = next.max_l_cut_ms.clamp(0, 2_000);
        next.auto_approve_min_score = if next.auto_approve_min_score.is_finite() {
            next.auto_approve_min_score.clamp(50.0, 100.0)
        } else {
            85.0
        };
        let studios: Vec<String> = next
            .preferred_studios
            .into_iter()
            .map(|item| item.trim().to_owned())
            .filter(|item| !item.is_empty())
            .collect();
        next.preferred_studios = if studios.is_empty() {
            Self::default().preferred_studios
        } else {
            studios
        };
        next
    }

    /// Resolves effective worker count (`min(num_cpus, 10)` when `render_threads == 0`).
    pub fn effective_render_threads(&self) -> usize {
        if self.render_threads == 0 {
            std::thread::available_parallelism()
                .map_or(1, |count| count.get().min(10))
                .max(1)
        } else {
            self.render_threads.clamp(1, 64)
        }
    }
}

#[cfg(test)]
mod tests;
