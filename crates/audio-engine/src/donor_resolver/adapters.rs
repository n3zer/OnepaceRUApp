//! Адаптеры автоматического поиска и извлечения потоков для студий озвучки One Piece.

use std::{
    collections::{BTreeMap, HashMap},
    future::Future,
    pin::Pin,
};

use anyhow::{Context, Result, bail};
use reqwest::Client;
use serde::Deserialize;
use tokio::sync::Mutex;

use super::{
    DonorQuality, ResolveContext, ResolvedCandidate, SourceTransport, StudioAdapter,
    StudioSupportMode, studio_matches,
};

const KODIK_HUB_URL: &str =
    "https://kodikplayer.com/serial/20444/d795c8b93855e1cb2dd3f96c3e45133d/720p";
const KODIK_REFERER: &str = "https://my.animespirit.ru/";
const ANILIBERTY_SEARCH_URL: &str =
    "https://aniliberty.top/api/v1/anime/catalog/releases?f[search]=One%20Piece&limit=10";
const SMOTRET_ANIME_SERIES_URL: &str = "https://smotret-anime.com/api/series?myAnimeListId=21";
const OPRUS_WP_SEARCH_URL: &str = "https://oprus.online/wp-json/wp/v2/posts";
const ANIMESPIRIT_SHACHIBURI_URL: &str =
    "https://my.animespirit.ru/anime/rs/series-rus/11971-one-piece-van-pis-odnim-kuskom.html";
const ANIMESPIRIT_MAIN_URL: &str =
    "https://my.animespirit.ru/anime/rs/series-rus/7948-one-piece-van-pis-odnim-kuskom.html";
const ANIDUB_SEARCH_URL: &str =
    "https://anidub.life/index.php?do=search&subaction=search&story=One+Piece";
const JAM_CLUB_OP_URL: &str = "https://jam-club.tv/1229-van-pis-d2.html";

/// Возвращает набор модульных адаптеров в порядке приоритета.
pub fn default_adapters() -> Vec<Box<dyn StudioAdapter>> {
    vec![
        Box::new(AniLibertyAdapter::new()),
        Box::new(KodikAdapter::new()),
        Box::new(OprusSiteAdapter::new()),
        Box::new(AnimeSpiritAdapter::new()),
        Box::new(AniDubAdapter::new()),
        Box::new(JamClubAdapter::new()),
    ]
}

// ============================================================================
// 1. AniLiberty / AniLibria API v1
// ============================================================================

pub struct AniLibertyAdapter {
    cache: Mutex<Option<BTreeMap<u32, AniLibertyEpisodeEntry>>>,
}

#[derive(Clone)]
struct AniLibertyEpisodeEntry {
    hls_urls: Vec<String>,
    magnet: Option<String>,
    filename_hint: Option<String>,
}

#[derive(Deserialize)]
struct AniLibertyCatalog {
    #[serde(default)]
    data: Vec<AniLibertyReleaseSummary>,
}

#[derive(Deserialize)]
struct AniLibertyReleaseSummary {
    id: u64,
    #[serde(default)]
    alias: String,
}

#[derive(Deserialize)]
struct AniLibertyReleaseDetail {
    #[serde(default)]
    episodes: Vec<AniLibertyEpisode>,
    #[serde(default)]
    torrents: Vec<AniLibertyTorrent>,
}

#[derive(Deserialize)]
struct AniLibertyEpisode {
    #[serde(default)]
    ordinal: Option<f64>,
    #[serde(default)]
    hls_1080: Option<String>,
    #[serde(default)]
    hls_720: Option<String>,
    #[serde(default)]
    hls_480: Option<String>,
}

#[derive(Deserialize)]
struct AniLibertyTorrent {
    #[serde(default)]
    magnet: Option<String>,
    #[serde(default)]
    seeders: u64,
}

impl AniLibertyAdapter {
    pub fn new() -> Self {
        Self {
            cache: Mutex::new(None),
        }
    }

