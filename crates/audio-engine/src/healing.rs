//! Targeted one-shot self-healing for risky cut boundaries flagged by QA audit.

use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
    sync::Arc,
};

use anyhow::{Context, Result};
use core_types::{Edl, EdlSegment, EdlSegmentKind};

use crate::{
    CalibrationOptions, media,
    safe_cut::{
        self, AudioWindow, DonorEdge, JP_QUIET_SPEECH_RMS, MAX_OVERLAP_MS,
        apply_cross_track_overlap, apply_speech_recovery_with_limits, asymmetric_overlap_fades,
        load_donor_power, measure_speech_overhang,
    },
    transcription::{Phrase, transcribe_edl_phrases},
};

#[derive(Debug, Clone, Copy)]
pub struct HealingOptions {
    pub enable_self_healing: bool,
    pub max_auto_stretch: f64,
    pub max_l_cut_ms: u64,
}

impl Default for HealingOptions {
    fn default() -> Self {
        Self {
            enable_self_healing: true,
            max_auto_stretch: 1.13,
            max_l_cut_ms: 450,
        }
    }
}

const CONTEXT_BEFORE_MS: u64 = 7_000;
const CONTEXT_AFTER_MS: u64 = 800;
const MIN_PHRASE_MS: u64 = 600;
const ONSET_SILENCE_RMS: f64 = 0.025;
const ONSET_SHOULDER_MS: u64 = 50;
const MAX_J_CUT_LEAD_MS: u64 = 450;

/// Attempts one targeted recovery pass strictly around `flagged_timestamps_ms`.
/// Returns `Ok(Some(healed_edl))` when at least one flagged boundary is updated.
pub async fn heal_risky_cuts(
    job_dir: &Path,
    edl: &Edl,
    one_pace: &Path,
    flagged_timestamps_ms: &[u64],
    model_dir: &Path,
    options: &CalibrationOptions,
) -> Result<Option<Edl>> {
    heal_risky_cuts_with_options(
        job_dir,
        edl,
        one_pace,
        flagged_timestamps_ms,
        model_dir,
        options,
        &HealingOptions::default(),
    )
    .await
}

pub async fn heal_risky_cuts_with_options(
    job_dir: &Path,
    edl: &Edl,
    one_pace: &Path,
    flagged_timestamps_ms: &[u64],
    model_dir: &Path,
    options: &CalibrationOptions,
    healing: &HealingOptions,
) -> Result<Option<Edl>> {
    if !healing.enable_self_healing || flagged_timestamps_ms.is_empty() {
        return Ok(None);
    }

    let targets: BTreeSet<u64> = flagged_timestamps_ms.iter().copied().collect();
    let mut working = edl.clone();
    working.resolve_donors(job_dir);
    safe_cut::validate(&working).context("Cannot heal an invalid EDL")?;

    let mut donor_cache: BTreeMap<PathBuf, (Arc<Vec<f64>>, bool)> = BTreeMap::new();
    let ref_media = media::probe(one_pace, options).await?;
    let ref_stream = ref_media.reference(one_pace, options.reference_japanese_stream)?;
    let timeline_end = working.duration_ms();
    let mut changed = false;

    for &cut_ms in &targets {
        if let Some(outgoing_idx) = working
            .segments
            .iter()
            .position(|seg| seg.dst_end_ms == cut_ms && matches!(seg.kind, EdlSegmentKind::Match { .. }))
        {
            if heal_outgoing_cut(
                job_dir,
                &mut working,
                outgoing_idx,
                one_pace,
                ref_media.origin_ms,
                ref_stream,
                timeline_end,
                model_dir,
                options,
                healing,
                &mut donor_cache,
            )
            .await?
            {
                changed = true;
            }
        }

        if let Some(incoming_idx) = working
            .segments
            .iter()
            .position(|seg| seg.dst_start_ms == cut_ms && matches!(seg.kind, EdlSegmentKind::Match { .. }))
        {
            if heal_incoming_cut(
                job_dir,
                &mut working,
                incoming_idx,
                cut_ms,
                model_dir,
                options,
                &mut donor_cache,
            )
            .await?
            {
                changed = true;
            }
        }
    }

    if !changed {
        return Ok(None);
    }
    safe_cut::validate(&working).context("Healed EDL violated timeline invariants")?;
    Ok(Some(working))
}

