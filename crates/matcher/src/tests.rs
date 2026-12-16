use super::*;
use crate::{
    audio::{classify, correlate},
    probe::{analyze_timing, parse_frames},
};

#[test]
fn checks_presented_timestamps_without_confusing_rounding_with_vfr() {
    let rounded: Vec<_> = (0..300).map(|i| Some((i * 1001 + 15) / 30)).collect();
    let timing = analyze_timing(&rounded, true, Some(0.001), Some(30_000.0 / 1001.0));
    assert!(timing.pts_monotonic);
    assert!(!timing.variable_frame_rate);
    let changing = [Some(0), Some(40), Some(80), Some(120), Some(800), Some(840)];
    let timing = analyze_timing(&changing, true, Some(0.001), None);
    assert!(timing.variable_frame_rate);
    assert!(timing.vfr_causes_drift);
    let mild = [Some(0), Some(40), Some(80), Some(140), Some(180)];
    let timing = analyze_timing(&mild, true, Some(0.001), None);
    assert!(timing.variable_frame_rate && !timing.vfr_causes_drift);
    let frames = parse_frames(b"stream_index=0|pts=1|best_effort_timestamp=1\nstream_index=0|pts=N/A|best_effort_timestamp=3\nstream_index=0|pts=2\nstream_index=0|pts=N/A\n");
    let timing = analyze_timing(&frames[&0], true, Some(0.001), None);
    assert!(!timing.pts_monotonic);
    assert_eq!(timing.missing_pts_frames, 1);
    assert_eq!(timing.non_monotonic_pts, 1);
}

#[test]
fn audio_correlation_recovers_a_shift_and_rejects_tied_or_silent_evidence() {
    fn noise(seed: u32) -> Vec<i16> {
        let mut state = seed;
        (0..120_000)
            .map(|_| {
                state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (state >> 16) as i16
            })
            .collect()
    }
    let reference = noise(1);
    let mut shifted = vec![0; 12_345];
    shifted.extend_from_slice(&reference[..reference.len() - shifted.len()]);
    let japanese = correlate(&reference, &shifted).unwrap();
    let other = correlate(&reference, &noise(2)).unwrap();
    assert!(japanese > 0.99);
    assert!(other < 0.1);
    assert_eq!(correlate(&reference, &vec![0; 120_000]), None);

    let track = |stream_index, score| DonorAudioTrack {
        stream_index,
        language_tag: None,
        japanese_correlation: Some(score),
        preview_path: None,
    };
    assert_eq!(
        classify(&[track(1, other), track(2, japanese)]),
        (Some(2), Some(1))
    );
    assert_eq!(
        classify(&[track(1, japanese), track(2, japanese)]),
        (None, None)
    );
    assert_eq!(
        classify(&[track(1, other), track(2, japanese), track(3, other)]),
        (Some(2), None)
    );
    let tagged = DonorAudioTrack {
        language_tag: Some("jpn".into()),
        ..track(2, japanese)
    };
    assert_eq!(classify(&[track(1, japanese), tagged]), (Some(2), None));
}

async fn fixture(path: &Path, audio_seeds: &[u32]) {
    let mut command = Command::new("ffmpeg");
    command.args([
        "-v",
        "error",
        "-nostdin",
        "-f",
        "lavfi",
        "-i",
        "color=c=blue:s=48x32:r=10:d=16",
    ]);
    for seed in audio_seeds {
        command
            .args(["-f", "lavfi", "-i"])
            .arg(format!("anoisesrc=r=8000:d=16:a=0.2:seed={seed}"));
    }
    command.args(["-map", "0:v:0"]);
    for input in 1..=audio_seeds.len() {
        command.arg("-map").arg(format!("{input}:a:0"));
    }
    command
        .args(["-c:v", "mpeg4", "-bf", "0", "-c:a", "pcm_s16le"])
        .arg(path);
    let output = run_tool(command, Duration::from_secs(15))
        .await
        .expect("FFmpeg on PATH is required for the ingest fixtures");
    assert!(output.status.success(), "{}", diagnostics(&output.stderr));
}

