use std::{
    collections::BTreeMap,
    fs::{self, OpenOptions},
    io::{self, IsTerminal, Write},
    path::{Path, PathBuf},
    sync::Mutex,
    time::Duration,
};

use anyhow::{Context, Result, bail};
use clap::{Args, Parser, Subcommand};
use core_types::{Edl, EdlSegmentKind, JobStatus, Manifest};
use tracing::Instrument;
use tracing_subscriber::{Layer, filter::LevelFilter, fmt, prelude::*};

mod run_job;

#[derive(Parser)]
#[command(version, about = "Run One Pace sync debug commands")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Validate One Pace and donor media and generate ingest QA and audio previews.
    Ingest(IngestArgs),
    /// Match One Pace frames to donor media and write the EDL and matcher QA.
    Match(MatchArgs),
    /// Calibrate audio offset and drift from the EDL and write stereo A/B samples.
    Calibrate(CalibrateArgs),
    /// Assemble the Russian track and write final.mkv and telegram.mp4.
    BuildAudio(BuildAudioArgs),
    /// Audit the final MKV and save the verdict and findings to SQLite.
    Audit(AuditArgs),
    /// Enqueue, process, and control pipeline jobs.
    RunJob(run_job::RunJobArgs),
}

#[derive(Args)]
struct JobArgs {
    /// Job identifier used for the per-job log directory.
    #[arg(long, value_parser = parse_job_id)]
    job_id: String,
}

#[derive(Args)]
struct IngestArgs {
    #[command(flatten)]
    job: JobArgs,
    /// Local One Pace media file.
    #[arg(long)]
    one_pace: PathBuf,
    /// Local donor media file.
    #[arg(long)]
    donor: PathBuf,
    /// Override the One Pace Japanese audio stream using its ffprobe stream index.
    #[arg(long)]
    reference_audio_stream: Option<u32>,
    /// Maximum duration of each FFmpeg or ffprobe invocation.
    #[arg(long, default_value_t = 180, value_parser = clap::value_parser!(u64).range(1..))]
    watchdog_secs: u64,
}

#[derive(Args)]
struct MatchArgs {
    #[command(flatten)]
    job: JobArgs,
    /// Local One Pace file. Defaults to the ingest manifest's One Pace source.
    #[arg(long)]
    one_pace: Option<PathBuf>,
    /// Local donor file. Repeat for multiple donors, or use the ingest manifest's donor.
    #[arg(long = "donor")]
    donors: Vec<PathBuf>,
    /// Minimum number of matched frames in a segment.
    #[arg(long, default_value_t = 45, value_parser = clap::value_parser!(u32).range(1..))]
    min_segment_frames: u32,
}

#[derive(Args)]
struct CalibrateArgs {
    #[command(flatten)]
    job: JobArgs,
    /// Local One Pace file. Defaults to the ingest manifest's One Pace source.
    #[arg(long)]
    one_pace: Option<PathBuf>,
    /// EDL JSON file. Defaults to the job's edl.json.
    #[arg(long)]
    edl: Option<PathBuf>,
    /// One Pace Japanese stream index. Defaults to ingest selection or language tags.
    #[arg(long)]
    reference_audio_stream: Option<u32>,
    /// Japanese stream index to use in each donor.
    #[arg(long)]
    donor_jp_stream: Option<u32>,
    /// Russian stream index to use in each donor.
    #[arg(long)]
    donor_ru_stream: Option<u32>,
    /// Maximum duration of each FFmpeg or ffprobe invocation.
    #[arg(long, default_value_t = 60, value_parser = clap::value_parser!(u64).range(1..))]
    watchdog_secs: u64,
}

#[derive(Args)]
struct BuildAudioArgs {
    #[command(flatten)]
    job: JobArgs,
    /// Local One Pace file. Defaults to the ingest manifest's One Pace source.
    #[arg(long)]
    one_pace: Option<PathBuf>,
    /// EDL JSON file. Defaults to the refined EDL when available, then edl.json.
    #[arg(long)]
    edl: Option<PathBuf>,
    /// Calibration JSON file. Defaults to the job's offset_qa.json when present.
    #[arg(long)]
    offset_qa: Option<PathBuf>,
    /// One Pace Japanese stream index. Defaults to ingest selection or language tags.
    #[arg(long)]
    reference_audio_stream: Option<u32>,
    /// Russian stream index to use in each donor.
    #[arg(long)]
    donor_ru_stream: Option<u32>,
    /// Maximum size of telegram.mp4 in bytes. Defaults to the hosted Bot API limit.
    #[arg(long, default_value_t = audio_engine::assembly::TELEGRAM_BOT_LIMIT_BYTES, value_parser = clap::value_parser!(u64).range(1..))]
    telegram_limit_bytes: u64,
    /// Maximum duration of each FFmpeg or ffprobe invocation.
    #[arg(long, default_value_t = 600, value_parser = clap::value_parser!(u64).range(1..))]
    watchdog_secs: u64,
}

