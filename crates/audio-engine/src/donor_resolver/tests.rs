use std::{
    future::Future,
    path::{Path, PathBuf},
    pin::Pin,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
};

use anyhow::{Result, bail};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
};

use super::{
    DonorHttpOptions, DonorQuality, DonorResolveRequest, DonorResolver, DonorResolverConfig,
    ResolutionOrigin, ResolveContext, ResolvedCandidate, SourceTransport, StudioAdapter,
    StudioSupportMode,
    adapters::{cp1251_to_utf8, decode_kodik_link},
    cache_target_path,
    catalog::{expand_template, parse_catalog_bytes},
    detect_single_untagged_donor_audio_stream, register_job_sources, studio_matches,
    url_extractor::{
        UrlKind, classify_url_kind, detect_block_reason, extract_candidates_from_html,
        extract_iframe_urls,
    },
};

fn create_mock_ffprobe(dir: &Path) -> PathBuf {
    #[cfg(windows)]
    {
        let script = dir.join("mock_ffprobe.cmd");
        std::fs::write(
            &script,
            "@echo off\r\necho {\"streams\":[{\"codec_type\":\"video\"},{\"codec_type\":\"audio\"}],\"format\":{\"duration\":\"120.5\"}}\r\n",
        )
        .unwrap();
        script
    }
    #[cfg(not(windows))]
    {
        use std::os::unix::fs::PermissionsExt;
        let script = dir.join("mock_ffprobe.sh");
        std::fs::write(
            &script,
            "#!/bin/sh\necho '{\"streams\":[{\"codec_type\":\"video\"},{\"codec_type\":\"audio\"}],\"format\":{\"duration\":\"120.5\"}}'\n",
        )
        .unwrap();
        let mut perms = std::fs::metadata(&script).unwrap().permissions();
        perms.set_mode(0o755);
        std::fs::set_permissions(&script, perms).unwrap();
        script
    }
}

async fn start_mock_http_server(payload: &'static [u8]) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        while let Ok((mut socket, _)) = listener.accept().await {
            tokio::spawn(async move {
                let mut buf = [0u8; 1024];
                let _ = socket.read(&mut buf).await;
                let header = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    payload.len()
                );
                let _ = socket.write_all(header.as_bytes()).await;
                let _ = socket.write_all(payload).await;
            });
        }
    });
    format!("http://127.0.0.1:{}/ep.mkv", addr.port())
}

struct MockAdapter {
    id: &'static str,
    studios: &'static [&'static str],
    calls: Arc<AtomicUsize>,
    url: Option<String>,
    fail: bool,
}

impl StudioAdapter for MockAdapter {
    fn id(&self) -> &'static str {
        self.id
    }

    fn supported_studios(&self) -> &'static [&'static str] {
        self.studios
    }

    fn mode(&self) -> StudioSupportMode {
        StudioSupportMode::AutoSite
    }

    fn resolve<'a>(
        &'a self,
        _ctx: &'a ResolveContext<'a>,
        _episode_number: u32,
        studio: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<Vec<ResolvedCandidate>>> + Send + 'a>> {
        Box::pin(async move {
            self.calls.fetch_add(1, Ordering::SeqCst);
            if self.fail {
                bail!("mock adapter error");
            }
            Ok(self
                .url
                .as_ref()
                .map(|u| {
                    vec![ResolvedCandidate {
                        provider: self.id.to_owned(),
                        studio: studio.to_owned(),
                        quality: DonorQuality::WebDl,
                        clean: false,
                        transport: SourceTransport::Http {
                            url: u.clone(),
                            referer: None,
                        },
                    }]
                })
                .unwrap_or_default())
        })
    }
}

