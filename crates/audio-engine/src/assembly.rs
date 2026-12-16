//! Assemble a timeline-length Russian mix and publish playback containers.

mod layered;
mod mux;
#[cfg(test)]
mod tests;
mod voice_mix;

use std::{
    collections::BTreeMap,
    fs::{File, OpenOptions},
    hash::{DefaultHasher, Hash, Hasher},
    io::{self, BufWriter, Write},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use core_types::{
    AudioOffsetReport, DEFAULT_DUCKING_DB, Edl, EdlSegment, EdlSegmentKind, Manifest,
};
use serde::Deserialize;
use tokio::{fs, process::Command, sync::Semaphore, task::JoinSet};

use crate::{CalibrationError, CalibrationOptions, DonorStreams, media, safe_cut};

pub const FINAL_MKV_FILE: &str = "final.mkv";
pub const TELEGRAM_MP4_FILE: &str = "telegram.mp4";
const PREVIEW_SLICE_PREFIX: &str = "preview_slice_";
const FRAMES_PER_MS: u64 = 48;
const FRAME_BYTES: u64 = 8;
const TARGET_LUFS: f64 = -16.0;
const MAX_GAIN_DB: f64 = 18.0;
const AUTO_ISOLATE_TEMPO: f64 = 1.04;
const TEMPO_CACHE_DIR: &str = ".tempo-cache";
const TEMPO_EPSILON: f64 = 1e-4;
const PREVIEW_MICRO_TEMPO_LIMIT: f64 = 0.04;

#[derive(Debug, Clone)]
pub struct AssemblyOptions {
    pub media: CalibrationOptions,
    pub generate_telegram_mp4: bool,
}

impl Default for AssemblyOptions {
    fn default() -> Self {
        Self {
            media: CalibrationOptions {
                watchdog: Duration::from_secs(600),
                ..CalibrationOptions::default()
            },
            generate_telegram_mp4: crate::runtime_settings().generate_telegram_mp4,
        }
    }
}

#[derive(Debug)]
pub struct AssemblyOutput {
    pub final_mkv: PathBuf,
    pub telegram_mp4: Option<PathBuf>,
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
    let (offset, slope) = parse_calibration(calibration)?;

    let reference_media = media::probe(reference, &options.media).await?;
    let japanese = reference_media.reference(reference, options.media.reference_japanese_stream)?;
    let reference_gain_db =
        gain_for_target(media::integrated_lufs(reference, japanese, &options.media).await?);
    let timeline_end = if edl.duration_ms() > 0 {
        edl.duration_ms()
    } else {
        reference_media
            .duration_ms
            .map_or(0, |ms| ms.ceil() as u64)
    };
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
    let telegram_mp4_path = output_dir.join(TELEGRAM_MP4_FILE);
    let destinations = [final_mkv.as_path(), telegram_mp4_path.as_path()];
    protect_source(reference, &destinations).await?;
    let work = tempfile::Builder::new()
        .prefix(".audio-")
        .tempdir_in(output_dir)?;
    let pcm_path = work.path().join("joined.f32le");
    render_pcm(
        edl,
        0,
        timeline_end,
        reference,
        &reference_media,
        japanese,
        reference_gain_db,
        offset,
        slope,
        &destinations,
        output_dir,
        work.path(),
        &pcm_path,
        &options.media,
        true,
    )
    .await?;

    let staged_mkv = work.path().join("final.mkv.part");
    mux::archival(
        reference,
        &reference_media,
        &pcm_path,
        &staged_mkv,
        &options.media,
    )
    .await?;
    fs::OpenOptions::new()
        .write(true)
        .open(&staged_mkv)
        .await?
        .sync_all()
        .await?;

    let (telegram_mp4, telegram_transcoded) = if options.generate_telegram_mp4 {
        let staged_mp4 = work.path().join("telegram.mp4.part");
        let transcoded = mux::telegram(
            &staged_mkv,
            &staged_mp4,
            &reference_media,
            timeline_end,
            options,
        )
        .await?;
        fs::OpenOptions::new()
            .write(true)
            .open(&staged_mp4)
            .await?
            .sync_all()
            .await?;
        fs::rename(staged_mkv, &final_mkv).await?;
        fs::rename(staged_mp4, &telegram_mp4_path).await?;
        (Some(telegram_mp4_path), transcoded)
    } else {
        fs::rename(staged_mkv, &final_mkv).await?;
        (None, false)
    };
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

/// Renders a versioned audio preview snippet centered around
/// `center_ms` using optional EDL segment overrides for rapid auditioning.
pub async fn render_edl_preview_slice(
    job_dir: &Path,
    center_ms: u64,
    window_ms: u64,
    segments_override: Option<Vec<EdlSegment>>,
) -> Result<PathBuf, CalibrationError> {
    render_edl_preview_slice_with_options(
        job_dir,
        center_ms,
        window_ms,
        segments_override,
        &CalibrationOptions::default(),
    )
    .await
}

/// Renders a versioned preview snippet using explicit media tool configuration.
pub async fn render_edl_preview_slice_with_options(
    job_dir: &Path,
    center_ms: u64,
    window_ms: u64,
    segments_override: Option<Vec<EdlSegment>>,
    base_options: &CalibrationOptions,
) -> Result<PathBuf, CalibrationError> {
    Ok(render_edl_preview_slice_details(
        job_dir,
        center_ms,
        window_ms,
        segments_override,
        base_options,
    )
    .await?
    .path)
}

pub struct PreviewSlice {
    pub path: PathBuf,
    pub offset_ms: u64,
    pub duration_ms: u64,
    pub total_duration_ms: u64,
}

pub async fn render_edl_preview_slice_details(
    job_dir: &Path,
    center_ms: u64,
    window_ms: u64,
    segments_override: Option<Vec<EdlSegment>>,
    base_options: &CalibrationOptions,
) -> Result<PreviewSlice, CalibrationError> {
    let manifest: Option<Manifest> = read_optional_json(&job_dir.join("manifest.json")).await?;
    let ingest: Option<IngestHints> = read_optional_json(&job_dir.join("ingest_qa.json")).await?;
    let calibration: Option<AudioOffsetReport> =
        read_optional_json(&job_dir.join(crate::OFFSET_QA_FILE)).await?;

    let mut edl = match segments_override {
        Some(segments) => Edl { segments },
        None => {
            let safe = job_dir.join(crate::safe_cut::SAFE_CUT_EDL_FILE);
            if let Some(found) = read_optional_json(&safe).await? {
                found
            } else {
                let fallback_edl = manifest
                    .as_ref()
                    .and_then(|item| item.artifacts.get("edl"))
                    .map(|path| core_types::resolve_job_file(job_dir, path))
                    .unwrap_or_else(|| job_dir.join("edl.json"));
                read_optional_json(&fallback_edl)
                    .await?
                    .ok_or(CalibrationError::InvalidEdl)?
            }
        }
    };
    edl.resolve_donors(job_dir);
    safe_cut::validate(&edl)?;
    let (offset, slope) = parse_calibration(calibration.as_ref())?;

    let reference = manifest
        .as_ref()
        .and_then(|item| item.source_paths.get("one_pace"))
        .map(|path| core_types::resolve_job_file(job_dir, path))
        .filter(|path| path.is_file())
        .or_else(|| {
            let mkv = job_dir.join(FINAL_MKV_FILE);
            mkv.is_file().then_some(mkv)
        })
        .ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::NotFound,
                "reference media is unavailable for slice preview",
            )
        })?;

    let mut media_opts = base_options.clone();
    let meta_stream = |key: &str| -> Option<u32> {
        manifest
            .as_ref()?
            .metadata
            .get(key)?
            .as_u64()
            .and_then(|v| u32::try_from(v).ok())
    };
    if media_opts.reference_japanese_stream.is_none() {
        media_opts.reference_japanese_stream =
            meta_stream("reference_audio_stream").or_else(|| {
                ingest
                    .as_ref()
                    .and_then(|item| item.audio.as_ref()?.reference_japanese_stream)
            });
    }
    let donor_ru_override = meta_stream("donor_ru_stream").or_else(|| {
        ingest
            .as_ref()
            .and_then(|item| item.audio.as_ref()?.donor_russian_stream)
    });
    for segment in &edl.segments {
        if let EdlSegmentKind::Match { donor_file, .. } = &segment.kind {
            media_opts
                .donor_streams
                .entry(donor_file.clone())
                .or_insert(DonorStreams {
                    russian: donor_ru_override,
                    japanese: ingest
                        .as_ref()
                        .and_then(|item| item.audio.as_ref()?.donor_japanese_stream),
                });
        }
    }

    let reference_media = media::probe(&reference, &media_opts).await?;
    let japanese = reference_media.reference(&reference, media_opts.reference_japanese_stream)?;
    let timeline_end = if edl.duration_ms() > 0 {
        edl.duration_ms()
    } else {
        reference_media
            .duration_ms
            .map_or(0, |ms| ms.ceil() as u64)
    };
    if timeline_end == 0 {
        return Err(CalibrationError::InvalidEdl);
    }

    let requested_window = if window_ms == 0 { 8_000 } else { window_ms };
    let effective_window = requested_window.max(250).min(timeline_end);
    let half = effective_window / 2;
    let slice_start = center_ms
        .saturating_sub(half)
        .min(timeline_end.saturating_sub(effective_window));
    let slice_end = (slice_start + effective_window).min(timeline_end);

    let slice_duration = slice_end - slice_start;
    if slice_duration == 0 {
        return Err(CalibrationError::InvalidEdl);
    }

    fs::create_dir_all(job_dir).await?;
    let older = preview_slices(job_dir).unwrap_or_default();
    let version = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let work = tempfile::Builder::new()
        .prefix(&format!("{PREVIEW_SLICE_PREFIX}{version}_"))
        .tempdir_in(job_dir)?;
    let out_path = work.path().with_extension("m4a");
    let destinations = [out_path.as_path()];
    protect_source(&reference, &destinations).await?;
    let pcm_path = work.path().join("slice.f32le");
    render_pcm(
        &edl,
        slice_start,
        slice_duration,
        &reference,
        &reference_media,
        japanese,
        0.0,
        offset,
        slope,
        &destinations,
        job_dir,
        work.path(),
        &pcm_path,
        &media_opts,
        false,
    )
    .await?;

    let part_path = work.path().join("preview.m4a");
    let mut cmd = ffmpeg(&media_opts);
    cmd.args(["-f", "f32le", "-ar", "48000", "-ac", "2", "-i"])
        .arg(&pcm_path)
        .args([
            "-c:a",
            "aac",
            "-b:a",
            "192k",
            "-movflags",
            "+faststart",
            "-f",
            "mp4",
        ])
        .arg(&part_path);
    media::run(cmd, &media_opts).await?;
    fs::rename(&part_path, &out_path).await?;
    for path in older {
        // A player may still have an older preview open on Windows.
        let _ = fs::remove_file(path).await;
    }
    Ok(PreviewSlice {
        path: out_path,
        offset_ms: slice_start,
        duration_ms: slice_duration,
        total_duration_ms: timeline_end,
    })
}