#[derive(Args)]
struct AuditArgs {
    #[command(flatten)]
    job: JobArgs,
    /// Job database containing the queued job and its episode catalog entry.
    #[arg(long, default_value = "onepace.db")]
    database: PathBuf,
    /// Existing catalog episode ID, used to register a standalone debug job.
    #[arg(long)]
    episode_id: Option<String>,
    /// Assembled MKV. Defaults to the job's final.mkv.
    #[arg(long)]
    final_mkv: Option<PathBuf>,
    /// EDL used by build-audio. Defaults to the job's refined EDL when present.
    #[arg(long)]
    edl: Option<PathBuf>,
    /// Safe-cut findings. Defaults to the job's safe_cut_qa.json when present.
    #[arg(long)]
    safe_cut_qa: Option<PathBuf>,
    /// Maximum duration of each FFmpeg or ffprobe invocation.
    #[arg(long, default_value_t = 600, value_parser = clap::value_parser!(u64).range(1..))]
    watchdog_secs: u64,
}

#[tokio::main]
async fn main() -> Result<()> {
    Cli::parse().command.run().await
}

impl Command {
    async fn run(self) -> Result<()> {
        let command = match self {
            Self::RunJob(args) => return run_job::run(args).await,
            command => command,
        };
        let (args, stage) = match &command {
            Self::Ingest(args) => (&args.job, "ingest"),
            Self::Match(args) => (&args.job, "match"),
            Self::Calibrate(args) => (&args.job, "calibrate"),
            Self::BuildAudio(args) => (&args.job, "build-audio"),
            Self::Audit(args) => (&args.job, "audit"),
            Self::RunJob(_) => unreachable!("run-job initializes its own logging"),
        };
        init_logging(&args.job_id)?;
        let span = tracing::info_span!("job", job_id = %args.job_id, stage);
        async move {
            match command {
                Self::Ingest(args) => ingest(args).await?,
                Self::Match(args) => match_episode(args).await?,
                Self::Calibrate(args) => calibrate(args).await?,
                Self::BuildAudio(args) => build_audio(args).await?,
                Self::Audit(args) => audit(args).await?,
                Self::RunJob(_) => unreachable!("run-job initializes its own logging"),
            }
            Ok(())
        }
        .instrument(span)
        .await
    }
}

fn parse_job_id(value: &str) -> Result<String, String> {
    let reserved = value.to_ascii_uppercase();
    let is_reserved = matches!(reserved.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || matches!(
            reserved.as_bytes(),
            [b'C', b'O', b'M', b'1'..=b'9'] | [b'L', b'P', b'T', b'1'..=b'9']
        );
    if value.is_empty()
        || is_reserved
        || !value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
    {
        return Err(
            "use a portable job ID made of letters, digits, hyphens, and underscores".into(),
        );
    }
    Ok(value.to_owned())
}

fn init_logging(job_id: &str) -> Result<()> {
    let log_dir = Path::new("jobs").join(job_id);
    fs::create_dir_all(&log_dir)
        .with_context(|| format!("could not create {}", log_dir.display()))?;
    let log_path = log_dir.join("debug.log");
    let log_file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&log_path)
        .with_context(|| format!("could not open {}", log_path.display()))?;

    let stderr = fmt::layer()
        .with_writer(io::stderr)
        .with_ansi(io::stderr().is_terminal())
        .with_target(false)
        .with_filter(LevelFilter::INFO);
    let job_log = fmt::layer()
        .json()
        .with_span_list(false)
        .with_writer(Mutex::new(log_file))
        .with_filter(LevelFilter::DEBUG);
    tracing_subscriber::registry()
        .with(stderr)
        .with(job_log)
        .try_init()
        .context("could not initialize tracing")
}

