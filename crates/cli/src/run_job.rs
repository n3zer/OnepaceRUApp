use std::{
    collections::{BTreeMap, HashSet},
    fs,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use anyhow::{Context, Result, bail};
use audio_engine::{
    DonorStreams, OFFSET_QA_FILE,
    assembly::FINAL_MKV_FILE,
    safe_cut::{SAFE_CUT_EDL_FILE, SAFE_CUT_QA_FILE, refine_edl_file},
};
use clap::{Args, Subcommand};
use core_types::{Edl, JobStatus, Manifest, StageQa};
use pipeline::{
    BatchRequest, EpisodeSelection, FinalVerdict, PipelineManager, QueuedJob, RunScope, Stage,
    StageError, StageOutcome, StageProgress, StageRunner,
};
use qa_auditor::audit::{AuditOptions, QA_REEL_FILE, REPORT_FILE};
use serde::Deserialize;
use tracing::Instrument;

use super::{
    BuildAudioArgs, CalibrateArgs, IngestArgs, JobArgs, MatchArgs, audio_options, build_audio,
    calibrate, ingest_report, init_logging, lock_manifest, match_episode, parse_job_id,
    read_optional_json, write_manifest,
};

#[derive(Args)]
pub(super) struct RunJobArgs {
    #[arg(long, global = true, default_value = "onepace.db")]
    database: PathBuf,
    #[arg(long, global = true, value_parser = parse_job_id, conflicts_with = "batch_id")]
    job_id: Option<String>,
    #[arg(long, global = true)]
    batch_id: Option<String>,
    /// Local media map keyed by catalog episode ID. Paths are relative to this file.
    #[arg(long, global = true)]
    sources: Option<PathBuf>,
    #[arg(long, global = true, default_value_t = 1, value_parser = clap::value_parser!(u8).range(1..=2))]
    cpu_limit: u8,
    #[arg(long, global = true, default_value_t = 600, value_parser = clap::value_parser!(u64).range(1..))]
    watchdog_secs: u64,
    #[command(subcommand)]
    action: Option<Action>,
}

#[derive(Subcommand)]
enum Action {
    /// Enqueue catalog episodes, or all episodes in a catalog arc, for a studio.
    Enqueue {
        #[arg(long, required_unless_present = "arc", conflicts_with = "arc")]
        episode: Vec<String>,
        #[arg(long)]
        arc: Option<String>,
        #[arg(long)]
        studio: String,
        #[arg(long, default_value_t = 0)]
        priority: i64,
    },
    /// List queue state, optionally filtered by job or batch ID.
    Status,
    /// Pause the selected job at its next stage boundary.
    Pause,
    /// Return the selected job to the queue.
    Resume,
    /// Cancel the selected job, interrupting any active stage.
    Cancel,
    /// Change the selected job's priority. Higher values run first.
    Reprioritize { priority: i64 },
}

pub(super) async fn run(args: RunJobArgs) -> Result<()> {
    init_logging(args.job_id.as_deref().unwrap_or("pipeline"))?;
    let manager = PipelineManager::open(
        &args.database,
        Path::new("jobs"),
        usize::from(args.cpu_limit),
    )
    .await?;
    let scope = match (&args.job_id, &args.batch_id) {
        (Some(id), _) => RunScope::Job(id.clone()),
        (_, Some(id)) => RunScope::Batch(id.clone()),
        _ => RunScope::All,
    };
    let job_id = || {
        args.job_id
            .as_deref()
            .context("provide --job-id for this operation")
    };
    match args.action {
        Some(Action::Enqueue {
            episode,
            arc,
            studio,
            priority,
        }) => {
            let episodes = arc.map_or(EpisodeSelection::Episodes(episode), EpisodeSelection::Arc);
            let batch = manager
                .enqueue(BatchRequest {
                    episodes,
                    studio,
                    priority,
                })
                .await?;
            println!("{}", serde_json::to_string_pretty(&batch)?);
        }
        Some(Action::Status) => println!(
            "{}",
            serde_json::to_string_pretty(&manager.jobs(&scope).await?)?
        ),
        Some(Action::Pause) => manager.pause(job_id()?).await?,
        Some(Action::Resume) => manager.resume(job_id()?).await?,
        Some(Action::Cancel) => manager.cancel(job_id()?).await?,
        Some(Action::Reprioritize { priority }) => {
            manager.reprioritize(job_id()?, priority).await?
        }
        None => {
            let selected = manager.jobs(&scope).await?;
            if args.job_id.is_some() && selected.is_empty() {
                bail!("job is missing from the pipeline queue; enqueue its catalog episode first");
            }
            let mut ran: HashSet<_> = selected
                .into_iter()
                .filter(|job| job.event.queue_state == pipeline::QueueState::Queued)
                .map(|job| job.event.job_id)
                .collect();
            let runner = Arc::new(LocalRunner {
                sources: read_sources(args.sources.as_deref())?,
                watchdog_secs: args.watchdog_secs,
            });
            let mut progress = manager.subscribe();
            let mut log = |event: pipeline::ProgressEvent| {
                if event.status == JobStatus::Running {
                    ran.insert(event.job_id.clone());
                }
                tracing::info!(job_id = %event.job_id, stage = event.stage.name(), progress_pct = event.progress_pct,
                    status = ?event.status, queue_state = ?event.queue_state, "Pipeline progress");
            };
            let worker = manager.run(scope.clone(), runner);
            tokio::pin!(worker);
            loop {
                tokio::select! {
                    result = &mut worker => { result?; break; }
                    event = progress.recv() => match event {
                        Ok(event) => log(event),
                        Err(tokio::sync::broadcast::error::RecvError::Lagged(skipped)) => tracing::warn!(skipped, "Skipped pipeline progress events"),
                        Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
                    }
                }
            }
            while let Ok(event) = progress.try_recv() {
                log(event);
            }
            let failed: Vec<_> = manager
                .jobs(&scope)
                .await?
                .into_iter()
                .filter(|job| {
                    job.event.status == JobStatus::Failed
                        && job.event.queue_state == pipeline::QueueState::Finished
                        && ran.contains(&job.event.job_id)
                })
                .map(|job| job.event.job_id)
                .collect();
            if !failed.is_empty() {
                bail!("pipeline jobs failed: {}", failed.join(", "));
            }
        }
    }
    Ok(())
}

#[derive(Clone, Deserialize)]
struct LocalSources {
    one_pace: PathBuf,
    donor: PathBuf,
    studio: Option<String>,
    reference_audio_stream: Option<u32>,
    donor_ru_stream: Option<u32>,
}

fn read_sources(path: Option<&Path>) -> Result<BTreeMap<String, LocalSources>> {
    let Some(path) = path else {
        return Ok(BTreeMap::new());
    };
    let base = std::path::absolute(path)?
        .parent()
        .context("source map must be a file")?
        .to_owned();
    let mut sources: BTreeMap<String, LocalSources> =
        read_optional_json(path)?.with_context(|| format!("could not find {}", path.display()))?;
    for source in sources.values_mut() {
        source.one_pace = base.join(&source.one_pace);
        source.donor = base.join(&source.donor);
    }
    Ok(sources)
}

struct LocalRunner {
    sources: BTreeMap<String, LocalSources>,
    watchdog_secs: u64,
}

impl StageRunner for LocalRunner {
    fn interruptible(&self, stage: Stage) -> bool {
        // Calibration launches blocking FFT work that outlives a dropped future.
        stage != Stage::Calibrate
    }

    async fn run_stage(
        &self,
        job: QueuedJob,
        progress: StageProgress,
    ) -> Result<StageOutcome, StageError> {
        let span =
            tracing::info_span!("job", job_id = %job.event.job_id, stage = job.event.stage.name());
        async move {
            let outcome = self.process(&job).await?;
            progress.report(100.0);
            Ok(outcome)
        }
        .instrument(span)
        .await
    }
}

impl LocalRunner {
    async fn process(&self, item: &QueuedJob) -> Result<StageOutcome> {
        let job = JobArgs {
            job_id: item.event.job_id.clone(),
        };
        let path = &item.manifest_path;
        let directory = path.parent().context("job manifest needs a directory")?;
        let edl = directory.join(matcher::matching::EDL_FILE);
        let mut manifest: Option<Manifest> = read_optional_json(path)?;
        let source = self.sources.get(&item.episode_id);
        if let Some(studio) = source.and_then(|source| source.studio.as_deref()) {
            if !studio.eq_ignore_ascii_case(&item.studio) {
                bail!(
                    "configured donor studio {studio} does not match requested studio {}",
                    item.studio
                );
            }
        }
        let stream = |name| {
            manifest
                .as_ref()?
                .metadata
                .get(name)?
                .as_u64()
                .and_then(|index| u32::try_from(index).ok())
        };
        let reference_audio_stream = source
            .and_then(|source| source.reference_audio_stream)
            .or_else(|| stream("reference_audio_stream"));
        let donor_ru_stream = source
            .and_then(|source| source.donor_ru_stream)
            .or_else(|| stream("donor_ru_stream"));
        let watchdog_secs = self.watchdog_secs;
        let issues = match item.event.stage {
            Stage::Download => {
                // This CLI runner resolves local media. A network-backed runner
                // can use the same scheduler and download permits.
                let source = source.with_context(|| {
                    format!(
                        "provide --sources with local media for catalog episode {}",
                        item.episode_id
                    )
                })?;
                for path in [&source.one_pace, &source.donor] {
                    if !fs::metadata(path)
                        .with_context(|| format!("could not read {}", path.display()))?
                        .is_file()
                    {
                        bail!("expected a media file at {}", path.display());
                    }
                }
                fs::create_dir_all(directory)?;
                let _lock = lock_manifest(directory)?;
                let now = chrono::Utc::now();
                let manifest = manifest.get_or_insert_with(|| Manifest {
                    job_id: job.job_id.clone(),
                    metadata: BTreeMap::new(),
                    source_paths: BTreeMap::new(),
                    artifacts: BTreeMap::new(),
                    stage: "download".into(),
                    status: JobStatus::Running,
                    created_at: now,
                    updated_at: now,
                });
                manifest
                    .source_paths
                    .insert("one_pace".into(), source.one_pace.clone());
                manifest
                    .source_paths
                    .insert("donor".into(), source.donor.clone());
                manifest
                    .metadata
                    .insert("episode_id".into(), item.episode_id.clone().into());
                manifest
                    .metadata
                    .insert("studio".into(), item.studio.clone().into());
                if let Some(index) = reference_audio_stream {
                    manifest
                        .metadata
                        .insert("reference_audio_stream".into(), index.into());
                }
                if let Some(index) = donor_ru_stream {
                    manifest
                        .metadata
                        .insert("donor_ru_stream".into(), index.into());
                }
                write_manifest(path, manifest)?;
                Vec::new()
            }
            Stage::Ingest => {
                let manifest = manifest
                    .as_ref()
                    .context("download stage did not write a manifest")?;
                let one_pace = manifest
                    .source_paths
                    .get("one_pace")
                    .context("missing One Pace media")?
                    .clone();
                let donor = manifest
                    .source_paths
                    .get("donor")
                    .context("missing donor media")?
                    .clone();
                let report = ingest_report(IngestArgs {
                    job,
                    one_pace,
                    donor,
                    reference_audio_stream,
                    watchdog_secs,
                })
                .await?;
                if report.status == JobStatus::Failed {
                    return Ok(StageOutcome::Finish(FinalVerdict::Failed, report.qa.issues));
                }
                if report.status == JobStatus::WaitUserTrack && donor_ru_stream.is_none() {
                    return Ok(StageOutcome::WaitUserTrack(report.qa.issues));
                }
                if source.is_some() {
                    let _lock = lock_manifest(directory)?;
                    let mut written: Manifest =
                        read_optional_json(path)?.context("missing ingest manifest")?;
                    if let Some(index) = reference_audio_stream {
                        written
                            .metadata
                            .insert("reference_audio_stream".into(), index.into());
                    }
                    if let Some(index) = donor_ru_stream {
                        written
                            .metadata
                            .insert("donor_ru_stream".into(), index.into());
                    }
                    write_manifest(path, &written)?;
                }
                report.qa.issues
            }
            Stage::Match => {
                match_episode(MatchArgs {
                    job,
                    one_pace: None,
                    donors: Vec::new(),
                    min_segment_frames: 45,
                })
                .await?;
                let qa: StageQa =
                    read_optional_json(&directory.join(matcher::matching::MATCHER_QA_FILE))?
                        .context("missing matcher QA")?;
                if qa.verdict == core_types::QaVerdict::Fail {
                    return Ok(StageOutcome::Finish(FinalVerdict::Failed, qa.issues));
                }
                qa.issues
            }
            Stage::Calibrate => {
                calibrate(CalibrateArgs {
                    job,
                    one_pace: None,
                    edl: Some(edl),
                    reference_audio_stream,
                    donor_jp_stream: None,
                    donor_ru_stream,
                    watchdog_secs,
                })
                .await?;
                let qa: audio_engine::CalibrationReport =
                    read_optional_json(&directory.join(OFFSET_QA_FILE))?
                        .context("missing calibration report")?;
                qa.qa.issues
            }
            Stage::BuildAudio => {
                let manifest = manifest.as_ref().context("missing job manifest")?;
                let reference = manifest
                    .source_paths
                    .get("one_pace")
                    .context("missing One Pace media")?;
                let timeline: Edl = read_optional_json(&edl)?.context("missing matcher EDL")?;
                let ingest = read_optional_json(&directory.join(matcher::INGEST_QA_FILE))?;
                let options = audio_options(
                    &timeline,
                    reference,
                    ingest.as_ref(),
                    reference_audio_stream,
                    DonorStreams {
                        japanese: None,
                        russian: donor_ru_stream,
                    },
                    watchdog_secs,
                );
                refine_edl_file(&edl, reference, directory, &options).await?;
                build_audio(BuildAudioArgs {
                    job,
                    one_pace: None,
                    edl: Some(directory.join(SAFE_CUT_EDL_FILE)),
                    offset_qa: None,
                    reference_audio_stream,
                    donor_ru_stream,
                    watchdog_secs,
                    telegram_limit_bytes: audio_engine::assembly::TELEGRAM_BOT_LIMIT_BYTES,
                })
                .await?;
                Vec::new()
            }
            Stage::Audit => {
                let _lock = lock_manifest(directory)?;
                let mut manifest: Manifest =
                    read_optional_json(path)?.context("missing job manifest")?;
                let edl: Edl = read_optional_json(&directory.join(SAFE_CUT_EDL_FILE))?
                    .context("missing refined EDL")?;
                let safe_cuts = read_optional_json(&directory.join(SAFE_CUT_QA_FILE))?;
                let options = AuditOptions {
                    watchdog: Duration::from_secs(watchdog_secs),
                    ..Default::default()
                };
                let report = qa_auditor::audit::audit(
                    &directory.join(FINAL_MKV_FILE),
                    &edl,
                    safe_cuts.as_ref(),
                    directory,
                    &options,
                )
                .await?;
                manifest.stage = Stage::Audit.name().into();
                manifest.status = report.verdict;
                manifest.updated_at = chrono::Utc::now();
                manifest
                    .artifacts
                    .insert("report".into(), directory.join(REPORT_FILE));
                if report.reel_timestamps_ms.is_empty() {
                    manifest.artifacts.remove("qa_reel");
                } else {
                    manifest
                        .artifacts
                        .insert("qa_reel".into(), directory.join(QA_REEL_FILE));
                }
                write_manifest(path, &manifest)?;
                let verdict = match report.verdict {
                    JobStatus::AutoApprove => FinalVerdict::AutoApprove,
                    JobStatus::NeedsReview => FinalVerdict::NeedsReview,
                    _ => FinalVerdict::Failed,
                };
                return Ok(StageOutcome::Finish(
                    verdict,
                    report.issues().cloned().collect(),
                ));
            }
            Stage::Upload => bail!("this local runner has no upload provider"),
        };
        Ok(StageOutcome::Advance(issues))
    }
}
