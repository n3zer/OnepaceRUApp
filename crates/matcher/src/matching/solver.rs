use std::{cmp::Reverse, ops::Range};

use rayon::prelude::*;

use super::{
    MatchError,
    index::{Hit, MultiIndex, Position},
};
use crate::fingerprint::FrameFingerprint;

pub(super) const MASK_BRIDGE_US: u64 = 3_000_000;
const MISMATCH_BRIDGE_US: u64 = 250_000;
const MAX_ACTIVE: usize = 64;
const PATH_BEAM: usize = 64;

pub(super) struct Timeline {
    /// Frame starts followed by the exclusive clip end.
    pub bounds: Vec<u64>,
    interval: u64,
}

impl Timeline {
    pub fn new(frames: &[FrameFingerprint]) -> Result<Self, MatchError> {
        let mut ticks: Vec<i128> = frames
            .iter()
            .map(|frame| {
                let pts = frame.pkt_pts_time;
                if pts.time_base_num == 0 || pts.time_base_den == 0 {
                    return Err(MatchError::InvalidTimeline);
                }
                Ok(
                    i128::from(pts.ticks) * i128::from(pts.time_base_num) * 1_000_000
                        / i128::from(pts.time_base_den),
                )
            })
            .collect::<Result<_, _>>()?;
        if ticks.is_empty() || ticks.windows(2).any(|pair| pair[1] + 50_000 < pair[0]) {
            return Err(MatchError::InvalidTimeline);
        }
        // Millisecond MKV timebases can quantize adjacent frames onto the same tick;
        // nudge equal/micro-jitter frames forward by 1 us to keep timeline bounds strict.
        for i in 1..ticks.len() {
            if ticks[i] <= ticks[i - 1] {
                ticks[i] = ticks[i - 1] + 1;
            }
        }
        // EDL times are unsigned. Only a negative source origin needs translation.
        let origin = ticks[0].min(0);
        let mut bounds: Vec<u64> = ticks
            .into_iter()
            .map(|time| u64::try_from(time - origin).map_err(|_| MatchError::InvalidTimeline))
            .collect::<Result<_, _>>()?;
        let mut intervals: Vec<_> = bounds.windows(2).map(|pair| pair[1] - pair[0]).collect();
        let mid = intervals.len() / 2;
        let interval = if intervals.is_empty() {
            41_667
        } else {
            *intervals.select_nth_unstable(mid).1
        };
        bounds.push(
            bounds
                .last()
                .unwrap()
                .checked_add(interval)
                .ok_or(MatchError::InvalidTimeline)?,
        );
        Ok(Self { bounds, interval })
    }

    pub fn frames(&self) -> usize {
        self.bounds.len() - 1
    }
}

#[derive(Debug, Clone, Copy)]
pub(super) struct Run {
    pub start: usize,
    pub end: usize,
    pub donor: usize,
    pub src_start: usize,
    pub src_end: usize,
    pub support: usize,
    pub hamming: u64,
    anchors: usize,
    pub recovered: bool,
}

impl Run {
    fn score(self) -> i64 {
        self.support as i64 * 16 - self.hamming as i64
    }

    fn extend(self, reference: usize, hit: Hit, anchor: bool) -> Self {
        Self {
            end: reference + 1,
            src_end: hit.position.frame + 1,
            support: self.support + 1,
            hamming: self.hamming + u64::from(hit.distance),
            anchors: self.anchors + usize::from(anchor),
            ..self
        }
    }
}

pub(super) struct Search<'a> {
    pub reference: &'a Timeline,
    pub donors: &'a [Timeline],
    pub reference_hashes: &'a [Option<u64>],
    pub donor_hashes: &'a [Vec<Option<u64>>],
    pub limit: u32,
    pub min_frames: usize,
    pub recovered: bool,
}