#[allow(clippy::too_many_arguments)]
async fn heal_outgoing_cut(
    job_dir: &Path,
    edl: &mut Edl,
    seg_index: usize,
    one_pace: &Path,
    ref_origin_ms: f64,
    ref_stream: u32,
    timeline_end: u64,
    model_dir: &Path,
    options: &CalibrationOptions,
    healing: &HealingOptions,
    donor_cache: &mut BTreeMap<PathBuf, (Arc<Vec<f64>>, bool)>,
) -> Result<bool> {
    let seg = edl.segments[seg_index].clone();
    if seg.l_cut_tail_ms > 0 {
        return Ok(false);
    }
    let cut_ms = seg.dst_end_ms;
    let seg_dur = seg.dst_end_ms.saturating_sub(seg.dst_start_ms);
    if seg_dur < MIN_PHRASE_MS {
        return Ok(false);
    }

    let win_start = cut_ms.saturating_sub(CONTEXT_BEFORE_MS).max(seg.dst_start_ms);
    let win_end = cut_ms.saturating_add(CONTEXT_AFTER_MS).min(timeline_end);
    let phrases = match transcribe_edl_phrases(job_dir, edl, win_start, cut_ms, model_dir).await {
        Ok(items) => items,
        Err(error) => {
            tracing::warn!(%error, cut_ms, "Whisper phrase lookup unavailable during self-healing");
            Vec::new()
        }
    };

    let donor_path = match &edl.segments[seg_index].kind {
        EdlSegmentKind::Match { donor_file, .. } => donor_file.clone(),
        EdlSegmentKind::Gap => return Ok(false),
    };
    let (power, single_track) = cached_power(&donor_path, options, donor_cache).await?;

    let unsplit_edge = DonorEdge::new(&seg, cut_ms);
    let unsplit_before = unsplit_edge.map(|e| {
        (
            e,
            AudioWindow {
                start_ms: 0,
                power: Arc::clone(&power),
            },
            single_track,
        )
    });
    let measured_overhang = measure_speech_overhang(&unsplit_before);
    let phrase_overhang = phrases
        .last()
        .and_then(|phrase| phrase.timing.end_ms.checked_sub(cut_ms))
        .filter(|ms| (100..=650).contains(ms));
    let pre_rms = unsplit_edge.and_then(|e| {
        let win = AudioWindow {
            start_ms: 0,
            power: Arc::clone(&power),
        };
        e.effective_at(-(ONSET_SHOULDER_MS as i64))
            .and_then(|pos| win.rms(pos, ONSET_SHOULDER_MS))
    });
    let next_gap_dur = edl
        .segments
        .get(seg_index + 1)
        .filter(|next| matches!(next.kind, EdlSegmentKind::Gap) && next.dst_start_ms == cut_ms)
        .map(|next| next.dst_end_ms.saturating_sub(next.dst_start_ms));
    let gap_fallback_tail = if measured_overhang.is_none() && phrase_overhang.is_none() {
        gap_fallback_overhang(pre_rms, next_gap_dur, healing.max_l_cut_ms)
    } else {
        None
    };
    let min_split_dur = min_split_duration_for_overhang(
        measured_overhang.or(phrase_overhang).or(gap_fallback_tail),
        healing.max_auto_stretch,
    );

    let snapshot = edl.segments.clone();
    let base_split = pick_phrase_split(&seg, &phrases, cut_ms, min_split_dur);
    let refined_split = base_split.map(|candidate| {
        snap_split_to_donor_pause(&seg, candidate, cut_ms, &power, single_track, min_split_dur)
    });
    let mut target_index = seg_index;
    if let Some(split_at) = refined_split
        && split_segment_at(&mut edl.segments, seg_index, split_at)
    {
        target_index = seg_index + 1;
    }

    let target_snapshot = edl.segments[target_index].clone();
    let edge = DonorEdge::new(&target_snapshot, cut_ms);
    let before = edge.map(|e| {
        (
            e,
            AudioWindow {
                start_ms: 0,
                power: Arc::clone(&power),
            },
            single_track,
        )
    });

    let mut used_gap_fallback = false;
    let Some(overhang_ms) = measured_overhang
        .or_else(|| measure_speech_overhang(&before))
        .or(phrase_overhang)
        .or_else(|| {
            if gap_fallback_tail.is_some() {
                used_gap_fallback = true;
            }
            gap_fallback_tail
        }) else {
        tracing::info!(
            cut_ms,
            single_track,
            split_at = ?refined_split,
            phrases = phrases.len(),
            "Skipping outgoing cut heal: could not measure speech overhang"
        );
        edl.segments = snapshot;
        return Ok(false);
    };

    let jp_rms = media::speech_band_rms(
        one_pace,
        ref_origin_ms,
        ref_stream,
        cut_ms as f64,
        overhang_ms.clamp(100, healing.max_l_cut_ms.max(100)) as f64,
        options,
    )
    .await
    .ok()
    .flatten();

    let effective_max_l_cut = if next_gap_dur.is_some_and(|gap| gap < 120) {
        0
    } else {
        healing.max_l_cut_ms
    };
    let mut applied = apply_speech_recovery_with_limits(
        &mut edl.segments[target_index],
        overhang_ms,
        &before,
        single_track,
        jp_rms,
        healing.max_auto_stretch,
        effective_max_l_cut,
    );
    if !applied && target_index + 1 < edl.segments.len() {
        let next_snapshot = edl.segments[target_index + 1].clone();
        if next_snapshot.dst_start_ms == cut_ms
            && matches!(next_snapshot.kind, EdlSegmentKind::Match { .. })
        {
            let cur_track = edl.segments[target_index].track;
            let alt_track = 1_u8.saturating_sub(cur_track);
            let alt_track_end = track_end_before(&edl.segments, target_index + 1, alt_track);
            let next_on_alt_start = track_start_after(&edl.segments, target_index + 1, alt_track);
            let next_on_cur_start = track_start_after(&edl.segments, target_index + 1, cur_track);
            if next_snapshot.dst_end_ms <= next_on_alt_start
                && cut_ms + MAX_OVERLAP_MS <= next_on_cur_start
            {
                let after = match &next_snapshot.kind {
                    EdlSegmentKind::Match { donor_file, .. } => {
                        let (next_power, next_single) =
                            cached_power(donor_file, options, donor_cache).await?;
                        DonorEdge::new(&next_snapshot, cut_ms).map(|e| {
                            (
                                e,
                                AudioWindow {
                                    start_ms: 0,
                                    power: Arc::clone(&next_power),
                                },
                                next_single,
                            )
                        })
                    }
                    EdlSegmentKind::Gap => None,
                };
                let single_after = after.as_ref().is_some_and(|side| side.2);
                let (left_slice, right_slice) = edl.segments.split_at_mut(target_index + 1);
                applied = apply_cross_track_overlap(
                    &mut left_slice[target_index],
                    &mut right_slice[0],
                    Some(overhang_ms),
                    &before,
                    &after,
                    single_track,
                    single_after,
                    healing.max_auto_stretch,
                    alt_track_end,
                );
            }
        } else if matches!(next_snapshot.kind, EdlSegmentKind::Gap)
            && target_index + 2 < edl.segments.len()
        {
            let gap_dur = next_snapshot.dst_end_ms.saturating_sub(next_snapshot.dst_start_ms);
            let next_match = edl.segments[target_index + 2].clone();
            if next_snapshot.dst_start_ms == cut_ms
                && gap_dur < MAX_OVERLAP_MS
                && next_match.dst_start_ms == next_snapshot.dst_end_ms
                && matches!(next_match.kind, EdlSegmentKind::Match { .. })
            {
                let cur_seg = &edl.segments[target_index];
                let left_dur = cur_seg.dst_end_ms.saturating_sub(cur_seg.dst_start_ms);
                let max_stretch_rate = (healing.max_auto_stretch - 1.0).clamp(0.02, 0.25);
                let max_stretch_absorb = (max_stretch_rate * left_dur as f64).floor() as u64;
                let overlap_needed = overhang_ms
                    .saturating_sub(max_stretch_absorb)
                    .max(gap_dur.saturating_add(40))
                    .min(MAX_OVERLAP_MS);
                let alt_track = 1_u8.saturating_sub(cur_seg.track);
                let alt_end = track_end_before(&edl.segments, target_index + 2, alt_track);
                let next_on_alt = track_start_after(&edl.segments, target_index + 2, alt_track);
                let next_on_cur = track_start_after(&edl.segments, target_index + 2, cur_seg.track);
                if alt_end <= next_match.dst_start_ms
                    && next_match.dst_end_ms <= next_on_alt
                    && cut_ms + overlap_needed <= next_on_cur
                    && let Some(new_src_end) = edge.and_then(|e| e.nominal_at(overhang_ms as i64))
                {
                    let new_dst_dur = left_dur.saturating_add(overlap_needed);
                    let required_tempo =
                        (left_dur.saturating_add(overhang_ms)) as f64 / new_dst_dur as f64;
                    if required_tempo <= healing.max_auto_stretch {
                        let overlap_into_next =
                            (cut_ms + overlap_needed).saturating_sub(next_match.dst_start_ms);
                        let (fade_out, fade_in) = asymmetric_overlap_fades(overlap_into_next);
                        edl.segments.remove(target_index + 1);
                        let left_seg = &mut edl.segments[target_index];
                        left_seg.dst_end_ms = cut_ms + overlap_needed;
                        left_seg.tempo_factor = core_types::clamp_segment_tempo(required_tempo);
                        left_seg.isolate_vocals = true;
                        left_seg.fade_out_ms = left_seg.fade_out_ms.max(fade_out);
                        if let EdlSegmentKind::Match { src_end_ms, .. } = &mut left_seg.kind {
                            *src_end_ms = new_src_end;
                        }
                        let right_seg = &mut edl.segments[target_index + 1];
                        right_seg.track = alt_track;
                        right_seg.fade_in_ms = right_seg.fade_in_ms.max(fade_in);
                        if single_track && alt_track == 1 {
                            right_seg.isolate_vocals = true;
                        }
                        applied = true;
                    }
                }
            }
        }
    }
    tracing::info!(
        cut_ms,
        single_track,
        split_at = ?refined_split,
        left_dur = edl.segments[target_index]
            .dst_end_ms
            .saturating_sub(edl.segments[target_index].dst_start_ms),
        overhang_ms,
        jp_rms = ?jp_rms,
        tempo = edl.segments[target_index].tempo_factor,
        l_cut = edl.segments[target_index].l_cut_tail_ms,
        applied,
        "Evaluated outgoing speech recovery"
    );
    if !applied {
        edl.segments = snapshot;
        return Ok(false);
    }
    if used_gap_fallback {
        edl.segments[target_index].isolate_vocals = true;
        edl.segments[target_index].fade_out_ms = edl.segments[target_index].fade_out_ms.max(160);
    }
    if edl.segments[target_index].text.is_none()
        && let Some(caption) = last_phrase_caption(&phrases, edl.segments[target_index].dst_start_ms)
    {
        edl.segments[target_index].text = Some(caption);
    }
    let _ = win_end;
    Ok(true)
}

