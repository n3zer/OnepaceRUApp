use std::{
    collections::{BTreeMap, BTreeSet},
    io::ErrorKind,
    path::PathBuf,
    time::Duration,
};

use reqwest::{Client, StatusCode};
use serde::Deserialize;
use storage::{Episode, Repository, StorageError};
use thiserror::Error;

mod donor;
mod media_cache;
mod one_pace;
mod torrent;

pub use donor::{
    DonorCatalog, DonorDownloadOptions, DonorDownloader, DonorError, DonorProvider, DonorQuality,
    DonorRelease, DonorTransport,
};
pub use media_cache::{
    CacheLease, CleanupOutcome, MediaCacheError, MediaCacheManager, UploadConfirmation,
};
pub use one_pace::{OnePaceArchive, OnePaceProvider, OnePaceRelease, ProviderError};
pub use torrent::{DownloadError, DownloadProgress, TorrentDownloader};

const DEFAULT_CATALOG_URL: &str =
    "https://raw.githubusercontent.com/jasanpreetn9/onepace-metadata/main/data/arcs.json";
const ATTEMPTS: u32 = 3;
const RETRY_DELAY: Duration = Duration::from_millis(200);

fn metadata_client() -> Result<Client, reqwest::Error> {
    Client::builder()
        .connect_timeout(Duration::from_secs(3))
        .timeout(Duration::from_secs(10))
        .user_agent(concat!("onepace-sync/", env!("CARGO_PKG_VERSION")))
        .build()
}

/// An inclusive range of regular One Piece anime episode numbers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EpisodeRange {
    pub start: i64,
    pub end: i64,
}

