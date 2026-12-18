use std::{
    fs, io,
    path::{Path, PathBuf},
};

use core_types::{AppSettings, EpisodeCatalogEntry};

fn resolve_path_from(base: &Path, raw: &str) -> PathBuf {
    let path = PathBuf::from(raw.trim());
    if path.is_absolute() {
        path
    } else {
        base.join(path)
    }
}

fn sanitize_filename_part(raw: &str) -> String {
    raw.chars()
        .map(|ch| match ch {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .collect::<String>()
        .trim()
        .trim_end_matches(&['.', ' '][..])
        .to_owned()
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct PublishedOutputs {
    pub mkv: Option<PathBuf>,
    pub mp4: Option<PathBuf>,
    pub linked: usize,
    pub copied: usize,
}

fn human_output_paths(
    output_root: &Path,
    episode_id: &str,
    catalog: &[EpisodeCatalogEntry],
) -> (PathBuf, String) {
    if let Some(entry) = catalog.iter().find(|entry| entry.id == episode_id) {
        let arc_clean = sanitize_filename_part(&entry.arc);
        let arc_name = if arc_clean.is_empty() {
            "Uncategorized".to_owned()
        } else {
            arc_clean
        };
        let dir = output_root.join(&arc_name);
        let stem = format!("{arc_name} - EP {:02}", entry.episode_number);
        (dir, stem)
    } else {
        let dir = output_root.join("Uncategorized");
        let ep_clean = sanitize_filename_part(episode_id);
        let stem = if ep_clean.is_empty() {
            "Episode".to_owned()
        } else {
            ep_clean
        };
        (dir, stem)
    }
}

/// Hardlinks `src` to `target` on the same filesystem so zero extra disk space is consumed,
/// falling back to atomic copy across drives, safely replacing an existing entry.
fn link_or_copy_replace(src: &Path, target: &Path) -> io::Result<bool> {
    let parent = target.parent().unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent)?;
    let stage = parent.join(format!(
        ".publish-{}-{}.tmp",
        std::process::id(),
        target.file_name().and_then(|n| n.to_str()).unwrap_or("out")
    ));
    let _ = fs::remove_file(&stage);
    if fs::hard_link(src, &stage).is_ok() {
        if target.exists() {
            let _ = fs::remove_file(target);
        }
        if fs::rename(&stage, target).is_ok() {
            return Ok(true);
        }
        let _ = fs::remove_file(&stage);
        if fs::hard_link(src, target).is_ok() {
            return Ok(true);
        }
    }
    let temp_path = tempfile::NamedTempFile::new_in(parent)?.into_temp_path();
    fs::copy(src, &temp_path)?;
    if target.exists() {
        let _ = fs::remove_file(target);
    }
    temp_path.persist(target).map_err(|error| error.error)?;
    Ok(false)
}

/// Publishes or refreshes human-readable `<Arc Name> - EP <02d>.mkv` / `.mp4` links in `output_dir`.
pub fn publish_job_outputs(
    data_root: &Path,
    job_dir: &Path,
    episode_id: &str,
    catalog: &[EpisodeCatalogEntry],
    settings: &AppSettings,
) -> io::Result<PublishedOutputs> {
    let mut published = PublishedOutputs::default();
    let output_root = resolve_path_from(data_root, &settings.output_dir);
    let (arc_dir, stem) = human_output_paths(&output_root, episode_id, catalog);

    let final_mkv = job_dir.join("final.mkv");
    if final_mkv.is_file() {
        let target = arc_dir.join(format!("{stem}.mkv"));
        if link_or_copy_replace(&final_mkv, &target)? {
            published.linked += 1;
        } else {
            published.copied += 1;
        }
        published.mkv = Some(target);
    }

    let telegram_mp4 = job_dir.join("telegram.mp4");
    if telegram_mp4.is_file() {
        let target = arc_dir.join(format!("{stem}.mp4"));
        if link_or_copy_replace(&telegram_mp4, &target)? {
            published.linked += 1;
        } else {
            published.copied += 1;
        }
        published.mp4 = Some(target);
    }

    Ok(published)
}

/// Publishes outputs to `output_dir` (and optional `export_library_dir`) and cleans temporary caches.
pub fn post_approve_housekeeping(
    data_root: &Path,
    job_dir: &Path,
    episode_id: &str,
    studio: &str,
    catalog: &[EpisodeCatalogEntry],
    settings: &AppSettings,
) -> io::Result<Option<PathBuf>> {
    let mut exported = publish_job_outputs(data_root, job_dir, episode_id, catalog, settings)?
        .mkv;
    let final_mkv = job_dir.join("final.mkv");
    if let Some(export_raw) = settings.export_library_dir.as_deref()
        && !export_raw.trim().is_empty()
        && final_mkv.is_file()
    {
        let export_dir = resolve_path_from(data_root, export_raw);
        fs::create_dir_all(&export_dir)?;
        let ep = catalog.iter().find(|entry| entry.id == episode_id);
        let filename = match ep {
            Some(entry) => format!(
                "One Pace - {} - EP {:02} - {} [{}].mkv",
                sanitize_filename_part(&entry.arc),
                entry.episode_number,
                sanitize_filename_part(&entry.title),
                sanitize_filename_part(studio)
            ),
            None => format!(
                "One Pace - {} [{}].mkv",
                sanitize_filename_part(episode_id),
                sanitize_filename_part(studio)
            ),
        };
        let target = export_dir.join(filename);
        let temp_path = tempfile::NamedTempFile::new_in(&export_dir)?.into_temp_path();
        fs::copy(&final_mkv, &temp_path)?;
        temp_path.persist(&target).map_err(|error| error.error)?;
        exported = Some(target);
    }

    if settings.auto_clean_cache_on_approve {
        for sub in ["vocal-stems", "waveform_cache", ".tempo-cache", ".audio-", ".log-tools-"] {
            let exact = job_dir.join(sub);
            if exact.is_dir() {
                let _ = fs::remove_dir_all(&exact);
            }
        }
        if let Ok(entries) = fs::read_dir(job_dir) {
            for entry in entries.flatten() {
                let name = entry.file_name();
                let text = name.to_string_lossy();
                let path = entry.path();
                if path.is_dir()
                    && (text.starts_with(".audio-") || text.starts_with(".log-tools-"))
                {
                    let _ = fs::remove_dir_all(&path);
                } else if path.is_file()
                    && (text.starts_with("preview_slice_")
                        || text.starts_with("donor_track_")
                        || text.ends_with(".part")
                        || matches!(
                            text.as_ref(),
                            "ab_start.mp3" | "ab_mid.mp3" | "ab_end.mp3" | "qa_reel.mp3"
                        ))
                {
                    let _ = fs::remove_file(&path);
                }
            }
        }
    }
    Ok(exported)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn publish_job_outputs_formats_sanitized_arc_names_hardlinks_and_replaces() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let job_dir = root.join("jobs").join("job-09");
        fs::create_dir_all(&job_dir).unwrap();
        fs::write(job_dir.join("final.mkv"), b"mkv-v1").unwrap();
        fs::write(job_dir.join("telegram.mp4"), b"mp4-v1").unwrap();

        let catalog = vec![EpisodeCatalogEntry {
            id: "ep-09".into(),
            arc: "Fishman: Island?".into(),
            arc_order: 26,
            episode_number: 9,
            earliest_original_episode_number: Some(538),
            original_episode_numbers: vec![538],
            title: "At the Sea Forest".into(),
            is_watched: false,
            watched_at: None,
        }];
        let settings = AppSettings::default();
        let first = publish_job_outputs(root, &job_dir, "ep-09", &catalog, &settings).unwrap();
        let expected_mkv = root
            .join("output")
            .join("Fishman_ Island_")
            .join("Fishman_ Island_ - EP 09.mkv");
        let expected_mp4 = root
            .join("output")
            .join("Fishman_ Island_")
            .join("Fishman_ Island_ - EP 09.mp4");
        assert_eq!(first.mkv.as_ref(), Some(&expected_mkv));
        assert_eq!(first.mp4.as_ref(), Some(&expected_mp4));
        assert_eq!(first.linked, 2);
        assert_eq!(fs::read(&expected_mkv).unwrap(), b"mkv-v1");
        assert_eq!(fs::read(&expected_mp4).unwrap(), b"mp4-v1");

        // Atomically replacing final.mkv with a new file refreshes the hardlink target.
        fs::remove_file(job_dir.join("final.mkv")).unwrap();
        fs::write(job_dir.join("final.mkv"), b"mkv-v2").unwrap();
        let second = publish_job_outputs(root, &job_dir, "ep-09", &catalog, &settings).unwrap();
        assert_eq!(second.linked, 2);
        assert_eq!(fs::read(&expected_mkv).unwrap(), b"mkv-v2");
    }
}