async fn heal_incoming_cut(
    job_dir: &Path,
    edl: &mut Edl,
    seg_index: usize,
    cut_ms: u64,
    model_dir: &Path,
    options: &CalibrationOptions,
    donor_cache: &mut BTreeMap<PathBuf, (Arc<Vec<f64>>, bool)>,
) -> Result<bool> {
    if seg_index == 0 || edl.segments[seg_index - 1].dst_end_ms != cut_ms {
        return Ok(false);
    }
    let prev = edl.segments[seg_index - 1].clone();
    let prev_dur = prev.dst_end_ms.saturating_sub(prev.dst_start_ms);
    if prev_dur == 0 {
        return Ok(false);
    }
    let prev_is_gap = matches!(prev.kind, EdlSegmentKind::Gap);
    if !prev_is_gap && prev_dur < MIN_PHRASE_MS {
        return Ok(false);
    }

    let seg = &edl.segments[seg_index];
    let EdlSegmentKind::Match {
        donor_file,
        src_start_ms,
        src_end_ms,
        manual_offset_ms,
        ..
    } = &seg.kind
    else {
        return Ok(false);
    };
    let (power, single_track) = cached_power(donor_file, options, donor_cache).await?;
    let window = AudioWindow {
        start_ms: 0,
        power: Arc::clone(&power),
    };
    let pace = (src_end_ms - src_start_ms) as f64 / (seg.dst_end_ms - seg.dst_start_ms) as f64;
    let eff_start = (*src_start_ms as i64 + manual_offset_ms.unwrap_or_default()).max(0) as u64;
    let current_post = window.rms(eff_start, ONSET_SHOULDER_MS).unwrap_or(0.0);
    if current_post <= ONSET_SILENCE_RMS {
        return Ok(false);
    }
    let onset_floor = if single_track {
        if current_post >= 0.08 {
            let ceiling = if current_post >= 0.12 {
                safe_cut::SINGLE_TRACK_RELAXED_PAUSE_RMS
            } else {
                safe_cut::SINGLE_TRACK_PAUSE_RMS
            };
            (current_post * 0.40).clamp(ONSET_SILENCE_RMS, ceiling)
        } else {
            safe_cut::SINGLE_TRACK_PAUSE_RMS
        }
    } else {
        ONSET_SILENCE_RMS
    };

    let prev_quiet_at = match &prev.kind {
        EdlSegmentKind::Gap => None,
        EdlSegmentKind::Match {
            donor_file: prev_donor,
            src_start_ms: prev_src_start,
            src_end_ms: prev_src_end,
            manual_offset_ms: prev_manual,
            ..
        } => {
            let (prev_power, _) = cached_power(prev_donor, options, donor_cache).await?;
            let prev_pace = (*prev_src_end - *prev_src_start) as f64 / prev_dur as f64;
            let prev_eff_end =
                (*prev_src_end as i64 + prev_manual.unwrap_or_default()).max(0) as u64;
            Some((prev_power, prev_pace, prev_eff_end))
        }
    };

    let prev_track = prev.track;
    let same_track_prev_end = track_end_before(&edl.segments, seg_index - 1, prev_track);
    let available_prev = if prev_is_gap {
        prev_dur.min(prev.dst_end_ms.saturating_sub(same_track_prev_end))
    } else {
        prev_dur
            .saturating_sub(MIN_PHRASE_MS)
            .min(prev.dst_end_ms.saturating_sub(same_track_prev_end))
    };
    let seg_track_prev_end = track_end_before(&edl.segments, seg_index - 1, seg.track);
    let lead_cap = if prev_is_gap {
        MAX_OVERLAP_MS
    } else {
        MAX_J_CUT_LEAD_MS
    };
    let max_lead = available_prev
        .min(lead_cap)
        .min(cut_ms.saturating_sub(seg_track_prev_end))
        .min((*src_start_ms as f64 / pace) as u64);
    for lead in (20..=max_lead).step_by(20) {
        let src_shift = (lead as f64 * pace).round() as u64;
        let prev_silent = prev_quiet_at.as_ref().is_none_or(|(prev_power, prev_pace, prev_eff_end)| {
            let prev_win = AudioWindow {
                start_ms: 0,
                power: Arc::clone(prev_power),
            };
            let prev_trim = (lead as f64 * *prev_pace).round() as u64;
            prev_eff_end
                .checked_sub(prev_trim + ONSET_SHOULDER_MS)
                .is_some_and(|start| {
                    prev_win
                        .rms(start, ONSET_SHOULDER_MS)
                        .is_some_and(|level| level <= onset_floor)
                })
        });
        if prev_silent
            && let Some(candidate) = eff_start.checked_sub(src_shift)
            && let Some(level) = window.rms(candidate, ONSET_SHOULDER_MS)
            && level <= onset_floor
        {
            edl.segments[seg_index - 1].dst_end_ms -= lead;
            if let Some((_, prev_pace, _)) = prev_quiet_at {
                let prev_trim = (lead as f64 * prev_pace).round() as u64;
                if let EdlSegmentKind::Match { src_end_ms: prev_src_end, .. } =
                    &mut edl.segments[seg_index - 1].kind
                {
                    *prev_src_end = prev_src_end.saturating_sub(prev_trim);
                }
            }
            edl.segments[seg_index].dst_start_ms -= lead;
            if prev_is_gap && single_track && level > safe_cut::SINGLE_TRACK_PAUSE_RMS {
                edl.segments[seg_index].fade_in_ms =
                    edl.segments[seg_index].fade_in_ms.max(60);
            }
            if let EdlSegmentKind::Match { src_start_ms, .. } = &mut edl.segments[seg_index].kind {
                *src_start_ms = src_start_ms.saturating_sub(src_shift);
            }
            if edl.segments[seg_index - 1].dst_end_ms <= edl.segments[seg_index - 1].dst_start_ms {
                edl.segments.remove(seg_index - 1);
            }
            return Ok(true);
        }
    }

    if !prev_is_gap {
        let alt_track = 1_u8.saturating_sub(prev_track);
        let alt_end = track_end_before(&edl.segments, seg_index, alt_track);
        let alt_next_start = track_start_after(&edl.segments, seg_index, alt_track);
        if seg.dst_end_ms <= alt_next_start {
            let max_overlap = prev_dur
                .saturating_sub(100)
                .min(MAX_OVERLAP_MS)
                .min(cut_ms.saturating_sub(alt_end))
                .min((*src_start_ms as f64 / pace) as u64);
            for lead in (20..=max_overlap).step_by(20) {
                let src_shift = (lead as f64 * pace).round() as u64;
                if let Some(candidate) = eff_start.checked_sub(src_shift)
                    && window
                        .rms(candidate, ONSET_SHOULDER_MS)
                        .is_some_and(|level| level <= onset_floor)
                {
                    let (fade_out, fade_in) = asymmetric_overlap_fades(lead);
                    edl.segments[seg_index - 1].fade_out_ms =
                        edl.segments[seg_index - 1].fade_out_ms.max(fade_out);
                    edl.segments[seg_index].dst_start_ms -= lead;
                    edl.segments[seg_index].track = alt_track;
                    edl.segments[seg_index].fade_in_ms =
                        edl.segments[seg_index].fade_in_ms.max(fade_in);
                    if let EdlSegmentKind::Match { src_start_ms, .. } =
                        &mut edl.segments[seg_index].kind
                    {
                        *src_start_ms = src_start_ms.saturating_sub(src_shift);
                    }
                    return Ok(true);
                }
            }
            if max_overlap >= 160 {
                let overlap = max_overlap.min(250);
                let src_shift = (overlap as f64 * pace).round() as u64;
                let (fade_out, fade_in) = asymmetric_overlap_fades(overlap);
                edl.segments[seg_index - 1].fade_out_ms =
                    edl.segments[seg_index - 1].fade_out_ms.max(fade_out);
                edl.segments[seg_index].dst_start_ms -= overlap;
                edl.segments[seg_index].track = alt_track;
                edl.segments[seg_index].fade_in_ms =
                    edl.segments[seg_index].fade_in_ms.max(fade_in);
                if single_track && alt_track == 1 {
                    edl.segments[seg_index].isolate_vocals = true;
                }
                if let EdlSegmentKind::Match { src_start_ms, .. } =
                    &mut edl.segments[seg_index].kind
                {
                    *src_start_ms = src_start_ms.saturating_sub(src_shift);
                }
                return Ok(true);
            }
        }
    }

    if prev_is_gap
        && seg_index >= 2
        && prev_dur < MAX_OVERLAP_MS
        && edl.segments[seg_index - 2].dst_end_ms == prev.dst_start_ms
        && matches!(edl.segments[seg_index - 2].kind, EdlSegmentKind::Match { .. })
    {
        let prev2 = &edl.segments[seg_index - 2];
        let prev2_dur = prev2.dst_end_ms.saturating_sub(prev2.dst_start_ms);
        let alt_track = 1_u8.saturating_sub(prev2.track);
        let alt_end = track_end_before(&edl.segments, seg_index - 1, alt_track);
        let alt_next_start = track_start_after(&edl.segments, seg_index, alt_track);
        if seg.dst_end_ms <= alt_next_start {
            let max_lead = MAX_OVERLAP_MS
                .min(prev_dur + prev2_dur.saturating_sub(100))
                .min(cut_ms.saturating_sub(alt_end))
                .min((*src_start_ms as f64 / pace) as u64);
            for lead in ((prev_dur + 20)..=max_lead).step_by(20) {
                let src_shift = (lead as f64 * pace).round() as u64;
                if let Some(candidate) = eff_start.checked_sub(src_shift)
                    && window
                        .rms(candidate, ONSET_SHOULDER_MS)
                        .is_some_and(|level| level <= onset_floor)
                {
                    let overlap_into_prev2 = lead - prev_dur;
                    let (fade_out, fade_in) = asymmetric_overlap_fades(overlap_into_prev2);
                    edl.segments[seg_index - 2].fade_out_ms =
                        edl.segments[seg_index - 2].fade_out_ms.max(fade_out);
                    edl.segments[seg_index].dst_start_ms -= lead;
                    edl.segments[seg_index].track = alt_track;
                    edl.segments[seg_index].fade_in_ms =
                        edl.segments[seg_index].fade_in_ms.max(fade_in);
                    if let EdlSegmentKind::Match { src_start_ms, .. } =
                        &mut edl.segments[seg_index].kind
                    {
                        *src_start_ms = src_start_ms.saturating_sub(src_shift);
                    }
                    edl.segments.remove(seg_index - 1);
                    return Ok(true);
                }
            }
            if prev_dur <= 120 && max_lead >= prev_dur + 160 {
                let lead = (prev_dur + 180).min(max_lead);
                let src_shift = (lead as f64 * pace).round() as u64;
                let (fade_out, fade_in) = asymmetric_overlap_fades(lead - prev_dur);
                edl.segments[seg_index - 2].fade_out_ms =
                    edl.segments[seg_index - 2].fade_out_ms.max(fade_out);
                edl.segments[seg_index].dst_start_ms -= lead;
                edl.segments[seg_index].track = alt_track;
                edl.segments[seg_index].fade_in_ms =
                    edl.segments[seg_index].fade_in_ms.max(fade_in);
                if single_track && alt_track == 1 {
                    edl.segments[seg_index].isolate_vocals = true;
                }
                if let EdlSegmentKind::Match { src_start_ms, .. } =
                    &mut edl.segments[seg_index].kind
                {
                    *src_start_ms = src_start_ms.saturating_sub(src_shift);
                }
                edl.segments.remove(seg_index - 1);
                return Ok(true);
            }
        }
    }

    if prev_is_gap {
        let forward_limit = safe_cut::MAX_OVERHANG_SEARCH_MS as u64;
        for shift in (20..=forward_limit).step_by(20) {
            let src_shift = (shift as f64 * pace).round() as u64;
            if edl.segments[seg_index].dst_start_ms + shift >= edl.segments[seg_index].dst_end_ms
                || *src_start_ms + src_shift >= *src_end_ms
            {
                break;
            }
            if let Some(level) = window.rms(eff_start + src_shift, ONSET_SHOULDER_MS)
                && level <= onset_floor
            {
                edl.segments[seg_index - 1].dst_end_ms += shift;
                edl.segments[seg_index].dst_start_ms += shift;
                if single_track && level > safe_cut::SINGLE_TRACK_PAUSE_RMS {
                    edl.segments[seg_index].fade_in_ms =
                        edl.segments[seg_index].fade_in_ms.max(60);
                }
                if let EdlSegmentKind::Match { src_start_ms, .. } = &mut edl.segments[seg_index].kind {
                    *src_start_ms += src_shift;
                }
                return Ok(true);
            }
        }
    }

    // Fallback: ask Whisper for exact first word start inside [cut_ms, cut_ms + 4_000].
    let win_end = (cut_ms + 4_000).min(seg.dst_end_ms);
    if prev_is_gap
        && let Ok(phrases) = transcribe_edl_phrases(job_dir, edl, cut_ms, win_end, model_dir).await
        && let Some(first) = phrases.first()
        && first.timing.start_ms > cut_ms
        && first.timing.start_ms - cut_ms <= 600
    {
        let shift = first.timing.start_ms - cut_ms;
        let src_shift = (shift as f64 * pace).round() as u64;
        if edl.segments[seg_index].dst_start_ms + shift < edl.segments[seg_index].dst_end_ms
            && *src_start_ms + src_shift < *src_end_ms
        {
            edl.segments[seg_index - 1].dst_end_ms += shift;
            edl.segments[seg_index].dst_start_ms += shift;
            if let EdlSegmentKind::Match { src_start_ms, .. } = &mut edl.segments[seg_index].kind {
                *src_start_ms += src_shift;
            }
            return Ok(true);
        }
    }

    if prev_is_gap
        && single_track
        && current_post <= safe_cut::SINGLE_TRACK_RELAXED_PAUSE_RMS
        && edl.segments[seg_index].fade_in_ms < 60
    {
        edl.segments[seg_index].fade_in_ms = 60;
        return Ok(true);
    }

    if prev_is_gap && single_track {
        let seg_snap = edl.segments[seg_index].clone();
        let seg_dur = seg_snap.dst_end_ms.saturating_sub(seg_snap.dst_start_ms);
        if seg_dur >= 3_500 && !seg_snap.isolate_vocals && (seg_snap.tempo_factor - 1.0).abs() <= 1e-4 {
            let candidate = cut_ms + 2_500;
            let split_at = snap_split_to_donor_pause(
                &seg_snap,
                candidate,
                seg_snap.dst_end_ms,
                &power,
                single_track,
                MIN_PHRASE_MS,
            );
            let _ = split_segment_at(&mut edl.segments, seg_index, split_at);
        }
        edl.segments[seg_index].isolate_vocals = true;
        edl.segments[seg_index].fade_in_ms = edl.segments[seg_index].fade_in_ms.max(160);
        return Ok(true);
    }

    let _ = JP_QUIET_SPEECH_RMS;
    Ok(false)
}