async fn ingest(args: IngestArgs) -> Result<()> {
    let qa_path = Path::new("jobs")
        .join(&args.job.job_id)
        .join(matcher::INGEST_QA_FILE);
    let report = ingest_report(args).await?;
    if report.status == JobStatus::Failed {
        bail!("ingest validation failed; see {}", qa_path.display());
    }
    Ok(())
}

async fn ingest_report(args: IngestArgs) -> Result<matcher::IngestReport> {
    let directory = Path::new("jobs").join(&args.job.job_id);
    let manifest_path = directory.join("manifest.json");
    let _lock = lock_manifest(&directory)?;

    let mut manifest: Manifest = match fs::read(&manifest_path) {
        Ok(bytes) => serde_json::from_slice(&bytes)
            .with_context(|| format!("invalid manifest at {}", manifest_path.display()))?,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            let now = chrono::Utc::now();
            Manifest {
                job_id: args.job.job_id.clone(),
                metadata: BTreeMap::new(),
                source_paths: BTreeMap::new(),
                stage: "ingest".into(),
                status: JobStatus::Pending,
                artifacts: BTreeMap::new(),
                created_at: now,
                updated_at: now,
            }
        }
        Err(error) => {
            return Err(error)
                .with_context(|| format!("could not read {}", manifest_path.display()));
        }
    };
    if manifest.job_id != args.job.job_id {
        bail!(
            "job ID in {} does not match --job-id",
            manifest_path.display()
        );
    }
    let mut options = matcher::IngestOptions::new(args.one_pace, args.donor, directory.clone());
    options.reference_audio_stream = args.reference_audio_stream;
    options.watchdog = Duration::from_secs(args.watchdog_secs);
    let report = matcher::ingest(&options).await?;
    let qa_path = directory.join(matcher::INGEST_QA_FILE);
    manifest.stage = "ingest".into();
    manifest.status = report.status;
    manifest.updated_at = chrono::Utc::now();
    manifest
        .source_paths
        .insert("one_pace".into(), report.one_pace.path.clone());
    manifest
        .source_paths
        .insert("donor".into(), report.donor.path.clone());
    manifest
        .artifacts
        .insert("ingest_qa".into(), qa_path.clone());

    write_manifest(&manifest_path, &manifest)?;
    tracing::info!(status = ?report.status, needs_cfr_retime = report.needs_cfr_retime,
        report = %qa_path.display(), "Wrote ingest QA");
    Ok(report)
}

async fn match_episode(args: MatchArgs) -> Result<()> {
    use matcher::{fingerprint::FingerprintExtractor, matching};

    let directory = Path::new("jobs").join(&args.job.job_id);
    let manifest_path = directory.join("manifest.json");
    let _lock = lock_manifest(&directory)?;
    let mut manifest: Option<Manifest> = match fs::read(&manifest_path) {
        Ok(bytes) => Some(
            serde_json::from_slice(&bytes)
                .with_context(|| format!("invalid manifest at {}", manifest_path.display()))?,
        ),
        Err(error) if error.kind() == io::ErrorKind::NotFound => None,
        Err(error) => {
            return Err(error)
                .with_context(|| format!("could not read {}", manifest_path.display()));
        }
    };
    if manifest
        .as_ref()
        .is_some_and(|manifest| manifest.job_id != args.job.job_id)
    {
        bail!(
            "job ID in {} does not match --job-id",
            manifest_path.display()
        );
    }
    let source = |key| {
        manifest
            .as_ref()
            .and_then(|manifest| manifest.source_paths.get(key))
            .cloned()
    };
    let one_pace = args
        .one_pace
        .or_else(|| source("one_pace"))
        .context("provide --one-pace or run ingest first")?;
    let donors = if args.donors.is_empty() {
        vec![source("donor").context("provide --donor or run ingest first")?]
    } else {
        args.donors
    };
    let one_pace = std::path::absolute(one_pace)?;
    let donors = donors
        .into_iter()
        .map(std::path::absolute)
        .collect::<std::io::Result<Vec<_>>>()?;
    let output = matching::match_media(
        &FingerprintExtractor::default(),
        &one_pace,
        &donors,
        &directory,
        matching::MatchOptions {
            min_segment_frames: args.min_segment_frames as usize,
        },
    )
    .await?;
    let edl_path = directory.join(matching::EDL_FILE);
    let qa_path = directory.join(matching::MATCHER_QA_FILE);
    if let Some(manifest) = &mut manifest {
        manifest.stage = "match".into();
        manifest.updated_at = chrono::Utc::now();
        manifest.artifacts.insert("edl".into(), edl_path.clone());
        manifest
            .artifacts
            .insert("matcher_qa".into(), qa_path.clone());
        write_manifest(&manifest_path, manifest)?;
    }
    tracing::info!(verdict = ?output.qa.verdict, coverage_pct = output.qa.metrics["coverage_pct"],
        edl = %edl_path.display(), report = %qa_path.display(), "Wrote matcher QA and EDL");
    Ok(())
}

