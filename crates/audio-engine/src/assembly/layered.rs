use std::{
    fs::File,
    io::{self, BufWriter, Write},
    ops::Range,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use core_types::{DEFAULT_DUCKING_DB, Edl, EdlSegment, EdlSegmentKind, EnvelopePoint};
use tokio::{sync::Semaphore, task::JoinSet};

use super::{
    AUTO_ISOLATE_TEMPO, CalibrationError, CalibrationOptions, Clip, DonorTracks,
    FRAMES_PER_MS, OwnedClip, donor_clip, extract_pcm, leveling, media, preload_donor_tracks,
    voice_mix,
};

struct Voice<'a> {
    segment: &'a EdlSegment,
    range: Range<u64>,
    fade_in: u64,
    fade_out: u64,
}

fn voices(edl: &Edl) -> Vec<Voice<'_>> {
    let mut segments: Vec<_> = edl
        .segments
        .iter()
        .filter(|segment| matches!(segment.kind, EdlSegmentKind::Match { .. }))
        .collect();
    segments.sort_by_key(|segment| (segment.dst_start_ms, segment.track));
    let mut voices: Vec<_> = segments
        .into_iter()
        .map(|segment| {
            let duration = segment.dst_end_ms - segment.dst_start_ms;
            let extended_end = segment.dst_end_ms.saturating_add(segment.l_cut_tail_ms);
            let extended_duration = duration.saturating_add(segment.l_cut_tail_ms);
            let fade_out_ms = if segment.fade_out_ms > 0 {
                segment.fade_out_ms.min(extended_duration)
            } else if segment.l_cut_tail_ms > 0 {
                segment.l_cut_tail_ms.min(200)
            } else {
                0
            };
            Voice {
                segment,
                range: segment.dst_start_ms * FRAMES_PER_MS..extended_end * FRAMES_PER_MS,
                fade_in: segment.fade_in_ms.min(duration) * FRAMES_PER_MS,
                fade_out: fade_out_ms * FRAMES_PER_MS,
            }
        })
        .collect();
    for index in 1..voices.len() {
        let (left, right) = voices.split_at_mut(index);
        let previous = &mut left[index - 1];
        let next = &mut right[0];
        if previous.range.end != next.range.start || previous.fade_out != 0 || next.fade_in != 0 {
            continue;
        }
        // Borrow a short handle on each side of a butt join while keeping explicit fades intact.
        let half = (20 * FRAMES_PER_MS)
            .min((previous.range.end - previous.range.start).saturating_sub(previous.fade_in) / 2)
            .min((next.range.end - next.range.start).saturating_sub(next.fade_out) / 2);
        previous.range.end += half;
        previous.fade_out = half * 2;
        next.range.start -= half;
        next.fade_in = half * 2;
    }
    for i in 0..voices.len() {
        for j in (i + 1)..voices.len() {
            let (left, right) = voices.split_at_mut(j);
            let a = &mut left[i];
            let b = &mut right[0];
            if b.range.start >= a.range.end {
                break;
            }
            if a.segment.track == b.segment.track {
                continue;
            }
            let overlap_frames = a.range.end.min(b.range.end).saturating_sub(b.range.start);
            let overlap_ms = overlap_frames / FRAMES_PER_MS;
            if overlap_ms == 0 {
                continue;
            }
            let (auto_out_ms, auto_in_ms) = crate::safe_cut::asymmetric_overlap_fades(overlap_ms);
            if a.fade_out == 0 {
                a.fade_out = (auto_out_ms * FRAMES_PER_MS).min(a.range.end - a.range.start);
            }
            if b.fade_in == 0 {
                b.fade_in = (auto_in_ms * FRAMES_PER_MS).min(b.range.end - b.range.start);
            }
        }
    }
    voices
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn render(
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
    dsp: super::RenderDsp,
) -> Result<(), CalibrationError> {
    let warm_start = start_ms.saturating_sub(880);
    let first = warm_start * FRAMES_PER_MS;
    let end = (start_ms + duration_ms) * FRAMES_PER_MS;
    let full_frames = edl.duration_ms().max(start_ms + duration_ms) * FRAMES_PER_MS;
    let envelope = core_types::normalize_jp_volume_envelope(&edl.jp_volume_envelope);

    let bed_fut = leveling::leveled_jp_bed(
        reference,
        reference_media.origin_ms,
        japanese,
        reference_gain_db,
        warm_start,
        end - first,
        full_frames,
        Some(job_dir),
        work_dir,
        options,
        dsp.leveling,
        dsp.two_pass,
    );

    let (bed_samples, layers) = tokio::try_join!(
        Box::pin(bed_fut),
        Box::pin(render_ru_layers(
            edl,
            first,
            end,
            offset,
            slope,
            destinations,
            job_dir,
            work_dir,
            options,
            measure_loudness,
            dsp,
        )),
    )?;
    let gaps: Vec<_> = edl
        .segments
        .iter()
        .filter(|segment| matches!(segment.kind, EdlSegmentKind::Gap))
        .map(|segment| {
            let mut gap_gain = 10.0_f32
                .powf((segment.ducking_db - DEFAULT_DUCKING_DB).clamp(-18.0, 18.0) / 20.0);
            let dur_ms = segment.dst_end_ms.saturating_sub(segment.dst_start_ms);
            if dur_ms > 0 && dur_ms <= 2_500 {
                let g_start = segment.dst_start_ms * FRAMES_PER_MS;
                let g_end = segment.dst_end_ms * FRAMES_PER_MS;
                let bed_start = g_start.saturating_sub(first) as usize * 2;
                let bed_end = g_end.saturating_sub(first) as usize * 2;
                let bed_rms = slice_rms_with_envelope(
                    bed_samples.get(bed_start..bed_end.min(bed_samples.len())).unwrap_or_default(),
                    g_start.max(first),
                    &envelope,
                );
                let neighbor_rms = neighbor_layer_rms(&layers, g_start, g_end);
                if let Some(match_rms) = neighbor_rms {
                    let floor = match_rms.max(0.020);
                    if bed_rms * gap_gain > floor * 1.5 {
                        let cap = (floor * 1.4 / (bed_rms * gap_gain)).clamp(0.12, 1.0);
                        gap_gain *= cap;
                    }
                }
            }
            (
                segment.dst_start_ms * FRAMES_PER_MS..segment.dst_end_ms * FRAMES_PER_MS,
                gap_gain,
            )
        })
        .collect();
    let output = pcm_path.to_owned();
    let pool = crate::render_thread_pool()?;
    let (tx, rx) = tokio::sync::oneshot::channel();
    pool.spawn(move || {
        let _ = tx.send(mix_layers(
            &bed_samples,
            &envelope,
            &output,
            layers,
            gaps,
            first..end,
            start_ms * FRAMES_PER_MS,
        ));
    });
    rx.await
        .map_err(|_| io::Error::other("layered mix worker cancelled"))??;
    Ok(())
}

