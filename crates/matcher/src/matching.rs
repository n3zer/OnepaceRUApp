use std::{
    collections::BTreeMap,
    io,
    ops::Range,
    path::{Path, PathBuf},
};

use core_types::{Edl, EdlSegment, EdlSegmentKind, QaVerdict, StageQa};
use thiserror::Error;
use tokio::fs;

use crate::{
    fingerprint::{FingerprintError, FingerprintExtractor, FrameFingerprint},
    issue, write_artifact,
};

mod index;
mod phash;
mod solver;

use solver::{Run, Search, Timeline, solve};

pub const EDL_FILE: &str = "edl.json";
pub const MATCHER_QA_FILE: &str = "matcher_qa.json";
const DHASH_DISTANCE: u32 = 8;
const PHASH_DISTANCE: u32 = 10;
const PHASH_GAP_US: u64 = 2_000_000;

#[derive(Debug, Clone, Copy)]
pub struct MatchOptions {
    pub min_segment_frames: usize,
}

impl Default for MatchOptions {
    fn default() -> Self {
        Self {
            min_segment_frames: 45,
        }
    }
}

pub struct DonorFrames<'a> {
    pub path: &'a Path,
    pub frames: &'a [FrameFingerprint],
}

#[derive(Debug)]
pub struct MatchReport {
    pub edl: Edl,
    pub qa: StageQa,
}

