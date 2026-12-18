//! Загрузка и шаблонизация локального и удалённого каталогов доноров (`donor_catalog.json`).

use std::path::Path;

use anyhow::{Context, Result};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use tokio::fs;

use super::{DonorQuality, ResolvedCandidate, SourceTransport, studio_matches, studio_slug};

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct CatalogRule {
    #[serde(default)]
    pub episode_number: Option<u32>,
    #[serde(default)]
    pub episodes: Vec<u32>,
    #[serde(default)]
    pub episode_range: Option<String>,
    #[serde(default)]
    pub episode_pattern: Option<String>,
    pub studio: String,
    #[serde(default = "default_quality")]
    pub quality: DonorQuality,
    #[serde(default)]
    pub clean: bool,
    #[serde(default)]
    pub torrent_url: Option<String>,
    #[serde(default)]
    pub torrent_file: Option<String>,
    #[serde(default)]
    pub http_url: Option<String>,
    #[serde(default)]
    pub hls_url: Option<String>,
    #[serde(default)]
    pub referer: Option<String>,
}

fn default_quality() -> DonorQuality {
    DonorQuality::WebDl
}

#[derive(Deserialize)]
#[serde(untagged)]
enum CatalogDocument {
    Array(Vec<CatalogRule>),
    Object {
        #[serde(default, alias = "rules")]
        releases: Vec<CatalogRule>,
    },
}

/// Читает JSON каталога с диска или по HTTP(S) и разворачивает шаблоны для `(episode_number, studio)`.
pub async fn load_catalog_candidates(
    client: &Client,
    source: &str,
    episode_number: u32,
    studio: &str,
) -> Result<Vec<ResolvedCandidate>> {
    let trimmed = source.trim();
    if trimmed.is_empty() {
        return Ok(Vec::new());
    }
    let bytes = if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        client
            .get(trimmed)
            .send()
            .await
            .with_context(|| format!("failed to fetch donor catalog {trimmed}"))?
            .error_for_status()
            .with_context(|| format!("donor catalog returned HTTP error for {trimmed}"))?
            .bytes()
            .await?
            .to_vec()
    } else {
        let path = Path::new(trimmed);
        if !path.is_file() {
            return Ok(Vec::new());
        }
        fs::read(path)
            .await
            .with_context(|| format!("failed to read donor catalog {}", path.display()))?
    };
    parse_catalog_bytes(&bytes, trimmed, episode_number, studio)
}

/// Парсит байты `donor_catalog.json` и возвращает отсортированных кандидатов для `(episode_number, studio)`.
pub fn parse_catalog_bytes(
    bytes: &[u8],
    source_label: &str,
    episode_number: u32,
    studio: &str,
) -> Result<Vec<ResolvedCandidate>> {
    let doc: CatalogDocument = serde_json::from_slice(bytes)
        .with_context(|| format!("invalid donor catalog JSON in {source_label}"))?;
    let rules = match doc {
        CatalogDocument::Array(items) => items,
        CatalogDocument::Object { releases } => releases,
    };

    let mut ranked: Vec<(bool, ResolvedCandidate)> = Vec::new();
    for rule in rules {
        if !rule_matches_studio(&rule.studio, studio) {
            continue;
        }
        let Some(is_exact) = rule_matches_episode(&rule, episode_number) else {
            continue;
        };
        let resolved_studio = if rule.studio.trim() == "*" {
            studio.trim().to_owned()
        } else {
            rule.studio.trim().to_owned()
        };
        let torrent_file = rule
            .torrent_file
            .as_deref()
            .map(|raw| expand_template(raw, episode_number, &resolved_studio));

        for (priority, transport) in [
            (
                3u8,
                rule.http_url
                    .as_deref()
                    .map(|u| SourceTransport::Http {
                        url: expand_template(u, episode_number, &resolved_studio),
                        referer: rule.referer.clone(),
                    }),
            ),
            (
                2u8,
                rule.hls_url
                    .as_deref()
                    .map(|u| SourceTransport::Hls {
                        url: expand_template(u, episode_number, &resolved_studio),
                        referer: rule.referer.clone(),
                    }),
            ),
            (
                1u8,
                rule.torrent_url
                    .as_deref()
                    .map(|u| SourceTransport::Torrent {
                        url: expand_template(u, episode_number, &resolved_studio),
                        torrent_file: torrent_file.clone(),
                    }),
            ),
        ] {
            let Some(transport) = transport else {
                continue;
            };
            let _ = priority;
            ranked.push((
                is_exact,
                ResolvedCandidate {
                    provider: format!("catalog:{source_label}"),
                    studio: resolved_studio.clone(),
                    quality: rule.quality,
                    clean: rule.clean,
                    transport,
                },
            ));
        }
    }

    ranked.sort_by_key(|(exact, cand)| {
        std::cmp::Reverse((*exact, cand.clean, cand.quality, cand.transport_rank()))
    });
    Ok(ranked.into_iter().map(|(_, cand)| cand).collect())
}