fn preview_slices(job_dir: &Path) -> io::Result<Vec<PathBuf>> {
    Ok(std::fs::read_dir(job_dir)?
        .filter_map(Result::ok)
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
        .filter(|entry| {
            let filename = entry.file_name();
            let name = filename.to_string_lossy();
            name == "preview_slice.m4a"
                || name.starts_with(PREVIEW_SLICE_PREFIX) && name.ends_with(".m4a")
        })
        .map(|entry| entry.path())
        .collect())
}

pub fn latest_preview_slice(job_dir: &Path) -> io::Result<PathBuf> {
    preview_slices(job_dir)?
        .into_iter()
        .max_by_key(|path| {
            (
                path.metadata().and_then(|meta| meta.modified()).ok(),
                path.clone(),
            )
        })
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "No preview has been rendered"))
}

#[derive(Deserialize)]
pub(super) struct IngestHints {
    pub(super) audio: Option<IngestAudioHints>,
}

#[derive(Deserialize)]
pub(super) struct IngestAudioHints {
    reference_japanese_stream: Option<u32>,
    donor_japanese_stream: Option<u32>,
    pub(super) donor_russian_stream: Option<u32>,
}

pub(super) async fn read_optional_json<T: serde::de::DeserializeOwned>(
    path: &Path,
) -> Result<Option<T>, CalibrationError> {
    match fs::read(path).await {
        Ok(bytes) => Ok(Some(serde_json::from_slice(&bytes)?)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.into()),
    }
}