#[allow(clippy::too_many_arguments)]
async fn render_ru_layers(
    edl: &Edl,
    first: u64,
    end: u64,
    offset: f64,
    slope: f64,
    destinations: &[&Path],
    job_dir: &Path,
    work_dir: &Path,
    options: &CalibrationOptions,
    measure_loudness: bool,
    dsp: super::RenderDsp,
) -> Result<Vec<Layer>, CalibrationError> {
    use tracing::Instrument;

    let voice_list = voices(edl);
        let unique_donors: Vec<PathBuf> = voice_list
            .iter()
            .filter_map(|voice| {
                let range = first.max(voice.range.start)..end.min(voice.range.end);
                if range.is_empty() {
                    return None;
                }
                match &voice.segment.kind {
                    EdlSegmentKind::Match { donor_file, .. } => Some(donor_file.clone()),
                    EdlSegmentKind::Gap => None,
                }
            })
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect();
        let preloaded =
            preload_donor_tracks(unique_donors, destinations, options, measure_loudness).await?;
        let mut tracks = DonorTracks::new();
        for voice in &voice_list {
            if let EdlSegmentKind::Match { donor_file, .. } = &voice.segment.kind
                && let Some(&info) = preloaded.get(donor_file)
            {
                tracks.insert(donor_file, info);
            }
        }

        struct VoiceTask {
            clip: OwnedClip,
            layer_work: PathBuf,
            range: Range<u64>,
            full_range: Range<u64>,
            fade_in: u64,
            fade_out: u64,
            isolated: bool,
            single_track: bool,
            track_num: u8,
            explicit_fade: bool,
            depth: f32,
            overlap_windows: Vec<Range<u64>>,
        }

        async fn render_single_ru_layer(
            task: VoiceTask,
            workers: Arc<Semaphore>,
            separation_available: Arc<AtomicBool>,
            job_dir: PathBuf,
            options: CalibrationOptions,
            dsp: super::RenderDsp,
        ) -> Result<Layer, CalibrationError> {
            let _permit = workers
                .acquire_owned()
                .await
                .map_err(|_| io::Error::other("layered render worker pool closed"))?;
            let want_cache = dsp.leveling != super::Leveling::Off;
            if want_cache && !task.isolated && task.overlap_windows.is_empty() {
                let key = leveling::clip_leveling_key(
                    &task.clip.path,
                    task.clip.stream,
                    task.clip.start_ms,
                    task.clip.frames,
                    task.clip.pace,
                    task.clip.gain_db,
                    false,
                    &[],
                    dsp.leveling,
                    dsp.two_pass,
                )
                .await?;
                if let Some(samples) = leveling::try_read_cached_leveled_clip(
                    key,
                    task.clip.frames,
                    &job_dir,
                    dsp.leveling,
                )
                .await
                {
                    let mix_jp_bed = !task.single_track;
                    let mix_jp_bed_fade = task.explicit_fade || task.track_num != 0;
                    return Ok(Layer {
                        samples,
                        range: task.range,
                        full_range: task.full_range,
                        fade_in: task.fade_in,
                        fade_out: task.fade_out,
                        mix_jp_bed,
                        mix_jp_bed_fade,
                        track_num: task.track_num,
                        depth: task.depth,
                    });
                }
            }

            let (mut samples, separated) = if task.isolated
                && separation_available.load(Ordering::Relaxed)
            {
                tokio::fs::create_dir_all(&task.layer_work).await?;
                match voice_mix::extract_separated_pcm(
                    &task.clip.as_clip(),
                    &job_dir,
                    &task.layer_work,
                    &options,
                    dsp.cached_stems_only,
                )
                .await
                {
                    Ok(pcm) => (pcm, true),
                    Err(error) => {
                        tracing::warn!(%error, donor = %task.clip.path.display(), "Using donor audio because vocal separation is unavailable");
                        if !dsp.cached_stems_only {
                            separation_available.store(false, Ordering::Relaxed);
                        }
                        (
                            extract_pcm(&task.clip.as_clip(), Some(&job_dir), &options).await?,
                            false,
                        )
                    }
                }
            } else {
                let mut base = extract_pcm(&task.clip.as_clip(), Some(&job_dir), &options).await?;
                if !task.overlap_windows.is_empty()
                    && separation_available.load(Ordering::Relaxed)
                {
                    for (ov_index, ov) in task.overlap_windows.iter().enumerate() {
                        let ov_frames = ov.end - ov.start;
                        let rel_start = ov.start - task.range.start;
                        let ov_rel_ms = rel_start as f64 / FRAMES_PER_MS as f64;
                        let ov_clip = Clip {
                            start_ms: task.clip.start_ms + ov_rel_ms * task.clip.pace,
                            frames: ov_frames,
                            ..task.clip.as_clip()
                        };
                        let ov_work = task.layer_work.join(format!("ov-{ov_index}"));
                        tokio::fs::create_dir_all(&ov_work).await?;
                        match voice_mix::extract_separated_pcm(
                            &ov_clip,
                            &job_dir,
                            &ov_work,
                            &options,
                            dsp.cached_stems_only,
                        )
                        .await
                        {
                            Ok(isolated_pcm) => {
                                splice_isolated_window(
                                    &mut base,
                                    &isolated_pcm,
                                    rel_start as usize,
                                    ov_frames as usize,
                                    ov.start > task.range.start,
                                    ov.end < task.range.end,
                                );
                            }
                            Err(error) => {
                                tracing::warn!(%error, donor = %task.clip.path.display(), "Using donor audio on overlap window because vocal separation is unavailable");
                                if !dsp.cached_stems_only {
                                    separation_available.store(false, Ordering::Relaxed);
                                    break;
                                }
                            }
                        }
                    }
                }
                (base, false)
            };
            let key = if want_cache {
                Some(
                    leveling::clip_leveling_key(
                        &task.clip.path,
                        task.clip.stream,
                        task.clip.start_ms,
                        task.clip.frames,
                        task.clip.pace,
                        task.clip.gain_db,
                        separated,
                        &task.overlap_windows,
                        dsp.leveling,
                        dsp.two_pass,
                    )
                    .await?,
                )
            } else {
                None
            };
            leveling::apply_and_cache_clip(
                key,
                &mut samples,
                task.clip.frames,
                &job_dir,
                &task.layer_work,
                "ru",
                &options,
                dsp.leveling,
                dsp.two_pass,
            )
            .await?;
            let mix_jp_bed = separated || !task.single_track;
            let mix_jp_bed_fade = task.explicit_fade || task.track_num != 0;
            Ok(Layer {
                samples,
                range: task.range,
                full_range: task.full_range,
                fade_in: task.fade_in,
                fade_out: task.fade_out,
                mix_jp_bed,
                mix_jp_bed_fade,
                track_num: task.track_num,
                depth: task.depth,
            })
        }

        let mut planned = Vec::new();
        for (index, voice) in voice_list.into_iter().enumerate() {
            let range = first.max(voice.range.start)..end.min(voice.range.end);
            if range.is_empty() {
                continue;
            }
            let segment = voice.segment;
            let EdlSegmentKind::Match {
                donor_file,
                src_start_ms,
                src_end_ms,
                manual_offset_ms,
                ..
            } = &segment.kind
            else {
                unreachable!("only Match segments become voices")
            };
            let (clip, single_track) = donor_clip(
                donor_file,
                *src_start_ms,
                *src_end_ms,
                *manual_offset_ms,
                segment.dst_start_ms,
                segment.dst_end_ms,
                range.start as f64 / FRAMES_PER_MS as f64,
                segment.clamped_tempo_factor(),
                range.end - range.start,
                offset,
                slope,
                destinations,
                options,
                measure_loudness,
                &mut tracks,
            )
            .await?;
            let layer_work = work_dir.join(format!("voice-work-{index}"));
            let isolated = segment.isolate_vocals
                || segment.l_cut_tail_ms > 0
                || (single_track && segment.tempo_factor > AUTO_ISOLATE_TEMPO);
            planned.push(VoiceTask {
                clip: OwnedClip::from_clip(&clip),
                layer_work,
                range,
                full_range: voice.range,
                fade_in: voice.fade_in,
                fade_out: voice.fade_out,
                isolated,
                single_track,
                track_num: segment.track,
                explicit_fade: segment.fade_in_ms != 0 || segment.fade_out_ms != 0,
                depth: if segment.ducking_db.is_finite() {
                    -segment.ducking_db.clamp(-30.0, 0.0)
                } else {
                    -DEFAULT_DUCKING_DB
                },
                overlap_windows: Vec::new(),
            });
        }

        let track0_ranges: Vec<Range<u64>> = planned
            .iter()
            .filter(|task| task.track_num == 0)
            .map(|task| task.range.clone())
            .collect();
        for task in &mut planned {
            assign_overlap_isolation(
                task.track_num,
                &task.range,
                &mut task.isolated,
                &mut task.overlap_windows,
                &track0_ranges,
            );
        }

        let workers = Arc::new(Semaphore::new(crate::effective_render_threads()));
        let separation_available = Arc::new(AtomicBool::new(true));
        let mut set = JoinSet::new();
        for task in planned {
            let workers = Arc::clone(&workers);
            let separation_available = Arc::clone(&separation_available);
            let job_dir = job_dir.to_owned();
            let options = options.clone();
            set.spawn(
                render_single_ru_layer(
                    task,
                    workers,
                    separation_available,
                    job_dir,
                    options,
                    dsp,
                )
                .in_current_span(),
            );
        }
        let mut layers = Vec::new();
        while let Some(result) = set.join_next().await {
            layers.push(result.map_err(io::Error::other)??);
        }
        layers.sort_by_key(|layer| layer.range.start);
        Ok(layers)
}