#[test]
fn template_and_wildcard_catalog_resolution() {
    let json = r#"[
      {
        "episode_range": "422-454",
        "studio": "Shachiburi",
        "quality": "WEB-DL",
        "http_url": "https://cdn.example/{studio_slug}/ep_{ep:04d}.mkv"
      },
      {
        "episode_number": 422,
        "studio": "Шачибури",
        "quality": "BDRip",
        "clean": true,
        "hls_url": "https://cdn.example/exact/{ep:03d}/index.m3u8"
      },
      {
        "episode_pattern": "*",
        "studio": "Студийная Банда",
        "http_url": "https://cdn.example/band/{episode:03d}.mp4"
      }
    ]"#
    .as_bytes();

    let ep422 = parse_catalog_bytes(json, "test", 422, "Shachiburi").unwrap();
    assert_eq!(ep422.len(), 2);
    // Точное совпадение (clean + BDRip) идёт первым.
    assert_eq!(
        ep422[0].url_display(),
        "https://cdn.example/exact/422/index.m3u8"
    );
    assert_eq!(
        ep422[1].url_display(),
        "https://cdn.example/shachiburi/ep_0422.mkv"
    );

    // Серия 435 попадает под диапазон 422-454.
    let ep435 = parse_catalog_bytes(json, "test", 435, "Shachiburi").unwrap();
    assert_eq!(ep435.len(), 1);
    assert_eq!(
        ep435[0].url_display(),
        "https://cdn.example/shachiburi/ep_0435.mkv"
    );

    // Алиас Studio Band <-> Студийная Банда + wildcard `*`.
    let band = parse_catalog_bytes(json, "test", 900, "Studio Band").unwrap();
    assert_eq!(band.len(), 1);
    assert_eq!(band[0].url_display(), "https://cdn.example/band/900.mp4");

    assert_eq!(expand_template("ep-{ep:03d}-{ep}", 7, "2x2"), "ep-007-7");
    assert!(studio_matches("Опурус", "OPRUS"));
    assert!(studio_matches("AniLiberty", "AniLibria"));
}

#[test]
fn decodes_kodik_rot18_and_cp1251() {
    let url = "//cloud.example/video/manifest.m3u8";
    // Закодируем вручную обратным сдвигом (-18) + base64
    let b64 = {
        const B64: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let bytes = url.as_bytes();
        let mut s = String::new();
        for chunk in bytes.chunks(3) {
            let b0 = chunk[0] as u32;
            let b1 = *chunk.get(1).unwrap_or(&0) as u32;
            let b2 = *chunk.get(2).unwrap_or(&0) as u32;
            let n = (b0 << 16) | (b1 << 8) | b2;
            s.push(B64[((n >> 18) & 63) as usize] as char);
            s.push(B64[((n >> 12) & 63) as usize] as char);
            s.push(if chunk.len() > 1 { B64[((n >> 6) & 63) as usize] as char } else { '=' });
            s.push(if chunk.len() > 2 { B64[(n & 63) as usize] as char } else { '=' });
        }
        s
    };
    let obfuscated: String = b64
        .chars()
        .map(|ch| match ch {
            'A'..='Z' => (b'A' + (ch as u8 - b'A' + 26 - 18) % 26) as char,
            'a'..='z' => (b'a' + (ch as u8 - b'a' + 26 - 18) % 26) as char,
            other => other,
        })
        .collect();
    assert_eq!(decode_kodik_link(&obfuscated).unwrap(), url);

    // Проверка cp1251: "Озвучка"
    let cp1251 = [0xCE, 0xE7, 0xE2, 0xF3, 0xF7, 0xEA, 0xE0];
    assert_eq!(cp1251_to_utf8(&cp1251), "Озвучка");
}