fn track_end_before(segments: &[EdlSegment], before_idx: usize, track: u8) -> u64 {
    segments[..before_idx]
        .iter()
        .filter(|seg| seg.track == track)
        .map(|seg| seg.dst_end_ms)
        .max()
        .unwrap_or(0)
}

fn track_start_after(segments: &[EdlSegment], after_idx: usize, track: u8) -> u64 {
    segments[after_idx + 1..]
        .iter()
        .filter(|seg| seg.track == track)
        .map(|seg| seg.dst_start_ms)
        .min()
        .unwrap_or(u64::MAX)
}

async fn cached_power(
    path: &Path,
    options: &CalibrationOptions,
    cache: &mut BTreeMap<PathBuf, (Arc<Vec<f64>>, bool)>,
) -> Result<(Arc<Vec<f64>>, bool)> {
    if let Some(found) = cache.get(path) {
        return Ok(found.clone());
    }
    let loaded = load_donor_power(path, options).await?;
    cache.insert(path.to_path_buf(), loaded.clone());
    Ok(loaded)
}

fn pick_phrase_split(
    seg: &EdlSegment,
    phrases: &[Phrase],
    cut_ms: u64,
    min_target_dur: u64,
) -> Option<u64> {
    let seg_dur = cut_ms.saturating_sub(seg.dst_start_ms);
    if seg_dur <= min_target_dur.saturating_add(MIN_PHRASE_MS) {
        return None;
    }
    let min_split = seg.dst_start_ms.saturating_add(MIN_PHRASE_MS);
    let max_split = cut_ms.saturating_sub(min_target_dur.max(MIN_PHRASE_MS));
    if min_split > max_split {
        return None;
    }
    let candidate = phrases
        .iter()
        .rev()
        .find(|phrase| phrase.timing.start_ms <= max_split)
        .map(|phrase| phrase.timing.start_ms)
        .unwrap_or_else(|| cut_ms.saturating_sub(min_target_dur.max(3_000)));
    Some(candidate.clamp(min_split, max_split))
}

