mod fallback;
mod mpv;
mod surface;

use std::{
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard},
};

use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use tauri::{Emitter, Manager, State, WebviewUrl, WebviewWindow, WebviewWindowBuilder, WindowEvent};

use crate::{BridgeResult, bridge};
use mpv::{Mpv, Update};

const LABEL: &str = "player";
const MIN_SPEED: f64 = 0.5;
const MAX_SPEED: f64 = 3.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum MediaKind {
    FinalMkv,
    QaReel,
    PreviewSlice,
}

#[derive(Clone, Copy)]
struct ReloadRestore {
    position: f64,
    audio_mode: Option<AudioMode>,
    paused: Option<bool>,
    speed: Option<f64>,
}

#[derive(Clone, Default)]
pub(super) struct Player {
    data: Arc<Mutex<Inner>>,
    lifecycle: Arc<tokio::sync::Mutex<()>>,
}

#[derive(Default, Deserialize, Serialize)]
struct PlayerSettings {
    #[serde(default)]
    libmpv_path: Option<PathBuf>,
}

#[derive(Clone, Serialize)]
pub(super) struct PlayerBackendStatus {
    pub backend: &'static str,
    pub libmpv_loaded: bool,
    pub libmpv_path: Option<PathBuf>,
    pub configured_libmpv_path: Option<PathBuf>,
    pub diagnostic: Option<String>,
}

#[derive(Default)]
struct Inner {
    job_id: Option<String>,
    media_kind: Option<MediaKind>,
    marker_id: Option<String>,
    rebuilding: bool,
    pending_seek: Option<f64>,
    pending_reload: Option<ReloadRestore>,
    media: Option<(PathBuf, String)>,
    surface: Option<surface::Surface>,
    session: Option<Session>,
    settings_path: Option<PathBuf>,
    cache_dir: Option<PathBuf>,
    configured_libmpv_path: Option<PathBuf>,
    backend_status: Option<PlayerBackendStatus>,
}

pub(super) struct MarkerSeek {
    pub seconds: f64,
    pub id: Option<String>,
}

#[derive(Clone, Copy, Deserialize)]
pub(super) struct Viewport {
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    hidden: bool,
}

impl Viewport {
    fn validate(self) -> Result<()> {
        ensure!(
            (0..=32_768).contains(&self.x)
                && (0..=32_768).contains(&self.y)
                && (1..=32_768).contains(&self.width)
                && (1..=32_768).contains(&self.height),
            "Invalid video viewport"
        );
        Ok(())
    }
}

