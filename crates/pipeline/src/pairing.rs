use std::{
    collections::{BTreeMap, BTreeSet},
    fs, io,
    path::{Path, PathBuf},
    process::Stdio,
    time::Duration,
};

use core_types::{EpisodeCatalogEntry, JobStatus};
use serde::{Deserialize, Serialize};
use storage::Repository;
use tokio::{process::Command, time};

use crate::{QueuedJob, Stage};

const VIDEO_EXTENSIONS: &[&str] = &["mkv", "mp4", "m4v", "avi", "ts", "mov", "webm", "media"];
const IGNORED_OUTPUT_NAMES: &[&str] = &["final.mkv", "telegram.mp4", "qa_reel.mp4"];
const KNOWN_STUDIOS: &[&str] = &[
    "AniLibria",
    "AniMedia",
    "Shachiburi",
    "AniDUB",
    "Persona99",
    "AnimeVost",
    "JAM",
    "Amber",
    "StudioBand",
];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MediaFileSummary {
    pub path: PathBuf,
    pub filename: String,
    pub episode_numbers: Vec<u32>,
    pub studio_hint: Option<String>,
    pub duration_ms: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PairedEpisodePreview {
    pub episode_id: String,
    pub arc: String,
    pub arc_order: i32,
    pub episode_number: i64,
    pub title: String,
    pub original_episode_numbers: Vec<i64>,
    pub one_pace_path: PathBuf,
    pub donor_paths: Vec<PathBuf>,
    pub studio: String,
    pub confidence: f64,
    pub match_reason: String,
    pub warnings: Vec<String>,
    pub existing_job_id: Option<String>,
    pub existing_status: Option<JobStatus>,
    pub enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UnmatchedMedia {
    pub path: PathBuf,
    pub reason: String,
    pub duration_ms: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BatchArcPreview {
    pub onepace_dir: PathBuf,
    pub donor_dir: PathBuf,
    pub detected_arc: Option<String>,
    pub resolved_studio: String,
    pub pairs: Vec<PairedEpisodePreview>,
    pub unmatched_onepace: Vec<UnmatchedMedia>,
    pub available_donors: Vec<MediaFileSummary>,
}

#[derive(Debug, Clone)]
pub struct PairArcOptions<'a> {
    pub studio: Option<&'a str>,
    pub preferred_studios: &'a [String],
    pub arc_filter: Option<&'a str>,
    pub start_episode: Option<i64>,
    pub limit: Option<usize>,
    pub ffprobe_path: Option<&'a Path>,
}

#[derive(Debug, Clone, Default)]
pub struct OnePaceFilenameHint {
    pub arc_hint: Option<String>,
    pub arc_episode: Option<i64>,
    pub original_episodes: Vec<i64>,
    pub studio_hint: Option<String>,
}

#[derive(Debug, Clone)]
struct ScannedFile {
    path: PathBuf,
    stem: String,
    parent_hint: String,
}

#[derive(Debug, Clone, Default)]
struct ProbeHint {
    duration_ms: Option<u64>,
    title_tag: Option<String>,
    subtitle_languages: Vec<String>,
}

/// Scans `root` recursively for candidate video media files while skipping job outputs and temp artifacts.
pub fn scan_video_files(root: &Path) -> io::Result<Vec<PathBuf>> {
    let mut files = Vec::new();
    if root.is_file() {
        if is_video_file(root) {
            files.push(std::path::absolute(root)?);
        }
        return Ok(files);
    }
    if !root.is_dir() {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            format!("media directory does not exist: {}", root.display()),
        ));
    }
    collect_video_files(root, &mut files, 0)?;
    files.sort();
    files.dedup();
    Ok(files)
}

fn collect_video_files(dir: &Path, out: &mut Vec<PathBuf>, depth: usize) -> io::Result<()> {
    if depth > 8 {
        return Ok(());
    }
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        if name.starts_with('.') || name.eq_ignore_ascii_case("vocal-stems") {
            continue;
        }
        let meta = entry.metadata()?;
        if meta.is_dir() {
            collect_video_files(&path, out, depth + 1)?;
        } else if meta.is_file() && meta.len() > 0 && is_video_file(&path) {
            out.push(std::path::absolute(path)?);
        }
    }
    Ok(())
}

fn is_video_file(path: &Path) -> bool {
    let Some(name) = path.file_name().and_then(|value| value.to_str()) else {
        return false;
    };
    let lower = name.to_ascii_lowercase();
    if lower.starts_with("preview_slice_")
        || lower.ends_with(".part")
        || IGNORED_OUTPUT_NAMES.contains(&lower.as_str())
    {
        return false;
    }
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| VIDEO_EXTENSIONS.contains(&ext.to_ascii_lowercase().as_str()))
}

fn normalize_text(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut last_space = true;
    for ch in raw.chars() {
        if ch.is_alphanumeric() {
            for lower in ch.to_lowercase() {
                out.push(lower);
            }
            last_space = false;
        } else if !last_space {
            out.push(' ');
            last_space = true;
        }
    }
    out.trim().to_owned()
}

pub fn detect_studio_in_text(raw: &str) -> Option<String> {
    let lower = raw.to_ascii_lowercase();
    KNOWN_STUDIOS
        .iter()
        .find(|studio| lower.contains(&studio.to_ascii_lowercase()))
        .map(|studio| (*studio).to_owned())
}