impl Search<'_> {
    pub fn runs(&self, spans: &[Range<usize>]) -> Vec<Run> {
        let index = MultiIndex::new(self.donor_hashes, self.limit);
        spans
            .iter()
            .flat_map(|span| {
                let rows: Vec<_> = self.reference_hashes[span.clone()]
                    .par_iter()
                    .map(|&hash| index.lookup(hash))
                    .collect();
                self.follow(span.start, rows)
            })
            .collect()
    }

    fn follow(&self, start: usize, rows: Vec<super::index::Row>) -> Vec<Run> {
        let mut active = Vec::<Run>::new();
        let mut completed = Vec::new();
        let emit = |completed: &mut Vec<Run>, run: Run| {
            if run.support >= self.min_frames && run.anchors >= self.min_frames.min(3) {
                completed.push(run);
            }
        };

        for (offset, mut row) in rows.into_iter().enumerate() {
            let frame = start + offset;
            let time = self.reference.bounds[frame];
            active.retain(|&run| {
                if time.saturating_sub(self.reference.bounds[run.end]) > MASK_BRIDGE_US {
                    emit(&mut completed, run);
                    false
                } else {
                    true
                }
            });
            let Some(hash) = self.reference_hashes[frame] else {
                continue;
            };
            let mut can_wait = vec![false; active.len()];
            // Once an anchor supplies a diagonal, verify the projected frame directly
            // even when a repetitive bucket is suppressed by the index.
            for (index, run) in active.iter().enumerate() {
                if let Some(position) = self.project(*run, frame) {
                    match self.donor_hashes[position.donor][position.frame] {
                        Some(candidate) => {
                            let distance = (hash ^ candidate).count_ones();
                            if distance <= self.limit {
                                row.hits.push(Hit { position, distance });
                            }
                        }
                        None => can_wait[index] = true,
                    }
                }
            }
            row.hits.sort_unstable_by_key(|hit| hit.position);
            row.hits.dedup_by_key(|hit| hit.position);

            let mut next = Vec::with_capacity(row.hits.len());
            let mut continued = vec![false; active.len()];
            for hit in row.hits {
                let changed_ref = frame == 0
                    || self.reference_hashes[frame - 1] != self.reference_hashes[frame];
                let anchor = changed_ref
                    && row
                        .anchor_distance
                        .is_some_and(|distance| hit.distance <= distance);
                let previous = active
                    .iter()
                    .enumerate()
                    .filter_map(|(index, run)| {
                        self.diagonal_error(*run, frame, hit.position)
                            .map(|error| (index, run.score(), Reverse(error)))
                    })
                    .max_by_key(|&(_, score, error)| (score, error));
                if let Some((index, _, _)) = previous {
                    continued[index] = true;
                    next.push(active[index].extend(frame, hit, anchor));
                } else if anchor {
                    next.push(Run {
                        start: frame,
                        end: frame + 1,
                        donor: hit.position.donor,
                        src_start: hit.position.frame,
                        src_end: hit.position.frame + 1,
                        support: 1,
                        hamming: u64::from(hit.distance),
                        anchors: 1,
                        recovered: self.recovered,
                    });
                }
            }
            for (index, run) in active.drain(..).enumerate() {
                let brief_mismatch = !continued[index]
                    && run.support >= 8
                    && run.anchors >= 3
                    && time.saturating_sub(self.reference.bounds[run.end]) <= MISMATCH_BRIDGE_US;
                if can_wait[index] || brief_mismatch {
                    next.push(run);
                } else if !continued[index] {
                    emit(&mut completed, run);
                }
            }
            next.sort_unstable_by_key(|run| {
                (
                    Reverse(run.score()),
                    run.donor,
                    run.src_start,
                    run.start,
                    run.end,
                )
            });
            for run in next.drain(MAX_ACTIVE.min(next.len())..) {
                emit(&mut completed, run);
            }
            active = next;
        }
        for run in active {
            emit(&mut completed, run);
        }
        completed
    }

    fn project(&self, run: Run, frame: usize) -> Option<Position> {
        let donor = &self.donors[run.donor];
        let times = &donor.bounds[..donor.frames()];
        let target = donor.bounds[run.src_end - 1]
            .checked_add(self.reference.bounds[frame] - self.reference.bounds[run.end - 1])?;
        let next = times
            .partition_point(|&time| time < target)
            .max(run.src_end);
        let position = [next.checked_sub(1), Some(next)]
            .into_iter()
            .flatten()
            .filter(|&index| index >= run.src_end && index < times.len())
            .min_by_key(|&index| times[index].abs_diff(target))?;
        let position = Position {
            donor: run.donor,
            frame: position,
        };
        self.diagonal_error(run, frame, position).map(|_| position)
    }

    fn diagonal_error(&self, run: Run, frame: usize, position: Position) -> Option<u64> {
        if run.donor != position.donor || position.frame < run.src_end {
            return None;
        }
        let donor = &self.donors[run.donor];
        let dst = &self.reference.bounds;
        let src = &donor.bounds;
        let tolerance = self
            .reference
            .interval
            .max(donor.interval)
            .clamp(12_000, 80_000);
        let local_error =
            (dst[frame] - dst[run.end - 1]).abs_diff(src[position.frame] - src[run.src_end - 1]);
        let diagonal_error =
            (dst[frame] - dst[run.start]).abs_diff(src[position.frame] - src[run.src_start]);
        let error = local_error.max(diagonal_error);
        (error <= tolerance).then_some(error)
    }
}

