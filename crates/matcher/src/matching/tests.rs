use super::*;
use crate::fingerprint::{FRAME_BYTES, FRAME_WIDTH, PresentationTimestamp};

fn codes(start: u64, count: usize) -> Vec<Option<u64>> {
    (0..count as u64)
        .map(|i| {
            let z = (start + i).wrapping_add(0x9e37_79b9_7f4a_7c15);
            let z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
            let z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
            Some(z ^ (z >> 31))
        })
        .collect()
}

fn frames(codes: &[Option<u64>], start_ms: i64) -> Vec<FrameFingerprint> {
    codes
        .iter()
        .enumerate()
        .map(|(i, &code)| FrameFingerprint {
            pkt_pts_time: PresentationTimestamp {
                ticks: start_ms + i as i64 * 40,
                time_base_num: 1,
                time_base_den: 1000,
            },
            dhash: code.unwrap_or_default(),
            entropy: if code.is_some() { 120.0 } else { 0.0 },
            is_masked: code.is_none(),
        })
        .collect()
}

fn donor<'a>(path: &'a str, frames: &'a [FrameFingerprint]) -> DonorFrames<'a> {
    DonorFrames {
        path: Path::new(path),
        frames,
    }
}

fn assert_match(segment: &EdlSegment, path: &str, src: Range<u64>, dst: Range<u64>) {
    assert_eq!(segment.dst_start_ms..segment.dst_end_ms, dst);
    let EdlSegmentKind::Match {
        donor_file,
        src_start_ms,
        src_end_ms,
        ..
    } = &segment.kind
    else {
        panic!("expected a match, got {segment:?}");
    };
    assert_eq!(donor_file, Path::new(path));
    assert_eq!(*src_start_ms..*src_end_ms, src);
}

#[test]
fn multi_index_checks_neighboring_subkeys_and_skips_masked_frames() {
    let query = 0x30f0_0401_abcd_1212;
    let eight_bits = 0x0003_0003_0003_0003;
    let nine_bits = eight_bits | 0x1000;
    let donors = vec![vec![
        None,
        Some(query ^ eight_bits),
        Some(query ^ nine_bits),
    ]];
    let index = index::MultiIndex::new(&donors, 8);
    assert!(index.lookup(None).hits.is_empty());
    let hits = index.lookup(Some(query)).hits;
    assert_eq!(hits.len(), 1);
    assert_eq!((hits[0].position.frame, hits[0].distance), (1, 8));
}

#[test]
fn tracks_cuts_and_marks_intro_and_unmatched_frames_as_gaps() {
    let first = codes(100, 50);
    let second = codes(200, 50);
    let reference = frames(
        &[
            codes(1000, 10),
            first.clone(),
            codes(2000, 55),
            second.clone(),
        ]
        .concat(),
        800,
    );
    let source = frames(
        &[codes(4000, 4), first, codes(5000, 10), second].concat(),
        200,
    );
    let output = match_fingerprints(
        &reference,
        &[donor("donor.mkv", &source)],
        MatchOptions::default(),
    )
    .unwrap();
    let segments = &output.edl.segments;
    assert_eq!(segments.len(), 4, "{segments:?}");
    assert_eq!(segments[0], gap(0, 1200));
    assert_match(&segments[1], "donor.mkv", 360..2360, 1200..3200);
    assert_eq!(segments[2], gap(3200, 5400));
    assert_match(&segments[3], "donor.mkv", 2760..4760, 5400..7400);
    assert_eq!(output.qa.metrics["cut_count"], 1.0);
    assert_eq!(output.qa.metrics["avg_hamming"], 0.0);
}

#[test]
fn bridges_a_three_second_black_span_and_leaves_longer_black_spans_as_gaps() {
    let first = codes(100, 50);
    let second = codes(200, 50);
    for (black_frames, expected_segments) in [(75, 1), (76, 3)] {
        let hashes = [first.clone(), vec![None; black_frames], second.clone()].concat();
        let reference = frames(&hashes, 0);
        let source = frames(&hashes, 200);
        let output = match_fingerprints(
            &reference,
            &[donor("donor.mkv", &source)],
            MatchOptions::default(),
        )
        .unwrap();
        assert_eq!(
            output.edl.segments.len(),
            expected_segments,
            "{:?}",
            output.edl.segments
        );
        if black_frames == 76 {
            assert_eq!(output.edl.segments[1], gap(2000, 5040));
        }
    }
}

#[test]
fn anchors_keep_static_scenes_on_one_diagonal_and_reject_short_matches() {
    let flat = vec![Some(0x1234_aaaa_9999_ffff); 220];
    let static_only = frames(&flat, 0);
    let ambiguous = match_fingerprints(
        &static_only,
        &[donor("static.mkv", &static_only)],
        MatchOptions::default(),
    )
    .unwrap();
    assert_eq!(ambiguous.edl.segments, vec![gap(0, 8800)]);

    let anchored = frames(&[codes(100, 50), flat, codes(200, 50)].concat(), 0);
    let matching = match_fingerprints(
        &anchored,
        &[donor("anchored.mkv", &anchored)],
        MatchOptions::default(),
    )
    .unwrap();
    assert_eq!(matching.edl.segments.len(), 1);
    assert_match(
        &matching.edl.segments[0],
        "anchored.mkv",
        0..12800,
        0..12800,
    );

    let short = frames(&codes(500, 44), 0);
    let short_match = match_fingerprints(
        &short,
        &[donor("short.mkv", &short)],
        MatchOptions::default(),
    )
    .unwrap();
    assert_eq!(short_match.edl.segments, vec![gap(0, 1760)]);
}