fn rule_matches_studio(rule_studio: &str, requested: &str) -> bool {
    let trimmed = rule_studio.trim();
    trimmed == "*" || studio_matches(trimmed, requested)
}

/// Возвращает `Some(true)` для точного совпадения серии и `Some(false)` для диапазона/шаблона `*`.
fn rule_matches_episode(rule: &CatalogRule, episode_number: u32) -> Option<bool> {
    if let Some(exact) = rule.episode_number {
        if exact == 0 {
            return Some(false);
        }
        return (exact == episode_number).then_some(true);
    }
    if !rule.episodes.is_empty() {
        return rule.episodes.contains(&episode_number).then_some(true);
    }
    if let Some(range) = rule.episode_range.as_deref() {
        return pattern_matches_episode(range, episode_number).then_some(false);
    }
    if let Some(pattern) = rule.episode_pattern.as_deref() {
        return pattern_matches_episode(pattern, episode_number).then_some(false);
    }
    // Если ни одно поле серии не задано, правило работает как wildcard для шаблонов вида `{ep:03d}`.
    Some(false)
}

fn pattern_matches_episode(pattern: &str, episode_number: u32) -> bool {
    let trimmed = pattern.trim();
    if trimmed == "*" || trimmed.eq_ignore_ascii_case("all") {
        return true;
    }
    for part in trimmed.split([',', ';']) {
        let token = part.trim();
        if token.is_empty() {
            continue;
        }
        if let Some((start, end)) = token
            .split_once("..")
            .or_else(|| token.split_once('-'))
        {
            let Ok(lo) = start.trim().parse::<u32>() else {
                continue;
            };
            let hi = if end.trim().is_empty() || end.trim() == "*" {
                u32::MAX
            } else if let Ok(v) = end.trim().parse::<u32>() {
                v
            } else {
                continue;
            };
            if episode_number >= lo && episode_number <= hi {
                return true;
            }
        } else if let Ok(exact) = token.parse::<u32>()
            && exact == episode_number
        {
            return true;
        }
    }
    false
}

/// Подставляет `{ep}`, `{ep:03d}`, `{episode}`, `{episode:03d}`, `{studio}`, `{studio_slug}`.
pub fn expand_template(raw: &str, episode_number: u32, studio: &str) -> String {
    let mut out = String::with_capacity(raw.len() + 16);
    let mut rest = raw;
    while let Some(open) = rest.find('{') {
        out.push_str(&rest[..open]);
        let after_open = &rest[open + 1..];
        let Some(close) = after_open.find('}') else {
            out.push_str(&rest[open..]);
            return out;
        };
        let key = &after_open[..close];
        if let Some(replacement) = format_placeholder(key, episode_number, studio) {
            out.push_str(&replacement);
        } else {
            out.push('{');
            out.push_str(key);
            out.push('}');
        }
        rest = &after_open[close + 1..];
    }
    out.push_str(rest);
    out
}

fn format_placeholder(key: &str, episode_number: u32, studio: &str) -> Option<String> {
    match key {
        "ep" | "episode" => Some(episode_number.to_string()),
        "studio" => Some(studio.trim().to_owned()),
        "studio_slug" => Some(studio_slug(studio)),
        _ => {
            let spec = key
                .strip_prefix("ep:")
                .or_else(|| key.strip_prefix("episode:"))?;
            let width_str = spec.strip_suffix('d').unwrap_or(spec);
            let zero_pad = width_str.starts_with('0');
            let width: usize = width_str.parse().ok()?;
            if zero_pad {
                Some(format!("{episode_number:0width$}"))
            } else {
                Some(format!("{episode_number:width$}"))
            }
        }
    }
}