pub(super) fn parse_calibration(
    calibration: Option<&AudioOffsetReport>,
) -> Result<(f64, f64), CalibrationError> {
    match calibration {
        Some(report)
            if report.global_offset_ms.is_finite()
                && (0.5..=100.0).contains(&report.tempo_factor) =>
        {
            Ok((report.global_offset_ms, report.tempo_factor - 1.0))
        }
        Some(_) => Err(CalibrationError::InvalidDrift),
        None => Ok((0.0, 0.0)),
    }
}

type DonorTracks<'a> = BTreeMap<&'a PathBuf, (f64, u32, f64, bool)>;

#[allow(clippy::too_many_arguments)]
async fn donor_clip<'a>(
    donor_file: &'a PathBuf,
    src_start_ms: u64,
    src_end_ms: u64,
    manual_offset_ms: Option<i64>,
    dst_start_ms: u64,
    dst_end_ms: u64,
    render_start_ms: f64,
    tempo_factor: f64,
    frames: u64,
    offset: f64,
    slope: f64,
    destinations: &[&Path],
    options: &CalibrationOptions,
    measure_loudness: bool,
    donors: &mut DonorTracks<'a>,
) -> Result<(Clip<'a>, bool), CalibrationError> {
    let (origin, russian, gain_db, single_track) = match donors.get(donor_file) {
        Some(track) => *track,
        None => {
            protect_source(donor_file, destinations).await?;
            let media = media::probe(donor_file, options).await?;
            let explicit = options
                .donor_streams
                .get(donor_file)
                .copied()
                .unwrap_or_default();
            let (_, russian) = media.donor(donor_file, explicit)?;
            let gain_db = if measure_loudness {
                gain_for_target(media::integrated_lufs(donor_file, russian, options).await?)
            } else {
                0.0
            };
            let track = (
                media.origin_ms,
                russian,
                gain_db,
                media.has_single_audio_track(),
            );
            donors.insert(donor_file, track);
            track
        }
    };
    let natural_pace = (src_end_ms - src_start_ms) as f64 / (dst_end_ms - dst_start_ms) as f64;
    let pace = if (tempo_factor - 1.0).abs() > 1e-9 {
        tempo_factor
    } else {
        natural_pace
    } + slope;
    let start_ms = (origin
        + src_start_ms as f64
        + manual_offset_ms.unwrap_or(0) as f64
        + offset
        + slope * dst_start_ms as f64
        + (render_start_ms - dst_start_ms as f64) * pace)
        .max(0.0);
    Ok((
        Clip {
            path: donor_file,
            stream: russian,
            start_ms,
            pace,
            frames,
            gain_db,
            preview_micro_tempo: !measure_loudness
                && (pace - 1.0).abs() <= PREVIEW_MICRO_TEMPO_LIMIT,
        },
        single_track,
    ))
}