impl Player {
    pub fn configure(&self, settings_path: PathBuf, cache_dir: PathBuf) {
        let configured = fs::read(&settings_path)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<core_types::AppSettings>(&bytes).ok())
            .and_then(|settings| settings.libmpv_path)
            .map(PathBuf::from)
            .or_else(|| {
                fs::read(&settings_path)
                    .ok()
                    .and_then(|bytes| serde_json::from_slice::<PlayerSettings>(&bytes).ok())
                    .and_then(|settings| settings.libmpv_path)
            });
        if let Ok(mut data) = self.lock() {
            data.settings_path = Some(settings_path);
            data.cache_dir = Some(cache_dir);
            data.configured_libmpv_path = configured;
        }
    }

    fn lock(&self) -> Result<MutexGuard<'_, Inner>> {
        self.data
            .lock()
            .map_err(|_| anyhow::anyhow!("Player state is unavailable"))
    }

    pub fn is_rebuilding(&self, job_id: &str) -> bool {
        self.lock()
            .map(|data| data.rebuilding && data.job_id.as_deref() == Some(job_id))
            .unwrap_or(false)
    }

    pub async fn open_media(
        &self,
        app: &tauri::AppHandle,
        job_id: String,
        kind: MediaKind,
        path: PathBuf,
        title: String,
        seek: Option<MarkerSeek>,
    ) -> Result<()> {
        let _operation = self.lifecycle.lock().await;
        let existing = app.get_webview_window(LABEL);
        let seek_seconds = seek.as_ref().map(|marker| marker.seconds);
        {
            let mut player = self.lock()?;
            let same_file = player
                .media
                .as_ref()
                .is_some_and(|(current, _)| *current == path)
                && !player.rebuilding;
            player.job_id = Some(job_id);
            player.media_kind = Some(kind);
            player.marker_id = seek.and_then(|marker| marker.id);
            player.rebuilding = false;
            player.pending_reload = None;

            if let Some(session) = &mut player.session {
                if same_file && session.loaded {
                    if let Some(seconds) = seek_seconds {
                        session.seek_exact(seconds)?;
                    }
                } else {
                    let restore = seek_seconds.map(|position| ReloadRestore {
                        position,
                        audio_mode: None,
                        paused: None,
                        speed: None,
                    });
                    session.load(&path, &title, restore)?;
                }
                player.pending_seek = None;
            } else {
                player.pending_seek = seek_seconds;
            }
            player.media = Some((path, title));
        }
        if let Some(window) = existing {
            let fallback_active = self.lock().is_ok_and(|data| data.session.is_none());
            if fallback_active {
                let _ = app.emit_to(LABEL, "player-media-changed", ());
            }
            window.unminimize()?;
            window.set_focus()?;
            return Ok(());
        }
        let window = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("player.html".into()))
            .title("OnePace Sync · Player")
            .inner_size(1160.0, 780.0)
            .min_inner_size(640.0, 480.0)
            .build()?;
        let player = self.clone();
        let owner = window.clone();
        window.on_window_event(move |event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                if owner.emit_to(LABEL, "player-close-requested", false).is_ok() {
                    return;
                }
                let player = player.clone();
                let owner = owner.clone();
                tauri::async_runtime::spawn(async move {
                    let _operation = player.lifecycle.lock().await;
                    let session = player.lock().ok().and_then(|mut data| {
                        data.surface = None;
                        data.session.take()
                    });
                    // mpv can send window messages while tearing down. Leave the
                    // Tauri UI thread free and keep the parent alive until it exits.
                    let _ = tauri::async_runtime::spawn_blocking(move || drop(session)).await;
                    let _ = owner.destroy();
                });
            }
        });
        Ok(())
    }

    /// Stops playback of `job_id`'s MKV before an audio rebuild so FFmpeg can atomically replace
    /// `final.mkv` on Windows without sharing-violation errors, capturing state for auto-reload.
    pub async fn suspend_for_rebuild(&self, job_id: &str) -> Result<()> {
        let _operation = self.lifecycle.lock().await;
        let mut player = self.lock()?;
        if player.job_id.as_deref() != Some(job_id) {
            return Ok(());
        }
        let final_mkv = player.media_kind == Some(MediaKind::FinalMkv);
        if let Some(session) = &mut player.session {
            let snapshot = final_mkv.then(|| session.snapshot_restore());
            session.unload()?;
            player.pending_reload = snapshot;
        }
        player.rebuilding = true;
        Ok(())
    }

    /// Reloads the updated `final.mkv` in `libmpv` after an audio rebuild completes, restoring
    /// playback position, audio mode, speed, and pause state.
    pub async fn reload_after_rebuild(
        &self,
        job_id: &str,
        final_mkv: Option<(PathBuf, String)>,
    ) -> Result<bool> {
        let _operation = self.lifecycle.lock().await;
        let mut player = self.lock()?;
        if player.job_id.as_deref() != Some(job_id) {
            return Ok(false);
        }
        let was_rebuilding = player.rebuilding;
        player.rebuilding = false;
        let restore = player.pending_reload.take();

        let Some((path, title)) = final_mkv else {
            return Ok(false);
        };
        if !was_rebuilding && player.media_kind != Some(MediaKind::FinalMkv) {
            return Ok(false);
        }

        player.media_kind = Some(MediaKind::FinalMkv);
        player.media = Some((path.clone(), title.clone()));
        if let Some(session) = &mut player.session {
            let fallback = restore.or_else(|| session.loaded.then(|| session.snapshot_restore()));
            session.load(&path, &title, fallback)?;
            return Ok(true);
        }
        player.pending_seek = restore.map(|item| item.position);
        Ok(was_rebuilding)
    }

    async fn attach(&self, window: &WebviewWindow, rect: Viewport) -> Result<PlayerBackendStatus> {
        require_player(window)?;
        rect.validate()?;
        let _operation = self.lifecycle.lock().await;
        let (existing, (path, title), pending_seek, rebuilding, configured, has_session) = {
            let data = self.lock()?;
            let path = data.media.clone().context("No playback file selected")?;
            (
                data.surface,
                path,
                data.pending_seek,
                data.rebuilding,
                data.configured_libmpv_path.clone(),
                data.session.is_some(),
            )
        };
        if !has_session {
            if let Err(probe_err) = mpv::probe_library(configured.as_deref()) {
                let mut data = self.lock()?;
                if let Some(old_surface) = data.surface.take() {
                    surface::destroy(window, old_surface);
                }
                let status = PlayerBackendStatus {
                    backend: "webview2_fallback",
                    libmpv_loaded: false,
                    libmpv_path: None,
                    configured_libmpv_path: configured,
                    diagnostic: Some(format!("{probe_err:#}")),
                };
                data.backend_status = Some(status.clone());
                return Ok(status);
            }
        }
        let surface = surface::position(window, existing, rect).await?;
        let mut data = self.lock()?;
        data.surface = Some(surface);
        if data.session.is_none() {
            match Session::new(surface.id(), configured.as_deref()) {
                Ok((mut session, resolved_path)) => {
                    if !rebuilding {
                        let restore = pending_seek.map(|position| ReloadRestore {
                            position,
                            audio_mode: None,
                            paused: None,
                            speed: None,
                        });
                        session.load(&path, &title, restore)?;
                        data.pending_seek = None;
                    }
                    data.session = Some(session);
                    let status = PlayerBackendStatus {
                        backend: "libmpv",
                        libmpv_loaded: true,
                        libmpv_path: Some(resolved_path),
                        configured_libmpv_path: configured,
                        diagnostic: None,
                    };
                    data.backend_status = Some(status.clone());
                    return Ok(status);
                }
                Err(error) => {
                    if let Some(old_surface) = data.surface.take() {
                        surface::destroy(window, old_surface);
                    }
                    let status = PlayerBackendStatus {
                        backend: "webview2_fallback",
                        libmpv_loaded: false,
                        libmpv_path: None,
                        configured_libmpv_path: configured,
                        diagnostic: Some(format!("{error:#}")),
                    };
                    data.backend_status = Some(status.clone());
                    return Ok(status);
                }
            }
        }
        Ok(data.backend_status.clone().unwrap_or(PlayerBackendStatus {
            backend: "libmpv",
            libmpv_loaded: true,
            libmpv_path: None,
            configured_libmpv_path: configured,
            diagnostic: None,
        }))
    }

    fn backend_status(&self) -> Result<PlayerBackendStatus> {
        let configured = {
            let data = self.lock()?;
            if let Some(status) = &data.backend_status {
                return Ok(status.clone());
            }
            data.configured_libmpv_path.clone()
        };
        let status = match mpv::probe_library(configured.as_deref()) {
            Ok(resolved_path) => PlayerBackendStatus {
                backend: "libmpv",
                libmpv_loaded: true,
                libmpv_path: Some(resolved_path),
                configured_libmpv_path: configured,
                diagnostic: None,
            },
            Err(error) => PlayerBackendStatus {
                backend: "webview2_fallback",
                libmpv_loaded: false,
                libmpv_path: None,
                configured_libmpv_path: configured,
                diagnostic: Some(format!("{error:#}")),
            },
        };
        if let Ok(mut data) = self.lock() {
            data.backend_status = Some(status.clone());
        }
        Ok(status)
    }

    async fn set_libmpv_path(
        &self,
        window: &WebviewWindow,
        raw_path: Option<String>,
    ) -> Result<PlayerBackendStatus> {
        let _operation = self.lifecycle.lock().await;
        let normalized = raw_path
            .map(|value| value.trim().to_owned())
            .filter(|value| !value.is_empty())
            .map(PathBuf::from);
        let status = if let Some(ref candidate) = normalized {
            let resolved = mpv::probe_library(Some(candidate))?;
            PlayerBackendStatus {
                backend: "libmpv",
                libmpv_loaded: true,
                libmpv_path: Some(resolved),
                configured_libmpv_path: normalized.clone(),
                diagnostic: None,
            }
        } else {
            match mpv::probe_library(None) {
                Ok(resolved) => PlayerBackendStatus {
                    backend: "libmpv",
                    libmpv_loaded: true,
                    libmpv_path: Some(resolved),
                    configured_libmpv_path: None,
                    diagnostic: None,
                },
                Err(error) => PlayerBackendStatus {
                    backend: "webview2_fallback",
                    libmpv_loaded: false,
                    libmpv_path: None,
                    configured_libmpv_path: None,
                    diagnostic: Some(format!("{error:#}")),
                },
            }
        };

        let (settings_path, old_session, old_surface) = {
            let mut data = self.lock()?;
            data.configured_libmpv_path = normalized.clone();
            data.backend_status = Some(status.clone());
            let old_session = data.session.take();
            let old_surface = data.surface.take();
            (data.settings_path.clone(), old_session, old_surface)
        };
        if let Some(surf) = old_surface {
            surface::destroy(window, surf);
        }
        let _ = tauri::async_runtime::spawn_blocking(move || drop(old_session)).await;
        if let Some(path) = settings_path {
            let mut ext_settings =
                audio_engine::donor_resolver::load_extended_settings(&path).unwrap_or_default();
            ext_settings.core.libmpv_path = normalized.map(|p| p.to_string_lossy().into_owned());
            ext_settings.core = ext_settings.core.normalized();
            crate::settings::write_settings_file(&path, &ext_settings)?;
        }
        Ok(status)
    }

    async fn prepare_fallback(
        &self,
        audio_mode: Option<AudioMode>,
    ) -> Result<fallback::FallbackMedia> {
        let (job_id, media_kind, (path, title), pending_seek, cache_dir) = {
            let mut data = self.lock()?;
            let media = data.media.clone().context("No playback file selected")?;
            let cache = data
                .cache_dir
                .clone()
                .unwrap_or_else(|| PathBuf::from("cache"));
            (
                data.job_id.clone(),
                data.media_kind,
                media,
                data.pending_seek.take(),
                cache,
            )
        };
        fallback::prepare(
            &path,
            &title,
            job_id,
            media_kind,
            &cache_dir,
            audio_mode,
            pending_seek,
        )
        .await
    }

    fn state_snapshot(&self, window: &WebviewWindow) -> Result<PlaybackState> {
        let mut data = self.lock()?;
        let job_id = data.job_id.clone();
        let media_kind = data.media_kind;
        let rebuilding = data.rebuilding;
        let marker_id = data.marker_id.clone();
        let session = data
            .session
            .as_mut()
            .context("The native player has not started")?;
        session.drain(window)?;
        session.state(window, job_id, media_kind, rebuilding, marker_id)
    }

    fn control_snapshot(&self, window: &WebviewWindow, control: Control) -> Result<PlaybackState> {
        let mut data = self.lock()?;
        let job_id = data.job_id.clone();
        let media_kind = data.media_kind;
        let rebuilding = data.rebuilding;
        let marker_id = data.marker_id.clone();
        let session = data
            .session
            .as_mut()
            .context("The native player has not started")?;
        session.drain(window)?;
        if let Control::AuditionAudio { active, job_id: audition_job } = control {
            if job_id.as_deref() == Some(audition_job.as_str())
                && media_kind == Some(MediaKind::FinalMkv)
            {
                session.audition_audio(active)?;
            } else {
                ensure!(!active, "The preview video has changed");
            }
        } else {
            session.control(control, window)?;
        }
        session.state(window, job_id, media_kind, rebuilding, marker_id)
    }
}

