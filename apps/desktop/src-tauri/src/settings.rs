use std::{
    fs,
    path::{Path, PathBuf},
    sync::{OnceLock, RwLock},
};

use anyhow::{Context, Result};
use audio_engine::donor_resolver::ExtendedAppSettings;
use core_types::{AppSettings, EpisodeCatalogEntry};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State, WebviewWindow};

const DEFAULT_SETTINGS_FILE: &str = "settings.json";
const KIM_VOCAL_FILE: &str = "Kim_Vocal_2.weights-fp16-v1.onnx";
const WHISPER_MODELS: [&str; 2] = ["ggml-small-q5_1.bin", "ggml-base-q5_1.bin"];

pub(crate) struct SettingsManager {
    pub settings_path: PathBuf,
    pub data_root: PathBuf,
    pub portable_mode: bool,
    current: RwLock<ExtendedAppSettings>,
}

static GLOBAL_PATHS: OnceLock<RwLock<(PathBuf, ExtendedAppSettings)>> = OnceLock::new();

fn global_store() -> &'static RwLock<(PathBuf, ExtendedAppSettings)> {
    GLOBAL_PATHS.get_or_init(|| RwLock::new((PathBuf::from("."), ExtendedAppSettings::default())))
}

fn normalize_extended(mut settings: ExtendedAppSettings) -> ExtendedAppSettings {
    settings.core = settings.core.normalized();
    if settings.donor_cache_dir.trim().is_empty() {
        settings.donor_cache_dir = "cache/donors".into();
    }
    if settings
        .donor_catalog_url
        .as_deref()
        .is_some_and(|s| s.trim().is_empty())
    {
        settings.donor_catalog_url = None;
    }
    settings
}

pub(crate) fn update_global_settings(data_root: &Path, settings: &ExtendedAppSettings) {
    let normalized = normalize_extended(settings.clone());
    let mut resolved_runtime = normalized.core.clone();
    resolved_runtime.models_dir = resolve_models_dir(data_root, &resolved_runtime)
        .to_string_lossy()
        .into_owned();
    audio_engine::apply_runtime_settings(&resolved_runtime);
    audio_engine::donor_resolver::apply_settings_env(data_root, &normalized);
    if let Ok(mut guard) = global_store().write() {
        *guard = (data_root.to_owned(), normalized.clone());
    }
    sync_tool_env(data_root, &normalized.core);
}

fn sync_tool_env(data_root: &Path, settings: &AppSettings) {
    let apply = |key: &str, configured: &str, tool: &str| {
        let resolved = resolve_configured_tool(data_root, configured, tool);
        // SAFETY: desktop runs settings updates on the control plane before spawning child tools.
        unsafe {
            if resolved != Path::new(tool) {
                std::env::set_var(key, resolved);
            } else {
                std::env::remove_var(key);
            }
        }
    };
    apply("ONEPACE_FFMPEG_PATH", &settings.ffmpeg_path, "ffmpeg");
    apply("ONEPACE_FFPROBE_PATH", &settings.ffprobe_path, "ffprobe");
}

pub(crate) fn active_settings() -> AppSettings {
    global_store()
        .read()
        .map(|guard| guard.1.core.clone())
        .unwrap_or_default()
}

pub(crate) fn resolve_tool_executable(tool: &str) -> PathBuf {
    let (root, settings) = global_store()
        .read()
        .map(|guard| (guard.0.clone(), guard.1.core.clone()))
        .unwrap_or_else(|_| (PathBuf::from("."), AppSettings::default()));
    let configured = match tool {
        "ffmpeg" => settings.ffmpeg_path.as_str(),
        "ffprobe" => settings.ffprobe_path.as_str(),
        _ => "",
    };
    resolve_configured_tool(&root, configured, tool)
}

