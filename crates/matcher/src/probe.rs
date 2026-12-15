use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

use core_types::QaIssue;
use serde::{Deserialize, Serialize};
use tokio::{fs, process::Command};

use crate::{IngestOptions, diagnostics, issue, run_tool};

#[derive(Debug, Serialize, Deserialize)]
pub struct MediaProbe {
    pub path: PathBuf,
    pub container: Option<String>,
    pub duration_secs: Option<f64>,
    pub fps: Option<f64>,
    pub integrity_ok: bool,
    pub needs_cfr_retime: bool,
    pub streams: Vec<MediaStream>,
}

impl MediaProbe {
    pub(crate) fn audio_streams(&self) -> impl Iterator<Item = &MediaStream> {
        self.streams.iter().filter(|stream| stream.kind == "audio")
    }
}

#[derive(Debug, Serialize, Deserialize)]
pub struct MediaStream {
    pub index: u32,
    pub kind: String,
    pub codec: Option<String>,
    pub language: Option<String>,
    pub channels: Option<u32>,
    pub sample_rate_hz: Option<u32>,
    pub is_default: bool,
    pub timing: Option<StreamTiming>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct StreamTiming {
    pub frames: usize,
    pub missing_pts_frames: usize,
    pub non_monotonic_pts: usize,
    pub pts_monotonic: bool,
    pub variable_frame_rate: bool,
    pub vfr_causes_drift: bool,
    pub max_cfr_drift_ms: Option<f64>,
}

#[derive(Default, Deserialize)]
struct ProbeJson {
    #[serde(default)]
    streams: Vec<ProbeStream>,
    #[serde(default)]
    format: ProbeFormat,
}

#[derive(Default, Deserialize)]
struct ProbeFormat {
    format_name: Option<String>,
    duration: Option<String>,
}

#[derive(Deserialize)]
struct ProbeStream {
    index: u32,
    #[serde(default)]
    codec_type: String,
    codec_name: Option<String>,
    duration: Option<String>,
    avg_frame_rate: Option<String>,
    r_frame_rate: Option<String>,
    time_base: Option<String>,
    channels: Option<u32>,
    sample_rate: Option<String>,
    #[serde(default)]
    disposition: Disposition,
    #[serde(default)]
    tags: BTreeMap<String, String>,
}

#[derive(Default, Deserialize)]
struct Disposition {
    #[serde(default)]
    default: u8,
    #[serde(default)]
    attached_pic: u8,
}

pub(crate) async fn inspect(
    path: &Path,
    label: &str,
    options: &IngestOptions,
) -> (MediaProbe, Vec<QaIssue>) {
    let mut report = MediaProbe {
        path: path.to_owned(),
        container: None,
        duration_secs: None,
        fps: None,
        integrity_ok: false,
        needs_cfr_retime: false,
        streams: Vec::new(),
    };
    let mut issues = Vec::new();
    let result = read_metadata(path, options).await;
    let (metadata, metadata_errors) = match result {
        Ok(value) => value,
        Err(error) => {
            issues.push(issue("probe_failed", format!("{label}: {error}")));
            return (report, issues);
        }
    };
    report.integrity_ok = metadata_errors.is_empty();
    if !metadata_errors.is_empty() {
        issues.push(issue(
            "container_error",
            format!("{label}: {metadata_errors}"),
        ));
    }
    report.container = metadata.format.format_name;
    report.duration_secs = positive(metadata.format.duration.as_deref()).or_else(|| {
        metadata
            .streams
            .iter()
            .filter_map(|stream| positive(stream.duration.as_deref()))
            .reduce(f64::max)
    });
    if report.duration_secs.is_none() {
        report.integrity_ok = false;
        issues.push(issue(
            "missing_duration",
            format!("{label} has no positive duration"),
        ));
    }

    let mut frame_command = ffprobe(options);
    frame_command
        .args([
            "-show_frames",
            "-show_entries",
            "frame=stream_index,pts,best_effort_timestamp",
            "-of",
            "compact=p=0:nk=0",
            "-i",
        ])
        .arg(path);
    let frames = match run_tool(frame_command, options.watchdog).await {
        Ok(output) => {
            let errors = diagnostics(&output.stderr);
            if !output.status.success() || !errors.is_empty() {
                report.integrity_ok = false;
                issues.push(issue(
                    "decode_error",
                    format!("{label} frame scan ({}): {errors}", output.status),
                ));
            }
            parse_frames(&output.stdout)
        }
        Err(error) => {
            report.integrity_ok = false;
            issues.push(issue("frame_scan_failed", format!("{label}: {error}")));
            BTreeMap::new()
        }
    };

    let mut has_video = false;
    for stream in metadata.streams {
        let is_video = stream.codec_type == "video" && stream.disposition.attached_pic == 0;
        let interval = fraction(stream.time_base.as_deref());
        let avg_fps = fraction(stream.avg_frame_rate.as_deref());
        let pts = frames
            .get(&stream.index)
            .map(Vec::as_slice)
            .unwrap_or_default();
        if is_video && !has_video {
            has_video = true;
            report.fps = avg_fps
                .or_else(|| observed_fps(pts, interval))
                .or_else(|| fraction(stream.r_frame_rate.as_deref()));
        }
        let timing = (is_video || stream.codec_type == "audio")
            .then(|| analyze_timing(pts, is_video, interval, avg_fps));
        if let Some(timing) = &timing {
            if timing.frames == 0 {
                report.integrity_ok = false;
                issues.push(issue(
                    "empty_stream",
                    format!("{label} stream {} has no decoded frames", stream.index),
                ));
            }
            if !timing.pts_monotonic {
                report.needs_cfr_retime = true;
                issues.push(issue(
                    "broken_pts",
                    format!(
                        "{label} stream {} has {} missing and {} non-increasing timestamps",
                        stream.index, timing.missing_pts_frames, timing.non_monotonic_pts
                    ),
                ));
            }
            if timing.variable_frame_rate {
                report.needs_cfr_retime |= timing.vfr_causes_drift;
                let detail = if timing.vfr_causes_drift {
                    "with drift requiring CFR retime"
                } else {
                    "within CFR drift tolerance"
                };
                issues.push(issue(
                    "variable_frame_rate",
                    format!(
                        "{label} video stream {} is variable frame rate {detail}",
                        stream.index
                    ),
                ));
            }
        }
        report.streams.push(MediaStream {
            index: stream.index,
            kind: stream.codec_type,
            codec: stream.codec_name,
            language: stream
                .tags
                .into_iter()
                .find_map(|(key, value)| key.eq_ignore_ascii_case("language").then_some(value)),
            channels: stream.channels,
            sample_rate_hz: stream.sample_rate.and_then(|rate| rate.parse().ok()),
            is_default: stream.disposition.default != 0,
            timing,
        });
    }
    if !has_video || report.audio_streams().next().is_none() {
        report.integrity_ok = false;
        issues.push(issue(
            "missing_stream",
            format!("{label} requires video and audio streams"),
        ));
    }
    (report, issues)
}

fn ffprobe(options: &IngestOptions) -> Command {
    let mut command = Command::new(&options.ffprobe);
    command.args(["-v", "error", "-protocol_whitelist", "file"]);
    command
}

async fn read_metadata(
    path: &Path,
    options: &IngestOptions,
) -> Result<(ProbeJson, String), String> {
    if !fs::metadata(path)
        .await
        .map_err(|error| error.to_string())?
        .is_file()
    {
        return Err("input is not a regular file".into());
    }
    let mut command = ffprobe(options);
    command
        .args([
            "-show_format",
            "-show_streams",
            "-show_error",
            "-of",
            "json",
            "-i",
        ])
        .arg(path);
    let output = run_tool(command, options.watchdog).await?;
    let errors = diagnostics(&output.stderr);
    if !output.status.success() {
        return Err(format!("ffprobe exited with {}: {errors}", output.status));
    }
    let metadata = serde_json::from_slice(&output.stdout)
        .map_err(|error| format!("invalid ffprobe metadata: {error}"))?;
    Ok((metadata, errors))
}

pub(crate) fn parse_frames(input: &[u8]) -> BTreeMap<u32, Vec<Option<i64>>> {
    let mut frames = BTreeMap::<u32, Vec<_>>::new();
    for line in String::from_utf8_lossy(input).lines() {
        let (mut index, mut pts, mut best_effort) = (None, None, None);
        for (key, value) in line.split('|').filter_map(|field| field.split_once('=')) {
            match key {
                "stream_index" => index = value.parse().ok(),
                "pts" => pts = value.parse().ok(),
                "best_effort_timestamp" => best_effort = value.parse().ok(),
                _ => {}
            }
        }
        if let Some(index) = index {
            frames.entry(index).or_default().push(pts.or(best_effort));
        }
    }
    frames
}

pub(crate) fn analyze_timing(
    pts: &[Option<i64>],
    is_video: bool,
    tick: Option<f64>,
    avg_fps: Option<f64>,
) -> StreamTiming {
    let valid: Vec<i64> = pts.iter().flatten().copied().collect();
    let non_monotonic_pts = valid.windows(2).filter(|pair| pair[1] <= pair[0]).count();
    let missing_pts_frames = pts.len() - valid.len();
    let pts_monotonic = !pts.is_empty() && missing_pts_frames == 0 && non_monotonic_pts == 0;
    let mut timing = StreamTiming {
        frames: pts.len(),
        missing_pts_frames,
        non_monotonic_pts,
        pts_monotonic,
        variable_frame_rate: false,
        vfr_causes_drift: false,
        max_cfr_drift_ms: None,
    };
    let Some(tick) = tick.filter(|_| pts_monotonic && is_video && valid.len() >= 3) else {
        return timing;
    };
    let mut deltas: Vec<f64> = valid
        .windows(2)
        .map(|pair| elapsed_ticks(pair[1], pair[0]) * tick)
        .collect();
    deltas.sort_by(f64::total_cmp);
    let typical = deltas[deltas.len() / 2];
    let tolerance = (tick * 1.1).max(0.0005).max(typical * 0.02);
    timing.variable_frame_rate = deltas
        .iter()
        .any(|delta| (delta - typical).abs() > tolerance);
    let period = avg_fps
        .or_else(|| observed_fps(pts, Some(tick)))
        .map(|fps| 1.0 / fps);
    timing.max_cfr_drift_ms = period
        .map(|period| {
            valid
                .iter()
                .enumerate()
                .map(|(index, pts)| {
                    (elapsed_ticks(*pts, valid[0]) * tick - index as f64 * period).abs() * 1000.0
                })
                .fold(0.0, f64::max)
        })
        .filter(|value| value.is_finite());
    timing.vfr_causes_drift = timing.variable_frame_rate
        && timing
            .max_cfr_drift_ms
            .zip(period)
            .is_some_and(|(drift, period)| drift > 50.0_f64.max(2_000.0 * period));
    timing
}

fn elapsed_ticks(end: i64, start: i64) -> f64 {
    (i128::from(end) - i128::from(start)) as f64
}

fn observed_fps(pts: &[Option<i64>], tick: Option<f64>) -> Option<f64> {
    let duration = elapsed_ticks((*pts.last()?)?, (*pts.first()?)?) * tick?;
    let fps = pts.len().saturating_sub(1) as f64 / duration;
    (fps.is_finite() && fps > 0.0).then_some(fps)
}

fn positive(value: Option<&str>) -> Option<f64> {
    let number: f64 = value?.parse().ok()?;
    (number.is_finite() && number > 0.0).then_some(number)
}

fn fraction(value: Option<&str>) -> Option<f64> {
    let (num, den) = value?.split_once('/')?;
    let result = positive(Some(num))? / positive(Some(den))?;
    (result.is_finite() && result > 0.0).then_some(result)
}