fn is_crc32_bracket(inner: &str) -> bool {
    let trimmed = inner.trim();
    trimmed.len() == 8 && trimmed.bytes().all(|b| b.is_ascii_hexdigit())
}

fn is_noise_token(token: &str) -> bool {
    let lower = token.trim().to_ascii_lowercase();
    matches!(
        lower.as_str(),
        "2160p"
            | "1440p"
            | "1080p"
            | "720p"
            | "576p"
            | "480p"
            | "360p"
            | "4k"
            | "x264"
            | "x265"
            | "h264"
            | "h265"
            | "hevc"
            | "avc"
            | "av1"
            | "10bit"
            | "8bit"
            | "aac"
            | "flac"
            | "ac3"
            | "eac3"
            | "opus"
            | "dts"
            | "web"
            | "dl"
            | "webdl"
            | "webrip"
            | "bdrip"
            | "bluray"
            | "bd"
            | "remux"
            | "dvdrip"
            | "ass"
            | "sub"
            | "dub"
            | "raw"
            | "v2"
            | "wip"
    )
}

fn clean_stem_for_parsing(stem: &str) -> String {
    let mut cleaned = String::with_capacity(stem.len());
    let chars: Vec<char> = stem.chars().collect();
    let mut idx = 0;
    while idx < chars.len() {
        if chars[idx] == '[' || chars[idx] == '(' {
            let close = if chars[idx] == '[' { ']' } else { ')' };
            if let Some(end_rel) = chars[idx + 1..].iter().position(|&ch| ch == close) {
                let inner: String = chars[idx + 1..idx + 1 + end_rel].iter().collect();
                if is_crc32_bracket(&inner) {
                    cleaned.push(' ');
                    idx += end_rel + 2;
                    continue;
                }
            }
        }
        cleaned.push(chars[idx]);
        idx += 1;
    }
    cleaned
}

fn parse_range_segment(raw: &str) -> Vec<i64> {
    let mut out = Vec::new();
    for piece in raw.split(',') {
        let piece = piece.trim();
        if piece.is_empty() {
            continue;
        }
        let normalized = piece.replace(['–', '—', '_'], "-");
        if let Some((left, right)) = normalized.split_once('-') {
            let start = left.trim().trim_start_matches(['e', 'E', 'p', 'P', '#']);
            let end = right.trim().trim_start_matches(['e', 'E', 'p', 'P', '#']);
            if let (Ok(a), Ok(b)) = (start.parse::<i64>(), end.parse::<i64>())
                && a > 0
                && b >= a
                && b - a <= 25
            {
                out.extend(a..=b);
                continue;
            }
        }
        let digits: String = piece
            .trim()
            .trim_start_matches(['e', 'E', 'p', 'P', '#'])
            .chars()
            .take_while(|c| c.is_ascii_digit())
            .collect();
        if let Ok(n) = digits.parse::<i64>()
            && (1..=3000).contains(&n)
            && !matches!(n, 360 | 480 | 576 | 720 | 1080 | 1440 | 2160)
        {
            out.push(n);
        }
    }
    out
}

fn extract_bracket_original_episodes(stem: &str) -> Vec<i64> {
    let mut out = Vec::new();
    for (open, close) in [('[', ']'), ('(', ')')] {
        let mut rest = stem;
        while let Some(start) = rest.find(open) {
            let after = &rest[start + 1..];
            let Some(end) = after.find(close) else {
                break;
            };
            let inner = after[..end].trim();
            rest = &after[end + 1..];
            if is_crc32_bracket(inner) || is_noise_token(inner) {
                continue;
            }
            let lower = inner.to_ascii_lowercase();
            if lower.contains("one pace")
                || lower.contains("1080")
                || lower.contains("720")
                || lower.contains("480")
                || lower.contains("360")
                || lower.contains("2160")
                || lower.contains("bit")
                || lower.contains("x26")
                || lower.contains("h26")
            {
                continue;
            }
            if inner
                .chars()
                .all(|c| c.is_ascii_digit() || matches!(c, '-' | '–' | '—' | ',' | ' ' | '#'))
                && inner.chars().any(|c| c.is_ascii_digit())
            {
                out.extend(parse_range_segment(inner));
            }
        }
    }
    out.sort_unstable();
    out.dedup();
    out
}