fn snap_split_to_donor_pause(
    seg: &EdlSegment,
    candidate_dst: u64,
    cut_ms: u64,
    power: &Arc<Vec<f64>>,
    single_track: bool,
    min_target_dur: u64,
) -> u64 {
    let EdlSegmentKind::Match {
        src_start_ms,
        src_end_ms,
        manual_offset_ms,
        ..
    } = seg.kind
    else {
        return candidate_dst;
    };
    let pace = (src_end_ms - src_start_ms) as f64 / (seg.dst_end_ms - seg.dst_start_ms) as f64;
    let window = AudioWindow {
        start_ms: 0,
        power: Arc::clone(power),
    };
    let floor = if single_track {
        safe_cut::SINGLE_TRACK_PAUSE_RMS
    } else {
        ONSET_SILENCE_RMS
    };
    let min_dst = seg.dst_start_ms.saturating_add(MIN_PHRASE_MS);
    let max_dst = cut_ms.saturating_sub(min_target_dur.max(MIN_PHRASE_MS));
    for offset in std::iter::once(0_i64)
        .chain((1..=120).flat_map(|hop| [-hop * 10, hop * 10]))
    {
        let Some(dst) = candidate_dst.checked_add_signed(offset) else {
            continue;
        };
        if dst < min_dst || dst > max_dst {
            continue;
        }
        let eff_src = (src_start_ms as f64
            + manual_offset_ms.unwrap_or_default() as f64
            + (dst - seg.dst_start_ms) as f64 * pace)
            .round() as i64;
        if let Some(pre) = eff_src
            .checked_sub(ONSET_SHOULDER_MS as i64)
            .and_then(|start| u64::try_from(start).ok())
            .and_then(|start| window.rms(start, ONSET_SHOULDER_MS))
            && let Some(post) = u64::try_from(eff_src)
                .ok()
                .and_then(|start| window.rms(start, ONSET_SHOULDER_MS))
            && pre <= floor
            && post <= floor
        {
            return dst;
        }
    }
    candidate_dst
}