#[tokio::test]
async fn cache_reuse_skips_catalog_and_adapters() {
    let dir = tempfile::tempdir().unwrap();
    let ffprobe = create_mock_ffprobe(dir.path());
    let donor_cache = dir.path().join("donors");
    let cached_file = cache_target_path(&donor_cache, "Shachiburi", 422);
    std::fs::create_dir_all(cached_file.parent().unwrap()).unwrap();
    std::fs::write(&cached_file, b"cached-mkv-bytes").unwrap();

    let adapter_calls = Arc::new(AtomicUsize::new(0));
    let resolver = DonorResolver::with_adapters(
        DonorResolverConfig {
            ffprobe,
            ..DonorResolverConfig::default()
        },
        vec![Box::new(MockAdapter {
            id: "mock-shachiburi",
            studios: &["Shachiburi"],
            calls: adapter_calls.clone(),
            url: Some("http://127.0.0.1:9/unused.mkv".into()),
            fail: false,
        })],
    )
    .unwrap();

    let job_dir = dir.path().join("job-1");
    let req = DonorResolveRequest {
        episode_id: "293688544-001",
        episode_number: 422,
        studio: "Shachiburi",
        data_root: dir.path(),
        job_dir: &job_dir,
        donor_cache_dir: &donor_cache,
        legacy_cache_dir: None,
        donor_catalog: None,
        preferred_studios: &[],
        allow_studio_fallback: false,
        direct_url_template: None,
        http_options: None,
    };

    let mut progress_hits = 0usize;
    let res = resolver
        .resolve_and_download(&req, None, &mut |_| progress_hits += 1)
        .await
        .unwrap();
    assert_eq!(res.origin, ResolutionOrigin::LocalCache);
    assert_eq!(res.path, cached_file);
    assert_eq!(adapter_calls.load(Ordering::SeqCst), 0);
    assert_eq!(progress_hits, 0);
}

#[tokio::test]
async fn catalog_overrides_adapter_and_studio_fallback_respects_toggle() {
    let dir = tempfile::tempdir().unwrap();
    let ffprobe = create_mock_ffprobe(dir.path());
    let server_url = start_mock_http_server(b"streamed-mkv-data").await;
    let donor_cache = dir.path().join("donors");
    let job_dir = dir.path().join("job-2");
    std::fs::create_dir_all(&job_dir).unwrap();

    // 1) Каталог имеет приоритет перед адаптером.
    std::fs::write(
        job_dir.join("donor_catalog.json"),
        serde_json::to_vec(&serde_json::json!([{
            "episode_number": 422,
            "studio": "Shachiburi",
            "http_url": server_url
        }]))
        .unwrap(),
    )
    .unwrap();

    let adapter_calls = Arc::new(AtomicUsize::new(0));
    let fallback_calls = Arc::new(AtomicUsize::new(0));
    let resolver = DonorResolver::with_adapters(
        DonorResolverConfig {
            ffprobe: ffprobe.clone(),
            ..DonorResolverConfig::default()
        },
        vec![
            Box::new(MockAdapter {
                id: "mock-shachiburi",
                studios: &["Shachiburi"],
                calls: adapter_calls.clone(),
                url: None,
                fail: true,
            }),
            Box::new(MockAdapter {
                id: "mock-persona",
                studios: &["Persona99"],
                calls: fallback_calls.clone(),
                url: Some(server_url.clone()),
                fail: false,
            }),
        ],
    )
    .unwrap();

    let req = DonorResolveRequest {
        episode_id: "293688544-001",
        episode_number: 422,
        studio: "Shachiburi",
        data_root: dir.path(),
        job_dir: &job_dir,
        donor_cache_dir: &donor_cache,
        legacy_cache_dir: None,
        donor_catalog: None,
        preferred_studios: &["Persona99".into()],
        allow_studio_fallback: false,
        direct_url_template: None,
        http_options: None,
    };
    let mut progress_bytes = 0u64;
    let resolved = resolver
        .resolve_and_download(&req, None, &mut |p| progress_bytes = p.downloaded_bytes)
        .await
        .unwrap();
    assert_eq!(resolved.origin, ResolutionOrigin::Catalog);
    assert!(progress_bytes > 0);
    assert!(resolved.path.is_file());

    // Регистрация sources.json
    let one_pace = job_dir.join("one_pace.mkv");
    std::fs::write(&one_pace, b"onepace").unwrap();
    register_job_sources(
        &job_dir,
        "293688544-001",
        &one_pace,
        &[resolved.path.clone()],
        "Shachiburi",
    )
    .unwrap();
    let written: serde_json::Value =
        serde_json::from_slice(&std::fs::read(job_dir.join("sources.json")).unwrap()).unwrap();
    assert_eq!(written["293688544-001"]["studio"], "Shachiburi");

    // 2) Если каталог пустой и allow_studio_fallback = false, серия 423 падает (не переключается на Persona99).
    let req_no_fallback = DonorResolveRequest {
        episode_number: 423,
        allow_studio_fallback: false,
        ..req
    };
    assert!(
        resolver
            .resolve_and_download(&req_no_fallback, None, &mut |_| {})
            .await
            .is_err()
    );
    assert_eq!(fallback_calls.load(Ordering::SeqCst), 0);

    // 3) При allow_studio_fallback = true переходит на Persona99.
    let req_with_fallback = DonorResolveRequest {
        episode_number: 423,
        allow_studio_fallback: true,
        ..req
    };
    let fb = resolver
        .resolve_and_download(&req_with_fallback, None, &mut |_| {})
        .await
        .unwrap();
    assert_eq!(fb.origin, ResolutionOrigin::StudioFallback);
    assert_eq!(fb.studio_used, "Persona99");
    assert_eq!(fallback_calls.load(Ordering::SeqCst), 1);
}

