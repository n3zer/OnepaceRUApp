use std::{
    collections::{BTreeMap, HashSet},
    fs,
    path::{Path, PathBuf},
    sync::Arc,
    time::Instant,
};

use anyhow::{Context, Result, bail};
use clap::Args;
use core_types::{AppSettings, EpisodeCatalogEntry, JobStatus};
use pipeline::{
    PipelineManager, QueueState, RunScope,
    pairing::{LocalBatchPairSpec, PairArcOptions, pair_arc_directories},
};
use qa_auditor::audit::{AuditReport, REPORT_FILE};
use storage::Repository;

use super::{
    read_optional_json,
    run_job::{FetcherConfig, LocalRunner},
};

#[derive(Args)]
pub(super) struct BatchArcArgs {
    /// Directory containing One Pace video files for the arc.
    #[arg(long)]
    onepace_dir: PathBuf,
    /// Directory containing original anime donor files with Russian dubbing.
    #[arg(long)]
    donor_dir: PathBuf,
    /// Dubbing studio name (defaults to studio detected or preferred_studios[0]).
    #[arg(long)]
    studio: Option<String>,
    /// Restrict pairing to a specific catalog arc name.
    #[arg(long)]
    arc: Option<String>,
    /// Start from this arc episode number (inclusive).
    #[arg(long)]
    start_episode: Option<i64>,
    /// Process at most this many matched episodes.
    #[arg(long, value_parser = clap::value_parser!(u64).range(1..))]
    limit: Option<u64>,
    /// Maximum concurrent episodes in the pipeline (1 = sequential per episode).
    #[arg(long, default_value_t = 1, value_parser = clap::value_parser!(u8).range(1..=2))]
    concurrency: u8,
    /// SQLite database path.
    #[arg(long, default_value = "onepace.db")]
    database: PathBuf,
    /// Optional AppSettings JSON file.
    #[arg(long, default_value = "settings.json")]
    settings: PathBuf,
    /// Override One Pace Japanese audio stream index.
    #[arg(long)]
    reference_audio_stream: Option<u32>,
    /// Override Russian donor audio stream index.
    #[arg(long)]
    donor_ru_stream: Option<u32>,
    /// Maximum duration of each FFmpeg or ffprobe invocation in seconds.
    #[arg(long, default_value_t = 600, value_parser = clap::value_parser!(u64).range(1..))]
    watchdog_secs: u64,
    /// Re-run episodes that already have an AutoApprove job instead of reusing them.
    #[arg(long, default_value_t = false)]
    reverify: bool,
}

#[derive(Args)]
pub(super) struct FetchOnepaceArgs {
    /// Catalog arc name (e.g. "Fishman Island").
    #[arg(long)]
    arc: String,
    /// First arc episode number to download (inclusive).
    #[arg(long)]
    start_episode: Option<i64>,
    /// Maximum number of episodes to download.
    #[arg(long, value_parser = clap::value_parser!(u64).range(1..))]
    limit: Option<u64>,
    /// Output directory for downloaded One Pace MKV files.
    #[arg(long)]
    out_dir: PathBuf,
    /// SQLite database with the synced One Pace episode catalog.
    #[arg(long, default_value = "onepace.db")]
    database: PathBuf,
    /// Timeout in seconds per torrent operation.
    #[arg(long, default_value_t = 300, value_parser = clap::value_parser!(u64).range(1..))]
    watchdog_secs: u64,
}