fn require_player(window: &WebviewWindow) -> Result<()> {
    ensure!(
        window.label() == LABEL,
        "The command belongs to the player window"
    );
    Ok(())
}

#[tauri::command]
pub(super) async fn player_attach(
    window: WebviewWindow,
    player: State<'_, Player>,
    rect: Viewport,
) -> BridgeResult<PlayerBackendStatus> {
    bridge(player.attach(&window, rect).await)
}

#[tauri::command]
pub(super) fn get_player_backend_status(
    player: State<'_, Player>,
) -> BridgeResult<PlayerBackendStatus> {
    bridge(player.backend_status())
}

#[tauri::command]
pub(super) async fn set_libmpv_path(
    window: WebviewWindow,
    player: State<'_, Player>,
    path: Option<String>,
) -> BridgeResult<PlayerBackendStatus> {
    bridge(player.set_libmpv_path(&window, path).await)
}

#[tauri::command]
pub(super) async fn browse_libmpv_path(window: WebviewWindow) -> BridgeResult<Option<String>> {
    bridge(tokio::task::spawn_blocking(move || browse_dll_file(&window)).await.unwrap_or_else(|error| Err(anyhow::anyhow!("File picker task failed: {error}"))))
}

#[tauri::command]
pub(super) async fn close_player(
    window: WebviewWindow,
    player: State<'_, Player>,
    close_app: Option<bool>,
) -> BridgeResult<()> {
    bridge(
        async {
            require_player(&window)?;
            let _operation = player.lifecycle.lock().await;
            let session = player.lock().ok().and_then(|mut data| {
                data.surface = None;
                data.session.take()
            });
            let _ = tauri::async_runtime::spawn_blocking(move || drop(session)).await;
            if close_app.unwrap_or(false)
                && let Some(main) = window.app_handle().get_webview_window("main")
            {
                let _ = main.destroy();
            }
            let _ = window.destroy();
            Ok(())
        }
        .await,
    )
}