#[test]
fn url_template_expansion_supports_ep_02d_and_03d() {
    assert_eq!(
        expand_template("https://jut.su/one-piece/episode-{ep}.html", 422, "Shachiburi"),
        "https://jut.su/one-piece/episode-422.html"
    );
    assert_eq!(
        expand_template("https://cdn.example/{studio_slug}/s01e{ep:02d}.mp4", 7, "AniLibria"),
        "https://cdn.example/anilibria/s01e07.mp4"
    );
    assert_eq!(
        expand_template("https://cdn.example/ep_{ep:03d}/playlist.m3u8", 42, "Опурус"),
        "https://cdn.example/ep_042/playlist.m3u8"
    );
    assert_eq!(classify_url_kind("https://cdn.example/v/master.m3u8?token=abc"), UrlKind::HlsPlaylist);
    assert_eq!(classify_url_kind("https://cdn.example/ep422.mp4"), UrlKind::DirectMedia);
    assert_eq!(classify_url_kind("https://jut.su/one-piece/episode-422.html"), UrlKind::HtmlOrPlayer);
}

#[test]
fn html_parser_extracts_video_source_m3u8_and_iframes() {
    let fixture = r#"
    <!doctype html>
    <html>
      <body>
        <iframe src="//kodikplayer.com/seria/123/abc/720p"></iframe>
        <video id="my-player">
          <source src="/video/360p/ep422.mp4" type="video/mp4" res="360" label="360p">
          <source src="https://r2.example.org/ep422/720p_rus_shachiburi.mp4" type="video/mp4" res="720" label="720p Русская озвучка">
        </video>
        <script>
          window.PLAYER_CONFIG = {
            "hls": "https:\/\/cdn2.example.org\/hls\/422\/index.m3u8",
            "trailer": "https://cdn2.example.org/preview_trailer.mp4"
          };
        </script>
      </body>
    </html>
    "#;

    let candidates = extract_candidates_from_html(
        fixture,
        "https://anime.example.org/watch/ep-422.html",
        "Shachiburi",
    );
    assert!(!candidates.is_empty());
    // Лучший кандидат: русская озвучка 720p с упоминанием студии, а трейлер с пониженным приоритетом в конце.
    assert_eq!(
        candidates[0].url_display(),
        "https://r2.example.org/ep422/720p_rus_shachiburi.mp4"
    );
    assert!(
        candidates
            .iter()
            .any(|c| c.url_display() == "https://cdn2.example.org/hls/422/index.m3u8")
    );
    assert!(
        candidates
            .iter()
            .any(|c| c.url_display() == "https://anime.example.org/video/360p/ep422.mp4")
    );

    let iframes = extract_iframe_urls(fixture, "https://anime.example.org/watch/ep-422.html");
    assert_eq!(iframes, vec!["https://kodikplayer.com/seria/123/abc/720p"]);
}

