use std::fmt::Debug;

use serde::de::DeserializeOwned;
use serde_json::json;

use super::*;

fn assert_round_trip<T>(json: Value)
where
    T: DeserializeOwned + Serialize + Debug + PartialEq,
{
    let value: T = serde_json::from_value(json.clone()).unwrap();
    let encoded = serde_json::to_string(&value).unwrap();
    assert_eq!(serde_json::from_str::<T>(&encoded).unwrap(), value);
    assert_eq!(serde_json::from_str::<Value>(&encoded).unwrap(), json);
}

#[test]
fn manifest_round_trips_each_status() {
    for status in [
        "Pending",
        "Running",
        "WaitUserTrack",
        "AutoApprove",
        "NeedsReview",
        "Failed",
    ] {
        assert_round_trip::<Manifest>(json!({
            "job_id": "job-42",
            "metadata": {"episode": 4, "title": "Episode 4"},
            "source_paths": {"reference": "input/reference.mkv", "donor": "input/donor.mkv"},
            "stage": "match",
            "status": status,
            "artifacts": {"edl": "output/edl.json"},
            "created_at": "2026-12-15T04:00:00Z",
            "updated_at": "2026-12-15T04:05:00Z",
        }));
    }
}

#[test]
fn edl_round_trips_a_match_and_a_gap() {
    assert_round_trip::<Edl>(json!({
        "segments": [
            {
                "kind": "Match",
                "donor_file": "input/donor.mkv",
                "src_start_ms": 1020,
                "src_end_ms": 2020,
                "dst_start_ms": 0,
                "dst_end_ms": 1000,
                "confidence": 0.95,
                "avg_hamming": 2.5,
                "manual_offset_ms": -20,
            },
            {"kind": "Gap", "dst_start_ms": 1000, "dst_end_ms": 1200},
        ],
    }));
}

#[test]
fn edl_segment_defaults_clamps_tempo_and_preserves_overrides() {
    let legacy: EdlSegment = serde_json::from_value(json!({
        "kind": "Gap",
        "dst_start_ms": 0,
        "dst_end_ms": 1500,
    }))
    .unwrap();
    assert_eq!(legacy.tempo_factor, 1.0);
    assert_eq!(legacy.text, None);
    assert!(!legacy.isolate_vocals);
    assert_eq!(legacy.ducking_db, DEFAULT_DUCKING_DB);
    assert_eq!(
        (
            legacy.track,
            legacy.fade_in_ms,
            legacy.fade_out_ms,
            legacy.l_cut_tail_ms
        ),
        (0, 0, 0, 0)
    );

    let clamped: EdlSegment = serde_json::from_value(json!({
        "kind": "Match",
        "donor_file": "donor.mkv",
        "src_start_ms": 0,
        "src_end_ms": 1000,
        "dst_start_ms": 0,
        "dst_end_ms": 1000,
        "confidence": 0.9,
        "avg_hamming": 1.0,
        "manual_offset_ms": null,
        "tempo_factor": 2.5,
        "text": "Arlong Park!",
        "isolate_vocals": true,
        "ducking_db": -16.5,
        "track": 1,
        "fade_in_ms": 180,
        "fade_out_ms": 200,
        "l_cut_tail_ms": 320,
    }))
    .unwrap();
    assert_eq!(clamped.tempo_factor, MAX_SEGMENT_TEMPO);
    assert_eq!(clamped.text.as_deref(), Some("Arlong Park!"));
    assert!(clamped.isolate_vocals);
    assert_eq!(clamped.ducking_db, -16.5);
    assert_eq!(
        (
            clamped.track,
            clamped.fade_in_ms,
            clamped.fade_out_ms,
            clamped.l_cut_tail_ms
        ),
        (1, 180, 200, 320)
    );
    let mut main = clamped.clone();
    main.track = 0;
    main.dst_end_ms = 1500;
    let mut edl = Edl {
        segments: vec![main, clamped],
        ..Default::default()
    };
    assert_eq!(edl.duration_ms(), 1500);
    assert!(edl.first_invalid_segment().is_none());
    edl.segments[1].track = 0;
    assert_eq!(edl.first_invalid_segment(), Some(1));

    let low: EdlSegment = serde_json::from_value(json!({
        "kind": "Gap",
        "dst_start_ms": 0,
        "dst_end_ms": 500,
        "tempo_factor": 0.4,
    }))
    .unwrap();
    assert_eq!(low.tempo_factor, MIN_SEGMENT_TEMPO);
}