fn find_catalog_arc<'a>(haystack_norm: &str, catalog: &'a [EpisodeCatalogEntry]) -> Option<(String, &'a str)> {
    let mut best: Option<(usize, String, &'a str)> = None;
    let mut seen_arcs = BTreeSet::new();
    for entry in catalog {
        if !seen_arcs.insert(entry.arc.as_str()) {
            continue;
        }
        let arc_norm = normalize_text(&entry.arc);
        if arc_norm.len() < 3 {
            continue;
        }
        let padded_hay = format!(" {haystack_norm} ");
        let padded_arc = format!(" {arc_norm} ");
        if padded_hay.contains(&padded_arc) {
            let score = arc_norm.len();
            if best.as_ref().is_none_or(|(best_score, _, _)| score > *best_score) {
                best = Some((score, arc_norm, entry.arc.as_str()));
            }
        }
    }
    best.map(|(_, norm, arc)| (norm, arc))
}

/// Parses One Pace arc/episode/original-episode hints from a media file path using catalog arc names.
pub fn parse_onepace_filename(path: &Path, catalog: &[EpisodeCatalogEntry]) -> OnePaceFilenameHint {
    let stem = path
        .file_stem()
        .and_then(|value| value.to_str())
        .unwrap_or_default();
    let parent = path
        .parent()
        .and_then(|dir| dir.file_name())
        .and_then(|value| value.to_str())
        .unwrap_or_default();
    let cleaned = clean_stem_for_parsing(stem);
    let original_episodes = extract_bracket_original_episodes(&cleaned);
    let studio_hint = detect_studio_in_text(&cleaned);

    // Strip bracket blocks so resolution/chapter tags don't confuse arc episode numbers.
    let mut outside_brackets = String::with_capacity(cleaned.len());
    let mut depth = 0usize;
    for ch in cleaned.chars() {
        match ch {
            '[' | '(' => {
                depth += 1;
                outside_brackets.push(' ');
            }
            ']' | ')' => {
                depth = depth.saturating_sub(1);
                outside_brackets.push(' ');
            }
            _ if depth == 0 => outside_brackets.push(ch),
            _ => {}
        }
    }

    let stem_norm = normalize_text(&outside_brackets);
    let combined_norm = normalize_text(&format!("{parent} {outside_brackets}"));
    let arc_match = find_catalog_arc(&stem_norm, catalog)
        .or_else(|| find_catalog_arc(&combined_norm, catalog));

    let arc_hint = arc_match.as_ref().map(|(_, arc)| (*arc).to_owned());

    let extract_ep_from_tokens = |tokens: &[&str]| -> Option<i64> {
        for (i, &tok) in tokens.iter().enumerate() {
            if is_noise_token(tok) {
                continue;
            }
            if matches!(tok, "ep" | "e" | "episode" | "part")
                && let Some(next) = tokens.get(i + 1)
                && let Ok(n) = next.parse::<i64>()
                && (1..=300).contains(&n)
            {
                return Some(n);
            }
            for prefix in ["ep", "e"] {
                if let Some(rest) = tok.strip_prefix(prefix)
                    && !rest.is_empty()
                    && rest.chars().all(|c| c.is_ascii_digit())
                    && let Ok(n) = rest.parse::<i64>()
                    && (1..=300).contains(&n)
                {
                    return Some(n);
                }
            }
        }
        for &tok in tokens {
            if is_noise_token(tok) {
                continue;
            }
            let num_part = tok.strip_suffix("v2").or(Some(tok)).unwrap_or(tok);
            if num_part.chars().all(|c| c.is_ascii_digit())
                && let Ok(n) = num_part.parse::<i64>()
                && (1..=300).contains(&n)
            {
                return Some(n);
            }
        }
        None
    };

    let arc_episode = if let Some((ref arc_norm, _)) = arc_match {
        if let Some(pos) = stem_norm.find(arc_norm.as_str()) {
            let after = &stem_norm[pos + arc_norm.len()..];
            let tokens: Vec<&str> = after.split_whitespace().collect();
            extract_ep_from_tokens(&tokens)
        } else {
            let tokens: Vec<&str> = stem_norm.split_whitespace().collect();
            extract_ep_from_tokens(&tokens)
        }
    } else {
        let tokens: Vec<&str> = stem_norm.split_whitespace().collect();
        extract_ep_from_tokens(&tokens)
    };

    OnePaceFilenameHint {
        arc_hint,
        arc_episode,
        original_episodes,
        studio_hint,
    }
}

/// Parses original episode number(s) (supporting single & range patterns like `538-541`) from a donor filename.
pub fn parse_donor_filename(path: &Path) -> (Vec<u32>, Option<String>) {
    let stem = path
        .file_stem()
        .and_then(|value| value.to_str())
        .unwrap_or_default();
    let studio = detect_studio_in_text(stem);
    let cleaned = clean_stem_for_parsing(stem);
    let mut numbers = Vec::<u32>::new();

    let push_num = |value: i64, explicit: bool, list: &mut Vec<u32>| {
        if !(1..=3000).contains(&value) {
            return;
        }
        if !explicit
            && (matches!(value, 360 | 480 | 576 | 720 | 1080 | 1440 | 2160)
                || (1999..=2035).contains(&value))
        {
            return;
        }
        if let Ok(ep) = u32::try_from(value) {
            list.push(ep);
        }
    };

    // 1. Handle explicit donor cache names: donor-538-<hash>.media
    let lower = cleaned.to_ascii_lowercase();
    if let Some(rest) = lower.strip_prefix("donor-")
        && let Some((head, _)) = rest.split_once('-')
        && let Ok(n) = head.parse::<i64>()
    {
        push_num(n, true, &mut numbers);
    }

    // 2. Scan delimited segments for ranges (e.g., 538-539, 538_541, EP538-EP540) and single tokens.
    let mut i = 0usize;
    let bytes = cleaned.as_bytes();
    while i < bytes.len() {
        let ch = bytes[i] as char;
        if ch.is_ascii_alphanumeric() || ch == '#' {
            let start = i;
            while i < bytes.len() && {
                let c = bytes[i] as char;
                c.is_ascii_alphanumeric() || matches!(c, '-' | '–' | '—' | '_' | '#')
            } {
                i += 1;
            }
            let chunk = &cleaned[start..i];
            let chunk_lower = chunk.to_ascii_lowercase();
            // Skip dimensions like 1920x1080 or noise tokens.
            if chunk_lower.contains('x')
                && chunk_lower
                    .split('x')
                    .all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()))
            {
                continue;
            }
            let subparts: Vec<&str> = chunk.split('_').collect();
            // Check underscore range pair like 538_541 when both parts are pure integers
            if subparts.len() == 2
                && let (Ok(a), Ok(b)) = (
                    subparts[0]
                        .trim_start_matches(['e', 'E', 'p', 'P', '#'])
                        .parse::<i64>(),
                    subparts[1]
                        .trim_start_matches(['e', 'E', 'p', 'P', '#'])
                        .parse::<i64>(),
                )
                && a > 10
                && b > a
                && b - a <= 15
                && !matches!(a, 480 | 720 | 1080 | 1920)
                && !matches!(b, 480 | 720 | 1080 | 2160)
            {
                for ep in a..=b {
                    push_num(ep, true, &mut numbers);
                }
                continue;
            }

            for part in subparts {
                let norm = part.replace(['–', '—'], "-");
                let part_lower = norm.to_ascii_lowercase();
                if is_noise_token(&part_lower) || is_crc32_bracket(&part_lower) {
                    continue;
                }
                if let Some((left, right)) = norm.split_once('-') {
                    let strip_ep = |s: &str| -> (Option<i64>, bool) {
                        let sl = s.trim().to_ascii_lowercase();
                        for p in ["ep", "e", "#"] {
                            if let Some(rest) = sl.strip_prefix(p)
                                && let Ok(v) = rest.parse::<i64>()
                            {
                                return (Some(v), true);
                            }
                        }
                        if let Ok(v) = sl.parse::<i64>() {
                            return (Some(v), false);
                        }
                        (None, false)
                    };
                    let (a_opt, a_exp) = strip_ep(left);
                    let (b_opt, b_exp) = strip_ep(right);
                    if let (Some(a), Some(b)) = (a_opt, b_opt)
                        && a > 0
                        && b >= a
                        && b - a <= 20
                        && (a_exp || b_exp || (a >= 10 && !matches!(a, 480 | 720 | 1080)))
                    {
                        for ep in a..=b {
                            push_num(ep, a_exp || b_exp || a >= 10, &mut numbers);
                        }
                        continue;
                    }
                }
                // Handle S01E538 or EP538 or E538 or #538 or 538v2
                if let Some(e_pos) = part_lower.find('e')
                    && e_pos > 0
                    && part_lower[..e_pos]
                        .strip_prefix('s')
                        .is_some_and(|s| !s.is_empty() && s.chars().all(|c| c.is_ascii_digit()))
                    && let Some(val) = part_lower[e_pos + 1..]
                        .split('-')
                        .next()
                        .and_then(|d| d.parse::<i64>().ok())
                {
                    push_num(val, true, &mut numbers);
                    continue;
                }
                let mut stripped = part_lower.as_str();
                let mut explicit = false;
                for p in ["episode", "ep", "e", "#"] {
                    if let Some(rest) = stripped.strip_prefix(p)
                        && !rest.is_empty()
                    {
                        stripped = rest;
                        explicit = true;
                        break;
                    }
                }
                let stripped = stripped.strip_suffix("v2").unwrap_or(stripped);
                if !stripped.is_empty()
                    && stripped.chars().all(|c| c.is_ascii_digit())
                    && let Ok(n) = stripped.parse::<i64>()
                {
                    push_num(n, explicit, &mut numbers);
                }
            }
        } else {
            i += 1;
        }
    }

    numbers.sort_unstable();
    numbers.dedup();
    (numbers, studio)
}