pub(crate) fn resolve_configured_tool(data_root: &Path, configured: &str, tool: &str) -> PathBuf {
    let trimmed = configured.trim();
    if !trimmed.is_empty() {
        let candidate = PathBuf::from(trimmed);
        let resolved = if candidate.is_absolute() {
            candidate
        } else {
            data_root.join(candidate)
        };
        if resolved.is_file() {
            return resolved;
        }
    }
    let exe_name = format!("{tool}{}", std::env::consts::EXE_SUFFIX);
    if let Ok(exe) = std::env::current_exe()
        && let Some(exe_dir) = exe.parent()
    {
        for sub in ["", "bin", "resources", "resources/bin"] {
            let candidate = if sub.is_empty() {
                exe_dir.join(&exe_name)
            } else {
                exe_dir.join(sub).join(&exe_name)
            };
            if candidate.is_file() {
                return candidate;
            }
        }
    }
    for sub in ["", "bin", "resources", "resources/bin"] {
        let candidate = if sub.is_empty() {
            data_root.join(&exe_name)
        } else {
            data_root.join(sub).join(&exe_name)
        };
        if candidate.is_file() {
            return candidate;
        }
    }
    let resolved = audio_engine::media::tool_path(Path::new(tool));
    if resolved.is_file() {
        resolved
    } else {
        PathBuf::from(tool)
    }
}

pub(crate) fn resolve_path_from(base: &Path, raw: &str) -> PathBuf {
    let path = PathBuf::from(raw.trim());
    if path.is_absolute() {
        path
    } else {
        base.join(path)
    }
}

pub(crate) fn resolve_models_dir(data_root: &Path, settings: &AppSettings) -> PathBuf {
    let trimmed = settings.models_dir.trim();
    resolve_path_from(data_root, if trimmed.is_empty() { "models" } else { trimmed })
}

fn is_dir_writable(dir: &Path) -> bool {
    tempfile::NamedTempFile::new_in(dir).is_ok()
}

fn is_cargo_target_dir(dir: &Path) -> bool {
    let normalized = dir.to_string_lossy().replace('/', "\\").to_ascii_lowercase();
    normalized.ends_with("\\target\\debug")
        || normalized.ends_with("\\target\\release")
        || normalized.contains("\\target\\debug\\")
        || normalized.contains("\\target\\release\\")
}

pub(crate) fn resolve_settings_location(
    app: &AppHandle,
    data_root: &Path,
) -> (PathBuf, bool) {
    if let Ok(exe) = std::env::current_exe()
        && let Some(exe_dir) = exe.parent()
    {
        let portable = exe_dir.join(DEFAULT_SETTINGS_FILE);
        // Never treat read-only Program Files directories as portable writable storage.
        if portable.is_file() && is_dir_writable(exe_dir) {
            return (portable, true);
        }
        if !is_cargo_target_dir(exe_dir) && is_dir_writable(exe_dir) {
            return (portable, true);
        }
    }
    let root_settings = data_root.join(DEFAULT_SETTINGS_FILE);
    if root_settings.is_file() || crate::workspace_root().is_some() {
        return (root_settings, false);
    }
    if !is_dir_writable(data_root)
        && let Ok(app_data) = app.path().app_local_data_dir()
    {
        return (app_data.join(DEFAULT_SETTINGS_FILE), false);
    }
    (root_settings, false)
}

impl SettingsManager {
    pub fn load_or_init(app: &AppHandle, data_root: &Path) -> Result<Self> {
        let (settings_path, portable_mode) = resolve_settings_location(app, data_root);
        let mut settings = if settings_path.is_file() {
            let bytes = fs::read(&settings_path)
                .with_context(|| format!("Could not read {}", settings_path.display()))?;
            normalize_extended(serde_json::from_slice::<ExtendedAppSettings>(&bytes).unwrap_or_default())
        } else {
            ExtendedAppSettings::default()
        };
        if settings.core.ffmpeg_path.is_empty() {
            let detected = resolve_configured_tool(data_root, "", "ffmpeg");
            if detected.is_file() {
                settings.core.ffmpeg_path = detected.to_string_lossy().into_owned();
            }
        }
        if settings.core.ffprobe_path.is_empty() {
            let detected = resolve_configured_tool(data_root, "", "ffprobe");
            if detected.is_file() {
                settings.core.ffprobe_path = detected.to_string_lossy().into_owned();
            }
        }
        let models = resolve_models_dir(data_root, &settings.core);
        if settings.core.models_dir == "models"
            && models != data_root.join("models")
            && models.is_dir()
        {
            settings.core.models_dir = models.to_string_lossy().into_owned();
        }
        update_global_settings(data_root, &settings);
        if !settings_path.is_file() {
            let _ = write_settings_file(&settings_path, &settings);
        }
        Ok(Self {
            settings_path,
            data_root: data_root.to_owned(),
            portable_mode,
            current: RwLock::new(settings),
        })
    }