#[test]
fn block_detector_reports_clear_russian_message_for_cloudflare_and_403() {
    let cf = detect_block_reason(
        Some(403),
        Some("cloudflare"),
        "<html><title>Just a moment...</title><div class=\"cf-challenge\">Checking your browser</div></html>",
    );
    assert!(cf.as_deref().unwrap_or("").contains("Cloudflare"));

    let forbidden = detect_block_reason(Some(403), None, "Forbidden");
    assert!(forbidden.as_deref().unwrap_or("").contains("HTTP 403"));
}

#[tokio::test]
async fn direct_url_html_fixture_downloads_and_caches_with_template() {
    let dir = tempfile::tempdir().unwrap();
    let ffprobe = create_mock_ffprobe(dir.path());
    let donor_cache = dir.path().join("donors");

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let base_url = format!("http://{addr}");
    tokio::spawn(async move {
        while let Ok((mut socket, _)) = listener.accept().await {
            let base = base_url.clone();
            tokio::spawn(async move {
                let mut buf = [0u8; 2048];
                let n = socket.read(&mut buf).await.unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]);
                let (ct, body): (&str, Vec<u8>) = if req.starts_with("GET /watch/ep_422.html ") {
                    (
                        "text/html; charset=utf-8",
                        format!(
                            "<html><body><video><source src=\"{base}/media/ep422_720p.mp4\" res=\"720\" label=\"Русская\"></video></body></html>"
                        )
                        .into_bytes(),
                    )
                } else {
                    ("video/mp4", b"fake-mp4-stream-payload".to_vec())
                };
                let header = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: {ct}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = socket.write_all(header.as_bytes()).await;
                let _ = socket.write_all(&body).await;
            });
        }
    });

    let resolver = DonorResolver::with_adapters(
        DonorResolverConfig {
            ffprobe,
            ..DonorResolverConfig::default()
        },
        Vec::new(),
    )
    .unwrap();

    let template = format!("http://{addr}/watch/ep_{{ep:03d}}.html");
    let resolved = resolver
        .resolve_and_download_direct_url(
            422,
            "Shachiburi",
            &donor_cache,
            &template,
            None,
            &mut |_| {},
        )
        .await
        .unwrap();

    assert_eq!(resolved.origin, ResolutionOrigin::DirectUrl);
    assert_eq!(resolved.path, cache_target_path(&donor_cache, "Shachiburi", 422));
    assert_eq!(std::fs::read(&resolved.path).unwrap(), b"fake-mp4-stream-payload");
}

