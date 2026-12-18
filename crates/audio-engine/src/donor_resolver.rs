//! Автоматический резолвер и загрузчик медиа-доноров с поддержкой кэша, каталогов-шаблонов и сайт-адаптеров.

pub mod adapters;
pub mod catalog;
#[cfg(test)]
mod tests;
pub mod url_extractor;

pub use url_extractor::{
    DonorHttpOptions, DonorUrlProbeResult, ProbedAudioTrack, ProbedStreamOption,
};

use std::{
    collections::{BTreeMap, HashSet},
    future::Future,
    io,
    path::{Path, PathBuf},
    pin::Pin,
    process::Stdio,
    time::Duration,
};

use anyhow::{Context, Result, anyhow, bail};
use core_types::AppSettings;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use tokio::{
    fs,
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    process::{Child, Command},
    time::{self, Instant},
};

use crate::media;

/// Поддерживаемые студии из UI-выпадающего списка в порядке приоритета.
pub const POPULAR_DUB_STUDIOS: &[&str] = &[
    "AniLibria",
    "Опурус",
    "Студийная Банда",
    "2x2",
    "AniMedia",
    "Shachiburi",
    "AniDUB",
    "Persona99",
    "JAM",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StudioSupportMode {
    AutoSite,
    CatalogOrLocal,
}

#[derive(Debug, Clone, Serialize)]
pub struct StudioCapability {
    pub name: &'static str,
    pub mode: StudioSupportMode,
}

/// Возвращает список студий и режим их автоматической загрузки.
pub fn studio_capabilities() -> Vec<StudioCapability> {
    POPULAR_DUB_STUDIOS
        .iter()
        .map(|&name| {
            let mode = match name {
                "AniDUB" | "JAM" => StudioSupportMode::CatalogOrLocal,
                _ => StudioSupportMode::AutoSite,
            };
            StudioCapability { name, mode }
        })
        .collect()
}

/// Сведения о задаче, ожидающей ручного указания источника донора.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MissingDonorInfo {
    pub job_id: String,
    pub episode_id: String,
    pub episode_number: u32,
    pub studio: String,
    pub reason: String,
}

/// Расширенные настройки приложения (`settings.json`), совместимые с `core_types::AppSettings`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ExtendedAppSettings {
    #[serde(flatten)]
    pub core: AppSettings,
    pub donor_cache_dir: String,
    pub audio_leveling: crate::assembly::Leveling,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub donor_catalog_url: Option<String>,
    pub allow_studio_fallback: bool,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub default_donor_url_templates: BTreeMap<String, String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub donor_user_agent: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub donor_cookie: Option<String>,
}

impl Default for ExtendedAppSettings {
    fn default() -> Self {
        Self {
            core: AppSettings {
                preferred_studios: POPULAR_DUB_STUDIOS.iter().map(|s| (*s).to_owned()).collect(),
                ..AppSettings::default()
            },
            donor_cache_dir: "cache/donors".into(),
            audio_leveling: crate::assembly::Leveling::Gentle,
            donor_catalog_url: None,
            allow_studio_fallback: false,
            default_donor_url_templates: BTreeMap::new(),
            donor_user_agent: None,
            donor_cookie: None,
        }
    }
}

impl ExtendedAppSettings {
    pub fn normalized(&self) -> Self {
        let mut next = self.clone();
        next.core = self.core.normalized();
        let cache = next.donor_cache_dir.trim();
        next.donor_cache_dir = if cache.is_empty() {
            "cache/donors".into()
        } else {
            cache.to_owned()
        };
        next.donor_catalog_url = next
            .donor_catalog_url
            .take()
            .map(|v| v.trim().to_owned())
            .filter(|v| !v.is_empty());
        next.donor_user_agent = next
            .donor_user_agent
            .take()
            .map(|v| v.trim().to_owned())
            .filter(|v| !v.is_empty());
        next.donor_cookie = next
            .donor_cookie
            .take()
            .map(|v| v.trim().to_owned())
            .filter(|v| !v.is_empty());
        next.default_donor_url_templates = next
            .default_donor_url_templates
            .into_iter()
            .map(|(k, v)| (k.trim().to_owned(), v.trim().to_owned()))
            .filter(|(k, v)| !k.is_empty() && !v.is_empty())
            .collect();
        next
    }

    pub fn http_options(&self) -> DonorHttpOptions {
        DonorHttpOptions {
            user_agent: self.donor_user_agent.clone(),
            cookie: self.donor_cookie.clone(),
            referer: None,
        }
    }

    pub fn url_template_for_studio(&self, studio: &str) -> Option<&str> {
        self.default_donor_url_templates
            .iter()
            .find(|(k, _)| studio_matches(k, studio) || k.as_str() == "*")
            .map(|(_, v)| v.as_str())
    }
}

/// Читает `settings.json` с полями `ExtendedAppSettings` (или возвращает значения по умолчанию).
pub fn load_extended_settings(path: &Path) -> Result<ExtendedAppSettings> {
    if !path.is_file() {
        return Ok(ExtendedAppSettings::default().normalized());
    }
    let bytes = std::fs::read(path)
        .with_context(|| format!("failed to read settings file {}", path.display()))?;
    let parsed: ExtendedAppSettings = serde_json::from_slice(&bytes)
        .with_context(|| format!("invalid JSON in settings file {}", path.display()))?;
    Ok(parsed.normalized())
}