    async fn load_index(&self, client: &Client) -> Result<BTreeMap<u32, AniLibertyEpisodeEntry>> {
        if let Some(cached) = self.cache.lock().await.clone() {
            return Ok(cached);
        }
        let catalog_text = client
            .get(ANILIBERTY_SEARCH_URL)
            .send()
            .await?
            .error_for_status()?
            .text()
            .await?;
        let catalog: AniLibertyCatalog =
            serde_json::from_str(&catalog_text).context("Invalid AniLiberty catalog JSON")?;

        let mut map = BTreeMap::new();
        for summary in catalog.data {
            if !summary.alias.contains("one-piece") {
                continue;
            }
            let detail_url = format!(
                "https://aniliberty.top/api/v1/anime/releases/{}",
                summary.id
            );
            let Ok(resp) = client.get(&detail_url).send().await else {
                continue;
            };
            let Ok(resp) = resp.error_for_status() else {
                continue;
            };
            let Ok(detail_text) = resp.text().await else {
                continue;
            };
            let Ok(detail) = serde_json::from_str::<AniLibertyReleaseDetail>(&detail_text) else {
                continue;
            };
            let best_magnet = detail
                .torrents
                .into_iter()
                .filter(|t| t.magnet.as_deref().is_some_and(|m| m.starts_with("magnet:")))
                .max_by_key(|t| t.seeders)
                .and_then(|t| t.magnet);

            for ep in detail.episodes {
                let Some(ord) = ep.ordinal else { continue };
                if ord <= 0.0 || ord.fract() != 0.0 {
                    continue;
                }
                let ep_num = ord as u32;
                let mut hls_urls = Vec::new();
                for url in [ep.hls_1080, ep.hls_720, ep.hls_480].into_iter().flatten() {
                    if !url.trim().is_empty() {
                        hls_urls.push(url);
                    }
                }
                if hls_urls.is_empty() && best_magnet.is_none() {
                    continue;
                }
                map.entry(ep_num).or_insert_with(|| AniLibertyEpisodeEntry {
                    hls_urls,
                    magnet: best_magnet.clone(),
                    filename_hint: Some(format!("One_Piece_{ep_num:03}")),
                });
            }
        }
        *self.cache.lock().await = Some(map.clone());
        Ok(map)
    }
}

impl StudioAdapter for AniLibertyAdapter {
    fn id(&self) -> &'static str {
        "aniliberty"
    }

    fn supported_studios(&self) -> &'static [&'static str] {
        &["AniLibria", "AniLiberty"]
    }

    fn mode(&self) -> StudioSupportMode {
        StudioSupportMode::AutoSite
    }

    fn resolve<'a>(
        &'a self,
        ctx: &'a ResolveContext<'a>,
        episode_number: u32,
        studio: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<Vec<ResolvedCandidate>>> + Send + 'a>> {
        Box::pin(async move {
            let index = self.load_index(ctx.client).await?;
            let Some(entry) = index.get(&episode_number) else {
                return Ok(Vec::new());
            };
            let mut out = Vec::new();
            for url in &entry.hls_urls {
                out.push(ResolvedCandidate {
                    provider: "aniliberty".into(),
                    studio: studio.to_owned(),
                    quality: DonorQuality::WebDl,
                    clean: false,
                    transport: SourceTransport::Hls {
                        url: url.clone(),
                        referer: None,
                    },
                });
            }
            if let Some(magnet) = &entry.magnet {
                out.push(ResolvedCandidate {
                    provider: "aniliberty-torrent".into(),
                    studio: studio.to_owned(),
                    quality: DonorQuality::WebDl,
                    clean: false,
                    transport: SourceTransport::Torrent {
                        url: magnet.clone(),
                        torrent_file: entry.filename_hint.clone(),
                    },
                });
            }
            Ok(out)
        })
    }
}

// ============================================================================
// 2. Kodik Multi-Studio Adapter + Smotret-Anime Cross-Credit Verification
// ============================================================================

#[derive(Clone, Debug)]
struct KodikTranslationMeta {
    id: String,
    media_type: String,
    media_id: String,
    media_hash: String,
    title: String,
}

#[derive(Clone, Debug)]
struct KodikEpisodeRef {
    seria_id: String,
    seria_hash: String,
}

pub struct KodikAdapter {
    hub_cache: Mutex<Option<Vec<KodikTranslationMeta>>>,
    episodes_cache: Mutex<HashMap<String, HashMap<u32, KodikEpisodeRef>>>,
    smotret_series_cache: Mutex<Option<HashMap<u32, u64>>>,
    smotret_ep_cache: Mutex<HashMap<u64, Vec<String>>>,
}

impl KodikAdapter {
    pub fn new() -> Self {
        Self {
            hub_cache: Mutex::new(None),
            episodes_cache: Mutex::new(HashMap::new()),
            smotret_series_cache: Mutex::new(None),
            smotret_ep_cache: Mutex::new(HashMap::new()),
        }
    }

    async fn load_translations(&self, client: &Client) -> Result<Vec<KodikTranslationMeta>> {
        if let Some(cached) = self.hub_cache.lock().await.clone() {
            return Ok(cached);
        }
        let html = fetch_text(client, KODIK_HUB_URL, Some(KODIK_REFERER)).await?;
        let parsed = parse_kodik_translations(&html);
        if parsed.is_empty() {
            bail!("Kodik hub returned no translations");
        }
        *self.hub_cache.lock().await = Some(parsed.clone());
        Ok(parsed)
    }

    async fn load_episode_map(
        &self,
        client: &Client,
        tr: &KodikTranslationMeta,
    ) -> Result<HashMap<u32, KodikEpisodeRef>> {
        if let Some(cached) = self.episodes_cache.lock().await.get(&tr.id).cloned() {
            return Ok(cached);
        }
        let url = format!(
            "https://kodikplayer.com/{}/{}/{}/720p?only_translations={}",
            tr.media_type, tr.media_id, tr.media_hash, tr.id
        );
        let html = fetch_text(client, &url, Some(KODIK_REFERER)).await?;
        let map = parse_kodik_episode_options(&html);
        self.episodes_cache
            .lock()
            .await
            .insert(tr.id.clone(), map.clone());
        Ok(map)
    }

