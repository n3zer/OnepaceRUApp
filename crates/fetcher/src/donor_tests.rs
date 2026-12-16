use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

use tokio::{io::AsyncWriteExt, net::TcpListener};

use super::*;

fn release(episode_number: u32, studio: &str, quality: DonorQuality, clean: bool) -> DonorRelease {
    DonorRelease {
        episode_number,
        studio: studio.into(),
        quality,
        clean,
        torrent_url: None,
        torrent_file: None,
        http_url: Some(Url::parse("https://example.invalid/episode.mkv").unwrap()),
        hls_url: None,
    }
}

#[test]
fn studio_filter_and_clean_release_ranking() {
    let releases = vec![
        release(42, "AniLibria", DonorQuality::BdRip, false),
        release(42, "AniLibria", DonorQuality::WebDl, true),
        release(42, "AniDUB", DonorQuality::BdRip, true),
        release(42, "Shachiburi", DonorQuality::Other, true),
        release(43, "AniLibria", DonorQuality::BdRip, true),
    ];
    let selected = rank_releases(releases.clone(), 42, Some("anilibria"));
    assert_eq!(selected.len(), 2);
    assert_eq!(selected[0].quality, DonorQuality::WebDl);
    assert!(selected[0].clean);
    assert_eq!(rank_releases(releases, 42, None)[0].studio, "AniDUB");
}

#[test]
fn ani_media_and_shachiburi_share_catalog_and_torznab_aliases() {
    use crate::{torznab_search_queries, torznab_title_matches};

    let releases = vec![
        release(42, "AniMedia", DonorQuality::BdRip, false),
        release(42, "[АНИМЕДИА]", DonorQuality::WebDl, true),
        release(42, "Shachiburi", DonorQuality::WebDl, true),
        release(42, "[Шачибури]", DonorQuality::BdRip, true),
    ];
    assert_eq!(
        rank_releases(releases.clone(), 42, Some("AniMedia"))[0].studio,
        "[АНИМЕДИА]"
    );
    assert_eq!(
        rank_releases(releases, 42, Some("шачибури"))[0].studio,
        "[Шачибури]"
    );
    assert_eq!(
        torznab_search_queries(42, Some("Шачибури")),
        ["One Piece 042 Shachiburi", "One Piece 042 Шачибури"]
    );
    assert!(torznab_search_queries(42, None).contains(&"One Piece 042 Анимедиа".into()));
    assert!(torznab_title_matches(
        "One Piece 042 [Анимедиа] [WEB-DL]",
        Some("AniMedia")
    ));
    assert!(!torznab_title_matches(
        "One Piece 042 [NotAniMedia]",
        Some("AniMedia")
    ));
}

#[tokio::test]
async fn stalled_torrent_falls_back_to_http_and_remuxes_locally() {
    check_fallback(DonorTransport::Http).await;
}

#[tokio::test]
async fn stalled_torrent_falls_back_to_hls_and_remuxes_locally() {
    check_fallback(DonorTransport::Hls).await;
}

#[tokio::test]
async fn remux_watchdog_kills_ffmpeg_without_exposing_a_partial_file() {
    let directory = tempfile::tempdir().unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let source = Url::parse(&format!(
        "http://{}/stall.m3u8",
        listener.local_addr().unwrap()
    ))
    .unwrap();
    let server = tokio::spawn(async move {
        let (_socket, _) = listener.accept().await.unwrap();
        std::future::pending::<()>().await;
    });
    let destination = directory.path().join("episode.mkv");
    let downloader = DonorDownloader::new(DonorDownloadOptions {
        remux_stall_timeout_secs: 1,
        ..Default::default()
    });
    let result = time::timeout(
        Duration::from_secs(8),
        downloader.remux(&source, &destination),
    )
    .await;
    server.abort();
    assert!(
        matches!(result.unwrap(), Err(DonorError::RemuxStalled(timeout)) if timeout == Duration::from_secs(1))
    );
    assert!(!destination.exists());
    assert!(
        fs::read_dir(directory.path())
            .await
            .unwrap()
            .next_entry()
            .await
            .unwrap()
            .is_none()
    );
}