fn lock_manifest(directory: &Path) -> Result<fs::File> {
    let lock = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(directory.join(".manifest.lock"))?;
    lock.try_lock().context("could not lock the job manifest")?;
    Ok(lock)
}

fn write_manifest(path: &Path, manifest: &Manifest) -> Result<()> {
    let mut temp =
        tempfile::NamedTempFile::new_in(path.parent().unwrap_or_else(|| Path::new(".")))?;
    temp.write_all(&serde_json::to_vec_pretty(manifest)?)?;
    temp.as_file().sync_all()?;
    temp.persist(path).map_err(|error| error.error)?;
    Ok(())
}

async fn calibrate(args: CalibrateArgs) -> Result<()> {
    use audio_engine::{AB_FILES, DonorStreams, OFFSET_QA_FILE};

    let directory = Path::new("jobs").join(&args.job.job_id);
    let manifest_path = directory.join("manifest.json");
    let _lock = lock_manifest(&directory)?;
    let mut manifest: Option<Manifest> = read_optional_json(&manifest_path)?;
    if manifest
        .as_ref()
        .is_some_and(|manifest| manifest.job_id != args.job.job_id)
    {
        bail!(
            "job ID in {} does not match --job-id",
            manifest_path.display()
        );
    }
    let artifact = |name| {
        manifest
            .as_ref()
            .and_then(|manifest| manifest.artifacts.get(name))
            .cloned()
    };
    let one_pace = args
        .one_pace
        .or_else(|| manifest.as_ref()?.source_paths.get("one_pace").cloned())
        .context("provide --one-pace or run ingest first")?;
    let one_pace = std::path::absolute(one_pace)?;
    let edl_path = args
        .edl
        .or_else(|| artifact("edl"))
        .unwrap_or_else(|| directory.join(matcher::matching::EDL_FILE));
    let edl: Edl = read_optional_json(&edl_path)?
        .with_context(|| format!("could not find {}", edl_path.display()))?;
    let ingest_path =
        artifact("ingest_qa").unwrap_or_else(|| directory.join(matcher::INGEST_QA_FILE));
    let ingest: Option<matcher::IngestReport> = read_optional_json(&ingest_path)?;
    let options = audio_options(
        &edl,
        &one_pace,
        ingest.as_ref(),
        args.reference_audio_stream,
        DonorStreams {
            japanese: args.donor_jp_stream,
            russian: args.donor_ru_stream,
        },
        args.watchdog_secs,
    );
    let report = audio_engine::calibrate(&edl, one_pace, &directory, &options).await?;
    if let Some(manifest) = &mut manifest {
        manifest.stage = "calibrate".into();
        manifest.updated_at = chrono::Utc::now();
        manifest
            .artifacts
            .insert("offset_qa".into(), directory.join(OFFSET_QA_FILE));
        for (key, filename) in ["ab_start", "ab_mid", "ab_end"].into_iter().zip(AB_FILES) {
            manifest
                .artifacts
                .insert(key.into(), directory.join(filename));
        }
        write_manifest(&manifest_path, manifest)?;
    }
    tracing::info!(global_offset_ms = report.offset.global_offset_ms,
        end_to_end_drift_ms = report.end_to_end_drift_ms, verdict = ?report.qa.verdict,
        "Wrote audio calibration QA and A/B samples");
    Ok(())
}