#[allow(clippy::too_many_arguments)]
async fn render_pcm(
    edl: &Edl,
    start_ms: u64,
    duration_ms: u64,
    reference: &Path,
    reference_media: &media::Media,
    japanese: u32,
    reference_gain_db: f64,
    offset: f64,
    slope: f64,
    destinations: &[&Path],
    job_dir: &Path,
    work_dir: &Path,
    pcm_path: &Path,
    options: &CalibrationOptions,
    measure_loudness: bool,
) -> Result<(), CalibrationError> {
    let end_ms = start_ms
        .checked_add(duration_ms)
        .ok_or(CalibrationError::InvalidEdl)?;
    if end_ms
        .max(edl.duration_ms())
        .checked_mul(FRAMES_PER_MS * FRAME_BYTES)
        .is_none()
    {
        return Err(CalibrationError::InvalidEdl);
    }
    if edl.segments.iter().any(|segment| {
        segment.track != 0
            || segment.fade_in_ms != 0
            || segment.fade_out_ms != 0
            || segment.l_cut_tail_ms != 0
    }) {
        return layered::render(
            edl,
            start_ms,
            duration_ms,
            reference,
            reference_media,
            japanese,
            reference_gain_db,
            offset,
            slope,
            destinations,
            job_dir,
            work_dir,
            pcm_path,
            options,
            measure_loudness,
        )
        .await;
    }
    let full = spans(edl, end_ms);
    let sliced = slice_spans(&full, start_ms, end_ms);
    render_pcm_for_spans(
        &sliced,
        duration_ms,
        reference,
        reference_media,
        japanese,
        reference_gain_db,
        offset,
        slope,
        destinations,
        job_dir,
        work_dir,
        pcm_path,
        options,
        measure_loudness,
    )
    .await
}

#[derive(Clone)]
struct OwnedClip {
    path: PathBuf,
    stream: u32,
    start_ms: f64,
    pace: f64,
    frames: u64,
    gain_db: f64,
    preview_micro_tempo: bool,
}

impl OwnedClip {
    fn from_clip(clip: &Clip<'_>) -> Self {
        Self {
            path: clip.path.to_owned(),
            stream: clip.stream,
            start_ms: clip.start_ms,
            pace: clip.pace,
            frames: clip.frames,
            gain_db: clip.gain_db,
            preview_micro_tempo: clip.preview_micro_tempo,
        }
    }

    fn as_clip(&self) -> Clip<'_> {
        Clip {
            path: &self.path,
            stream: self.stream,
            start_ms: self.start_ms,
            pace: self.pace,
            frames: self.frames,
            gain_db: self.gain_db,
            preview_micro_tempo: self.preview_micro_tempo,
        }
    }
}

struct PieceTask {
    index: usize,
    left: u64,
    right: u64,
    frames: u64,
    bed: OwnedClip,
    clip: OwnedClip,
    separate: bool,
    ducking_db: f32,
    lead_ms: u64,
    piece_dir: PathBuf,
}