    pub fn extended_snapshot(&self) -> ExtendedAppSettings {
        self.current
            .read()
            .map(|guard| guard.clone())
            .unwrap_or_default()
    }

    pub fn snapshot(&self) -> AppSettings {
        self.extended_snapshot().core
    }

    pub fn save(&self, next: ExtendedAppSettings) -> Result<ExtendedAppSettings> {
        let normalized = normalize_extended(next);
        write_settings_file(&self.settings_path, &normalized)?;
        update_global_settings(&self.data_root, &normalized);
        if let Ok(mut guard) = self.current.write() {
            *guard = normalized.clone();
        }
        Ok(normalized)
    }

    pub fn jobs_dir(&self) -> PathBuf {
        resolve_path_from(&self.data_root, &self.snapshot().jobs_dir)
    }

    pub fn cache_dir(&self) -> PathBuf {
        resolve_path_from(&self.data_root, &self.snapshot().cache_dir)
    }

    pub fn donor_cache_dir(&self) -> PathBuf {
        resolve_path_from(&self.data_root, &self.extended_snapshot().donor_cache_dir)
    }

    pub fn output_dir(&self) -> PathBuf {
        resolve_path_from(&self.data_root, &self.snapshot().output_dir)
    }

    pub fn models_dir(&self) -> PathBuf {
        resolve_models_dir(&self.data_root, &self.snapshot())
    }
}

pub(crate) fn write_settings_file(path: &Path, settings: &ExtendedAppSettings) -> Result<()> {
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent)?;
    let mut temp = tempfile::NamedTempFile::new_in(parent)?;
    serde_json::to_writer_pretty(&mut temp, settings)?;
    std::io::Write::write_all(&mut temp, b"\n")?;
    temp.as_file().sync_all()?;
    temp.persist(path).map_err(|error| error.error)?;
    Ok(())
}

#[derive(Serialize)]
pub struct ToolCheckStatus {
    pub ok: bool,
    pub path: String,
    pub detail: String,
}

#[derive(Serialize)]
pub struct InferenceProbeStatus {
    pub selected: String,
    pub resolved: String,
    pub active: String,
}

#[derive(Serialize)]
pub struct RuntimeDiagnostics {
    pub settings_path: String,
    pub portable_mode: bool,
    pub ffmpeg: ToolCheckStatus,
    pub ffprobe: ToolCheckStatus,
    pub kim_vocal_2: ToolCheckStatus,
    pub whisper_model: ToolCheckStatus,
    pub inference_provider: InferenceProbeStatus,
    pub suggested_ffmpeg_path: String,
    pub suggested_ffprobe_path: String,
    pub suggested_models_dir: String,
}

fn check_tool_binary(path: &Path, version_arg: &str) -> ToolCheckStatus {
    let mut cmd = std::process::Command::new(path);
    cmd.arg(version_arg);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    match cmd.output() {
        Ok(output) if output.status.success() => {
            let line = String::from_utf8_lossy(&output.stdout)
                .lines()
                .next()
                .unwrap_or("Ready")
                .trim()
                .to_owned();
            ToolCheckStatus {
                ok: true,
                path: path.to_string_lossy().into_owned(),
                detail: line,
            }
        }
        Ok(output) => ToolCheckStatus {
            ok: false,
            path: path.to_string_lossy().into_owned(),
            detail: format!("Exited with {}", output.status),
        },
        Err(error) => ToolCheckStatus {
            ok: false,
            path: path.to_string_lossy().into_owned(),
            detail: format!("Not found ({error})"),
        },
    }
}

