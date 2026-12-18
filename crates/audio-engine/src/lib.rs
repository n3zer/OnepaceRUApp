//! Audio calibration, cut refinement, and assembly from a frame-matched EDL.

use std::{
    collections::BTreeMap,
    io,
    path::{Path, PathBuf},
    sync::{Arc, OnceLock, RwLock},
    time::Duration,
};

use core_types::{
    AppSettings, AudioOffsetReport, AudioOffsetSample, Edl, EdlSegmentKind, QaIssue, QaVerdict,
    StageQa,
};
use serde::{Deserialize, Serialize};
use thiserror::Error;
use tokio::fs;

pub mod assembly;
pub mod donor_resolver;
pub mod healing;
pub mod media;
pub mod models;
pub mod safe_cut;
pub mod transcription;
pub mod vocal_separation;
mod signal;

pub use signal::CorrelationMethod;
use signal::SAMPLE_RATE;

pub const OFFSET_QA_FILE: &str = "offset_qa.json";
pub const AB_FILES: [&str; 3] = ["ab_start.mp3", "ab_mid.mp3", "ab_end.mp3"];
const MIN_CONFIDENCE: f64 = 0.80;
const MIN_WINDOW_MS: u64 = 1_500;
const WINDOW_MS: u64 = 6_000;
const SEARCH_MS: f64 = 2_000.0;
const AB_MS: u64 = 10_000;
const DRIFT_THRESHOLD_MS: f64 = 60.0;
const TARGET_SAMPLES: usize = 5;
const MAX_CALIBRATION_ATTEMPTS: usize = 24;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum InferenceDevice {
    Auto,
    Cuda,
    DirectMl,
    Cpu,
}

impl InferenceDevice {
    pub fn parse(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "cuda" => Self::Cuda,
            "directml" => Self::DirectMl,
            "cpu" => Self::Cpu,
            _ => Self::Auto,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Cuda => "cuda",
            Self::DirectMl => "directml",
            Self::Cpu => "cpu",
        }
    }
}

#[derive(Debug, Clone)]
pub struct RuntimeSettings {
    pub inference_device: InferenceDevice,
    pub render_threads: usize,
    pub pcm_cache_max_mb: usize,
    pub generate_telegram_mp4: bool,
    pub models_dir: String,
}

impl Default for RuntimeSettings {
    fn default() -> Self {
        Self::from_app_settings(&AppSettings::default())
    }
}

impl RuntimeSettings {
    pub fn from_app_settings(settings: &AppSettings) -> Self {
        let normalized = settings.normalized();
        Self {
            inference_device: InferenceDevice::parse(&normalized.inference_device),
            render_threads: normalized.render_threads,
            pcm_cache_max_mb: normalized.pcm_cache_max_mb,
            generate_telegram_mp4: normalized.generate_telegram_mp4,
            models_dir: normalized.models_dir,
        }
    }
}

fn runtime_store() -> &'static RwLock<RuntimeSettings> {
    static STORE: OnceLock<RwLock<RuntimeSettings>> = OnceLock::new();
    STORE.get_or_init(|| RwLock::new(RuntimeSettings::default()))
}

/// Applies runtime settings (inference provider, render workers, PCM budget) process-wide.
pub fn apply_runtime_settings(settings: &AppSettings) {
    let next = RuntimeSettings::from_app_settings(settings);
    if let Ok(mut guard) = runtime_store().write() {
        *guard = next;
    }
}

pub fn runtime_settings() -> RuntimeSettings {
    runtime_store()
        .read()
        .map(|guard| guard.clone())
        .unwrap_or_default()
}

pub fn effective_render_threads() -> usize {
    let configured = runtime_settings().render_threads;
    if configured == 0 {
        std::thread::available_parallelism()
            .map_or(1, |count| count.get().min(10))
            .max(1)
    } else {
        configured.clamp(1, 64)
    }
}

pub fn pcm_cache_budget_bytes() -> usize {
    runtime_settings()
        .pcm_cache_max_mb
        .clamp(256, 65_536)
        .saturating_mul(1024 * 1024)
}