#[allow(clippy::too_many_arguments)]
async fn render_pcm_for_spans(
    spans: &[Span<'_>],
    expected_duration_ms: u64,
    reference: &Path,
    reference_media: &media::Media,
    japanese: u32,
    reference_gain_db: f64,
    offset: f64,
    slope: f64,
    destinations: &[&Path],
    job_dir: &Path,
    work_dir: &Path,
    pcm_path: &Path,
    options: &CalibrationOptions,
    measure_loudness: bool,
) -> Result<(), CalibrationError> {
    let mut donors = BTreeMap::new();
    let mut left = 0;
    let mut tasks = Vec::with_capacity(spans.len());

    for (index, span) in spans.iter().enumerate() {
        let right = spans.get(index + 1).map_or(0, |next| half_fade(span, next));
        let start = span.start - left;
        let frames = (span.duration() + left + right) * FRAMES_PER_MS;
        let gap_trim_db = if span.is_gap() {
            f64::from(span.ducking_db - DEFAULT_DUCKING_DB)
        } else {
            0.0
        };
        let bed = OwnedClip {
            path: reference.to_owned(),
            stream: japanese,
            start_ms: (reference_media.origin_ms + start as f64).max(0.0),
            pace: 1.0,
            frames,
            gain_db: (reference_gain_db + gap_trim_db).clamp(-MAX_GAIN_DB, MAX_GAIN_DB),
            preview_micro_tempo: false,
        };
        let mut clip = bed.clone();
        let mut separate = false;
        let mut lead_ms = 0;
        if let EdlSegmentKind::Match {
            donor_file,
            src_start_ms,
            src_end_ms,
            manual_offset_ms,
            ..
        } = span.kind
        {
            let (donor, single_track) = donor_clip(
                donor_file,
                *src_start_ms,
                *src_end_ms,
                *manual_offset_ms,
                span.orig_start,
                span.orig_end,
                start as f64,
                span.tempo_factor,
                frames,
                offset,
                slope,
                destinations,
                options,
                measure_loudness,
                &mut donors,
            )
            .await?;
            clip = OwnedClip::from_clip(&donor);
            if span.isolate_vocals || (single_track && span.tempo_factor > AUTO_ISOLATE_TEMPO) {
                separate = true;
                // Warm the ducking envelope when a preview starts mid-clip.
                lead_ms = span.source_offset_ms.saturating_sub(left).min(880);
            }
        }
        tasks.push(PieceTask {
            index,
            left,
            right,
            frames,
            bed,
            clip,
            separate,
            ducking_db: span.ducking_db,
            lead_ms,
            piece_dir: work_dir.join(format!("span-work-{index}")),
        });
        left = right;
    }

    let workers = Arc::new(Semaphore::new(crate::effective_render_threads()));
    let separation_available = Arc::new(AtomicBool::new(true));
    let mut rendered: Vec<Option<(Vec<f32>, u64, u64, u64)>> = vec![None; tasks.len()];
    let mut set = JoinSet::new();

    for task in tasks {
        let workers = Arc::clone(&workers);
        let separation_available = Arc::clone(&separation_available);
        let job_dir = job_dir.to_owned();
        let options = options.clone();
        set.spawn(async move {
            let _permit = workers
                .acquire_owned()
                .await
                .map_err(|_| io::Error::other("render worker pool closed"))?;
            let samples = if task.separate && separation_available.load(Ordering::Relaxed) {
                fs::create_dir_all(&task.piece_dir).await?;
                match voice_mix::render_pcm(
                    &task.clip.as_clip(),
                    &task.bed.as_clip(),
                    task.ducking_db,
                    task.lead_ms,
                    0,
                    &job_dir,
                    &task.piece_dir,
                    &options,
                )
                .await
                {
                    Ok(pcm) => Some(pcm),
                    Err(error) => {
                        tracing::warn!(%error, donor = %task.clip.path.display(), "Using donor audio because vocal separation is unavailable");
                        separation_available.store(false, Ordering::Relaxed);
                        None
                    }
                }
            } else {
                None
            };
            let samples = match samples {
                Some(pcm) => pcm,
                None => extract_pcm(&task.clip.as_clip(), Some(&job_dir), &options).await?,
            };
            Ok::<_, CalibrationError>((
                task.index,
                samples,
                task.frames,
                task.left,
                task.right,
            ))
        });
    }

    while let Some(result) = set.join_next().await {
        let (index, samples, frames, left, right) = result.map_err(io::Error::other)??;
        rendered[index] = Some((samples, frames, left, right));
    }
    let span_is_short_gap: Vec<bool> = spans
        .iter()
        .map(|span| span.is_gap() && span.duration() > 0 && span.duration() <= 2_500)
        .collect();
    for (idx, &short_gap) in span_is_short_gap.iter().enumerate() {
        if !short_gap {
            continue;
        }
        let Some((gap_samples, _, left_f, right_f)) = &rendered[idx] else {
            continue;
        };
        let head_skip = (*left_f as usize) * 2 * FRAMES_PER_MS as usize;
        let tail_skip = (*right_f as usize) * 2 * FRAMES_PER_MS as usize;
        let body = gap_samples
            .get(head_skip..gap_samples.len().saturating_sub(tail_skip))
            .unwrap_or(gap_samples);
        let gap_rms = slice_rms_f32(body);
        let win = 500 * 2 * FRAMES_PER_MS as usize;
        let mut neighbor_rms: Option<f32> = None;
        if idx > 0
            && !spans[idx - 1].is_gap()
            && let Some((prev_samples, _, _, _)) = &rendered[idx - 1]
        {
            let start = prev_samples.len().saturating_sub(win);
            let r = slice_rms_f32(&prev_samples[start..]);
            neighbor_rms = Some(neighbor_rms.map_or(r, |b| b.max(r)));
        }
        if idx + 1 < spans.len()
            && !spans[idx + 1].is_gap()
            && let Some((next_samples, _, _, _)) = &rendered[idx + 1]
        {
            let end = win.min(next_samples.len());
            let r = slice_rms_f32(&next_samples[..end]);
            neighbor_rms = Some(neighbor_rms.map_or(r, |b| b.max(r)));
        }
        if let Some(match_rms) = neighbor_rms {
            let floor = match_rms.max(0.020);
            if gap_rms > floor * 1.5 {
                let cap = (floor * 1.4 / gap_rms).clamp(0.12, 1.0);
                if let Some((samples, _, _, _)) = &mut rendered[idx] {
                    for s in samples {
                        *s *= cap;
                    }
                }
            }
        }
    }

    let pcm_path_owned = pcm_path.to_owned();
    let pool = crate::render_thread_pool()?;
    let (tx, rx) = tokio::sync::oneshot::channel();
    pool.spawn(move || {
        let res = (|| -> io::Result<()> {
            let mut joined = BufWriter::new(File::create(&pcm_path_owned)?);
            let mut tail = Vec::new();
            for item in rendered.into_iter().flatten() {
                let (samples, frames, left, right) = item;
                let head_frames = left * 2 * FRAMES_PER_MS;
                let tail_frames = right * 2 * FRAMES_PER_MS;
                join_piece_samples(
                    &mut joined,
                    &samples,
                    &mut tail,
                    frames,
                    head_frames,
                    tail_frames,
                )?;
            }
            joined.flush()?;
            Ok(())
        })();
        let _ = tx.send(res);
    });
    rx.await.map_err(|_| io::Error::other("audio join worker cancelled"))??;

    if fs::metadata(pcm_path).await?.len() != expected_duration_ms * FRAMES_PER_MS * FRAME_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "assembled audio length does not match the EDL timeline",
        )
        .into());
    }
    Ok(())
}

