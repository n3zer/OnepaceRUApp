use std::{
    fs::File,
    io::{self, BufRead, BufReader, Write},
    path::Path,
    process::{Output, Stdio},
    sync::Arc,
};

use audio_engine::{
    CalibrationOptions,
    media::{
        EbuTrack, Pcm,
        cache::{Cache, FileVersion, Tool},
        ebu_track, stream_metadata, tool_command,
    },
};
use core_types::QaIssue;
use tokio::{process::Command, time};

use super::{AuditError, AuditOptions, issue};

#[derive(Clone)]
pub(super) struct Probe {
    pub russian: u32,
    pub russian_ms: f64,
    pub russian_end_ms: f64,
    pub video_ms: f64,
}

fn media_options(options: &AuditOptions) -> CalibrationOptions {
    CalibrationOptions {
        ffmpeg: options.ffmpeg.clone(),
        ffprobe: options.ffprobe.clone(),
        watchdog: options.watchdog,
        ..CalibrationOptions::default()
    }
}

fn media_error(error: audio_engine::CalibrationError) -> AuditError {
    AuditError::Tool {
        program: "FFmpeg analysis".into(),
        details: error.to_string(),
    }
}

pub(super) async fn inspect(
    path: &Path,
    work: &Path,
    options: &AuditOptions,
) -> Result<Result<Probe, QaIssue>, AuditError> {
    type InspectKey = (FileVersion, Tool, Tool);
    static INSPECTIONS: Cache<InspectKey, Result<Probe, QaIssue>> =
        Cache::new(32, usize::MAX, |_| 1);
    let key = (
        FileVersion::read(path)?,
        Tool::new(&options.ffmpeg),
        Tool::new(&options.ffprobe),
    );
    Ok(INSPECTIONS
        .get(key, inspect_uncached(path, work, options))
        .await?
        .as_ref()
        .clone())
}

async fn inspect_uncached(
    path: &Path,
    work: &Path,
    options: &AuditOptions,
) -> Result<Result<Probe, QaIssue>, AuditError> {
    let mut decode = ffmpeg(options);
    decode
        .args(["-xerror", "-err_detect", "explode", "-i"])
        .arg(path)
        .args([
            "-map",
            "0:V",
            "-map",
            "0:a",
            "-fps_mode",
            "passthrough",
            "-f",
            "null",
            "-",
        ]);
    let output = run(decode, options).await?;
    if let Some(details) = failure(&output) {
        return Ok(Err(issue("BROKEN_CONTAINER", details, None)));
    }

    let streams = stream_metadata(path, &media_options(options))
        .await
        .map_err(media_error)?;
    let video = streams
        .streams
        .iter()
        .find(|stream| stream.codec_type == "video" && stream.disposition.attached_pic == 0);
    let russian = streams
        .streams
        .iter()
        .filter(|stream| {
            stream.codec_type == "audio"
                && stream.tags.iter().any(|(key, value)| {
                    key.eq_ignore_ascii_case("language")
                        && matches!(
                            value.to_ascii_lowercase().as_str(),
                            "ru" | "rus" | "russian"
                        )
                })
        })
        .max_by_key(|stream| stream.disposition.default);
    let (Some(video), Some(russian)) = (video, russian) else {
        return Ok(Err(issue(
            "MISSING_STREAM",
            "Expected a video stream and a Russian-tagged audio track",
            None,
        )));
    };

    // Matroska often omits stream durations or stores cached duration tags.
    // Measure presentation spans from the actual packet timeline instead.
    let packet_path = work.join("packet-times");
    let mut command = ffprobe(path, options);
    command.args([
        "-show_packets",
        "-show_entries",
        "packet=stream_index,pts_time,duration_time",
        "-of",
        "compact=p=0",
    ]);
    let output =
        run_with_stdout(command, Stdio::from(File::create(&packet_path)?), options).await?;
    if let Some(details) = failure(&output) {
        return Err(AuditError::Tool {
            program: options.ffprobe.display().to_string(),
            details,
        });
    }
    let mut video_bounds = PacketBounds::default();
    let mut audio_bounds = PacketBounds::default();
    for line in BufReader::new(File::open(packet_path)?).lines() {
        let line = line?;
        let fields = |name| {
            line.split('|')
                .filter_map(|part| part.split_once('='))
                .find(|(key, _)| *key == name)
                .map(|(_, value)| value)
        };
        let bounds = match fields("stream_index").and_then(|value| value.parse::<u32>().ok()) {
            Some(index) if index == video.index => &mut video_bounds,
            Some(index) if index == russian.index => &mut audio_bounds,
            _ => continue,
        };
        if let Some(pts) = number(fields("pts_time")) {
            bounds.add(pts, number(fields("duration_time")).unwrap_or(0.0));
        }
    }
    let (Some((video_start, video_end)), Some((audio_start, audio_end))) =
        (video_bounds.range, audio_bounds.range)
    else {
        return Ok(Err(issue(
            "MISSING_TIMESTAMPS",
            "Video or Russian audio has no presentation timestamps",
            None,
        )));
    };
    let origin = number(
        streams
            .format
            .as_ref()
            .and_then(|format| format.start_time.as_deref()),
    )
    .unwrap_or(video_start.min(audio_start));
    if audio_end <= audio_start || video_end <= video_start {
        return Ok(Err(issue(
            "INVALID_DURATION",
            "Video or Russian audio has no measurable duration",
            None,
        )));
    }
    Ok(Ok(Probe {
        russian: russian.index,
        russian_ms: (audio_end - audio_start) * 1000.0,
        russian_end_ms: (audio_end - origin) * 1000.0,
        video_ms: (video_end - video_start) * 1000.0,
    }))
}