#[test]
fn audio_offset_report_round_trips() {
    assert_round_trip::<AudioOffsetReport>(json!({
        "global_offset_ms": -24.5,
        "drift_ms_per_minute": 1.25,
        "tempo_factor": 1.001,
        "sample_points": [
            {"timestamp_ms": 0, "offset_ms": -24.5},
            {"timestamp_ms": 60000, "offset_ms": -23.25},
        ],
    }));
}

#[test]
fn qa_reports_round_trip() {
    for verdict in ["Pass", "Warn", "Fail"] {
        let stage = json!({
            "stage": "match",
            "verdict": verdict,
            "metrics": {"coverage_pct": 97.5},
            "issues": [
                {"code": "risky_cut", "message": "Low confidence at cut", "timestamp_ms": 1000},
                {"code": "missing_metric", "message": "No drift estimate", "timestamp_ms": null},
            ],
            "debug_artifact_paths": ["debug/cuts.json"],
        });
        assert_round_trip::<StageQa>(stage.clone());
        assert_round_trip::<FinalQaReport>(json!({
            "score": 92,
            "verdict": verdict,
            "coverage_pct": 97.5,
            "risky_cuts_count": 1,
            "gap_pct": 2.5,
            "stage_reports": [stage],
        }));
    }
}

#[test]
fn qa_score_enforces_inclusive_bounds() {
    assert_round_trip::<QaScore>(json!(0));
    assert_round_trip::<QaScore>(json!(100));
    assert!(serde_json::from_value::<QaScore>(json!(101)).is_err());
    assert!(serde_json::from_value::<QaScore>(json!(-1)).is_err());
    assert!(matches!(
        QaScore::try_from(101),
        Err(PipelineError::InvalidQaScore(101))
    ));
}

#[test]
fn app_settings_defaults_and_normalizes_legacy_json() {
    let legacy = serde_json::from_value::<AppSettings>(json!({
        "libmpv_path": "  C:\\tools\\libmpv-2.dll  ",
        "inference_device": "GPU",
        "max_auto_stretch": 1.8,
        "auto_approve_min_score": 120.0,
        "preferred_studios": ["", " AniMedia "]
    }))
    .unwrap()
    .normalized();
    assert_eq!(legacy.jobs_dir, "jobs");
    assert_eq!(legacy.cache_dir, "cache");
    assert_eq!(legacy.output_dir, "output");
    assert_eq!(legacy.models_dir, "models");
    assert!(legacy.auto_clean_cache_on_approve);
    assert_eq!(legacy.libmpv_path.as_deref(), Some("C:\\tools\\libmpv-2.dll"));
    assert_eq!(legacy.inference_device, "auto");
    assert_eq!(legacy.pcm_cache_max_mb, 4096);
    assert_eq!(legacy.default_ducking_db, DEFAULT_DUCKING_DB);
    assert_eq!(legacy.max_auto_stretch, MAX_SEGMENT_TEMPO as f32);
    assert_eq!(legacy.max_l_cut_ms, 450);
    assert_eq!(legacy.auto_approve_min_score, 100.0);
    assert_eq!(legacy.preferred_studios, vec!["AniMedia"]);

    let json = serde_json::to_value(AppSettings::default()).unwrap();
    let round_trip: AppSettings = serde_json::from_value(json).unwrap();
    assert_eq!(round_trip, AppSettings::default());
}

#[test]
fn jp_volume_envelope_normalizes_and_interpolates_with_edge_clamping() {
    assert_eq!(evaluate_envelope_gain(&[], 500.0), 1.0);
    let points = normalize_jp_volume_envelope(&[
        EnvelopePoint { time_ms: 2_000, gain: 0.0 },
        EnvelopePoint { time_ms: 1_000, gain: 1.5 },
        EnvelopePoint { time_ms: 1_000, gain: 0.8 },
        EnvelopePoint { time_ms: 3_000, gain: -0.2 },
    ]);
    assert_eq!(
        points,
        vec![
            EnvelopePoint { time_ms: 1_000, gain: 0.8 },
            EnvelopePoint { time_ms: 2_000, gain: 0.0 },
            EnvelopePoint { time_ms: 3_000, gain: 0.0 },
        ]
    );
    assert!((evaluate_envelope_gain(&points, 250.0) - 0.8).abs() < 1e-6);
    assert!((evaluate_envelope_gain(&points, 1_500.0) - 0.4).abs() < 1e-6);
    assert!((evaluate_envelope_gain(&points, 2_000.0) - 0.0).abs() < 1e-6);
    assert!((evaluate_envelope_gain(&points, 5_000.0) - 0.0).abs() < 1e-6);
}