#[tauri::command]
pub(super) async fn player_prepare_fallback(
    window: WebviewWindow,
    player: State<'_, Player>,
    audio_mode: Option<AudioMode>,
) -> BridgeResult<fallback::FallbackMedia> {
    bridge((|| async {
        require_player(&window)?;
        player.prepare_fallback(audio_mode).await
    })().await)
}

#[tauri::command]
pub(super) fn player_state(
    window: WebviewWindow,
    player: State<'_, Player>,
) -> BridgeResult<PlaybackState> {
    bridge((|| {
        require_player(&window)?;
        player.state_snapshot(&window)
    })())
}

#[tauri::command]
pub(super) fn player_control(
    window: WebviewWindow,
    player: State<'_, Player>,
    control: Control,
) -> BridgeResult<PlaybackState> {
    bridge((|| {
        require_player(&window)?;
        player.control_snapshot(&window, control)
    })())
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(super) enum Control {
    TogglePause,
    Seek { seconds: f64 },
    Jump { seconds: f64 },
    Volume { value: f64 },
    ToggleMute,
    AuditionAudio { active: bool, job_id: String },
    Speed { value: f64 },
    SpeedStep { direction: i8 },
    Audio { mode: AudioMode },
    Subtitle { id: Option<i64> },
    Chapter { index: usize },
    Fullscreen,
    ExitFullscreen,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum AudioMode {
    Russian,
    Japanese,
    StereoAb,
}

#[derive(Clone, Serialize)]
struct Subtitle {
    id: i64,
    label: String,
}

#[derive(Clone, Serialize)]
pub(crate) struct Chapter {
    index: usize,
    title: String,
    seconds: f64,
}

#[derive(Serialize)]
pub(super) struct PlaybackState {
    job_id: Option<String>,
    media_kind: Option<MediaKind>,
    rebuilding: bool,
    marker_id: Option<String>,
    title: String,
    embedded: bool,
    loaded: bool,
    error: Option<String>,
    position: f64,
    duration: f64,
    paused: bool,
    seeking: bool,
    muted: bool,
    volume: f64,
    speed: f64,
    fullscreen: bool,
    russian_available: bool,
    japanese_available: bool,
    audio_mode: Option<AudioMode>,
    subtitles: Vec<Subtitle>,
    subtitle: Option<i64>,
    chapters: Vec<Chapter>,
    chapter: Option<usize>,
}

#[derive(Default)]
struct AudioTracks {
    russian: Option<i64>,
    japanese: Option<i64>,
}

struct Session {
    mpv: Mpv,
    embedded: bool,
    title: String,
    loaded: bool,
    error: Option<String>,
    audio: AudioTracks,
    stereo_ab: bool,
    subtitles: Vec<Subtitle>,
    chapters: Vec<Chapter>,
    pending_restore: Option<ReloadRestore>,
    audition_mute: Option<bool>,
}

impl Session {
    fn new(wid: Option<u32>, configured_libmpv: Option<&Path>) -> Result<(Self, PathBuf)> {
        let (mpv, resolved_path) = Mpv::new(wid, configured_libmpv)?;
        Ok((
            Self {
                mpv,
                embedded: wid.is_some(),
                title: String::new(),
                loaded: false,
                error: None,
                audio: AudioTracks::default(),
                stereo_ab: false,
                subtitles: Vec::new(),
                chapters: Vec::new(),
                pending_restore: None,
                audition_mute: None,
            },
            resolved_path,
        ))
    }

    fn snapshot_restore(&self) -> ReloadRestore {
        ReloadRestore {
            position: self.finite("time-pos", 0.0),
            audio_mode: self.current_audio_mode(),
            paused: Some(self.mpv.flag("pause")),
            speed: Some(self.finite("speed", 1.0)),
        }
    }

    fn unload(&mut self) -> Result<()> {
        self.audition_audio(false)?;
        if self.stereo_ab {
            let _ = self.mpv.set("lavfi-complex", "");
        }
        self.mpv.command(&["stop"])?;
        self.mpv.updates();
        self.loaded = false;
        self.error = None;
        self.stereo_ab = false;
        Ok(())
    }

    fn load(&mut self, path: &Path, title: &str, restore: Option<ReloadRestore>) -> Result<()> {
        self.audition_audio(false)?;
        let file = path
            .to_str()
            .context("Playback path must be valid Unicode")?;
        if self.stereo_ab {
            self.mpv.set("lavfi-complex", "")?;
        }
        // Drop events from the previous file before switching the media document.
        self.mpv.updates();
        self.mpv.set("aid", "auto")?;
        self.mpv.set("sid", "auto")?;
        self.mpv.set("pause", "no")?;
        self.mpv.command(&["loadfile", file, "replace"])?;
        self.title = title.to_owned();
        self.loaded = false;
        self.error = None;
        self.audio = AudioTracks::default();
        self.stereo_ab = false;
        self.subtitles.clear();
        self.chapters.clear();
        self.pending_restore = restore;
        Ok(())
    }

    fn seek_exact(&mut self, seconds: f64) -> Result<()> {
        if !seconds.is_finite() {
            return Ok(());
        }
        let max_duration = self.finite("duration", 0.0).max(0.0);
        let clamped = if max_duration > 0.0 {
            seconds.clamp(0.0, max_duration)
        } else {
            seconds.max(0.0)
        };
        self.mpv
            .command(&["seek", &clamped.to_string(), "absolute+exact"])
    }

    fn media_loaded(&mut self) {
        let mut audio = Vec::new();
        let mut subtitles = Vec::new();
        for index in 0..self
            .mpv
            .number::<usize>("track-list/count")
            .unwrap_or_default()
            .min(4096)
        {
            let key = format!("track-list/{index}");
            let Some(id) = self.mpv.number::<i64>(&format!("{key}/id")) else {
                continue;
            };
            let title = self.mpv.get(&format!("{key}/title")).unwrap_or_default();
            let language = self.mpv.get(&format!("{key}/lang")).unwrap_or_default();
            match self.mpv.get(&format!("{key}/type")).as_deref() {
                Some("audio") => audio.push((
                    id,
                    language,
                    title,
                    self.mpv.flag(&format!("{key}/default")),
                )),
                Some("sub") => {
                    let label = match (title.is_empty(), language.is_empty()) {
                        (false, false) => format!("{title} · {language}"),
                        (false, true) => title,
                        (true, false) => language,
                        _ => format!("Subtitle {id}"),
                    };
                    subtitles.push(Subtitle { id, label });
                }
                _ => {}
            }
        }
        // Use real stream identities. Final MKVs generated by the pipeline have
        // language tags; the title also identifies Russian dubs in older exports.
        self.audio.russian = audio
            .iter()
            .filter(|(_, lang, title, _)| {
                language_is(lang, &["ru", "rus"]) || title.eq_ignore_ascii_case("Russian dub")
            })
            .max_by_key(|track| track.3)
            .map(|track| track.0);
        self.audio.japanese = audio
            .iter()
            .filter(|(_, lang, _, _)| language_is(lang, &["ja", "jpn"]))
            .max_by_key(|track| track.3)
            .map(|track| track.0);
        if self.audio.japanese.is_none() && audio.len() == 2 && self.audio.russian.is_some() {
            self.audio.japanese = audio
                .iter()
                .find(|(id, lang, _, _)| {
                    Some(*id) != self.audio.russian && matches!(lang.as_str(), "" | "und" | "unk")
                })
                .map(|track| track.0);
        }
        self.subtitles = subtitles;
        self.chapters = (0..self
            .mpv
            .number::<usize>("chapter-list/count")
            .unwrap_or_default()
            .min(4096))
            .filter_map(|index| {
                let key = format!("chapter-list/{index}");
                let seconds = self.mpv.number(&format!("{key}/time"))?;
                let title = self
                    .mpv
                    .get(&format!("{key}/title"))
                    .filter(|title| !title.is_empty())
                    .unwrap_or_else(|| format!("Chapter {}", index + 1));
                Some(Chapter {
                    index,
                    title,
                    seconds,
                })
            })
            .collect();
        self.loaded = true;
        self.error = None;

        if let Some(restore) = self.pending_restore.take() {
            if let Some(mode) = restore.audio_mode {
                let _ = self.select_audio(mode);
            }
            if let Some(speed) = restore.speed {
                let _ = self.speed(speed);
            }
            if restore.position > 0.0 {
                let _ = self.seek_exact(restore.position);
            }
            if let Some(paused) = restore.paused {
                let _ = self.mpv.set("pause", if paused { "yes" } else { "no" });
            }
        }
    }

    fn drain(&mut self, window: &WebviewWindow) -> Result<()> {
        for update in self.mpv.updates() {
            match update {
                Update::Loaded => self.media_loaded(),
                Update::Failed(error) => {
                    self.loaded = false;
                    self.error = Some(format!("libmpv could not play this media: {error}"));
                }
                Update::Shutdown => {
                    self.loaded = false;
                    self.error = Some(
                        "The native playback window was closed. Reopen the player to continue."
                            .into(),
                    );
                }
                Update::Shortcut(binding) => match binding.as_str() {
                    "onepace-speed-down" if self.loaded => self.step_speed(-1)?,
                    "onepace-speed-up" if self.loaded => self.step_speed(1)?,
                    "onepace-fullscreen" => self.fullscreen(window, None)?,
                    "onepace-exit-fullscreen" => self.fullscreen(window, Some(false))?,
                    _ => {}
                },
            }
        }
        Ok(())
    }

    fn current_audio_mode(&self) -> Option<AudioMode> {
        let aid = self.mpv.number::<i64>("aid");
        if self.stereo_ab {
            Some(AudioMode::StereoAb)
        } else if aid.is_some() && aid == self.audio.russian {
            Some(AudioMode::Russian)
        } else if aid.is_some() && aid == self.audio.japanese {
            Some(AudioMode::Japanese)
        } else {
            None
        }
    }

    fn state(
        &self,
        window: &WebviewWindow,
        job_id: Option<String>,
        media_kind: Option<MediaKind>,
        rebuilding: bool,
        marker_id: Option<String>,
    ) -> Result<PlaybackState> {
        Ok(PlaybackState {
            job_id,
            media_kind,
            rebuilding,
            marker_id,
            title: self.title.clone(),
            embedded: self.embedded,
            loaded: self.loaded,
            error: self.error.clone(),
            position: self.finite("time-pos", 0.0),
            duration: self.finite("duration", 0.0),
            paused: self.mpv.flag("pause"),
            seeking: self.mpv.flag("seeking") || self.mpv.flag("paused-for-cache"),
            muted: self.audition_mute.unwrap_or_else(|| self.mpv.flag("mute")),
            volume: self.finite("volume", 100.0),
            speed: self.finite("speed", 1.0),
            fullscreen: self.is_fullscreen(window)?,
            russian_available: self.audio.russian.is_some(),
            japanese_available: self.audio.japanese.is_some(),
            audio_mode: self.current_audio_mode(),
            subtitles: self.subtitles.clone(),
            subtitle: self.mpv.number("sid"),
            chapters: self.chapters.clone(),
            chapter: self.mpv.number("chapter"),
        })
    }

    fn finite(&self, property: &str, default: f64) -> f64 {
        self.mpv
            .number::<f64>(property)
            .filter(|number| number.is_finite())
            .unwrap_or(default)
    }

    fn step_speed(&mut self, direction: i8) -> Result<()> {
        ensure!(
            matches!(direction, -1 | 1),
            "Invalid playback speed direction"
        );
        let current = self.finite("speed", 1.0);
        self.speed(current + f64::from(direction) * 0.1)
    }

    fn speed(&mut self, value: f64) -> Result<()> {
        ensure!(value.is_finite(), "Invalid playback speed");
        self.mpv.set("audio-pitch-correction", "yes")?;
        self.mpv.set(
            "speed",
            &format!("{:.2}", value.clamp(MIN_SPEED, MAX_SPEED)),
        )
    }

    fn is_fullscreen(&self, window: &WebviewWindow) -> Result<bool> {
        if self.embedded {
            Ok(window.is_fullscreen()?)
        } else {
            Ok(self.mpv.flag("fullscreen"))
        }
    }

    fn fullscreen(&mut self, window: &WebviewWindow, target: Option<bool>) -> Result<()> {
        let enabled = match target {
            Some(value) => value,
            None => !self.is_fullscreen(window)?,
        };
        if self.embedded {
            window.set_fullscreen(enabled)?;
            Ok(())
        } else {
            self.mpv
                .set("fullscreen", if enabled { "yes" } else { "no" })
        }
    }

    fn select_audio(&mut self, mode: AudioMode) -> Result<()> {
        let id = match mode {
            AudioMode::Russian => self.audio.russian.context("Russian dub is unavailable")?,
            AudioMode::Japanese => self
                .audio
                .japanese
                .context("Original Japanese is unavailable")?,
            AudioMode::StereoAb => {
                if self.stereo_ab {
                    return Ok(());
                }
                let jp = self
                    .audio
                    .japanese
                    .context("Stereo A/B requires original Japanese")?;
                let ru = self
                    .audio
                    .russian
                    .context("Stereo A/B requires a Russian dub")?;
                ensure!(jp != ru, "Stereo A/B requires two distinct tracks");
                self.mpv.set("lavfi-complex", &stereo_graph(jp, ru))?;
                self.stereo_ab = true;
                return Ok(());
            }
        };
        if self.stereo_ab {
            self.mpv.set("lavfi-complex", "")?;
            self.stereo_ab = false;
        }
        self.mpv.set("aid", &id.to_string())
    }

    fn audition_audio(&mut self, active: bool) -> Result<()> {
        if active {
            let was_muted = self.audition_mute.unwrap_or_else(|| self.mpv.flag("mute"));
            self.mpv.set("mute", "yes")?;
            self.audition_mute = Some(was_muted);
            ensure!(self.mpv.flag("mute"), "The video audio did not mute");
        } else if !active && let Some(muted) = self.audition_mute {
            self.mpv.set("mute", if muted { "yes" } else { "no" })?;
            self.audition_mute = None;
        }
        Ok(())
    }

    fn control(&mut self, control: Control, window: &WebviewWindow) -> Result<()> {
        match control {
            Control::Fullscreen => return self.fullscreen(window, None),
            Control::ExitFullscreen => return self.fullscreen(window, Some(false)),
            _ => ensure!(self.loaded, "Wait for the media to load"),
        }
        match control {
            Control::TogglePause => {
                if self.mpv.flag("eof-reached") {
                    self.mpv.command(&["seek", "0", "absolute+exact"])?;
                    self.mpv.set("pause", "no")
                } else {
                    self.mpv.command(&["cycle", "pause"])
                }
            }
            Control::Seek { seconds } if seconds.is_finite() => self.seek_exact(seconds),
            Control::Jump { seconds } if seconds.is_finite() => {
                self.mpv
                    .command(&["seek", &seconds.clamp(-60.0, 60.0).to_string(), "relative"])
            }
            Control::Volume { value } if value.is_finite() => {
                self.mpv.set("volume", &value.clamp(0.0, 100.0).to_string())
            }
            Control::ToggleMute => {
                if let Some(muted) = &mut self.audition_mute {
                    *muted = !*muted;
                    Ok(())
                } else {
                    self.mpv.command(&["cycle", "mute"])
                }
            }
            Control::Speed { value } => self.speed(value),
            Control::SpeedStep { direction } => self.step_speed(direction),
            Control::Audio { mode } => self.select_audio(mode),
            Control::Subtitle { id } => {
                ensure!(
                    id.is_none_or(|id| self.subtitles.iter().any(|track| track.id == id)),
                    "Subtitle track is unavailable"
                );
                self.mpv
                    .set("sid", &id.map_or_else(|| "no".into(), |id| id.to_string()))
            }
            Control::Chapter { index } => {
                ensure!(
                    self.chapters.iter().any(|chapter| chapter.index == index),
                    "Chapter is unavailable"
                );
                self.mpv.set("chapter", &index.to_string())
            }
            _ => bail!("Invalid player control"),
        }
    }
}

fn language_is(language: &str, codes: &[&str]) -> bool {
    let language = language.split(['-', '_']).next().unwrap_or_default();
    codes.iter().any(|code| language.eq_ignore_ascii_case(code))
}

fn stereo_graph(jp: i64, ru: i64) -> String {
    format!(
        "[aid{jp}]aformat=channel_layouts=mono[jp];[aid{ru}]aformat=channel_layouts=mono[ru];[jp][ru]join=inputs=2:channel_layout=stereo:map=0.0-FL|1.0-FR[ao]"
    )
}

#[cfg(windows)]
fn browse_dll_file(window: &WebviewWindow) -> Result<Option<String>> {
    use windows_sys::Win32::UI::Controls::Dialogs::{
        GetOpenFileNameW, OFN_FILEMUSTEXIST, OFN_NOCHANGEDIR, OFN_PATHMUSTEXIST, OPENFILENAMEW,
    };

    let hwnd = window
        .hwnd()
        .context("Could not inspect window handle")?
        .0;
    let filter: Vec<u16> = "libmpv DLL (*.dll)\0*.dll\0All Files (*.*)\0*.*\0\0"
        .encode_utf16()
        .collect();
    let title: Vec<u16> = "Select libmpv-2.dll\0".encode_utf16().collect();
    let mut file_buf = vec![0u16; 1024];
    let mut ofn = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: hwnd,
        lpstrFilter: filter.as_ptr(),
        nFilterIndex: 1,
        lpstrFile: file_buf.as_mut_ptr(),
        nMaxFile: file_buf.len() as u32,
        lpstrTitle: title.as_ptr(),
        Flags: OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR,
        ..unsafe { std::mem::zeroed() }
    };
    let ok = unsafe { GetOpenFileNameW(&mut ofn) };
    if ok == 0 {
        return Ok(None);
    }
    let end = file_buf
        .iter()
        .position(|&ch| ch == 0)
        .unwrap_or(file_buf.len());
    let selected = String::from_utf16_lossy(&file_buf[..end]);
    if selected.trim().is_empty() {
        Ok(None)
    } else {
        Ok(Some(selected))
    }
}

#[cfg(not(windows))]
fn browse_dll_file(_window: &WebviewWindow) -> Result<Option<String>> {
    Ok(None)
}