#[tokio::test]
async fn probe_donor_url_detects_all_player_types_and_errors() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let base = format!("http://{addr}");

    tokio::spawn(async move {
        while let Ok((mut socket, _)) = listener.accept().await {
            let b = base.clone();
            tokio::spawn(async move {
                let mut buf = [0u8; 4096];
                let n = socket.read(&mut buf).await.unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]).to_string();
                let first = req.lines().next().unwrap_or("");
                let has_ref_header = req.to_ascii_lowercase().contains("referer:");

                let (status, ct, extra_hdr, body): (&str, &str, &str, String) = if first.starts_with("HEAD /head-hls ") {
                    ("200 OK", "application/vnd.apple.mpegurl", "", String::new())
                } else if first.starts_with("GET /html5 ") {
                    (
                        "200 OK",
                        "text/html; charset=utf-8",
                        "",
                        format!(
                            "<html><head><title>Ep 422 HTML5</title></head><body><video><source src=\"{b}/ep422_480.mp4\" res=\"480\" label=\"480p\"><source src=\"{b}/ep422_720.mp4\" res=\"720\" label=\"720p Shachiburi\"></video></body></html>"
                        ),
                    )
                } else if first.starts_with("GET /playerjs ") {
                    (
                        "200 OK",
                        "text/html; charset=utf-8",
                        "",
                        format!(
                            "<html><head><title>PlayerJS Page</title></head><script>new Playerjs({{id:\"player\", file:\"[480p]{b}/v480.mp4,[1080p]{b}/v1080.mp4\"}});</script></html>"
                        ),
                    )
                } else if first.starts_with("GET /iframe-host ") {
                    (
                        "200 OK",
                        "text/html; charset=utf-8",
                        "",
                        format!("<html><body><iframe src=\"{b}/nested-player\"></iframe></body></html>"),
                    )
                } else if first.starts_with("GET /nested-player ") {
                    let hls = if has_ref_header {
                        format!("{b}/nested/master.m3u8")
                    } else {
                        String::new()
                    };
                    (
                        "200 OK",
                        "text/html; charset=utf-8",
                        "",
                        format!("<html><script>var hls = new Hls(); hls.loadSource(\"{hls}\");</script></html>"),
                    )
                } else if first.starts_with("GET /cloudflare ") {
                    (
                        "403 Forbidden",
                        "text/html",
                        "Server: cloudflare\r\n",
                        "<html><title>Just a moment...</title><div class=\"cf-challenge\">Checking your browser</div></html>".into(),
                    )
                } else if first.starts_with("GET /empty ") {
                    ("200 OK", "text/html", "", "<html><body><h1>No player here</h1></body></html>".into())
                } else {
                    ("404 Not Found", "text/plain", "", "not found".into())
                };

                let header = format!(
                    "HTTP/1.1 {status}\r\nContent-Type: {ct}\r\n{extra_hdr}Content-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = socket.write_all(header.as_bytes()).await;
                let _ = socket.write_all(body.as_bytes()).await;
            });
        }
    });

    let resolver = DonorResolver::with_adapters(DonorResolverConfig::default(), Vec::new()).unwrap();
    let opts = Some(DonorHttpOptions::default());

    // 1) Прямые .m3u8 / .mp4 / HEAD HLS
    let p_m3u8 = resolver.probe_url(&format!("http://{addr}/v/master.m3u8"), 422, "Shachiburi", opts.as_ref()).await;
    assert!(p_m3u8.ok);
    assert_eq!(p_m3u8.player_type, "HLS-поток");

    let p_mp4 = resolver.probe_url(&format!("http://{addr}/v/ep_{{ep:03d}}.mp4"), 422, "Shachiburi", opts.as_ref()).await;
    assert!(p_mp4.ok);
    assert_eq!(p_mp4.player_type, "Прямой медиафайл");
    assert!(p_mp4.expanded_url.ends_with("/v/ep_422.mp4"));

    let p_head = resolver.probe_url(&format!("http://{addr}/head-hls"), 422, "Shachiburi", opts.as_ref()).await;
    assert!(p_head.ok);
    assert_eq!(p_head.player_type, "HLS-поток");

    // 2) HTML5 <video>/<source>
    let p_html5 = resolver.probe_url(&format!("http://{addr}/html5"), 422, "Shachiburi", opts.as_ref()).await;
    assert!(p_html5.ok);
    assert_eq!(p_html5.player_type, "HTML5-плеер");
    assert_eq!(p_html5.qualities.len(), 2);
    let sel = p_html5.selected_quality_index.unwrap();
    assert!(p_html5.qualities[sel].url.ends_with("/ep422_720.mp4"));
    assert!(p_html5.detected_studios.contains(&"Shachiburi".to_string()));

    // 3) PlayerJS inline config
    let p_pj = resolver.probe_url(&format!("http://{addr}/playerjs"), 422, "Shachiburi", opts.as_ref()).await;
    assert!(p_pj.ok);
    assert_eq!(p_pj.player_type, "PlayerJS");
    assert_eq!(p_pj.qualities.len(), 2);
    assert_eq!(p_pj.qualities[p_pj.selected_quality_index.unwrap()].resolution_height, Some(1080));

    // 4) Nested <iframe> with Referer forwarding
    let p_iframe = resolver.probe_url(&format!("http://{addr}/iframe-host"), 422, "Shachiburi", opts.as_ref()).await;
    assert!(p_iframe.ok);
    assert_eq!(p_iframe.qualities[0].url, format!("http://{addr}/nested/master.m3u8"));

    // 5) Cloudflare & no-player structured Russian errors
    let p_cf = resolver.probe_url(&format!("http://{addr}/cloudflare"), 422, "Shachiburi", opts.as_ref()).await;
    assert!(!p_cf.ok);
    assert!(p_cf.error.as_deref().unwrap_or("").contains("Cloudflare"));

    let p_empty = resolver.probe_url(&format!("http://{addr}/empty"), 422, "Shachiburi", opts.as_ref()).await;
    assert!(!p_empty.ok);
    assert!(p_empty.error.as_deref().unwrap_or("").contains("Плеер на странице не найден"));
}

