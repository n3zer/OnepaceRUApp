//! Обнаружение плеера и извлечение медиапотоков (`.mp4`/`.mkv`/`.m3u8`/`.mpd`, HTML5, PlayerJS, JW/Video/HLS.js, iframe/Kodik, yt-dlp -J).

use std::{
    collections::{BTreeSet, HashSet},
    path::{Path, PathBuf},
    process::Stdio,
    time::Duration,
};

use anyhow::{Result, bail};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use tokio::process::Command;

use super::{DonorQuality, ResolvedCandidate, SourceTransport, adapters, catalog::expand_template};

pub const DEFAULT_BROWSER_UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/130.0.0.0 Safari/537.36";

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DonorHttpOptions {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user_agent: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cookie: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub referer: Option<String>,
}

impl DonorHttpOptions {
    pub fn effective_user_agent(&self) -> &str {
        self.user_agent
            .as_deref()
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .unwrap_or(DEFAULT_BROWSER_UA)
    }

    pub fn effective_cookie(&self) -> Option<&str> {
        self.cookie
            .as_deref()
            .map(str::trim)
            .filter(|v| !v.is_empty())
    }

    pub fn effective_referer(&self) -> Option<&str> {
        self.referer
            .as_deref()
            .map(str::trim)
            .filter(|v| !v.is_empty())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UrlKind {
    DirectMedia,
    HlsPlaylist,
    DashPlaylist,
    HtmlOrPlayer,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProbedStreamOption {
    pub url: String,
    pub quality_label: String,
    pub resolution_height: Option<u32>,
    /// `"http"`, `"hls"`, или `"dash"`.
    pub transport: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub studio_or_audio: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub referer: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub format_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProbedAudioTrack {
    pub label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub studio: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DonorUrlProbeResult {
    pub ok: bool,
    pub expanded_url: String,
    pub player_type: String,
    pub extractor: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    pub qualities: Vec<ProbedStreamOption>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub selected_quality_index: Option<usize>,
    pub audio_tracks: Vec<ProbedAudioTrack>,
    pub detected_studios: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

impl DonorUrlProbeResult {
    fn failure(expanded_url: String, player_type: &str, extractor: &str, msg: String) -> Self {
        Self {
            ok: false,
            expanded_url,
            player_type: player_type.to_owned(),
            extractor: extractor.to_owned(),
            title: None,
            qualities: Vec::new(),
            selected_quality_index: None,
            audio_tracks: Vec::new(),
            detected_studios: Vec::new(),
            error: Some(msg),
        }
    }

    pub fn into_candidates(&self, studio: &str) -> Vec<ResolvedCandidate> {
        let mut ordered_indices: Vec<usize> = (0..self.qualities.len()).collect();
        if let Some(sel) = self.selected_quality_index
            && sel < self.qualities.len()
        {
            ordered_indices.retain(|&idx| idx != sel);
            ordered_indices.insert(0, sel);
        }
        ordered_indices
            .into_iter()
            .map(|idx| {
                let opt = &self.qualities[idx];
                let quality = match opt.resolution_height {
                    Some(h) if h >= 720 => DonorQuality::WebDl,
                    Some(_) => DonorQuality::Other,
                    None => DonorQuality::WebDl,
                };
                let transport = if opt.transport == "hls" || opt.transport == "dash" {
                    SourceTransport::Hls {
                        url: opt.url.clone(),
                        referer: opt.referer.clone(),
                    }
                } else {
                    SourceTransport::Http {
                        url: opt.url.clone(),
                        referer: opt.referer.clone(),
                    }
                };
                ResolvedCandidate {
                    provider: format!("probe:{}", self.extractor),
                    studio: studio.to_owned(),
                    quality,
                    clean: false,
                    transport,
                }
            })
            .collect()
    }
}

/// Определяет тип ссылки по пути URL (без query/fragment).
pub fn classify_url_kind(url: &str) -> UrlKind {
    let before_query = url.split(['?', '#']).next().unwrap_or(url).to_ascii_lowercase();
    if before_query.ends_with(".m3u8") || before_query.contains(".m3u8:") {
        UrlKind::HlsPlaylist
    } else if before_query.ends_with(".mpd") {
        UrlKind::DashPlaylist
    } else if [
        ".mp4", ".mkv", ".webm", ".m4a", ".aac", ".flac", ".wav", ".mp3", ".mov", ".avi", ".ts",
    ]
    .iter()
    .any(|ext| before_query.ends_with(ext))
    {
        UrlKind::DirectMedia
    } else {
        UrlKind::HtmlOrPlayer
    }
}

fn classify_content_type(ct: Option<&str>) -> Option<UrlKind> {
    let lower = ct?.split(';').next()?.trim().to_ascii_lowercase();
    if lower == "application/vnd.apple.mpegurl" || lower == "application/x-mpegurl" {
        Some(UrlKind::HlsPlaylist)
    } else if lower == "application/dash+xml" {
        Some(UrlKind::DashPlaylist)
    } else if lower.starts_with("video/") || lower.starts_with("audio/") {
        Some(UrlKind::DirectMedia)
    } else {
        None
    }
}

/// Распознаёт блокировку Cloudflare / 403 / DDoS-Guard / CAPTCHA и возвращает понятное сообщение на русском.
pub fn detect_block_reason(status: Option<u16>, server_header: Option<&str>, body: &str) -> Option<String> {
    let lower = body.to_ascii_lowercase();
    let server = server_header.unwrap_or_default().to_ascii_lowercase();

    let is_cf_challenge = lower.contains("cf-challenge")
        || lower.contains("cf-turnstile")
        || lower.contains("just a moment")
        || lower.contains("checking your browser")
        || lower.contains("__cf_chl_")
        || (server.contains("cloudflare") && matches!(status, Some(403 | 429 | 503)));

    if is_cf_challenge {
        return Some(
            "Обнаружена защита Cloudflare (нужны Cookie и User-Agent из браузера в настройках или локальный файл)."
                .to_owned(),
        );
    }

    let is_captcha = lower.contains("g-recaptcha")
        || lower.contains("h-captcha")
        || lower.contains("ddos-guard")
        || lower.contains("verify you are human")
        || lower.contains("подтвердите, что вы не робот");
    if is_captcha && (matches!(status, Some(403 | 429 | 503)) || !lower.contains("<video")) {
        return Some(
            "Обнаружена антибот-капча на сайте. Укажите актуальные Cookie / User-Agent в настройках или прикрепите локальный файл."
                .to_owned(),
        );
    }

    match status {
        Some(401) => Some(
            "Сайт требует авторизацию (HTTP 401). Укажите Cookie сессии в настройках или прикрепите локальный файл."
                .to_owned(),
        ),
        Some(403) => Some(
            "Доступ запрещён сайтом (HTTP 403 Forbidden). Попробуйте указать свои Cookie / User-Agent в настройках или выберите локальный файл."
                .to_owned(),
        ),
        Some(429) => Some(
            "Слишком много запросов к сайту (HTTP 429 Too Many Requests). Повторите попытку позже или выберите локальный файл."
                .to_owned(),
        ),
        Some(503) => Some(
            "Сайт временно недоступен или включена защита от нагрузки (HTTP 503)."
                .to_owned(),
        ),
        _ => None,
    }
}

/// Инспектирует URL (прямой файл, `HEAD`, HTML5/PlayerJS/JW/VideoJS/HLS.js/`__INITIAL_STATE__`, iframe/Kodik, `yt-dlp -J`).
pub async fn probe_donor_url(
    client: &Client,
    raw_url_or_template: &str,
    episode_number: u32,
    preferred_studio: &str,
    http_opts: &DonorHttpOptions,
    yt_dlp_bin: Option<&Path>,
) -> DonorUrlProbeResult {
    let expanded = expand_template(raw_url_or_template.trim(), episode_number, preferred_studio);
    if !expanded.starts_with("http://") && !expanded.starts_with("https://") {
        return DonorUrlProbeResult::failure(
            expanded,
            "Неверная ссылка",
            "invalid",
            "Ожидалась HTTP/HTTPS-ссылка".into(),
        );
    }

    let referer = http_opts
        .effective_referer()
        .map(str::to_owned)
        .unwrap_or_else(|| expanded.clone());

    // 1. Быстрая проверка по расширению или HTTP HEAD Content-Type (пропускаем HEAD-апгрейд для явных .html/.htm страниц).
    let mut url_kind = classify_url_kind(&expanded);
    let path_lower = expanded
        .split(['?', '#'])
        .next()
        .unwrap_or(&expanded)
        .to_ascii_lowercase();
    let explicitly_html = path_lower.ends_with(".html") || path_lower.ends_with(".htm");
    if url_kind == UrlKind::HtmlOrPlayer
        && let Ok(head) = head_probe(client, &expanded, http_opts).await
    {
        if let Some(block) = head.block_error {
            return DonorUrlProbeResult::failure(expanded, "Блокировка", "http-head", block);
        }
        if !explicitly_html
            && let Some(detected) = head.detected_kind
        {
            url_kind = detected;
        }
    }

    if url_kind != UrlKind::HtmlOrPlayer {
        let (player_type, extractor, transport, label) = match url_kind {
            UrlKind::HlsPlaylist => ("HLS-поток", "direct-hls", "hls", "HLS"),
            UrlKind::DashPlaylist => ("DASH-поток", "direct-dash", "dash", "DASH"),
            _ => ("Прямой медиафайл", "direct-url", "http", "Оригинал"),
        };
        return DonorUrlProbeResult {
            ok: true,
            expanded_url: expanded.clone(),
            player_type: player_type.to_owned(),
            extractor: extractor.to_owned(),
            title: url_filename_title(&expanded),
            qualities: vec![ProbedStreamOption {
                url: expanded,
                quality_label: label.to_owned(),
                resolution_height: None,
                transport: transport.to_owned(),
                studio_or_audio: (!preferred_studio.trim().is_empty())
                    .then(|| preferred_studio.trim().to_owned()),
                referer: http_opts.effective_referer().map(str::to_owned),
                format_id: None,
            }],
            selected_quality_index: Some(0),
            audio_tracks: if preferred_studio.trim().is_empty() {
                Vec::new()
            } else {
                vec![ProbedAudioTrack {
                    label: preferred_studio.trim().to_owned(),
                    language: Some("rus".into()),
                    studio: Some(preferred_studio.trim().to_owned()),
                }]
            },
            detected_studios: (!preferred_studio.trim().is_empty())
                .then(|| vec![preferred_studio.trim().to_owned()])
                .unwrap_or_default(),
            error: None,
        };
    }

    // 2. Прямой iframe-URL Kodik?
    if is_kodik_url(&expanded)
        && let Ok(kodik_res) = probe_kodik_embed(client, &expanded, http_opts.effective_referer(), preferred_studio, Some(episode_number)).await
        && kodik_res.ok
    {
        return kodik_res;
    }

    // 3. Загрузка HTML-страницы + проверка на антибот / статус ошибки.
    match fetch_page_html(client, &expanded, http_opts).await {
        Ok((status, server, html)) => {
            if let Some(block_msg) = detect_block_reason(Some(status), server.as_deref(), &html) {
                return DonorUrlProbeResult::failure(expanded, "Защита сайта", "blocked", block_msg);
            }
            if status >= 400 {
                return DonorUrlProbeResult::failure(
                    expanded,
                    "Ошибка HTTP",
                    "http-error",
                    format!("Сервер вернул код HTTP {status}"),
                );
            }

            let title = extract_html_title(&html);
            let parsed_html = analyze_html_players(&html, &expanded, preferred_studio);
            if !parsed_html.qualities.is_empty() {
                let selected = select_best_quality_index(&parsed_html.qualities, preferred_studio);
                return DonorUrlProbeResult {
                    ok: true,
                    expanded_url: expanded,
                    player_type: parsed_html.player_type,
                    extractor: parsed_html.extractor,
                    title,
                    qualities: parsed_html.qualities,
                    selected_quality_index: selected,
                    audio_tracks: parsed_html.audio_tracks,
                    detected_studios: parsed_html.detected_studios,
                    error: None,
                };
            }

            // 4. Встроенные <iframe> плееры (Kodik, Sibnet, Aniboom и обычные iframe).
            let mut iframe_opts = http_opts.clone();
            iframe_opts.referer = Some(expanded.clone());
            for iframe_url in extract_iframe_urls(&html, &expanded).into_iter().take(4) {
                if is_kodik_url(&iframe_url)
                    && let Ok(kodik_res) = probe_kodik_embed(
                        client,
                        &iframe_url,
                        Some(&expanded),
                        preferred_studio,
                        Some(episode_number),
                    )
                    .await
                    && kodik_res.ok
                {
                    return DonorUrlProbeResult {
                        expanded_url: expanded,
                        title: title.or(kodik_res.title),
                        ..kodik_res
                    };
                }

                if let Ok((st, srv, sub_html)) = fetch_page_html(client, &iframe_url, &iframe_opts).await {
                    if let Some(block_msg) = detect_block_reason(Some(st), srv.as_deref(), &sub_html) {
                        return DonorUrlProbeResult::failure(
                            expanded,
                            "Защита встроенного плеера",
                            "iframe-blocked",
                            block_msg,
                        );
                    }
                    if st < 400 {
                        let sub = analyze_html_players(&sub_html, &iframe_url, preferred_studio);
                        if !sub.qualities.is_empty() {
                            let label = iframe_player_label(&iframe_url).unwrap_or(sub.player_type.as_str());
                            let selected = select_best_quality_index(&sub.qualities, preferred_studio);
                            return DonorUrlProbeResult {
                                ok: true,
                                expanded_url: expanded,
                                player_type: label.to_owned(),
                                extractor: format!("iframe:{}", sub.extractor),
                                title: title.or_else(|| extract_html_title(&sub_html)),
                                qualities: sub.qualities,
                                selected_quality_index: selected,
                                audio_tracks: sub.audio_tracks,
                                detected_studios: sub.detected_studios,
                                error: None,
                            };
                        }
                    }
                }
            }

            // 5. Fallback на yt-dlp -J для JS/динамических хостингов (Sibnet/VK/Rutube/др.).
            match probe_via_yt_dlp_json(&expanded, preferred_studio, &referer, http_opts, yt_dlp_bin).await {
                Ok(yt_probe) if yt_probe.ok => return yt_probe,
                Ok(yt_fail) if yt_fail.error.as_deref().is_some_and(|e| e.contains("Cloudflare") || e.contains("403")) => {
                    return yt_fail;
                }
                Err(err) => {
                    let msg = format!("{err:#}");
                    if let Some(block) = detect_block_reason(None, None, &msg) {
                        return DonorUrlProbeResult::failure(expanded, "Защита сайта", "yt-dlp", block);
                    }
                }
                Ok(_) => {}
            }

            DonorUrlProbeResult::failure(
                expanded,
                "Не найден",
                "no-player",
                "Плеер на странице не найден (не обнаружены теги <video>, конфиги PlayerJS/JW/HLS и iframe-плееры)".into(),
            )
        }
        Err(err) => {
            // Сеть или нестандартный протокол — попробуем yt-dlp -J перед сдачей.
            if let Ok(yt_probe) =
                probe_via_yt_dlp_json(&expanded, preferred_studio, &referer, http_opts, yt_dlp_bin).await
                && yt_probe.ok
            {
                return yt_probe;
            }
            DonorUrlProbeResult::failure(
                expanded,
                "Ошибка сети",
                "network-error",
                format!("Не удалось загрузить страницу: {err:#}"),
            )
        }
    }
}

/// Обратная совместимость с ранним API `extract_candidates_from_url`.
pub async fn extract_candidates_from_url(
    client: &Client,
    raw_url_or_template: &str,
    episode_number: u32,
    studio: &str,
    http_opts: &DonorHttpOptions,
    yt_dlp_bin: Option<&Path>,
) -> Result<Vec<ResolvedCandidate>> {
    let probe = probe_donor_url(
        client,
        raw_url_or_template,
        episode_number,
        studio,
        http_opts,
        yt_dlp_bin,
    )
    .await;
    if !probe.ok {
        bail!(
            "{}",
            probe
                .error
                .unwrap_or_else(|| "Не удалось извлечь поток по указанной ссылке".into())
        );
    }
    Ok(probe.into_candidates(studio))
}

struct HtmlPlayerParse {
    player_type: String,
    extractor: String,
    qualities: Vec<ProbedStreamOption>,
    audio_tracks: Vec<ProbedAudioTrack>,
    detected_studios: Vec<String>,
}

fn analyze_html_players(html: &str, base_url: &str, preferred_studio: &str) -> HtmlPlayerParse {
    let mut ranked: Vec<(i32, ProbedStreamOption)> = Vec::new();
    let mut seen_urls = HashSet::new();
    let mut player_type = String::new();
    let mut extractor = String::new();
    let mut studios_found = BTreeSet::new();
    let mut tracks = Vec::new();

    let mut push_opt = |opt: ProbedStreamOption, score: i32| {
        if !seen_urls.insert(opt.url.clone()) {
            return;
        }
        if let Some(st) = &opt.studio_or_audio {
            studios_found.insert(st.clone());
        }
        ranked.push((score, opt));
    };

    // A) HTML5 `<source>` / `<video>` теги.
    let mut html5_found = false;
    for tag_name in ["<source", "<video"] {
        for chunk in html.split(tag_name).skip(1) {
            let Some(end) = chunk.find('>') else {
                continue;
            };
            let attrs = &chunk[..end];
            let Some(src) = extract_attr(attrs, "src")
                .or_else(|| extract_attr(attrs, "data-src"))
                .or_else(|| extract_attr(attrs, "data-file"))
            else {
                continue;
            };
            let Some(resolved) = resolve_url(base_url, &src) else {
                continue;
            };
            html5_found = true;
            let res_hint = extract_attr(attrs, "res")
                .or_else(|| extract_attr(attrs, "data-res"))
                .or_else(|| extract_attr(attrs, "size"));
            let label_hint = extract_attr(attrs, "label").or_else(|| extract_attr(attrs, "title"));
            let combined_hint = format!(
                "{} {} {}",
                res_hint.as_deref().unwrap_or(""),
                label_hint.as_deref().unwrap_or(""),
                resolved
            );
            let height = parse_resolution_height(&combined_hint);
            let quality_label = label_hint
                .clone()
                .filter(|l| !l.trim().is_empty())
                .or_else(|| height.map(|h| format!("{h}p")))
                .unwrap_or_else(|| "Авто".into());
            let transport = transport_name_for_url(&resolved).to_owned();
            let studio_or_audio = detect_russian_or_studio_label(&combined_hint);
            if let Some(label) = studio_or_audio.clone() {
                tracks.push(ProbedAudioTrack {
                    label: label.clone(),
                    language: Some("rus".into()),
                    studio: Some(label),
                });
            }
            push_opt(
                ProbedStreamOption {
                    url: resolved,
                    quality_label,
                    resolution_height: height,
                    transport,
                    studio_or_audio,
                    referer: Some(base_url.to_owned()),
                    format_id: None,
                },
                score_media_url(&combined_hint, preferred_studio, 130),
            );
        }
    }
    if html5_found {
        player_type = "HTML5-плеер".into();
        extractor = "html5".into();
    }

    // B) PlayerJS конфиги (`new Playerjs({... file: "[720p]https://...,[1080p]https://..." })`).
    let unescaped = html.replace("\\/", "/");
    let lower_html = unescaped.to_ascii_lowercase();
    if lower_html.contains("playerjs") {
        let pj = parse_playerjs_options(&unescaped, base_url, preferred_studio);
        if !pj.is_empty() && player_type.is_empty() {
            player_type = "PlayerJS".into();
            extractor = "playerjs".into();
        }
        for (opt, sc) in pj {
            push_opt(opt, sc);
        }
    }

    // C) JW Player (`jwplayer(...).setup`), Video.js, HLS.js, `window.__INITIAL_STATE__` и др. скрипты.
    for candidate_raw in scan_embedded_media_urls(&unescaped) {
        let Some(resolved) = resolve_url(base_url, &candidate_raw) else {
            continue;
        };
        let height = parse_resolution_height(&resolved);
        let transport = transport_name_for_url(&resolved).to_owned();
        let label = height
            .map(|h| format!("{h}p"))
            .unwrap_or_else(|| if transport == "hls" { "HLS".into() } else { "Поток".into() });
        let base_score = if transport == "hls" { 98 } else { 105 };
        push_opt(
            ProbedStreamOption {
                url: resolved.clone(),
                quality_label: label,
                resolution_height: height,
                transport,
                studio_or_audio: detect_russian_or_studio_label(&resolved),
                referer: Some(base_url.to_owned()),
                format_id: None,
            },
            score_media_url(&resolved, preferred_studio, base_score),
        );
    }

    if player_type.is_empty() && !ranked.is_empty() {
        if lower_html.contains("jwplayer") {
            player_type = "JW Player".into();
            extractor = "jwplayer".into();
        } else if lower_html.contains("hls.loadsource") || lower_html.contains("new hls") {
            player_type = "HLS.js-плеер".into();
            extractor = "hlsjs".into();
        } else if lower_html.contains("videojs") {
            player_type = "Video.js".into();
            extractor = "videojs".into();
        } else if lower_html.contains("__initial_state__") || lower_html.contains("__nuxt__") {
            player_type = "JS-конфиг плеера".into();
            extractor = "js-state".into();
        } else {
            player_type = "Встроенный поток".into();
            extractor = "inline-script".into();
        }
    }

    ranked.sort_by_key(|(sc, opt)| std::cmp::Reverse((*sc, opt.resolution_height.unwrap_or(0))));
    let qualities: Vec<ProbedStreamOption> = ranked.into_iter().map(|(_, o)| o).collect();
    if tracks.is_empty() && !studios_found.is_empty() {
        for s in &studios_found {
            tracks.push(ProbedAudioTrack {
                label: s.clone(),
                language: Some("rus".into()),
                studio: Some(s.clone()),
            });
        }
    }
    HtmlPlayerParse {
        player_type,
        extractor,
        qualities,
        audio_tracks: tracks,
        detected_studios: studios_found.into_iter().collect(),
    }
}

/// Обратная совместимость: извлекает список `ResolvedCandidate` из HTML.
pub fn extract_candidates_from_html(
    html: &str,
    base_url: &str,
    studio: &str,
) -> Vec<ResolvedCandidate> {
    let parsed = analyze_html_players(html, base_url, studio);
    let probe = DonorUrlProbeResult {
        ok: !parsed.qualities.is_empty(),
        expanded_url: base_url.to_owned(),
        player_type: parsed.player_type,
        extractor: parsed.extractor,
        title: None,
        qualities: parsed.qualities,
        selected_quality_index: Some(0),
        audio_tracks: parsed.audio_tracks,
        detected_studios: parsed.detected_studios,
        error: None,
    };
    probe.into_candidates(studio)
}

fn parse_playerjs_options(
    html: &str,
    base_url: &str,
    preferred_studio: &str,
) -> Vec<(ProbedStreamOption, i32)> {
    let mut out = Vec::new();
    // Формат PlayerJS: `[720p]https://cdn/720.mp4,[1080p]https://cdn/1080.mp4`
    let mut rest = html;
    while let Some(open) = rest.find('[') {
        let after_open = &rest[open + 1..];
        let Some(close) = after_open.find(']') else {
            break;
        };
        let label = after_open[..close].trim();
        let after_close = &after_open[close + 1..];
        let is_quality_tag = !label.is_empty()
            && label.len() <= 24
            && (after_close.starts_with("http://")
                || after_close.starts_with("https://")
                || after_close.starts_with("//")
                || after_close.starts_with('/'));
        if is_quality_tag {
            let end_url = after_close
                .find([',', '"', '\'', ' ', '<', '\n', '\r', '}'])
                .unwrap_or(after_close.len());
            let raw_url = &after_close[..end_url];
            if let Some(resolved) = resolve_url(base_url, raw_url) {
                let height = parse_resolution_height(label).or_else(|| parse_resolution_height(&resolved));
                let transport = transport_name_for_url(&resolved).to_owned();
                let sc = score_media_url(&format!("{label} {resolved}"), preferred_studio, 140);
                out.push((
                    ProbedStreamOption {
                        url: resolved,
                        quality_label: label.to_owned(),
                        resolution_height: height,
                        transport,
                        studio_or_audio: detect_russian_or_studio_label(label),
                        referer: Some(base_url.to_owned()),
                        format_id: None,
                    },
                    sc,
                ));
            }
        }
        rest = after_close;
    }
    out
}

async fn probe_kodik_embed(
    client: &Client,
    kodik_url: &str,
    referer: Option<&str>,
    preferred_studio: &str,
    episode_number: Option<u32>,
) -> Result<DonorUrlProbeResult> {
    let kodik = adapters::probe_kodik_iframe(client, kodik_url, referer, preferred_studio, episode_number).await?;
    if kodik.streams.is_empty() {
        return Ok(DonorUrlProbeResult::failure(
            kodik_url.to_owned(),
            "Kodik",
            "kodik",
            "Плеер Kodik не вернул видеопотоки".into(),
        ));
    }
    let qualities: Vec<ProbedStreamOption> = kodik
        .streams
        .into_iter()
        .map(|(q_label, stream_url)| ProbedStreamOption {
            url: stream_url,
            resolution_height: parse_resolution_height(&q_label),
            quality_label: q_label,
            transport: "hls".into(),
            studio_or_audio: kodik.translations.first().cloned(),
            referer: Some("https://kodikplayer.com/".into()),
            format_id: None,
        })
        .collect();
    let audio_tracks: Vec<ProbedAudioTrack> = kodik
        .translations
        .iter()
        .map(|t| ProbedAudioTrack {
            label: t.clone(),
            language: Some("rus".into()),
            studio: Some(t.clone()),
        })
        .collect();
    Ok(DonorUrlProbeResult {
        ok: true,
        expanded_url: kodik_url.to_owned(),
        player_type: "Kodik".into(),
        extractor: "kodik".into(),
        title: None,
        selected_quality_index: select_best_quality_index(&qualities, preferred_studio),
        qualities,
        audio_tracks,
        detected_studios: kodik.translations,
        error: None,
    })
}

async fn probe_via_yt_dlp_json(
    url: &str,
    preferred_studio: &str,
    referer: &str,
    opts: &DonorHttpOptions,
    yt_dlp_bin: Option<&Path>,
) -> Result<DonorUrlProbeResult> {
    #[derive(Deserialize)]
    struct YtDlpDump {
        extractor: Option<String>,
        extractor_key: Option<String>,
        title: Option<String>,
        #[serde(default)]
        formats: Vec<YtDlpFormat>,
        url: Option<String>,
    }
    #[derive(Deserialize)]
    struct YtDlpFormat {
        format_id: Option<String>,
        url: Option<String>,
        ext: Option<String>,
        height: Option<u32>,
        format_note: Option<String>,
        vcodec: Option<String>,
        acodec: Option<String>,
        language: Option<String>,
        protocol: Option<String>,
    }

    let bin = resolve_yt_dlp_binary(yt_dlp_bin);
    let mut cmd = Command::new(&bin);
    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000);
    cmd.args([
        "-J",
        "--no-warnings",
        "--no-playlist",
        "--user-agent",
        opts.effective_user_agent(),
        "--referer",
        opts.effective_referer().unwrap_or(referer),
    ]);
    if let Some(cookie) = opts.effective_cookie() {
        cmd.args(["--add-header", &format!("Cookie:{cookie}")]);
    }
    cmd.arg(url)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);

    let output = tokio::time::timeout(Duration::from_secs(25), cmd.output()).await??;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_owned();
        if let Some(block) = detect_block_reason(None, None, &stderr) {
            return Ok(DonorUrlProbeResult::failure(url.to_owned(), "yt-dlp", "yt-dlp", block));
        }
        bail!("yt-dlp -J exited with {}: {stderr}", output.status);
    }

    let dump: YtDlpDump = serde_json::from_slice(&output.stdout)?;
    let extractor = dump
        .extractor_key
        .or(dump.extractor)
        .unwrap_or_else(|| "generic".into());
    let mut qualities = Vec::new();
    let mut audio_tracks = Vec::new();
    let mut seen_urls = HashSet::new();

    for f in dump.formats {
        let Some(f_url) = f.url.filter(|u| u.starts_with("http")) else {
            continue;
        };
        let has_audio = f.acodec.as_deref() != Some("none");
        let has_video = f.vcodec.as_deref() != Some("none");
        if !has_audio {
            continue;
        }
        if !seen_urls.insert(f_url.clone()) {
            continue;
        }
        let is_hls = f.protocol.as_deref().is_some_and(|p| p.contains("m3u8"))
            || f_url.contains(".m3u8");
        let quality_label = match (f.height, f.format_note.as_deref()) {
            (Some(h), Some(note)) => format!("{h}p ({note})"),
            (Some(h), None) => format!("{h}p"),
            (None, Some(note)) => note.to_owned(),
            (None, None) => f.ext.clone().unwrap_or_else(|| "Поток".into()),
        };
        if !has_video {
            audio_tracks.push(ProbedAudioTrack {
                label: quality_label.clone(),
                language: f.language.clone(),
                studio: detect_russian_or_studio_label(&quality_label),
            });
        }
        qualities.push(ProbedStreamOption {
            url: f_url,
            quality_label,
            resolution_height: f.height,
            transport: if is_hls { "hls".into() } else { "http".into() },
            studio_or_audio: f.language,
            referer: Some(referer.to_owned()),
            format_id: f.format_id,
        });
    }

    if qualities.is_empty()
        && let Some(direct) = dump.url.filter(|u| u.starts_with("http"))
    {
        qualities.push(ProbedStreamOption {
            url: direct.clone(),
            quality_label: "Лучшее качество".into(),
            resolution_height: None,
            transport: transport_name_for_url(&direct).to_owned(),
            studio_or_audio: None,
            referer: Some(referer.to_owned()),
            format_id: None,
        });
    }

    if qualities.is_empty() {
        return Ok(DonorUrlProbeResult::failure(
            url.to_owned(),
            &format!("yt-dlp ({extractor})"),
            &extractor,
            "yt-dlp не обнаружил потоков со звуковой дорожкой".into(),
        ));
    }

    qualities.sort_by_key(|q| std::cmp::Reverse(q.resolution_height.unwrap_or(0)));
    Ok(DonorUrlProbeResult {
        ok: true,
        expanded_url: url.to_owned(),
        player_type: format!("yt-dlp ({extractor})"),
        extractor,
        title: dump.title,
        selected_quality_index: select_best_quality_index(&qualities, preferred_studio),
        qualities,
        audio_tracks,
        detected_studios: Vec::new(),
        error: None,
    })
}

struct HeadProbe {
    detected_kind: Option<UrlKind>,
    block_error: Option<String>,
}

async fn head_probe(client: &Client, url: &str, opts: &DonorHttpOptions) -> Result<HeadProbe> {
    let mut req = client.head(url).header("User-Agent", opts.effective_user_agent());
    if let Some(referer) = opts.effective_referer() {
        req = req.header("Referer", referer);
    }
    if let Some(cookie) = opts.effective_cookie() {
        req = req.header("Cookie", cookie);
    }
    let resp = req.send().await?;
    let status = resp.status().as_u16();
    let server = resp.headers().get("server").and_then(|v| v.to_str().ok());
    let ct = resp.headers().get("content-type").and_then(|v| v.to_str().ok());
    if matches!(status, 401 | 403 | 429 | 503) && server.is_some_and(|s| s.to_ascii_lowercase().contains("cloudflare")) {
        return Ok(HeadProbe {
            detected_kind: None,
            block_error: detect_block_reason(Some(status), server, ""),
        });
    }
    Ok(HeadProbe {
        detected_kind: classify_content_type(ct),
        block_error: None,
    })
}

/// Извлекает URL встроенных `<iframe>` плееров (для одношагового fallback-перехода).
pub fn extract_iframe_urls(html: &str, base_url: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for chunk in html.split("<iframe").skip(1) {
        let Some(end) = chunk.find('>') else {
            continue;
        };
        let attrs = &chunk[..end];
        let Some(src) = extract_attr(attrs, "src").or_else(|| extract_attr(attrs, "data-src"))
        else {
            continue;
        };
        let Some(abs) = resolve_url(base_url, &src) else {
            continue;
        };
        if seen.insert(abs.clone()) {
            out.push(abs);
        }
    }
    out
}

async fn fetch_page_html(
    client: &Client,
    url: &str,
    opts: &DonorHttpOptions,
) -> Result<(u16, Option<String>, String)> {
    let mut req = client
        .get(url)
        .header("User-Agent", opts.effective_user_agent())
        .header("Accept", "text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8")
        .header("Accept-Language", "ru-RU,ru;q=0.9,en;q=0.7");
    if let Some(referer) = opts.effective_referer() {
        req = req.header("Referer", referer);
    }
    if let Some(cookie) = opts.effective_cookie() {
        req = req.header("Cookie", cookie);
    }
    let resp = req.send().await?;
    let status = resp.status().as_u16();
    let server = resp
        .headers()
        .get("server")
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned);
    let body = resp.text().await.unwrap_or_default();
    Ok((status, server, body))
}

fn resolve_yt_dlp_binary(explicit: Option<&Path>) -> PathBuf {
    if let Some(path) = explicit.filter(|p| !p.as_os_str().is_empty()) {
        return path.to_path_buf();
    }
    if let Ok(env_path) = std::env::var("ONEPACE_YTDLP_PATH")
        && !env_path.trim().is_empty()
    {
        return PathBuf::from(env_path.trim());
    }
    PathBuf::from("yt-dlp")
}

fn extract_attr(attrs: &str, name: &str) -> Option<String> {
    for quote in ['"', '\''] {
        let needle = format!("{name}={quote}");
        if let Some(start) = attrs.find(&needle) {
            let rest = &attrs[start + needle.len()..];
            if let Some(end) = rest.find(quote) {
                return Some(rest[..end].trim().replace("&amp;", "&"));
            }
        }
    }
    None
}

fn scan_embedded_media_urls(html: &str) -> Vec<String> {
    let mut urls = Vec::new();
    for quote in ['"', '\''] {
        for part in html.split(quote) {
            let trimmed = part.trim();
            if !(trimmed.starts_with("http://")
                || trimmed.starts_with("https://")
                || trimmed.starts_with("//")
                || trimmed.starts_with('/'))
            {
                continue;
            }
            if trimmed.contains(['<', '>', ' ', '\n', '\r']) {
                continue;
            }
            let lower_path = trimmed.split(['?', '#']).next().unwrap_or(trimmed).to_ascii_lowercase();
            if lower_path.ends_with(".m3u8")
                || lower_path.ends_with(".mpd")
                || lower_path.ends_with(".mp4")
                || lower_path.ends_with(".mkv")
                || lower_path.ends_with(".webm")
                || lower_path.ends_with(".m4a")
                || lower_path.ends_with(".mp3")
            {
                urls.push(trimmed.replace("&amp;", "&"));
            }
        }
    }
    urls
}

fn resolve_url(base_url: &str, raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.starts_with("data:")
        || trimmed.starts_with("blob:")
        || trimmed.starts_with('#')
    {
        return None;
    }
    if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        return Some(trimmed.to_owned());
    }
    let scheme_end = base_url.find("://")?;
    let scheme = &base_url[..scheme_end];
    if trimmed.starts_with("//") {
        return Some(format!("{scheme}:{trimmed}"));
    }
    let after_scheme = &base_url[scheme_end + 3..];
    let host_end = after_scheme
        .find(['/', '?', '#'])
        .map_or(base_url.len(), |idx| scheme_end + 3 + idx);
    let origin = &base_url[..host_end];
    if trimmed.starts_with('/') {
        return Some(format!("{origin}{trimmed}"));
    }
    let base_no_query = base_url.split(['?', '#']).next().unwrap_or(base_url);
    let dir = match base_no_query.rfind('/') {
        Some(pos) if pos >= scheme_end + 3 => &base_no_query[..=pos],
        _ => return Some(format!("{origin}/{trimmed}")),
    };
    Some(format!("{dir}{trimmed}"))
}

fn transport_name_for_url(url: &str) -> &'static str {
    match classify_url_kind(url) {
        UrlKind::HlsPlaylist => "hls",
        UrlKind::DashPlaylist => "dash",
        _ => "http",
    }
}

