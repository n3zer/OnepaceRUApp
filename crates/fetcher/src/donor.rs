use std::{
    future::Future,
    io,
    path::{Path, PathBuf},
    process::{ExitStatus, Stdio},
    time::Duration,
};

use serde::{Deserialize, Serialize};
use thiserror::Error;
use tokio::{
    fs,
    io::{AsyncBufReadExt, AsyncReadExt, BufReader},
    process::{Child, Command},
    time::{self, Instant},
};
use url::Url;

use crate::{
    DownloadError, DownloadProgress, TorrentDownloader,
    torrent::{TorrentRequest, TorrentSelection, commit_part, prepare_destination},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum DonorQuality {
    #[serde(rename = "other")]
    Other,
    #[serde(rename = "WEB-DL", alias = "web_dl")]
    WebDl,
    #[serde(rename = "BDRip", alias = "bd_rip")]
    BdRip,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DonorRelease {
    pub episode_number: u32,
    pub studio: String,
    pub quality: DonorQuality,
    /// The source marks this release as clean.
    #[serde(default)]
    pub clean: bool,
    /// A magnet URI or HTTP(S) .torrent URL.
    pub torrent_url: Option<Url>,
    /// Exact torrent-relative path for a multi-episode batch, using forward slashes.
    pub torrent_file: Option<String>,
    pub http_url: Option<Url>,
    pub hls_url: Option<Url>,
}

pub trait DonorProvider: Send + Sync {
    /// Finds candidates for a numbered episode, optionally restricting results to one studio.
    fn releases(
        &self,
        episode_number: u32,
        studio: Option<&str>,
    ) -> impl Future<Output = Result<Vec<DonorRelease>, DonorError>> + Send;
}

/// Reads an operator-configured HTTP(S) JSON catalog containing an array of donor releases.
/// Studio filters accept supported release tags and case-insensitive custom studio names.
///
/// A catalog entry needs an episode number, studio, quality, and at least one source.
/// # Example entry
///
/// ```json
/// {
///   "episode_number": 42,
///   "studio": "AniLibria",
///   "quality": "WEB-DL",
///   "clean": true,
///   "torrent_url": "https://example.invalid/episode-42.torrent",
///   "hls_url": "https://example.invalid/episode-42.m3u8"
/// }
/// ```
pub struct DonorCatalog {
    client: reqwest::Client,
    url: Url,
}

impl DonorCatalog {
    pub fn new(url: Url) -> Result<Self, DonorError> {
        http_source(&url)?;
        Ok(Self {
            client: crate::metadata_client()?,
            url,
        })
    }
}

impl DonorProvider for DonorCatalog {
    async fn releases(
        &self,
        episode_number: u32,
        studio: Option<&str>,
    ) -> Result<Vec<DonorRelease>, DonorError> {
        let body = self
            .client
            .get(self.url.clone())
            .send()
            .await?
            .error_for_status()?
            .bytes()
            .await?;
        let catalog = serde_json::from_slice(&body)?;
        Ok(rank_releases(catalog, episode_number, studio))
    }
}

fn rank_releases(
    mut releases: Vec<DonorRelease>,
    episode_number: u32,
    studio: Option<&str>,
) -> Vec<DonorRelease> {
    releases.retain(|release| {
        release.episode_number == episode_number
            && studio.is_none_or(|name| crate::studio::studio_matches(&release.studio, name))
            && (release.torrent_url.is_some()
                || release.http_url.is_some()
                || release.hls_url.is_some())
    });
    releases.sort_by_key(|release| std::cmp::Reverse((release.clean, release.quality)));
    releases
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DonorTransport {
    Torrent,
    Http,
    Hls,
}

#[derive(Debug, Error)]
pub enum DonorError {
    #[error("donor catalog request failed: {0}")]
    CatalogHttp(#[from] reqwest::Error),
    #[error("invalid donor catalog: {0}")]
    CatalogJson(#[from] serde_json::Error),
    #[error("release has no downloadable source")]
    NoSource,
    #[error("unsupported source URL scheme: {0}")]
    InvalidScheme(String),
    #[error(transparent)]
    Torrent(DownloadError),
    #[error("FFmpeg produced no output progress for {0:?}")]
    RemuxStalled(Duration),
    #[error("FFmpeg failed ({status}): {diagnostics}")]
    RemuxFailed {
        status: ExitStatus,
        diagnostics: String,
    },
    #[error("FFmpeg produced no donor media")]
    EmptyRemux,
    #[error("torrent failed ({torrent}); stream fallback failed ({stream})")]
    Fallback {
        torrent: DownloadError,
        #[source]
        stream: Box<DonorError>,
    },
    #[error(transparent)]
    Io(#[from] io::Error),
}

impl From<DownloadError> for DonorError {
    fn from(error: DownloadError) -> Self {
        match error {
            DownloadError::Io(error) => Self::Io(error),
            other => Self::Torrent(other),
        }
    }
}

#[derive(Debug, Clone)]
pub struct DonorDownloadOptions {
    pub stall_timeout_secs: u64,
    /// Zero disables the low-speed check. The zero-peer and no-progress checks still apply.
    pub min_torrent_bytes_per_sec: u64,
    pub remux_stall_timeout_secs: u64,
    pub ffmpeg: PathBuf,
}

impl Default for DonorDownloadOptions {
    fn default() -> Self {
        Self {
            stall_timeout_secs: 30,
            min_torrent_bytes_per_sec: 32 * 1024,
            remux_stall_timeout_secs: 60,
            ffmpeg: PathBuf::from("ffmpeg"),
        }
    }
}

pub struct DonorDownloader {
    torrent: TorrentDownloader,
    options: DonorDownloadOptions,
}

impl DonorDownloader {
    pub fn new(options: DonorDownloadOptions) -> Self {
        let torrent = TorrentDownloader::new(Duration::from_secs(options.stall_timeout_secs))
            .with_min_speed(options.min_torrent_bytes_per_sec);
        Self { torrent, options }
    }

    /// Tries the torrent first, then direct HTTP and HLS when available.
    /// HTTP/HLS output is stream-copied to a local Matroska file.
    pub async fn download(
        &self,
        release: &DonorRelease,
        destination: &Path,
        torrent_progress: impl FnMut(DownloadProgress) + Send,
    ) -> Result<DonorTransport, DonorError> {
        let mut torrent_failure = None;
        if let Some(url) = release.torrent_url.as_ref() {
            if !matches!(url.scheme(), "magnet" | "http" | "https") {
                return Err(DonorError::InvalidScheme(url.scheme().to_owned()));
            }
            let request = TorrentRequest {
                sources: vec![url],
                selection: TorrentSelection::DonorFile(release.torrent_file.as_deref()),
            };
            match self
                .torrent
                .download_media(&request, destination, torrent_progress)
                .await
            {
                Ok(()) => return Ok(DonorTransport::Torrent),
                Err(DownloadError::Io(error)) if error.kind() == io::ErrorKind::AlreadyExists => {
                    return Err(error.into());
                }
                Err(error) if release.http_url.is_none() && release.hls_url.is_none() => {
                    return Err(error.into());
                }
                Err(error) => {
                    tracing::warn!(episode = release.episode_number, studio = %release.studio,
                        reason = %error, "Switching donor download to a streaming source");
                    torrent_failure = Some(error);
                }
            }
        }
        let mut stream_failure = DonorError::NoSource;
        for (transport, url) in [
            (DonorTransport::Http, release.http_url.as_ref()),
            (DonorTransport::Hls, release.hls_url.as_ref()),
        ] {
            if let Some(url) = url {
                match self.remux(url, destination).await {
                    Ok(()) => return Ok(transport),
                    Err(DonorError::Io(error)) if error.kind() == io::ErrorKind::AlreadyExists => {
                        return Err(error.into());
                    }
                    Err(error) => stream_failure = error,
                }
            }
        }
        match torrent_failure {
            Some(torrent) => Err(DonorError::Fallback {
                torrent,
                stream: Box::new(stream_failure),
            }),
            None => Err(stream_failure),
        }
    }

    async fn remux(&self, source: &Url, destination: &Path) -> Result<(), DonorError> {
        http_source(source)?;
        let parent = prepare_destination(destination).await?;
        let stage = tempfile::Builder::new()
            .prefix(".donor-")
            .suffix(".part")
            .tempdir_in(parent)?;
        let part = stage.path().join("donor.part");
        let error_log = stage.path().join("ffmpeg.stderr");
        let stderr = std::fs::File::create(&error_log)?;
        let timeout = Duration::from_secs(self.options.remux_stall_timeout_secs);
        // The subprocess enforces a network backstop while the progress watchdog owns the deadline.
        let rw_timeout = timeout
            .saturating_mul(2)
            .as_micros()
            .min(i64::MAX as u128)
            .to_string();
        let mut cmd = Command::new(&self.options.ffmpeg);
        #[cfg(windows)]
        cmd.creation_flags(0x0800_0000);
        let mut child = cmd
            .args([
                "-hide_banner",
                "-nostdin",
                "-loglevel",
                "error",
                "-nostats",
                "-xerror",
                "-progress",
                "pipe:1",
                "-protocol_whitelist",
                "http,https,tcp,tls,crypto",
                "-rw_timeout",
                &rw_timeout,
                "-i",
                source.as_str(),
                "-map",
                "0:v:0?",
                "-map",
                "0:a",
                "-c",
                "copy",
                "-f",
                "matroska",
                "-n",
            ])
            .arg(&part)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::from(stderr))
            .kill_on_drop(true)
            .spawn()?;

        let status = match wait_for_remux(&mut child, timeout).await {
            Ok(status) => status,
            Err(error) => {
                let _ = child.kill().await;
                return Err(error);
            }
        };
        if !status.success() {
            let mut bytes = Vec::new();
            fs::File::open(error_log)
                .await?
                .take(4096)
                .read_to_end(&mut bytes)
                .await?;
            return Err(DonorError::RemuxFailed {
                status,
                diagnostics: String::from_utf8_lossy(&bytes).trim().to_owned(),
            });
        }
        let file = fs::OpenOptions::new().write(true).open(&part).await?;
        if file.metadata().await?.len() == 0 {
            return Err(DonorError::EmptyRemux);
        }
        file.sync_all().await?;
        drop(file);
        commit_part(&part, destination)?;
        Ok(())
    }
}

fn http_source(url: &Url) -> Result<(), DonorError> {
    if matches!(url.scheme(), "http" | "https") {
        Ok(())
    } else {
        Err(DonorError::InvalidScheme(url.scheme().to_owned()))
    }
}

async fn wait_for_remux(child: &mut Child, timeout: Duration) -> Result<ExitStatus, DonorError> {
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| io::Error::other("missing FFmpeg progress pipe"))?;
    let mut lines = BufReader::new(stdout).lines();
    let mut deadline = Instant::now() + timeout;
    let mut media_time = 0;
    let mut output_bytes = 0;
    while let Some(line) = time::timeout_at(deadline, lines.next_line())
        .await
        .map_err(|_| DonorError::RemuxStalled(timeout))??
    {
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let Ok(value) = value.parse::<u64>() else {
            continue;
        };
        let maximum = match key {
            "out_time_us" => &mut media_time,
            "total_size" => &mut output_bytes,
            _ => continue,
        };
        if value > *maximum {
            *maximum = value;
            deadline = Instant::now() + timeout;
        }
    }
    Ok(time::timeout_at(deadline, child.wait())
        .await
        .map_err(|_| DonorError::RemuxStalled(timeout))??)
}

#[cfg(test)]
#[path = "donor_tests.rs"]
mod tests;