async fn check_fallback(expected: DonorTransport) {
    let directory = tempfile::tempdir().unwrap();
    let segment = directory.path().join("sample.ts");
    let options = DonorDownloadOptions {
        stall_timeout_secs: 1,
        remux_stall_timeout_secs: 10,
        ..Default::default()
    };
    let fixture = Command::new(&options.ffmpeg)
        .args([
            "-hide_banner",
            "-loglevel",
            "error",
            "-f",
            "lavfi",
            "-i",
            "anullsrc=r=48000:cl=mono",
            "-t",
            "1",
            "-c:a",
            "aac",
            "-f",
            "mpegts",
        ])
        .arg(&segment)
        .output()
        .await
        .expect("FFmpeg on PATH is required for the donor integration tests");
    assert!(
        fixture.status.success(),
        "{}",
        String::from_utf8_lossy(&fixture.stderr)
    );
    let payload = fs::read(&segment).await.unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = Url::parse(&format!("http://{}/", listener.local_addr().unwrap())).unwrap();
    let tracker = base.join("announce").unwrap();
    let torrent = format!(
        "d8:announce{}:{}4:infod6:lengthi32768e4:name9:donor.mkv12:piece lengthi32768e6:pieces20:aaaaaaaaaaaaaaaaaaaaee",
        tracker.as_str().len(),
        tracker,
    );
    let saw_tracker = Arc::new(AtomicBool::new(false));
    let saw_playlist = Arc::new(AtomicBool::new(false));
    let saw_media = Arc::new(AtomicBool::new(false));
    let server = {
        let saw_tracker = saw_tracker.clone();
        let saw_playlist = saw_playlist.clone();
        let saw_media = saw_media.clone();
        tokio::spawn(async move {
            loop {
                let (socket, _) = listener.accept().await.unwrap();
                let mut reader = BufReader::new(socket);
                let mut request = String::new();
                if reader.read_line(&mut request).await.unwrap() == 0 {
                    continue;
                }
                let mut header = String::new();
                loop {
                    header.clear();
                    let len = reader.read_line(&mut header).await.unwrap();
                    if len == 0 || header == "\r\n" {
                        break;
                    }
                }
                let (mime, body): (&str, &[u8]) = if request.starts_with("GET /donor.torrent ") {
                    ("application/x-bittorrent", torrent.as_bytes())
                } else if request.starts_with("GET /announce?") {
                    saw_tracker.store(true, Ordering::Relaxed);
                    ("text/plain", b"d8:intervali60e5:peers0:e")
                } else if request.starts_with("GET /episode.m3u8 ") {
                    saw_playlist.store(true, Ordering::Relaxed);
                    ("application/vnd.apple.mpegurl", b"#EXTM3U\n#EXT-X-VERSION:3\n#EXT-X-TARGETDURATION:1\n#EXTINF:1.0,\nsample.ts\n#EXT-X-ENDLIST\n")
                } else {
                    assert!(request.starts_with("GET /sample.ts "), "{request:?}");
                    saw_media.store(true, Ordering::Relaxed);
                    ("video/mp2t", &payload)
                };
                let header = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: {mime}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let mut socket = reader.into_inner();
                socket.write_all(header.as_bytes()).await.unwrap();
                socket.write_all(body).await.unwrap();
            }
        })
    };
    let mut downloader = DonorDownloader::new(options);
    downloader.torrent.disable_dht();
    let release = DonorRelease {
        episode_number: 42,
        studio: "AniLibria".into(),
        quality: DonorQuality::WebDl,
        clean: true,
        torrent_url: Some(base.join("donor.torrent").unwrap()),
        torrent_file: None,
        http_url: (expected == DonorTransport::Http).then(|| base.join("sample.ts").unwrap()),
        hls_url: (expected == DonorTransport::Hls).then(|| base.join("episode.m3u8").unwrap()),
    };
    let destination = directory.path().join("episode.mkv");
    let mut torrent_progress = Vec::new();
    let started = Instant::now();
    let result = downloader
        .download(&release, &destination, |status| {
            torrent_progress.push(status)
        })
        .await;
    server.abort();
    assert_eq!(result.unwrap(), expected);
    assert!(started.elapsed() >= Duration::from_secs(1));
    assert!(
        torrent_progress
            .iter()
            .any(|status| status.total_bytes == Some(32768))
    );
    assert!(
        torrent_progress
            .iter()
            .all(|status| status.downloaded_bytes == 0)
    );
    assert!(saw_tracker.load(Ordering::Relaxed));
    assert_eq!(
        saw_playlist.load(Ordering::Relaxed),
        expected == DonorTransport::Hls
    );
    assert!(saw_media.load(Ordering::Relaxed));
    let output = std::fs::File::open(destination).unwrap();
    let mkv = matroska_demuxer::MatroskaFile::open(output).unwrap();
    assert!(mkv.tracks().iter().any(|track| track.codec_id() == "A_AAC"));
}