struct Span<'a> {
    start: u64,
    end: u64,
    kind: &'a EdlSegmentKind,
    tempo_factor: f64,
    isolate_vocals: bool,
    ducking_db: f32,
    orig_start: u64,
    orig_end: u64,
    source_offset_ms: u64,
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
            if cursor < segment.dst_start_ms {
                spans.push(Span {
                    start: cursor,
                    end: segment.dst_start_ms,
                    kind: &EdlSegmentKind::Gap,
                    tempo_factor: 1.0,
                    isolate_vocals: false,
                    ducking_db: DEFAULT_DUCKING_DB,
                    orig_start: cursor,
                    orig_end: segment.dst_start_ms,
                    source_offset_ms: 0,
                });
                cursor = segment.dst_start_ms;
            }
            if cursor < segment.dst_end_ms {
                spans.push(Span {
                    start: cursor,
                    end: segment.dst_end_ms,
                    kind: &segment.kind,
                    tempo_factor: 1.0,
                    isolate_vocals: false,
                    ducking_db: segment.ducking_db,
                    orig_start: cursor,
                    orig_end: segment.dst_end_ms,
                    source_offset_ms: 0,
                });
                cursor = segment.dst_end_ms;
            }
            continue;
        }
        if cursor < segment.dst_start_ms {
            spans.push(Span {
                start: cursor,
                end: segment.dst_start_ms,
                kind: &EdlSegmentKind::Gap,
                tempo_factor: 1.0,
                isolate_vocals: false,
                ducking_db: DEFAULT_DUCKING_DB,
                orig_start: cursor,
                orig_end: segment.dst_start_ms,
                source_offset_ms: 0,
            });
        }
        spans.push(Span {
            start: segment.dst_start_ms,
            end: segment.dst_end_ms,
            kind: &segment.kind,
            tempo_factor: segment.clamped_tempo_factor(),
            isolate_vocals: segment.isolate_vocals,
            ducking_db: segment.ducking_db,
            orig_start: segment.dst_start_ms,
            orig_end: segment.dst_end_ms,
            source_offset_ms: 0,
        });
        cursor = segment.dst_end_ms;
    }
    if cursor < timeline_end {
        spans.push(Span {
            start: cursor,
            end: timeline_end,
            kind: &EdlSegmentKind::Gap,
            tempo_factor: 1.0,
            isolate_vocals: false,
            ducking_db: DEFAULT_DUCKING_DB,
            orig_start: cursor,
            orig_end: timeline_end,
            source_offset_ms: 0,
        });
    }
    spans
}

fn slice_spans<'a>(full: &[Span<'a>], slice_start: u64, slice_end: u64) -> Vec<Span<'a>> {
    full.iter()
        .filter_map(|span| {
            let start = span.start.max(slice_start);
            let end = span.end.min(slice_end);
            (start < end).then_some(Span {
                start,
                end,
                kind: span.kind,
                tempo_factor: span.tempo_factor,
                isolate_vocals: span.isolate_vocals,
                ducking_db: span.ducking_db,
                orig_start: span.orig_start,
                orig_end: span.orig_end,
                source_offset_ms: start - span.orig_start,
            })
        })
        .collect()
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