fn parse_resolution_height(text: &str) -> Option<u32> {
    for h in [2160u32, 1080, 720, 480, 360, 240] {
        if text.contains(&format!("{h}p")) || text.contains(&format!("{h}.")) || text.trim() == h.to_string() {
            return Some(h);
        }
    }
    None
}

fn detect_russian_or_studio_label(hint: &str) -> Option<String> {
    let lower = hint.to_ascii_lowercase();
    for (needle, label) in [
        ("shachiburi", "Shachiburi"),
        ("шачибури", "Shachiburi"),
        ("anilibria", "AniLibria"),
        ("animedia", "AniMedia"),
        ("persona99", "Persona99"),
        ("опурус", "Опурус"),
        ("oprus", "Опурус"),
        ("студийная банда", "Студийная Банда"),
        ("2x2", "2x2"),
        ("anidub", "AniDUB"),
    ] {
        if lower.contains(needle) || hint.contains(needle) {
            return Some(label.to_owned());
        }
    }
    if lower.contains("rus") || hint.contains("Рус") || hint.contains("русс") || hint.contains("озвуч") {
        return Some("Русская озвучка".to_owned());
    }
    None
}

fn select_best_quality_index(qualities: &[ProbedStreamOption], preferred_studio: &str) -> Option<usize> {
    if qualities.is_empty() {
        return None;
    }
    let want = preferred_studio.trim().to_ascii_lowercase();
    let best = qualities
        .iter()
        .enumerate()
        .max_by_key(|(_, opt)| {
            let studio_hit = !want.is_empty()
                && opt
                    .studio_or_audio
                    .as_deref()
                    .is_some_and(|s| s.to_ascii_lowercase().contains(&want));
            let height = opt.resolution_height.unwrap_or(0);
            (studio_hit, height)
        })
        .map(|(idx, _)| idx);
    best.or(Some(0))
}