pub(crate) fn render_thread_pool() -> io::Result<Arc<rayon::ThreadPool>> {
    type Pools = BTreeMap<usize, Arc<rayon::ThreadPool>>;
    static POOLS: OnceLock<std::sync::Mutex<Pools>> = OnceLock::new();
    let threads = effective_render_threads();
    let mut guard = POOLS
        .get_or_init(|| std::sync::Mutex::new(BTreeMap::new()))
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    if let Some(pool) = guard.get(&threads) {
        return Ok(Arc::clone(pool));
    }
    let pool = Arc::new(
        rayon::ThreadPoolBuilder::new()
            .num_threads(threads)
            .thread_name(|index| format!("audio-render-{index}"))
            .build()
            .map_err(io::Error::other)?,
    );
    guard.insert(threads, Arc::clone(&pool));
    Ok(pool)
}

#[derive(Debug, Clone, Copy, Default)]
pub struct DonorStreams {
    pub japanese: Option<u32>,
    pub russian: Option<u32>,
}

#[derive(Debug, Clone)]
pub struct CalibrationOptions {
    pub ffmpeg: PathBuf,
    pub ffprobe: PathBuf,
    pub watchdog: Duration,
    pub reference_japanese_stream: Option<u32>,
    pub donor_streams: BTreeMap<PathBuf, DonorStreams>,
}

impl Default for CalibrationOptions {
    fn default() -> Self {
        Self {
            ffmpeg: "ffmpeg".into(),
            ffprobe: "ffprobe".into(),
            watchdog: Duration::from_secs(60),
            reference_japanese_stream: None,
            donor_streams: BTreeMap::new(),
        }
    }
}

#[derive(Debug, Serialize, Deserialize)]
pub struct CalibrationReport {
    #[serde(flatten)]
    pub offset: AudioOffsetReport,
    #[serde(flatten)]
    pub qa: StageQa,
    /// Fitted change in offset from EDL time zero to the last destination timestamp.
    pub end_to_end_drift_ms: f64,
    pub drift_detected: bool,
    pub observations: Vec<OffsetObservation>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct OffsetObservation {
    pub timestamp_ms: u64,
    pub donor_file: PathBuf,
    pub stream_index: u32,
    pub method: CorrelationMethod,
    pub correlation: f64,
}

#[derive(Debug, Error)]
pub enum CalibrationError {
    #[error(transparent)]
    Io(#[from] io::Error),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
    #[error("{program} failed: {details}")]
    Tool { program: String, details: String },
    #[error("could not select {role} audio in {}", path.display())]
    Track { path: PathBuf, role: &'static str },
    #[error("invalid EDL ranges")]
    InvalidEdl,
    #[error("audio calibration needs three reliable sample points; found {0}")]
    InsufficientSamples(usize),
    #[error("fitted drift is outside the supported tempo range")]
    InvalidDrift,
    #[error("audio calibration is already writing to {}", .0.display())]
    InUse(PathBuf),
}

#[derive(Clone, Copy)]
struct Segment<'a> {
    path: &'a Path,
    dst_start: u64,
    dst_end: u64,
    src_start: u64,
    src_end: u64,
    manual: i64,
    confidence: f64,
}

impl Segment<'_> {
    fn duration(self) -> u64 {
        self.dst_end - self.dst_start
    }
    fn pace(self) -> f64 {
        (self.src_end - self.src_start) as f64 / self.duration() as f64
    }
    fn source_at(self, dst_ms: u64) -> f64 {
        self.src_start as f64 + (dst_ms - self.dst_start) as f64 * self.pace() + self.manual as f64
    }
}

#[derive(Clone, Copy)]
struct Window<'a> {
    segment: Segment<'a>,
    start: u64,
    duration: u64,
}

impl Window<'_> {
    fn time(self) -> u64 {
        self.start + self.duration / 2
    }
}

struct Accepted<'a> {
    window: Window<'a>,
    sample: AudioOffsetSample,
    observation: OffsetObservation,
}

struct Donor {
    path: PathBuf,
    origin_ms: f64,
    japanese: Option<u32>,
    russian: u32,
}