pub(super) async fn fetch_onepace(args: FetchOnepaceArgs) -> Result<()> {
    use fetcher::{OnePaceArchive, OnePaceProvider, TorrentDownloader};
    use std::time::Duration;

    super::init_logging("fetch-onepace")?;
    fs::create_dir_all(&args.out_dir)?;
    let repo = Repository::open(&args.database).await?;
    let mut episodes: Vec<EpisodeCatalogEntry> = repo
        .list_episodes_with_progress()
        .await?
        .into_iter()
        .filter(|e| e.arc.eq_ignore_ascii_case(args.arc.trim()))
        .filter(|e| args.start_episode.is_none_or(|start| i64::from(e.episode_number) >= start))
        .collect();
    episodes.sort_by_key(|e| e.episode_number);
    if let Some(limit) = args.limit {
        episodes.truncate(limit as usize);
    }
    if episodes.is_empty() {
        bail!("no catalog episodes matched arc '{}'", args.arc);
    }

    let archive = OnePaceArchive::new()?;
    let downloader = TorrentDownloader::new(Duration::from_secs(args.watchdog_secs));
    let mut downloaded = 0usize;
    let mut skipped = 0usize;
    let mut failed = 0usize;

    for ep in &episodes {
        let orig = ep
            .original_episode_numbers
            .iter()
            .map(|n| n.to_string())
            .collect::<Vec<_>>()
            .join(", ");
        let tag = if orig.is_empty() {
            String::new()
        } else {
            format!("[{orig}]")
        };
        let dest = args.out_dir.join(format!(
            "[One Pace]{tag} {} {:02}.mkv",
            ep.arc, ep.episode_number
        ));
        if dest.is_file() && fs::metadata(&dest).is_ok_and(|m| m.len() > 0) {
            println!("[SKIP] EP {:02} already exists: {}", ep.episode_number, dest.display());
            skipped += 1;
            continue;
        }
        println!("[FETCH] EP {:02} ({}) -> {}", ep.episode_number, ep.id, dest.display());
        let releases = match archive.releases(&ep.id).await {
            Ok(rel) if !rel.is_empty() => rel,
            Ok(_) => {
                println!("  [FAIL] No releases found for {}", ep.id);
                failed += 1;
                continue;
            }
            Err(error) => {
                println!("  [FAIL] Archive error for {}: {error:#}", ep.id);
                failed += 1;
                continue;
            }
        };
        let mut last_pct = 0_u64;
        match downloader
            .download_preferred(&releases, &dest, |_rel, progress| {
                if let Some(total) = progress.total_bytes
                    && total > 0
                {
                    let pct = (progress.downloaded_bytes * 100 / total).min(100);
                    if pct >= last_pct + 10 || pct == 100 {
                        last_pct = pct;
                        println!("  EP {:02}: {}%", ep.episode_number, pct);
                    }
                }
            })
            .await
        {
            Ok(()) => {
                println!("  [OK] EP {:02} saved", ep.episode_number);
                downloaded += 1;
            }
            Err(error) => {
                println!("  [FAIL] EP {:02}: {error:#}", ep.episode_number);
                failed += 1;
            }
        }
    }
    println!(
        "\nFetch summary: total={} downloaded={} skipped={} failed={}",
        episodes.len(),
        downloaded,
        skipped,
        failed
    );
    if failed > 0 {
        bail!("{failed} episode download(s) failed");
    }
    Ok(())
}