/// Синхронизирует `ONEPACE_FFMPEG_PATH` / `ONEPACE_FFPROBE_PATH` и `ONEPACE_DONOR_CATALOG_URL`.
pub fn apply_settings_env(data_root: &Path, settings: &ExtendedAppSettings) {
    let apply_tool = |env_key: &str, configured: &str, _tool: &str| {
        let trimmed = configured.trim();
        if trimmed.is_empty() {
            return;
        }
        let candidate = PathBuf::from(trimmed);
        let resolved = if candidate.is_absolute() {
            candidate
        } else {
            data_root.join(candidate)
        };
        if resolved.is_file() {
            // SAFETY: применяется до запуска рабочих задач.
            unsafe { std::env::set_var(env_key, resolved) };
        }
    };
    apply_tool("ONEPACE_FFMPEG_PATH", &settings.core.ffmpeg_path, "ffmpeg");
    apply_tool("ONEPACE_FFPROBE_PATH", &settings.core.ffprobe_path, "ffprobe");
    if let Some(url) = settings.donor_catalog_url.as_deref() {
        // SAFETY: применяется до запуска рабочих задач.
        unsafe { std::env::set_var("ONEPACE_DONOR_CATALOG_URL", url) };
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum DonorQuality {
    #[serde(rename = "other")]
    Other,
    #[serde(rename = "WEB-DL", alias = "web_dl")]
    WebDl,
    #[serde(rename = "BDRip", alias = "bd_rip")]
    BdRip,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SourceTransport {
    Http {
        url: String,
        referer: Option<String>,
    },
    Hls {
        url: String,
        referer: Option<String>,
    },
    Torrent {
        url: String,
        torrent_file: Option<String>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedCandidate {
    pub provider: String,
    pub studio: String,
    pub quality: DonorQuality,
    pub clean: bool,
    pub transport: SourceTransport,
}

impl ResolvedCandidate {
    pub(crate) fn transport_rank(&self) -> u8 {
        match self.transport {
            SourceTransport::Http { .. } => 3,
            SourceTransport::Hls { .. } => 2,
            SourceTransport::Torrent { .. } => 1,
        }
    }

    pub fn url_display(&self) -> &str {
        match &self.transport {
            SourceTransport::Http { url, .. }
            | SourceTransport::Hls { url, .. }
            | SourceTransport::Torrent { url, .. } => url,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DonorTransferProgress {
    pub downloaded_bytes: u64,
    pub total_bytes: Option<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResolutionOrigin {
    LocalCache,
    DirectUrl,
    Catalog,
    AutoAdapter,
    StudioFallback,
}

#[derive(Debug, Clone)]
pub struct ResolvedDonorMedia {
    pub episode_number: u32,
    pub studio_used: String,
    pub path: PathBuf,
    pub size_bytes: u64,
    pub duration_secs: f64,
    pub provider: String,
    pub origin: ResolutionOrigin,
}

#[derive(Debug, Clone)]
pub struct MediaValidation {
    pub duration_secs: f64,
    pub audio_streams: usize,
    pub video_streams: usize,
}

pub trait TorrentDownloadHook: Send + Sync {
    fn download<'a>(
        &'a self,
        episode_number: u32,
        studio: &'a str,
        url: &'a str,
        torrent_file: Option<&'a str>,
        destination: &'a Path,
        on_progress: &'a mut (dyn FnMut(DonorTransferProgress) + Send),
    ) -> Pin<Box<dyn Future<Output = Result<()>> + Send + 'a>>;
}

pub struct ResolveContext<'a> {
    pub client: &'a Client,
}

pub trait StudioAdapter: Send + Sync {
    fn id(&self) -> &'static str;
    fn supported_studios(&self) -> &'static [&'static str];
    fn mode(&self) -> StudioSupportMode;
    fn resolve<'a>(
        &'a self,
        ctx: &'a ResolveContext<'a>,
        episode_number: u32,
        studio: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<Vec<ResolvedCandidate>>> + Send + 'a>>;
}

pub struct DonorResolveRequest<'a> {
    pub episode_id: &'a str,
    pub episode_number: u32,
    pub studio: &'a str,
    pub data_root: &'a Path,
    pub job_dir: &'a Path,
    pub donor_cache_dir: &'a Path,
    pub legacy_cache_dir: Option<&'a Path>,
    pub donor_catalog: Option<&'a str>,
    pub preferred_studios: &'a [String],
    pub allow_studio_fallback: bool,
    pub direct_url_template: Option<&'a str>,
    pub http_options: Option<&'a DonorHttpOptions>,
}

#[derive(Clone)]
pub struct DonorResolverConfig {
    pub ffmpeg: PathBuf,
    pub ffprobe: PathBuf,
    pub stall_timeout: Duration,
    pub max_retries: u32,
    pub validate_ffprobe: bool,
}

impl Default for DonorResolverConfig {
    fn default() -> Self {
        Self {
            ffmpeg: media::tool_path(Path::new("ffmpeg")),
            ffprobe: media::tool_path(Path::new("ffprobe")),
            stall_timeout: Duration::from_secs(90),
            max_retries: 2,
            validate_ffprobe: true,
        }
    }
}

/// Оркестратор резолвинга и загрузки доноров:
/// Local Cache -> `donor_catalog.json` / URL -> Адаптеры студий -> (опц.) Fallback по студиям.
pub struct DonorResolver {
    client: Client,
    config: DonorResolverConfig,
    adapters: Vec<Box<dyn StudioAdapter>>,
}

impl DonorResolver {
    pub fn new(config: DonorResolverConfig) -> Result<Self> {
        Self::with_adapters(config, adapters::default_adapters())
    }

    pub fn with_adapters(
        config: DonorResolverConfig,
        adapters: Vec<Box<dyn StudioAdapter>>,
    ) -> Result<Self> {
        let client = Client::builder()
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(45))
            .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/130.0.0.0 Safari/537.36")
            .build()?;
        Ok(Self {
            client,
            config,
            adapters,
        })
    }

    /// Разрешает, скачивает (при отсутствии в кэше) и валидирует через `ffprobe` серию донора.
    pub async fn resolve_and_download(
        &self,
        req: &DonorResolveRequest<'_>,
        torrent_hook: Option<&dyn TorrentDownloadHook>,
        on_progress: &mut (dyn FnMut(DonorTransferProgress) + Send),
    ) -> Result<ResolvedDonorMedia> {
        // 1. Проверка локального кэша и уже скачанных файлов.
        if let Some(hit) = self.find_cached_media(req, req.studio).await {
            tracing::info!(
                episode = req.episode_number,
                studio = %req.studio,
                path = %hit.path.display(),
                "Reusing cached donor media"
            );
            return Ok(hit);
        }

        let mut attempt_errors = Vec::new();
        match self
            .resolve_and_fetch_for_studio(
                req,
                req.studio,
                false,
                torrent_hook,
                on_progress,
            )
            .await
        {
            Ok(resolved) => return Ok(resolved),
            Err(err) => attempt_errors.push(format!("{}: {err:#}", req.studio)),
        }

        // 4. Опциональный fallback на другие студии, если у выбранной нет источника.
        if req.allow_studio_fallback {
            let mut tried = HashSet::new();
            tried.insert(canonical_studio_key(req.studio));
            for fallback in req
                .preferred_studios
                .iter()
                .map(String::as_str)
                .chain(POPULAR_DUB_STUDIOS.iter().copied())
            {
                let key = canonical_studio_key(fallback);
                if key.is_empty() || !tried.insert(key) {
                    continue;
                }
                if let Some(hit) = self.find_cached_media(req, fallback).await {
                    return Ok(ResolvedDonorMedia {
                        origin: ResolutionOrigin::StudioFallback,
                        ..hit
                    });
                }
                match self
                    .resolve_and_fetch_for_studio(
                        req,
                        fallback,
                        true,
                        torrent_hook,
                        on_progress,
                    )
                    .await
                {
                    Ok(resolved) => return Ok(resolved),
                    Err(err) => attempt_errors.push(format!("{fallback}: {err:#}")),
                }
            }
        }

        bail!(
            "не удалось найти и загрузить донора для серии {} ({}). Попытки: {}",
            req.episode_number,
            req.studio,
            attempt_errors.join(" | ")
        )
    }

    /// Инспектирует URL (прямой файл, HTML5, PlayerJS/JW/HLS.js, iframe/Kodik, yt-dlp -J).
    pub async fn probe_url(
        &self,
        url_or_template: &str,
        episode_number: u32,
        studio: &str,
        http_options: Option<&DonorHttpOptions>,
    ) -> url_extractor::DonorUrlProbeResult {
        let default_opts = DonorHttpOptions::default();
        let opts = http_options.unwrap_or(&default_opts);
        url_extractor::probe_donor_url(
            &self.client,
            url_or_template,
            episode_number,
            studio,
            opts,
            None,
        )
        .await
    }

    /// Скачивает конкретный поток, выбранный после `probe_url`, в кэш доноров с проверкой `ffprobe`.
    pub async fn download_explicit_stream(
        &self,
        episode_number: u32,
        studio: &str,
        donor_cache_dir: &Path,
        stream_url: &str,
        referer: Option<&str>,
        http_options: Option<&DonorHttpOptions>,
        on_progress: &mut (dyn FnMut(DonorTransferProgress) + Send),
    ) -> Result<ResolvedDonorMedia> {
        let default_opts = DonorHttpOptions::default();
        let opts = http_options.unwrap_or(&default_opts);
        let candidate = ResolvedCandidate {
            provider: "probe:selected".to_owned(),
            studio: studio.to_owned(),
            quality: DonorQuality::WebDl,
            clean: false,
            transport: match url_extractor::classify_url_kind(stream_url) {
                url_extractor::UrlKind::HlsPlaylist | url_extractor::UrlKind::DashPlaylist => {
                    SourceTransport::Hls {
                        url: stream_url.to_owned(),
                        referer: referer.map(str::to_owned),
                    }
                }
                _ => SourceTransport::Http {
                    url: stream_url.to_owned(),
                    referer: referer.map(str::to_owned),
                },
            },
        };
        let dest = cache_target_path(donor_cache_dir, studio, episode_number);
        let parent = dest
            .parent()
            .context("donor cache target requires a parent directory")?;
        fs::create_dir_all(parent).await?;
        let validation = self
            .download_with_retries(episode_number, studio, &candidate, &dest, None, opts, on_progress)
            .await?;
        let size_bytes = fs::metadata(&dest).await?.len();
        Ok(ResolvedDonorMedia {
            episode_number,
            studio_used: studio.to_owned(),
            path: dest,
            size_bytes,
            duration_secs: validation.duration_secs,
            provider: candidate.provider,
            origin: ResolutionOrigin::DirectUrl,
        })
    }

    /// Явно извлекает и скачивает донора по указанному URL или шаблону `{ep:03d}` (минуя локальный кэш).
    pub async fn resolve_and_download_direct_url(
        &self,
        episode_number: u32,
        studio: &str,
        donor_cache_dir: &Path,
        url_or_template: &str,
        http_options: Option<&DonorHttpOptions>,
        on_progress: &mut (dyn FnMut(DonorTransferProgress) + Send),
    ) -> Result<ResolvedDonorMedia> {
        let default_opts = DonorHttpOptions::default();
        let opts = http_options.unwrap_or(&default_opts);
        let candidates = url_extractor::extract_candidates_from_url(
            &self.client,
            url_or_template,
            episode_number,
            studio,
            opts,
            None,
        )
        .await?;
        if candidates.is_empty() {
            bail!("По ссылке {url_or_template} не найдены доступные медиапотоки");
        }

        let dest = cache_target_path(donor_cache_dir, studio, episode_number);
        let parent = dest
            .parent()
            .context("donor cache target requires a parent directory")?;
        fs::create_dir_all(parent).await?;

        let mut errors = Vec::new();
        for candidate in &candidates {
            match self
                .download_with_retries(episode_number, studio, candidate, &dest, None, opts, on_progress)
                .await
            {
                Ok(validation) => {
                    let size_bytes = fs::metadata(&dest).await?.len();
                    return Ok(ResolvedDonorMedia {
                        episode_number,
                        studio_used: studio.to_owned(),
                        path: dest,
                        size_bytes,
                        duration_secs: validation.duration_secs,
                        provider: candidate.provider.clone(),
                        origin: ResolutionOrigin::DirectUrl,
                    });
                }
                Err(err) => errors.push(format!("{} [{}]: {err:#}", candidate.provider, candidate.url_display())),
            }
        }
        bail!("{}", errors.join(" | "))
    }

    async fn resolve_and_fetch_for_studio(
        &self,
        req: &DonorResolveRequest<'_>,
        studio: &str,
        is_fallback: bool,
        torrent_hook: Option<&dyn TorrentDownloadHook>,
        on_progress: &mut (dyn FnMut(DonorTransferProgress) + Send),
    ) -> Result<ResolvedDonorMedia> {
        let mut candidates = Vec::new();
        let mut errors = Vec::new();
        let default_opts = DonorHttpOptions::default();
        let http_opts = req.http_options.unwrap_or(&default_opts);

        // 2a. Прямая ссылка / шаблон URL (если указан для задачи или студии).
        let mut direct_url_count = 0usize;
        if let Some(tpl) = req
            .direct_url_template
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            match url_extractor::extract_candidates_from_url(
                &self.client,
                tpl,
                req.episode_number,
                studio,
                http_opts,
                None,
            )
            .await
            {
                Ok(found) => {
                    direct_url_count = found.len();
                    candidates.extend(found);
                }
                Err(err) => {
                    tracing::warn!(url = %tpl, error = %err, "Direct donor URL resolution failed");
                    errors.push(format!("url({tpl}): {err:#}"));
                }
            }
        }

        // 2b. Провайдер каталогов (`donor_catalog.json` / `donor_catalog_url` / `ONEPACE_DONOR_CATALOG_URL`).
        let mut catalog_count = 0usize;
        let mut catalog_sources = Vec::new();
        if let Some(configured) = req.donor_catalog.map(str::trim).filter(|s| !s.is_empty()) {
            catalog_sources.push(configured.to_owned());
        } else if let Ok(env_url) = std::env::var("ONEPACE_DONOR_CATALOG_URL")
            && !env_url.trim().is_empty()
        {
            catalog_sources.push(env_url.trim().to_owned());
        }
        for local in [
            req.job_dir.join("donor_catalog.json"),
            req.data_root.join("donor_catalog.json"),
        ] {
            if local.is_file() {
                catalog_sources.push(local.to_string_lossy().into_owned());
            }
        }

        for src in catalog_sources {
            match catalog::load_catalog_candidates(&self.client, &src, req.episode_number, studio)
                .await
            {
                Ok(found) => {
                    catalog_count += found.len();
                    candidates.extend(found);
                }
                Err(err) => {
                    tracing::warn!(source = %src, error = %err, "Donor catalog lookup failed");
                    errors.push(format!("catalog({src}): {err:#}"));
                }
            }
        }

        // 3. Студийные авто-адаптеры.
        let ctx = ResolveContext {
            client: &self.client,
        };
        for adapter in &self.adapters {
            if !adapter
                .supported_studios()
                .iter()
                .any(|s| studio_matches(s, studio))
            {
                continue;
            }
            match adapter.resolve(&ctx, req.episode_number, studio).await {
                Ok(found) => candidates.extend(found),
                Err(err) => {
                    tracing::warn!(
                        adapter = adapter.id(),
                        episode = req.episode_number,
                        studio,
                        error = %err,
                        "Studio adapter lookup failed"
                    );
                    errors.push(format!("{}: {err:#}", adapter.id()));
                }
            }
        }

        if candidates.is_empty() {
            if errors.is_empty() {
                bail!("источники не найдены (проверьте каталог donor_catalog.json, ссылку URL или локальный файл)");
            }
            bail!("{}", errors.join("; "));
        }

        let dest = cache_target_path(req.donor_cache_dir, studio, req.episode_number);
        let parent = dest
            .parent()
            .context("donor cache target requires a parent directory")?;
        fs::create_dir_all(parent).await?;

        for (idx, candidate) in candidates.iter().enumerate() {
            let origin = if is_fallback {
                ResolutionOrigin::StudioFallback
            } else if idx < direct_url_count {
                ResolutionOrigin::DirectUrl
            } else if idx < direct_url_count + catalog_count {
                ResolutionOrigin::Catalog
            } else {
                ResolutionOrigin::AutoAdapter
            };
            tracing::info!(
                episode = req.episode_number,
                studio,
                provider = %candidate.provider,
                url = %candidate.url_display(),
                "Attempting donor media download"
            );
            match self
                .download_with_retries(
                    req.episode_number,
                    studio,
                    candidate,
                    &dest,
                    torrent_hook,
                    http_opts,
                    on_progress,
                )
                .await
            {
                Ok(validation) => {
                    let size_bytes = fs::metadata(&dest).await?.len();
                    return Ok(ResolvedDonorMedia {
                        episode_number: req.episode_number,
                        studio_used: studio.to_owned(),
                        path: dest,
                        size_bytes,
                        duration_secs: validation.duration_secs,
                        provider: candidate.provider.clone(),
                        origin,
                    });
                }
                Err(err) => {
                    tracing::warn!(
                        episode = req.episode_number,
                        studio,
                        provider = %candidate.provider,
                        error = %err,
                        "Donor download candidate failed"
                    );
                    errors.push(format!("{} [{}]: {err:#}", candidate.provider, candidate.url_display()));
                }
            }
        }

        bail!("все кандидаты завершились ошибкой: {}", errors.join(" | "))
    }

    async fn find_cached_media(
        &self,
        req: &DonorResolveRequest<'_>,
        studio: &str,
    ) -> Option<ResolvedDonorMedia> {
        let mut candidates = cache_candidate_paths(req.donor_cache_dir, studio, req.episode_number);
        if let Some(legacy) = req.legacy_cache_dir {
            candidates.push(
                legacy
                    .join("donors")
                    .join(format!("ep{:05}-{}.media", req.episode_number, studio_slug(studio))),
            );
        }
        #[cfg(windows)]
        if let Some(local_app) = std::env::var_os("LOCALAPPDATA") {
            let app_donors = PathBuf::from(local_app).join("OnePaceSync").join("donors");
            candidates.extend(cache_candidate_paths(&app_donors, studio, req.episode_number));
        }

        for path in candidates {
            if !fs::metadata(&path)
                .await
                .is_ok_and(|meta| meta.is_file() && meta.len() > 0)
            {
                continue;
            }
            let probed = if self.config.validate_ffprobe {
                validate_media_ffprobe(&self.config.ffprobe, &path).await
            } else {
                Ok(MediaValidation {
                    duration_secs: 0.0,
                    audio_streams: 1,
                    video_streams: 1,
                })
            };
            match probed {
                Ok(validation) => {
                    let size_bytes = fs::metadata(&path).await.map(|m| m.len()).unwrap_or(0);
                    return Some(ResolvedDonorMedia {
                        episode_number: req.episode_number,
                        studio_used: studio.to_owned(),
                        path,
                        size_bytes,
                        duration_secs: validation.duration_secs,
                        provider: "local-cache".into(),
                        origin: ResolutionOrigin::LocalCache,
                    });
                }
                Err(err) => {
                    tracing::warn!(path = %path.display(), error = %err, "Ignoring invalid cached donor file");
                }
            }
        }
        None
    }

    async fn download_with_retries(
        &self,
        episode_number: u32,
        studio: &str,
        candidate: &ResolvedCandidate,
        dest: &Path,
        torrent_hook: Option<&dyn TorrentDownloadHook>,
        http_opts: &DonorHttpOptions,
        on_progress: &mut (dyn FnMut(DonorTransferProgress) + Send),
    ) -> Result<MediaValidation> {
        let attempts = self.config.max_retries.max(1);
        let mut last_err = anyhow!("download did not execute");
        for attempt in 1..=attempts {
            let parent = dest.parent().context("destination needs parent directory")?;
            let staging = tempfile::Builder::new()
                .prefix(".donor-dl-")
                .suffix(".part")
                .tempdir_in(parent)?;
            let part = staging.path().join("media.mkv");

            let dl_res = match &candidate.transport {
                SourceTransport::Http { url, referer } => {
                    self.download_http(url, referer.as_deref(), http_opts, &part, on_progress)
                        .await
                }
                SourceTransport::Hls { url, referer } => {
                    self.download_hls(url, referer.as_deref(), http_opts, &part, on_progress)
                        .await
                }
                SourceTransport::Torrent { url, torrent_file } => {
                    if let Some(hook) = torrent_hook {
                        hook.download(
                            episode_number,
                            studio,
                            url,
                            torrent_file.as_deref(),
                            &part,
                            on_progress,
                        )
                        .await
                    } else {
                        Err(anyhow!("torrent download hook is not configured"))
                    }
                }
            };

            match dl_res {
                Ok(()) => {
                    let probed = if self.config.validate_ffprobe {
                        validate_media_ffprobe(&self.config.ffprobe, &part)
                            .await
                            .map_err(|err| err.context("ffprobe validation failed"))
                    } else {
                        Ok(MediaValidation {
                            duration_secs: 0.0,
                            audio_streams: 1,
                            video_streams: 1,
                        })
                    };
                    match probed {
                        Ok(validation) => {
                            persist_atomic(&part, dest).await?;
                            return Ok(validation);
                        }
                        Err(err) => {
                            last_err = err;
                        }
                    }
                }
                Err(err) => {
                    last_err = err;
                }
            }

            if attempt < attempts {
                let delay = Duration::from_millis(500 * u64::from(attempt));
                tokio::time::sleep(delay).await;
            }
        }
        Err(last_err)
    }

    async fn download_http(
        &self,
        url: &str,
        referer: Option<&str>,
        http_opts: &DonorHttpOptions,
        part: &Path,
        on_progress: &mut (dyn FnMut(DonorTransferProgress) + Send),
    ) -> Result<()> {
        let mut req = self
            .client
            .get(url)
            .header("User-Agent", http_opts.effective_user_agent());
        if let Some(referer) = referer.or_else(|| http_opts.effective_referer()) {
            req = req.header("Referer", referer);
        }
        if let Some(cookie) = http_opts.effective_cookie() {
            req = req.header("Cookie", cookie);
        }
        let resp = req.send().await?;
        let status = resp.status();
        if !status.is_success() {
            let server = resp
                .headers()
                .get("server")
                .and_then(|v| v.to_str().ok())
                .map(str::to_owned);
            let body = resp.text().await.unwrap_or_default();
            if let Some(block) =
                url_extractor::detect_block_reason(Some(status.as_u16()), server.as_deref(), &body)
            {
                bail!("{block}");
            }
            bail!("HTTP status {} for url ({url})", status);
        }
        let mut resp = resp;
        let total = resp.content_length();
        let mut file = fs::File::create(part).await?;
        let mut downloaded = 0u64;
        while let Some(chunk) = resp.chunk().await? {
            file.write_all(&chunk).await?;
            downloaded += chunk.len() as u64;
            on_progress(DonorTransferProgress {
                downloaded_bytes: downloaded,
                total_bytes: total,
            });
        }
        if downloaded == 0 {
            bail!("HTTP download returned 0 bytes");
        }
        file.sync_all().await?;
        Ok(())
    }

    async fn download_hls(
        &self,
        url: &str,
        referer: Option<&str>,
        http_opts: &DonorHttpOptions,
        part: &Path,
        on_progress: &mut (dyn FnMut(DonorTransferProgress) + Send),
    ) -> Result<()> {
        let timeout = self.config.stall_timeout;
        let rw_timeout = timeout
            .saturating_mul(2)
            .as_micros()
            .min(i64::MAX as u128)
            .to_string();
        let stderr_path = part.with_extension("ffmpeg.stderr");
        let stderr_file = std::fs::File::create(&stderr_path)?;

        let mut cmd = Command::new(&self.config.ffmpeg);
        #[cfg(windows)]
        cmd.creation_flags(0x0800_0000);
        cmd.args([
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
            "-user_agent",
            http_opts.effective_user_agent(),
        ]);
        let mut extra_headers = String::new();
        if let Some(referer) = referer.or_else(|| http_opts.effective_referer()) {
            extra_headers.push_str(&format!("Referer: {referer}\r\n"));
        }
        if let Some(cookie) = http_opts.effective_cookie() {
            extra_headers.push_str(&format!("Cookie: {cookie}\r\n"));
        }
        if !extra_headers.is_empty() {
            cmd.args(["-headers", &extra_headers]);
        }
        let mut child = cmd
            .args([
                "-i",
                url,
                "-map",
                "0:v:0?",
                "-map",
                "0:a",
                "-c",
                "copy",
                "-f",
                "matroska",
                "-y",
            ])
            .arg(part)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::from(stderr_file))
            .kill_on_drop(true)
            .spawn()
            .with_context(|| format!("failed to spawn ffmpeg at {}", self.config.ffmpeg.display()))?;

        let status = match wait_for_ffmpeg_progress(&mut child, timeout, on_progress).await {
            Ok(status) => status,
            Err(err) => {
                let _ = child.kill().await;
                return Err(err);
            }
        };
        if !status.success() {
            let mut diag = Vec::new();
            if let Ok(file) = fs::File::open(&stderr_path).await {
                let _ = file.take(4096).read_to_end(&mut diag).await;
            }
            bail!(
                "FFmpeg HLS remux failed ({status}): {}",
                String::from_utf8_lossy(&diag).trim()
            );
        }
        let len = fs::metadata(part).await?.len();
        if len == 0 {
            bail!("FFmpeg HLS remux produced an empty file");
        }
        on_progress(DonorTransferProgress {
            downloaded_bytes: len,
            total_bytes: Some(len),
        });
        Ok(())
    }
}

async fn wait_for_ffmpeg_progress(
    child: &mut Child,
    timeout: Duration,
    on_progress: &mut (dyn FnMut(DonorTransferProgress) + Send),
) -> Result<std::process::ExitStatus> {
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| io::Error::other("missing FFmpeg progress pipe"))?;
    let mut lines = BufReader::new(stdout).lines();
    let mut deadline = Instant::now() + timeout;
    let mut max_time_us = 0u64;
    let mut max_bytes = 0u64;
    while let Some(line) = time::timeout_at(deadline, lines.next_line())
        .await
        .map_err(|_| anyhow!("FFmpeg stalled without progress for {timeout:?}"))??
    {
        let Some((key, val)) = line.split_once('=') else {
            continue;
        };
        let Ok(parsed) = val.trim().parse::<u64>() else {
            continue;
        };
        match key {
            "out_time_us" if parsed > max_time_us => {
                max_time_us = parsed;
                deadline = Instant::now() + timeout;
            }
            "total_size" if parsed > max_bytes => {
                max_bytes = parsed;
                deadline = Instant::now() + timeout;
                on_progress(DonorTransferProgress {
                    downloaded_bytes: max_bytes,
                    total_bytes: None,
                });
            }
            _ => {}
        }
    }
    Ok(time::timeout_at(deadline, child.wait())
        .await
        .map_err(|_| anyhow!("FFmpeg stalled waiting for exit after {timeout:?}"))??)
}

async fn persist_atomic(part: &Path, dest: &Path) -> Result<()> {
    if fs::metadata(dest).await.is_ok() {
        let _ = fs::remove_file(dest).await;
    }
    if fs::rename(part, dest).await.is_err() {
        fs::copy(part, dest).await?;
        let _ = fs::remove_file(part).await;
    }
    Ok(())
}

/// Проверяет локальный медиафайл через `ffprobe`: непустой файл, длительность > 1 с и минимум 1 аудиодорожка.
pub async fn validate_media_ffprobe(ffprobe: &Path, path: &Path) -> Result<MediaValidation> {
    let meta = fs::metadata(path)
        .await
        .with_context(|| format!("missing media file {}", path.display()))?;
    if !meta.is_file() || meta.len() == 0 {
        bail!("empty or non-regular media file {}", path.display());
    }
    let mut cmd = Command::new(ffprobe);
    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000);
    let output = cmd
        .args([
            "-v",
            "error",
            "-show_entries",
            "format=duration",
            "-show_entries",
            "stream=codec_type",
            "-of",
            "json",
        ])
        .arg(path)
        .stdin(Stdio::null())
        .output()
        .await
        .with_context(|| format!("failed to run ffprobe at {}", ffprobe.display()))?;

    if !output.status.success() {
        bail!(
            "ffprobe failed on {} ({}): {}",
            path.display(),
            output.status,
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }

    #[derive(Deserialize)]
    struct ProbeOut {
        #[serde(default)]
        streams: Vec<ProbeStream>,
        format: Option<ProbeFormat>,
    }
    #[derive(Deserialize)]
    struct ProbeStream {
        codec_type: Option<String>,
    }
    #[derive(Deserialize)]
    struct ProbeFormat {
        duration: Option<String>,
    }

    let parsed: ProbeOut = serde_json::from_slice(&output.stdout)
        .with_context(|| format!("invalid ffprobe JSON for {}", path.display()))?;
    let duration_secs = parsed
        .format
        .and_then(|f| f.duration)
        .and_then(|d| d.parse::<f64>().ok())
        .unwrap_or(0.0);
    if !duration_secs.is_finite() || duration_secs <= 1.0 {
        bail!(
            "invalid media duration ({duration_secs:.2}s) in {}",
            path.display()
        );
    }
    let audio_streams = parsed
        .streams
        .iter()
        .filter(|s| s.codec_type.as_deref() == Some("audio"))
        .count();
    let video_streams = parsed
        .streams
        .iter()
        .filter(|s| s.codec_type.as_deref() == Some("video"))
        .count();
    if audio_streams == 0 {
        bail!("no audio streams found in {}", path.display());
    }
    Ok(MediaValidation {
        duration_secs,
        audio_streams,
        video_streams,
    })
}

/// Если в русском доноре ровно одна аудиодорожка и её тег языка пуст или `und`, возвращает её индекс для автоматического выбора на `Ingest`.
pub async fn detect_single_untagged_donor_audio_stream(
    ffprobe: &Path,
    path: &Path,
) -> Option<u32> {
    if !fs::metadata(path).await.is_ok_and(|m| m.is_file() && m.len() > 0) {
        return None;
    }
    let mut cmd = Command::new(ffprobe);
    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000);
    let output = cmd
        .args([
            "-v",
            "error",
            "-select_streams",
            "a",
            "-show_entries",
            "stream=index:stream_tags=language",
            "-of",
            "json",
        ])
        .arg(path)
        .stdin(Stdio::null())
        .output()
        .await
        .ok()?;
    if !output.status.success() {
        return None;
    }

    #[derive(Deserialize)]
    struct AudioProbe {
        #[serde(default)]
        streams: Vec<AudioStreamRow>,
    }
    #[derive(Deserialize)]
    struct AudioStreamRow {
        index: u32,
        #[serde(default)]
        tags: AudioTags,
    }
    #[derive(Default, Deserialize)]
    struct AudioTags {
        language: Option<String>,
    }

    let parsed: AudioProbe = serde_json::from_slice(&output.stdout).ok()?;
    if parsed.streams.len() != 1 {
        return None;
    }
    let stream = &parsed.streams[0];
    let lang = stream
        .tags
        .language
        .as_deref()
        .map(str::trim)
        .unwrap_or("")
        .to_ascii_lowercase();
    if lang.is_empty() || lang == "und" || lang == "unk" || lang == "rus" || lang == "ru" {
        Some(stream.index)
    } else {
        None
    }
}