#[derive(Default)]
struct PacketBounds {
    range: Option<(f64, f64)>,
}

impl PacketBounds {
    fn add(&mut self, pts: f64, duration: f64) {
        let end = pts + duration.max(0.0);
        self.range = Some(
            self.range
                .map_or((pts, end), |(first, last)| (first.min(pts), last.max(end))),
        );
    }
}

pub(super) struct Loudness {
    pub peak: Option<(f64, u64)>,
    frames: Vec<(f64, f64)>,
    pub audio: Arc<EbuTrack>,
}

impl Loudness {
    pub fn jump_at_with_floor(&self, cut_ms: u64, min_lu: Option<f64>) -> Option<f64> {
        // Each frame represents a 100 ms update of a trailing 400 ms
        // window. Exclude windows that overlap the crossfade at the cut.
        let cut = cut_ms as f64;
        let pre = self
            .frames
            .partition_point(|(start, _)| *start <= cut - 150.0)
            .checked_sub(1)?;
        let post = self
            .frames
            .partition_point(|(start, _)| *start < cut + 350.0);
        let &(before, pre_lu) = self.frames.get(pre)?;
        let &(after, post_lu) = self.frames.get(post)?;
        // Ignore partial windows at the start and windows distant from the cut.
        if before < 300.0 || before < cut - 300.0 || after > cut + 500.0 {
            return None;
        }
        if let Some(floor) = min_lu
            && (pre_lu < floor || post_lu < floor)
        {
            return None;
        }
        Some((pre_lu - post_lu).abs())
    }
}

pub(super) async fn scan_loudness(
    path: &Path,
    russian: u32,
    options: &AuditOptions,
) -> Result<Loudness, AuditError> {
    let audio = ebu_track(path, russian, &media_options(options))
        .await
        .map_err(media_error)?;
    let mut loudness = Loudness {
        peak: None,
        frames: Vec::new(),
        audio,
    };
    let mut time_ms = None;
    for line in loudness.audio.metadata.lines() {
        if line.starts_with("frame:") {
            time_ms = number(
                line.split_whitespace()
                    .find_map(|field| field.strip_prefix("pts_time:")),
            )
            .map(|seconds| seconds * 1_000.0);
        }
        let Some(time) = time_ms else { continue };
        if let Some(lufs) = number(line.strip_prefix("lavfi.r128.M=")) {
            loudness.frames.push((time, lufs));
        }
        if let Some(amplitude) =
            number(line.strip_prefix("lavfi.r128.true_peak=")).filter(|amplitude| *amplitude > 0.0)
        {
            let peak = 20.0 * amplitude.log10();
            if loudness.peak.is_none_or(|(prior, _)| peak > prior) {
                loudness.peak = Some((peak, time.round() as u64));
            }
        }
    }
    loudness.frames.sort_by(|a, b| a.0.total_cmp(&b.0));
    Ok(loudness)
}