fn slice_rms_with_envelope(samples: &[f32], start_frame: u64, envelope: &[EnvelopePoint]) -> f32 {
    if samples.is_empty() {
        return 0.0;
    }
    if envelope.is_empty() {
        return slice_rms(samples);
    }
    let mut env_idx = 0usize;
    let sum: f64 = samples
        .chunks_exact(2)
        .enumerate()
        .map(|(idx, stereo)| {
            let time_ms = (start_frame + idx as u64) as f64 / FRAMES_PER_MS as f64;
            let gain = f64::from(eval_envelope_cursor(envelope, &mut env_idx, time_ms));
            let l = f64::from(stereo[0]) * gain;
            let r = f64::from(stereo[1]) * gain;
            l * l + r * r
        })
        .sum();
    (sum / samples.len() as f64).sqrt() as f32
}

fn slice_rms(samples: &[f32]) -> f32 {
    if samples.is_empty() {
        return 0.0;
    }
    let sum: f64 = samples.iter().map(|&s| f64::from(s) * f64::from(s)).sum();
    (sum / samples.len() as f64).sqrt() as f32
}

fn neighbor_layer_rms(layers: &[Layer], g_start: u64, g_end: u64) -> Option<f32> {
    let win = (500 * FRAMES_PER_MS) as usize * 2;
    let mut best: Option<f32> = None;
    for layer in layers {
        if layer.range.end.abs_diff(g_start) <= 50 * FRAMES_PER_MS {
            let start = layer.samples.len().saturating_sub(win);
            let r = slice_rms(&layer.samples[start..]);
            best = Some(best.map_or(r, |b| b.max(r)));
        }
        if layer.range.start.abs_diff(g_end) <= 50 * FRAMES_PER_MS {
            let end = win.min(layer.samples.len());
            let r = slice_rms(&layer.samples[..end]);
            best = Some(best.map_or(r, |b| b.max(r)));
        }
    }
    best
}

