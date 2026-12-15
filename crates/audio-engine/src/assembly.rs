//! Assemble a timeline-length Russian mix and publish playback containers.

mod mux;
#[cfg(test)]
mod tests;

use std::{
    collections::BTreeMap,
    fs::{File, OpenOptions},
    io::{self, BufReader, BufWriter, Read, Write},
    path::{Path, PathBuf},
    time::Duration,
};

use core_types::{AudioOffsetReport, Edl, EdlSegmentKind};
use tokio::{fs, process::Command};

use crate::{CalibrationError, CalibrationOptions, media, safe_cut};

pub const FINAL_MKV_FILE: &str = "final.mkv";
pub const TELEGRAM_MP4_FILE: &str = "telegram.mp4";
pub const TELEGRAM_BOT_LIMIT_BYTES: u64 = 50_000_000;
const FRAMES_PER_MS: u64 = 48;
const FRAME_BYTES: u64 = 8;

#[derive(Debug, Clone)]
pub struct AssemblyOptions {
    pub media: CalibrationOptions,
    pub telegram_limit_bytes: u64,
}

impl Default for AssemblyOptions {
    fn default() -> Self {
        Self {
            media: CalibrationOptions {
                watchdog: Duration::from_secs(600),
                ..CalibrationOptions::default()
            },
            telegram_limit_bytes: TELEGRAM_BOT_LIMIT_BYTES,
        }
    }
}

#[derive(Debug)]
pub struct AssemblyOutput {
    pub final_mkv: PathBuf,
    pub telegram_mp4: PathBuf,
    pub telegram_transcoded: bool,
}

/// Prefer the safe-cut EDL when available. Calibration is optional, and the
/// original audio and other source streams are copied to the archival MKV.
pub async fn assemble(
    edl: &Edl,
    reference: &Path,
    calibration: Option<&AudioOffsetReport>,
    output_dir: &Path,
    options: &AssemblyOptions,
) -> Result<AssemblyOutput, CalibrationError> {
    safe_cut::validate(edl)?;
    let (offset, slope) = match calibration {
        Some(report)
            if report.global_offset_ms.is_finite()
                && (0.5..=100.0).contains(&report.tempo_factor) =>
        {
            (report.global_offset_ms, report.tempo_factor - 1.0)
        }
        Some(_) => return Err(CalibrationError::InvalidDrift),
        None => (0.0, 0.0),
    };
    if options.telegram_limit_bytes == 0 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Telegram size limit must be positive",
        )
        .into());
    }

    let reference_media = media::probe(reference, &options.media).await?;
    let japanese = reference_media.reference(reference, options.media.reference_japanese_stream)?;
    let timeline_end = edl
        .segments
        .last()
        .map_or(0, |segment| segment.dst_end_ms)
        .max(reference_media.duration_ms.map_or(0, |ms| ms.ceil() as u64));
    if timeline_end == 0
        || timeline_end
            .checked_mul(FRAMES_PER_MS * FRAME_BYTES)
            .is_none()
    {
        return Err(CalibrationError::InvalidEdl);
    }
    fs::create_dir_all(output_dir).await?;
    let lock = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(output_dir.join(".assembly.lock"))?;
    lock.try_lock().map_err(io::Error::from)?;
    let final_mkv = output_dir.join(FINAL_MKV_FILE);
    let telegram_mp4 = output_dir.join(TELEGRAM_MP4_FILE);
    let destinations = [final_mkv.as_path(), telegram_mp4.as_path()];
    protect_source(reference, &destinations).await?;
    let work = tempfile::Builder::new()
        .prefix(".audio-")
        .tempdir_in(output_dir)?;
    let pcm_path = work.path().join("joined.f32le");
    let mut joined = BufWriter::new(File::create(&pcm_path)?);
    let spans = spans(edl, timeline_end);
    let mut donors = BTreeMap::new();
    let mut tail = Vec::new();
    let mut left = 0;
    let piece_path = work.path().join("span.f32le");

    for (index, span) in spans.iter().enumerate() {
        let right = spans.get(index + 1).map_or(0, |next| half_fade(span, next));
        let start = span.start - left;
        let frames = (span.duration() + left + right) * FRAMES_PER_MS;
        let mut clip = Clip {
            path: reference,
            stream: japanese,
            start_ms: reference_media.origin_ms + start as f64,
            pace: 1.0,
            frames,
        };
        if let EdlSegmentKind::Match {
            donor_file,
            src_start_ms,
            src_end_ms,
            manual_offset_ms,
            ..
        } = span.kind
        {
            let (origin, russian) = match donors.get(donor_file) {
                Some(track) => *track,
                None => {
                    protect_source(donor_file, &destinations).await?;
                    let media = media::probe(donor_file, &options.media).await?;
                    let explicit = options
                        .media
                        .donor_streams
                        .get(donor_file)
                        .copied()
                        .unwrap_or_default();
                    let (_, russian) = media.donor(donor_file, explicit)?;
                    let track = (media.origin_ms, russian);
                    donors.insert(donor_file, track);
                    track
                }
            };
            let frame_pace = (src_end_ms - src_start_ms) as f64 / span.duration() as f64;
            clip.path = donor_file;
            clip.stream = russian;
            clip.pace = frame_pace + slope;
            clip.start_ms = origin
                + *src_start_ms as f64
                + manual_offset_ms.unwrap_or(0) as f64
                + offset
                + slope * span.start as f64
                - left as f64 * clip.pace;
        }
        extract(&clip, &piece_path, &options.media).await?;
        let mut piece = BufReader::new(File::open(&piece_path)?);
        let head_frames = left * 2 * FRAMES_PER_MS;
        let tail_frames = right * 2 * FRAMES_PER_MS;
        join_piece(
            &mut joined,
            &mut piece,
            &mut tail,
            frames,
            head_frames,
            tail_frames,
        )?;
        left = right;
    }
    joined.flush()?;
    drop(joined);
    if fs::metadata(&pcm_path).await?.len() != timeline_end * FRAMES_PER_MS * FRAME_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "assembled audio length does not match the EDL timeline",
        )
        .into());
    }

    let staged_mkv = work.path().join("final.mkv.part");
    let staged_mp4 = work.path().join("telegram.mp4.part");
    mux::archival(
        reference,
        &reference_media,
        &pcm_path,
        &staged_mkv,
        &options.media,
    )
    .await?;
    let telegram_transcoded = mux::telegram(
        &staged_mkv,
        &staged_mp4,
        &reference_media,
        timeline_end,
        options,
    )
    .await?;

    for part in [&staged_mkv, &staged_mp4] {
        fs::OpenOptions::new()
            .write(true)
            .open(part)
            .await?
            .sync_all()
            .await?;
    }
    fs::rename(staged_mkv, &final_mkv).await?;
    fs::rename(staged_mp4, &telegram_mp4).await?;
    Ok(AssemblyOutput {
        final_mkv,
        telegram_mp4,
        telegram_transcoded,
    })
}