fn audio_options(
    edl: &Edl,
    one_pace: &Path,
    ingest: Option<&matcher::IngestReport>,
    reference_audio_stream: Option<u32>,
    overrides: audio_engine::DonorStreams,
    watchdog_secs: u64,
) -> audio_engine::CalibrationOptions {
    use audio_engine::{CalibrationOptions, DonorStreams};
    let same_path = |path: &Path, other: &Path| {
        path == other
            || fs::canonicalize(path)
                .ok()
                .zip(fs::canonicalize(other).ok())
                .is_some_and(|(path, other)| path == other)
    };
    let mut options = CalibrationOptions {
        watchdog: Duration::from_secs(watchdog_secs),
        reference_japanese_stream: reference_audio_stream.or_else(|| {
            let ingest = ingest?;
            same_path(one_pace, &ingest.one_pace.path)
                .then_some(ingest.audio.reference_japanese_stream)?
        }),
        ..Default::default()
    };
    for segment in &edl.segments {
        if let EdlSegmentKind::Match { donor_file, .. } = &segment.kind {
            options
                .donor_streams
                .entry(donor_file.clone())
                .or_insert_with(|| {
                    let known = ingest.filter(|report| same_path(donor_file, &report.donor.path));
                    DonorStreams {
                        japanese: overrides
                            .japanese
                            .or_else(|| known?.audio.donor_japanese_stream),
                        russian: overrides
                            .russian
                            .or_else(|| known?.audio.donor_russian_stream),
                    }
                });
        }
    }
    options
}

fn read_optional_json<T: serde::de::DeserializeOwned>(path: &Path) -> Result<Option<T>> {
    match fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes)
            .map(Some)
            .with_context(|| format!("invalid JSON at {}", path.display())),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error).with_context(|| format!("could not read {}", path.display())),
    }
}

async fn build_audio(args: BuildAudioArgs) -> Result<()> {
    use audio_engine::{
        DonorStreams, OFFSET_QA_FILE,
        assembly::{AssemblyOptions, assemble},
        safe_cut::SAFE_CUT_EDL_FILE,
    };

    let directory = Path::new("jobs").join(&args.job.job_id);
    let manifest_path = directory.join("manifest.json");
    let _lock = lock_manifest(&directory)?;
    let mut manifest: Option<Manifest> = read_optional_json(&manifest_path)?;
    if manifest
        .as_ref()
        .is_some_and(|manifest| manifest.job_id != args.job.job_id)
    {
        bail!(
            "job ID in {} does not match --job-id",
            manifest_path.display()
        );
    }
    let artifact = |name| manifest.as_ref()?.artifacts.get(name).cloned();
    let reference = args
        .one_pace
        .or_else(|| manifest.as_ref()?.source_paths.get("one_pace").cloned())
        .context("provide --one-pace or run ingest first")?;
    let reference = std::path::absolute(reference)?;
    let default_refined = directory.join(SAFE_CUT_EDL_FILE);
    let edl_path = args
        .edl
        .or_else(|| artifact("edl_safe_cut"))
        .or_else(|| default_refined.is_file().then_some(default_refined))
        .or_else(|| artifact("edl"))
        .unwrap_or_else(|| directory.join(matcher::matching::EDL_FILE));
    let edl: Edl = read_optional_json(&edl_path)?
        .with_context(|| format!("could not find {}", edl_path.display()))?;
    let offset_path = args.offset_qa.or_else(|| artifact("offset_qa"));
    let offset = match &offset_path {
        Some(path) => Some(
            read_optional_json(path)?
                .with_context(|| format!("could not find {}", path.display()))?,
        ),
        None => read_optional_json(&directory.join(OFFSET_QA_FILE))?,
    };
    let ingest = read_optional_json(
        &artifact("ingest_qa").unwrap_or_else(|| directory.join(matcher::INGEST_QA_FILE)),
    )?;
    let options = AssemblyOptions {
        media: audio_options(
            &edl,
            &reference,
            ingest.as_ref(),
            args.reference_audio_stream,
            DonorStreams {
                russian: args.donor_ru_stream,
                japanese: None,
            },
            args.watchdog_secs,
        ),
        telegram_limit_bytes: args.telegram_limit_bytes,
    };
    let output = assemble(&edl, &reference, offset.as_ref(), &directory, &options).await?;
    if let Some(manifest) = &mut manifest {
        manifest.stage = "build-audio".into();
        manifest.updated_at = chrono::Utc::now();
        manifest
            .artifacts
            .insert("build_audio_edl".into(), edl_path);
        manifest
            .artifacts
            .insert("final_mkv".into(), output.final_mkv.clone());
        manifest
            .artifacts
            .insert("telegram_mp4".into(), output.telegram_mp4.clone());
        write_manifest(&manifest_path, manifest)?;
    }
    tracing::info!(final_mkv = %output.final_mkv.display(), telegram_mp4 = %output.telegram_mp4.display(),
        telegram_transcoded = output.telegram_transcoded, "Wrote assembled media");
    Ok(())
}