async fn probe_media_hint(path: &Path, ffprobe: &Path) -> Option<ProbeHint> {
    let mut cmd = Command::new(ffprobe);
    cmd.args([
        "-v",
        "error",
        "-show_entries",
        "format=duration:format_tags=title:stream=codec_type:stream_tags=language,title",
        "-of",
        "json",
        "-i",
    ])
    .arg(path)
    .stdin(Stdio::null())
    .kill_on_drop(true);
    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000);
    let output = time::timeout(Duration::from_secs(12), cmd.output())
        .await
        .ok()?
        .ok()?;
    if !output.status.success() {
        return None;
    }
    #[derive(Deserialize)]
    struct ProbeOut {
        format: Option<FormatOut>,
        #[serde(default)]
        streams: Vec<StreamOut>,
    }
    #[derive(Deserialize)]
    struct FormatOut {
        duration: Option<String>,
        #[serde(default)]
        tags: BTreeMap<String, String>,
    }
    #[derive(Deserialize)]
    struct StreamOut {
        codec_type: Option<String>,
        #[serde(default)]
        tags: BTreeMap<String, String>,
    }
    let parsed: ProbeOut = serde_json::from_slice(&output.stdout).ok()?;
    let duration_ms = parsed
        .format
        .as_ref()
        .and_then(|fmt| fmt.duration.as_deref())
        .and_then(|raw| raw.parse::<f64>().ok())
        .filter(|secs| secs.is_finite() && *secs > 0.0)
        .map(|secs| (secs * 1000.0).round() as u64);
    let title_tag = parsed
        .format
        .as_ref()
        .and_then(|fmt| {
            fmt.tags
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case("title"))
                .map(|(_, v)| v.clone())
        })
        .filter(|t| !t.trim().is_empty());
    let mut subtitle_languages = Vec::new();
    for stream in parsed.streams {
        let lang = stream
            .tags
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case("language"))
            .map(|(_, v)| v.trim().to_ascii_lowercase());
        if stream.codec_type.as_deref() == Some("subtitle")
            && let Some(lang) = lang
        {
            subtitle_languages.push(lang);
        }
    }
    Some(ProbeHint {
        duration_ms,
        title_tag,
        subtitle_languages,
    })
}

