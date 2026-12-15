use std::{
    collections::BTreeMap,
    fs, io,
    path::{Path, PathBuf},
    time::Duration,
};

use anyhow::{Context, Result, bail};
use audio_engine::{
    CalibrationOptions, DonorStreams, OFFSET_QA_FILE,
    assembly::{AssemblyOptions, FINAL_MKV_FILE},
    safe_cut::{SAFE_CUT_EDL_FILE, SAFE_CUT_QA_FILE},
};
use core_types::{AudioOffsetReport, Edl, EdlSegmentKind, JobStatus, Manifest, QaVerdict};
use matcher::{
    INGEST_QA_FILE, IngestReport,
    fingerprint::FingerprintExtractor,
    matching::{EDL_FILE, MATCHER_QA_FILE},
};
use pipeline::{
    FinalVerdict, QueuedJob, Stage, StageError, StageOutcome, StageProgress, StageRunner,
};
use qa_auditor::audit::{AuditOptions, QA_REEL_FILE, REPORT_FILE};
use serde::{Deserialize, de::DeserializeOwned};

const WATCHDOG: Duration = Duration::from_secs(600);

pub(super) struct LocalRunner {
    root: PathBuf,
}

#[derive(Deserialize)]
struct Source {
    one_pace: PathBuf,
    donor: PathBuf,
    studio: Option<String>,
    reference_audio_stream: Option<u32>,
    donor_ru_stream: Option<u32>,
}

impl LocalRunner {
    pub fn new(root: PathBuf) -> Self {
        Self { root }
    }

    fn source(&self, job: &QueuedJob) -> Result<Option<Source>> {
        let path = self.root.join("sources.json");
        let mut sources: BTreeMap<String, Source> = read_json(&path)?.unwrap_or_default();
        let Some(source) = sources.remove(&job.episode_id) else {
            return Ok(None);
        };
        if source
            .studio
            .as_deref()
            .is_some_and(|studio| !studio.eq_ignore_ascii_case(&job.studio))
        {
            bail!("The local donor studio does not match {}", job.studio);
        }
        Ok(Some(source))
    }