    async fn smotret_episode_credits(
        &self,
        client: &Client,
        episode_number: u32,
    ) -> Result<Vec<String>> {
        let ep_id = {
            let mut guard = self.smotret_series_cache.lock().await;
            if guard.is_none() {
                let body = fetch_text(client, SMOTRET_ANIME_SERIES_URL, None).await?;
                let parsed: SmotretSeriesResp = serde_json::from_str(&body)?;
                let mut map = HashMap::new();
                if let Some(series) = parsed.data.into_iter().next() {
                    for ep in series.episodes {
                        let num = ep.episode_int.and_then(|v| match v {
                            serde_json::Value::Number(n) => n.as_u64().and_then(|x| u32::try_from(x).ok()),
                            serde_json::Value::String(s) => s.trim().parse::<u32>().ok(),
                            _ => None,
                        });
                        if let Some(num) = num {
                            map.entry(num).or_insert(ep.id);
                        }
                    }
                }
                *guard = Some(map);
            }
            guard.as_ref().and_then(|m| m.get(&episode_number).copied())
        };
        let Some(ep_id) = ep_id else {
            return Ok(Vec::new());
        };
        if let Some(cached) = self.smotret_ep_cache.lock().await.get(&ep_id).cloned() {
            return Ok(cached);
        }
        let url = format!("https://smotret-anime.com/api/episodes/{ep_id}");
        let body = fetch_text(client, &url, None).await?;
        let parsed: SmotretEpisodeResp = serde_json::from_str(&body)?;
        let mut credits = Vec::new();
        for tr in parsed.data.translations {
            if tr.kind.as_deref() == Some("voiceRu") {
                if let Some(summary) = tr.authors_summary {
                    credits.push(summary);
                }
                credits.extend(tr.authors_list);
            }
        }
        self.smotret_ep_cache
            .lock()
            .await
            .insert(ep_id, credits.clone());
        Ok(credits)
    }
}

#[derive(Debug, Clone)]
pub(super) struct KodikIframeProbe {
    pub translations: Vec<String>,
    pub streams: Vec<(String, String)>,
}

/// Извлекает качества и переводы со страницы встроенного плеера Kodik (`seria` или `serial`).
pub(super) async fn probe_kodik_iframe(
    client: &Client,
    kodik_url: &str,
    referer: Option<&str>,
    preferred_studio: &str,
    episode_number: Option<u32>,
) -> Result<KodikIframeProbe> {
    let html = fetch_text(client, kodik_url, referer.or(Some(KODIK_REFERER))).await?;
    let translations_meta = parse_kodik_translations(&html);
    let translations: Vec<String> = translations_meta
        .iter()
        .map(|tr| tr.title.clone())
        .filter(|t| !t.is_empty())
        .collect();

    if let Ok(streams) = resolve_kodik_page_html(client, kodik_url, &html).await
        && !streams.is_empty()
    {
        return Ok(KodikIframeProbe {
            translations,
            streams,
        });
    }

    if let Some(target_tr) = translations_meta
        .iter()
        .find(|tr| !preferred_studio.trim().is_empty() && studio_matches(&tr.title, preferred_studio))
        .or_else(|| translations_meta.first())
    {
        let tr_url = format!(
            "https://kodikplayer.com/{}/{}/{}/720p?only_translations={}",
            target_tr.media_type, target_tr.media_id, target_tr.media_hash, target_tr.id
        );
        let tr_html = fetch_text(client, &tr_url, Some(kodik_url)).await?;
        let ep_map = parse_kodik_episode_options(&tr_html);
        let picked_ref = episode_number
            .and_then(|n| ep_map.get(&n))
            .or_else(|| ep_map.values().next());
        if let Some(ep_ref) = picked_ref {
            let seria_url = format!(
                "https://kodikplayer.com/seria/{}/{}/720p",
                ep_ref.seria_id, ep_ref.seria_hash
            );
            let seria_html = fetch_text(client, &seria_url, Some(kodik_url)).await?;
            let streams = resolve_kodik_page_html(client, &seria_url, &seria_html).await?;
            return Ok(KodikIframeProbe {
                translations,
                streams,
            });
        }
    }

    Ok(KodikIframeProbe {
        translations,
        streams: Vec::new(),
    })
}