fn resolve_studio(options: &PairArcOptions<'_>, donors: &[MediaFileSummary]) -> String {
    if let Some(explicit) = options.studio.map(str::trim).filter(|s| !s.is_empty()) {
        return explicit.to_owned();
    }
    for preferred in options.preferred_studios {
        if donors.iter().any(|d| {
            d.studio_hint
                .as_deref()
                .is_some_and(|hint| hint.eq_ignore_ascii_case(preferred))
        }) {
            return preferred.clone();
        }
    }
    for donor in donors {
        if let Some(hint) = &donor.studio_hint {
            return hint.clone();
        }
    }
    options
        .preferred_studios
        .first()
        .cloned()
        .unwrap_or_else(|| "AniMedia".into())
}

fn score_catalog_match(
    hint: &OnePaceFilenameHint,
    stem_norm: &str,
    entry: &EpisodeCatalogEntry,
    probe: Option<&ProbeHint>,
) -> Option<(f64, String)> {
    let mut score = 0.0_f64;
    let mut reasons = Vec::new();

    if let Some(arc_hint) = &hint.arc_hint
        && entry.arc.eq_ignore_ascii_case(arc_hint)
    {
        score += 0.45;
        reasons.push(format!("arc '{}'", entry.arc));
    }
    if let Some(ep_num) = hint.arc_episode
        && i64::from(entry.episode_number) == ep_num
    {
        if hint.arc_hint.as_deref().is_some_and(|a| a.eq_ignore_ascii_case(&entry.arc)) {
            score += 0.50;
            reasons.push(format!("EP {:02}", ep_num));
        } else {
            score += 0.25;
            reasons.push(format!("ep {:02}", ep_num));
        }
    }

    if !hint.original_episodes.is_empty() && !entry.original_episode_numbers.is_empty() {
        let parsed_set: BTreeSet<i64> = hint.original_episodes.iter().copied().collect();
        let cat_set: BTreeSet<i64> = entry.original_episode_numbers.iter().copied().collect();
        let intersection = parsed_set.intersection(&cat_set).count();
        let union = parsed_set.union(&cat_set).count();
        if intersection > 0 && union > 0 {
            let jaccard = intersection as f64 / union as f64;
            score += jaccard * 0.55;
            reasons.push(format!("orig {intersection}/{union}"));
        }
    }

    let title_norm = normalize_text(&entry.title);
    if title_norm.len() >= 6 && stem_norm.contains(&title_norm) {
        score += 0.35;
        reasons.push("title".into());
    }

    if let Some(hint_probe) = probe {
        if let Some(tag) = &hint_probe.title_tag {
            let tag_norm = normalize_text(tag);
            if title_norm.len() >= 5 && tag_norm.contains(&title_norm) {
                score += 0.30;
                reasons.push("metadata title".into());
            }
        }
        if let Some(ms) = hint_probe.duration_ms {
            // Typical One Pace episode runs ~12..40 minutes depending on original episodes combined.
            let expected_ms = (entry.original_episode_numbers.len().max(1) as f64) * 18.0 * 60_000.0;
            let ratio = ms as f64 / expected_ms.max(1.0);
            if (0.45..=1.65).contains(&ratio) {
                score += 0.08;
                if !hint_probe.subtitle_languages.is_empty() {
                    score += 0.04;
                }
            }
        }
    }

    (score >= 0.45).then(|| (score.min(1.0), reasons.join(" + ")))
}