fn create_audio_streams_ffprobe(dir: &Path, name: &str, json_out: &str) -> PathBuf {
    #[cfg(windows)]
    {
        let script = dir.join(format!("{name}.cmd"));
        std::fs::write(&script, format!("@echo off\r\necho {json_out}\r\n")).unwrap();
        script
    }
    #[cfg(not(windows))]
    {
        use std::os::unix::fs::PermissionsExt;
        let script = dir.join(format!("{name}.sh"));
        std::fs::write(&script, format!("#!/bin/sh\necho '{json_out}'\n")).unwrap();
        let mut perms = std::fs::metadata(&script).unwrap().permissions();
        perms.set_mode(0o755);
        std::fs::set_permissions(&script, perms).unwrap();
        script
    }
}

#[tokio::test]
async fn single_untagged_audio_track_auto_selects_and_multi_track_stays_manual() {
    let dir = tempfile::tempdir().unwrap();
    let media = dir.path().join("donor.mkv");
    std::fs::write(&media, b"donor-media").unwrap();

    // 1) Единственная аудиодорожка без тега (`language: null`) -> автовыбор индекса 1.
    let probe_null = create_audio_streams_ffprobe(
        dir.path(),
        "probe_null",
        "{\"streams\":[{\"index\":1,\"tags\":{}}]}",
    );
    assert_eq!(
        detect_single_untagged_donor_audio_stream(&probe_null, &media).await,
        Some(1)
    );

    // 2) Единственная дорожка с `language: "und"` -> автовыбор индекса 2.
    let probe_und = create_audio_streams_ffprobe(
        dir.path(),
        "probe_und",
        "{\"streams\":[{\"index\":2,\"tags\":{\"language\":\"und\"}}]}",
    );
    assert_eq!(
        detect_single_untagged_donor_audio_stream(&probe_und, &media).await,
        Some(2)
    );

    // 3) Несколько аудиодорожек без русского тега -> `None` (остаётся `WaitUserTrack`).
    let probe_multi = create_audio_streams_ffprobe(
        dir.path(),
        "probe_multi",
        "{\"streams\":[{\"index\":1,\"tags\":{}},{\"index\":2,\"tags\":{\"language\":\"eng\"}}]}",
    );
    assert_eq!(
        detect_single_untagged_donor_audio_stream(&probe_multi, &media).await,
        None
    );
}