pub(super) async fn build_reel(
    pcm: &Pcm,
    audio_end_ms: u64,
    points: &[u64],
    output: &Path,
    options: &AuditOptions,
) -> Result<(), AuditError> {
    const RATE: u32 = 24_000;
    let mut raw =
        tempfile::NamedTempFile::new_in(output.parent().unwrap_or_else(|| Path::new(".")))?;
    for (index, point) in points.iter().enumerate() {
        let start = point.saturating_sub(2_000);
        let end = point.saturating_add(2_000).min(audio_end_ms);
        let audio = pcm.window_ms(start, end);
        if audio.is_empty() {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                format!("no reel audio at {point} ms"),
            )
            .into());
        }
        if index > 0 {
            let samples = RATE / 5;
            for sample in 0..samples {
                let phase = sample as f64 / f64::from(samples);
                let envelope = (std::f64::consts::PI * phase).sin().powi(2);
                let tone =
                    (std::f64::consts::TAU * 880.0 * f64::from(sample) / f64::from(RATE)).sin();
                raw.write_all(&((tone * envelope * 5_000.0) as i16).to_le_bytes())?;
            }
        }
        let pcm_le: Vec<_> = audio
            .iter()
            .flat_map(|sample| ((sample * 32768.0).round() as i16).to_le_bytes())
            .collect();
        raw.write_all(&pcm_le)?;
    }
    raw.flush()?;
    let mut command = ffmpeg(options);
    command
        .args(["-f", "s16le", "-ar", "24000", "-ch_layout", "mono", "-i"])
        .arg(raw.path())
        .args(["-c:a", "libmp3lame", "-b:a", "80k", "-f", "mp3"])
        .arg(output);
    checked(command, options).await?;
    Ok(())
}

fn ffmpeg(options: &AuditOptions) -> Command {
    let mut command = tool_command(&options.ffmpeg);
    command.args([
        "-v",
        "error",
        "-nostdin",
        "-y",
        "-protocol_whitelist",
        "file",
    ]);
    command
}

fn ffprobe(path: &Path, options: &AuditOptions) -> Command {
    let mut command = tool_command(&options.ffprobe);
    command
        .args(["-v", "error", "-protocol_whitelist", "file", "-i"])
        .arg(path);
    command
}

fn number(value: Option<&str>) -> Option<f64> {
    value?.parse::<f64>().ok().filter(|value| value.is_finite())
}

fn failure(output: &Output) -> Option<String> {
    let errors = String::from_utf8_lossy(&output.stderr);
    (!output.status.success() || !errors.trim().is_empty()).then(|| {
        format!(
            "{} {}",
            output.status,
            errors.trim().chars().take(1_500).collect::<String>()
        )
    })
}

async fn checked(command: Command, options: &AuditOptions) -> Result<Output, AuditError> {
    let program = command
        .as_std()
        .get_program()
        .to_string_lossy()
        .into_owned();
    let output = run(command, options).await?;
    if let Some(details) = failure(&output) {
        return Err(AuditError::Tool { program, details });
    }
    Ok(output)
}

async fn run(command: Command, options: &AuditOptions) -> Result<Output, AuditError> {
    run_with_stdout(command, Stdio::piped(), options).await
}

async fn run_with_stdout(
    mut command: Command,
    stdout: Stdio,
    options: &AuditOptions,
) -> Result<Output, AuditError> {
    command
        .stdin(Stdio::null())
        .stdout(stdout)
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    let program = command
        .as_std()
        .get_program()
        .to_string_lossy()
        .into_owned();
    Ok(
        time::timeout(options.watchdog, command.spawn()?.wait_with_output())
            .await
            .map_err(|_| AuditError::Timeout {
                program,
                timeout: options.watchdog,
            })??,
    )
}
