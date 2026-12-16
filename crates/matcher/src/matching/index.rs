use std::collections::{HashMap, HashSet};

pub(super) const MAX_HITS: usize = 64;
const MAX_BUCKET: usize = 192;
const CLUSTER_GAP_FRAMES: usize = 25;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(super) struct Position {
    pub donor: usize,
    pub frame: usize,
}

#[derive(Debug, Clone, Copy)]
pub(super) struct Hit {
    pub position: Position,
    pub distance: u32,
}

#[derive(Default)]
pub(super) struct Row {
    pub hits: Vec<Hit>,
    /// A small number of near-best positions supplies temporal evidence.
    pub anchor_distance: Option<u32>,
}

pub(super) struct MultiIndex<'a> {
    tables: [HashMap<u16, Vec<Position>>; 4],
    hashes: &'a [Vec<Option<u64>>],
    masks: Vec<u16>,
    limit: u32,
}

impl<'a> MultiIndex<'a> {
    pub fn new(hashes: &'a [Vec<Option<u64>>], limit: u32) -> Self {
        let mut tables: [HashMap<u16, Vec<Position>>; 4] = Default::default();
        for (donor, frames) in hashes.iter().enumerate() {
            for (frame, hash) in frames.iter().enumerate() {
                if let Some(hash) = hash {
                    for (chunk, table) in tables.iter_mut().enumerate() {
                        let bucket = table.entry(subkey(*hash, chunk)).or_default();
                        // One extra posting marks repetitive buckets as saturated.
                        if bucket.len() <= MAX_BUCKET {
                            bucket.push(Position { donor, frame });
                        }
                    }
                }
            }
        }
        // A full distance <= r guarantees that one of the four subkeys differs
        // by at most floor(r/4) bits. The matcher uses r <= 11.
        let radius = limit / 4;
        let mut masks = vec![0];
        for i in 0..16 {
            if radius >= 1 {
                masks.push(1 << i);
            }
            if radius >= 2 {
                for j in 0..i {
                    masks.push((1 << i) | (1 << j));
                }
            }
        }
        Self {
            tables,
            hashes,
            masks,
            limit,
        }
    }

    pub fn lookup(&self, hash: Option<u64>) -> Row {
        let Some(hash) = hash else {
            return Row::default();
        };
        let mut seen = HashSet::new();
        let mut hits = Vec::new();
        for (chunk, table) in self.tables.iter().enumerate() {
            let key = subkey(hash, chunk);
            for mask in &self.masks {
                if let Some(bucket) = table
                    .get(&(key ^ mask))
                    .filter(|bucket| bucket.len() <= MAX_BUCKET)
                {
                    for &position in bucket {
                        let distance = (hash
                            ^ self.hashes[position.donor][position.frame].unwrap())
                        .count_ones();
                        if distance <= self.limit && seen.insert(position) {
                            hits.push(Hit { position, distance });
                        }
                    }
                }
            }
        }
        hits.sort_unstable_by_key(|hit| (hit.distance, hit.position));
        let anchor_distance = hits
            .first()
            .map(|best| best.distance + 2)
            .filter(|&threshold| {
                let mut near: Vec<_> = hits
                    .iter()
                    .filter(|hit| hit.distance <= threshold)
                    .map(|hit| hit.position)
                    .collect();
                near.sort_unstable();
                let clusters = near
                    .windows(2)
                    .filter(|pair| {
                        pair[0].donor != pair[1].donor
                            || pair[1].frame - pair[0].frame > CLUSTER_GAP_FRAMES
                    })
                    .count()
                    + usize::from(!near.is_empty());
                clusters <= 4
            });
        hits.truncate(MAX_HITS);
        Row {
            hits,
            anchor_distance,
        }
    }
}

fn subkey(hash: u64, chunk: usize) -> u16 {
    (hash >> (chunk * 16)) as u16
}
