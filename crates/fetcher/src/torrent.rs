use std::{
    ffi::OsStr,
    io,
    path::{Component, Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use anyhow::anyhow;
use librqbit::{
    AddTorrent, AddTorrentOptions, AddTorrentResponse, ListOnlyResponse, ManagedTorrent, Session,
    SessionOptions,
};
use thiserror::Error;
use tokio::{fs, io::AsyncReadExt, time};
use tokio_util::sync::CancellationToken;
use url::Url;

use crate::OnePaceRelease;

const POLL_INTERVAL: Duration = Duration::from_millis(500);
const TORRENT_FOLDER: &str = "torrent";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DownloadProgress {
    pub downloaded_bytes: u64,
    /// Unknown until torrent metadata is available.
    pub total_bytes: Option<u64>,
}

#[derive(Debug, Error)]
pub enum DownloadError {
    #[error("release has no torrent source")]
    NoSource,
    #[error("no releases are available for this episode")]
    NoReleases,
    #[error("destination has no file name: {}", .0.display())]
    InvalidDestination(PathBuf),
    #[error("torrent contains an unsafe path: {}", .0.display())]
    UnsafePath(PathBuf),
    #[error("could not identify a unique media file in the torrent for {0}")]
    MissingVideo(String),
    #[error("torrent made no progress for {0:?}")]
    Stalled(Duration),
    #[error("torrent swarm stalled for {timeout:?} ({peers} live peers, {bytes_per_sec} bytes/s)")]
    PoorSwarm {
        timeout: Duration,
        peers: u32,
        bytes_per_sec: u64,
    },
    #[error("CRC32 mismatch: expected {expected}, got {actual}")]
    ChecksumMismatch { expected: String, actual: String },
    #[error("torrent backend failed: {0:#}")]
    Torrent(#[from] anyhow::Error),
    #[error(transparent)]
    Io(#[from] io::Error),
}

pub struct TorrentDownloader {
    watchdog_timeout: Duration,
    min_speed_bytes_per_sec: Option<u64>,
    enable_dht: bool,
}

pub(super) struct TorrentRequest<'a> {
    pub sources: Vec<&'a Url>,
    pub selection: TorrentSelection<'a>,
}

pub(super) enum TorrentSelection<'a> {
    OnePaceCrc(&'a str),
    DonorFile(Option<&'a str>),
}

impl<'a> From<&'a OnePaceRelease> for TorrentRequest<'a> {
    fn from(release: &'a OnePaceRelease) -> Self {
        Self {
            sources: release
                .torrent_url
                .iter()
                .chain(release.magnet_uri.iter())
                .collect(),
            selection: TorrentSelection::OnePaceCrc(&release.crc32),
        }
    }
}

impl Default for TorrentDownloader {
    fn default() -> Self {
        Self::new(Duration::from_secs(120))
    }
}

impl TorrentDownloader {
    /// Applies the timeout to metadata acquisition and to periods without verified progress.
    pub fn new(watchdog_timeout: Duration) -> Self {
        Self {
            watchdog_timeout,
            min_speed_bytes_per_sec: None,
            enable_dht: true,
        }
    }

    pub(super) fn with_min_speed(mut self, bytes_per_sec: u64) -> Self {
        self.min_speed_bytes_per_sec = Some(bytes_per_sec);
        self
    }

    #[cfg(test)]
    pub(super) fn disable_dht(&mut self) {
        self.enable_dht = false;
    }

    /// Downloads from a provider's ranked results, trying another release on a transfer failure.
    /// When multiple 1080p MKVs compete, their verified files are checked for embedded ASS.
    /// Only the selected output is published. Inspecting candidates can require extra transfers.
    pub async fn download_preferred(
        &self,
        releases: &[OnePaceRelease],
        destination: &Path,
        mut report: impl FnMut(&OnePaceRelease, DownloadProgress) + Send,
    ) -> Result<(), DownloadError> {
        let parent = prepare_destination(destination).await?;
        let preferred_count = releases
            .iter()
            .take_while(|release| release.resolution == Some(1080) && release.is_mkv)
            .count();
        let mut last_error = DownloadError::NoReleases;
        if preferred_count > 1 {
            let stage = tempfile::Builder::new()
                .prefix(".onepace-selection-")
                .suffix(".part")
                .tempdir_in(parent)?;
            let mut fallback = None;
            for (index, release) in releases[..preferred_count].iter().enumerate() {
                let candidate = stage.path().join(format!("candidate-{index}.part"));
                match self
                    .download(release, &candidate, |progress| report(release, progress))
                    .await
                {
                    Ok(()) if contains_ass(candidate.clone()).await => {
                        return commit_part(&candidate, destination);
                    }
                    Ok(()) if fallback.is_none() => fallback = Some(candidate),
                    Ok(()) => fs::remove_file(candidate).await?,
                    Err(error) => last_error = error,
                }
            }
            if let Some(candidate) = fallback {
                return commit_part(&candidate, destination);
            }
        }
        let remaining = if preferred_count > 1 {
            &releases[preferred_count..]
        } else {
            releases
        };
        for release in remaining {
            match self
                .download(release, destination, |progress| report(release, progress))
                .await
            {
                Ok(()) => return Ok(()),
                Err(DownloadError::Io(error)) if error.kind() == io::ErrorKind::AlreadyExists => {
                    return Err(error.into());
                }
                Err(error) => last_error = error,
            }
        }
        Err(last_error)
    }

    /// Downloads the selected video, verifies its CRC32, and atomically publishes it.
    /// An existing destination is preserved, including when two downloads race.
    pub async fn download(
        &self,
        release: &OnePaceRelease,
        destination: &Path,
        report: impl FnMut(DownloadProgress) + Send,
    ) -> Result<(), DownloadError> {
        self.download_media(&release.into(), destination, report)
            .await
    }

    pub(super) async fn download_media(
        &self,
        request: &TorrentRequest<'_>,
        destination: &Path,
        mut report: impl FnMut(DownloadProgress) + Send,
    ) -> Result<(), DownloadError> {
        let parent = prepare_destination(destination).await?;
        let stage = tempfile::Builder::new()
            .prefix(".onepace-")
            .suffix(".part")
            .tempdir_in(parent)?;
        let cancel = CancellationToken::new();
        let _cancel_on_drop = cancel.clone().drop_guard();
        let mut options = SessionOptions {
            cancellation_token: Some(cancel),
            disable_local_service_discovery: true,
            ..Default::default()
        };
        if !self.enable_dht {
            options.dht = None;
        } else if let Some(dht) = &mut options.dht {
            dht.persistence = None;
        }

        report(DownloadProgress {
            downloaded_bytes: 0,
            total_bytes: None,
        });
        let session = time::timeout(
            self.watchdog_timeout,
            Session::new_with_opts(stage.path().to_owned(), options),
        )
        .await
        .map_err(|_| DownloadError::Stalled(self.watchdog_timeout))??;
        let result = self.transfer(&session, request, &mut report).await;
        session.stop().await;
        drop(session);
        let (video, size) = result?;
        let checksum = match request.selection {
            TorrentSelection::OnePaceCrc(crc32) => Some(crc32),
            TorrentSelection::DonorFile(_) => None,
        };
        publish(
            &video,
            &stage.path().join("video.part"),
            destination,
            checksum,
        )
        .await?;
        report(DownloadProgress {
            downloaded_bytes: size,
            total_bytes: Some(size),
        });
        Ok(())
    }

    async fn transfer(
        &self,
        session: &Arc<Session>,
        request: &TorrentRequest<'_>,
        report: &mut (impl FnMut(DownloadProgress) + Send),
    ) -> Result<(PathBuf, u64), DownloadError> {
        let listing = self.list_files(session, &request.sources).await?;
        let (index, path, size) = select_media(&listing, &request.selection)?;
        let options = AddTorrentOptions {
            only_files: Some(vec![index]),
            initial_peers: Some(listing.seen_peers),
            sub_folder: Some(TORRENT_FOLDER.into()),
            ..Default::default()
        };
        let handle = time::timeout(
            self.watchdog_timeout,
            session.add_torrent(AddTorrent::from_bytes(listing.torrent_bytes), Some(options)),
        )
        .await
        .map_err(|_| DownloadError::Stalled(self.watchdog_timeout))??
        .into_handle()
        .ok_or_else(|| anyhow!("torrent did not start"))?;
        self.wait_for_video(&handle, size, report).await?;
        Ok((handle.output_folder().join(path), size))
    }

    async fn list_files(
        &self,
        session: &Arc<Session>,
        sources: &[&Url],
    ) -> Result<ListOnlyResponse, DownloadError> {
        let mut last_error = DownloadError::NoSource;
        for source in sources {
            let options = AddTorrentOptions {
                list_only: true,
                sub_folder: Some(TORRENT_FOLDER.into()),
                ..Default::default()
            };
            let lookup_timeout = if matches!(source.scheme(), "http" | "https") {
                self.watchdog_timeout.min(Duration::from_secs(12))
            } else {
                self.watchdog_timeout
            };
            match time::timeout(
                lookup_timeout,
                session.add_torrent(AddTorrent::from_url(source.as_str()), Some(options)),
            )
            .await
            {
                Ok(Ok(AddTorrentResponse::ListOnly(listing))) => return Ok(listing),
                Ok(Ok(_)) => return Err(anyhow!("torrent did not return a file listing").into()),
                Ok(Err(error)) => last_error = error.into(),
                Err(_) => last_error = DownloadError::Stalled(lookup_timeout),
            }
        }
        Err(last_error)
    }

    async fn wait_for_video(
        &self,
        handle: &ManagedTorrent,
        size: u64,
        report: &mut (impl FnMut(DownloadProgress) + Send),
    ) -> Result<(), DownloadError> {
        let mut last_progress_at = time::Instant::now();
        let mut last_progress = 0;
        let mut swarm_stall = SwarmStall::default();
        loop {
            let stats = handle.stats();
            if let Some(error) = stats.error {
                return Err(anyhow!("{error}").into());
            }
            if stats.finished {
                return Ok(());
            }
            if let (Some(min_speed), Some(live)) = (self.min_speed_bytes_per_sec, stats.live) {
                let peers = live.snapshot.peer_stats.live;
                let bytes_per_sec = live.download_speed.as_bytes();
                if swarm_stall.expired(
                    time::Instant::now(),
                    peers,
                    bytes_per_sec,
                    min_speed,
                    self.watchdog_timeout,
                ) {
                    return Err(DownloadError::PoorSwarm {
                        timeout: self.watchdog_timeout,
                        peers,
                        bytes_per_sec,
                    });
                }
            }
            let downloaded_bytes = stats.progress_bytes.min(size);
            if downloaded_bytes > last_progress {
                last_progress = downloaded_bytes;
                last_progress_at = time::Instant::now();
            }
            report(DownloadProgress {
                downloaded_bytes,
                total_bytes: Some(size),
            });
            let remaining = self
                .watchdog_timeout
                .saturating_sub(last_progress_at.elapsed());
            if remaining.is_zero() {
                return Err(DownloadError::Stalled(self.watchdog_timeout));
            }
            time::sleep(POLL_INTERVAL.min(remaining)).await;
        }
    }
}

#[derive(Default)]
struct SwarmStall {
    slow_since: Option<time::Instant>,
    peerless_since: Option<time::Instant>,
}

impl SwarmStall {
    fn expired(
        &mut self,
        now: time::Instant,
        peers: u32,
        bytes_per_sec: u64,
        min_speed: u64,
        timeout: Duration,
    ) -> bool {
        fn stalled(
            since: &mut Option<time::Instant>,
            condition: bool,
            now: time::Instant,
            timeout: Duration,
        ) -> bool {
            if condition {
                now.duration_since(*since.get_or_insert(now)) >= timeout
            } else {
                *since = None;
                false
            }
        }
        let slow = stalled(
            &mut self.slow_since,
            bytes_per_sec < min_speed,
            now,
            timeout,
        );
        let peerless = stalled(&mut self.peerless_since, peers == 0, now, timeout);
        slow || peerless
    }
}

pub(super) async fn prepare_destination(destination: &Path) -> Result<&Path, DownloadError> {
    if destination.file_name().is_none() {
        return Err(DownloadError::InvalidDestination(destination.to_owned()));
    }
    let parent = destination
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent).await?;
    match fs::symlink_metadata(destination).await {
        Ok(_) => Err(io::Error::from(io::ErrorKind::AlreadyExists).into()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(parent),
        Err(error) => Err(error.into()),
    }
}

async fn contains_ass(path: PathBuf) -> bool {
    tokio::task::spawn_blocking(move || {
        std::fs::File::open(path)
            .ok()
            .and_then(|file| matroska_demuxer::MatroskaFile::open(io::BufReader::new(file)).ok())
            .is_some_and(|mkv| {
                mkv.tracks()
                    .iter()
                    .any(|track| track.codec_id() == "S_TEXT/ASS")
            })
    })
    .await
    .unwrap_or(false)
}

fn select_media(
    listing: &ListOnlyResponse,
    selection: &TorrentSelection<'_>,
) -> Result<(usize, PathBuf, u64), DownloadError> {
    let mut media = Vec::new();
    for (index, file) in listing.info.iter_file_details().enumerate() {
        let path = file.filename.to_pathbuf();
        if file.attrs().symlink
            || file.symlink_path.is_some()
            || !file
                .filename
                .iter_components()
                .all(|part| safe_component(&part))
        {
            return Err(DownloadError::UnsafePath(path));
        }
        if !file.attrs().padding
            && file.len > 0
            && (is_video(&path)
                || matches!(selection, TorrentSelection::DonorFile(_)) && is_audio(&path))
        {
            media.push((index, path, file.len));
        }
    }

    match selection {
        TorrentSelection::OnePaceCrc(crc32) => {
            let crc_tag = format!("[{}]", crc32.to_ascii_uppercase());
            let mut matches = media.iter().filter(|(_, path, _)| {
                path.file_name()
                    .and_then(OsStr::to_str)
                    .is_some_and(|name| name.to_ascii_uppercase().contains(&crc_tag))
            });
            if let Some(video) = matches.next() {
                if matches.next().is_none() {
                    return Ok(video.clone());
                }
            } else if media.len() == 1 {
                return Ok(media.remove(0));
            }
            Err(DownloadError::MissingVideo(format!("CRC32 {crc32}")))
        }
        TorrentSelection::DonorFile(expected) => {
            if let Some(expected) = expected {
                media.retain(|(_, path, _)| path == Path::new(expected));
            }
            if media.len() == 1 {
                return Ok(media.remove(0));
            }
            Err(DownloadError::MissingVideo(
                expected.unwrap_or("donor release").to_owned(),
            ))
        }
    }
}

fn safe_component(part: &str) -> bool {
    let mut components = Path::new(part).components();
    if !matches!(components.next(), Some(Component::Normal(_)))
        || components.next().is_some()
        || part.contains(['/', '\\', ':', '\0'])
    {
        return false;
    }
    // Disallow aliases and device names that Windows can resolve outside the staging directory.
    #[cfg(windows)]
    {
        if part.ends_with(['.', ' ']) {
            return false;
        }
        let stem = part
            .split('.')
            .next()
            .unwrap_or_default()
            .trim_end()
            .to_ascii_uppercase();
        if matches!(
            stem.as_str(),
            "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
        ) || matches!(
            stem.strip_prefix("COM")
                .or_else(|| stem.strip_prefix("LPT")),
            Some("1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³")
        ) {
            return false;
        }
    }
    true
}

fn is_video(path: &Path) -> bool {
    path.extension().and_then(OsStr::to_str).is_some_and(|ext| {
        matches!(
            ext.to_ascii_lowercase().as_str(),
            "mkv" | "mp4" | "webm" | "avi"
        )
    })
}

fn is_audio(path: &Path) -> bool {
    path.extension().and_then(OsStr::to_str).is_some_and(|ext| {
        matches!(
            ext.to_ascii_lowercase().as_str(),
            "aac" | "ac3" | "eac3" | "flac" | "m4a" | "mka" | "mp3" | "ogg" | "opus" | "wav"
        )
    })
}

async fn publish(
    video: &Path,
    part: &Path,
    destination: &Path,
    expected_crc32: Option<&str>,
) -> Result<(), DownloadError> {
    fs::rename(video, part).await?;
    let mut file = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(part)
        .await?;
    if let Some(expected_crc32) = expected_crc32 {
        let mut hash = crc32fast::Hasher::new();
        let mut buffer = vec![0; 256 * 1024];
        loop {
            let count = file.read(&mut buffer).await?;
            if count == 0 {
                break;
            }
            hash.update(&buffer[..count]);
        }
        let actual = format!("{:08X}", hash.finalize());
        if !actual.eq_ignore_ascii_case(expected_crc32) {
            return Err(DownloadError::ChecksumMismatch {
                expected: expected_crc32.to_owned(),
                actual,
            });
        }
    }
    file.sync_all().await?;
    drop(file);
    commit_part(part, destination)
}

pub(super) fn commit_part(part: &Path, destination: &Path) -> Result<(), DownloadError> {
    tempfile::TempPath::try_from_path(part)?
        .persist_noclobber(destination)
        .map_err(|error| error.error)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use librqbit::{CreateTorrentOptions, ListenerOptions};
    use tokio::{io::AsyncWriteExt, net::TcpListener};

    use super::*;

    #[tokio::test]
    async fn downloads_the_crc_matched_file_from_a_local_batch_torrent() {
        let directory = tempfile::tempdir().unwrap();
        let seed_dir = directory.path().join("batch");
        fs::create_dir(&seed_dir).await.unwrap();
        let payload = b"selected synthetic episode";
        let crc32 = format!("{:08X}", crc32fast::hash(payload));
        fs::write(seed_dir.join(format!("episode [{crc32}].mkv")), payload)
            .await
            .unwrap();
        fs::write(seed_dir.join("unrelated [12345678].mkv"), b"other episode")
            .await
            .unwrap();

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let seed = Session::new_with_opts(
            seed_dir.clone(),
            SessionOptions {
                dht: None,
                disable_trackers: true,
                disable_local_service_discovery: true,
                listen: Some(ListenerOptions {
                    listen_addr: "127.0.0.1:0".parse().unwrap(),
                    ipv4_only: true,
                    ..Default::default()
                }),
                ..Default::default()
            },
        )
        .await
        .unwrap();
        let (torrent, seeded) = seed
            .create_and_serve_torrent(
                &seed_dir,
                CreateTorrentOptions {
                    trackers: vec![format!("http://{address}/announce")],
                    ..Default::default()
                },
            )
            .await
            .unwrap();
        time::timeout(Duration::from_secs(5), seeded.wait_until_completed())
            .await
            .unwrap()
            .unwrap();

        let mut tracker_reply = b"d8:intervali60e5:peers6:\x7f\x00\x00\x01".to_vec();
        tracker_reply.extend_from_slice(&seed.listen_addr().unwrap().port().to_be_bytes());
        tracker_reply.push(b'e');
        let torrent_bytes = torrent.as_bytes().unwrap();
        let http = tokio::spawn(async move {
            loop {
                let (mut socket, _) = listener.accept().await.unwrap();
                let mut request = Vec::new();
                while !request.ends_with(b"\r\n\r\n") {
                    let byte = socket.read_u8().await.unwrap();
                    request.push(byte);
                }
                let body: &[u8] = if request.starts_with(b"GET /batch.torrent ") {
                    &torrent_bytes
                } else {
                    assert!(request.starts_with(b"GET /announce?"));
                    &tracker_reply
                };
                let header = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                socket.write_all(header.as_bytes()).await.unwrap();
                socket.write_all(body).await.unwrap();
            }
        });

        let options = SessionOptions {
            dht: None,
            disable_local_service_discovery: true,
            ..Default::default()
        };
        let stage = directory.path().join("stage");
        let downloader = Session::new_with_opts(stage.clone(), options)
            .await
            .unwrap();
        let release = OnePaceRelease {
            episode_id: "test-001".into(),
            crc32,
            filename: None,
            resolution: Some(1080),
            is_mkv: true,
            has_ass_subtitles: false,
            is_current: true,
            magnet_uri: None,
            torrent_url: Some(format!("http://{address}/batch.torrent").parse().unwrap()),
        };
        let mut progress = Vec::new();
        let result = TorrentDownloader::new(Duration::from_secs(5))
            .transfer(&downloader, &(&release).into(), &mut |update| {
                progress.push(update)
            })
            .await;
        tokio::join!(downloader.stop(), seed.stop());
        http.abort();
        let (staged_video, size) = result.unwrap();
        assert_eq!(size, payload.len() as u64);
        assert!(
            progress
                .iter()
                .all(|update| update.total_bytes == Some(size))
        );
        let output = directory.path().join("episode.mkv");
        publish(
            &staged_video,
            &stage.join("video.part"),
            &output,
            Some(&release.crc32),
        )
        .await
        .unwrap();
        assert_eq!(fs::read(output).await.unwrap(), payload);
    }

    #[tokio::test]
    async fn publishes_verified_part_without_overwriting_a_destination() {
        let directory = tempfile::tempdir().unwrap();
        let video = directory.path().join("source.mkv");
        let part = directory.path().join("video.part");
        let destination = directory.path().join("output.mkv");
        let payload = b"synthetic torrent payload";
        let crc32 = format!("{:08X}", crc32fast::hash(payload));

        fs::write(&video, payload).await.unwrap();
        assert!(matches!(
            publish(&video, &part, &destination, Some("00000000")).await,
            Err(DownloadError::ChecksumMismatch { .. })
        ));
        assert!(!destination.exists());
        fs::remove_file(&part).await.unwrap();

        fs::write(&video, payload).await.unwrap();
        publish(&video, &part, &destination, Some(&crc32))
            .await
            .unwrap();
        assert_eq!(fs::read(&destination).await.unwrap(), payload);
        assert!(!part.exists());

        let other_payload = b"other synthetic torrent payload";
        fs::write(&video, other_payload).await.unwrap();
        let other_crc32 = format!("{:08X}", crc32fast::hash(other_payload));
        assert!(matches!(
            publish(&video, &part, &destination, Some(&other_crc32)).await,
            Err(DownloadError::Io(error)) if error.kind() == io::ErrorKind::AlreadyExists
        ));
        assert_eq!(fs::read(&destination).await.unwrap(), payload);
    }

    #[test]
    fn swarm_stall_requires_sustained_low_speed_or_zero_peers() {
        let start = time::Instant::now();
        let timeout = Duration::from_secs(2);
        let mut stall = SwarmStall::default();
        assert!(!stall.expired(start, 1, 1, 10, timeout));
        assert!(!stall.expired(start + Duration::from_secs(1), 1, 10, 10, timeout));
        assert!(!stall.expired(start + timeout, 1, 1, 10, timeout));
        assert!(stall.expired(start + timeout * 2, 1, 1, 10, timeout));

        let mut stall = SwarmStall::default();
        assert!(!stall.expired(start, 0, 50, 10, timeout));
        assert!(stall.expired(start + timeout, 0, 50, 10, timeout));
    }
}