    async fn process(&self, job: &QueuedJob, progress: &StageProgress) -> Result<StageOutcome> {
        let dir = super::job_dir(job)?;
        fs::create_dir_all(dir)?;
        let now = chrono::Utc::now();
        let mut manifest = read_json::<Manifest>(&job.manifest_path)?.unwrap_or_else(|| Manifest {
            job_id: job.event.job_id.clone(),
            metadata: BTreeMap::new(),
            source_paths: BTreeMap::new(),
            stage: job.event.stage.name().into(),
            status: JobStatus::Running,
            artifacts: BTreeMap::new(),
            created_at: now,
            updated_at: now,
        });
        let stage = job.event.stage;
        if manifest.job_id != job.event.job_id {
            bail!("Job manifest ID does not match the queue");
        }
        if matches!(stage, Stage::Download | Stage::Ingest) {
            if let Some(source) = self.source(job)? {
                manifest
                    .source_paths
                    .insert("one_pace".into(), self.root.join(source.one_pace));
                manifest
                    .source_paths
                    .insert("donor".into(), self.root.join(source.donor));
                for (key, index) in [
                    ("reference_audio_stream", source.reference_audio_stream),
                    ("donor_ru_stream", source.donor_ru_stream),
                ] {
                    if let Some(index) = index {
                        manifest.metadata.insert(key.into(), index.into());
                    }
                }
            }
        }
        let source = |key| {
            manifest.source_paths.get(key).cloned().with_context(|| {
                format!(
                    "Add local media for {} to {}",
                    job.episode_id,
                    self.root.join("sources.json").display()
                )
            })
        };
        let reference = source("one_pace")?;
        let donor = source("donor")?;
        let index = |key| {
            manifest
                .metadata
                .get(key)
                .and_then(|value| value.as_u64())
                .and_then(|value| u32::try_from(value).ok())
        };
        let reference_override = index("reference_audio_stream");
        let russian_override = index("donor_ru_stream");
        let raw_edl = manifest
            .artifacts
            .get("edl")
            .cloned()
            .unwrap_or_else(|| dir.join(EDL_FILE));

        let outcome = match stage {
            Stage::Download => {
                for path in [&reference, &donor] {
                    if !path.is_file() {
                        bail!("Media file is unavailable at {}", path.display());
                    }
                }
                StageOutcome::Advance(Vec::new())
            }
            Stage::Ingest => {
                let mut options = matcher::IngestOptions::new(reference, donor, dir.to_owned());
                options.watchdog = WATCHDOG;
                options.reference_audio_stream = reference_override;
                let report = matcher::ingest(&options).await?;
                manifest
                    .artifacts
                    .insert("ingest_qa".into(), dir.join(INGEST_QA_FILE));
                match report.status {
                    JobStatus::Failed => {
                        StageOutcome::Finish(FinalVerdict::Failed, report.qa.issues)
                    }
                    JobStatus::WaitUserTrack if russian_override.is_none() => {
                        StageOutcome::WaitUserTrack(report.qa.issues)
                    }
                    _ => StageOutcome::Advance(report.qa.issues),
                }
            }
            Stage::Match => {
                let output = matcher::matching::match_media(
                    &FingerprintExtractor::default(),
                    &reference,
                    &[donor],
                    dir,
                    matcher::matching::MatchOptions::default(),
                )
                .await?;
                manifest.artifacts.insert("edl".into(), dir.join(EDL_FILE));
                manifest
                    .artifacts
                    .insert("matcher_qa".into(), dir.join(MATCHER_QA_FILE));
                if output.qa.verdict == QaVerdict::Fail {
                    StageOutcome::Finish(FinalVerdict::Failed, output.qa.issues)
                } else {
                    StageOutcome::Advance(output.qa.issues)
                }
            }
            Stage::Calibrate | Stage::BuildAudio => {
                let edl: Edl = read_json(&raw_edl)?.context("The matcher EDL is unavailable")?;
                let ingest: IngestReport = read_json(&dir.join(INGEST_QA_FILE))?
                    .context("The ingest report is unavailable")?;
                let mut media = CalibrationOptions {
                    watchdog: WATCHDOG,
                    reference_japanese_stream: reference_override
                        .or(ingest.audio.reference_japanese_stream),
                    ..Default::default()
                };
                for segment in &edl.segments {
                    if let EdlSegmentKind::Match { donor_file, .. } = &segment.kind {
                        let known = *donor_file == ingest.donor.path;
                        media
                            .donor_streams
                            .entry(donor_file.clone())
                            .or_insert(DonorStreams {
                                russian: russian_override
                                    .or(ingest.audio.donor_russian_stream.filter(|_| known)),
                                japanese: ingest.audio.donor_japanese_stream.filter(|_| known),
                            });
                    }
                }
                if stage == Stage::Calibrate {
                    let report = audio_engine::calibrate(&edl, &reference, dir, &media).await?;
                    manifest
                        .artifacts
                        .insert("offset_qa".into(), dir.join(OFFSET_QA_FILE));
                    StageOutcome::Advance(report.qa.issues)
                } else {
                    let offset: Option<AudioOffsetReport> = read_json(&dir.join(OFFSET_QA_FILE))?;
                    audio_engine::safe_cut::refine_edl_file(&raw_edl, &reference, dir, &media)
                        .await?;
                    progress.report(25.0);
                    let refined = dir.join(SAFE_CUT_EDL_FILE);
                    let edl: Edl =
                        read_json(&refined)?.context("The refined EDL is unavailable")?;
                    let output = audio_engine::assembly::assemble(
                        &edl,
                        &reference,
                        offset.as_ref(),
                        dir,
                        &AssemblyOptions {
                            media,
                            ..Default::default()
                        },
                    )
                    .await?;
                    manifest.artifacts.extend([
                        ("build_audio_edl".into(), refined),
                        ("safe_cut_qa".into(), dir.join(SAFE_CUT_QA_FILE)),
                        ("final_mkv".into(), output.final_mkv),
                        ("telegram_mp4".into(), output.telegram_mp4),
                    ]);
                    StageOutcome::Advance(Vec::new())
                }
            }
            Stage::Audit => {
                let edl: Edl = read_json(&dir.join(SAFE_CUT_EDL_FILE))?
                    .context("The refined EDL is unavailable")?;
                let safe_cuts = read_json(&dir.join(SAFE_CUT_QA_FILE))?;
                let report = qa_auditor::audit::audit(
                    &dir.join(FINAL_MKV_FILE),
                    &edl,
                    safe_cuts.as_ref(),
                    dir,
                    &AuditOptions::default(),
                )
                .await?;
                manifest
                    .artifacts
                    .insert("report".into(), dir.join(REPORT_FILE));
                if report.reel_timestamps_ms.is_empty() {
                    manifest.artifacts.remove("qa_reel");
                } else {
                    manifest
                        .artifacts
                        .insert("qa_reel".into(), dir.join(QA_REEL_FILE));
                }
                let verdict = match report.verdict {
                    JobStatus::AutoApprove => FinalVerdict::AutoApprove,
                    JobStatus::NeedsReview => FinalVerdict::NeedsReview,
                    _ => FinalVerdict::Failed,
                };
                StageOutcome::Finish(verdict, report.issues().cloned().collect())
            }
            Stage::Upload => bail!("Telegram upload is unavailable in the desktop local worker"),
        };
        manifest.updated_at = chrono::Utc::now();
        let mut temp = tempfile::NamedTempFile::new_in(dir)?;
        serde_json::to_writer_pretty(&mut temp, &manifest)?;
        temp.as_file().sync_all()?;
        temp.persist(&job.manifest_path)
            .map_err(|error| error.error)?;
        Ok(outcome)
    }
}

impl StageRunner for LocalRunner {
    fn interruptible(&self, stage: Stage) -> bool {
        stage != Stage::Calibrate
    }

    async fn run_stage(
        &self,
        job: QueuedJob,
        progress: StageProgress,
    ) -> Result<StageOutcome, StageError> {
        Ok(self.process(&job, &progress).await?)
    }
}

pub(super) fn read_json<T: DeserializeOwned>(path: &Path) -> Result<Option<T>> {
    match fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes)
            .map(Some)
            .with_context(|| format!("Invalid JSON in {}", path.display())),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error).with_context(|| format!("Could not read {}", path.display())),
    }
}
