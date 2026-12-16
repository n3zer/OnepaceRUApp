use std::{
    collections::{BTreeMap, BTreeSet},
    io::ErrorKind,
    path::PathBuf,
    time::Duration,
};

use core_types::EpisodeCatalogEntry;
use reqwest::{Client, StatusCode};
use serde::Deserialize;
use storage::{Episode, Repository, StorageError};
use thiserror::Error;

mod donor;
mod media_cache;
mod one_pace;
mod studio;
mod torrent;

pub use donor::{
    DonorCatalog, DonorDownloadOptions, DonorDownloader, DonorError, DonorProvider, DonorQuality,
    DonorRelease, DonorTransport,
};
pub use media_cache::{
    CacheLease, CleanupOutcome, MediaCacheError, MediaCacheManager, UploadConfirmation,
};
pub use one_pace::{OnePaceArchive, OnePaceProvider, OnePaceRelease, ProviderError};
pub use studio::{DEFAULT_DUB_STUDIOS, DubStudio, torznab_search_queries, torznab_title_matches};
pub use torrent::{DownloadError, DownloadProgress, TorrentDownloader};

const DEFAULT_CATALOG_URL: &str =
    "https://raw.githubusercontent.com/jasanpreetn9/onepace-metadata/main/data/arcs.json";
const ATTEMPTS: u32 = 3;
const RETRY_DELAY: Duration = Duration::from_millis(200);