/// Scans One Pace and donor folders, matches episodes chronologically with fallback heuristics,
/// and annotates existing SQLite job status.
pub async fn pair_arc_directories(
    repository: &Repository,
    existing_jobs: &[QueuedJob],
    onepace_dir: &Path,
    donor_dir: &Path,
    options: &PairArcOptions<'_>,
) -> io::Result<BatchArcPreview> {
    let catalog = repository
        .list_episodes_with_progress()
        .await
        .map_err(io::Error::other)?;
    let onepace_files = scan_video_files(onepace_dir)?;
    let donor_files = scan_video_files(donor_dir)?;

    let mut donor_summaries: Vec<MediaFileSummary> = donor_files
        .into_iter()
        .map(|path| {
            let filename = path
                .file_name()
                .and_then(|v| v.to_str())
                .unwrap_or_default()
                .to_owned();
            let (episode_numbers, studio_hint) = parse_donor_filename(&path);
            MediaFileSummary {
                path,
                filename,
                episode_numbers,
                studio_hint,
                duration_ms: None,
            }
        })
        .collect();

    let resolved_studio = resolve_studio(options, &donor_summaries);

    let scanned_op: Vec<ScannedFile> = onepace_files
        .into_iter()
        .map(|path| {
            let stem = path
                .file_stem()
                .and_then(|v| v.to_str())
                .unwrap_or_default()
                .to_owned();
            let parent_hint = path
                .parent()
                .and_then(|p| p.file_name())
                .and_then(|v| v.to_str())
                .unwrap_or_default()
                .to_owned();
            ScannedFile {
                path,
                stem,
                parent_hint,
            }
        })
        .collect();

    struct InitialMatch<'a> {
        file: ScannedFile,
        entry: &'a EpisodeCatalogEntry,
        confidence: f64,
        reason: String,
    }

    let mut matched: Vec<InitialMatch<'_>> = Vec::new();
    let mut unmatched_onepace = Vec::new();

    for file in scanned_op {
        let hint = parse_onepace_filename(&file.path, &catalog);
        let stem_norm = normalize_text(&format!("{} {}", file.parent_hint, file.stem));
        let mut best: Option<(&EpisodeCatalogEntry, f64, String)> = None;
        for entry in &catalog {
            if let Some(filter) = options.arc_filter
                && !entry.arc.eq_ignore_ascii_case(filter.trim())
            {
                continue;
            }
            if let Some((score, reason)) = score_catalog_match(&hint, &stem_norm, entry, None)
                && best.as_ref().is_none_or(|(_, s, _)| score > *s)
            {
                best = Some((entry, score, reason));
            }
        }
        // Fallback: probe via ffprobe if filename parsing did not yield a confident catalog match.
        let mut probe_dur = None;
        if best.is_none()
            && let Some(ffprobe) = options.ffprobe_path
            && let Some(probe) = probe_media_hint(&file.path, ffprobe).await
        {
            probe_dur = probe.duration_ms;
            let mut probe_hint = hint.clone();
            if let Some(tag) = &probe.title_tag {
                let tag_parsed = parse_onepace_filename(Path::new(tag), &catalog);
                if probe_hint.arc_hint.is_none() {
                    probe_hint.arc_hint = tag_parsed.arc_hint;
                }
                if probe_hint.arc_episode.is_none() {
                    probe_hint.arc_episode = tag_parsed.arc_episode;
                }
                if probe_hint.original_episodes.is_empty() {
                    probe_hint.original_episodes = tag_parsed.original_episodes;
                }
            }
            for entry in &catalog {
                if let Some(filter) = options.arc_filter
                    && !entry.arc.eq_ignore_ascii_case(filter.trim())
                {
                    continue;
                }
                if let Some((score, reason)) =
                    score_catalog_match(&probe_hint, &stem_norm, entry, Some(&probe))
                    && best.as_ref().is_none_or(|(_, s, _)| score > *s)
                {
                    best = Some((entry, score, format!("probe fallback: {reason}")));
                }
            }
        }

        if let Some((entry, confidence, reason)) = best {
            matched.push(InitialMatch {
                file,
                entry,
                confidence,
                reason,
            });
        } else {
            unmatched_onepace.push(UnmatchedMedia {
                path: file.path,
                reason: "Could not parse arc/episode or original numbers from filename or metadata"
                    .into(),
                duration_ms: probe_dur,
            });
        }
    }

    // Determine dominant arc if no explicit --arc filter was supplied.
    let mut arc_counts: BTreeMap<&str, usize> = BTreeMap::new();
    for item in &matched {
        *arc_counts.entry(item.entry.arc.as_str()).or_default() += 1;
    }
    let detected_arc = options
        .arc_filter
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .or_else(|| {
            arc_counts
                .into_iter()
                .max_by_key(|(_, count)| *count)
                .map(|(arc, _)| arc.to_owned())
        });

    if let Some(arc_name) = &detected_arc
        && options.arc_filter.is_some()
    {
        matched.retain(|m| m.entry.arc.eq_ignore_ascii_case(arc_name));
    }

    // Deduplicate same episode_id keeping highest confidence.
    matched.sort_by(|a, b| {
        a.entry
            .arc_order
            .cmp(&b.entry.arc_order)
            .then_with(|| a.entry.episode_number.cmp(&b.entry.episode_number))
            .then_with(|| b.confidence.total_cmp(&a.confidence))
    });
    let mut deduped: Vec<InitialMatch<'_>> = Vec::with_capacity(matched.len());
    for item in matched {
        if deduped
            .last()
            .is_some_and(|prev| prev.entry.id == item.entry.id)
        {
            continue;
        }
        deduped.push(item);
    }

    if let Some(start) = options.start_episode {
        deduped.retain(|m| i64::from(m.entry.episode_number) >= start);
    }
    if let Some(limit) = options.limit {
        deduped.truncate(limit);
    }

    // If any donor has empty parsed episode numbers and ffprobe is available, lazily probe its duration.
    if let Some(ffprobe) = options.ffprobe_path {
        for donor in &mut donor_summaries {
            if donor.episode_numbers.is_empty()
                && let Some(probe) = probe_media_hint(&donor.path, ffprobe).await
            {
                donor.duration_ms = probe.duration_ms;
                if let Some(tag) = &probe.title_tag {
                    let (tag_eps, tag_studio) = parse_donor_filename(Path::new(tag));
                    if donor.episode_numbers.is_empty() {
                        donor.episode_numbers = tag_eps;
                    }
                    if donor.studio_hint.is_none() {
                        donor.studio_hint = tag_studio;
                    }
                }
            }
        }
    }

    let mut pairs = Vec::with_capacity(deduped.len());
    for item in deduped {
        let mut required_orig: Vec<u32> = item
            .entry
            .original_episode_numbers
            .iter()
            .filter_map(|&n| u32::try_from(n).ok())
            .collect();
        if required_orig.is_empty() {
            let hint = parse_onepace_filename(&item.file.path, &catalog);
            required_orig = hint
                .original_episodes
                .into_iter()
                .filter_map(|n| u32::try_from(n).ok())
                .collect();
        }

        let mut selected_donors: Vec<PathBuf> = Vec::new();
        let mut missing_orig = Vec::new();
        let mut studio_mismatch = false;

        for orig in &required_orig {
            let mut candidates: Vec<&MediaFileSummary> = donor_summaries
                .iter()
                .filter(|d| d.episode_numbers.contains(orig))
                .collect();
            candidates.sort_by_key(|d| {
                let studio_score = if d
                    .studio_hint
                    .as_deref()
                    .is_some_and(|s| s.eq_ignore_ascii_case(&resolved_studio))
                {
                    2_u8
                } else if d.studio_hint.is_none() {
                    1
                } else {
                    0
                };
                let single_bonus = if d.episode_numbers.len() == 1 { 1_u8 } else { 0 };
                (
                    std::cmp::Reverse(studio_score),
                    std::cmp::Reverse(single_bonus),
                    d.filename.clone(),
                )
            });
            if let Some(best_donor) = candidates.first() {
                if let Some(hint) = &best_donor.studio_hint
                    && !hint.eq_ignore_ascii_case(&resolved_studio)
                {
                    studio_mismatch = true;
                }
                if !selected_donors.contains(&best_donor.path) {
                    selected_donors.push(best_donor.path.clone());
                }
            } else {
                missing_orig.push(*orig);
            }
        }

        // Fallback heuristic: direct One Pace EP number folder convention (e.g. donor "09.mkv").
        let mut warnings = Vec::new();
        let mut reason = item.reason.clone();
        if selected_donors.is_empty()
            && let Ok(ep_u32) = u32::try_from(item.entry.episode_number)
            && let Some(direct) = donor_summaries
                .iter()
                .find(|d| d.episode_numbers == [ep_u32])
        {
            selected_donors.push(direct.path.clone());
            missing_orig.clear();
            reason = format!("{reason} + 1:1 EP fallback");
        }

        if !missing_orig.is_empty() {
            warnings.push(format!(
                "Missing donor files for original episodes: {}",
                missing_orig
                    .iter()
                    .map(|n| n.to_string())
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        }
        if studio_mismatch {
            warnings.push(format!(
                "Donor filename studio tag differs from selected '{resolved_studio}'"
            ));
        }
        if selected_donors.is_empty() {
            warnings.push("No matching donor files found in donor directory".into());
        }

        let existing = select_existing_job_for_pair(existing_jobs, &item.entry.id, &resolved_studio);
        let enabled = !selected_donors.is_empty();
        pairs.push(PairedEpisodePreview {
            episode_id: item.entry.id.clone(),
            arc: item.entry.arc.clone(),
            arc_order: item.entry.arc_order,
            episode_number: i64::from(item.entry.episode_number),
            title: item.entry.title.clone(),
            original_episode_numbers: item.entry.original_episode_numbers.clone(),
            one_pace_path: item.file.path,
            donor_paths: selected_donors,
            studio: resolved_studio.clone(),
            confidence: (item.confidence * 100.0).round() / 100.0,
            match_reason: reason,
            warnings,
            existing_job_id: existing.map(|j| j.event.job_id.clone()),
            existing_status: existing.map(|j| j.event.status),
            enabled,
        });
    }

    Ok(BatchArcPreview {
        onepace_dir: onepace_dir.to_owned(),
        donor_dir: donor_dir.to_owned(),
        detected_arc,
        resolved_studio,
        pairs,
        unmatched_onepace,
        available_donors: donor_summaries,
    })
}

/// Spec for creating or resuming a local paired episode job inside a batch arc run.
#[derive(Debug, Clone)]
pub struct LocalBatchPairSpec {
    pub episode_id: String,
    pub studio: String,
    pub one_pace_path: PathBuf,
    pub donor_paths: Vec<PathBuf>,
    pub reference_audio_stream: Option<u32>,
    pub donor_ru_stream: Option<u32>,
}

/// Outcome of preparing local batch-arc jobs in SQLite.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PreparedBatchArc {
    pub batch_id: String,
    pub job_ids: Vec<String>,
    pub created_or_resumed: Vec<String>,
    pub reused_approved: Vec<String>,
}

