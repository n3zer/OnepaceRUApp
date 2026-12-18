//! Refine internal EDL cuts against Russian audio and embedded subtitle cues.

use std::{collections::BTreeMap, io, path::{Path, PathBuf}, sync::Arc};

use core_types::{Edl, EdlSegment, EdlSegmentKind};
use serde::{Deserialize, Serialize};
use tokio::fs;

use crate::{CalibrationError, CalibrationOptions, media, signal::SAMPLE_RATE};

pub const SAFE_CUT_EDL_FILE: &str = "edl_safe_cut.json";
pub const SAFE_CUT_QA_FILE: &str = "safe_cut_qa.json";
const SEARCH_MS: i64 = 400;
const HOP_MS: i64 = 10;
const SHOULDER_MS: i64 = 50;
const SILENCE_RMS: f64 = 0.025;
pub(crate) const SINGLE_TRACK_PAUSE_RMS: f64 = 0.042;
pub(crate) const SINGLE_TRACK_RELAXED_PAUSE_RMS: f64 = 0.065;
pub(crate) const MAX_OVERHANG_SEARCH_MS: i64 = 1_200;
const AUTO_STRETCH_MIN: f64 = 1.04;
const DEFAULT_AUTO_STRETCH_MAX: f64 = 1.13;
const LCUT_MIN_MS: u64 = 100;
const DEFAULT_LCUT_MAX_MS: u64 = 450;
pub(crate) const MAX_OVERLAP_MS: u64 = 650;
const OVERLAP_MIN_MS: u64 = 60;
const MIN_REMAINING_CLIP_MS: u64 = 100;
const MILD_STRETCH_MIN: f64 = 1.05;
pub(crate) const JP_QUIET_SPEECH_RMS: f64 = 0.035;

#[derive(Debug, Serialize, Deserialize)]
pub struct CutAssessment {
    pub original_ms: u64,
    pub refined_ms: u64,
    /// Linear full-scale RMS on the outgoing and incoming sides, respectively.
    /// A gap contributes silence. Missing donor samples produce `None`.
    pub pre_rms_50ms: Option<f64>,
    pub post_rms_50ms: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub issue: Option<CutIssue>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct CutIssue {
    pub code: CutIssueCode,
    pub reason: RiskReason,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum CutIssueCode {
    RiskyCut,
}

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum RiskReason {
    SpeechEnergyAtCut,
    SubtitleCollision,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct SafeCutReport {
    pub risky_cuts: usize,
    pub cuts: Vec<CutAssessment>,
}

/// Read an EDL and publish its refined copy and QA report in `output_dir`.
pub async fn refine_edl_file(
    edl_path: &Path,
    one_pace: &Path,
    output_dir: &Path,
    options: &CalibrationOptions,
) -> Result<SafeCutReport, CalibrationError> {
    let edl = serde_json::from_slice(&fs::read(edl_path).await?)?;
    let (refined, report) = refine_cuts(&edl, one_pace, options).await?;
    let edl_json = serde_json::to_vec_pretty(&refined)?;
    let report_json = serde_json::to_vec_pretty(&report)?;
    fs::create_dir_all(output_dir).await?;
    media::publish(&output_dir.join(SAFE_CUT_EDL_FILE), &edl_json)?;
    media::publish(&output_dir.join(SAFE_CUT_QA_FILE), &report_json)?;
    Ok(report)
}

/// Check each shared segment boundary adjacent to a matched span. Both sides
/// move together, and signed manual offsets remain on the refined EDL so a
/// downstream audio reader uses the same effective donor timestamps.
pub async fn refine_cuts(
    edl: &Edl,
    one_pace: &Path,
    options: &CalibrationOptions,
) -> Result<(Edl, SafeCutReport), CalibrationError> {
    refine_cuts_with_fixed_boundaries(edl, one_pace, options, &Default::default()).await
}

/// Assess manual cuts at their exact EDL boundaries without snapping them.
/// Each fixed index identifies the segment immediately before the cut.
pub async fn refine_cuts_with_fixed_boundaries(
    edl: &Edl,
    one_pace: &Path,
    options: &CalibrationOptions,
    fixed: &std::collections::BTreeSet<usize>,
) -> Result<(Edl, SafeCutReport), CalibrationError> {
    validate(edl)?;
    let mut refined = edl.clone();
    let mut cuts = Vec::new();
    let mut donors = BTreeMap::new();
    let mut cues = None;
    let mut reference_audio: Option<(f64, u32)> = None;

    for index in 0..refined.segments.len().saturating_sub(1) {
        let left_snap = refined.segments[index].clone();
        let right_snap = refined.segments[index + 1].clone();
        if left_snap.track != right_snap.track && left_snap.dst_end_ms > right_snap.dst_start_ms {
            continue;
        }
        let cut = left_snap.dst_end_ms;
        if cut != right_snap.dst_start_ms {
            continue;
        }
        let outgoing = DonorEdge::new(&left_snap, cut);
        let incoming = DonorEdge::new(&right_snap, cut);
        if outgoing.is_none() && incoming.is_none() {
            continue;
        }
        if cues.is_none() {
            cues = Some(subtitle_cues(one_pace, options).await?);
        }

        let before = load_side(outgoing, &mut donors, options).await?;
        let after = load_side(incoming, &mut donors, options).await?;
        let single_track = before.as_ref().is_some_and(|side| side.2);
        let single_track_after = after.as_ref().is_some_and(|side| side.2);
        let min_right_start = track_end_before(&refined.segments[..index], right_snap.track);
        let alt_track = 1_u8.saturating_sub(left_snap.track);
        let alt_next_start = refined.segments[index + 2..]
            .iter()
            .filter(|seg| seg.track == alt_track)
            .map(|seg| seg.dst_start_ms)
            .min()
            .unwrap_or(u64::MAX);
        let alt_track_end = if right_snap.dst_end_ms <= alt_next_start {
            track_end_before(&refined.segments[..index], alt_track)
        } else {
            u64::MAX
        };
        let (left, right) = refined.segments.split_at_mut(index + 1);
        let snap = !fixed.contains(&index);
        let mut assessment = refine_boundary_with_recovery_bounds(
            &mut left[index],
            &mut right[0],
            &before,
            &after,
            cues.as_deref().unwrap_or_default(),
            snap,
            single_track,
            single_track_after,
            None,
            min_right_start,
            alt_track_end,
            DEFAULT_AUTO_STRETCH_MAX,
        );
        if snap && assessment.issue.is_some() && left[index].l_cut_tail_ms == 0 {
            if let Some(overhang_ms) = measure_speech_overhang(&before) {
                let tail_window = overhang_ms.clamp(LCUT_MIN_MS, DEFAULT_LCUT_MAX_MS);
                if reference_audio.is_none() {
                    if let Ok(ref_media) = media::probe(one_pace, options).await
                        && let Ok(stream) =
                            ref_media.reference(one_pace, options.reference_japanese_stream)
                    {
                        reference_audio = Some((ref_media.origin_ms, stream));
                    }
                }
                let jp_speech_rms = match reference_audio {
                    Some((origin, stream)) => media::speech_band_rms(
                        one_pace,
                        origin,
                        stream,
                        cut as f64,
                        tail_window as f64,
                        options,
                    )
                    .await
                    .ok()
                    .flatten(),
                    None => None,
                };
                if apply_speech_recovery(
                    &mut left[index],
                    overhang_ms,
                    &before,
                    single_track,
                    jp_speech_rms,
                ) {
                    assessment.issue = None;
                }
            }
        }
        cuts.push(assessment);
    }

    let risky_cuts = cuts.iter().filter(|cut| cut.issue.is_some()).count();
    Ok((refined, SafeCutReport { risky_cuts, cuts }))
}

pub(super) fn validate(edl: &Edl) -> Result<(), CalibrationError> {
    if edl.first_invalid_segment().is_some() {
        return Err(CalibrationError::InvalidEdl);
    }
    Ok(())
}

#[derive(Clone, Copy)]
pub(crate) struct DonorEdge<'a> {
    path: &'a Path,
    nominal_ms: u64,
    manual_ms: i64,
    pace: f64,
}

impl<'a> DonorEdge<'a> {
    pub(crate) fn new(segment: &'a EdlSegment, cut: u64) -> Option<Self> {
        let EdlSegmentKind::Match {
            donor_file,
            src_start_ms,
            src_end_ms,
            manual_offset_ms,
            ..
        } = &segment.kind
        else {
            return None;
        };
        let natural_pace =
            (src_end_ms - src_start_ms) as f64 / (segment.dst_end_ms - segment.dst_start_ms) as f64;
        let tempo = segment.clamped_tempo_factor();
        Some(Self {
            path: donor_file,
            nominal_ms: if cut == segment.dst_start_ms {
                *src_start_ms
            } else {
                *src_end_ms
            },
            manual_ms: manual_offset_ms.unwrap_or_default(),
            pace: if (tempo - 1.0).abs() > 1e-9 {
                tempo
            } else {
                natural_pace
            },
        })
    }

    pub(crate) fn nominal_at(self, delta_ms: i64) -> Option<u64> {
        self.nominal_ms
            .checked_add_signed((delta_ms as f64 * self.pace).round() as i64)
    }

    pub(crate) fn effective_at(self, delta_ms: i64) -> Option<u64> {
        self.nominal_at(delta_ms)?
            .checked_add_signed(self.manual_ms)
    }
}

pub(crate) struct AudioWindow {
    pub start_ms: u64,
    pub power: Arc<Vec<f64>>,
}

impl AudioWindow {
    pub(crate) fn rms(&self, start_ms: u64, duration_ms: u64) -> Option<f64> {
        let start = usize::try_from(start_ms.checked_sub(self.start_ms)?).ok()?;
        let length = usize::try_from(duration_ms).ok()?;
        let power = self.power.get(start.checked_add(length)?)? - self.power.get(start)?;
        Some((power.max(0.0) / length as f64).sqrt())
    }
}

pub(crate) type AudioSide<'a> = Option<(DonorEdge<'a>, AudioWindow, bool)>;

pub(crate) async fn load_donor_power(
    path: &Path,
    options: &CalibrationOptions,
) -> Result<(Arc<Vec<f64>>, bool), CalibrationError> {
    let media = media::probe(path, options).await?;
    let explicit = options.donor_streams.get(path).copied().unwrap_or_default();
    let (_, stream) = media.donor(path, explicit)?;
    let single_track = media.has_single_audio_track();
    let pcm = media::decoded_pcm(path, stream, SAMPLE_RATE as u32, media.origin_ms, options).await?;
    let power = tokio::task::spawn_blocking(move || Arc::new(pcm.millisecond_power()))
        .await
        .map_err(std::io::Error::other)?;
    Ok((power, single_track))
}

async fn load_side<'a>(
    edge: Option<DonorEdge<'a>>,
    donors: &mut BTreeMap<PathBuf, (Arc<Vec<f64>>, bool)>,
    options: &CalibrationOptions,
) -> Result<AudioSide<'a>, CalibrationError> {
    let Some(edge) = edge else { return Ok(None) };
    let (power, single_track) = match donors.get(edge.path) {
        Some(cached) => cached.clone(),
        None => {
            let loaded = load_donor_power(edge.path, options).await?;
            donors.insert(edge.path.to_path_buf(), loaded.clone());
            loaded
        }
    };
    Ok(Some((edge, AudioWindow { start_ms: 0, power }, single_track)))
}