#[derive(Debug, Error)]
pub enum MatchError {
    #[error(transparent)]
    Fingerprint(#[from] FingerprintError),
    #[error(transparent)]
    Io(#[from] io::Error),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
    #[error("matching requires nonempty, monotonically increasing presentation timestamps")]
    InvalidTimeline,
    #[error("minimum segment length must be positive")]
    InvalidMinimum,
    #[error("video frames changed between dHash and pHash extraction: {}", .0.display())]
    ChangedFrames(PathBuf),
    #[error("matching is already writing to {}", .0.display())]
    InUse(PathBuf),
}

/// Runs the primary pass over previously extracted fingerprints.
/// Use `match_media` when the donor pixels are available for pHash recovery.
pub fn match_fingerprints(
    reference_frames: &[FrameFingerprint],
    donors: &[DonorFrames<'_>],
    options: MatchOptions,
) -> Result<MatchReport, MatchError> {
    let (reference, timelines, mut runs) = primary(reference_frames, donors, options)?;
    bridge_diagonal_gaps(
        &reference,
        &timelines,
        reference_frames,
        donors,
        &mut runs,
    );
    Ok(report(&reference, &timelines, donors, &runs))
}

/// Matches media, reusing source-bound dHash caches in the job directory.
/// The pHash reference pass computes signatures only for eligible gap frames.
pub async fn match_media(
    extractor: &FingerprintExtractor,
    reference_path: &Path,
    donor_paths: &[PathBuf],
    output: &Path,
    options: MatchOptions,
) -> Result<MatchReport, MatchError> {
    if options.min_segment_frames == 0 {
        return Err(MatchError::InvalidMinimum);
    }
    fs::create_dir_all(output).await?;
    let lock = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(output.join(".match.lock"))
        .await?
        .into_std()
        .await;
    match lock.try_lock() {
        Ok(()) => {}
        Err(std::fs::TryLockError::WouldBlock) => return Err(MatchError::InUse(output.to_owned())),
        Err(std::fs::TryLockError::Error(error)) => return Err(error.into()),
    }
    let reference_frames = extractor
        .extract_cached(reference_path, output.join("reference.fphash"))
        .await?;
    let mut donor_frames = Vec::with_capacity(donor_paths.len());
    for (index, path) in donor_paths.iter().enumerate() {
        donor_frames.push(
            extractor
                .extract_cached(path, output.join(format!("donor-{}.fphash", index + 1)))
                .await?,
        );
    }
    let donors: Vec<_> = donor_paths
        .iter()
        .zip(&donor_frames)
        .map(|(path, frames)| DonorFrames { path, frames })
        .collect();
    let (reference, timelines, primary_runs) = primary(&reference_frames, &donors, options)?;
    let gaps = recovery_gaps(
        &reference,
        &reference_frames,
        &primary_runs,
        options.min_segment_frames,
    );
    let mut runs = primary_runs;
    if !gaps.is_empty() && !donors.is_empty() {
        let mut selected = vec![false; reference_frames.len()];
        for gap in &gaps {
            selected[gap.clone()].fill(true);
        }
        let reference_hashes = perceptual(extractor, reference_path, &reference_frames, |index| {
            selected[index]
        })
        .await?;
        let mut donor_hashes = Vec::with_capacity(donors.len());
        for (index, donor) in donors.iter().enumerate() {
            let mut selected = vec![false; donor.frames.len()];
            for gap in &gaps {
                let range = donor_window(&runs, index, gap.start, gap.end, donor.frames.len());
                if !range.is_empty() {
                    selected[range].fill(true);
                }
            }
            if selected.iter().any(|&selected| selected) {
                donor_hashes.push(
                    perceptual(extractor, donor.path, donor.frames, |frame| selected[frame])
                        .await?,
                );
            } else {
                donor_hashes.push(vec![None; donor.frames.len()]);
            }
        }
        let search = Search {
            reference: &reference,
            donors: &timelines,
            reference_hashes: &reference_hashes,
            donor_hashes: &donor_hashes,
            limit: PHASH_DISTANCE,
            min_frames: options.min_segment_frames,
            recovered: true,
        };
        let recovered = solve(
            restrict_recovery(search.runs(&gaps), &runs, &timelines),
            &timelines,
        );
        runs.extend(recovered);
        runs.sort_unstable_by_key(|run| run.start);
    }
    bridge_diagonal_gaps(
        &reference,
        &timelines,
        &reference_frames,
        &donors,
        &mut runs,
    );
    let mut result = report(&reference, &timelines, &donors, &runs);
    let edl = output.join(EDL_FILE);
    result.qa.debug_artifact_paths.push(edl.clone());
    write_artifact(&edl, &serde_json::to_vec_pretty(&result.edl)?)?;
    write_artifact(
        &output.join(MATCHER_QA_FILE),
        &serde_json::to_vec_pretty(&result.qa)?,
    )?;
    Ok(result)
}

fn primary(
    reference_frames: &[FrameFingerprint],
    donors: &[DonorFrames<'_>],
    options: MatchOptions,
) -> Result<(Timeline, Vec<Timeline>, Vec<Run>), MatchError> {
    if options.min_segment_frames == 0 {
        return Err(MatchError::InvalidMinimum);
    }
    let reference = Timeline::new(reference_frames)?;
    let timelines = donors
        .iter()
        .map(|donor| Timeline::new(donor.frames))
        .collect::<Result<Vec<_>, _>>()?;
    let search = Search {
        reference: &reference,
        donors: &timelines,
        reference_hashes: &unmasked_hashes(reference_frames),
        donor_hashes: &donors
            .iter()
            .map(|donor| unmasked_hashes(donor.frames))
            .collect::<Vec<_>>(),
        limit: DHASH_DISTANCE,
        min_frames: options.min_segment_frames,
        recovered: false,
    };
    let runs = solve(search.runs(&[0..reference_frames.len()]), &timelines);
    Ok((reference, timelines, runs))
}

fn unmasked_hashes(frames: &[FrameFingerprint]) -> Vec<Option<u64>> {
    frames
        .iter()
        .map(|frame| (!frame.is_masked).then_some(frame.dhash))
        .collect()
}

async fn perceptual(
    extractor: &FingerprintExtractor,
    source: &Path,
    frames: &[FrameFingerprint],
    selected: impl Fn(usize) -> bool,
) -> Result<Vec<Option<u64>>, MatchError> {
    let hashes = extractor
        .extract_features(source, |index, pixels| {
            (frames.get(index).is_some_and(|frame| !frame.is_masked) && selected(index))
                .then(|| phash::phash(pixels))
        })
        .await?;
    if hashes.len() != frames.len()
        || hashes
            .iter()
            .zip(frames)
            .any(|((pts, _), frame)| *pts != frame.pkt_pts_time)
    {
        return Err(MatchError::ChangedFrames(source.to_owned()));
    }
    Ok(hashes.into_iter().map(|(_, hash)| hash).collect())
}

fn recovery_gaps(
    reference: &Timeline,
    frames: &[FrameFingerprint],
    runs: &[Run],
    min_frames: usize,
) -> Vec<Range<usize>> {
    let mut start = 0;
    let mut gaps = Vec::new();
    for (end, next) in runs
        .iter()
        .map(|run| (run.start, run.end))
        .chain(std::iter::once((frames.len(), frames.len())))
    {
        if reference.bounds[end] - reference.bounds[start] > PHASH_GAP_US
            && frames[start..end]
                .iter()
                .filter(|frame| !frame.is_masked)
                .count()
                >= min_frames
        {
            gaps.push(start..end);
        }
        start = next;
    }
    gaps
}

fn donor_window(
    anchors: &[Run],
    donor: usize,
    start: usize,
    end: usize,
    frames: usize,
) -> Range<usize> {
    let previous_end = anchors
        .iter()
        .rev()
        .find(|anchor| anchor.donor == donor && anchor.end <= start)
        .map_or(0, |anchor| anchor.src_end);
    let next_start = anchors
        .iter()
        .find(|anchor| anchor.donor == donor && anchor.start >= end)
        .map_or(frames, |anchor| anchor.src_start);
    previous_end..next_start
}

fn restrict_recovery(mut candidates: Vec<Run>, anchors: &[Run], donors: &[Timeline]) -> Vec<Run> {
    candidates.retain(|run| {
        let window = donor_window(
            anchors,
            run.donor,
            run.start,
            run.end,
            donors[run.donor].frames(),
        );
        window.start <= run.src_start && run.src_end <= window.end
    });
    candidates
}

fn report(
    reference: &Timeline,
    timelines: &[Timeline],
    donors: &[DonorFrames<'_>],
    runs: &[Run],
) -> MatchReport {
    let end = reference.bounds[reference.frames()] / 1000;
    let mut cursor = 0;
    let mut coverage = 0;
    let mut matched = 0usize;
    let mut support = 0usize;
    let mut hamming = 0u64;
    let mut recovered = 0usize;
    let mut regressions = 0usize;
    let mut previous_source_end = vec![None; donors.len()];
    let mut segments = Vec::new();
    let mut issues = Vec::new();
    for run in runs {
        let start_ms = reference.bounds[run.start] / 1000;
        let end_ms = reference.bounds[run.end] / 1000;
        let source = &timelines[run.donor];
        let src_start_ms = source.bounds[run.src_start] / 1000;
        let src_end_ms = source.bounds[run.src_end] / 1000;
        if start_ms < cursor || end_ms <= start_ms || src_end_ms <= src_start_ms {
            issues.push(issue(
                "invalid_match_range",
                "Discarded an overlapping or empty EDL range",
            ));
            continue;
        }
        if cursor < start_ms {
            segments.push(gap(cursor, start_ms));
        }
        let avg = run.hamming as f64 / run.support as f64;
        segments.push(EdlSegment::new(
            start_ms,
            end_ms,
            EdlSegmentKind::Match {
                donor_file: donors[run.donor].path.to_owned(),
                src_start_ms,
                src_end_ms,
                confidence: (1.0 - avg / 64.0) * run.support as f64 / (run.end - run.start) as f64,
                avg_hamming: avg,
                manual_offset_ms: None,
            },
        ));
        if previous_source_end[run.donor].is_some_and(|previous| src_start_ms < previous) {
            regressions += 1;
            let mut problem = issue(
                "source_regression",
                format!(
                    "Matching jumped backward in {}",
                    donors[run.donor].path.display()
                ),
            );
            problem.timestamp_ms = Some(start_ms);
            issues.push(problem);
        }
        previous_source_end[run.donor] = Some(src_end_ms);
        cursor = end_ms;
        coverage += end_ms - start_ms;
        matched += 1;
        support += run.support;
        hamming += run.hamming;
        recovered += usize::from(run.recovered);
    }
    if cursor < end {
        segments.push(gap(cursor, end));
    }
    let gaps = segments
        .iter()
        .filter(|segment| matches!(segment.kind, EdlSegmentKind::Gap))
        .count();
    if gaps > 0 {
        issues.push(issue(
            "unmatched_spans",
            format!("{gaps} spans have no donor match"),
        ));
    }
    if matched == 0 {
        issues.push(issue(
            "no_matches",
            "No diagonal met the minimum match length",
        ));
    }
    let cuts = matched.saturating_sub(1);
    let metrics = BTreeMap::from([
        (
            "coverage_pct".into(),
            100.0 * coverage as f64 / end.max(1) as f64,
        ),
        (
            "cut_density_per_minute".into(),
            cuts as f64 * 60_000.0 / end.max(1) as f64,
        ),
        ("cut_count".into(), cuts as f64),
        ("gap_count".into(), gaps as f64),
        ("avg_hamming".into(), hamming as f64 / support.max(1) as f64),
        ("matched_frames".into(), support as f64),
        ("source_regressions".into(), regressions as f64),
        ("phash_recovered_segments".into(), recovered as f64),
    ]);
    let verdict = if matched == 0 {
        QaVerdict::Fail
    } else if issues.is_empty() {
        QaVerdict::Pass
    } else {
        QaVerdict::Warn
    };
    MatchReport {
        edl: Edl {
            segments,
            ..Default::default()
        },
        qa: StageQa {
            stage: "match".into(),
            verdict,
            metrics,
            issues,
            debug_artifact_paths: Vec::new(),
        },
    }
}

fn bridge_diagonal_gaps(
    reference: &Timeline,
    timelines: &[Timeline],
    reference_frames: &[FrameFingerprint],
    donors: &[DonorFrames<'_>],
    runs: &mut Vec<Run>,
) {
    if runs.len() < 2 {
        return;
    }
    let mut merged = Vec::with_capacity(runs.len());
    let mut iter = runs.drain(..);
    let Some(mut current) = iter.next() else {
        return;
    };
    for next in iter {
        if let Some((matched, hamming)) =
            diagonal_bridge(reference, timelines, reference_frames, donors, current, next)
        {
            current.end = next.end;
            current.src_end = next.src_end;
            current.support += matched + next.support;
            current.hamming += hamming + next.hamming;
            current.recovered |= next.recovered;
        } else {
            merged.push(current);
            current = next;
        }
    }
    merged.push(current);
    *runs = merged;
}

fn diagonal_bridge(
    reference: &Timeline,
    timelines: &[Timeline],
    reference_frames: &[FrameFingerprint],
    donors: &[DonorFrames<'_>],
    left: Run,
    right: Run,
) -> Option<(usize, u64)> {
    if left.donor != right.donor || left.end >= right.start || left.src_end > right.src_start {
        return None;
    }
    let donor = &timelines[left.donor];
    let donor_frames = donors[left.donor].frames;
    let gap_dst_us = reference.bounds[right.start] - reference.bounds[left.end];
    let gap_src_us = donor.bounds[right.src_start] - donor.bounds[left.src_end];
    if gap_dst_us.abs_diff(gap_src_us) > 250_000 {
        return None;
    }
    let ref_span_us = reference.bounds[right.start] - reference.bounds[left.end - 1];
    let src_span_us = donor.bounds[right.src_start] - donor.bounds[left.src_end - 1];
    if ref_span_us == 0 {
        return None;
    }
    if gap_dst_us > 1_000_000 && (src_span_us * 100 < ref_span_us * 97 || src_span_us * 100 > ref_span_us * 103) {
        return None;
    }

    let mut unmasked = 0usize;
    let mut matched = 0usize;
    let mut hamming = 0u64;
    let mut masked_start: Option<u64> = None;
    let search_lo = left.src_end.saturating_sub(1);
    let search_hi = right.src_start.min(donor_frames.len().saturating_sub(1));
    let donor_times = &donor.bounds[..donor.frames()];

    for frame in left.end..right.start {
        let frame_time = reference.bounds[frame];
        let ref_fp = &reference_frames[frame];
        if ref_fp.is_masked {
            let start = *masked_start.get_or_insert(frame_time);
            if reference.bounds[frame + 1].saturating_sub(start) > solver::MASK_BRIDGE_US {
                return None;
            }
            continue;
        }
        let target = donor.bounds[left.src_end - 1]
            + ((u128::from(frame_time - reference.bounds[left.end - 1])
                * u128::from(src_span_us))
                / u128::from(ref_span_us)) as u64;
        let idx = donor_times.partition_point(|&t| t < target);
        let lo = idx.saturating_sub(2).max(search_lo);
        let hi = (idx + 2).min(search_hi);
        let best = (lo..=hi)
            .filter_map(|i| {
                (!donor_frames[i].is_masked)
                    .then(|| (ref_fp.dhash ^ donor_frames[i].dhash).count_ones())
            })
            .min();
        match best {
            None => {
                let start = *masked_start.get_or_insert(frame_time);
                if reference.bounds[frame + 1].saturating_sub(start) > solver::MASK_BRIDGE_US {
                    return None;
                }
            }
            Some(dist) => {
                masked_start = None;
                unmasked += 1;
                if dist <= DHASH_DISTANCE + 2 {
                    matched += 1;
                    hamming += u64::from(dist);
                }
            }
        }
    }
    (unmasked >= 1 && matched * 10 >= unmasked * 7).then_some((matched, hamming))
}

fn gap(start: u64, end: u64) -> EdlSegment {
    EdlSegment::new(start, end, EdlSegmentKind::Gap)
}

#[cfg(test)]
mod tests;