pub(super) async fn run(args: BatchArcArgs) -> Result<()> {
    super::init_logging("batch-arc")?;

    let app_settings = load_app_settings(&args.settings)?;
    audio_engine::apply_runtime_settings(&app_settings);
    let data_root = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    apply_tool_env(&data_root, &app_settings);

    let jobs_dir = resolve_rel(&data_root, &app_settings.jobs_dir);
    let cache_dir = resolve_rel(&data_root, &app_settings.cache_dir);
    fs::create_dir_all(&jobs_dir)?;
    fs::create_dir_all(&cache_dir)?;

    let repository = Repository::open(&args.database).await?;
    let manager = PipelineManager::open(&args.database, &jobs_dir, usize::from(args.concurrency)).await?;
    let existing_jobs = manager.jobs(&RunScope::All).await?;
    let ffprobe_path = (!app_settings.ffprobe_path.trim().is_empty())
        .then(|| resolve_rel(&data_root, &app_settings.ffprobe_path));

    let preview = pair_arc_directories(
        &repository,
        &existing_jobs,
        &args.onepace_dir,
        &args.donor_dir,
        &PairArcOptions {
            studio: args.studio.as_deref(),
            preferred_studios: &app_settings.preferred_studios,
            arc_filter: args.arc.as_deref(),
            start_episode: args.start_episode,
            limit: args.limit.map(|v| v as usize),
            ffprobe_path: ffprobe_path.as_deref(),
        },
    )
    .await?;

    println!(
        "Batch Arc pairing: arc={} studio={} matched={} unmatched={}",
        preview.detected_arc.as_deref().unwrap_or("Mixed"),
        preview.resolved_studio,
        preview.pairs.len(),
        preview.unmatched_onepace.len(),
    );
    for un in &preview.unmatched_onepace {
        println!("  [UNMATCHED] {} ({})", un.path.display(), un.reason);
    }
    let specs: Vec<LocalBatchPairSpec> = preview
        .pairs
        .iter()
        .filter(|pair| !pair.donor_paths.is_empty())
        .map(|pair| LocalBatchPairSpec {
            episode_id: pair.episode_id.clone(),
            studio: preview.resolved_studio.clone(),
            one_pace_path: pair.one_pace_path.clone(),
            donor_paths: pair.donor_paths.clone(),
            reference_audio_stream: args.reference_audio_stream,
            donor_ru_stream: args.donor_ru_stream,
        })
        .collect();

    if specs.is_empty() {
        bail!(
            "no matched One Pace <-> Donor pairs found in '{}' and '{}'",
            args.onepace_dir.display(),
            args.donor_dir.display()
        );
    }

    let prepared = manager.prepare_local_batch(&specs, args.reverify).await?;
    println!(
        "Prepared batch {} ({} active/queued, {} reused AutoApprove)",
        prepared.batch_id,
        prepared.created_or_resumed.len(),
        prepared.reused_approved.len()
    );

    let fetcher = FetcherConfig::from_env(Some(cache_dir), None);
    let mut runner = LocalRunner::new(
        repository.clone(),
        BTreeMap::new(),
        fetcher,
        args.watchdog_secs,
    )
    .with_settings(data_root.clone(), app_settings.clone());
    runner.donor_ru_stream = args.donor_ru_stream;
    runner.reference_audio_stream = args.reference_audio_stream;
    let runner = Arc::new(runner);

    let mut timings: BTreeMap<String, (Instant, Option<f64>)> = BTreeMap::new();
    let mut progress = manager.subscribe();
    let batch_scope = RunScope::Batch(prepared.batch_id.clone());
    let run_set: HashSet<String> = prepared.created_or_resumed.iter().cloned().collect();

    if !run_set.is_empty() {
        let worker = manager.run(batch_scope.clone(), runner.clone());
        tokio::pin!(worker);
        loop {
            tokio::select! {
                result = &mut worker => { result?; break; }
                event = progress.recv() => {
                    if let Ok(ev) = event {
                        if ev.status == JobStatus::Running {
                            timings.entry(ev.job_id.clone()).or_insert_with(|| (Instant::now(), None));
                        }
                        if ev.queue_state == QueueState::Finished {
                            if let Some((started, elapsed)) = timings.get_mut(&ev.job_id) {
                                *elapsed = Some(started.elapsed().as_secs_f64());
                            }
                        }
                        println!(
                            "[{}] stage={} progress={:.1}% status={:?}",
                            &ev.job_id[..8.min(ev.job_id.len())],
                            ev.stage.name(),
                            ev.progress_pct,
                            ev.status
                        );
                    }
                }
            }
        }
    }

    let catalog = repository.list_episodes_with_progress().await?;
    let ep_map: BTreeMap<String, EpisodeCatalogEntry> =
        catalog.into_iter().map(|e| (e.id.clone(), e)).collect();

    let mut all_jobs = Vec::new();
    for job_id in &prepared.job_ids {
        if let Some(job) = manager.jobs(&RunScope::Job(job_id.clone())).await?.into_iter().next() {
            all_jobs.push(job);
        }
    }

    print_summary_table(&all_jobs, &ep_map, &repository, &timings).await?;

    let failed = all_jobs
        .iter()
        .filter(|j| j.event.status == JobStatus::Failed)
        .count();
    if failed > 0 {
        bail!("{failed} episode(s) in batch {} failed", prepared.batch_id);
    }
    Ok(())
}