#[derive(Clone, Copy)]
struct Clip<'a> {
    path: &'a Path,
    stream: u32,
    start_ms: f64,
    pace: f64,
    frames: u64,
    gain_db: f64,
    preview_micro_tempo: bool,
}

fn slice_rms_f32(samples: &[f32]) -> f32 {
    if samples.is_empty() {
        return 0.0;
    }
    let sum: f64 = samples.iter().map(|&s| f64::from(s) * f64::from(s)).sum();
    (sum / samples.len() as f64).sqrt() as f32
}

fn gain_for_target(measured_lufs: Option<f64>) -> f64 {
    measured_lufs
        .map(|lufs| (TARGET_LUFS - lufs).clamp(-MAX_GAIN_DB, MAX_GAIN_DB))
        .unwrap_or(0.0)
}

#[inline]
fn soft_limit(sample: f32) -> f32 {
    const KNEE: f32 = 0.65;
    const CEILING: f32 = 0.708;
    let abs = sample.abs();
    if abs <= KNEE {
        sample
    } else {
        let over = (abs - KNEE) / (1.0 - KNEE).max(1e-4);
        sample.signum() * (KNEE + (CEILING - KNEE) * over.tanh()).min(CEILING)
    }
}

fn apply_gain_and_limit(samples: &mut [f32], gain_db: f64) {
    let linear_gain = 10.0_f32.powf(gain_db as f32 / 20.0);
    for sample in samples {
        *sample = soft_limit(*sample * linear_gain);
    }
}

fn tempo_cache_path(job_dir: &Path, clip: &Clip<'_>) -> Option<PathBuf> {
    let meta = std::fs::metadata(clip.path).ok()?;
    let canonical = std::fs::canonicalize(clip.path).ok()?;
    let mut hasher = DefaultHasher::new();
    (
        canonical,
        meta.len(),
        meta.modified().ok(),
        clip.stream,
        clip.start_ms.to_bits(),
        clip.frames,
        clip.pace.to_bits(),
    )
        .hash(&mut hasher);
    if clip.preview_micro_tempo {
        "preview-micro-tempo-atempo".hash(&mut hasher);
    }
    Some(
        job_dir
            .join(TEMPO_CACHE_DIR)
            .join(format!("{:016x}.f32le", hasher.finish())),
    )
}

