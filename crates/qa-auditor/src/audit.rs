//! Audit the assembled MKV and persist the final job verdict and findings.

mod media;
#[cfg(test)]
mod tests;

use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    time::Duration,
};

use audio_engine::safe_cut::{RiskReason, SafeCutReport};
use core_types::{
    Edl, EdlSegmentKind, FinalQaReport, JobStatus, QaIssue, QaScore, QaVerdict, StageQa,
};
use serde::{Deserialize, Serialize};
use storage::{Job, JobCheckpoint, Repository, StorageError};
use thiserror::Error;

pub const REPORT_FILE: &str = "report.json";
pub const QA_REEL_FILE: &str = "qa_reel.mp3";
pub const STAGE: &str = "audit";
const MAX_DELTA_MS: f64 = 100.0;
const MAX_TRUE_PEAK_DBTP: f64 = -0.5;
const MAX_JUMP_LU: f64 = 4.0;
const VOICEOVER_MAX_JUMP_LU: f64 = 20.0;
const VOICEOVER_SILENCE_FLOOR_LUFS: f64 = -35.0;
const SEVERE_SUBTITLE_CUT_RMS: f64 = 0.10;

#[derive(Debug, Clone)]
pub struct AuditOptions {
    pub ffmpeg: PathBuf,
    pub ffprobe: PathBuf,
    pub watchdog: Duration,
    pub auto_approve_min_score: u8,
}

impl Default for AuditOptions {
    fn default() -> Self {
        Self {
            ffmpeg: "ffmpeg".into(),
            ffprobe: "ffprobe".into(),
            watchdog: Duration::from_secs(600),
            auto_approve_min_score: 90,
        }
    }
}

#[derive(Debug, Serialize, Deserialize)]
pub struct AuditReport {
    pub quality_score: QaScore,
    pub verdict: JobStatus,
    pub container_ok: bool,
    pub critical_risky_cuts: usize,
    pub reel_timestamps_ms: Vec<u64>,
    pub qa: FinalQaReport,
}

impl AuditReport {
    pub fn issues(&self) -> impl Iterator<Item = &QaIssue> {
        self.qa.stage_reports.iter().flat_map(|stage| &stage.issues)
    }

    /// Unique cut timestamps that triggered critical `RISKY_CUT` failures
    /// (`SPEECH_ENERGY_AT_CUT` or severe `SUBTITLE_COLLISION`).
    pub fn critical_cut_timestamps(&self) -> Vec<u64> {
        let mut points: BTreeSet<u64> = self
            .issues()
            .filter(|issue| issue.code == "RISKY_CUT")
            .filter_map(|issue| issue.timestamp_ms)
            .collect();
        if points.is_empty() && self.critical_risky_cuts > 0 {
            points.extend(self.reel_timestamps_ms.iter().copied());
        }
        points.into_iter().collect()
    }

    pub async fn save_checkpoint(
        &self,
        repository: &Repository,
        job: &Job,
    ) -> Result<i64, StorageError> {
        let checkpoint = JobCheckpoint {
            status: self.verdict,
            stage: STAGE.into(),
            progress_pct: 100.0,
            error: (self.verdict == JobStatus::Failed).then(|| {
                if self.container_ok {
                    format!("final QA score {}", u8::from(self.quality_score))
                } else {
                    "final MKV failed integrity or stream validation".into()
                }
            }),
            ..job.checkpoint.clone()
        };
        let issues: Vec<_> = self.issues().cloned().collect();
        repository
            .update_checkpoint_with_qa(&job.id, job.revision, &checkpoint, STAGE, &issues)
            .await
    }
}