pub(crate) fn probe_diagnostics(
    manager: &SettingsManager,
    override_settings: Option<AppSettings>,
) -> RuntimeDiagnostics {
    let effective = override_settings
        .unwrap_or_else(|| manager.snapshot())
        .normalized();
    let ffmpeg_resolved = resolve_configured_tool(&manager.data_root, &effective.ffmpeg_path, "ffmpeg");
    let ffprobe_resolved =
        resolve_configured_tool(&manager.data_root, &effective.ffprobe_path, "ffprobe");
    let models_dir = resolve_models_dir(&manager.data_root, &effective);

    let ffmpeg = check_tool_binary(&ffmpeg_resolved, "-version");
    let ffprobe = check_tool_binary(&ffprobe_resolved, "-version");

    let kim_path = models_dir.join(KIM_VOCAL_FILE);
    let kim_vocal_2 = if kim_path.is_file() {
        ToolCheckStatus {
            ok: true,
            path: kim_path.to_string_lossy().into_owned(),
            detail: "Local Kim_Vocal_2 weights ready".into(),
        }
    } else {
        ToolCheckStatus {
            ok: false,
            path: kim_path.to_string_lossy().into_owned(),
            detail: "Will auto-download into models directory on first separation".into(),
        }
    };

    let whisper_found = WHISPER_MODELS
        .iter()
        .map(|name| models_dir.join(name))
        .find(|path| path.is_file());
    let whisper_model = match whisper_found {
        Some(path) => ToolCheckStatus {
            ok: true,
            path: path.to_string_lossy().into_owned(),
            detail: format!(
                "{} ready",
                path.file_name().unwrap_or_default().to_string_lossy()
            ),
        },
        None => ToolCheckStatus {
            ok: false,
            path: models_dir.join(WHISPER_MODELS[1]).to_string_lossy().into_owned(),
            detail: "Will auto-download ggml-base-q5_1.bin on first transcription".into(),
        },
    };

    let resolved_provider =
        audio_engine::vocal_separation::probe_inference_provider(&effective.inference_device, &models_dir);
    let active_provider = audio_engine::vocal_separation::active_inference_provider();

    let suggested_ffmpeg_path = if ffmpeg.ok {
        ffmpeg_resolved.to_string_lossy().into_owned()
    } else {
        effective.ffmpeg_path.clone()
    };
    let suggested_ffprobe_path = if ffprobe.ok {
        ffprobe_resolved.to_string_lossy().into_owned()
    } else {
        effective.ffprobe_path.clone()
    };

    RuntimeDiagnostics {
        settings_path: manager.settings_path.to_string_lossy().into_owned(),
        portable_mode: manager.portable_mode,
        ffmpeg,
        ffprobe,
        kim_vocal_2,
        whisper_model,
        inference_provider: InferenceProbeStatus {
            selected: effective.inference_device,
            resolved: resolved_provider.into(),
            active: active_provider,
        },
        suggested_ffmpeg_path,
        suggested_ffprobe_path,
        suggested_models_dir: models_dir.to_string_lossy().into_owned(),
    }
}

#[tauri::command]
pub(crate) async fn get_app_settings(
    state: State<'_, crate::Dashboard>,
) -> Result<ExtendedAppSettings, String> {
    Ok(state.settings.extended_snapshot())
}

