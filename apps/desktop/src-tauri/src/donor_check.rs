use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
};

use anyhow::{Result, bail};
use audio_engine::donor_resolver::{
    MissingDonorInfo, register_job_sources, studio_matches, studio_slug, validate_media_ffprobe,
};
use core_types::{JobStatus, Manifest, resolve_job_file};
use pipeline::{QueueState, QueuedJob, RunScope, Stage, pairing::parse_donor_filename};
use serde::{Deserialize, Serialize};
use tauri::{Emitter, Manager, State};

use crate::{
    BridgeResult, Dashboard, bridge, find_job, job_dir, read_or_default_manifest,
    resolve_preserved_one_pace, runner, settings,
};

const DONOR_MEDIA_EXTENSIONS: &[&str] = &[
    "mkv", "mp4", "m4a", "aac", "flv", "webm", "avi", "mov", "mp3", "flac", "wav", "media",
];

#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct DonorEpisodeCheck {
    pub episode_number: u32,
    pub status: String,
    pub path: Option<String>,
    pub size_bytes: Option<u64>,
    pub error: Option<String>,
}

#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct JobDonorsCheckResult {
    pub job_id: String,
    pub episode_id: String,
    pub studio: String,
    pub donor_cache_dir: String,
    pub total_required: usize,
    pub found_count: usize,
    pub missing_episodes: Vec<u32>,
    pub episodes: Vec<DonorEpisodeCheck>,
    pub one_pace_ready: bool,
    pub one_pace_path: Option<String>,
    pub one_pace_size_bytes: Option<u64>,
    pub sources_registered: bool,
    pub can_link_and_resume: bool,
}

#[derive(Clone, Serialize)]
pub(crate) struct BatchDonorsSyncResult {
    pub checked_count: usize,
    pub synced_job_ids: Vec<String>,
    pub still_missing_job_ids: Vec<String>,
    pub results: Vec<JobDonorsCheckResult>,
}