/// Positive lag means the donor cue occurs later than its EDL-mapped position.
/// Read the donor later by that offset to align it to the reference.
pub async fn calibrate(
    edl: &Edl,
    one_pace: impl AsRef<Path>,
    output_dir: impl AsRef<Path>,
    options: &CalibrationOptions,
) -> Result<CalibrationReport, CalibrationError> {
    let (candidates, populated_thirds, end_ms) = candidate_windows(edl)?;
    if candidates.len() < 3 {
        return Err(CalibrationError::InsufficientSamples(candidates.len()));
    }
    let output_dir = output_dir.as_ref();
    fs::create_dir_all(output_dir).await?;
    let lock = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(output_dir.join(".calibrate.lock"))
        .await?
        .into_std()
        .await;
    match lock.try_lock() {
        Ok(()) => {}
        Err(std::fs::TryLockError::WouldBlock) => {
            return Err(CalibrationError::InUse(output_dir.to_owned()));
        }
        Err(std::fs::TryLockError::Error(error)) => return Err(error.into()),
    }
    let one_pace = std::path::absolute(one_pace)?;
    let reference = media::probe(&one_pace, options).await?;
    let jp = reference.reference(&one_pace, options.reference_japanese_stream)?;
    let mut donors = BTreeMap::new();
    let mut accepted = Vec::new();
    let mut failed_times = Vec::new();
    let mut covered_thirds = [false; 3];
    for window in candidates.into_iter().take(MAX_CALIBRATION_ATTEMPTS) {
        let path = window.segment.path;
        if !donors.contains_key(path) {
            let absolute = std::path::absolute(path)?;
            let media = media::probe(&absolute, options).await?;
            let overrides = options
                .donor_streams
                .get(path)
                .or_else(|| options.donor_streams.get(&absolute))
                .copied()
                .unwrap_or_default();
            let (japanese, russian) = media.donor(&absolute, overrides)?;
            donors.insert(
                path,
                Donor {
                    path: absolute,
                    origin_ms: media.origin_ms,
                    japanese,
                    russian,
                },
            );
        }
        let donor = &donors[path];
        let ref_pcm = media::decode(
            &one_pace,
            reference.origin_ms,
            jp,
            window.start as f64,
            window.duration as f64,
            options,
        )
        .await?;
        if let Some((peak, method, stream_index)) =
            measure(&ref_pcm, donor, window, options).await?
        {
            if end_ms > 0 {
                let third = ((u128::from(window.time()) * 3) / u128::from(end_ms)).min(2) as usize;
                covered_thirds[third] = true;
            }
            accepted.push(Accepted {
                window,
                sample: AudioOffsetSample {
                    timestamp_ms: window.time(),
                    offset_ms: peak.delay_ms,
                },
                observation: OffsetObservation {
                    timestamp_ms: window.time(),
                    donor_file: donor.path.clone(),
                    stream_index,
                    method,
                    correlation: peak.score,
                },
            });
            if accepted.len() >= TARGET_SAMPLES
                && (0..3).all(|i| !populated_thirds[i] || covered_thirds[i])
            {
                break;
            }
        } else {
            failed_times.push(window.time());
        }
    }
    if accepted.len() < 3 {
        return Err(CalibrationError::InsufficientSamples(accepted.len()));
    }
    accepted.sort_by_key(|entry| entry.window.time());
    let mut issues = Vec::new();
    if accepted.len() < TARGET_SAMPLES {
        for timestamp_ms in failed_times {
            issues.push(issue(
                "unreliable_lag",
                "No distinct correlation peak in this calibration window",
                Some(timestamp_ms),
            ));
        }
    }
    let points: Vec<_> = accepted.iter().map(|entry| entry.sample.clone()).collect();
    let model = fit(&points, end_ms)?;
    if model.drift_detected() {
        tracing::warn!(
            global_offset_ms = model.offset_ms,
            end_to_end_drift_ms = model.drift_ms,
            tempo_factor = model.tempo_factor(),
            "DRIFT_DETECTED"
        );
        issues.push(issue(
            "DRIFT_DETECTED",
            format!("End-to-end audio drift is {:.2} ms", model.drift_ms),
            None,
        ));
    }
    let max_residual_ms = points
        .iter()
        .map(|point| (point.offset_ms - model.at(point.timestamp_ms)).abs())
        .fold(0.0, f64::max);
    if max_residual_ms > DRIFT_THRESHOLD_MS {
        issues.push(issue(
            "inconsistent_offsets",
            "Offsets disagree with the fitted drift model",
            None,
        ));
    }
    let span = points.last().unwrap().timestamp_ms - points[0].timestamp_ms;
    if span < end_ms / 2 {
        issues.push(issue(
            "limited_sample_span",
            "End-to-end drift is extrapolated from less than half the EDL timeline",
            None,
        ));
    }

    let mut previews = Vec::new();
    for (filename, index) in AB_FILES
        .into_iter()
        .zip([0, accepted.len() / 2, accepted.len() - 1])
    {
        let window = accepted[index].window;
        let donor = &donors[window.segment.path];
        let pcm = preview(
            &one_pace,
            reference.origin_ms,
            jp,
            donor,
            window,
            model,
            options,
        )
        .await?;
        previews.push((
            output_dir.join(filename),
            media::encode_ab(&pcm, output_dir, options).await?,
        ));
    }
    let report = CalibrationReport {
        offset: AudioOffsetReport {
            global_offset_ms: model.offset_ms,
            drift_ms_per_minute: model.slope * 60_000.0,
            tempo_factor: model.tempo_factor(),
            sample_points: points,
        },
        qa: StageQa {
            stage: "calibrate".into(),
            verdict: if issues.is_empty() {
                QaVerdict::Pass
            } else {
                QaVerdict::Warn
            },
            metrics: BTreeMap::from([
                ("max_residual_ms".into(), max_residual_ms),
                ("sample_span_ms".into(), span as f64),
                ("reliable_points".into(), accepted.len() as f64),
            ]),
            issues,
            debug_artifact_paths: previews.iter().map(|(path, _)| path.clone()).collect(),
        },
        end_to_end_drift_ms: model.drift_ms,
        drift_detected: model.drift_detected(),
        observations: accepted
            .into_iter()
            .map(|entry| entry.observation)
            .collect(),
    };
    for (path, bytes) in previews {
        media::publish(&path, &bytes)?;
    }
    media::publish(
        &output_dir.join(OFFSET_QA_FILE),
        &serde_json::to_vec_pretty(&report)?,
    )?;
    Ok(report)
}