fn split_segment_at(segments: &mut Vec<EdlSegment>, index: usize, split_dst_ms: u64) -> bool {
    let original = &segments[index];
    if split_dst_ms <= original.dst_start_ms || split_dst_ms >= original.dst_end_ms {
        return false;
    }
    let EdlSegmentKind::Match {
        donor_file,
        src_start_ms,
        src_end_ms,
        confidence,
        avg_hamming,
        manual_offset_ms,
    } = &original.kind
    else {
        return false;
    };
    let pace = (*src_end_ms - *src_start_ms) as f64
        / (original.dst_end_ms - original.dst_start_ms) as f64;
    let src_split = src_start_ms
        .saturating_add(((split_dst_ms - original.dst_start_ms) as f64 * pace).round() as u64);
    if src_split <= *src_start_ms || src_split >= *src_end_ms {
        return false;
    }

    let mut left = original.clone();
    left.dst_end_ms = split_dst_ms;
    left.fade_out_ms = 0;
    left.l_cut_tail_ms = 0;
    if let EdlSegmentKind::Match { src_end_ms, .. } = &mut left.kind {
        *src_end_ms = src_split;
    }

    let mut right = original.clone();
    right.dst_start_ms = split_dst_ms;
    right.fade_in_ms = 0;
    right.kind = EdlSegmentKind::Match {
        donor_file: donor_file.clone(),
        src_start_ms: src_split,
        src_end_ms: *src_end_ms,
        confidence: *confidence,
        avg_hamming: *avg_hamming,
        manual_offset_ms: *manual_offset_ms,
    };

    segments[index] = left;
    segments.insert(index + 1, right);
    true
}