async fn resolve_kodik_page_html(
    client: &Client,
    seria_url: &str,
    html: &str,
) -> Result<Vec<(String, String)>> {
    let url_params_raw = extract_between(html, "urlParams = '", "'")
        .context("missing urlParams in Kodik seria page")?;
    let url_params: KodikUrlParams = serde_json::from_str(url_params_raw)?;
    let v_type = extract_between(html, "vInfo.type = '", "'")
        .context("missing vInfo.type in Kodik seria page")?;
    let v_hash = extract_between(html, "vInfo.hash = '", "'")
        .context("missing vInfo.hash in Kodik seria page")?;
    let v_id = extract_between(html, "vInfo.id = '", "'")
        .context("missing vInfo.id in Kodik seria page")?;

    // `urlParams.ref` уже приходит percent-encoded со страницы Kodik; повторное кодирование ломает подпись.
    let encoded_ref = if url_params.r#ref.contains('%') {
        url_params.r#ref.clone()
    } else {
        percent_encode(&url_params.r#ref)
    };
    let form_body = format!(
        "d={}&d_sign={}&pd={}&pd_sign={}&ref={}&ref_sign={}&bad_user=false&cdn_is_working=true&type={}&hash={}&id={}&info=%7B%7D",
        percent_encode(&url_params.d),
        percent_encode(&url_params.d_sign),
        percent_encode(&url_params.pd),
        percent_encode(&url_params.pd_sign),
        encoded_ref,
        percent_encode(&url_params.ref_sign),
        percent_encode(v_type),
        percent_encode(v_hash),
        percent_encode(v_id),
    );

    let ftor_text = client
        .post("https://kodikplayer.com/ftor")
        .header("Referer", seria_url)
        .header("Origin", "https://kodikplayer.com")
        .header("X-Requested-With", "XMLHttpRequest")
        .header("Content-Type", "application/x-www-form-urlencoded; charset=UTF-8")
        .body(form_body)
        .send()
        .await?
        .error_for_status()?
        .text()
        .await?;
    let ftor_resp: KodikFtorResponse =
        serde_json::from_str(&ftor_text).context("Invalid Kodik /ftor JSON")?;

    let mut out = Vec::new();
    for quality_key in ["1080", "720", "480", "360", "240"] {
        let Some(entries) = ftor_resp.links.get(quality_key) else {
            continue;
        };
        for item in entries {
            if let Ok(mut decoded) = decode_kodik_link(&item.src) {
                if decoded.starts_with("//") {
                    decoded = format!("https:{decoded}");
                }
                if !out.iter().any(|(_, existing)| existing == &decoded) {
                    out.push((format!("{quality_key}p"), decoded));
                }
            }
        }
    }
    Ok(out)
}

impl KodikAdapter {
    // helper kept on impl for existing callers
    async fn resolve_seria_links(
        &self,
        client: &Client,
        ep_ref: &KodikEpisodeRef,
        provider_label: &str,
        studio: &str,
    ) -> Result<Vec<ResolvedCandidate>> {
        let seria_url = format!(
            "https://kodikplayer.com/seria/{}/{}/720p",
            ep_ref.seria_id, ep_ref.seria_hash
        );
        let html = fetch_text(client, &seria_url, Some(KODIK_HUB_URL)).await?;
        let seen_urls = resolve_kodik_page_html(client, &seria_url, &html).await?;
        Ok(seen_urls
            .into_iter()
            .map(|(_q, url)| ResolvedCandidate {
                provider: provider_label.to_owned(),
                studio: studio.to_owned(),
                quality: DonorQuality::WebDl,
                clean: false,
                transport: SourceTransport::Hls {
                    url,
                    referer: Some("https://kodikplayer.com/".to_owned()),
                },
            })
            .collect())
    }
}

#[derive(Deserialize)]
struct KodikUrlParams {
    d: String,
    d_sign: String,
    pd: String,
    pd_sign: String,
    #[serde(rename = "ref")]
    r#ref: String,
    ref_sign: String,
}

#[derive(Deserialize)]
struct KodikFtorResponse {
    #[serde(default)]
    links: HashMap<String, Vec<KodikLinkItem>>,
}

#[derive(Deserialize)]
struct KodikLinkItem {
    src: String,
}

#[derive(Deserialize)]
struct SmotretSeriesResp {
    #[serde(default)]
    data: Vec<SmotretSeries>,
}

#[derive(Deserialize)]
struct SmotretSeries {
    #[serde(default)]
    episodes: Vec<SmotretEpisode>,
}

#[derive(Deserialize)]
struct SmotretEpisode {
    id: u64,
    #[serde(rename = "episodeInt")]
    episode_int: Option<serde_json::Value>,
}

#[derive(Deserialize)]
struct SmotretEpisodeResp {
    data: SmotretEpisodeDetail,
}

#[derive(Deserialize)]
struct SmotretEpisodeDetail {
    #[serde(default)]
    translations: Vec<SmotretTranslation>,
}

#[derive(Deserialize)]
struct SmotretTranslation {
    #[serde(rename = "type", default)]
    kind: Option<String>,
    #[serde(rename = "authorsSummary")]
    authors_summary: Option<String>,
    #[serde(rename = "authorsList", default)]
    authors_list: Vec<String>,
}