#[tokio::test]
async fn ingest_produces_qa_and_previews_for_untagged_avi_tracks() {
    let temp = tempfile::tempdir().unwrap();
    let one_pace = temp.path().join("one-pace.mkv");
    let donor = temp.path().join("episode.rus.jap.avi");
    fixture(&one_pace, &[121]).await;
    fixture(&donor, &[42, 121]).await;
    let output_dir = temp.path().join("job");
    let mut options = IngestOptions::new(one_pace, donor.clone(), output_dir.clone());
    let report = ingest(&options).await.unwrap();
    assert_eq!(report.status, JobStatus::Running, "{:?}", report.qa.issues);
    assert_eq!(report.qa.verdict, QaVerdict::Pass);
    assert!(report.one_pace.integrity_ok && report.donor.integrity_ok);
    assert_eq!(report.donor.container.as_deref(), Some("avi"));
    assert_eq!(report.donor.fps, Some(10.0));
    assert!(!report.needs_cfr_retime);
    assert_eq!(report.audio.donor_japanese_stream, Some(2));
    assert_eq!(report.audio.donor_russian_stream, Some(1));
    assert_eq!(report.qa.debug_artifact_paths.len(), 2);
    let json = fs::read(output_dir.join(INGEST_QA_FILE)).await.unwrap();
    let persisted: IngestReport = serde_json::from_slice(&json).unwrap();
    assert_eq!(persisted.audio.donor_russian_stream, Some(1));
    for track in persisted.audio.donor_tracks {
        let path = track.preview_path.unwrap();
        let mut ffprobe = Command::new("ffprobe");
        ffprobe
            .args([
                "-v",
                "error",
                "-show_entries",
                "format=duration",
                "-of",
                "csv=p=0",
                "-i",
            ])
            .arg(path);
        let output = run_tool(ffprobe, Duration::from_secs(10)).await.unwrap();
        assert!(output.status.success(), "{}", diagnostics(&output.stderr));
        let duration: f64 = String::from_utf8_lossy(&output.stdout)
            .trim()
            .parse()
            .unwrap();
        assert!((9.8..10.3).contains(&duration), "{duration}");
    }

    fs::remove_file(&donor).await.unwrap();
    fixture(&donor, &[121, 121]).await;
    let ambiguous = ingest(&options).await.unwrap();
    assert_eq!(ambiguous.status, JobStatus::WaitUserTrack);
    assert_eq!(ambiguous.audio.donor_russian_stream, None);
    assert_eq!(ambiguous.qa.debug_artifact_paths.len(), 2);

    options.donor_ru_stream = Some(1);
    let selected = ingest(&options).await.unwrap();
    assert_eq!(selected.status, JobStatus::Running);
    assert_eq!(selected.audio.donor_russian_stream, Some(1));

    options.donor_ru_stream = Some(99);
    let invalid = ingest(&options).await.unwrap();
    assert_eq!(invalid.status, JobStatus::WaitUserTrack);
    assert!(
        invalid
            .qa
            .issues
            .iter()
            .any(|issue| issue.code == "invalid_donor_track")
    );
}

#[tokio::test]
async fn ingest_reports_corrupt_container_and_keeps_qa_artifact() {
    let temp = tempfile::tempdir().unwrap();
    let invalid = temp.path().join("invalid.mkv");
    fs::write(&invalid, b"not a media file").await.unwrap();
    let output = temp.path().join("job");
    let report = ingest(&IngestOptions::new(
        invalid.clone(),
        invalid,
        output.clone(),
    ))
    .await
    .unwrap();
    assert_eq!(report.status, JobStatus::Failed);
    assert_eq!(report.qa.verdict, QaVerdict::Fail);
    assert!(!report.donor.integrity_ok);
    assert!(
        report
            .qa
            .issues
            .iter()
            .any(|issue| issue.code == "probe_failed")
    );
    assert!(output.join(INGEST_QA_FILE).is_file());
}

#[tokio::test]
async fn watchdog_stops_a_slow_media_tool() {
    let mut command = Command::new("ffmpeg");
    command.args([
        "-v", "error", "-nostdin", "-re", "-f", "lavfi", "-i", "anullsrc", "-t", "2", "-f", "null",
        "-",
    ]);
    let error = run_tool(command, Duration::from_millis(100))
        .await
        .unwrap_err();
    assert!(error.contains("timed out"), "{error}");
}