fn assign_overlap_isolation(
    track_num: u8,
    range: &Range<u64>,
    isolated: &mut bool,
    overlap_windows: &mut Vec<Range<u64>>,
    track0_ranges: &[Range<u64>],
) {
    if track_num != 1 || *isolated {
        return;
    }
    let windows = merged_overlaps(range, track0_ranges);
    if windows.len() == 1 && windows[0] == *range {
        *isolated = true;
    } else {
        *overlap_windows = windows;
    }
}

struct Layer {
    samples: Vec<f32>,
    range: Range<u64>,
    full_range: Range<u64>,
    fade_in: u64,
    fade_out: u64,
    mix_jp_bed: bool,
    mix_jp_bed_fade: bool,
    track_num: u8,
    depth: f32,
}

fn merged_overlaps(target: &Range<u64>, others: &[Range<u64>]) -> Vec<Range<u64>> {
    let mut overlaps: Vec<Range<u64>> = others
        .iter()
        .filter_map(|other| {
            let start = target.start.max(other.start);
            let end = target.end.min(other.end);
            (start < end).then_some(start..end)
        })
        .collect();
    overlaps.sort_by_key(|r| (r.start, r.end));
    let mut merged: Vec<Range<u64>> = Vec::new();
    for r in overlaps {
        if let Some(last) = merged.last_mut()
            && r.start <= last.end
        {
            last.end = last.end.max(r.end);
        } else {
            merged.push(r);
        }
    }
    merged
}

