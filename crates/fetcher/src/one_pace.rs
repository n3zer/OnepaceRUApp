use std::{
    collections::BTreeMap,
    future::Future,
    sync::{Arc, OnceLock},
};

use reqwest::{Client, Url};
use serde::Deserialize;
use thiserror::Error;
use tokio::sync::Mutex;

const DEFAULT_ARCHIVE_URL: &str =
    "https://raw.githubusercontent.com/jasanpreetn9/onepace-metadata/main/data/episodes.json";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OnePaceRelease {
    pub episode_id: String,
    /// The media file's CRC32. It also identifies the episode within an arc batch.
    pub crc32: String,
    pub filename: Option<String>,
    pub resolution: Option<u16>,
    pub is_mkv: bool,
    /// True when the source advertises ASS. False also covers unknown subtitle codecs.
    pub has_ass_subtitles: bool,
    pub is_current: bool,
    pub magnet_uri: Option<Url>,
    pub torrent_url: Option<Url>,
}

#[derive(Debug, Error)]
pub enum ProviderError {
    #[error("One Pace archive request failed: {0}")]
    Http(#[from] reqwest::Error),
    #[error("invalid One Pace release archive: {0}")]
    InvalidArchive(#[from] serde_json::Error),
}

pub trait OnePaceProvider: Send + Sync {
    /// Returns distinct, downloadable releases for the metadata episode ID, preferred first.
    fn releases(
        &self,
        episode_id: &str,
    ) -> impl Future<Output = Result<Vec<OnePaceRelease>, ProviderError>> + Send;
}

/// Uses the One Pace Metadata episode archive, including historical releases and batch links.
pub struct OnePaceArchive {
    client: Client,
    archive_url: String,
}

impl OnePaceArchive {
    pub fn new() -> Result<Self, ProviderError> {
        Self::with_source(DEFAULT_ARCHIVE_URL)
    }

    pub fn with_source(archive_url: impl Into<String>) -> Result<Self, ProviderError> {
        Ok(Self {
            client: crate::metadata_client()?,
            archive_url: archive_url.into(),
        })
    }
}

impl OnePaceProvider for OnePaceArchive {
    async fn releases(&self, episode_id: &str) -> Result<Vec<OnePaceRelease>, ProviderError> {
        static CACHE: OnceLock<Mutex<BTreeMap<String, Arc<BTreeMap<String, Vec<OnePaceRelease>>>>>> =
            OnceLock::new();
        let cache = CACHE.get_or_init(|| Mutex::new(BTreeMap::new()));
        if let Some(index) = cache.lock().await.get(&self.archive_url).cloned() {
            return Ok(index.get(episode_id).cloned().unwrap_or_default());
        }

        let mut attempt = 0_u32;
        let body = loop {
            attempt += 1;
            let fetched = async {
                self.client
                    .get(&self.archive_url)
                    .send()
                    .await?
                    .error_for_status()?
                    .bytes()
                    .await
            }
            .await;
            match fetched {
                Ok(bytes) => break bytes,
                Err(error) if attempt < crate::ATTEMPTS && crate::retryable(&error) => {
                    tracing::debug!(attempt, %error, "Retrying One Pace episode archive request");
                    tokio::time::sleep(crate::RETRY_DELAY * attempt).await;
                }
                Err(error) => return Err(error.into()),
            }
        };

        let archive: BTreeMap<String, ArchiveEntry> = serde_json::from_slice(&body)?;
        let mut by_episode: BTreeMap<String, Vec<OnePaceRelease>> = BTreeMap::new();
        for (key, entry) in archive {
            let ep_id = entry.episode_id.clone();
            if let Some(release) = release_from_entry(key, entry) {
                by_episode.entry(ep_id).or_default().push(release);
            }
        }
        for releases in by_episode.values_mut() {
            *releases = rank_and_deduplicate(std::mem::take(releases));
        }
        let shared = Arc::new(by_episode);
        cache
            .lock()
            .await
            .insert(self.archive_url.clone(), Arc::clone(&shared));
        Ok(shared.get(episode_id).cloned().unwrap_or_default())
    }
}

#[derive(Deserialize)]
struct ArchiveEntry {
    episode_id: String,
    #[serde(default)]
    is_current: bool,
    file: ArchiveFile,
}

#[derive(Deserialize)]
struct ArchiveFile {
    crc32: Option<String>,
    name: Option<String>,
    resolution: Option<u16>,
    magnet_uri: Option<String>,
    torrent_url: Option<String>,
    url: Option<String>,
    #[serde(default)]
    subtitle_codecs: Vec<String>,
}

#[cfg(test)]
fn parse_archive(body: &[u8], episode_id: &str) -> Result<Vec<OnePaceRelease>, ProviderError> {
    let archive: BTreeMap<String, ArchiveEntry> = serde_json::from_slice(body)?;
    let releases = archive
        .into_iter()
        .filter(|(_, entry)| entry.episode_id == episode_id)
        .filter_map(|(key, entry)| release_from_entry(key, entry));
    Ok(rank_and_deduplicate(releases))
}

fn release_from_entry(key: String, entry: ArchiveEntry) -> Option<OnePaceRelease> {
    let file = entry.file;
    let crc32 = file.crc32.unwrap_or(key);
    if crc32.len() != 8 || !crc32.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let magnet_uri = file
        .magnet_uri
        .as_deref()
        .and_then(|uri| Url::parse(uri).ok())
        .filter(|uri| uri.scheme() == "magnet");
    let torrent_url = file
        .torrent_url
        .as_deref()
        .and_then(|uri| Url::parse(uri).ok())
        .filter(|uri| matches!(uri.scheme(), "http" | "https"))
        .or_else(|| nyaa_torrent_url(file.url.as_deref()?));
    if magnet_uri.is_none() && torrent_url.is_none() {
        return None;
    }

    let filename = file.name.or_else(|| {
        magnet_uri
            .as_ref()?
            .query_pairs()
            .find_map(|(key, value)| (key == "dn").then(|| value.into_owned()))
    });
    // A batch magnet's display name can describe the arc, rather than this file.
    let filename_labels = filename.as_deref().unwrap_or_default();
    let labels = filename_labels.split(|c: char| !c.is_ascii_alphanumeric());
    let resolution = file.resolution.or_else(|| {
        labels
            .clone()
            .find_map(|label| match label.to_ascii_lowercase().as_str() {
                "2160p" | "4k" => Some(2160),
                "1440p" => Some(1440),
                "1080p" => Some(1080),
                "720p" => Some(720),
                "576p" => Some(576),
                "480p" => Some(480),
                _ => None,
            })
    });
    let is_mkv = labels
        .clone()
        .any(|label| label.eq_ignore_ascii_case("mkv"));
    let has_ass_subtitles = labels
        .into_iter()
        .any(|label| label.eq_ignore_ascii_case("ass"))
        || file.subtitle_codecs.iter().any(|codec| {
            codec.eq_ignore_ascii_case("ass") || codec.eq_ignore_ascii_case("S_TEXT/ASS")
        });
    Some(OnePaceRelease {
        episode_id: entry.episode_id,
        crc32: crc32.to_ascii_uppercase(),
        filename,
        resolution,
        is_mkv,
        has_ass_subtitles,
        is_current: entry.is_current,
        magnet_uri,
        torrent_url,
    })
}

fn nyaa_torrent_url(uri: &str) -> Option<Url> {
    let uri = Url::parse(uri).ok()?;
    if uri.host_str()? != "nyaa.si" || !matches!(uri.scheme(), "http" | "https") {
        return None;
    }
    let id = uri.path().strip_prefix("/view/")?;
    if id.is_empty() || !id.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    Url::parse(&format!("https://nyaa.si/download/{id}.torrent")).ok()
}

fn quality(release: &OnePaceRelease) -> (bool, bool, bool, u16, bool) {
    (
        release.resolution == Some(1080),
        release.is_mkv,
        release.has_ass_subtitles,
        release.resolution.unwrap_or_default(),
        release.is_current,
    )
}

fn rank_and_deduplicate(releases: impl IntoIterator<Item = OnePaceRelease>) -> Vec<OnePaceRelease> {
    let mut unique = BTreeMap::<_, OnePaceRelease>::new();
    for mut release in releases {
        let key = (
            release.episode_id.clone(),
            release.crc32.to_ascii_uppercase(),
        );
        release.crc32.clone_from(&key.1);
        match unique.entry(key) {
            std::collections::btree_map::Entry::Vacant(entry) => {
                entry.insert(release);
            }
            std::collections::btree_map::Entry::Occupied(mut entry) => {
                let kept = entry.get_mut();
                if quality(&release) > quality(kept) {
                    std::mem::swap(kept, &mut release);
                }
                kept.has_ass_subtitles |= release.has_ass_subtitles;
                kept.is_current |= release.is_current;
                kept.magnet_uri = kept.magnet_uri.take().or(release.magnet_uri);
                kept.torrent_url = kept.torrent_url.take().or(release.torrent_url);
            }
        }
    }
    let mut releases: Vec<_> = unique.into_values().collect();
    releases.sort_by_key(|release| std::cmp::Reverse(quality(release)));
    releases
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn deduplicates_by_crc_and_keeps_distinct_files_in_a_batch() {
        let archive = json!({
            "1234abcd": {"episode_id": "arc-001", "file": {
                "magnet_uri": "magnet:?xt=urn:btih:0123456789012345678901234567890123456789&dn=Episode+%5B1080p%5D.mkv"
            }},
            "1234ABCD": {"episode_id": "arc-001", "is_current": true, "file": {
                "url": "https://nyaa.si/view/10", "subtitle_codecs": ["S_TEXT/ASS"]
            }},
            "12345678": {"episode_id": "arc-001", "file": {
                "url": "https://nyaa.si/view/10"
            }},
            "AAAAAAAA": {"episode_id": "arc-002", "file": {
                "url": "https://nyaa.si/view/10"
            }},
        });
        let releases = parse_archive(archive.to_string().as_bytes(), "arc-001").unwrap();
        assert_eq!(releases.len(), 2);
        let preferred = &releases[0];
        assert_eq!(preferred.crc32, "1234ABCD");
        assert_eq!(preferred.resolution, Some(1080));
        assert!(preferred.is_mkv && preferred.has_ass_subtitles && preferred.is_current);
        assert!(preferred.magnet_uri.is_some());
        assert_eq!(preferred.torrent_url, releases[1].torrent_url);
        assert_eq!(
            preferred.torrent_url.as_ref().unwrap().as_str(),
            "https://nyaa.si/download/10.torrent"
        );
    }

    #[test]
    fn prefers_1080p_mkv_with_ass_and_tertiary_current_release() {
        let archive = json!({
            "00000001": {"episode_id": "arc-001", "file": {
                "name":"Episode [720p] [ASS].mkv", "url":"https://nyaa.si/view/1"
            }},
            "00000002": {"episode_id": "arc-001", "file": {
                "name":"Episode [1080p] [ASS].mp4", "url":"https://nyaa.si/view/2"
            }},
            "00000003": {"episode_id": "arc-001", "is_current":true, "file": {
                "name":"Episode [1080p].mkv", "url":"https://nyaa.si/view/3"
            }},
            "00000004": {"episode_id": "arc-001", "file": {
                "name":"Episode [1080P] [ASS].MKV", "url":"https://nyaa.si/view/4"
            }},
            "00000005": {"episode_id": "arc-001", "is_current":true, "file": {
                "name":"Episode [1080p].mkv", "subtitle_codecs":["ass"], "url":"https://nyaa.si/view/5"
            }},
            "00000006": {"episode_id": "arc-001", "file": {
                "name":"Unavailable [1080p] [ASS].mkv"
            }},
        });
        let releases = parse_archive(archive.to_string().as_bytes(), "arc-001").unwrap();
        let checksums: Vec<_> = releases
            .iter()
            .map(|release| release.crc32.as_str())
            .collect();
        assert_eq!(
            checksums,
            ["00000005", "00000004", "00000003", "00000002", "00000001"]
        );
    }
}