#[test]
fn switches_donors_without_comparing_distinct_source_timelines() {
    let first = codes(100, 50);
    let second = codes(200, 50);
    let reference = frames(&[first.clone(), second.clone()].concat(), 0);
    let a = frames(&first, 8000);
    let b = frames(&second, 400);
    let output = match_fingerprints(
        &reference,
        &[donor("a.mkv", &a), donor("b.mkv", &b)],
        MatchOptions::default(),
    )
    .unwrap();
    assert_eq!(output.edl.segments.len(), 2);
    assert_match(&output.edl.segments[0], "a.mkv", 8000..10000, 0..2000);
    assert_match(&output.edl.segments[1], "b.mkv", 400..2400, 2000..4000);
    assert_eq!(output.qa.metrics["coverage_pct"], 100.0);
    assert_eq!(output.qa.metrics["source_regressions"], 0.0);
}

#[test]
fn prefers_forward_copy_and_reports_an_unavoidable_backward_jump() {
    let first = codes(100, 50);
    let second = codes(200, 50);
    let reference = frames(&[first.clone(), second.clone()].concat(), 0);
    let alternative: Vec<_> = second
        .iter()
        .map(|hash| hash.map(|hash| hash ^ 1))
        .collect();
    let source = frames(
        &[second.clone(), first.clone(), codes(8000, 5), alternative].concat(),
        0,
    );
    let output = match_fingerprints(
        &reference,
        &[donor("donor.mkv", &source)],
        MatchOptions::default(),
    )
    .unwrap();
    assert_eq!(output.edl.segments.len(), 2, "{:?}", output.edl.segments);
    assert_match(&output.edl.segments[1], "donor.mkv", 4200..6200, 2000..4000);
    assert_eq!(output.qa.metrics["source_regressions"], 0.0);

    let source = frames(&[second, first].concat(), 0);
    let output = match_fingerprints(
        &reference,
        &[donor("donor.mkv", &source)],
        MatchOptions::default(),
    )
    .unwrap();
    assert_eq!(output.qa.metrics["source_regressions"], 1.0);
    assert!(
        output
            .qa
            .issues
            .iter()
            .any(|issue| issue.code == "source_regression")
    );
}

#[test]
fn phash_is_brightness_tolerant_and_recovery_stays_inside_long_gaps() {
    let mut original = [0; FRAME_BYTES];
    for (i, pixel) in original.iter_mut().enumerate() {
        let x = i % FRAME_WIDTH;
        let y = i / FRAME_WIDTH;
        *pixel = (40 + 4 * x + 2 * y) as u8;
    }
    let darkened = original.map(|pixel| pixel / 2 + 8);
    assert!((phash::phash(&original) ^ phash::phash(&darkened)).count_ones() <= PHASH_DISTANCE);

    let first = codes(100, 50);
    let last = codes(300, 50);
    let reference = frames(&[first.clone(), codes(1000, 60), last.clone()].concat(), 0);
    let source = frames(&[first, codes(2000, 60), last].concat(), 0);
    let donors = [donor("donor.mkv", &source)];
    let options = MatchOptions::default();
    let (timeline, donor_times, mut anchors) = primary(&reference, &donors, options).unwrap();
    let gaps = recovery_gaps(&timeline, &reference, &anchors, options.min_segment_frames);
    assert_eq!(gaps, vec![50..110]);
    let perceptual_hashes = codes(5000, 160);
    let search = Search {
        reference: &timeline,
        donors: &donor_times,
        reference_hashes: &perceptual_hashes,
        donor_hashes: &[perceptual_hashes.clone()],
        limit: PHASH_DISTANCE,
        min_frames: options.min_segment_frames,
        recovered: true,
    };
    let recovered = solve(
        restrict_recovery(search.runs(&gaps), &anchors, &donor_times),
        &donor_times,
    );
    assert_eq!(recovered.len(), 1);
    anchors.extend(recovered);
    anchors.sort_by_key(|run| run.start);
    let result = report(&timeline, &donor_times, &donors, &anchors);
    assert_eq!(result.qa.metrics["coverage_pct"], 100.0);
    assert_eq!(result.qa.metrics["phash_recovered_segments"], 1.0);
    assert_match(&result.edl.segments[1], "donor.mkv", 2000..4400, 2000..4400);
}

#[test]
fn timeline_nudges_duplicate_millisecond_pts_monotonically() {
    let dup_codes = codes(500, 50);
    let mut seq = frames(&dup_codes, 0);
    seq[2].pkt_pts_time.ticks = seq[1].pkt_pts_time.ticks;
    let timeline = Timeline::new(&seq).unwrap();
    assert_eq!(timeline.frames(), seq.len());
    assert!(timeline.bounds.windows(2).all(|pair| pair[1] > pair[0]));
}
