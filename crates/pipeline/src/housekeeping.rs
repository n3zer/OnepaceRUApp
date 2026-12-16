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
        .to_owned()
}

/// Copies `final.mkv` for `AutoApprove` episodes into `export_library_dir` and cleans temporary caches.
pub fn post_approve_housekeeping(
    data_root: &Path,
    job_dir: &Path,
    episode_id: &str,
    studio: &str,
    catalog: &[EpisodeCatalogEntry],
    settings: &AppSettings,
) -> io::Result<Option<PathBuf>> {
    let mut exported = None;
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