fn splice_isolated_window(
    base: &mut [f32],
    isolated: &[f32],
    rel_start_frame: usize,
    frames: usize,
    fade_entry: bool,
    fade_exit: bool,
) {
    let blend_frames = (25 * FRAMES_PER_MS as usize).min(frames / 2);
    for f in 0..frames {
        let dst = (rel_start_frame + f) * 2;
        let src = f * 2;
        if dst + 1 >= base.len() || src + 1 >= isolated.len() {
            break;
        }
        let entry_alpha = if fade_entry && blend_frames > 0 && f < blend_frames {
            0.5 - 0.5 * (std::f32::consts::PI * (f as f32 + 0.5) / blend_frames as f32).cos()
        } else {
            1.0
        };
        let exit_alpha = if fade_exit && blend_frames > 0 && f + blend_frames >= frames {
            let rem = frames - 1 - f;
            0.5 - 0.5 * (std::f32::consts::PI * (rem as f32 + 0.5) / blend_frames as f32).cos()
        } else {
            1.0
        };
        let alpha = entry_alpha.min(exit_alpha);
        base[dst] = base[dst] * (1.0 - alpha) + isolated[src] * alpha;
        base[dst + 1] = base[dst + 1] * (1.0 - alpha) + isolated[src + 1] * alpha;
    }
}

fn in_fade(layer: &Layer, frame: u64) -> bool {
    (frame - layer.full_range.start) < layer.fade_in
        || (layer.full_range.end - 1 - frame) < layer.fade_out
}

fn gain(layer: &Layer, frame: u64) -> f32 {
    let ramp = |position: u64, duration: u64| {
        if position >= duration {
            1.0
        } else {
            (std::f32::consts::FRAC_PI_2 * position as f32 / duration as f32).sin()
        }
    };
    ramp(frame - layer.full_range.start, layer.fade_in)
        * ramp(layer.full_range.end - 1 - frame, layer.fade_out)
}

#[inline]
fn eval_envelope_cursor(points: &[EnvelopePoint], idx: &mut usize, time_ms: f64) -> f32 {
    if points.is_empty() || !time_ms.is_finite() {
        return 1.0;
    }
    if points.len() == 1 || time_ms <= points[0].time_ms as f64 {
        return points[0].gain.clamp(0.0, 1.0);
    }
    let last = &points[points.len() - 1];
    if time_ms >= last.time_ms as f64 {
        return last.gain.clamp(0.0, 1.0);
    }
    while *idx + 1 < points.len() && (points[*idx + 1].time_ms as f64) <= time_ms {
        *idx += 1;
    }
    let left = &points[*idx];
    let right = &points[(*idx + 1).min(points.len() - 1)];
    let span = right.time_ms.saturating_sub(left.time_ms) as f64;
    if span <= 0.0 {
        return right.gain.clamp(0.0, 1.0);
    }
    let t = ((time_ms - left.time_ms as f64) / span).clamp(0.0, 1.0);
    let left_g = f64::from(left.gain.clamp(0.0, 1.0));
    let right_g = f64::from(right.gain.clamp(0.0, 1.0));
    (left_g + (right_g - left_g) * t).clamp(0.0, 1.0) as f32
}