fn gap_fallback_overhang(
    pre_rms: Option<f64>,
    next_gap_dur: Option<u64>,
    max_l_cut_ms: u64,
) -> Option<u64> {
    let pre = pre_rms.filter(|rms| *rms > ONSET_SILENCE_RMS)?;
    let _ = pre;
    let gap = next_gap_dur?;
    if gap >= 120 {
        Some(gap.min(300).min(max_l_cut_ms)).filter(|ms| *ms >= 100)
    } else if gap > 0 {
        Some(200.min(max_l_cut_ms.max(200))).filter(|ms| *ms >= 100)
    } else {
        None
    }
}

fn min_split_duration_for_overhang(planned_overhang: Option<u64>, max_auto_stretch: f64) -> u64 {
    let max_stretch_rate = (max_auto_stretch - 1.0).clamp(0.02, 0.25);
    planned_overhang
        .map(|ms| ((ms as f64 / max_stretch_rate).ceil() as u64).saturating_add(300))
        .unwrap_or(MIN_PHRASE_MS)
        .max(MIN_PHRASE_MS)
}

fn last_phrase_caption(phrases: &[Phrase], from_ms: u64) -> Option<String> {
    let joined: Vec<&str> = phrases
        .iter()
        .filter(|phrase| phrase.timing.end_ms > from_ms)
        .map(|phrase| phrase.timing.text.as_str())
        .collect();
    (!joined.is_empty()).then(|| joined.join(" "))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_segment_at_preserves_exact_source_and_destination_continuity() {
        let mut segments = vec![EdlSegment::new(
            10_000,
            30_000,
            EdlSegmentKind::Match {
                donor_file: "donor.mkv".into(),
                src_start_ms: 50_000,
                src_end_ms: 70_000,
                confidence: 0.95,
                avg_hamming: 1.5,
                manual_offset_ms: None,
            },
        )];
        assert!(split_segment_at(&mut segments, 0, 27_500));
        assert_eq!(segments.len(), 2);
        assert_eq!((segments[0].dst_start_ms, segments[0].dst_end_ms), (10_000, 27_500));
        assert_eq!((segments[1].dst_start_ms, segments[1].dst_end_ms), (27_500, 30_000));
        let EdlSegmentKind::Match { src_end_ms, .. } = segments[0].kind else {
            panic!();
        };
        let EdlSegmentKind::Match { src_start_ms, .. } = segments[1].kind else {
            panic!();
        };
        assert_eq!(src_end_ms, 67_500);
        assert_eq!(src_start_ms, 67_500);
    }

    #[test]
    fn gap_fallback_handles_micro_gaps_and_sizes_min_split_before_phrase_split() {
        assert_eq!(gap_fallback_overhang(Some(0.09), Some(37), 450), Some(200));
        assert_eq!(gap_fallback_overhang(Some(0.067), Some(2_496), 450), Some(300));
        assert_eq!(gap_fallback_overhang(Some(0.01), Some(2_496), 450), None);
        let min_dur = min_split_duration_for_overhang(Some(300), 1.13);
        assert!(min_dur >= 2_608, "expected >= 2608 ms for 300 ms tail, got {min_dur}");
    }
}