impl StudioAdapter for KodikAdapter {
    fn id(&self) -> &'static str {
        "kodik"
    }

    fn supported_studios(&self) -> &'static [&'static str] {
        &[
            "AniLibria",
            "Опурус",
            "Студийная Банда",
            "2x2",
            "AniMedia",
            "Shachiburi",
            "Persona99",
        ]
    }

    fn mode(&self) -> StudioSupportMode {
        StudioSupportMode::AutoSite
    }

    fn resolve<'a>(
        &'a self,
        ctx: &'a ResolveContext<'a>,
        episode_number: u32,
        studio: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<Vec<ResolvedCandidate>>> + Send + 'a>> {
        Box::pin(async move {
            let translations = self.load_translations(ctx.client).await?;
            let matching: Vec<&KodikTranslationMeta> = translations
                .iter()
                .filter(|tr| studio_matches(&tr.title, studio))
                .collect();

            for tr in matching {
                let ep_map = self.load_episode_map(ctx.client, tr).await?;
                if let Some(ep_ref) = ep_map.get(&episode_number) {
                    let label = format!("kodik:{}", tr.title);
                    let candidates = self
                        .resolve_seria_links(ctx.client, ep_ref, &label, studio)
                        .await?;
                    if !candidates.is_empty() {
                        return Ok(candidates);
                    }
                }
            }

            // Для Shachiburi серии 151–1068 исторически выходили под брендом «AniMedia (Shachiburi)».
            if studio_matches("Shachiburi", studio) {
                let credited = self
                    .smotret_episode_credits(ctx.client, episode_number)
                    .await
                    .unwrap_or_default();
                let is_shachiburi_animedia = credited.iter().any(|c| {
                    let lower = c.to_ascii_lowercase();
                    lower.contains("shachiburi") || lower.contains("шачибури")
                });
                if is_shachiburi_animedia
                    && let Some(animedia_tr) = translations
                        .iter()
                        .find(|tr| studio_matches(&tr.title, "AniMedia"))
                {
                    let ep_map = self.load_episode_map(ctx.client, animedia_tr).await?;
                    if let Some(ep_ref) = ep_map.get(&episode_number) {
                        return self
                            .resolve_seria_links(
                                ctx.client,
                                ep_ref,
                                "kodik:AniMedia (Shachiburi)",
                                studio,
                            )
                            .await;
                    }
                }
            }

            Ok(Vec::new())
        })
    }
}

// ============================================================================
// 3. Oprus Site Adapter (`oprus.online` WP JSON)
// ============================================================================

pub struct OprusSiteAdapter;

impl OprusSiteAdapter {
    pub fn new() -> Self {
        Self
    }
}

#[derive(Deserialize)]
struct WpPost {
    title: WpRendered,
    content: WpRendered,
}

#[derive(Deserialize)]
struct WpRendered {
    rendered: String,
}

impl StudioAdapter for OprusSiteAdapter {
    fn id(&self) -> &'static str {
        "oprus-site"
    }

    fn supported_studios(&self) -> &'static [&'static str] {
        &["Опурус", "OPRUS"]
    }

    fn mode(&self) -> StudioSupportMode {
        StudioSupportMode::AutoSite
    }

    fn resolve<'a>(
        &'a self,
        ctx: &'a ResolveContext<'a>,
        episode_number: u32,
        studio: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<Vec<ResolvedCandidate>>> + Send + 'a>> {
        Box::pin(async move {
            let url = format!("{OPRUS_WP_SEARCH_URL}?per_page=10&search={episode_number}");
            let posts_text = ctx
                .client
                .get(&url)
                .send()
                .await?
                .error_for_status()?
                .text()
                .await?;
            let posts: Vec<WpPost> =
                serde_json::from_str(&posts_text).context("Invalid oprus WP JSON")?;
            let ep_token = episode_number.to_string();
            let mut out = Vec::new();
            for post in posts {
                if !post.title.rendered.contains(&ep_token) {
                    continue;
                }
                for link in extract_media_urls(&post.content.rendered) {
                    let transport = if link.contains(".m3u8") {
                        SourceTransport::Hls {
                            url: link,
                            referer: Some("https://oprus.online/".into()),
                        }
                    } else {
                        SourceTransport::Http {
                            url: link,
                            referer: Some("https://oprus.online/".into()),
                        }
                    };
                    out.push(ResolvedCandidate {
                        provider: "oprus-site".into(),
                        studio: studio.to_owned(),
                        quality: DonorQuality::WebDl,
                        clean: false,
                        transport,
                    });
                }
            }
            Ok(out)
        })
    }
}

// ============================================================================
// 4. AnimeSpirit Adapter (`my.animespirit.ru`, cp1251 -> UTF-8)
// ============================================================================

pub struct AnimeSpiritAdapter {
    page_cache: Mutex<HashMap<&'static str, String>>,
}

impl AnimeSpiritAdapter {
    pub fn new() -> Self {
        Self {
            page_cache: Mutex::new(HashMap::new()),
        }
    }

    async fn fetch_cp1251_page(&self, client: &Client, url: &'static str) -> Result<String> {
        if let Some(cached) = self.page_cache.lock().await.get(url).cloned() {
            return Ok(cached);
        }
        let bytes = client
            .get(url)
            .send()
            .await?
            .error_for_status()?
            .bytes()
            .await?;
        let text = cp1251_to_utf8(&bytes);
        self.page_cache.lock().await.insert(url, text.clone());
        Ok(text)
    }
}

