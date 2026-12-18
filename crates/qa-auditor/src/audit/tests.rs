use audio_engine::safe_cut::{CutAssessment, CutIssue, CutIssueCode};
use core_types::EdlSegment;
use tokio::process::Command;

use super::*;

fn matched(start: u64, end: u64) -> EdlSegment {
    EdlSegment::new(
        start,
        end,
        EdlSegmentKind::Match {
            donor_file: "donor.mkv".into(),
            src_start_ms: start,
            src_end_ms: end,
            confidence: 0.96,
            avg_hamming: 1.0,
            manual_offset_ms: None,
        },
    )
}

#[test]
fn applies_score_and_risky_cut_boundaries() {
    assert_eq!(disposition(90, 0, true), JobStatus::AutoApprove);
    assert_eq!(disposition(89, 0, true), JobStatus::NeedsReview);
    assert_eq!(disposition(70, 5, true), JobStatus::NeedsReview);
    assert_eq!(disposition(100, 1, true), JobStatus::NeedsReview);
    assert_eq!(disposition(100, 6, true), JobStatus::Failed);
    assert_eq!(disposition(69, 0, true), JobStatus::Failed);
    assert_eq!(disposition(100, 0, false), JobStatus::Failed);
}

#[test]
fn merges_adjacent_gap_events_and_counts_uncovered_edl_time() {
    let gap = |start, end| EdlSegment::new(start, end, EdlSegmentKind::Gap);
    let edl = Edl {
        segments: vec![
            gap(0, 1_000),
            matched(1_000, 3_000),
            gap(3_000, 4_000),
            gap(4_000, 5_000),
            matched(5_000, 8_000),
            matched(8_000, 9_000),
            gap(9_000, 10_000),
        ],
        ..Default::default()
    };
    let timeline = Timeline::from_edl(&edl);
    assert_eq!(timeline.coverage_pct, 60.0);
    assert_eq!(
        timeline.cuts.into_iter().collect::<Vec<_>>(),
        [1_000, 3_000, 5_000, 8_000, 9_000]
    );
    assert_eq!(
        timeline.gap_transitions.into_iter().collect::<Vec<_>>(),
        [1_000, 3_000, 5_000, 9_000]
    );
}

#[test]
fn overlapping_multitrack_matches_count_full_coverage_without_false_gaps() {
    let mut seg0 = matched(0, 10_350);
    seg0.track = 0;
    let mut seg1 = matched(10_000, 15_250);
    seg1.track = 1;
    let mut seg2 = matched(15_000, 20_000);
    seg2.track = 0;
    let edl = Edl {
        segments: vec![seg0, seg1, seg2],
        ..Default::default()
    };
    let timeline = Timeline::from_edl(&edl);
    assert_eq!(timeline.coverage_pct, 100.0);
    assert!(timeline.gap_transitions.is_empty());
    assert_eq!(
        timeline.cuts.into_iter().collect::<Vec<_>>(),
        [10_000, 10_350, 15_000, 15_250]
    );
}