async fn protect_source(path: &Path, destinations: &[&Path]) -> io::Result<()> {
    let source = fs::canonicalize(path).await?;
    for destination in destinations {
        match fs::canonicalize(destination).await {
            Ok(path) if path == source => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    format!("output would replace input media {}", source.display()),
                ));
            }
            Ok(_) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
    }
    Ok(())
}

struct Span<'a> {
    start: u64,
    end: u64,
    kind: &'a EdlSegmentKind,
}

impl Span<'_> {
    fn duration(&self) -> u64 {
        self.end - self.start
    }
    fn is_gap(&self) -> bool {
        matches!(self.kind, EdlSegmentKind::Gap)
    }
}

fn spans(edl: &Edl, timeline_end: u64) -> Vec<Span<'_>> {
    let mut spans = Vec::new();
    let mut cursor = 0;
    for segment in &edl.segments {
        if matches!(segment.kind, EdlSegmentKind::Gap) {
            continue;
        }
        if cursor < segment.dst_start_ms {
            spans.push(Span {
                start: cursor,
                end: segment.dst_start_ms,
                kind: &EdlSegmentKind::Gap,
            });
        }
        spans.push(Span {
            start: segment.dst_start_ms,
            end: segment.dst_end_ms,
            kind: &segment.kind,
        });
        cursor = segment.dst_end_ms;
    }
    if cursor < timeline_end {
        spans.push(Span {
            start: cursor,
            end: timeline_end,
            kind: &EdlSegmentKind::Gap,
        });
    }
    spans
}

fn half_fade(left: &Span<'_>, right: &Span<'_>) -> u64 {
    let desired = if left.is_gap() || right.is_gap() {
        25
    } else {
        20
    };
    // Keep the two transitions surrounding a very short span disjoint.
    desired.min(left.duration() / 2).min(right.duration() / 2)
}