fn is_kodik_url(url: &str) -> bool {
    let lower = url.to_ascii_lowercase();
    lower.contains("kodikplayer.") || lower.contains("kodik.")
}

fn iframe_player_label(url: &str) -> Option<&'static str> {
    let lower = url.to_ascii_lowercase();
    if is_kodik_url(&lower) {
        Some("Kodik")
    } else if lower.contains("sibnet") {
        Some("Sibnet")
    } else if lower.contains("aniboom") {
        Some("Aniboom")
    } else {
        None
    }
}

fn extract_html_title(html: &str) -> Option<String> {
    let lower = html.to_ascii_lowercase();
    let start = lower.find("<title>")? + 7;
    let end = lower[start..].find("</title>")?;
    let title = html[start..start + end].trim();
    (!title.is_empty()).then(|| title.to_owned())
}

fn url_filename_title(url: &str) -> Option<String> {
    let path = url.split(['?', '#']).next()?;
    let name = path.rsplit('/').next()?.trim();
    (!name.is_empty()).then(|| name.to_owned())
}

fn score_media_url(hint: &str, studio: &str, base: i32) -> i32 {
    let lower = hint.to_ascii_lowercase();
    let mut score = base;
    if lower.contains("1080") {
        score += 40;
    } else if lower.contains("720") {
        score += 30;
    } else if lower.contains("480") {
        score += 15;
    } else if lower.contains("360") {
        score += 5;
    }
    if lower.contains("rus")
        || lower.contains("russian")
        || hint.contains("русс")
        || hint.contains("озвуч")
        || lower.contains("dub")
    {
        score += 35;
    }
    let studio_lower = studio.trim().to_ascii_lowercase();
    if !studio_lower.is_empty() && lower.contains(&studio_lower) {
        score += 25;
    }
    if lower.contains("trailer") || lower.contains("preview") || lower.contains("thumb") {
        score -= 80;
    }
    score
}