impl StudioAdapter for AnimeSpiritAdapter {
    fn id(&self) -> &'static str {
        "animespirit"
    }

    fn supported_studios(&self) -> &'static [&'static str] {
        &["Shachiburi", "Persona99", "AniMedia", "JAM"]
    }

    fn mode(&self) -> StudioSupportMode {
        StudioSupportMode::AutoSite
    }

    fn resolve<'a>(
        &'a self,
        ctx: &'a ResolveContext<'a>,
        episode_number: u32,
        studio: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<Vec<ResolvedCandidate>>> + Send + 'a>> {
        Box::pin(async move {
            let page_url = if studio_matches("Shachiburi", studio) {
                ANIMESPIRIT_SHACHIBURI_URL
            } else {
                ANIMESPIRIT_MAIN_URL
            };
            let html = self.fetch_cp1251_page(ctx.client, page_url).await?;
            let prefix = format!("{episode_number}.");
            let mut out = Vec::new();
            for chunk in html.split("<h3 id=\"top_div_") {
                if !chunk.contains(&prefix) {
                    continue;
                }
                let Some(url_start) = chunk.find("<p id=\"an_ul") else {
                    continue;
                };
                let after = &chunk[url_start..];
                let Some(gt) = after.find('>') else { continue };
                let Some(end) = after[gt + 1..].find("</p>") else {
                    continue;
                };
                let raw_url = after[gt + 1..gt + 1 + end].trim();
                if raw_url.is_empty()
                    || raw_url.contains("data6.video.sibnet.ru")
                    || raw_url.contains("myvi.tv")
                {
                    continue;
                }
                if raw_url.contains(".mp4") || raw_url.contains(".mkv") {
                    out.push(ResolvedCandidate {
                        provider: "animespirit".into(),
                        studio: studio.to_owned(),
                        quality: DonorQuality::WebDl,
                        clean: false,
                        transport: SourceTransport::Http {
                            url: raw_url.to_owned(),
                            referer: Some(page_url.to_owned()),
                        },
                    });
                } else if raw_url.contains(".m3u8") {
                    out.push(ResolvedCandidate {
                        provider: "animespirit".into(),
                        studio: studio.to_owned(),
                        quality: DonorQuality::WebDl,
                        clean: false,
                        transport: SourceTransport::Hls {
                            url: raw_url.to_owned(),
                            referer: Some(page_url.to_owned()),
                        },
                    });
                }
            }
            Ok(out)
        })
    }
}

// ============================================================================
// 5. AniDUB Adapter (`anidub.life`)
// ============================================================================

pub struct AniDubAdapter;

impl AniDubAdapter {
    pub fn new() -> Self {
        Self
    }
}

impl StudioAdapter for AniDubAdapter {
    fn id(&self) -> &'static str {
        "anidub"
    }

    fn supported_studios(&self) -> &'static [&'static str] {
        &["AniDUB"]
    }

    fn mode(&self) -> StudioSupportMode {
        StudioSupportMode::CatalogOrLocal
    }

    fn resolve<'a>(
        &'a self,
        ctx: &'a ResolveContext<'a>,
        episode_number: u32,
        studio: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<Vec<ResolvedCandidate>>> + Send + 'a>> {
        Box::pin(async move {
            let search_url = format!("{ANIDUB_SEARCH_URL}+{episode_number}");
            let html = fetch_text(ctx.client, &search_url, None).await?;
            let mut out = Vec::new();
            for link in extract_media_urls(&html) {
                if link.contains(".torrent") || link.starts_with("magnet:") {
                    out.push(ResolvedCandidate {
                        provider: "anidub".into(),
                        studio: studio.to_owned(),
                        quality: DonorQuality::WebDl,
                        clean: false,
                        transport: SourceTransport::Torrent {
                            url: link,
                            torrent_file: Some(format!("{episode_number:03}")),
                        },
                    });
                }
            }
            Ok(out)
        })
    }
}

// ============================================================================
// 6. Jam Club Adapter (`jam-club.tv`)
// ============================================================================

pub struct JamClubAdapter;

impl JamClubAdapter {
    pub fn new() -> Self {
        Self
    }
}

#[derive(Deserialize)]
struct DlePlayerResp {
    #[serde(default)]
    status: bool,
    data: Option<DlePlayerData>,
}

#[derive(Deserialize)]
struct DlePlayerData {
    #[serde(default)]
    src: String,
}