async fn print_summary_table(
    jobs: &[pipeline::QueuedJob],
    episodes: &BTreeMap<String, EpisodeCatalogEntry>,
    repository: &Repository,
    timings: &BTreeMap<String, (Instant, Option<f64>)>,
) -> Result<()> {
    let mut approved = Vec::new();
    let mut review = Vec::new();
    let mut failed = Vec::new();

    for job in jobs {
        let ep_label = episodes
            .get(&job.episode_id)
            .map(|e| format!("EP {:02} - {}", e.episode_number, e.title))
            .unwrap_or_else(|| job.episode_id.clone());
        let job_dir = job.manifest_path.parent().unwrap_or_else(|| Path::new("."));
        let report: Option<AuditReport> = read_optional_json(&job_dir.join(REPORT_FILE))?;
        let score = report.as_ref().map(|r| u8::from(r.quality_score));
        let elapsed = timings
            .get(&job.event.job_id)
            .and_then(|(start, fin)| Some(fin.unwrap_or_else(|| start.elapsed().as_secs_f64())));

        match job.event.status {
            JobStatus::AutoApprove => approved.push((ep_label, job.clone(), score, elapsed)),
            JobStatus::NeedsReview | JobStatus::WaitUserTrack => {
                let issues = repository.qa_issues(&job.event.job_id).await?;
                review.push((ep_label, job.clone(), score, elapsed, issues));
            }
            _ => {
                let issues = repository.qa_issues(&job.event.job_id).await?;
                failed.push((ep_label, job.clone(), score, elapsed, issues));
            }
        }
    }

    println!("\n=== BATCH ARC SUMMARY ===");
    println!("AutoApprove ({}):", approved.len());
    for (label, job, score, elapsed) in &approved {
        println!(
            "  [OK] {label} | studio={} | score={} | time={}",
            job.studio,
            score.map_or("-".into(), |s| s.to_string()),
            elapsed.map_or("-".into(), |s| format!("{s:.1}s")),
        );
    }

    println!("\nNeedsReview ({}):", review.len());
    for (label, job, score, elapsed, issues) in &review {
        let stamps: Vec<String> = issues
            .iter()
            .filter(|i| i.timestamp_ms.is_some())
            .map(|i| format!("{}@{}ms", i.code, i.timestamp_ms.unwrap_or(0)))
            .collect();
        println!(
            "  [REVIEW] {label} | studio={} | score={} | time={} | markers=[{}]",
            job.studio,
            score.map_or("-".into(), |s| s.to_string()),
            elapsed.map_or("-".into(), |s| format!("{s:.1}s")),
            stamps.join(", "),
        );
    }

    if !failed.is_empty() {
        println!("\nFailed ({}):", failed.len());
        for (label, job, _score, elapsed, _issues) in &failed {
            println!(
                "  [FAIL] {label} | stage={} | time={} | error={}",
                job.event.stage.name(),
                elapsed.map_or("-".into(), |s| format!("{s:.1}s")),
                job.error.as_deref().unwrap_or("unknown error"),
            );
        }
    }
    Ok(())
}

fn load_app_settings(path: &Path) -> Result<AppSettings> {
    if path.is_file() {
        let raw = fs::read(path).with_context(|| format!("could not read {}", path.display()))?;
        let bytes = raw.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(&raw);
        let parsed: AppSettings = serde_json::from_slice(bytes)
            .with_context(|| format!("invalid JSON in {}", path.display()))?;
        Ok(parsed.normalized())
    } else {
        Ok(AppSettings::default().normalized())
    }
}

fn resolve_rel(root: &Path, raw: &str) -> PathBuf {
    let candidate = PathBuf::from(raw.trim());
    if candidate.is_absolute() {
        candidate
    } else {
        root.join(candidate)
    }
}

fn apply_tool_env(data_root: &Path, settings: &AppSettings) {
    let apply = |key: &str, raw: &str| {
        if raw.trim().is_empty() {
            return;
        }
        let path = resolve_rel(data_root, raw);
        if path.is_file() {
            // SAFETY: invoked at CLI batch startup before spawning pipeline worker tasks.
            unsafe {
                std::env::set_var(key, path);
            }
        }
    };
    apply("ONEPACE_FFMPEG_PATH", &settings.ffmpeg_path);
    apply("ONEPACE_FFPROBE_PATH", &settings.ffprobe_path);
}
