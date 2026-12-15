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