impl StudioAdapter for JamClubAdapter {
    fn id(&self) -> &'static str {
        "jam-club"
    }

    fn supported_studios(&self) -> &'static [&'static str] {
        &["JAM"]
    }

    fn mode(&self) -> StudioSupportMode {
        StudioSupportMode::CatalogOrLocal
    }

    fn resolve<'a>(
        &'a self,
        ctx: &'a ResolveContext<'a>,
        episode_number: u32,
        studio: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<Vec<ResolvedCandidate>>> + Send + 'a>> {
        Box::pin(async move {
            let ajax_url = "https://jam-club.tv/engine/ajax/controller.php?mod=player&id=1229&slot=2";
            let resp_text = ctx
                .client
                .get(ajax_url)
                .header("Referer", JAM_CLUB_OP_URL)
                .send()
                .await?
                .error_for_status()?
                .text()
                .await?;
            let resp: DlePlayerResp =
                serde_json::from_str(&resp_text).context("Invalid jam-club AJAX JSON")?;
            if !resp.status {
                return Ok(Vec::new());
            }
            let Some(data) = resp.data.filter(|d| d.src.contains("kodikplayer.com")) else {
                return Ok(Vec::new());
            };
            let html = fetch_text(ctx.client, &data.src, Some(JAM_CLUB_OP_URL)).await?;
            let jam_tr = parse_kodik_translations(&html)
                .into_iter()
                .find(|tr| studio_matches(&tr.title, studio));
            let Some(tr) = jam_tr else {
                return Ok(Vec::new());
            };
            let tr_url = format!(
                "https://kodikplayer.com/{}/{}/{}/720p?only_translations={}",
                tr.media_type, tr.media_id, tr.media_hash, tr.id
            );
            let tr_html = fetch_text(ctx.client, &tr_url, Some(JAM_CLUB_OP_URL)).await?;
            let ep_map = parse_kodik_episode_options(&tr_html);
            if let Some(ep_ref) = ep_map.get(&episode_number) {
                return resolve_kodik_seria_links(ctx.client, ep_ref, "jam-club:kodik", studio)
                    .await;
            }
            Ok(Vec::new())
        })
    }
}

async fn resolve_kodik_seria_links(
    client: &Client,
    ep_ref: &KodikEpisodeRef,
    provider_label: &str,
    studio: &str,
) -> Result<Vec<ResolvedCandidate>> {
    KodikAdapter::new()
        .resolve_seria_links(client, ep_ref, provider_label, studio)
        .await
}

// ============================================================================
// Pure-Rust parsing / decoding helpers (без дополнительных крейтов)
// ============================================================================

async fn fetch_text(client: &Client, url: &str, referer: Option<&str>) -> Result<String> {
    let mut req = client.get(url);
    if let Some(referer) = referer {
        req = req.header("Referer", referer);
    }
    Ok(req.send().await?.error_for_status()?.text().await?)
}

fn parse_kodik_translations(html: &str) -> Vec<KodikTranslationMeta> {
    let mut out = Vec::new();
    for chunk in html.split("<option").skip(1) {
        let Some(tag_end) = chunk.find('>') else {
            continue;
        };
        let attrs = &chunk[..tag_end];
        if !attrs.contains("data-media-hash=") {
            continue;
        }
        let Some(id) = attr_value(attrs, "data-id") else {
            continue;
        };
        let Some(media_type) = attr_value(attrs, "data-media-type") else {
            continue;
        };
        let Some(media_id) = attr_value(attrs, "data-media-id") else {
            continue;
        };
        let Some(media_hash) = attr_value(attrs, "data-media-hash") else {
            continue;
        };
        let title = attr_value(attrs, "data-title").unwrap_or_default();
        out.push(KodikTranslationMeta {
            id,
            media_type,
            media_id,
            media_hash,
            title,
        });
    }
    out
}

fn parse_kodik_episode_options(html: &str) -> HashMap<u32, KodikEpisodeRef> {
    let mut map = HashMap::new();
    for chunk in html.split("<option").skip(1) {
        let Some(tag_end) = chunk.find('>') else {
            continue;
        };
        let attrs = &chunk[..tag_end];
        if !attrs.contains("data-hash=") || attrs.contains("data-media-hash=") {
            continue;
        }
        let Some(val) = attr_value(attrs, "value") else {
            continue;
        };
        let Ok(ep_num) = val.trim().parse::<u32>() else {
            continue;
        };
        let Some(seria_id) = attr_value(attrs, "data-id") else {
            continue;
        };
        let Some(seria_hash) = attr_value(attrs, "data-hash") else {
            continue;
        };
        map.entry(ep_num).or_insert(KodikEpisodeRef {
            seria_id,
            seria_hash,
        });
    }
    map
}

fn attr_value(attrs: &str, key: &str) -> Option<String> {
    let needle = format!("{key}=\"");
    let start = attrs.find(&needle)? + needle.len();
    let end = attrs[start..].find('"')?;
    Some(attrs[start..start + end].replace("&amp;", "&"))
}

fn extract_between<'a>(haystack: &'a str, start_marker: &str, end_marker: &str) -> Option<&'a str> {
    let start = haystack.find(start_marker)? + start_marker.len();
    let end = haystack[start..].find(end_marker)?;
    Some(&haystack[start..start + end])
}