#[derive(Debug, Error)]
pub enum RegistryError {
    #[error(transparent)]
    Storage(#[from] StorageError),
    #[error("episode catalog request failed: {0}")]
    Http(#[from] reqwest::Error),
    #[error("invalid remote episode catalog: {0}")]
    RemoteJson(serde_json::Error),
    #[error("could not read episode overrides at {}: {source}", path.display())]
    OverrideRead {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("invalid episode overrides at {}: {source}", path.display())]
    OverrideJson {
        path: PathBuf,
        source: serde_json::Error,
    },
    #[error("invalid original episode ranges for {episode_id}: {ranges:?}")]
    InvalidRanges { episode_id: String, ranges: String },
}

/// Resolves original episode ranges by One Pace metadata episode ID.
///
/// The optional `episodes_override.json` is a JSON object whose keys are
/// episode IDs and whose values are inclusive ranges, for example
/// `{"1122135437-002": "1-3, 19"}`. Overrides take precedence over the
/// SQLite cache and are read on each lookup.
pub struct EpisodeRegistry {
    repository: Repository,
    client: Client,
    catalog_url: String,
    override_path: PathBuf,
}

impl EpisodeRegistry {
    /// Uses the One Pace Metadata arc export and the working directory's override file.
    pub fn new(repository: Repository) -> Result<Self, RegistryError> {
        Self::with_source(repository, DEFAULT_CATALOG_URL, "episodes_override.json")
    }

    /// Uses a custom URL serving the same arc JSON format and a custom override path.
    pub fn with_source(
        repository: Repository,
        catalog_url: impl Into<String>,
        override_path: impl Into<PathBuf>,
    ) -> Result<Self, RegistryError> {
        Ok(Self {
            repository,
            client: metadata_client()?,
            catalog_url: catalog_url.into(),
            override_path: override_path.into(),
        })
    }

    /// Resolves an override or cached mapping, fetching upstream on a cache miss.
    pub async fn get(&self, episode_id: &str) -> Result<Option<Vec<EpisodeRange>>, RegistryError> {
        if let Some(ranges) = self.local_override(episode_id).await? {
            return Ok(Some(ranges));
        }
        if let Some(ranges) = self.cached(episode_id).await? {
            return Ok(Some(ranges));
        }
        self.refresh_remote(episode_id).await
    }

    /// Updates one episode from upstream and falls back to SQLite if upstream is unavailable.
    /// A local override takes precedence and is served without contacting upstream.
    pub async fn refresh(
        &self,
        episode_id: &str,
    ) -> Result<Option<Vec<EpisodeRange>>, RegistryError> {
        if let Some(ranges) = self.local_override(episode_id).await? {
            return Ok(Some(ranges));
        }
        self.refresh_remote(episode_id).await
    }

    async fn local_override(
        &self,
        episode_id: &str,
    ) -> Result<Option<Vec<EpisodeRange>>, RegistryError> {
        let json = match tokio::fs::read(&self.override_path).await {
            Ok(json) => json,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
            Err(source) => {
                return Err(RegistryError::OverrideRead {
                    path: self.override_path.clone(),
                    source,
                });
            }
        };
        let overrides: BTreeMap<String, String> =
            serde_json::from_slice(&json).map_err(|source| RegistryError::OverrideJson {
                path: self.override_path.clone(),
                source,
            })?;
        overrides
            .get(episode_id)
            .map(|label| {
                parse_numbers(label.split(','))
                    .map(compact_ranges)
                    .ok_or_else(|| invalid_ranges(episode_id, label))
            })
            .transpose()
    }

    async fn cached(&self, episode_id: &str) -> Result<Option<Vec<EpisodeRange>>, RegistryError> {
        Ok(self
            .repository
            .get_episode(episode_id)
            .await?
            .map(|episode| compact_ranges(episode.original_episode_numbers)))
    }

    async fn refresh_remote(
        &self,
        episode_id: &str,
    ) -> Result<Option<Vec<EpisodeRange>>, RegistryError> {
        match self.fetch_episode(episode_id).await {
            Ok(Some(episode)) => {
                self.repository.upsert_episode(&episode).await?;
                Ok(Some(compact_ranges(episode.original_episode_numbers)))
            }
            Ok(None) => self.cached(episode_id).await,
            Err(error) => {
                if let Some(ranges) = self.cached(episode_id).await? {
                    tracing::warn!(episode_id, %error, "Using cached episode mapping");
                    Ok(Some(ranges))
                } else {
                    Err(error)
                }
            }
        }
    }

    async fn fetch_episode(&self, episode_id: &str) -> Result<Option<Episode>, RegistryError> {
        for attempt in 1..ATTEMPTS {
            match self.request_episode(episode_id).await {
                Err(RegistryError::Http(error)) if retryable(&error) => {
                    tracing::debug!(episode_id, attempt, %error, "Retrying episode catalog request");
                    tokio::time::sleep(RETRY_DELAY * attempt).await;
                }
                result => return result,
            }
        }
        self.request_episode(episode_id).await
    }

    async fn request_episode(&self, episode_id: &str) -> Result<Option<Episode>, RegistryError> {
        let response = self
            .client
            .get(&self.catalog_url)
            .send()
            .await?
            .error_for_status()?
            .bytes()
            .await?;
        let arcs: Vec<RemoteArc> =
            serde_json::from_slice(&response).map_err(RegistryError::RemoteJson)?;
        let Some((arc, episode)) = arcs.into_iter().find_map(|arc| {
            let episode = arc
                .episodes
                .into_iter()
                .find(|entry| entry.id == episode_id)?;
            Some((arc.title, episode))
        }) else {
            return Ok(None);
        };

        // The feed labels named specials separately and annotates some numbered episodes.
        let label = &episode.original_episodes;
        let tokens = label.split(',').map(str::trim).filter_map(|token| {
            if token.is_empty() || token.starts_with("Episode of ") {
                return None;
            }
            let token = token.strip_prefix("Ep.").unwrap_or(token);
            Some(token.split_once('(').map_or(token, |(number, _)| number))
        });
        let original_episode_numbers =
            parse_numbers(tokens).ok_or_else(|| invalid_ranges(episode_id, label))?;
        Ok(Some(Episode {
            id: episode.id,
            arc,
            episode_number: episode.episode,
            title: episode.title,
            original_episode_numbers,
        }))
    }
}

#[derive(Deserialize)]
struct RemoteArc {
    title: String,
    episodes: Vec<RemoteEpisode>,
}

#[derive(Deserialize)]
struct RemoteEpisode {
    id: String,
    episode: i64,
    title: String,
    #[serde(rename = "episodes")]
    original_episodes: String,
}

fn retryable(error: &reqwest::Error) -> bool {
    error.is_timeout()
        || error.is_connect()
        || error.is_body()
        || error.status().is_some_and(|status| {
            status.is_server_error()
                || matches!(
                    status,
                    StatusCode::REQUEST_TIMEOUT | StatusCode::TOO_MANY_REQUESTS
                )
        })
}

fn invalid_ranges(episode_id: &str, label: &str) -> RegistryError {
    RegistryError::InvalidRanges {
        episode_id: episode_id.to_owned(),
        ranges: label.to_owned(),
    }
}

fn parse_numbers<'a>(tokens: impl IntoIterator<Item = &'a str>) -> Option<Vec<i64>> {
    let mut numbers = BTreeSet::new();
    for token in tokens {
        let (start, end) = token.split_once(['-', '–', '—']).unwrap_or((token, token));
        let start: i64 = start.trim().parse().ok()?;
        let end: i64 = end.trim().parse().ok()?;
        if start <= 0 || end < start || end - start >= 10_000 {
            return None;
        }
        numbers.extend(start..=end);
    }
    Some(numbers.into_iter().collect())
}

fn compact_ranges(numbers: Vec<i64>) -> Vec<EpisodeRange> {
    let mut ranges: Vec<EpisodeRange> = Vec::new();
    for number in numbers {
        match ranges.last_mut() {
            Some(range) if range.end.checked_add(1) == Some(number) => range.end = number,
            _ => ranges.push(EpisodeRange {
                start: number,
                end: number,
            }),
        }
    }
    ranges
}

#[cfg(test)]
mod tests;