/// Writes `sources.json` for a local job directory atomically (supporting single or multi-donor paths).
pub fn write_job_sources_file(job_dir: &Path, spec: &LocalBatchPairSpec) -> io::Result<()> {
    fs::create_dir_all(job_dir)?;
    let primary_donor = spec.donor_paths.first().ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("pair for {} needs at least one donor", spec.episode_id),
        )
    })?;
    let payload = serde_json::json!({
        "one_pace": spec.one_pace_path,
        "donor": primary_donor,
        "donors": spec.donor_paths,
        "studio": spec.studio,
        "reference_audio_stream": spec.reference_audio_stream,
        "donor_ru_stream": spec.donor_ru_stream,
    });
    let temp = tempfile::NamedTempFile::new_in(job_dir)?.into_temp_path();
    fs::write(&temp, serde_json::to_vec_pretty(&payload)?)?;
    temp.persist(job_dir.join("sources.json"))
        .map_err(|err| err.error)?;
    Ok(())
}

/// Finds an existing queued/paused/failed/approved job for an episode + studio, returning whether
/// a new queued job is needed vs an existing job was resumed.
pub fn select_existing_job_for_pair<'a>(
    jobs: &'a [QueuedJob],
    episode_id: &str,
    studio: &str,
) -> Option<&'a QueuedJob> {
    jobs.iter()
        .filter(|job| job.episode_id == episode_id && job.studio.eq_ignore_ascii_case(studio))
        .max_by_key(|job| {
            let prio = match job.event.status {
                JobStatus::AutoApprove => 3_u8,
                JobStatus::NeedsReview | JobStatus::Running | JobStatus::Pending => 2,
                _ => 1,
            };
            (prio, job.last_completed_stage.map_or(0, Stage::index))
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fake_catalog() -> Vec<EpisodeCatalogEntry> {
        vec![
            EpisodeCatalogEntry {
                id: "2070578030-009".into(),
                arc: "Fishman Island".into(),
                arc_order: 26,
                episode_number: 9,
                title: "At the Sea Forest! Arlong and Hody".into(),
                original_episode_numbers: vec![538, 539, 541],
                earliest_original_episode_number: Some(538),
                is_watched: false,
                watched_at: None,
            },
            EpisodeCatalogEntry {
                id: "2070578030-010".into(),
                arc: "Fishman Island".into(),
                arc_order: 26,
                episode_number: 10,
                title: "Otohime, Fisher Tiger, and the Sun Pirates!".into(),
                original_episode_numbers: vec![540, 541],
                earliest_original_episode_number: Some(540),
                is_watched: false,
                watched_at: None,
            },
            EpisodeCatalogEntry {
                id: "w7-08".into(),
                arc: "Water Seven".into(),
                arc_order: 18,
                episode_number: 8,
                title: "CP9".into(),
                original_episode_numbers: vec![245, 246],
                earliest_original_episode_number: Some(245),
                is_watched: false,
                watched_at: None,
            },
        ]
    }

    #[test]
    fn parses_onepace_filenames_across_formats() {
        let catalog = fake_catalog();
        let a = parse_onepace_filename(
            Path::new("[One Pace][538-539, 541] Fishman Island 09 [1080p][1A2B3C4D].mkv"),
            &catalog,
        );
        assert_eq!(a.arc_hint.as_deref(), Some("Fishman Island"));
        assert_eq!(a.arc_episode, Some(9));
        assert_eq!(a.original_episodes, vec![538, 539, 541]);

        let b = parse_onepace_filename(Path::new("One Pace 124 Water Seven 08.mkv"), &catalog);
        assert_eq!(b.arc_hint.as_deref(), Some("Water Seven"));
        assert_eq!(b.arc_episode, Some(8));
    }

    #[test]
    fn parses_donor_single_range_and_cached_names_without_resolution_false_positives() {
        assert_eq!(
            parse_donor_filename(Path::new("[AniMedia] One Piece - 538 [1080p][10bit].mkv")),
            (vec![538], Some("AniMedia".into()))
        );
        assert_eq!(
            parse_donor_filename(Path::new("One_Piece_538-540_AniLibria_720p.mp4")),
            (vec![538, 539, 540], Some("AniLibria".into()))
        );
        assert_eq!(
            parse_donor_filename(Path::new("donor-541-7a40fcd5d857.media")).0,
            vec![541]
        );
    }

    #[tokio::test]
    async fn pairs_multi_episode_donors_and_ranges_chronologically() {
        let repo = Repository::in_memory().await.unwrap();
        for entry in fake_catalog() {
            repo.upsert_catalog_episode(&entry).await.unwrap();
        }
        let temp = tempfile::tempdir().unwrap();
        let op_dir = temp.path().join("onepace");
        let dn_dir = temp.path().join("donors");
        fs::create_dir_all(&op_dir).unwrap();
        fs::create_dir_all(&dn_dir).unwrap();
        fs::write(
            op_dir.join("[One Pace][538-539, 541] Fishman Island 09 [1080p].mkv"),
            b"op9",
        )
        .unwrap();
        fs::write(
            op_dir.join("[One Pace][540-541] Fishman Island 10 [1080p].mkv"),
            b"op10",
        )
        .unwrap();
        fs::write(dn_dir.join("[AniMedia] One Piece - 538-539.mkv"), b"d538_539").unwrap();
        fs::write(dn_dir.join("[AniMedia] One Piece - 540.mkv"), b"d540").unwrap();
        fs::write(dn_dir.join("[AniMedia] One Piece - 541.mkv"), b"d541").unwrap();

        let preferred = vec!["AniLibria".into(), "AniMedia".into()];
        let preview = pair_arc_directories(
            &repo,
            &[],
            &op_dir,
            &dn_dir,
            &PairArcOptions {
                studio: Some("AniMedia"),
                preferred_studios: &preferred,
                arc_filter: Some("Fishman Island"),
                start_episode: Some(9),
                limit: Some(20),
                ffprobe_path: None,
            },
        )
        .await
        .unwrap();

        assert_eq!(preview.detected_arc.as_deref(), Some("Fishman Island"));
        assert_eq!(preview.pairs.len(), 2);
        assert_eq!(preview.pairs[0].episode_number, 9);
        assert_eq!(preview.pairs[0].donor_paths.len(), 2);
        assert_eq!(preview.pairs[1].episode_number, 10);
        assert_eq!(preview.pairs[1].donor_paths.len(), 2);
        assert!(preview.pairs[0].warnings.is_empty());
        assert!(preview.pairs[1].warnings.is_empty());
    }
}