fn metadata_client() -> Result<Client, reqwest::Error> {
    Client::builder()
        .connect_timeout(Duration::from_secs(5))
        .timeout(Duration::from_secs(30))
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

    /// Fetches all One Pace arcs and episodes and upserts them into SQLite.
    /// Falls back to `episodes_override.json` when upstream cannot be reached.
    pub async fn sync_catalog(&self) -> Result<usize, RegistryError> {
        let overrides = self.read_overrides().await?;
        match self.fetch_arcs().await {
            Ok(arcs) => {
                let mut seen = BTreeSet::new();
                let mut count = 0_usize;
                for (index, arc) in arcs.into_iter().enumerate() {
                    let arc_order = arc.story_order(index);
                    for remote in arc.episodes {
                        seen.insert(remote.id.clone());
                        // The catalog schema requires positive episode numbers. A
                        // prologue numbered zero must not interrupt the bulk import.
                        if remote.episode <= 0 {
                            tracing::debug!(episode_id = %remote.id, "Skipping unnumbered catalog special");
                            continue;
                        }
                        let original_episode_numbers = match parse_original_episodes(
                            &remote.id,
                            &remote.original_episodes,
                        ) {
                            Ok(numbers) => numbers,
                            Err(_) => overrides
                                .as_ref()
                                .and_then(|map| map.get(&remote.id).cloned())
                                .unwrap_or_else(|| {
                                    tracing::warn!(
                                        episode_id = %remote.id,
                                        ranges = %remote.original_episodes,
                                        "Storing empty original episode list for unparseable entry"
                                    );
                                    Vec::new()
                                }),
                        };
                        self.repository
                            .upsert_catalog_episode(&remote.into_catalog_entry(
                                arc.title.clone(),
                                arc_order,
                                original_episode_numbers,
                            ))
                            .await?;
                        count += 1;
                    }
                }
                if let Some(overrides) = overrides {
                    for (index, (id, numbers)) in overrides.into_iter().enumerate() {
                        if !seen.contains(&id) && self.repository.get_episode(&id).await?.is_none()
                        {
                            self.upsert_override_entry(index, id, numbers).await?;
                            count += 1;
                        }
                    }
                }
                Ok(count)
            }
            Err(error) => {
                if let Some(overrides) = overrides
                    && !overrides.is_empty()
                {
                    tracing::warn!(
                        %error,
                        "Catalog upstream unavailable; populating catalog from local overrides"
                    );
                    let count = overrides.len();
                    for (index, (id, numbers)) in overrides.into_iter().enumerate() {
                        self.upsert_override_entry(index, id, numbers).await?;
                    }
                    return Ok(count);
                }
                Err(error)
            }
        }
    }

    async fn upsert_override_entry(
        &self,
        index: usize,
        id: String,
        original_episode_numbers: Vec<i64>,
    ) -> Result<(), RegistryError> {
        if let Some(mut existing) = self.repository.get_episode(&id).await? {
            existing.original_episode_numbers = original_episode_numbers;
            self.repository.upsert_episode(&existing).await?;
            return Ok(());
        }
        let episode_number = id
            .rsplit_once('-')
            .and_then(|(_, suffix)| suffix.parse::<i64>().ok())
            .filter(|&number| number > 0)
            .unwrap_or((index + 1) as i64);
        let mut episode = Episode {
            title: format!("Episode {id}"),
            id,
            arc: "Local Override".into(),
            episode_number,
            original_episode_numbers,
        };
        loop {
            match self.repository.upsert_episode(&episode).await {
                Ok(()) => return Ok(()),
                Err(StorageError::Database(error))
                    if error
                        .as_database_error()
                        .is_some_and(|error| error.is_unique_violation()) =>
                {
                    // IDs from different arcs can share an episode suffix. The
                    // synthetic Local Override arc still needs distinct slots.
                    episode.episode_number = episode
                        .episode_number
                        .checked_add(1)
                        .ok_or(StorageError::Database(error))?;
                }
                Err(error) => return Err(error.into()),
            }
        }
    }

    async fn read_overrides(&self) -> Result<Option<BTreeMap<String, Vec<i64>>>, RegistryError> {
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
        let raw: BTreeMap<String, String> =
            serde_json::from_slice(&json).map_err(|source| RegistryError::OverrideJson {
                path: self.override_path.clone(),
                source,
            })?;
        let mut parsed = BTreeMap::new();
        for (episode_id, label) in raw {
            let numbers = parse_numbers(label.split(','))
                .ok_or_else(|| invalid_ranges(&episode_id, &label))?;
            parsed.insert(episode_id, numbers);
        }
        Ok(Some(parsed))
    }

    async fn local_override(
        &self,
        episode_id: &str,
    ) -> Result<Option<Vec<EpisodeRange>>, RegistryError> {
        Ok(self
            .read_overrides()
            .await?
            .and_then(|mut map| map.remove(episode_id))
            .map(compact_ranges))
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
                self.repository.upsert_catalog_episode(&episode).await?;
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

    async fn fetch_arcs(&self) -> Result<Vec<RemoteArc>, RegistryError> {
        for attempt in 1..ATTEMPTS {
            match self.request_arcs().await {
                Err(RegistryError::Http(error)) if retryable(&error) => {
                    tracing::debug!(attempt, %error, "Retrying episode catalog request");
                    tokio::time::sleep(RETRY_DELAY * attempt).await;
                }
                result => return result,
            }
        }
        self.request_arcs().await
    }

    async fn request_arcs(&self) -> Result<Vec<RemoteArc>, RegistryError> {
        let response = self
            .client
            .get(&self.catalog_url)
            .send()
            .await?
            .error_for_status()?
            .bytes()
            .await?;
        serde_json::from_slice(&response).map_err(RegistryError::RemoteJson)
    }

    async fn fetch_episode(
        &self,
        episode_id: &str,
    ) -> Result<Option<EpisodeCatalogEntry>, RegistryError> {
        let arcs = self.fetch_arcs().await?;
        let Some((arc, arc_order, episode)) =
            arcs.into_iter().enumerate().find_map(|(index, arc)| {
                let arc_order = arc.story_order(index);
                let episode = arc
                    .episodes
                    .into_iter()
                    .find(|entry| entry.id == episode_id)?;
                Some((arc.title, arc_order, episode))
            })
        else {
            return Ok(None);
        };
        let original_episode_numbers =
            parse_original_episodes(episode_id, &episode.original_episodes)?;
        Ok(Some(episode.into_catalog_entry(
            arc,
            arc_order,
            original_episode_numbers,
        )))
    }
}

fn parse_original_episodes(episode_id: &str, label: &str) -> Result<Vec<i64>, RegistryError> {
    // The feed labels named specials separately and annotates some numbered episodes.
    let tokens = label.split(',').map(str::trim).filter_map(|token| {
        if token.is_empty() || token.starts_with("Episode of ") {
            return None;
        }
        let token = token.strip_prefix("Ep.").unwrap_or(token);
        Some(token.split_once('(').map_or(token, |(number, _)| number))
    });
    parse_numbers(tokens).ok_or_else(|| invalid_ranges(episode_id, label))
}

#[derive(Deserialize)]
struct RemoteArc {
    #[serde(rename = "arc", default)]
    order: Option<i32>,
    title: String,
    episodes: Vec<RemoteEpisode>,
}

impl RemoteArc {
    fn story_order(&self, index: usize) -> i32 {
        self.order
            .unwrap_or_else(|| i32::try_from(index + 1).unwrap_or(i32::MAX))
    }
}

#[derive(Deserialize)]
struct RemoteEpisode {
    id: String,
    episode: i32,
    title: String,
    #[serde(rename = "episodes")]
    original_episodes: String,
}

impl RemoteEpisode {
    fn into_catalog_entry(
        self,
        arc: String,
        arc_order: i32,
        original_episode_numbers: Vec<i64>,
    ) -> EpisodeCatalogEntry {
        EpisodeCatalogEntry {
            id: self.id,
            arc,
            arc_order,
            episode_number: self.episode,
            title: self.title,
            earliest_original_episode_number: original_episode_numbers.iter().copied().min(),
            original_episode_numbers,
            is_watched: false,
            watched_at: None,
        }
    }
}

pub(crate) fn retryable(error: &reqwest::Error) -> bool {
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