#[tauri::command]
pub(crate) async fn save_app_settings(
    app: AppHandle,
    state: State<'_, crate::Dashboard>,
    settings: ExtendedAppSettings,
) -> Result<ExtendedAppSettings, String> {
    let saved = state
        .settings
        .save(settings)
        .map_err(|error| format!("{error:#}"))?;
    let jobs = resolve_path_from(&state.root, &saved.core.jobs_dir);
    let cache = resolve_path_from(&state.root, &saved.core.cache_dir);
    let donor_cache = resolve_path_from(&state.root, &saved.donor_cache_dir);
    let output = resolve_path_from(&state.root, &saved.core.output_dir);
    let _ = fs::create_dir_all(&jobs);
    let _ = fs::create_dir_all(&cache);
    let _ = fs::create_dir_all(&donor_cache);
    let _ = fs::create_dir_all(&output);
    let scope = app.asset_protocol_scope();
    let _ = scope.allow_directory(&jobs, true);
    let _ = scope.allow_directory(&cache, true);
    let _ = scope.allow_directory(&donor_cache, true);
    let _ = scope.allow_directory(&output, true);
    if let Some(export_dir) = saved.core.export_library_dir.as_deref() {
        let export = resolve_path_from(&state.root, export_dir);
        let _ = fs::create_dir_all(&export);
        let _ = scope.allow_directory(&export, true);
    }
    Ok(saved)
}

#[tauri::command]
pub(crate) async fn detect_runtime_paths(
    state: State<'_, crate::Dashboard>,
    settings: Option<ExtendedAppSettings>,
) -> Result<RuntimeDiagnostics, String> {
    let root = state.root.clone();
    let path = state.settings.settings_path.clone();
    let portable = state.settings.portable_mode;
    let current = state.settings.extended_snapshot();
    tokio::task::spawn_blocking(move || {
        let snapshot = SettingsManager {
            settings_path: path,
            data_root: root,
            portable_mode: portable,
            current: RwLock::new(current),
        };
        probe_diagnostics(&snapshot, settings.map(|ext| ext.core))
    })
    .await
    .map_err(|error| format!("Runtime probe failed: {error}"))
}

#[tauri::command]
pub(crate) async fn pick_directory_or_file(
    window: WebviewWindow,
    kind: String,
    title: Option<String>,
) -> Result<Option<String>, String> {
    tokio::task::spawn_blocking(move || pick_native(&window, &kind, title.as_deref()))
        .await
        .map_err(|error| format!("Picker task failed: {error}"))?
        .map_err(|error| format!("{error:#}"))
}

#[cfg(windows)]
fn pick_native(window: &WebviewWindow, kind: &str, title: Option<&str>) -> Result<Option<String>> {
    let hwnd = window
        .hwnd()
        .context("Could not inspect window handle")?
        .0;
    if kind.eq_ignore_ascii_case("directory") || kind.eq_ignore_ascii_case("folder") {
        return pick_directory_win32(hwnd, title.unwrap_or("Выберите папку"));
    }
    if kind.eq_ignore_ascii_case("media") {
        return pick_media_file_win32(hwnd, title.unwrap_or("Выберите видео или аудиофайл"));
    }
    pick_file_win32(hwnd, title.unwrap_or("Select Executable or File"))
}

#[cfg(windows)]
fn pick_media_file_win32(hwnd: *mut core::ffi::c_void, title: &str) -> Result<Option<String>> {
    let filter: Vec<u16> = "Видео и аудио (*.mkv;*.mp4;*.avi;*.mov;*.webm;*.mka;*.mp3;*.flac;*.wav)\0*.mkv;*.mp4;*.avi;*.mov;*.webm;*.mka;*.mp3;*.flac;*.wav\0Все файлы (*.*)\0*.*\0\0"
        .encode_utf16()
        .collect();
    pick_file_win32_with_filter(hwnd, title, &filter)
}

#[cfg(windows)]
fn pick_file_win32(hwnd: *mut core::ffi::c_void, title: &str) -> Result<Option<String>> {
    let filter: Vec<u16> = "Executables & Libraries (*.exe;*.dll)\0*.exe;*.dll\0All Files (*.*)\0*.*\0\0"
        .encode_utf16()
        .collect();
    pick_file_win32_with_filter(hwnd, title, &filter)
}