#[tokio::test]
async fn audits_real_mkv_builds_reel_and_replaces_sqlite_findings_on_retry() {
    let dir = tempfile::tempdir().unwrap();
    let movie = dir.path().join("final.mkv");
    let signal = "if(lt(t,3),0.06,0.99)*sin(2*PI*440*t)";
    let status = Command::new("ffmpeg")
        .args([
            "-v",
            "error",
            "-nostdin",
            "-f",
            "lavfi",
            "-i",
            "color=s=32x32:r=25:d=8",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=220:duration=8",
            "-f",
            "lavfi",
            "-i",
        ])
        .arg(format!("aevalsrc='{signal}|{signal}':s=48000:d=8.2"))
        .args([
            "-map",
            "0:v",
            "-map",
            "1:a",
            "-map",
            "2:a",
            "-c:v",
            "ffv1",
            "-c:a",
            "pcm_s16le",
            "-metadata:s:a:0",
            "language=jpn",
            "-metadata:s:a:1",
            "language=rus",
            "-disposition:a:1",
            "default",
        ])
        .arg(&movie)
        .status()
        .await
        .unwrap();
    assert!(status.success());
    let edl = Edl {
        segments: vec![
            matched(0, 2_000),
            matched(2_000, 3_000),
            EdlSegment::new(3_000, 5_000, EdlSegmentKind::Gap),
            matched(5_000, 8_000),
        ],
        ..Default::default()
    };
    let safe_cut = SafeCutReport {
        risky_cuts: 1,
        cuts: vec![CutAssessment {
            original_ms: 2_000,
            refined_ms: 2_000,
            pre_rms_50ms: Some(0.06),
            post_rms_50ms: Some(0.06),
            issue: Some(CutIssue {
                code: CutIssueCode::RiskyCut,
                reason: RiskReason::SpeechEnergyAtCut,
            }),
        }],
    };
    let repo = Repository::in_memory().await.unwrap();
    repo.upsert_episode(&storage::Episode {
        id: "episode".into(),
        arc: "arc".into(),
        episode_number: 1,
        title: "Episode".into(),
        original_episode_numbers: vec![1],
    })
    .await
    .unwrap();
    repo.enqueue_job("job", "batch", "episode", "build-audio", "manifest.json")
        .await
        .unwrap();

    let result = audit(
        &movie,
        &edl,
        Some(&safe_cut),
        dir.path(),
        &AuditOptions::default(),
    )
    .await
    .unwrap();
    assert!(result.container_ok, "{result:?}");
    assert_eq!(result.verdict, JobStatus::Failed);
    assert_eq!(result.reel_timestamps_ms, [2_000, 3_000, 5_000]);
    assert_eq!(result.qa.coverage_pct, 75.0);
    let issues: Vec<_> = result
        .issues()
        .map(|issue| (issue.code.as_str(), issue.timestamp_ms))
        .collect();
    assert!(issues.contains(&("DURATION_DELTA", None)), "{issues:?}");
    assert!(
        issues.iter().any(|(code, _)| *code == "CLIPPING"),
        "{issues:?}"
    );
    assert!(
        issues.contains(&("LOUDNESS_JUMP", Some(3_000))),
        "{issues:?}"
    );
    assert!(issues.contains(&("RISKY_CUT", Some(2_000))));
    let reel = dir.path().join(QA_REEL_FILE);
    let decoded = Command::new("ffmpeg")
        .args(["-v", "error", "-i"])
        .arg(&reel)
        .args(["-f", "s16le", "pipe:1"])
        .output()
        .await
        .unwrap();
    assert!(decoded.status.success());
    // Three four-second mono clips at 24 kHz plus two 200 ms beeps.
    assert!((decoded.stdout.len() as i64 - 12_400 * 48).abs() < 2_000);

    let parsed: AuditReport =
        serde_json::from_slice(&fs::read(dir.path().join(REPORT_FILE)).unwrap()).unwrap();
    assert_eq!(parsed.quality_score, result.quality_score);
    let job = repo.get_job("job").await.unwrap().unwrap();
    result.save_checkpoint(&repo, &job).await.unwrap();
    assert_eq!(repo.qa_issues("job").await.unwrap().len(), issues.len());
    let job = repo.get_job("job").await.unwrap().unwrap();
    assert_eq!(job.checkpoint.status, JobStatus::Failed);
    assert_eq!(job.checkpoint.progress_pct, 100.0);

    fs::write(&movie, "corrupt Matroska").unwrap();
    let failed = audit(
        &movie,
        &Edl {
            segments: vec![matched(0, 8_000)],
            ..Default::default()
        },
        None,
        dir.path(),
        &AuditOptions::default(),
    )
    .await
    .unwrap();
    assert_eq!(u8::from(failed.quality_score), 0);
    assert!(!failed.container_ok);
    assert!(!reel.exists());
    failed.save_checkpoint(&repo, &job).await.unwrap();
    let rows = repo.qa_issues("job").await.unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].code, "BROKEN_CONTAINER");
}

#[tokio::test]
async fn separates_minor_subtitle_overlaps_and_tolerates_voiceover_jumps() {
    let dir = tempfile::tempdir().unwrap();
    let movie = dir.path().join("final.mkv");
    // Step from -25 dB (approx -28 LUFS) to -16 dB (approx -19 LUFS): ~9 LU jump,
    // which fails the strict 4 LU check unless single-track voice-over is detected.
    let signal = "if(lt(t,3),0.056,0.158)*sin(2*PI*440*t)";
    let status = Command::new("ffmpeg")
        .args([
            "-v",
            "error",
            "-nostdin",
            "-f",
            "lavfi",
            "-i",
            "color=s=32x32:r=25:d=8",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=220:duration=8",
            "-f",
            "lavfi",
            "-i",
        ])
        .arg(format!("aevalsrc='{signal}|{signal}':s=48000:d=8.0"))
        .args([
            "-map",
            "0:v",
            "-map",
            "1:a",
            "-map",
            "2:a",
            "-c:v",
            "ffv1",
            "-c:a",
            "pcm_s16le",
            "-metadata:s:a:0",
            "language=jpn",
            "-metadata:s:a:1",
            "language=rus",
            "-disposition:a:1",
            "default",
        ])
        .arg(&movie)
        .status()
        .await
        .unwrap();
    assert!(status.success());

    fs::write(
        dir.path().join("ingest_qa.json"),
        serde_json::json!({
            "audio": {
                "donor_japanese_stream": null,
                "donor_russian_stream": 1
            }
        })
        .to_string(),
    )
    .unwrap();

    let edl = Edl {
        segments: vec![matched(0, 3_000), matched(3_000, 8_000)],
        ..Default::default()
    };
    let safe_cut = SafeCutReport {
        risky_cuts: 7,
        cuts: (0..7)
            .map(|i| CutAssessment {
                original_ms: 1_000 + i * 500,
                refined_ms: 1_000 + i * 500,
                pre_rms_50ms: Some(0.01),
                post_rms_50ms: Some(0.02),
                issue: Some(CutIssue {
                    code: CutIssueCode::RiskyCut,
                    reason: RiskReason::SubtitleCollision,
                }),
            })
            .collect(),
    };
    let report = audit(
        &movie,
        &edl,
        Some(&safe_cut),
        dir.path(),
        &AuditOptions::default(),
    )
    .await
    .unwrap();
    assert_eq!(report.critical_risky_cuts, 0);
    assert_eq!(report.verdict, JobStatus::AutoApprove);
    assert_eq!(report.qa.stage_reports[0].metrics["loudness_jumps"], 0.0);
    assert_eq!(
        report.qa.stage_reports[0].metrics["subtitle_collision_warnings"],
        7.0
    );
    assert!(
        report
            .issues()
            .all(|issue| issue.code == "SUBTITLE_COLLISION")
    );
}