/// RMS is measured in donor milliseconds at the effective (offset-adjusted) edge.
fn rms(side: &AudioSide<'_>, delta: i64, start: i64, duration: i64) -> Option<f64> {
    let Some((edge, pcm, _)) = side else {
        return Some(0.0);
    };
    let position = edge.effective_at(delta)?.checked_add_signed(start)?;
    pcm.rms(position, duration as u64)
}

fn quiet(before: &AudioSide<'_>, after: &AudioSide<'_>, delta: i64) -> bool {
    let half = SHOULDER_MS / 2;
    let before_floor = if before.as_ref().is_some_and(|side| side.2) {
        SINGLE_TRACK_PAUSE_RMS
    } else {
        SILENCE_RMS
    };
    let after_floor = if after.as_ref().is_some_and(|side| side.2) {
        SINGLE_TRACK_PAUSE_RMS
    } else {
        SILENCE_RMS
    };
    rms(before, delta, -SHOULDER_MS, SHOULDER_MS).is_some_and(|level| level <= before_floor)
        && rms(before, delta, -half, half).is_some_and(|level| level <= before_floor)
        && rms(after, delta, 0, SHOULDER_MS).is_some_and(|level| level <= after_floor)
        && rms(after, delta, 0, half).is_some_and(|level| level <= after_floor)
}

fn source_edge(side: &AudioSide<'_>, delta: i64) -> Option<u64> {
    side.as_ref()?.0.nominal_at(delta)
}

pub(crate) fn measure_speech_overhang(before: &AudioSide<'_>) -> Option<u64> {
    let pre = rms(before, 0, -SHOULDER_MS, SHOULDER_MS)?;
    if pre <= SILENCE_RMS {
        return None;
    }
    for offset in (HOP_MS..=MAX_OVERHANG_SEARCH_MS).step_by(HOP_MS as usize) {
        if rms(before, offset, 0, SHOULDER_MS).is_some_and(|level| level <= SILENCE_RMS) {
            return Some(offset as u64);
        }
    }
    if before.as_ref().is_some_and(|side| side.2) && pre >= 0.08 {
        let ceiling = if pre >= 0.12 {
            SINGLE_TRACK_RELAXED_PAUSE_RMS
        } else {
            SINGLE_TRACK_PAUSE_RMS
        };
        let floor = (pre * 0.40).clamp(SILENCE_RMS, ceiling);
        for offset in (HOP_MS..=MAX_OVERHANG_SEARCH_MS).step_by(HOP_MS as usize) {
            if rms(before, offset, 0, SHOULDER_MS).is_some_and(|level| level <= floor) {
                return Some(offset as u64);
            }
        }
    }
    None
}