async fn extract_pcm(
    clip: &Clip<'_>,
    job_dir: Option<&Path>,
    options: &CalibrationOptions,
) -> Result<Vec<f32>, CalibrationError> {
    if !clip.start_ms.is_finite() || !(0.1..=100.0).contains(&clip.pace) {
        return Err(CalibrationError::InvalidDrift);
    }
    let expected_samples = (clip.frames as usize) * 2;
    if (clip.pace - 1.0).abs() <= TEMPO_EPSILON {
        let file_origin_ms = media::probe(clip.path, options).await?.origin_ms;
        let full = media::decoded_stereo_pcm(clip.path, clip.stream, file_origin_ms, options).await?;
        let start_rel_ms = clip.start_ms - file_origin_ms;
        let start_frame = (start_rel_ms * 48.0).round() as i64;
        let src = full.samples();
        let total_frames = (src.len() / 2) as i64;
        let linear_gain = 10.0_f32.powf(clip.gain_db as f32 / 20.0);
        let mut out = vec![0.0_f32; expected_samples];
        for frame in 0..clip.frames as i64 {
            let src_idx = start_frame + frame;
            if src_idx >= 0 && src_idx < total_frames {
                let s = src_idx as usize * 2;
                let d = frame as usize * 2;
                out[d] = soft_limit(src[s] * linear_gain);
                out[d + 1] = soft_limit(src[s + 1] * linear_gain);
            }
        }
        return Ok(out);
    }

    let cache_file = job_dir.and_then(|dir| tempo_cache_path(dir, clip));
    if let Some(ref cached) = cache_file
        && let Ok(meta) = fs::metadata(cached).await
        && meta.len() == clip.frames * FRAME_BYTES
        && let Ok(bytes) = fs::read(cached).await
    {
        let mut samples = bytes_to_f32(&bytes);
        if samples.len() == expected_samples {
            apply_gain_and_limit(&mut samples, clip.gain_db);
            return Ok(samples);
        }
    }

    let start = clip.start_ms / 1000.0;
    let duration = clip.frames as f64 / 48_000.0;
    // On a short, trimmed stereo window near unity, Rubber Band can turn a
    // steady tone into phase modulation. Use WSOLA for those preview windows.
    let use_rubberband =
        !clip.preview_micro_tempo && media::supports_librubberband(&options.ffmpeg).await;
    let tempo = tempo_filters(clip.pace, use_rubberband);
    let end = start + (duration + 0.15) * clip.pace;
    let filter = format!(
        "atrim=start={start:.6}:end={end:.6},asetpts=PTS-({start:.6})/TB,\
        aresample=48000:async=1:first_pts=0,aformat=sample_fmts=flt:channel_layouts=stereo{tempo},\
        atrim=end_sample={},aresample=48000,apad=whole_len={},atrim=end_sample={}",
        clip.frames, clip.frames, clip.frames
    );
    let temp_dir = tempfile::tempdir()?;
    let raw_out = temp_dir.path().join("tempo.f32le");
    let mut command = audio_input(clip.path, clip.stream, start, options);
    command
        .arg("-af")
        .arg(filter)
        .args(["-ar", "48000", "-ac", "2", "-c:a", "pcm_f32le", "-f", "f32le"])
        .arg(&raw_out);
    media::run(command, options).await?;
    let bytes = fs::read(&raw_out).await?;
    if bytes.len() as u64 != clip.frames * FRAME_BYTES {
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
    if let Some(cached) = cache_file {
        if let Some(parent) = cached.parent() {
            let _ = fs::create_dir_all(parent).await;
            if let Ok(temp) = tempfile::NamedTempFile::new_in(parent) {
                let path = temp.into_temp_path();
                if std::fs::write(&path, &bytes).is_ok() {
                    let _ = path.persist(&cached);
                }
            }
        }
    }
    let mut samples = bytes_to_f32(&bytes);
    apply_gain_and_limit(&mut samples, clip.gain_db);
    Ok(samples)
}

fn bytes_to_f32(bytes: &[u8]) -> Vec<f32> {
    bytes
        .chunks_exact(4)
        .map(|chunk| {
            let s = f32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
            if s.is_finite() { s } else { 0.0 }
        })
        .collect()
}

fn audio_input(path: &Path, stream: u32, start: f64, options: &CalibrationOptions) -> Command {
    let mut command = ffmpeg(options);
    command.arg("-copyts");
    if start > 1.0 {
        command
            .args(["-noaccurate_seek", "-seek_timestamp", "1", "-ss"])
            .arg(format!("{:.6}", start - 1.0));
    }
    command
        .arg("-i")
        .arg(path)
        .arg("-map")
        .arg(format!("0:{stream}"));
    command
}

fn tempo_filters(mut pace: f64, use_rubberband: bool) -> String {
    if (pace - 1.0).abs() <= 1e-9 {
        return String::new();
    }
    if use_rubberband && (0.01..=100.0).contains(&pace) {
        return format!(",rubberband=tempo={pace:.9}:formant=preserved");
    }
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

fn join_piece_samples(
    output: &mut impl Write,
    samples: &[f32],
    tail: &mut Vec<f32>,
    frames: u64,
    head_frames: u64,
    tail_frames: u64,
) -> io::Result<()> {
    let head_len = (head_frames as usize) * 2;
    let middle_len = ((frames - head_frames - tail_frames) as usize) * 2;
    let tail_len = (tail_frames as usize) * 2;
    if samples.len() < head_len + middle_len + tail_len {
        return Err(io::Error::new(
            io::ErrorKind::UnexpectedEof,
            "truncated normalized span",
        ));
    }
    let head = &samples[..head_len];
    for frame_idx in 0..head_frames as usize {
        let phase = (frame_idx as f32 + 0.5) / head_frames as f32;
        let gain = 0.5 - 0.5 * (std::f32::consts::PI * phase).cos();
        for ch in 0..2 {
            let idx = frame_idx * 2 + ch;
            let blended = match tail.get(idx) {
                Some(&prev) => prev * (1.0 - gain) + head[idx] * gain,
                None => head[idx],
            };
            output.write_all(&blended.to_le_bytes())?;
        }
    }
    for &sample in &samples[head_len..head_len + middle_len] {
        output.write_all(&sample.to_le_bytes())?;
    }
    tail.clear();
    tail.extend_from_slice(&samples[head_len + middle_len..head_len + middle_len + tail_len]);
    Ok(())
}

#[cfg(test)]
fn join_piece(
    output: &mut impl Write,
    input: &mut impl std::io::Read,
    tail: &mut Vec<u8>,
    frames: u64,
    head_frames: u64,
    tail_frames: u64,
) -> io::Result<()> {
    let mut raw = Vec::new();
    input.read_to_end(&mut raw)?;
    let samples = bytes_to_f32(&raw);
    let mut f32_tail = bytes_to_f32(tail);
    join_piece_samples(output, &samples, &mut f32_tail, frames, head_frames, tail_frames)?;
    tail.clear();
    for s in f32_tail {
        tail.extend_from_slice(&s.to_le_bytes());
    }
    Ok(())
}

fn ffmpeg(options: &CalibrationOptions) -> Command {
    let mut command = media::tool_command(&options.ffmpeg);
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