/// Sparse weighted-interval DP. A bounded beam keeps the best compatible paths
/// and remembers the last source endpoint for each donor, including across switches.
pub(super) fn solve(mut runs: Vec<Run>, donors: &[Timeline]) -> Vec<Run> {
    runs.sort_unstable_by_key(|run| {
        (
            run.start,
            run.end,
            run.donor,
            run.src_start,
            run.src_end,
            Reverse(run.score()),
        )
    });
    runs.dedup_by_key(|run| (run.start, run.end, run.donor, run.src_start, run.src_end));
    let mut by_end: Vec<_> = (0..runs.len()).collect();
    by_end.sort_unstable_by_key(|&index| (runs[index].end, index));
    let mut finished = by_end.into_iter().peekable();
    let mut beam: Vec<usize> = Vec::new();
    let mut paths: Vec<PathState> = Vec::with_capacity(runs.len());
    for (index, run) in runs.iter().enumerate() {
        while finished
            .peek()
            .is_some_and(|&previous| runs[previous].end <= run.start)
        {
            beam.push(finished.next().unwrap());
            beam.sort_unstable_by_key(|&id| (Reverse(paths[id].score), id));
            beam.truncate(PATH_BEAM);
        }
        let src_start = donors[run.donor].bounds[run.src_start];
        let best = beam
            .iter()
            .filter_map(|&previous| {
                let path = &paths[previous];
                let prior = std::iter::successors(Some(previous), |&id| paths[id].previous)
                    .map(|id| &runs[id])
                    .find(|earlier| earlier.donor == run.donor);
                let regression = prior.map_or(0, |earlier| {
                    donors[run.donor].bounds[earlier.src_end].saturating_sub(src_start)
                });
                let penalty = if regression > 0 {
                    64 + (regression / 10_000) as i64
                } else {
                    0
                };
                let score = path.score - 12 - penalty;
                (score > 0).then_some((score, Reverse(previous)))
            })
            .max();
        let (prior_score, previous) =
            best.map_or((0, None), |(score, Reverse(id))| (score, Some(id)));
        debug_assert_eq!(paths.len(), index);
        paths.push(PathState {
            score: prior_score + run.score(),
            previous,
        });
    }
    let mut chosen = Vec::new();
    let mut next = paths
        .iter()
        .enumerate()
        .max_by_key(|&(index, path)| (path.score, Reverse(index)))
        .map(|(index, _)| index);
    while let Some(index) = next {
        chosen.push(runs[index]);
        next = paths[index].previous;
    }
    chosen.reverse();
    chosen
}

struct PathState {
    score: i64,
    previous: Option<usize>,
}