#[cfg_attr(not(test), allow(dead_code))]
fn windows(edl: &Edl) -> Result<(Vec<Window<'_>>, u64), CalibrationError> {
    let (mut selected, _, last) = build_windows(edl, Some(TARGET_SAMPLES))?;
    selected.sort_by_key(|window| window.time());
    Ok((selected, last))
}

fn candidate_windows(edl: &Edl) -> Result<(Vec<Window<'_>>, [bool; 3], u64), CalibrationError> {
    build_windows(edl, None)
}

fn build_windows(
    edl: &Edl,
    limit: Option<usize>,
) -> Result<(Vec<Window<'_>>, [bool; 3], u64), CalibrationError> {
    let mut last = 0;
    let mut segments = Vec::new();
    for entry in &edl.segments {
        if entry.dst_start_ms < last || entry.dst_start_ms >= entry.dst_end_ms {
            return Err(CalibrationError::InvalidEdl);
        }
        last = entry.dst_end_ms;
        if let EdlSegmentKind::Match {
            donor_file,
            src_start_ms,
            src_end_ms,
            confidence,
            manual_offset_ms,
            ..
        } = &entry.kind
        {
            if src_start_ms >= src_end_ms || !(0.0..=1.0).contains(confidence) {
                return Err(CalibrationError::InvalidEdl);
            }
            let segment = Segment {
                path: donor_file,
                dst_start: entry.dst_start_ms,
                dst_end: entry.dst_end_ms,
                src_start: *src_start_ms,
                src_end: *src_end_ms,
                manual: manual_offset_ms.unwrap_or(0),
                confidence: *confidence,
            };
            if *confidence >= MIN_CONFIDENCE && segment.duration() >= MIN_WINDOW_MS {
                segments.push(segment);
            }
        }
    }
    let mut populated_thirds = [false; 3];
    if last > 0 {
        for segment in &segments {
            let center = segment.dst_start + segment.duration() / 2;
            let third = ((u128::from(center) * 3) / u128::from(last)).min(2) as usize;
            populated_thirds[third] = true;
        }
    }
    let mut selected = Vec::<Window<'_>>::new();
    let used = |selected: &[Window<'_>], segment: Segment<'_>| {
        selected
            .iter()
            .any(|item| item.segment.dst_start == segment.dst_start)
    };
    for third in 0..3 {
        let bound = |i| (u128::from(last) * i / 3) as u64;
        let (start, end) = (bound(third), bound(third + 1));
        let mid = start + (end - start) / 2;
        let best = segments.iter().copied().max_by(|a, b| {
            let key = |segment| {
                let center = centered_window(segment, mid).time();
                (
                    (start..end).contains(&center),
                    !used(&selected, segment),
                    std::cmp::Reverse(center.abs_diff(mid).saturating_sub((end - start) / 2)),
                    segment.duration(),
                )
            };
            key(*a)
                .cmp(&key(*b))
                .then_with(|| a.confidence.total_cmp(&b.confidence))
        });
        if let Some(segment) = best {
            let window = centered_window(segment, mid);
            if !selected.iter().any(|item| item.time() == window.time()) {
                selected.push(window);
            }
        }
    }
    segments.sort_by(|a, b| {
        b.duration()
            .cmp(&a.duration())
            .then_with(|| b.confidence.total_cmp(&a.confidence))
    });
    for segment in segments {
        if limit.is_some_and(|max| selected.len() == max) {
            break;
        }
        if !used(&selected, segment) {
            selected.push(centered_window(
                segment,
                segment.dst_start + segment.duration() / 2,
            ));
        }
    }
    Ok((selected, populated_thirds, last))
}

fn centered_window(segment: Segment<'_>, target: u64) -> Window<'_> {
    let duration = segment.duration().min(WINDOW_MS);
    Window {
        segment,
        start: target
            .saturating_sub(duration / 2)
            .clamp(segment.dst_start, segment.dst_end - duration),
        duration,
    }
}

async fn measure(
    reference: &[i16],
    donor: &Donor,
    window: Window<'_>,
    options: &CalibrationOptions,
) -> Result<Option<(signal::Peak, CorrelationMethod, u32)>, CalibrationError> {
    let nominal = window.segment.source_at(window.start);
    let donor_start = (nominal - SEARCH_MS).max(0.0);
    let ratio = window.segment.pace();
    let duration = nominal + window.duration as f64 * ratio + SEARCH_MS - donor_start;
    if duration <= 0.0 || duration > 30_000.0 {
        return Ok(None);
    }
    let resample = |donor_pcm: Vec<i16>| -> Vec<i16> {
        (0..(donor_pcm.len() as f64 / ratio)
            .floor()
            .min((SAMPLE_RATE * 30) as f64) as usize)
            .map(|i| interpolate(&donor_pcm, i as f64 * ratio))
            .collect()
    };
    if let Some(jp_track) = donor.japanese
        && let Ok(donor_pcm) = media::decode(
            &donor.path,
            donor.origin_ms,
            jp_track,
            donor_start,
            duration,
            options,
        )
        .await
    {
        let normalized = resample(donor_pcm);
        let reference = reference.to_vec();
        let peak = tokio::task::spawn_blocking(move || {
            signal::window_lag(&reference, &normalized, CorrelationMethod::JapaneseWaveform)
        })
        .await
        .map_err(io::Error::other)?;
        if let Some(peak) = peak {
            let delay_ms = donor_start - nominal + peak.delay_ms * ratio;
            if delay_ms.abs() <= SEARCH_MS + 0.01 {
                return Ok(Some((
                    signal::Peak { delay_ms, ..peak },
                    CorrelationMethod::JapaneseWaveform,
                    jp_track,
                )));
            }
        }
    }

    let donor_pcm = media::decode(
        &donor.path,
        donor.origin_ms,
        donor.russian,
        donor_start,
        duration,
        options,
    )
    .await?;
    let normalized = resample(donor_pcm);
    let reference = reference.to_vec();
    let peak = tokio::task::spawn_blocking(move || {
        signal::voiceover_window_lag(&reference, &normalized)
            .map(|peak| (peak, CorrelationMethod::JapaneseWaveform))
            .or_else(|| {
                signal::window_lag(&reference, &normalized, CorrelationMethod::RussianEnvelope)
                    .map(|peak| (peak, CorrelationMethod::RussianEnvelope))
            })
    })
    .await
    .map_err(io::Error::other)?;
    if let Some((peak, method)) = peak {
        let delay_ms = donor_start - nominal + peak.delay_ms * ratio;
        if delay_ms.abs() <= SEARCH_MS + 0.01 {
            return Ok(Some((
                signal::Peak { delay_ms, ..peak },
                method,
                donor.russian,
            )));
        }
    }
    Ok(None)
}

#[derive(Clone, Copy)]
struct Model {
    offset_ms: f64,
    slope: f64,
    drift_ms: f64,
}

impl Model {
    fn at(self, ms: u64) -> f64 {
        self.offset_ms + self.slope * ms as f64
    }
    fn drift_detected(self) -> bool {
        self.drift_ms.abs() > DRIFT_THRESHOLD_MS + 1e-9
    }
    fn tempo_factor(self) -> f64 {
        if self.drift_detected() {
            1.0 + self.slope
        } else {
            1.0
        }
    }
}

fn fit(points: &[AudioOffsetSample], end_ms: u64) -> Result<Model, CalibrationError> {
    let mut slopes = Vec::new();
    for (i, left) in points.iter().enumerate() {
        for right in &points[i + 1..] {
            let elapsed = right.timestamp_ms.saturating_sub(left.timestamp_ms);
            if elapsed > 0 {
                slopes.push((right.offset_ms - left.offset_ms) / elapsed as f64);
            }
        }
    }
    if slopes.is_empty() {
        return Err(CalibrationError::InsufficientSamples(0));
    }
    let slope = median(&mut slopes);
    let mut offsets: Vec<_> = points
        .iter()
        .map(|sample| sample.offset_ms - slope * sample.timestamp_ms as f64)
        .collect();
    let model = Model {
        offset_ms: median(&mut offsets),
        slope,
        drift_ms: slope * end_ms as f64,
    };
    if !(0.5..=100.0).contains(&model.tempo_factor()) {
        return Err(CalibrationError::InvalidDrift);
    }
    Ok(model)
}

fn median(values: &mut [f64]) -> f64 {
    values.sort_by(f64::total_cmp);
    (values[values.len() / 2] + values[(values.len() - 1) / 2]) / 2.0
}

async fn preview(
    reference: &Path,
    reference_origin: f64,
    jp: u32,
    donor: &Donor,
    window: Window<'_>,
    model: Model,
    options: &CalibrationOptions,
) -> Result<Vec<u8>, CalibrationError> {
    let segment = window.segment;
    let duration = AB_MS.min(segment.duration());
    let start = window
        .time()
        .saturating_sub(duration / 2)
        .clamp(segment.dst_start, segment.dst_end - duration);
    let expected = segment.source_at(start) + model.at(start);
    let read_start = expected.floor().max(0.0);
    let pace = segment.pace() + model.tempo_factor() - 1.0;
    if !pace.is_finite() || !(0.1..=8.0).contains(&pace) {
        return Err(CalibrationError::InvalidDrift);
    }
    let donor_duration = (expected + duration as f64 * pace - read_start + 1.0).max(0.0);
    let relative_samples = (expected - read_start) * SAMPLE_RATE as f64 / 1000.0;
    let (left, right) = tokio::try_join!(
        media::decode(
            reference,
            reference_origin,
            jp,
            start as f64,
            duration as f64,
            options
        ),
        async {
            if donor_duration == 0.0 {
                return Ok(Vec::new());
            }
            media::decode(
                &donor.path,
                donor.origin_ms,
                donor.russian,
                read_start,
                donor_duration,
                options,
            )
            .await
        },
    )?;
    let mut pcm = Vec::with_capacity(AB_MS as usize * SAMPLE_RATE / 1000 * 4);
    let usable = duration as usize * SAMPLE_RATE / 1000;
    for index in 0..AB_MS as usize * SAMPLE_RATE / 1000 {
        pcm.extend_from_slice(&left.get(index).copied().unwrap_or(0).to_le_bytes());
        let value = if index < usable {
            interpolate(&right, relative_samples + index as f64 * pace)
        } else {
            0
        };
        pcm.extend_from_slice(&value.to_le_bytes());
    }
    Ok(pcm)
}

fn interpolate(pcm: &[i16], index: f64) -> i16 {
    if index < 0.0 || index >= pcm.len() as f64 {
        return 0;
    }
    let base = index as usize;
    let alpha = index - base as f64;
    let left = f64::from(pcm[base]);
    let right = pcm.get(base + 1).map_or(left, |&value| f64::from(value));
    (left + (right - left) * alpha).round() as i16
}

fn issue(code: &str, message: impl Into<String>, timestamp_ms: Option<u64>) -> QaIssue {
    QaIssue {
        code: code.into(),
        message: message.into(),
        timestamp_ms,
    }
}

#[cfg(test)]
mod tests;