/// Записывает или обновляет `<job_dir>/sources.json` автоматически разрешёнными путями перед `Match`.
pub fn register_job_sources(
    job_dir: &Path,
    episode_id: &str,
    one_pace_path: &Path,
    donor_paths: &[PathBuf],
    studio: &str,
) -> Result<()> {
    let Some(primary_donor) = donor_paths.first() else {
        bail!("cannot register empty donor paths for {episode_id}");
    };
    let sources_path = job_dir.join("sources.json");
    let mut map: BTreeMap<String, serde_json::Value> = if sources_path.is_file() {
        std::fs::read(&sources_path)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    } else {
        BTreeMap::new()
    };
    let abs = |p: &Path| -> PathBuf {
        std::path::absolute(p).unwrap_or_else(|_| p.to_path_buf())
    };
    let abs_donors: Vec<PathBuf> = donor_paths.iter().map(|p| abs(p)).collect();
    map.insert(
        episode_id.to_owned(),
        serde_json::json!({
            "one_pace": abs(one_pace_path),
            "donor": abs(primary_donor),
            "donors": abs_donors,
            "studio": studio,
        }),
    );
    std::fs::create_dir_all(job_dir)?;
    let mut tmp = tempfile::NamedTempFile::new_in(job_dir)?;
    serde_json::to_writer_pretty(&mut tmp, &map)?;
    std::io::Write::write_all(&mut tmp, b"\n")?;
    tmp.as_file().sync_all()?;
    tmp.persist(&sources_path).map_err(|e| e.error)?;
    Ok(())
}