fn track_end_before(segments: &[EdlSegment], track: u8) -> u64 {
    segments
        .iter()
        .filter(|seg| seg.track == track)
        .map(|seg| seg.dst_end_ms)
        .max()
        .unwrap_or(0)
}

pub(crate) fn asymmetric_overlap_fades(overlap_ms: u64) -> (u64, u64) {
    let clamped = overlap_ms.max(1);
    let fade_out_ms = (clamped * 2 / 3).clamp(60, 240).min(clamped);
    let fade_in_ms = (clamped / 3).clamp(25, 80).min(clamped);
    (fade_out_ms, fade_in_ms)
}

pub(crate) fn measure_speech_onset_lead(after: &AudioSide<'_>, single_track: bool) -> Option<u64> {
    let post = rms(after, 0, 0, SHOULDER_MS)?;
    if post <= SILENCE_RMS {
        return None;
    }
    for offset in (HOP_MS..=MAX_OVERLAP_MS as i64).step_by(HOP_MS as usize) {
        if rms(after, -offset, -SHOULDER_MS, SHOULDER_MS).is_some_and(|level| level <= SILENCE_RMS) {
            return Some(offset as u64);
        }
    }
    if single_track && post >= 0.08 {
        let floor = (post * 0.45).clamp(SILENCE_RMS, SINGLE_TRACK_PAUSE_RMS);
        for offset in (HOP_MS..=MAX_OVERLAP_MS as i64).step_by(HOP_MS as usize) {
            if rms(after, -offset, -SHOULDER_MS, SHOULDER_MS).is_some_and(|level| level <= floor) {
                return Some(offset as u64);
            }
        }
    }
    None
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn apply_cross_track_overlap(
    left: &mut EdlSegment,
    right: &mut EdlSegment,
    overhang_ms: Option<u64>,
    before: &AudioSide<'_>,
    after: &AudioSide<'_>,
    single_track_left: bool,
    single_track_after: bool,
    max_auto_stretch: f64,
    alt_track_end: u64,
) -> bool {
    if !matches!(left.kind, EdlSegmentKind::Match { .. })
        || !matches!(right.kind, EdlSegmentKind::Match { .. })
        || left.dst_end_ms != right.dst_start_ms
    {
        return false;
    }
    let alt_track = 1_u8.saturating_sub(left.track);
    let left_dur = left.dst_end_ms.saturating_sub(left.dst_start_ms);
    let right_dur = right.dst_end_ms.saturating_sub(right.dst_start_ms);

    if let Some(oh) = overhang_ms
        && let Some((edge_left, _, _)) = before
        && alt_track_end <= right.dst_start_ms
    {
        let max_overlap = MAX_OVERLAP_MS.min(right_dur.saturating_sub(MIN_REMAINING_CLIP_MS));
        if max_overlap >= OVERLAP_MIN_MS && oh >= OVERLAP_MIN_MS {
            if oh <= max_overlap {
                if let Some(new_src_end) = edge_left.nominal_at(oh as i64) {
                    left.dst_end_ms += oh;
                    if let EdlSegmentKind::Match { src_end_ms, .. } = &mut left.kind {
                        *src_end_ms = new_src_end;
                    }
                    let (fade_out, fade_in) = asymmetric_overlap_fades(oh);
                    left.fade_out_ms = left.fade_out_ms.max(fade_out);
                    right.track = alt_track;
                    right.fade_in_ms = right.fade_in_ms.max(fade_in);
                    if single_track_left && left.track == 1 {
                        left.isolate_vocals = true;
                    }
                    return true;
                }
            } else if left_dur > 0 {
                let max_stretch = max_auto_stretch.clamp(AUTO_STRETCH_MIN, core_types::MAX_SEGMENT_TEMPO);
                let stretch = ((left_dur + oh - max_overlap) as f64 / left_dur as f64)
                    .clamp(1.002, max_stretch);
                let absorbed = ((stretch - 1.0) * left_dur as f64).round() as u64;
                let tail = oh.saturating_sub(absorbed);
                if (OVERLAP_MIN_MS..=max_overlap).contains(&tail)
                    && let Some(new_src_end) = edge_left.nominal_at((absorbed + tail) as i64)
                {
                    left.tempo_factor = core_types::clamp_segment_tempo(stretch);
                    left.dst_end_ms += tail;
                    if let EdlSegmentKind::Match { src_end_ms, .. } = &mut left.kind {
                        *src_end_ms = new_src_end;
                    }
                    let (fade_out, fade_in) = asymmetric_overlap_fades(tail);
                    left.fade_out_ms = left.fade_out_ms.max(fade_out);
                    right.track = alt_track;
                    right.fade_in_ms = right.fade_in_ms.max(fade_in);
                    if single_track_left {
                        left.isolate_vocals = true;
                    }
                    return true;
                }
            }
        }
    }

    if let Some((edge_right, _, _)) = after
        && let Some(lead_ms) = measure_speech_onset_lead(after, single_track_after)
        && lead_ms >= OVERLAP_MIN_MS
        && lead_ms < left_dur.saturating_sub(MIN_REMAINING_CLIP_MS)
        && let Some(new_dst_start) = right.dst_start_ms.checked_sub(lead_ms)
        && alt_track_end <= new_dst_start
        && let Some(new_src_start) = edge_right.nominal_at(-(lead_ms as i64))
    {
        right.dst_start_ms = new_dst_start;
        if let EdlSegmentKind::Match { src_start_ms, .. } = &mut right.kind {
            *src_start_ms = new_src_start;
        }
        let (fade_out, fade_in) = asymmetric_overlap_fades(lead_ms);
        left.fade_out_ms = left.fade_out_ms.max(fade_out);
        right.track = alt_track;
        right.fade_in_ms = right.fade_in_ms.max(fade_in);
        return true;
    }

    false
}

pub(crate) fn apply_speech_recovery(
    left: &mut EdlSegment,
    overhang_ms: u64,
    before: &AudioSide<'_>,
    single_track: bool,
    jp_speech_rms: Option<f64>,
) -> bool {
    apply_speech_recovery_with_limits(
        left,
        overhang_ms,
        before,
        single_track,
        jp_speech_rms,
        DEFAULT_AUTO_STRETCH_MAX,
        DEFAULT_LCUT_MAX_MS,
    )
}

pub(crate) fn apply_speech_recovery_with_limits(
    left: &mut EdlSegment,
    overhang_ms: u64,
    before: &AudioSide<'_>,
    single_track: bool,
    jp_speech_rms: Option<f64>,
    max_auto_stretch: f64,
    max_l_cut_ms: u64,
) -> bool {
    let Some((edge, _, _)) = before else {
        return false;
    };
    let left_dur = left.dst_end_ms.saturating_sub(left.dst_start_ms);
    if left_dur == 0 || overhang_ms == 0 {
        return false;
    }
    let Some(new_src_end) = edge.nominal_at(overhang_ms as i64) else {
        return false;
    };
    let max_stretch = max_auto_stretch.clamp(AUTO_STRETCH_MIN, core_types::MAX_SEGMENT_TEMPO);
    let required_tempo = (left_dur + overhang_ms) as f64 / left_dur as f64;
    if (AUTO_STRETCH_MIN..=max_stretch).contains(&required_tempo) {
        left.tempo_factor = core_types::clamp_segment_tempo(required_tempo);
        if single_track {
            left.isolate_vocals = true;
        }
        if let EdlSegmentKind::Match { src_end_ms, .. } = &mut left.kind {
            *src_end_ms = new_src_end;
        }
        return true;
    }

    let pre_rms = rms(before, 0, -SHOULDER_MS, SHOULDER_MS).unwrap_or(0.0);
    let quiet_jp = jp_speech_rms.is_some_and(|level| {
        level <= JP_QUIET_SPEECH_RMS || (pre_rms >= 0.12 && level <= 0.055)
    });
    if quiet_jp && max_l_cut_ms >= LCUT_MIN_MS && (LCUT_MIN_MS..=max_l_cut_ms).contains(&overhang_ms)
    {
        left.l_cut_tail_ms = overhang_ms;
        left.isolate_vocals = true;
        return true;
    }

    // Tiny (<4%) tails or non-quiet-JP short overhangs can absorb cleanly with mild stretch.
    if (1.0005..AUTO_STRETCH_MIN).contains(&required_tempo) {
        left.tempo_factor = core_types::clamp_segment_tempo(required_tempo);
        if single_track {
            left.isolate_vocals = true;
        }
        if let EdlSegmentKind::Match { src_end_ms, .. } = &mut left.kind {
            *src_end_ms = new_src_end;
        }
        return true;
    }

    if !quiet_jp || max_l_cut_ms < LCUT_MIN_MS {
        return false;
    }

    if overhang_ms > max_l_cut_ms {
        let stretch = ((left_dur + overhang_ms - max_l_cut_ms) as f64 / left_dur as f64)
            .clamp(MILD_STRETCH_MIN, max_stretch);
        let absorbed = ((stretch - 1.0) * left_dur as f64).round() as u64;
        let tail = overhang_ms.saturating_sub(absorbed).min(max_l_cut_ms);
        if tail >= LCUT_MIN_MS {
            left.tempo_factor = core_types::clamp_segment_tempo(stretch);
            left.l_cut_tail_ms = tail;
            left.isolate_vocals = true;
            if overhang_ms > absorbed.saturating_add(max_l_cut_ms) {
                left.fade_out_ms = left.fade_out_ms.max(160);
            }
            if let EdlSegmentKind::Match { src_end_ms, .. } = &mut left.kind
                && let Some(stretched_end) = edge.nominal_at(absorbed as i64)
            {
                *src_end_ms = stretched_end;
            }
            return true;
        }
    }
    false
}

#[cfg(test)]
fn refine_boundary(
    left: &mut EdlSegment,
    right: &mut EdlSegment,
    before: &AudioSide<'_>,
    after: &AudioSide<'_>,
    cues: &[SubtitleCue],
    snap: bool,
) -> CutAssessment {
    refine_boundary_with_recovery(left, right, before, after, cues, snap, false, None)
}

#[cfg(test)]
fn refine_boundary_with_recovery(
    left: &mut EdlSegment,
    right: &mut EdlSegment,
    before: &AudioSide<'_>,
    after: &AudioSide<'_>,
    cues: &[SubtitleCue],
    snap: bool,
    single_track: bool,
    jp_speech_rms: Option<f64>,
) -> CutAssessment {
    let single_track_after = after.as_ref().is_some_and(|side| side.2);
    refine_boundary_with_recovery_bounds(
        left,
        right,
        before,
        after,
        cues,
        snap,
        single_track,
        single_track_after,
        jp_speech_rms,
        0,
        0,
        DEFAULT_AUTO_STRETCH_MAX,
    )
}

#[allow(clippy::too_many_arguments)]
fn refine_boundary_with_recovery_bounds(
    left: &mut EdlSegment,
    right: &mut EdlSegment,
    before: &AudioSide<'_>,
    after: &AudioSide<'_>,
    cues: &[SubtitleCue],
    snap: bool,
    single_track: bool,
    single_track_after: bool,
    jp_speech_rms: Option<f64>,
    min_right_start: u64,
    alt_track_end: u64,
    max_auto_stretch: f64,
) -> CutAssessment {
    let cut = left.dst_end_ms;
    let post_phrase_floor = if single_track {
        SINGLE_TRACK_RELAXED_PAUSE_RMS
    } else {
        SILENCE_RMS
    };
    let after_floor = if single_track_after {
        SINGLE_TRACK_RELAXED_PAUSE_RMS
    } else {
        SILENCE_RMS
    };
    let isolated_stretch_pause = left.isolate_vocals
        && left.tempo_factor >= 1.0005
        && rms(before, 0, 0, SHOULDER_MS).is_some_and(|level| level <= post_phrase_floor)
        && rms(after, 0, 0, SHOULDER_MS).is_some_and(|level| level <= after_floor);
    // Splits inserted solely to isolate a phrase-level tail (tempo stretch, L-cut, or vocal isolation) have zero source jump.
    let tempo_split = (left.clamped_tempo_factor() - right.clamped_tempo_factor()).abs() > 1e-4;
    let isolated_tail_split = left.isolate_vocals != right.isolate_vocals
        || (right.isolate_vocals && (right.l_cut_tail_ms > 0 || right.fade_out_ms >= 120));
    let contiguous_donor_split = (tempo_split || isolated_tail_split)
        && left.track == right.track
        && left.dst_end_ms == right.dst_start_ms
        && matches!(
            (&left.kind, &right.kind),
            (
                EdlSegmentKind::Match {
                    donor_file: ld,
                    src_end_ms: l_end,
                    manual_offset_ms: lm,
                    ..
                },
                EdlSegmentKind::Match {
                    donor_file: rd,
                    src_start_ms: r_start,
                    manual_offset_ms: rm,
                    ..
                },
            ) if ld == rd && lm == rm && l_end.abs_diff(*r_start) <= 2
        );
    let faded_isolated_gap_tail = left.isolate_vocals
        && left.fade_out_ms >= 120
        && matches!(right.kind, EdlSegmentKind::Gap);
    let faded_single_track_gap_entry = single_track_after
        && matches!(left.kind, EdlSegmentKind::Gap)
        && right.fade_in_ms >= 40
        && rms(after, 0, 0, SHOULDER_MS)
            .is_some_and(|level| level <= SINGLE_TRACK_RELAXED_PAUSE_RMS);
    let faded_isolated_gap_entry = matches!(left.kind, EdlSegmentKind::Gap)
        && right.isolate_vocals
        && right.fade_in_ms >= 120;
    if left.l_cut_tail_ms > 0
        || isolated_stretch_pause
        || contiguous_donor_split
        || faded_isolated_gap_tail
        || faded_single_track_gap_entry
        || faded_isolated_gap_entry
    {
        return CutAssessment {
            original_ms: cut,
            refined_ms: cut,
            pre_rms_50ms: rms(before, 0, -SHOULDER_MS, SHOULDER_MS),
            post_rms_50ms: rms(after, 0, 0, SHOULDER_MS),
            issue: None,
        };
    }
    let mut subtitle_free = false;
    let mut blocked_pause = false;
    let mut chosen = None;
    let search_hops = if snap { SEARCH_MS / HOP_MS } else { 0 };
    let shifts =
        std::iter::once(0).chain((1..=search_hops).flat_map(|hop| [-hop * HOP_MS, hop * HOP_MS]));
    for delta in shifts {
        let Some(candidate) = cut.checked_add_signed(delta) else {
            continue;
        };
        if candidate <= left.dst_start_ms
            || candidate >= right.dst_end_ms
            || candidate < min_right_start
        {
            continue;
        }
        if let EdlSegmentKind::Match { src_start_ms, .. } = &left.kind {
            if source_edge(before, delta).is_none_or(|edge| edge <= *src_start_ms) {
                continue;
            }
        }
        if let EdlSegmentKind::Match { src_end_ms, .. } = &right.kind {
            if source_edge(after, delta).is_none_or(|edge| edge >= *src_end_ms) {
                continue;
            }
        }
        let collision = cues.iter().any(|cue| cue.splits_at(candidate));
        let pause = quiet(before, after, delta);
        subtitle_free |= !collision;
        blocked_pause |= collision && pause;
        if pause && !collision {
            chosen = Some((candidate, delta));
            break;
        }
    }

    if let Some((candidate, delta)) = chosen {
        left.dst_end_ms = candidate;
        right.dst_start_ms = candidate;
        if let EdlSegmentKind::Match { src_end_ms, .. } = &mut left.kind {
            *src_end_ms = source_edge(before, delta).expect("candidate passed outgoing bounds");
        }
        if let EdlSegmentKind::Match { src_start_ms, .. } = &mut right.kind {
            *src_start_ms = source_edge(after, delta).expect("candidate passed incoming bounds");
        }
    }
    let (refined_ms, delta) = chosen.unwrap_or((cut, 0));
    let mut issue = chosen.is_none().then_some(CutIssue {
        code: CutIssueCode::RiskyCut,
        reason: if blocked_pause || !subtitle_free {
            RiskReason::SubtitleCollision
        } else {
            RiskReason::SpeechEnergyAtCut
        },
    });
    if snap && issue.is_some() {
        let overhang_ms = measure_speech_overhang(before);
        let both_match = matches!(left.kind, EdlSegmentKind::Match { .. })
            && matches!(right.kind, EdlSegmentKind::Match { .. });
        let incoming_active =
            rms(after, 0, 0, SHOULDER_MS).is_some_and(|level| level > SILENCE_RMS);
        let left_dur = left.dst_end_ms.saturating_sub(left.dst_start_ms);
        let stretch_fits = overhang_ms.is_some_and(|oh| {
            left_dur > 0 && {
                let req = (left_dur + oh) as f64 / left_dur as f64;
                (AUTO_STRETCH_MIN..=max_auto_stretch).contains(&req)
            }
        });
        if both_match
            && (incoming_active && overhang_ms.is_some_and(|oh| oh >= 120) || !stretch_fits)
            && apply_cross_track_overlap(
                left,
                right,
                overhang_ms,
                before,
                after,
                single_track,
                single_track_after,
                max_auto_stretch,
                alt_track_end,
            )
        {
            issue = None;
        } else if let Some(overhang_ms) = overhang_ms
            && apply_speech_recovery(left, overhang_ms, before, single_track, jp_speech_rms)
        {
            issue = None;
        } else if both_match
            && apply_cross_track_overlap(
                left,
                right,
                overhang_ms,
                before,
                after,
                single_track,
                single_track_after,
                max_auto_stretch,
                alt_track_end,
            )
        {
            issue = None;
        } else if single_track_after
            && matches!(left.kind, EdlSegmentKind::Gap)
            && rms(after, delta, 0, SHOULDER_MS)
                .is_some_and(|level| level <= SINGLE_TRACK_RELAXED_PAUSE_RMS)
        {
            right.fade_in_ms = right.fade_in_ms.max(60);
            issue = None;
        }
    }
    CutAssessment {
        original_ms: cut,
        refined_ms,
        pre_rms_50ms: rms(before, delta, -SHOULDER_MS, SHOULDER_MS),
        post_rms_50ms: rms(after, delta, 0, SHOULDER_MS),
        issue,
    }
}

#[derive(Deserialize)]
struct SubtitlePackets {
    #[serde(default)]
    packets: Vec<SubtitlePacket>,
}

#[derive(Deserialize)]
struct SubtitlePacket {
    stream_index: u32,
    pts_time: Option<String>,
    duration_time: Option<String>,
}

struct SubtitleCue {
    start_ms: i64,
    end_ms: i64,
}

impl SubtitleCue {
    fn splits_at(&self, cut: u64) -> bool {
        let cut = i128::from(cut);
        i128::from(self.start_ms) < cut && cut < i128::from(self.end_ms)
    }
}

async fn subtitle_cues(
    path: &Path,
    options: &CalibrationOptions,
) -> Result<Vec<SubtitleCue>, CalibrationError> {
    let media = media::probe(path, options).await?;
    if media.text_subtitles.is_empty() {
        return Ok(Vec::new());
    }
    // In Matroska, ASS/SSA and SubRip store each dialogue cue's start and
    // duration on its packet. Read those timestamps without remuxing or rounding ASS to centiseconds.
    let mut command = media::tool_command(&options.ffprobe);
    command
        .args([
            "-v",
            "error",
            "-protocol_whitelist",
            "file",
            "-select_streams",
            "s",
            "-show_packets",
            "-show_entries",
            "packet=stream_index,pts_time,duration_time",
            "-of",
            "json",
            "-i",
        ])
        .arg(path);
    let output = media::run(command, options).await?;
    let packets: SubtitlePackets = serde_json::from_slice(&output.stdout)?;
    packets
        .packets
        .into_iter()
        .filter(|packet| media.text_subtitles.contains(&packet.stream_index))
        .map(|packet| {
            let read_time = |value: Option<String>| {
                value
                    .and_then(|value| value.parse::<f64>().ok())
                    .filter(|value| value.is_finite())
                    .ok_or_else(|| {
                        io::Error::new(
                            io::ErrorKind::InvalidData,
                            "embedded subtitle cue is missing a timestamp",
                        )
                    })
            };
            let start_ms = read_time(packet.pts_time)? * 1000.0 - media.origin_ms;
            let duration_secs = match packet.duration_time {
                Some(value) => read_time(Some(value))?,
                None => 0.0,
            };
            let end_ms = start_ms + duration_secs * 1000.0;
            Ok(SubtitleCue {
                start_ms: start_ms.round() as i64,
                end_ms: end_ms.round() as i64,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use std::ops::Range;

    use super::*;

    fn matched(dst: Range<u64>, source_start: u64, manual: Option<i64>) -> EdlSegment {
        EdlSegment::new(
            dst.start,
            dst.end,
            EdlSegmentKind::Match {
                donor_file: "donor.mkv".into(),
                src_start_ms: source_start,
                src_end_ms: source_start + dst.end - dst.start,
                manual_offset_ms: manual,
                confidence: 0.99,
                avg_hamming: 1.0,
            },
        )
    }

    fn audio<'a>(segment: &'a EdlSegment, start_ms: u64, pauses: &[Range<u64>]) -> AudioSide<'a> {
        let samples_per_ms = SAMPLE_RATE as usize / 1000;
        let mut samples = vec![16_384; 1_200 * samples_per_ms];
        for pause in pauses {
            let start = (pause.start - start_ms) as usize * samples_per_ms;
            let end = (pause.end - start_ms) as usize * samples_per_ms;
            samples[start..end].fill(0);
        }
        Some((
            DonorEdge::new(segment, 1_000).unwrap(),
            AudioWindow {
                start_ms,
                power: Arc::new(
                    std::iter::once(0.0)
                        .chain(
                            samples
                                .chunks_exact(samples_per_ms)
                                .map(|slice| {
                                    slice
                                        .iter()
                                        .map(|sample| (f64::from(*sample) / 32768.0).powi(2))
                                        .sum::<f64>()
                                        / samples_per_ms as f64
                                })
                                .scan(0.0, |sum, power| {
                                    *sum += power;
                                    Some(*sum)
                                }),
                        )
                        .collect(),
                ),
            },
            false,
        ))
    }

    #[test]
    fn snaps_both_segments_to_the_nearest_pause_outside_active_dialogue() {
        let original_left = matched(0..1_000, 1_000, None);
        let original_right = matched(1_000..2_000, 4_000, None);
        let before = audio(&original_left, 1_500, &[1_950..2_000, 2_100..2_150]);
        let after = audio(&original_right, 3_500, &[4_000..4_050, 4_150..4_200]);
        let (mut left, mut right) = (original_left.clone(), original_right.clone());
        let cues = [SubtitleCue {
            start_ms: 950,
            end_ms: 1_150,
        }];
        let check = refine_boundary(&mut left, &mut right, &before, &after, &cues, true);
        assert_eq!(check.refined_ms, 1_150);
        assert!(check.issue.is_none());
        assert_eq!(left, matched(0..1_150, 1_000, None));
        assert_eq!(right, matched(1_150..2_000, 4_150, None));
    }

    #[test]
    fn speech_fallback_keeps_cut_and_reports_measured_levels() {
        let original_left = matched(0..1_000, 1_000, None);
        let original_right = matched(1_000..2_000, 4_000, None);
        let before = audio(&original_left, 1_500, &[]);
        let after = audio(&original_right, 3_500, &[]);
        let (mut left, mut right) = (original_left.clone(), original_right.clone());
        let check = refine_boundary(&mut left, &mut right, &before, &after, &[], true);
        assert_eq!(check.refined_ms, 1_000);
        assert_eq!(check.pre_rms_50ms, Some(0.5));
        assert_eq!(check.post_rms_50ms, Some(0.5));
        assert_eq!(
            serde_json::to_value(check).unwrap()["issue"],
            serde_json::json!({"code": "RISKY_CUT", "reason": "SPEECH_ENERGY_AT_CUT"})
        );
        assert_eq!((left, right), (original_left, original_right));
    }

    #[test]
    fn subtitle_collision_flags_a_pause_inside_dialogue() {
        let original_left = matched(0..1_000, 1_000, None);
        let original_right = matched(1_000..2_000, 4_000, None);
        let before = audio(&original_left, 1_500, &[1_950..2_000]);
        let after = audio(&original_right, 3_500, &[4_000..4_050]);
        let cues = [SubtitleCue {
            start_ms: 980,
            end_ms: 1_020,
        }];
        let (mut left, mut right) = (original_left.clone(), original_right.clone());
        let check = refine_boundary(&mut left, &mut right, &before, &after, &cues, true);
        assert_eq!(check.issue.unwrap().reason, RiskReason::SubtitleCollision);
        assert_eq!(check.pre_rms_50ms, Some(0.0));
        assert_eq!(check.post_rms_50ms, Some(0.0));
        assert_eq!((left, right), (original_left, original_right));
    }

    #[test]
    fn signed_manual_offsets_shift_donor_reads_once() {
        let original_left = matched(0..1_000, 1_000, Some(200));
        let original_right = matched(1_000..2_000, 4_000, Some(-100));
        let before = audio(&original_left, 1_500, &[2_190..2_240]);
        let after = audio(&original_right, 3_400, &[3_940..3_990]);
        let (mut left, mut right) = (original_left.clone(), original_right.clone());
        let check = refine_boundary(&mut left, &mut right, &before, &after, &[], true);
        assert_eq!(check.refined_ms, 1_040);
        assert!(check.issue.is_none());
        assert_eq!(left, matched(0..1_040, 1_000, Some(200)));
        assert_eq!(right, matched(1_040..2_000, 4_040, Some(-100)));
    }

    #[test]
    fn gap_is_silent_and_pause_beyond_search_limit_is_ignored() {
        let original = matched(0..1_000, 1_000, None);
        let mut left = original.clone();
        let mut right = EdlSegment::new(1_000, 2_000, EdlSegmentKind::Gap);
        let beyond = audio(&original, 1_500, &[2_360..2_410]);
        let check = refine_boundary(&mut left, &mut right, &beyond, &None, &[], true);
        assert_eq!(check.issue.unwrap().reason, RiskReason::SpeechEnergyAtCut);
        assert_eq!(check.post_rms_50ms, Some(0.0));
        let at_limit = audio(&original, 1_500, &[2_350..2_400]);
        let fixed = refine_boundary(&mut left, &mut right, &at_limit, &None, &[], false);
        assert_eq!(fixed.refined_ms, fixed.original_ms);
        assert!(fixed.issue.is_some());
        let check = refine_boundary(&mut left, &mut right, &at_limit, &None, &[], true);
        assert_eq!(check.refined_ms, 1_400);
        assert_eq!(right.dst_start_ms, 1_400);
        assert!(check.issue.is_none());
    }

    #[tokio::test]
    async fn reads_embedded_ass_and_srt_and_publishes_refinement() {
        let temp = tempfile::tempdir().unwrap();
        let ass = temp.path().join("dialogue.ass");
        let srt = temp.path().join("dialogue.srt");
        let mkv = temp.path().join("sample.mkv");
        fs::write(
            &ass,
            concat!(
                "[Script Info]\nScriptType: v4.00+\n\n[Events]\n",
                "Format: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\n",
                "Dialogue: 0,0:00:01.03,0:00:01.14,Default,,0,0,0,,Look, there!\n",
                "Dialogue: 0,0:00:00.00,0:00:00.00,Default,,0,0,0,,\n",
            ),
        )
        .await
        .unwrap();
        fs::write(&srt, "1\n00:00:00,800 --> 00:00:01,041\nDialogue\n\n")
            .await
            .unwrap();
        let options = CalibrationOptions::default();
        let mut command = media::tool_command(&options.ffmpeg);
        command
            .args([
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "color=size=32x32:rate=25:duration=2",
                "-f",
                "lavfi",
                "-i",
                "anullsrc=r=16000:cl=mono:d=2",
                "-i",
            ])
            .arg(&ass)
            .arg("-i")
            .arg(&srt)
            .args([
                "-map",
                "0:v",
                "-map",
                "1:a",
                "-map",
                "2:s",
                "-map",
                "3:s",
                "-c:v",
                "ffv1",
                "-c:a",
                "pcm_s16le",
                "-c:s",
                "copy",
                "-metadata:s:a:0",
                "language=rus",
            ])
            .arg(&mkv);
        media::run(command, &options).await.unwrap();

        let mut edl = Edl {
            segments: vec![
                matched(0..1_000, 0, None),
                matched(1_000..2_000, 1_000, None),
            ],
            ..Default::default()
        };
        for segment in &mut edl.segments {
            if let EdlSegmentKind::Match { donor_file, .. } = &mut segment.kind {
                *donor_file = mkv.clone();
            }
        }
        let input = temp.path().join("edl.json");
        let original = serde_json::to_vec(&edl).unwrap();
        fs::write(&input, &original).await.unwrap();
        let report = refine_edl_file(&input, &mkv, temp.path(), &options)
            .await
            .unwrap();

        assert_eq!(report.risky_cuts, 0);
        assert_eq!(report.cuts[0].refined_ms, 1_140);
        assert_eq!(fs::read(input).await.unwrap(), original);
        let refined: Edl =
            serde_json::from_slice(&fs::read(temp.path().join(SAFE_CUT_EDL_FILE)).await.unwrap())
                .unwrap();
        assert_eq!(refined.segments[1].dst_start_ms, 1_140);
        assert!(temp.path().join(SAFE_CUT_QA_FILE).is_file());
    }

    #[test]
    fn auto_rate_stretch_fits_speech_overhang_and_isolates_single_track() {
        let original_left = matched(0..1_000, 1_000, None);
        let original_right = matched(1_000..2_000, 4_000, None);
        let before = audio(&original_left, 1_500, &[2_090..2_200]);
        let after = audio(&original_right, 3_500, &[]);
        let (mut left, mut right) = (original_left.clone(), original_right.clone());
        let cues = [SubtitleCue {
            start_ms: 850,
            end_ms: 1_200,
        }];
        let check =
            refine_boundary_with_recovery(&mut left, &mut right, &before, &after, &cues, true, true, None);
        assert!(check.issue.is_none());
        assert_eq!(left.dst_end_ms, 1_000);
        assert!(left.isolate_vocals);
        assert!((left.tempo_factor - 1.09).abs() < 1e-6);
        let EdlSegmentKind::Match { src_end_ms, .. } = left.kind else {
            panic!("expected Match");
        };
        assert_eq!(src_end_ms, 2_090);
    }

    #[test]
    fn auto_l_cut_triggers_only_when_jp_speech_after_cut_is_quiet() {
        let original_left = matched(0..1_000, 1_000, None);
        let original_right = EdlSegment::new(1_000, 2_000, EdlSegmentKind::Gap);
        let before = audio(&original_left, 1_500, &[2_250..2_400]);
        let cues = [SubtitleCue {
            start_ms: 850,
            end_ms: 1_600,
        }];

        let (mut loud_left, mut loud_right) = (original_left.clone(), original_right.clone());
        let loud = refine_boundary_with_recovery(
            &mut loud_left,
            &mut loud_right,
            &before,
            &None,
            &cues,
            true,
            true,
            Some(0.12),
        );
        assert!(loud.issue.is_some());
        assert_eq!(loud_left.l_cut_tail_ms, 0);

        let (mut quiet_left, mut quiet_right) = (original_left.clone(), original_right);
        let quiet = refine_boundary_with_recovery(
            &mut quiet_left,
            &mut quiet_right,
            &before,
            &None,
            &cues,
            true,
            true,
            Some(0.01),
        );
        assert!(quiet.issue.is_none());
        assert_eq!(quiet_left.l_cut_tail_ms, 250);
        assert!(quiet_left.isolate_vocals);
        let _ = original_left;
    }

    #[test]
    fn alternating_multitrack_overlap_routes_zero_one_zero_on_rapid_dialogue() {
        let originals = vec![
            matched(0..1_000, 1_000, None),
            matched(1_000..2_000, 4_000, None),
            matched(2_000..3_000, 7_000, None),
            matched(3_000..4_000, 10_000, None),
        ];
        fn audio_at<'a>(
            segment: &'a EdlSegment,
            cut_ms: u64,
            start_ms: u64,
            pauses: &[Range<u64>],
        ) -> AudioSide<'a> {
            let side = audio(segment, start_ms, pauses).unwrap();
            Some((DonorEdge::new(segment, cut_ms).unwrap(), side.1, side.2))
        }
        let b0 = audio_at(&originals[0], 1_000, 1_500, &[2_350..2_420]);
        let a1 = audio_at(&originals[1], 1_000, 3_500, &[]);
        let b1 = audio_at(&originals[1], 2_000, 4_500, &[5_280..5_350]);
        let a2 = audio_at(&originals[2], 2_000, 6_500, &[]);
        let b2 = audio_at(&originals[2], 3_000, 7_500, &[7_950..8_000]);
        let a3 = audio_at(&originals[3], 3_000, 9_500, &[10_000..10_050]);

        let mut segments = originals.clone();
        let sides = [(b0, a1), (b1, a2), (b2, a3)];
        for (index, (before, after)) in sides.iter().enumerate() {
            let min_right_start = track_end_before(&segments[..index], segments[index + 1].track);
            let alt_track = 1_u8.saturating_sub(segments[index].track);
            let alt_track_end = track_end_before(&segments[..index], alt_track);
            let (left, right) = segments.split_at_mut(index + 1);
            let check = refine_boundary_with_recovery_bounds(
                &mut left[index],
                &mut right[0],
                before,
                after,
                &[],
                true,
                false,
                false,
                None,
                min_right_start,
                alt_track_end,
                DEFAULT_AUTO_STRETCH_MAX,
            );
            assert!(check.issue.is_none(), "boundary {index} failed: {check:?}");
        }

        assert_eq!(segments[0].track, 0);
        assert_eq!(segments[0].dst_end_ms, 1_350);
        assert_eq!(segments[1].track, 1);
        assert_eq!(segments[1].dst_start_ms, 1_000);
        assert_eq!(segments[1].dst_end_ms, 2_280);
        assert_eq!(segments[2].track, 0);
        assert_eq!(segments[2].dst_start_ms, 2_000);
        assert_eq!(segments[3].track, 0);
        assert!(segments[0].fade_out_ms > segments[1].fade_in_ms);
        assert!(segments[1].fade_out_ms > segments[2].fade_in_ms);
        validate(&Edl {
            segments,
            ..Default::default()
        })
        .unwrap();
    }

    #[test]
    fn incoming_j_cut_overlap_routes_to_track_one_when_outgoing_is_active() {
        let orig_left = matched(0..1_000, 1_000, None);
        let orig_right = matched(1_000..2_000, 4_000, None);
        let before = audio(&orig_left, 1_500, &[]);
        let after = audio(&orig_right, 3_500, &[3_750..3_800]);
        let (mut left, mut right) = (orig_left.clone(), orig_right.clone());
        let check = refine_boundary_with_recovery_bounds(
            &mut left,
            &mut right,
            &before,
            &after,
            &[],
            true,
            false,
            false,
            None,
            0,
            0,
            DEFAULT_AUTO_STRETCH_MAX,
        );
        assert!(check.issue.is_none());
        assert_eq!(left.track, 0);
        assert_eq!(left.dst_end_ms, 1_000);
        assert_eq!(right.track, 1);
        assert_eq!(right.dst_start_ms, 800);
        assert!(left.fade_out_ms > right.fade_in_ms);
        validate(&Edl {
            segments: vec![left, right],
            ..Default::default()
        })
        .unwrap();
    }

    #[test]
    fn single_track_relaxed_pause_gap_entry_softens_with_fade_in() {
        let mut left = EdlSegment::new(0, 2_000, EdlSegmentKind::Gap);
        let orig_right = matched(2_000..4_000, 10_000, None);
        // Active pause slightly above 0.042 (e.g. 0.055 BGM floor across +-500ms), <= 0.065 relaxed threshold.
        let power: Vec<f64> = std::iter::once(0.0)
            .chain((0..15_000).map(|ms| if (9_000..12_000).contains(&ms) { 0.055 * 0.055 } else { 0.0 }))
            .scan(0.0, |sum, p| {
                *sum += p;
                Some(*sum)
            })
            .collect();
        let after = Some((
            DonorEdge::new(&orig_right, orig_right.dst_start_ms).unwrap(),
            AudioWindow {
                start_ms: 0,
                power: Arc::new(power),
            },
            true,
        ));
        let mut right = orig_right.clone();
        let check = refine_boundary_with_recovery_bounds(
            &mut left,
            &mut right,
            &None,
            &after,
            &[],
            true,
            false,
            true,
            None,
            0,
            0,
            DEFAULT_AUTO_STRETCH_MAX,
        );
        assert!(check.issue.is_none(), "expected healed gap entry: {check:?}");
        assert_eq!(right.fade_in_ms, 60);

        let pass2 = refine_boundary_with_recovery_bounds(
            &mut left,
            &mut right,
            &None,
            &after,
            &[],
            false,
            false,
            true,
            None,
            0,
            0,
            DEFAULT_AUTO_STRETCH_MAX,
        );
        assert!(pass2.issue.is_none(), "expected pass2 to preserve faded gap entry: {pass2:?}");
    }

    #[test]
    fn contiguous_donor_split_accepts_isolated_l_cut_at_unit_tempo() {
        let orig_left = matched(0..2_000, 1_000, None);
        let mut orig_right = matched(2_000..2_900, 3_000, None);
        orig_right.isolate_vocals = true;
        orig_right.l_cut_tail_ms = 300;
        orig_right.fade_out_ms = 160;
        let before = audio(&orig_left, 1_500, &[]);
        let after = audio(&orig_right, 2_500, &[]);
        let (mut left, mut right) = (orig_left.clone(), orig_right.clone());
        let check = refine_boundary_with_recovery_bounds(
            &mut left,
            &mut right,
            &before,
            &after,
            &[],
            true,
            true,
            true,
            None,
            0,
            0,
            DEFAULT_AUTO_STRETCH_MAX,
        );
        assert!(check.issue.is_none(), "expected unit-tempo isolated split to pass: {check:?}");
    }

    #[test]
    fn isolated_stretch_pause_uses_relaxed_right_floor_for_single_track() {
        let mut orig_left = matched(0..2_000, 1_000, None);
        orig_left.isolate_vocals = true;
        orig_left.tempo_factor = 1.0017;
        let orig_right = matched(2_000..4_000, 5_000, None);
        // Outgoing edge <= 0.065, incoming edge = 0.0635 (<= 0.065 relaxed threshold, > 0.042).
        let power: Vec<f64> = std::iter::once(0.0)
            .chain((0..8_000).map(|ms| {
                if (2_950..3_060).contains(&ms) {
                    0.038 * 0.038
                } else if (4_990..5_060).contains(&ms) {
                    0.0635 * 0.0635
                } else {
                    0.0
                }
            }))
            .scan(0.0, |sum, p| {
                *sum += p;
                Some(*sum)
            })
            .collect();
        let shared = Arc::new(power);
        let before = Some((
            DonorEdge::new(&orig_left, orig_left.dst_end_ms).unwrap(),
            AudioWindow {
                start_ms: 0,
                power: Arc::clone(&shared),
            },
            true,
        ));
        let after = Some((
            DonorEdge::new(&orig_right, orig_right.dst_start_ms).unwrap(),
            AudioWindow {
                start_ms: 0,
                power: shared,
            },
            true,
        ));
        let (mut left, mut right) = (orig_left.clone(), orig_right.clone());
        let check = refine_boundary_with_recovery_bounds(
            &mut left,
            &mut right,
            &before,
            &after,
            &[],
            false,
            true,
            true,
            None,
            0,
            0,
            DEFAULT_AUTO_STRETCH_MAX,
        );
        assert!(check.issue.is_none(), "expected relaxed right floor to pass: {check:?}");
    }

    #[test]
    fn faded_isolated_gap_entry_accepts_vocal_isolated_fade_in() {
        let mut left = EdlSegment::new(0, 2_000, EdlSegmentKind::Gap);
        let mut orig_right = matched(2_000..4_500, 10_000, None);
        orig_right.isolate_vocals = true;
        orig_right.fade_in_ms = 160;
        let after = audio(&orig_right, 9_500, &[]);
        let mut right = orig_right.clone();
        let check = refine_boundary_with_recovery_bounds(
            &mut left,
            &mut right,
            &None,
            &after,
            &[],
            false,
            false,
            true,
            None,
            0,
            0,
            DEFAULT_AUTO_STRETCH_MAX,
        );
        assert!(check.issue.is_none(), "expected isolated gap entry fade to pass: {check:?}");
    }
}