struct Clip<'a> {
    path: &'a Path,
    stream: u32,
    start_ms: f64,
    pace: f64,
    frames: u64,
}

async fn extract(
    clip: &Clip<'_>,
    output: &Path,
    options: &CalibrationOptions,
) -> Result<(), CalibrationError> {
    if !clip.start_ms.is_finite() || !(0.1..=100.0).contains(&clip.pace) {
        return Err(CalibrationError::InvalidDrift);
    }
    let start = clip.start_ms / 1000.0;
    let duration = clip.frames as f64 / 48_000.0;
    let tempo = tempo_filters(clip.pace);
    // Extra decoded audio lets atempo flush its final analysis window. Trim
    // or pad the normalized output to exactly the required sample count.
    let end = start + (duration + if tempo.is_empty() { 0.0 } else { 0.08 }) * clip.pace;
    let filter = format!(
        "atrim=start={start:.6}:end={end:.6},asetpts=PTS-({start:.6})/TB,\
        aresample=48000:async=1:first_pts=0,aformat=sample_fmts=flt:channel_layouts=stereo{tempo},\
        atrim=end_sample={},loudnorm=I=-16:TP=-2:LRA=11,aresample=48000,\
        apad=whole_len={},atrim=end_sample={}",
        clip.frames, clip.frames, clip.frames
    );
    let mut command = ffmpeg(options);
    command.arg("-copyts");
    if start > 1.0 {
        command
            .args(["-noaccurate_seek", "-seek_timestamp", "1", "-ss"])
            .arg(format!("{:.6}", start - 1.0));
    }
    command
        .arg("-i")
        .arg(clip.path)
        .arg("-map")
        .arg(format!("0:{}", clip.stream))
        .arg("-af")
        .arg(filter)
        .args([
            "-ar",
            "48000",
            "-ac",
            "2",
            "-c:a",
            "pcm_f32le",
            "-f",
            "f32le",
        ])
        .arg(output);
    media::run(command, options).await?;
    if fs::metadata(output).await?.len() != clip.frames * FRAME_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!(
                "could not extract audio from {} at {:.0} ms",
                clip.path.display(),
                clip.start_ms
            ),
        )
        .into());
    }
    Ok(())
}

fn tempo_filters(mut pace: f64) -> String {
    let mut filters = String::new();
    while !(0.5..=2.0).contains(&pace) {
        let factor = if pace < 0.5 { 0.5 } else { 2.0 };
        filters.push_str(&format!(",atempo={factor}"));
        pace /= factor;
    }
    if (pace - 1.0).abs() > 1e-9 {
        filters.push_str(&format!(",atempo={pace:.9}"));
    }
    filters
}

fn join_piece(
    output: &mut impl Write,
    input: &mut impl Read,
    tail: &mut Vec<u8>,
    frames: u64,
    head_frames: u64,
    tail_frames: u64,
) -> io::Result<()> {
    let mut head = vec![0; (head_frames * FRAME_BYTES) as usize];
    input.read_exact(&mut head)?;
    for (index, (previous, next)) in tail
        .chunks_exact(8)
        .zip(head.chunks_exact_mut(8))
        .enumerate()
    {
        let phase = (index as f32 + 0.5) / head_frames as f32;
        let gain = 0.5 - 0.5 * (std::f32::consts::PI * phase).cos();
        for (previous, next) in previous.chunks_exact(4).zip(next.chunks_exact_mut(4)) {
            let a = f32::from_le_bytes(previous.try_into().unwrap());
            let b = f32::from_le_bytes((&*next).try_into().unwrap());
            next.copy_from_slice(&(a * (1.0 - gain) + b * gain).to_le_bytes());
        }
    }
    output.write_all(&head)?;
    let middle = (frames - head_frames - tail_frames) * FRAME_BYTES;
    if io::copy(&mut input.take(middle), output)? != middle {
        return Err(io::Error::new(
            io::ErrorKind::UnexpectedEof,
            "truncated normalized span",
        ));
    }
    tail.resize((tail_frames * FRAME_BYTES) as usize, 0);
    input.read_exact(tail)
}

fn ffmpeg(options: &CalibrationOptions) -> Command {
    let mut command = Command::new(&options.ffmpeg);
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