#[derive(Debug, Error)]
pub enum AuditError {
    #[error(transparent)]
    Io(#[from] io::Error),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
    #[error(transparent)]
    Edl(#[from] super::VisualDebugError),
    #[error("{program} timed out after {timeout:?}")]
    Timeout { program: String, timeout: Duration },
    #[error("{program} failed: {details}")]
    Tool { program: String, details: String },
}

/// Audit the Russian mix, with cut positions from the EDL used to build it.
/// A broken file still produces a report and can be recorded as a failed job.
pub async fn audit(
    final_mkv: &Path,
    edl: &Edl,
    safe_cuts: Option<&SafeCutReport>,
    output_dir: &Path,
    options: &AuditOptions,
) -> Result<AuditReport, AuditError> {
    super::validate(edl)?;
    let timeline = Timeline::from_edl(edl);
    let mut issues = Vec::new();
    let mut metrics = BTreeMap::new();
    let mut reel_points = timeline.gap_transitions.clone();
    let mut risky_points = BTreeSet::new();
    let mut minor_subtitle_warnings = 0usize;
    if let Some(safe_cuts) = safe_cuts {
        for cut in &safe_cuts.cuts {
            if let Some(finding) = &cut.issue {
                let peak_rms = cut
                    .pre_rms_50ms
                    .into_iter()
                    .chain(cut.post_rms_50ms)
                    .fold(0.0_f64, f64::max);
                match finding.reason {
                    RiskReason::SpeechEnergyAtCut => {
                        risky_points.insert(cut.refined_ms);
                        issues.push(issue(
                            "RISKY_CUT",
                            format!(
                                "SPEECH_ENERGY_AT_CUT (pre/post 50 ms RMS: {:?} / {:?})",
                                cut.pre_rms_50ms, cut.post_rms_50ms
                            ),
                            Some(cut.refined_ms),
                        ));
                    }
                    RiskReason::SubtitleCollision if peak_rms > SEVERE_SUBTITLE_CUT_RMS => {
                        risky_points.insert(cut.refined_ms);
                        issues.push(issue(
                            "RISKY_CUT",
                            format!(
                                "SUBTITLE_COLLISION (pre/post 50 ms RMS: {:?} / {:?})",
                                cut.pre_rms_50ms, cut.post_rms_50ms
                            ),
                            Some(cut.refined_ms),
                        ));
                    }
                    RiskReason::SubtitleCollision => {
                        minor_subtitle_warnings += 1;
                        issues.push(issue(
                            "SUBTITLE_COLLISION",
                            format!(
                                "Minor subtitle overlap without severe speech discontinuity (pre/post 50 ms RMS: {:?} / {:?})",
                                cut.pre_rms_50ms, cut.post_rms_50ms
                            ),
                            Some(cut.refined_ms),
                        ));
                    }
                }
            }
        }
        reel_points.extend(&risky_points);
    }
    let missing_cut_qa = safe_cuts.is_none() && !timeline.cuts.is_empty();
    if missing_cut_qa {
        issues.push(issue(
            "SAFE_CUT_QA_MISSING",
            "Safe-cut findings were unavailable",
            None,
        ));
    }
    for &point in &timeline.gap_transitions {
        issues.push(issue(
            "GAP_TRANSITION",
            "Transition between the donor dub and Japanese fallback",
            Some(point),
        ));
    }

    fs::create_dir_all(output_dir)?;
    let work = tempfile::tempdir_in(output_dir)?;
    let mut media_ok = true;
    let mut duration_bad = false;
    let mut clipping = false;
    let mut jumps = 0;
    let staged_reel = work.path().join("qa_reel.mp3.part");
    let mut reel_timestamps_ms = Vec::new();
    match media::inspect(final_mkv, work.path(), options).await? {
        Err(issue) => {
            media_ok = false;
            issues.push(issue);
        }
        Ok(probe) => {
            let delta = (probe.video_ms - probe.russian_ms).abs();
            metrics.extend([
                ("video_duration_ms".into(), probe.video_ms),
                ("russian_duration_ms".into(), probe.russian_ms),
                ("audio_video_delta_ms".into(), delta),
            ]);
            duration_bad = delta + 1e-6 >= MAX_DELTA_MS;
            if duration_bad {
                issues.push(issue(
                    "DURATION_DELTA",
                    format!("Russian audio and video differ by {delta:.1} ms"),
                    None,
                ));
            }
            let loudness = media::scan_loudness(final_mkv, probe.russian, options).await?;
            if let Some((dbtp, time)) = loudness.peak {
                metrics.insert("true_peak_dbtp".into(), dbtp);
                clipping = dbtp > MAX_TRUE_PEAK_DBTP;
                if clipping {
                    issues.push(issue(
                        "CLIPPING",
                        format!("True peak is {dbtp:.2} dBTP"),
                        Some(time),
                    ));
                }
            }
            let voice_over = is_single_track_voice_over(output_dir);
            let max_jump_lu = if voice_over {
                VOICEOVER_MAX_JUMP_LU
            } else {
                MAX_JUMP_LU
            };
            let min_lu = voice_over.then_some(VOICEOVER_SILENCE_FLOOR_LUFS);
            for &cut in &timeline.cuts {
                if let Some(jump) = loudness
                    .jump_at_with_floor(cut, min_lu)
                    .filter(|jump| *jump > max_jump_lu)
                {
                    jumps += 1;
                    issues.push(issue(
                        "LOUDNESS_JUMP",
                        format!("Momentary loudness changes by {jump:.2} LU across this cut"),
                        Some(cut),
                    ));
                }
            }
            let audio_end = probe.russian_end_ms.ceil() as u64;
            reel_timestamps_ms.extend(
                reel_points
                    .into_iter()
                    .filter(|point| point.saturating_sub(2_000) < audio_end),
            );
            if !reel_timestamps_ms.is_empty() {
                media::build_reel(
                    &loudness.audio.pcm,
                    audio_end,
                    &reel_timestamps_ms,
                    &staged_reel,
                    options,
                )
                .await?;
            }
        }
    }

    metrics.insert("loudness_jumps".into(), jumps as f64);
    metrics.insert(
        "subtitle_collision_warnings".into(),
        minor_subtitle_warnings as f64,
    );
    let gap_pct = 100.0 - timeline.coverage_pct;
    let risky = risky_points.len();
    // Coverage is weighted separately from measured audio defects and risky edits.
    let penalty = ((gap_pct / 2.0).ceil() as usize).min(30)
        + usize::from(duration_bad) * 20
        + usize::from(clipping) * 12
        + jumps.min(6) * 4
        + risky.min(10) * 3;
    let mut score = if media_ok {
        100_usize.saturating_sub(penalty) as u8
    } else {
        0
    };
    if missing_cut_qa {
        score = score.min(89);
    }
    if risky > 5 {
        score = score.min(69);
    }
    let verdict =
        disposition_with_min_score(score, risky, media_ok, options.auto_approve_min_score);
    let qa_verdict = match verdict {
        JobStatus::AutoApprove => QaVerdict::Pass,
        JobStatus::NeedsReview => QaVerdict::Warn,
        _ => QaVerdict::Fail,
    };
    let score = QaScore::try_from(score).expect("computed final QA score is in range");
    let reel = output_dir.join(QA_REEL_FILE);
    let mut debug_artifact_paths = Vec::new();
    if reel_timestamps_ms.is_empty() {
        match fs::remove_file(&reel) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
    } else {
        fs::OpenOptions::new()
            .write(true)
            .open(&staged_reel)?
            .sync_all()?;
        fs::rename(&staged_reel, &reel)?;
        debug_artifact_paths.push(reel);
    }
    let report = AuditReport {
        quality_score: score,
        verdict,
        container_ok: media_ok,
        critical_risky_cuts: risky,
        reel_timestamps_ms,
        qa: FinalQaReport {
            score,
            verdict: qa_verdict,
            coverage_pct: timeline.coverage_pct,
            risky_cuts_count: risky as u64,
            gap_pct,
            stage_reports: vec![StageQa {
                stage: STAGE.into(),
                verdict: qa_verdict,
                metrics,
                issues,
                debug_artifact_paths,
            }],
        },
    };
    let mut json = tempfile::NamedTempFile::new_in(output_dir)?;
    serde_json::to_writer_pretty(&mut json, &report)?;
    writeln!(json)?;
    json.as_file().sync_all()?;
    json.persist(output_dir.join(REPORT_FILE))
        .map_err(|error| error.error)?;
    Ok(report)
}

#[cfg(test)]
fn disposition(score: u8, risky: usize, media_ok: bool) -> JobStatus {
    disposition_with_min_score(score, risky, media_ok, 90)
}

fn disposition_with_min_score(
    score: u8,
    risky: usize,
    media_ok: bool,
    min_auto_approve_score: u8,
) -> JobStatus {
    if !media_ok || score < 70 || risky > 5 {
        JobStatus::Failed
    } else if score < min_auto_approve_score.clamp(50, 100) || risky > 0 {
        JobStatus::NeedsReview
    } else {
        JobStatus::AutoApprove
    }
}

#[derive(Deserialize)]
struct IngestQaMeta {
    audio: Option<IngestAudioMeta>,
}

#[derive(Deserialize)]
struct IngestAudioMeta {
    donor_japanese_stream: Option<u32>,
    donor_russian_stream: Option<u32>,
}

fn is_single_track_voice_over(output_dir: &Path) -> bool {
    let Ok(bytes) = fs::read(output_dir.join("ingest_qa.json")) else {
        return false;
    };
    let Ok(ingest) = serde_json::from_slice::<IngestQaMeta>(&bytes) else {
        return false;
    };
    ingest.audio.is_some_and(|audio| {
        audio.donor_japanese_stream.is_none() && audio.donor_russian_stream.is_some()
    })
}

fn issue(code: &str, message: impl Into<String>, timestamp_ms: Option<u64>) -> QaIssue {
    QaIssue {
        code: code.into(),
        message: message.into(),
        timestamp_ms,
    }
}

struct Timeline {
    coverage_pct: f64,
    cuts: BTreeSet<u64>,
    gap_transitions: BTreeSet<u64>,
}

impl Timeline {
    fn from_edl(edl: &Edl) -> Self {
        let end = edl.duration_ms();
        let mut cuts = BTreeSet::new();
        let mut gap_transitions = BTreeSet::new();
        let mut covered_ranges: Vec<(u64, u64)> = Vec::new();
        for segment in &edl.segments {
            if !matches!(segment.kind, EdlSegmentKind::Match { .. }) {
                continue;
            }
            let start = segment.dst_start_ms;
            covered_ranges.push((start, segment.dst_end_ms));
            if start > 0 {
                cuts.insert(start);
            }
            if segment.dst_end_ms < end {
                cuts.insert(segment.dst_end_ms);
            }
        }
        covered_ranges.sort_unstable();
        let mut merged_ranges: Vec<(u64, u64)> = Vec::new();
        for (start, seg_end) in covered_ranges {
            if let Some((_, last_end)) = merged_ranges.last_mut()
                && start <= *last_end
            {
                *last_end = (*last_end).max(seg_end);
            } else {
                merged_ranges.push((start, seg_end));
            }
        }
        let mut covered = 0_u64;
        for (start, seg_end) in merged_ranges {
            covered += seg_end - start;
            if start > 0 {
                gap_transitions.insert(start);
            }
            if seg_end < end {
                gap_transitions.insert(seg_end);
            }
        }
        let coverage_pct = if end > 0 {
            100.0 * covered as f64 / end as f64
        } else {
            0.0
        };
        Self {
            coverage_pct,
            cuts,
            gap_transitions,
        }
    }
}