/// Декодирует ссылку из Kodik `/ftor` (`ROT-18` по ASCII-буквам + `Base64`).
pub(super) fn decode_kodik_link(encoded: &str) -> Result<String> {
    let rotated: String = encoded
        .chars()
        .map(|ch| match ch {
            'A'..='Z' => {
                let c = ch as u8 + 18;
                (if c > b'Z' { c - 26 } else { c }) as char
            }
            'a'..='z' => {
                let c = ch as u8 + 18;
                (if c > b'z' { c - 26 } else { c }) as char
            }
            other => other,
        })
        .collect();
    let raw = decode_base64(&rotated)?;
    Ok(String::from_utf8(raw)?)
}

fn decode_base64(input: &str) -> Result<Vec<u8>> {
    let mut out = Vec::with_capacity(input.len() * 3 / 4);
    let mut buf = 0u32;
    let mut bits = 0u8;
    for byte in input.bytes() {
        if byte == b'=' || byte.is_ascii_whitespace() {
            continue;
        }
        let val = match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => bail!("invalid base64 byte {byte}"),
        };
        buf = (buf << 6) | u32::from(val);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((buf >> bits) as u8);
            buf &= (1 << bits) - 1;
        }
    }
    Ok(out)
}

fn percent_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for byte in input.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(byte as char);
        } else {
            out.push('%');
            out.push(char::from_digit(u32::from(byte >> 4), 16).unwrap_or('0').to_ascii_uppercase());
            out.push(char::from_digit(u32::from(byte & 0x0f), 16).unwrap_or('0').to_ascii_uppercase());
        }
    }
    out
}

fn extract_media_urls(html: &str) -> Vec<String> {
    let mut urls = Vec::new();
    for part in html.split('"') {
        if (part.starts_with("http://") || part.starts_with("https://"))
            && (part.contains(".mp4")
                || part.contains(".m3u8")
                || part.contains(".mkv")
                || part.contains(".torrent"))
        {
            urls.push(part.replace("\\/", "/"));
        }
    }
    urls
}

/// Декодирует Windows-1251 (`cp1251`) в UTF-8 без внешних зависимостей.
pub(super) fn cp1251_to_utf8(bytes: &[u8]) -> String {
    const TABLE: [char; 128] = [
        '\u{0402}', '\u{0403}', '\u{201A}', '\u{0453}', '\u{201E}', '\u{2026}', '\u{2020}',
        '\u{2021}', '\u{20AC}', '\u{2030}', '\u{0409}', '\u{2039}', '\u{040A}', '\u{040C}',
        '\u{040B}', '\u{040F}', '\u{0452}', '\u{2018}', '\u{2019}', '\u{201C}', '\u{201D}',
        '\u{2022}', '\u{2013}', '\u{2014}', '\u{FFFD}', '\u{2122}', '\u{0459}', '\u{203A}',
        '\u{045A}', '\u{045C}', '\u{045B}', '\u{045F}', '\u{00A0}', '\u{040E}', '\u{045E}',
        '\u{0408}', '\u{00A4}', '\u{0490}', '\u{00A6}', '\u{00A7}', '\u{0401}', '\u{00A9}',
        '\u{0404}', '\u{00AB}', '\u{00AC}', '\u{00AD}', '\u{00AE}', '\u{0407}', '\u{00B0}',
        '\u{00B1}', '\u{0406}', '\u{0456}', '\u{0491}', '\u{00B5}', '\u{00B6}', '\u{00B7}',
        '\u{0451}', '\u{2116}', '\u{0454}', '\u{00BB}', '\u{0458}', '\u{0405}', '\u{0455}',
        '\u{0457}', '\u{0410}', '\u{0411}', '\u{0412}', '\u{0413}', '\u{0414}', '\u{0415}',
        '\u{0416}', '\u{0417}', '\u{0418}', '\u{0419}', '\u{041A}', '\u{041B}', '\u{041C}',
        '\u{041D}', '\u{041E}', '\u{041F}', '\u{0420}', '\u{0421}', '\u{0422}', '\u{0423}',
        '\u{0424}', '\u{0425}', '\u{0426}', '\u{0427}', '\u{0428}', '\u{0429}', '\u{042A}',
        '\u{042B}', '\u{042C}', '\u{042D}', '\u{042E}', '\u{042F}', '\u{0430}', '\u{0431}',
        '\u{0432}', '\u{0433}', '\u{0434}', '\u{0435}', '\u{0436}', '\u{0437}', '\u{0438}',
        '\u{0439}', '\u{043A}', '\u{043B}', '\u{043C}', '\u{043D}', '\u{043E}', '\u{043F}',
        '\u{0440}', '\u{0441}', '\u{0442}', '\u{0443}', '\u{0444}', '\u{0445}', '\u{0446}',
        '\u{0447}', '\u{0448}', '\u{0449}', '\u{044A}', '\u{044B}', '\u{044C}', '\u{044D}',
        '\u{044E}', '\u{044F}',
    ];
    let mut out = String::with_capacity(bytes.len());
    for &b in bytes {
        if b < 0x80 {
            out.push(b as char);
        } else {
            out.push(TABLE[(b - 0x80) as usize]);
        }
    }
    out
}