#[cfg(windows)]
fn pick_file_win32_with_filter(
    hwnd: *mut core::ffi::c_void,
    title: &str,
    filter: &[u16],
) -> Result<Option<String>> {
    use windows_sys::Win32::UI::Controls::Dialogs::{
        GetOpenFileNameW, OFN_FILEMUSTEXIST, OFN_NOCHANGEDIR, OFN_PATHMUSTEXIST, OPENFILENAMEW,
    };

    let mut title_wide: Vec<u16> = title.encode_utf16().collect();
    title_wide.push(0);
    let mut file_buf = vec![0u16; 1024];
    let mut ofn = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: hwnd,
        lpstrFilter: filter.as_ptr(),
        nFilterIndex: 1,
        lpstrFile: file_buf.as_mut_ptr(),
        nMaxFile: file_buf.len() as u32,
        lpstrTitle: title_wide.as_ptr(),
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
    Ok((!selected.trim().is_empty()).then_some(selected))
}

#[cfg(windows)]
fn pick_directory_win32(hwnd: *mut core::ffi::c_void, title: &str) -> Result<Option<String>> {
    use windows_sys::Win32::System::Com::CoTaskMemFree;
    use windows_sys::Win32::UI::Shell::{
        BIF_NEWDIALOGSTYLE, BIF_RETURNONLYFSDIRS, BROWSEINFOW, SHBrowseForFolderW,
        SHGetPathFromIDListW,
    };

    let mut title_wide: Vec<u16> = title.encode_utf16().collect();
    title_wide.push(0);
    let mut bi: BROWSEINFOW = unsafe { std::mem::zeroed() };
    bi.hwndOwner = hwnd;
    bi.lpszTitle = title_wide.as_ptr();
    bi.ulFlags = BIF_RETURNONLYFSDIRS | BIF_NEWDIALOGSTYLE;
    let pidl = unsafe { SHBrowseForFolderW(&mut bi) };
    if pidl.is_null() {
        return Ok(None);
    }
    let mut path_buf = vec![0u16; 1024];
    let ok = unsafe { SHGetPathFromIDListW(pidl, path_buf.as_mut_ptr()) };
    unsafe { CoTaskMemFree(pidl.cast()) };
    if ok == 0 {
        return Ok(None);
    }
    let end = path_buf
        .iter()
        .position(|&ch| ch == 0)
        .unwrap_or(path_buf.len());
    let selected = String::from_utf16_lossy(&path_buf[..end]);
    Ok((!selected.trim().is_empty()).then_some(selected))
}

#[cfg(not(windows))]
fn pick_native(_window: &WebviewWindow, _kind: &str, _title: Option<&str>) -> Result<Option<String>> {
    Ok(None)
}

pub(crate) fn post_approve_housekeeping(
    data_root: &Path,
    job_dir: &Path,
    episode_id: &str,
    studio: &str,
    catalog: &[EpisodeCatalogEntry],
    settings: &AppSettings,
) -> Result<()> {
    if let Some(target) = pipeline::post_approve_housekeeping(
        data_root,
        job_dir,
        episode_id,
        studio,
        catalog,
        settings,
    )? {
        tracing::info!(exported = %target.display(), "Exported AutoApprove episode to library");
    }
    Ok(())
}

#[tauri::command]
pub(crate) fn check_required_models(
    state: State<'_, crate::Dashboard>,
) -> audio_engine::models::RequiredModelsStatus {
    audio_engine::models::check_required_models(&state.settings.models_dir())
}

#[tauri::command]
pub(crate) async fn download_required_models(
    app: AppHandle,
    state: State<'_, crate::Dashboard>,
) -> Result<audio_engine::models::RequiredModelsStatus, String> {
    let dir = state.settings.models_dir();
    audio_engine::models::ensure_required_models(&dir, |progress| {
        let _ = app.emit("model-download-progress", &progress);
    })
    .await
    .map_err(|error| format!("{error:#}"))
}