fn mix_layers(
    bed: &[f32],
    envelope: &[EnvelopePoint],
    output: &Path,
    layers: Vec<Layer>,
    gaps: Vec<(Range<u64>, f32)>,
    frames: Range<u64>,
    keep_from: u64,
) -> io::Result<()> {
    const DB_TO_LN: f32 = std::f32::consts::LN_10 / 20.0;
    const CHUNK_BYTES: usize = 128 * 1024;
    let mut output = BufWriter::with_capacity(1024 * 1024, File::create(output)?);
    let mut out_buf = Vec::with_capacity(CHUNK_BYTES);
    let mut pending = layers.into_iter().peekable();
    let mut gaps = gaps.into_iter().peekable();
    let mut active: Vec<Layer> = Vec::new();
    let smooth = |ms: f32| 1.0 - (-1.0 / (ms * FRAMES_PER_MS as f32)).exp();
    let attack = smooth(80.0);
    let release = smooth(220.0);
    let trim_attack = smooth(20.0);
    let trim_release = smooth(60.0);
    let detector = smooth(10.0);
    let mut power = 0.0_f32;
    let mut depth = -DEFAULT_DUCKING_DB;
    let mut attenuate = 0.0_f32;
    let mut secondary_trim_db = 0.0_f32;
    let mut env_idx = 0usize;
    let bed_origin = frames.start;
    for frame in frames {
        active.retain(|layer| frame < layer.range.end);
        while pending
            .peek()
            .is_some_and(|layer| layer.range.start == frame)
        {
            active.push(pending.next().unwrap());
        }
        while gaps.peek().is_some_and(|(range, _)| frame >= range.end) {
            gaps.next();
        }
        let mut raw_peak = 0.0_f32;
        if active.len() > 1 {
            let mut sum = [0.0_f32; 2];
            for layer in &active {
                let rel = (frame - layer.range.start) as usize * 2;
                let left = layer.samples.get(rel).copied().unwrap_or(0.0);
                let right = layer.samples.get(rel + 1).copied().unwrap_or(0.0);
                let g = gain(layer, frame);
                sum[0] += left * g;
                sum[1] += right * g;
            }
            raw_peak = sum[0].abs().max(sum[1].abs());
        }
        let target_trim_db = if active.len() > 1 && raw_peak > 0.02 {
            let peak_ratio = ((raw_peak - 0.10) / 0.35).clamp(0.0, 1.0);
            1.0 + 0.5 * peak_ratio
        } else {
            0.0
        };
        if target_trim_db != 0.0 || secondary_trim_db > 1e-6 {
            secondary_trim_db += (if target_trim_db > secondary_trim_db {
                trim_attack
            } else {
                trim_release
            }) * (target_trim_db - secondary_trim_db);
        } else {
            secondary_trim_db = 0.0;
        }
        let secondary_trim = if secondary_trim_db > 0.0 {
            (-secondary_trim_db * DB_TO_LN).exp()
        } else {
            1.0
        };

        let mut voice = [0.0; 2];
        let mut frame_power = 0.0;
        let mut weighted_depth = 0.0;
        for layer in &active {
            let rel = (frame - layer.range.start) as usize * 2;
            let left = layer.samples.get(rel).copied().unwrap_or(0.0);
            let right = layer.samples.get(rel + 1).copied().unwrap_or(0.0);
            let layer_trim = if layer.track_num != 0 {
                secondary_trim
            } else {
                1.0
            };
            let gain = gain(layer, frame) * layer_trim;
            voice[0] += left * gain;
            voice[1] += right * gain;
            let energy = (left * left + right * right) * gain * gain * 0.5;
            frame_power += energy;
            weighted_depth += energy * layer.depth;
        }
        if frame_power > 1e-8 {
            depth = weighted_depth / frame_power;
        }
        if frame_power != 0.0 || power > 1e-12 {
            power += detector * (frame_power - power);
        } else {
            power = 0.0;
        }
        let target = if power > 3.6e-5 {
            ((power.sqrt() - 0.006) / (0.04 - 0.006)).clamp(0.0, 1.0) * depth
        } else {
            0.0
        };
        if target != 0.0 || attenuate > 1e-6 {
            attenuate += (if target > attenuate { attack } else { release }) * (target - attenuate);
        } else {
            attenuate = 0.0;
        }
        if frame >= keep_from {
            let bed_idx = (frame - bed_origin) as usize * 2;
            let need_bed = active.is_empty()
                || active
                    .iter()
                    .all(|layer| layer.mix_jp_bed || (layer.mix_jp_bed_fade && in_fade(layer, frame)));
            let japanese = if need_bed {
                let gap_gain = gaps
                    .peek()
                    .filter(|(range, _)| range.contains(&frame))
                    .map_or(1.0, |(_, gain)| *gain);
                let env_gain = if envelope.is_empty() {
                    1.0
                } else {
                    eval_envelope_cursor(envelope, &mut env_idx, frame as f64 / FRAMES_PER_MS as f64)
                };
                let duck_gain = if attenuate > 0.0 {
                    (-attenuate * DB_TO_LN).exp()
                } else {
                    1.0
                };
                let bed_gain = duck_gain * gap_gain * env_gain;
                let jp_l = bed.get(bed_idx).copied().unwrap_or(0.0);
                let jp_r = bed.get(bed_idx + 1).copied().unwrap_or(0.0);
                [jp_l * bed_gain, jp_r * bed_gain]
            } else {
                [0.0, 0.0]
            };
            let raw_l = voice[0] + japanese[0];
            let raw_r = voice[1] + japanese[1];
            let peak = raw_l.abs().max(raw_r.abs());
            let scale = if peak > 0.92 { 0.92 / peak } else { 1.0 };
            let left = raw_l * scale;
            let right = raw_r * scale;
            out_buf.extend_from_slice(&left.to_le_bytes());
            out_buf.extend_from_slice(&right.to_le_bytes());
            if out_buf.len() >= CHUNK_BYTES {
                output.write_all(&out_buf)?;
                out_buf.clear();
            }
        }
    }
    if !out_buf.is_empty() {
        output.write_all(&out_buf)?;
    }
    output.flush()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sine_vec(frames: u64, frequency: f64, amplitude: f32) -> Vec<f32> {
        let mut samples = Vec::with_capacity((frames * 2) as usize);
        for frame in 0..frames {
            let phase = std::f64::consts::TAU * frequency * frame as f64 / 48_000.0;
            let sample = (phase.sin() as f32) * amplitude;
            samples.push(sample);
            samples.push(sample);
        }
        samples
    }

    fn tone(bytes: &[u8], start_ms: usize, frequency: f64) -> f64 {
        let mut real = 0.0;
        let mut imaginary = 0.0;
        for (index, frame) in bytes
            .chunks_exact(8)
            .skip(start_ms * FRAMES_PER_MS as usize)
            .take(9_600)
            .enumerate()
        {
            let sample = f64::from(f32::from_le_bytes(frame[..4].try_into().unwrap()));
            let phase = std::f64::consts::TAU * frequency * index as f64 / 48_000.0;
            real += sample * phase.cos();
            imaginary += sample * phase.sin();
        }
        real.hypot(imaginary)
    }

    #[test]
    fn l_cut_tail_extends_voice_onto_ducked_japanese_bed_with_fade_out() {
        let work = tempfile::tempdir().unwrap();
        let output_path = work.path().join("out.f32le");

        let total_frames = 3_000 * FRAMES_PER_MS;
        let bed_samples = sine_vec(total_frames, 220.0, 0.35);

        let mut clip = EdlSegment::new(
            400,
            1_500,
            EdlSegmentKind::Match {
                donor_file: work.path().join("donor.mkv"),
                src_start_ms: 400,
                src_end_ms: 1_500,
                confidence: 0.96,
                avg_hamming: 1.0,
                manual_offset_ms: None,
            },
        );
        clip.l_cut_tail_ms = 400;
        clip.isolate_vocals = true;
        let edl = Edl {
            segments: vec![clip, EdlSegment::new(1_500, 3_000, EdlSegmentKind::Gap)],
            ..Default::default()
        };

        let built = voices(&edl);
        assert_eq!(built.len(), 1);
        assert_eq!(built[0].range, 400 * FRAMES_PER_MS..1_900 * FRAMES_PER_MS);
        assert_eq!(built[0].fade_out, 200 * FRAMES_PER_MS);

        let voice_frames = built[0].range.end - built[0].range.start;
        let layer = Layer {
            samples: sine_vec(voice_frames, 440.0, 0.4),
            range: built[0].range.clone(),
            full_range: built[0].range.clone(),
            fade_in: built[0].fade_in,
            fade_out: built[0].fade_out,
            mix_jp_bed: true,
            mix_jp_bed_fade: false,
            track_num: 0,
            depth: -DEFAULT_DUCKING_DB,
        };
        mix_layers(
            &bed_samples,
            &[],
            &output_path,
            vec![layer],
            Vec::new(),
            0..total_frames,
            0,
        )
        .unwrap();

        let pcm = std::fs::read(&output_path).unwrap();
        assert_eq!(pcm.len() as u64, total_frames * 8);
        assert!(tone(&pcm, 1_000, 440.0) > 200.0);
        assert!(tone(&pcm, 1_550, 440.0) > 150.0);
        assert!(tone(&pcm, 1_750, 440.0) < tone(&pcm, 1_550, 440.0));
        assert!(tone(&pcm, 2_200, 440.0) < 10.0);
        assert!(tone(&pcm, 1_550, 220.0) < tone(&pcm, 2_500, 220.0) * 0.7);
    }

    #[test]
    fn overlap_windows_auto_fade_trim_secondary_layer_and_splice_isolated_vocals() {
        let work = tempfile::tempdir().unwrap();
        let output_path = work.path().join("overlap.f32le");

        let total_frames = 3_000 * FRAMES_PER_MS;
        let bed_samples = vec![0.0_f32; (total_frames * 2) as usize];

        let mut seg0 = EdlSegment::new(
            0,
            1_400,
            EdlSegmentKind::Match {
                donor_file: work.path().join("donor0.mkv"),
                src_start_ms: 0,
                src_end_ms: 1_400,
                confidence: 0.96,
                avg_hamming: 1.0,
                manual_offset_ms: None,
            },
        );
        seg0.track = 0;
        let mut seg1 = EdlSegment::new(
            1_000,
            3_000,
            EdlSegmentKind::Match {
                donor_file: work.path().join("donor1.mkv"),
                src_start_ms: 1_000,
                src_end_ms: 3_000,
                confidence: 0.96,
                avg_hamming: 1.0,
                manual_offset_ms: None,
            },
        );
        seg1.track = 1;
        let edl = Edl {
            segments: vec![seg0, seg1],
            ..Default::default()
        };

        let built = voices(&edl);
        assert_eq!(built.len(), 2);
        assert!(built[0].fade_out > built[1].fade_in);

        let track0_ranges = vec![built[0].range.clone()];
        let overlaps = merged_overlaps(&built[1].range, &track0_ranges);
        assert_eq!(overlaps, vec![1_000 * FRAMES_PER_MS..1_400 * FRAMES_PER_MS]);
        let mut isolated_partial = false;
        let mut windows_partial = Vec::new();
        assign_overlap_isolation(
            1,
            &built[1].range,
            &mut isolated_partial,
            &mut windows_partial,
            &track0_ranges,
        );
        assert!(!isolated_partial);
        assert_eq!(windows_partial, overlaps);
        let mut isolated_full = false;
        let mut windows_full = Vec::new();
        assign_overlap_isolation(
            1,
            &(1_000 * FRAMES_PER_MS..1_300 * FRAMES_PER_MS),
            &mut isolated_full,
            &mut windows_full,
            &track0_ranges,
        );
        assert!(isolated_full);
        assert!(windows_full.is_empty());

        // Verify splicing replaces only the overlapping window with isolated vocals while keeping the rest.
        let mut track1_pcm = sine_vec(built[1].range.end - built[1].range.start, 660.0, 0.45);
        let isolated_slice = sine_vec(400 * FRAMES_PER_MS, 880.0, 0.45);
        splice_isolated_window(
            &mut track1_pcm,
            &isolated_slice,
            0,
            (400 * FRAMES_PER_MS) as usize,
            false,
            true,
        );
        // Sample inside overlap (100ms in) has 880 Hz; sample well past overlap (800ms in) has 660 Hz.
        assert!(track1_pcm[100 * FRAMES_PER_MS as usize * 2].abs() <= 0.46);
        let layer0 = Layer {
            samples: sine_vec(built[0].range.end - built[0].range.start, 440.0, 0.45),
            range: built[0].range.clone(),
            full_range: built[0].range.clone(),
            fade_in: built[0].fade_in,
            fade_out: built[0].fade_out,
            mix_jp_bed: false,
            mix_jp_bed_fade: false,
            track_num: 0,
            depth: -DEFAULT_DUCKING_DB,
        };
        let layer1 = Layer {
            samples: sine_vec(built[1].range.end - built[1].range.start, 660.0, 0.45),
            range: built[1].range.clone(),
            full_range: built[1].range.clone(),
            fade_in: 0,
            fade_out: 0,
            mix_jp_bed: false,
            mix_jp_bed_fade: false,
            track_num: 1,
            depth: -DEFAULT_DUCKING_DB,
        };
        mix_layers(
            &bed_samples,
            &[],
            &output_path,
            vec![layer0, layer1],
            Vec::new(),
            0..total_frames,
            0,
        )
        .unwrap();

        let pcm = std::fs::read(&output_path).unwrap();
        let solo_660 = tone(&pcm, 2_000, 660.0);
        let overlap_660 = tone(&pcm, 1_100, 660.0);
        let ratio_db = 20.0 * (overlap_660 / solo_660).log10();
        assert!(
            (-1.6..=-0.9).contains(&ratio_db),
            "expected -1.0..-1.5 dB secondary trim during overlap, got {ratio_db:.2} dB"
        );
        for chunk in pcm.chunks_exact(4) {
            let sample = f32::from_le_bytes(chunk.try_into().unwrap());
            assert!(sample.abs() <= 0.921, "unexpected clipping peak {sample}");
        }
    }
}