pub fn cache_target_path(donor_cache_dir: &Path, studio: &str, episode_number: u32) -> PathBuf {
    donor_cache_dir
        .join(studio_slug(studio))
        .join(format!("ep_{episode_number:04}.mkv"))
}

fn cache_candidate_paths(donor_cache_dir: &Path, studio: &str, episode_number: u32) -> Vec<PathBuf> {
    let dir = donor_cache_dir.join(studio_slug(studio));
    let mut out = Vec::new();
    for stem in [
        format!("ep_{episode_number:04}"),
        format!("ep_{episode_number:03}"),
        format!("{episode_number:04}"),
        format!("{episode_number:03}"),
    ] {
        for ext in ["mkv", "mp4", "m4a", "aac", "flv", "media"] {
            out.push(dir.join(format!("{stem}.{ext}")));
        }
    }
    out
}

pub fn studio_slug(studio: &str) -> String {
    match canonical_studio_key(studio).as_str() {
        "anilibria" => "anilibria".into(),
        "oprus" => "oprus".into(),
        "studioband" => "studio_band".into(),
        "2x2" => "2x2".into(),
        "animedia" => "animedia".into(),
        "shachiburi" => "shachiburi".into(),
        "anidub" => "anidub".into(),
        "persona99" => "persona99".into(),
        "jam" => "jam".into(),
        _ => studio
            .trim()
            .chars()
            .map(|c| {
                if c.is_alphanumeric() {
                    c.to_lowercase().next().unwrap_or(c)
                } else {
                    '_'
                }
            })
            .collect(),
    }
}

pub fn canonical_studio_key(studio: &str) -> String {
    let lower = studio.trim().to_lowercase();
    if lower.contains("anilibria") || lower.contains("aniliberty") || lower.contains("анилибрия") {
        "anilibria".into()
    } else if lower.contains("опурус") || lower.contains("oprus") {
        "oprus".into()
    } else if lower.contains("студийная банда")
        || lower.contains("studio band")
        || lower.contains("studioband")
    {
        "studioband".into()
    } else if lower.contains("2x2") || lower.contains("2х2") {
        "2x2".into()
    } else if lower.contains("animedia") || lower.contains("анимедиа") {
        "animedia".into()
    } else if lower.contains("shachiburi") || lower.contains("шачибури") {
        "shachiburi".into()
    } else if lower.contains("anidub") || lower.contains("анидаб") {
        "anidub".into()
    } else if lower.contains("persona99") || lower.contains("персона") {
        "persona99".into()
    } else if lower == "jam" || lower.contains("jam club") || lower.contains("джем") {
        "jam".into()
    } else {
        lower
    }
}

pub fn studio_matches(candidate: &str, requested: &str) -> bool {
    let c = canonical_studio_key(candidate);
    let r = canonical_studio_key(requested);
    !c.is_empty() && c == r
}