#[derive(Deserialize)]
struct SourceEntry {
    one_pace: PathBuf,
    donor: PathBuf,
    #[serde(default)]
    donors: Vec<PathBuf>,
    studio: Option<String>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum SourcesFile {
    Direct(SourceEntry),
    ByEpisode(BTreeMap<String, SourceEntry>),
}

#[tauri::command]
pub(crate) async fn check_job_donors(
    state: State<'_, Dashboard>,
    job_id: String,
) -> BridgeResult<JobDonorsCheckResult> {
    bridge(async {
        let job = find_job(&state, job_id).await?;
        check_job_donors_inner(&state, &job).await
    }
    .await)
}

#[tauri::command]
pub(crate) async fn link_cached_donors(
    app: tauri::AppHandle,
    state: State<'_, Dashboard>,
    job_id: String,
) -> BridgeResult<JobDonorsCheckResult> {
    bridge(async {
        let job = find_job(&state, job_id).await?;
        let check = link_cached_donors_inner(Some(&app), &state, &job).await?;
        Ok(check)
    }
    .await)
}

#[tauri::command]
pub(crate) async fn check_all_missing_donors(
    app: tauri::AppHandle,
    state: State<'_, Dashboard>,
) -> BridgeResult<BatchDonorsSyncResult> {
    bridge(async {
        let jobs = state.pipeline.jobs(&RunScope::All).await?;
        let mut checked_count = 0usize;
        let mut synced_job_ids = Vec::new();
        let mut still_missing_job_ids = Vec::new();
        let mut results = Vec::new();

        for mut job in jobs {
            job.manifest_path = crate::resolve_manifest_path(&state.root, &job.manifest_path);
            let manifest: Option<Manifest> = runner::read_json(&job.manifest_path).ok().flatten();
            if !is_missing_donor_job(&job, manifest.as_ref()) {
                continue;
            }
            checked_count += 1;
            let check = check_job_donors_inner(&state, &job).await?;
            if check.can_link_and_resume {
                let updated = link_cached_donors_inner(Some(&app), &state, &job).await?;
                synced_job_ids.push(job.event.job_id.clone());
                results.push(updated);
            } else {
                still_missing_job_ids.push(job.event.job_id.clone());
                results.push(check);
            }
        }

        if !synced_job_ids.is_empty() {
            state.wake.notify_one();
            let _ = app.emit_to("main", "pipeline-refresh", ());
        }

        Ok(BatchDonorsSyncResult {
            checked_count,
            synced_job_ids,
            still_missing_job_ids,
            results,
        })
    }
    .await)
}

pub(crate) fn is_missing_donor_job(job: &QueuedJob, manifest: Option<&Manifest>) -> bool {
    if manifest
        .and_then(|m| m.metadata.get("needs_donor"))
        .is_some()
    {
        return true;
    }
    if job.event.status != JobStatus::Failed || job.event.stage != Stage::Download {
        return false;
    }
    let err = job
        .error
        .as_deref()
        .unwrap_or_default()
        .to_lowercase();
    err.contains("донор") || err.contains("donor") || err.contains("sources.json")
}

pub(crate) async fn check_job_donors_inner(
    state: &Dashboard,
    job: &QueuedJob,
) -> Result<JobDonorsCheckResult> {
    let ffprobe = settings::resolve_tool_executable("ffprobe");
    let donor_cache_dir = state.settings.donor_cache_dir();
    let cache_dir = state.settings.cache_dir();
    let allow_fallback = state.settings.extended_snapshot().allow_studio_fallback;
    check_job_donors_with_paths(
        &state.root,
        &state.repository,
        job,
        &donor_cache_dir,
        &cache_dir,
        &ffprobe,
        allow_fallback,
        Some(state),
    )
    .await
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn check_job_donors_with_paths(
    root: &Path,
    repository: &storage::Repository,
    job: &QueuedJob,
    donor_cache_dir: &Path,
    cache_dir: &Path,
    ffprobe: &Path,
    allow_studio_fallback: bool,
    state: Option<&Dashboard>,
) -> Result<JobDonorsCheckResult> {
    let dir = job_dir(job)?;
    let manifest: Option<Manifest> = runner::read_json(&job.manifest_path).ok().flatten();
    let required_eps = resolve_required_episodes(root, repository, job, manifest.as_ref()).await?;

    let source_entry = read_job_source_entry(dir, &job.episode_id, &job.studio, allow_studio_fallback)?;
    let source_donors: Vec<PathBuf> = source_entry
        .as_ref()
        .map(|entry| {
            let mut list = if entry.donors.is_empty() {
                vec![entry.donor.clone()]
            } else {
                entry.donors.clone()
            };
            for p in &mut list {
                *p = resolve_job_file(dir, p);
            }
            list
        })
        .unwrap_or_default();

    let slug = studio_slug(&job.studio);
    let studio_cache_dir = donor_cache_dir.join(&slug);
    let studio_scan_files = scan_media_files_in_dir(&studio_cache_dir);

    let mut episodes = Vec::with_capacity(required_eps.len());
    let mut missing_episodes = Vec::new();
    let mut found_count = 0usize;

    for (idx, &ep) in required_eps.iter().enumerate() {
        let mut candidates = Vec::new();

        // 1. `<job_dir>/sources.json`
        for path in matching_sources_paths(&source_donors, ep, idx, required_eps.len()) {
            push_unique_path(&mut candidates, path);
        }

        // 2. `donor_cache_dir/<studio>/` (exact patterns + filename scan)
        for path in find_donor_candidates_in_studio_dir(&studio_cache_dir, &studio_scan_files, ep) {
            push_unique_path(&mut candidates, path);
        }

        // 3. Legacy cache locations
        push_unique_path(
            &mut candidates,
            cache_dir
                .join("donors")
                .join(format!("ep{ep:05}-{slug}.media")),
        );
        #[cfg(windows)]
        if let Some(local_app) = std::env::var_os("LOCALAPPDATA") {
            let app_studio_dir = PathBuf::from(local_app)
                .join("OnePaceSync")
                .join("donors")
                .join(&slug);
            if app_studio_dir != studio_cache_dir {
                let app_scan = scan_media_files_in_dir(&app_studio_dir);
                for path in find_donor_candidates_in_studio_dir(&app_studio_dir, &app_scan, ep) {
                    push_unique_path(&mut candidates, path);
                }
            }
        }

        let check = evaluate_episode_candidates(ep, &candidates, ffprobe).await;
        if check.status == "ready" {
            found_count += 1;
        } else {
            missing_episodes.push(ep);
        }
        episodes.push(check);
    }

    let one_pace_candidate = resolve_one_pace_path(
        state,
        job,
        manifest.as_ref(),
        source_entry.as_ref(),
        dir,
        cache_dir,
    )
    .await;

    let (one_pace_ready, one_pace_path, one_pace_size_bytes) = match one_pace_candidate {
        Some(path) => match fs::metadata(&path) {
            Ok(meta) if meta.is_file() && meta.len() > 0 => (
                true,
                Some(path.display().to_string()),
                Some(meta.len()),
            ),
            _ => (false, None, None),
        },
        None => (false, None, None),
    };

    let sources_registered = source_entry.is_some()
        && one_pace_ready
        && !source_donors.is_empty()
        && found_count == required_eps.len()
        && !required_eps.is_empty();

    let can_link_and_resume = !required_eps.is_empty() && found_count == required_eps.len();

    Ok(JobDonorsCheckResult {
        job_id: job.event.job_id.clone(),
        episode_id: job.episode_id.clone(),
        studio: job.studio.clone(),
        donor_cache_dir: studio_cache_dir.display().to_string(),
        total_required: required_eps.len(),
        found_count,
        missing_episodes,
        episodes,
        one_pace_ready,
        one_pace_path,
        one_pace_size_bytes,
        sources_registered,
        can_link_and_resume,
    })
}

pub(crate) async fn link_cached_donors_inner(
    app: Option<&tauri::AppHandle>,
    state: &Dashboard,
    job: &QueuedJob,
) -> Result<JobDonorsCheckResult> {
    let ffprobe = settings::resolve_tool_executable("ffprobe");
    let donor_cache_dir = state.settings.donor_cache_dir();
    let cache_dir = state.settings.cache_dir();
    let allow_fallback = state.settings.extended_snapshot().allow_studio_fallback;
    let check = link_cached_donors_with_parts(
        app,
        &state.root,
        &state.repository,
        &state.pipeline,
        job,
        &donor_cache_dir,
        &cache_dir,
        &ffprobe,
        allow_fallback,
        Some(state),
    )
    .await?;
    state.wake.notify_one();
    Ok(check)
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn link_cached_donors_with_parts(
    app: Option<&tauri::AppHandle>,
    root: &Path,
    repository: &storage::Repository,
    pipeline: &pipeline::PipelineManager,
    job: &QueuedJob,
    donor_cache_dir: &Path,
    cache_dir: &Path,
    ffprobe: &Path,
    allow_studio_fallback: bool,
    state: Option<&Dashboard>,
) -> Result<JobDonorsCheckResult> {
    let dir = job_dir(job)?.to_owned();
    fs::create_dir_all(&dir)?;

    let check = check_job_donors_with_paths(
        root,
        repository,
        job,
        donor_cache_dir,
        cache_dir,
        ffprobe,
        allow_studio_fallback,
        state,
    )
    .await?;
    if !check.can_link_and_resume {
        let missing = check
            .missing_episodes
            .iter()
            .map(|ep| format!("EP {ep}"))
            .collect::<Vec<_>>()
            .join(", ");
        bail!(
            "Не все доноры найдены или прошли проверку ({missing}). Сначала скачайте или выберите файлы."
        );
    }

    let donor_paths: Vec<PathBuf> = check
        .episodes
        .iter()
        .filter_map(|ep| ep.path.as_ref().map(PathBuf::from))
        .collect();
    let Some(primary_donor) = donor_paths.first() else {
        bail!("Список доноров пуст");
    };

    let mut manifest = read_or_default_manifest(&dir, job)?;
    manifest.metadata.remove("needs_donor");
    manifest.metadata.remove("leased_donor_episodes");
    manifest
        .source_paths
        .insert("donor".into(), primary_donor.clone());
    manifest
        .metadata
        .insert("donors".into(), serde_json::to_value(&donor_paths)?);

    let mut sources_registered = check.sources_registered;
    if let Some(op_str) = &check.one_pace_path {
        let op_path = PathBuf::from(op_str);
        if op_path.is_file() {
            manifest
                .source_paths
                .insert("one_pace".into(), op_path.clone());
            register_job_sources(&dir, &job.episode_id, &op_path, &donor_paths, &job.studio)?;
            sources_registered = true;
        }
    }

    if let Some(app_handle) = app {
        let scope = app_handle.asset_protocol_scope();
        let _ = scope.allow_directory(donor_cache_dir, true);
        for p in &donor_paths {
            if let Some(parent) = p.parent() {
                let _ = scope.allow_directory(parent, false);
            }
        }
    }

    runner::persist_manifest(&dir, &job.manifest_path, &mut manifest)?;
    if job.event.queue_state != QueueState::Queued {
        pipeline.resume(&job.event.job_id).await?;
    }
    if let Some(app_handle) = app {
        let _ = app_handle.emit_to("main", "pipeline-refresh", ());
    }

    Ok(JobDonorsCheckResult {
        sources_registered,
        ..check
    })
}

async fn resolve_required_episodes(
    root: &Path,
    repository: &storage::Repository,
    job: &QueuedJob,
    manifest: Option<&Manifest>,
) -> Result<Vec<u32>> {
    let mut eps = match runner::resolve_episode_numbers_from_repo(
        root,
        repository,
        &job.episode_id,
    )
    .await
    {
        Ok(list) => list,
        Err(err) => {
            if let Some(ep) = manifest
                .and_then(|m| m.metadata.get("needs_donor"))
                .and_then(|v| serde_json::from_value::<MissingDonorInfo>(v.clone()).ok())
                .map(|info| info.episode_number)
            {
                vec![ep]
            } else {
                return Err(err);
            }
        }
    };

    let mut seen = BTreeSet::new();
    eps.retain(|ep| seen.insert(*ep));
    Ok(eps)
}

fn read_job_source_entry(
    dir: &Path,
    episode_id: &str,
    job_studio: &str,
    allow_studio_fallback: bool,
) -> Result<Option<SourceEntry>> {
    let path = dir.join("sources.json");
    let Some(parsed) = runner::read_json::<SourcesFile>(&path)? else {
        return Ok(None);
    };
    let entry = match parsed {
        SourcesFile::Direct(s) => Some(s),
        SourcesFile::ByEpisode(mut map) => map.remove(episode_id),
    };
    let Some(entry) = entry else {
        return Ok(None);
    };
    if !allow_studio_fallback
        && let Some(configured) = entry.studio.as_deref()
        && !studio_matches(configured, job_studio)
        && studio_slug(configured) != studio_slug(job_studio)
    {
        return Ok(None);
    }
    Ok(Some(entry))
}

fn matching_sources_paths(
    source_donors: &[PathBuf],
    ep: u32,
    idx: usize,
    total_required: usize,
) -> Vec<PathBuf> {
    let mut matched = Vec::new();
    for path in source_donors {
        if parse_donor_filename(path).0.contains(&ep) {
            matched.push(path.clone());
        }
    }
    if !matched.is_empty() {
        return matched;
    }
    if total_required == 1 && source_donors.len() == 1 {
        return vec![source_donors[0].clone()];
    }
    if source_donors.len() == total_required
        && let Some(positional) = source_donors.get(idx)
    {
        return vec![positional.clone()];
    }
    Vec::new()
}

fn find_donor_candidates_in_studio_dir(
    studio_dir: &Path,
    scanned_files: &[PathBuf],
    ep: u32,
) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for stem in [
        format!("ep_{ep:04}"),
        format!("ep_{ep:03}"),
        format!("{ep:04}"),
        format!("{ep:03}"),
    ] {
        for ext in DONOR_MEDIA_EXTENSIONS {
            push_unique_path(&mut out, studio_dir.join(format!("{stem}.{ext}")));
        }
    }
    for path in scanned_files {
        if parse_donor_filename(path).0.contains(&ep) {
            push_unique_path(&mut out, path.clone());
        }
    }
    out
}

fn scan_media_files_in_dir(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut files: Vec<PathBuf> = entries
        .filter_map(|entry| entry.ok().map(|e| e.path()))
        .filter(|path| {
            path.is_file()
                && path
                    .extension()
                    .and_then(|ext| ext.to_str())
                    .is_some_and(|ext| {
                        DONOR_MEDIA_EXTENSIONS
                            .iter()
                            .any(|allowed| ext.eq_ignore_ascii_case(allowed))
                    })
        })
        .collect();
    files.sort();
    files
}

fn push_unique_path(list: &mut Vec<PathBuf>, candidate: PathBuf) {
    if !list.iter().any(|existing| existing == &candidate) {
        list.push(candidate);
    }
}

async fn evaluate_episode_candidates(
    episode_number: u32,
    candidates: &[PathBuf],
    ffprobe: &Path,
) -> DonorEpisodeCheck {
    let mut first_invalid: Option<DonorEpisodeCheck> = None;

    for candidate in candidates {
        let Ok(meta) = fs::metadata(candidate) else {
            continue;
        };
        if !meta.is_file() {
            continue;
        }
        let size_bytes = meta.len();
        let path_str = candidate.display().to_string();

        if size_bytes == 0 {
            if first_invalid.is_none() {
                first_invalid = Some(DonorEpisodeCheck {
                    episode_number,
                    status: "invalid".into(),
                    path: Some(path_str),
                    size_bytes: Some(0),
                    error: Some("Файл пуст (0 байт)".into()),
                });
            }
            continue;
        }

        match validate_media_ffprobe(ffprobe, candidate).await {
            Ok(validation) if validation.audio_streams > 0 => {
                return DonorEpisodeCheck {
                    episode_number,
                    status: "ready".into(),
                    path: Some(path_str),
                    size_bytes: Some(size_bytes),
                    error: None,
                };
            }
            Ok(_) => {
                if first_invalid.is_none() {
                    first_invalid = Some(DonorEpisodeCheck {
                        episode_number,
                        status: "invalid".into(),
                        path: Some(path_str),
                        size_bytes: Some(size_bytes),
                        error: Some("В файле не найдена аудиодорожка".into()),
                    });
                }
            }
            Err(err) => {
                if first_invalid.is_none() {
                    first_invalid = Some(DonorEpisodeCheck {
                        episode_number,
                        status: "invalid".into(),
                        path: Some(path_str),
                        size_bytes: Some(size_bytes),
                        error: Some(format!("{err:#}")),
                    });
                }
            }
        }
    }

    first_invalid.unwrap_or(DonorEpisodeCheck {
        episode_number,
        status: "missing".into(),
        path: None,
        size_bytes: None,
        error: None,
    })
}

async fn resolve_one_pace_path(
    state: Option<&Dashboard>,
    job: &QueuedJob,
    manifest: Option<&Manifest>,
    source_entry: Option<&SourceEntry>,
    dir: &Path,
    cache_dir: &Path,
) -> Option<PathBuf> {
    if let Some(entry) = source_entry {
        let p = resolve_job_file(dir, &entry.one_pace);
        if p.is_file() {
            return Some(p);
        }
    }
    if let Some(op) = manifest.and_then(|m| m.source_paths.get("one_pace")) {
        let p = resolve_job_file(dir, op);
        if p.is_file() {
            return Some(p);
        }
    }
    if let (Some(dash), Some(m)) = (state, manifest)
        && let Some(found) = resolve_preserved_one_pace(dash, job, m).await
    {
        return Some(found);
    }
    let direct_cached = cache_dir
        .join("jobs")
        .join(&job.event.job_id)
        .join("one_pace.mkv");
    if direct_cached.is_file() {
        return Some(direct_cached);
    }
    None
}

#[cfg(test)]
mod tests {
    use pipeline::{BatchRequest, EpisodeSelection, PipelineManager};
    use storage::{Episode, Repository};

    use super::*;

    #[tokio::test]
    async fn check_and_link_impel_down_donors_distinguishes_ready_missing_and_invalid() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let jobs_dir = root.join("jobs");
        let cache_dir = root.join("cache");
        let donor_cache_dir = cache_dir.join("donors");
        let shachi_dir = donor_cache_dir.join("shachiburi");
        fs::create_dir_all(&jobs_dir).unwrap();
        fs::create_dir_all(&shachi_dir).unwrap();

        #[cfg(windows)]
        let mock_ffprobe = {
            let p = root.join("mock_ffprobe.cmd");
            fs::write(
                &p,
                "@echo off\r\necho {\"streams\":[{\"codec_type\":\"video\"},{\"codec_type\":\"audio\"}],\"format\":{\"duration\":\"125.0\"}}\r\n",
            )
            .unwrap();
            p
        };
        #[cfg(not(windows))]
        let mock_ffprobe = {
            use std::os::unix::fs::PermissionsExt;
            let p = root.join("mock_ffprobe.sh");
            fs::write(
                &p,
                "#!/bin/sh\necho '{\"streams\":[{\"codec_type\":\"video\"},{\"codec_type\":\"audio\"}],\"format\":{\"duration\":\"125.0\"}}'\n",
            )
            .unwrap();
            let mut perms = fs::metadata(&p).unwrap().permissions();
            perms.set_mode(0o755);
            fs::set_permissions(&p, perms).unwrap();
            p
        };

        let db_path = root.join("onepace.db");
        let repository = Repository::open(&db_path).await.unwrap();
        repository
            .upsert_episode(&Episode {
                id: "293688544-001".into(),
                arc: "Impel Down".into(),
                episode_number: 1,
                title: "Impel Down 01".into(),
                original_episode_numbers: vec![422, 423],
            })
            .await
            .unwrap();

        let pipeline = PipelineManager::open(&db_path, &jobs_dir, 1).await.unwrap();
        let batch = pipeline
            .enqueue(BatchRequest {
                episodes: EpisodeSelection::Episodes(vec!["293688544-001".into()]),
                studio: "Shachiburi".into(),
                priority: 0,
            })
            .await
            .unwrap();
        let job_id = batch.job_ids[0].clone();
        let job_dir_path = jobs_dir.join(&job_id);
        fs::create_dir_all(&job_dir_path).unwrap();

        let one_pace_path = cache_dir.join("jobs").join(&job_id).join("one_pace.mkv");
        fs::create_dir_all(one_pace_path.parent().unwrap()).unwrap();
        fs::write(&one_pace_path, b"one-pace-reference-bytes").unwrap();

        let manifest_path = job_dir_path.join("manifest.json");
        let now = chrono::Utc::now();
        let mut manifest = Manifest {
            job_id: job_id.clone(),
            metadata: Default::default(),
            source_paths: Default::default(),
            stage: Stage::Download.name().into(),
            status: JobStatus::Failed,
            artifacts: Default::default(),
            created_at: now,
            updated_at: now,
        };
        manifest
            .source_paths
            .insert("one_pace".into(), one_pace_path.clone());
        manifest.metadata.insert(
            "needs_donor".into(),
            serde_json::to_value(MissingDonorInfo {
                job_id: job_id.clone(),
                episode_id: "293688544-001".into(),
                episode_number: 423,
                studio: "Shachiburi".into(),
                reason: "Не найден донор 423".into(),
            })
            .unwrap(),
        );
        runner::persist_manifest(&job_dir_path, &manifest_path, &mut manifest).unwrap();
        pipeline.pause(&job_id).await.unwrap();

        // 422 is valid in cache; 423 is empty (invalid)
        let ep422 = shachi_dir.join("ep_0422.mkv");
        fs::write(&ep422, b"valid-donor-422-bytes").unwrap();
        let ep423 = shachi_dir.join("ep_0423.mkv");
        fs::write(&ep423, b"").unwrap();

        let job = pipeline
            .jobs(&RunScope::Job(job_id.clone()))
            .await
            .unwrap()
            .pop()
            .unwrap();
        let check = check_job_donors_with_paths(
            root,
            &repository,
            &job,
            &donor_cache_dir,
            &cache_dir,
            &mock_ffprobe,
            false,
            None,
        )
        .await
        .unwrap();

        assert_eq!(check.total_required, 2);
        assert_eq!(check.found_count, 1);
        assert_eq!(check.missing_episodes, vec![423]);
        assert!(check.one_pace_ready);
        assert!(!check.can_link_and_resume);
        assert_eq!(check.episodes[0].status, "ready");
        assert_eq!(check.episodes[1].status, "invalid");

        // Now populate 423 and link cached donors -> registers sources.json, clears needs_donor, resumes job
        fs::write(&ep423, b"valid-donor-423-bytes").unwrap();
        let linked = link_cached_donors_with_parts(
            None,
            root,
            &repository,
            &pipeline,
            &job,
            &donor_cache_dir,
            &cache_dir,
            &mock_ffprobe,
            false,
            None,
        )
        .await
        .unwrap();

        assert_eq!(linked.found_count, 2);
        assert!(linked.missing_episodes.is_empty());
        assert!(linked.can_link_and_resume);
        assert!(linked.sources_registered);

        let updated_manifest: Manifest =
            runner::read_json(&manifest_path).unwrap().unwrap();
        assert!(!updated_manifest.metadata.contains_key("needs_donor"));

        let sources_json: serde_json::Value =
            serde_json::from_slice(&fs::read(job_dir_path.join("sources.json")).unwrap()).unwrap();
        assert_eq!(sources_json["293688544-001"]["studio"], "Shachiburi");
        assert_eq!(
            sources_json["293688544-001"]["donors"]
                .as_array()
                .unwrap()
                .len(),
            2
        );

        let resumed_job = pipeline
            .jobs(&RunScope::Job(job_id.clone()))
            .await
            .unwrap()
            .pop()
            .unwrap();
        assert_eq!(resumed_job.event.queue_state, QueueState::Queued);
    }
}