async fn audit(args: AuditArgs) -> Result<()> {
    use audio_engine::{
        assembly::FINAL_MKV_FILE,
        safe_cut::{SAFE_CUT_EDL_FILE, SAFE_CUT_QA_FILE},
    };
    use qa_auditor::audit::{AuditOptions, QA_REEL_FILE, REPORT_FILE, STAGE};
    use storage::Repository;

    let directory = Path::new("jobs").join(&args.job.job_id);
    let _lock = lock_manifest(&directory)?;
    let repository = Repository::open(&args.database).await?;
    let queued = repository.get_job(&args.job.job_id).await?;
    let manifest_path = queued
        .as_ref()
        .map(|job| PathBuf::from(&job.checkpoint.manifest_path))
        .unwrap_or_else(|| directory.join("manifest.json"));
    let mut manifest: Option<Manifest> = read_optional_json(&manifest_path)?;
    if manifest
        .as_ref()
        .is_some_and(|manifest| manifest.job_id != args.job.job_id)
    {
        bail!(
            "job ID in {} does not match --job-id",
            manifest_path.display()
        );
    }

    let artifact = |name| manifest.as_ref()?.artifacts.get(name).cloned();
    let final_mkv = args
        .final_mkv
        .or_else(|| artifact("final_mkv"))
        .unwrap_or_else(|| directory.join(FINAL_MKV_FILE));
    let default_refined = directory.join(SAFE_CUT_EDL_FILE);
    let edl_path = args
        .edl
        .or_else(|| artifact("build_audio_edl"))
        .or_else(|| artifact("edl_safe_cut"))
        .or_else(|| default_refined.is_file().then_some(default_refined))
        .or_else(|| artifact("edl"))
        .unwrap_or_else(|| directory.join(matcher::matching::EDL_FILE));
    let edl: Edl = read_optional_json(&edl_path)?
        .with_context(|| format!("could not find {}", edl_path.display()))?;
    let safe_cuts = match args.safe_cut_qa.or_else(|| artifact("safe_cut_qa")) {
        Some(path) => Some(
            read_optional_json(&path)?
                .with_context(|| format!("could not find {}", path.display()))?,
        ),
        None => read_optional_json(&directory.join(SAFE_CUT_QA_FILE))?,
    };
    let job = match queued {
        Some(job) => job,
        None => {
            let episode_id = args.episode_id.as_deref()
                .or_else(|| manifest.as_ref()?.metadata.get("episode_id")?.as_str())
                .with_context(|| format!("job {} is missing from {}; provide --episode-id to register it against the catalog",
                    args.job.job_id, args.database.display()))?;
            repository
                .enqueue_job(
                    &args.job.job_id,
                    &args.job.job_id,
                    episode_id,
                    STAGE,
                    manifest_path
                        .to_str()
                        .context("manifest path must be UTF-8 for SQLite")?,
                )
                .await
                .with_context(|| {
                    format!("could not register job for catalog episode {episode_id}")
                })?;
            repository
                .get_job(&args.job.job_id)
                .await?
                .context("newly registered audit job is missing")?
        }
    };
    let options = AuditOptions {
        watchdog: Duration::from_secs(args.watchdog_secs),
        ..Default::default()
    };
    let report =
        qa_auditor::audit::audit(&final_mkv, &edl, safe_cuts.as_ref(), &directory, &options)
            .await?;
    report.save_checkpoint(&repository, &job).await?;
    if let Some(manifest) = &mut manifest {
        manifest.stage = STAGE.into();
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
        write_manifest(&manifest_path, manifest)?;
    }
    tracing::info!(quality_score = u8::from(report.quality_score), verdict = ?report.verdict,
        report = %directory.join(REPORT_FILE).display(), "Saved final QA findings");
    if report.verdict == JobStatus::Failed {
        bail!(
            "final QA failed; see {}",
            directory.join(REPORT_FILE).display()
        );
    }
    Ok(())
}
