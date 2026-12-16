use std::{
    ffi::{CStr, CString, c_char, c_int, c_ulong, c_void},
    path::{Path, PathBuf},
    ptr::{self, NonNull},
};

use anyhow::{Context, Result, bail, ensure};
use libloading::Library;

type Handle = *mut c_void;
type SetString = unsafe extern "C" fn(Handle, *const c_char, *const c_char) -> c_int;

#[repr(C)]
struct Event {
    id: c_int,
    error: c_int,
    reply_userdata: u64,
    data: *const c_void,
}

#[repr(C)]
struct EndFile {
    reason: c_int,
    error: c_int,
}

#[repr(C)]
struct ClientMessage {
    count: c_int,
    args: *const *const c_char,
}

struct Api {
    _library: Library,
    version: unsafe extern "C" fn() -> c_ulong,
    create: unsafe extern "C" fn() -> Handle,
    initialize: unsafe extern "C" fn(Handle) -> c_int,
    destroy: unsafe extern "C" fn(Handle),
    option: SetString,
    set: SetString,
    get: unsafe extern "C" fn(Handle, *const c_char) -> *mut c_char,
    command: unsafe extern "C" fn(Handle, *const *const c_char) -> c_int,
    wait: unsafe extern "C" fn(Handle, f64) -> *const Event,
    free: unsafe extern "C" fn(*mut c_void),
    error: unsafe extern "C" fn(c_int) -> *const c_char,
}

impl Api {
    fn from_library(library: Library) -> Result<Self> {
        // SAFETY: these are the documented libmpv C API signatures. The API
        // struct owns the library for the full lifetime of the function pointers.
        unsafe {
            Ok(Self {
                version: *library.get(b"mpv_client_api_version\0")?,
                create: *library.get(b"mpv_create\0")?,
                initialize: *library.get(b"mpv_initialize\0")?,
                destroy: *library.get(b"mpv_terminate_destroy\0")?,
                option: *library.get(b"mpv_set_option_string\0")?,
                set: *library.get(b"mpv_set_property_string\0")?,
                get: *library.get(b"mpv_get_property_string\0")?,
                command: *library.get(b"mpv_command\0")?,
                wait: *library.get(b"mpv_wait_event\0")?,
                free: *library.get(b"mpv_free\0")?,
                error: *library.get(b"mpv_error_string\0")?,
                _library: library,
            })
        }
    }

    fn load(configured: Option<&Path>) -> Result<(Self, PathBuf)> {
        let (library, path) = load_library(configured)?;
        let api = Self::from_library(library)
            .with_context(|| format!("Could not resolve libmpv symbols from {}", path.display()))?;
        // SAFETY: this symbol has no inputs and returns the library's ABI version.
        let version = unsafe { (api.version)() };
        ensure!(
            version >> 16 == 2,
            "{} has libmpv client ABI {}, expected 2",
            path.display(),
            version >> 16
        );
        Ok((api, path))
    }

    fn message(&self, code: c_int) -> String {
        // SAFETY: mpv_error_string returns a static, NUL-terminated string.
        unsafe { CStr::from_ptr((self.error)(code)) }
            .to_string_lossy()
            .into_owned()
    }

    fn check(&self, code: c_int, operation: &str) -> Result<()> {
        ensure!(code >= 0, "{operation}: {}", self.message(code));
        Ok(())
    }
}

pub(super) enum Update {
    Loaded,
    Failed(String),
    Shortcut(String),
    Shutdown,
}

pub(super) struct Mpv {
    api: Api,
    handle: NonNull<c_void>,
}

// SAFETY: libmpv's client functions can be called from different threads. The
// controller serializes access, including mpv_wait_event and event data access.
unsafe impl Send for Mpv {}

pub(super) fn probe_library(configured: Option<&Path>) -> Result<PathBuf> {
    let (_api, path) = Api::load(configured).context("Could not load the libmpv client API")?;
    Ok(path)
}

impl Mpv {
    pub fn new(window_id: Option<u32>, configured: Option<&Path>) -> Result<(Self, PathBuf)> {
        let (api, resolved_path) =
            Api::load(configured).context("Could not load the libmpv client API")?;
        // SAFETY: mpv_create returns an owned handle or NULL on failure.
        let handle = NonNull::new(unsafe { (api.create)() })
            .context("Could not create the libmpv player")?;
        let mut mpv = Self { api, handle };
        for (key, value) in [
            ("config", "no"),
            ("load-scripts", "no"),
            ("autoload-files", "no"),
            ("sub-auto", "no"),
            ("ytdl", "no"),
            ("vo", "gpu"),
            ("hwdec", "auto-safe"),
            ("force-window", "yes"),
            ("idle", "yes"),
            ("keep-open", "yes"),
            ("osc", "no"),
            ("osd-level", "0"),
            ("input-default-bindings", "no"),
            ("input-vo-keyboard", "yes"),
            ("audio-pitch-correction", "yes"),
            ("volume-max", "100"),
            ("alang", "rus,ru,jpn,ja"),
        ] {
            mpv.assign(mpv.api.option, key, value)?;
        }
        if let Some(id) = window_id {
            mpv.assign(mpv.api.option, "wid", &id.to_string())?;
        }
        // SAFETY: the handle was created by this API and has not been initialized yet.
        let code = unsafe { (mpv.api.initialize)(mpv.handle.as_ptr()) };
        mpv.api.check(code, "Initialize libmpv")?;
        for (key, action) in [
            ("[", "script-message onepace-speed-down"),
            ("]", "script-message onepace-speed-up"),
            ("SPACE", "cycle pause"),
            ("LEFT", "seek -5 relative"),
            ("RIGHT", "seek 5 relative"),
            ("f", "script-message onepace-fullscreen"),
            ("ESC", "script-message onepace-exit-fullscreen"),
        ] {
            mpv.command(&["keybind", key, action])?;
        }
        Ok((mpv, resolved_path))
    }

    fn assign(&mut self, function: SetString, key: &str, value: &str) -> Result<()> {
        let name = CString::new(key)?;
        let value = CString::new(value)?;
        // SAFETY: the handle and both string buffers are valid for the synchronous call.
        self.api.check(
            unsafe { function(self.handle.as_ptr(), name.as_ptr(), value.as_ptr()) },
            key,
        )
    }

    pub fn set(&mut self, key: &str, value: &str) -> Result<()> {
        self.assign(self.api.set, key, value)
    }

    pub fn get(&self, key: &str) -> Option<String> {
        let name = CString::new(key).ok()?;
        // SAFETY: libmpv returns a caller-owned string or NULL when unavailable.
        let data = NonNull::new(unsafe { (self.api.get)(self.handle.as_ptr(), name.as_ptr()) })?;
        let value = unsafe { CStr::from_ptr(data.as_ptr()) }
            .to_string_lossy()
            .into_owned();
        unsafe { (self.api.free)(data.as_ptr().cast()) };
        Some(value)
    }

    pub fn number<T: std::str::FromStr>(&self, key: &str) -> Option<T> {
        self.get(key)?.parse().ok()
    }
    pub fn flag(&self, key: &str) -> bool {
        self.get(key).as_deref() == Some("yes")
    }

    pub fn command(&mut self, args: &[&str]) -> Result<()> {
        let name = args.first().context("Missing libmpv command")?;
        let strings = args
            .iter()
            .map(|value| CString::new(*value))
            .collect::<std::result::Result<Vec<_>, _>>()?;
        let pointers: Vec<_> = strings
            .iter()
            .map(|value| value.as_ptr())
            .chain(std::iter::once(ptr::null()))
            .collect();
        // SAFETY: the pointer array and each argument are NUL-terminated and valid for the call.
        self.api.check(
            unsafe { (self.api.command)(self.handle.as_ptr(), pointers.as_ptr()) },
            name,
        )
    }

    pub fn updates(&mut self) -> Vec<Update> {
        const NONE: c_int = 0;
        const SHUTDOWN: c_int = 1;
        const END_FILE: c_int = 7;
        const FILE_LOADED: c_int = 8;
        const CLIENT_MESSAGE: c_int = 16;
        const END_ERROR: c_int = 4;
        let mut updates = Vec::new();
        for _ in 0..256 {
            // SAFETY: mpv_wait_event returns a valid event until the next wait on
            // this handle. Any borrowed event data is copied before the next call.
            let Some(event) = (unsafe { (self.api.wait)(self.handle.as_ptr(), 0.0).as_ref() })
            else {
                break;
            };
            match event.id {
                NONE => break,
                SHUTDOWN => {
                    updates.push(Update::Shutdown);
                    break;
                }
                FILE_LOADED => updates.push(Update::Loaded),
                END_FILE => {
                    if let Some(data) = unsafe { event.data.cast::<EndFile>().as_ref() }
                        .filter(|data| data.reason == END_ERROR)
                    {
                        updates.push(Update::Failed(self.api.message(data.error)));
                    }
                }
                CLIENT_MESSAGE => {
                    if let Some(data) = unsafe { event.data.cast::<ClientMessage>().as_ref() }
                        .filter(|data| data.count > 0 && !data.args.is_null())
                    {
                        let argument = unsafe { *data.args };
                        if !argument.is_null() {
                            updates.push(Update::Shortcut(
                                unsafe { CStr::from_ptr(argument) }
                                    .to_string_lossy()
                                    .into_owned(),
                            ));
                        }
                    }
                }
                _ => {}
            }
        }
        updates
    }
}

impl Drop for Mpv {
    fn drop(&mut self) {
        // SAFETY: this uniquely owned client handle is destroyed before its library is unloaded.
        unsafe { (self.api.destroy)(self.handle.as_ptr()) };
    }
}

fn load_library(configured: Option<&Path>) -> Result<(Library, PathBuf)> {
    #[cfg(windows)]
    const NAMES: &[&str] = &["libmpv-2.dll", "mpv-2.dll", "libmpv-1.dll"];
    #[cfg(not(windows))]
    const NAMES: &[&str] = &[];

    if let Some(env_path) = std::env::var_os("ONEPACE_LIBMPV_PATH") {
        let path = PathBuf::from(env_path);
        return open_explicit_library(&path, "ONEPACE_LIBMPV_PATH", NAMES);
    }
    if let Some(path) = configured {
        return open_explicit_library(path, "configured libmpv path", NAMES);
    }
    #[cfg(windows)]
    {
        let mut errors = Vec::new();
        for path in windows_candidate_files(NAMES) {
            if path.is_file() {
                match open_library(&path) {
                    Ok(library) => return Ok((library, path)),
                    Err(error) => errors.push(format!("{}: {error}", path.display())),
                }
            }
        }
        if errors.is_empty() {
            bail!(
                "No libmpv DLL (libmpv-2.dll / mpv-2.dll) found in exe dir, workspace resources/bin, PATH, or standard Windows mpv install folders; using WebView2 fallback or set ONEPACE_LIBMPV_PATH"
            );
        }
        bail!(
            "Found libmpv candidate(s) but failed to load ({}). Install matching-architecture libmpv-2.dll or set ONEPACE_LIBMPV_PATH",
            errors.join("; ")
        );
    }
    #[cfg(not(windows))]
    {
        let _ = NAMES;
        #[cfg(target_os = "macos")]
        let names = ["libmpv.2.dylib", "libmpv.dylib"];
        #[cfg(not(target_os = "macos"))]
        let names = ["libmpv.so.2", "libmpv.so"];
        for name in names {
            if let Ok(library) = open_library(Path::new(name)) {
                return Ok((library, PathBuf::from(name)));
            }
        }
        bail!("Install libmpv with client ABI 2 or set ONEPACE_LIBMPV_PATH");
    }
}

fn open_explicit_library(
    raw: &Path,
    source: &str,
    names: &[&str],
) -> Result<(Library, PathBuf)> {
    let path = if raw.is_absolute() {
        raw.to_owned()
    } else {
        std::path::absolute(raw)
            .with_context(|| format!("{source} must name an existing library or directory"))?
    };
    if path.is_file() {
        let library = open_library(&path)
            .with_context(|| format!("Could not open {source} at {}", path.display()))?;
        return Ok((library, path));
    }
    if path.is_dir() {
        for name in names {
            let candidate = path.join(name);
            if candidate.is_file() {
                let library = open_library(&candidate).with_context(|| {
                    format!("Could not open {source} at {}", candidate.display())
                })?;
                return Ok((library, candidate));
            }
        }
        bail!(
            "{source} directory {} does not contain {}",
            path.display(),
            names.join(", ")
        );
    }
    bail!("{source} does not exist: {}", path.display());
}

#[cfg(windows)]
fn windows_candidate_files(names: &[&str]) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    let mut push_dir = |dir: PathBuf| {
        if dir.is_absolute() && !dirs.contains(&dir) {
            dirs.push(dir);
        }
    };

    if let Ok(executable) = std::env::current_exe()
        && let Some(parent) = executable.parent()
    {
        push_dir(parent.to_owned());
        push_dir(parent.join("resources"));
        push_dir(parent.join("bin"));
        push_dir(parent.join("models/mpv"));
        for ancestor in parent.ancestors() {
            let app_tauri = ancestor.join("apps/desktop/src-tauri");
            if app_tauri.is_dir() {
                push_dir(app_tauri.join("resources"));
                push_dir(app_tauri.join("bin"));
                push_dir(ancestor.join("bin"));
                push_dir(ancestor.join("models"));
                push_dir(ancestor.join("models/mpv"));
                break;
            }
        }
    }

    if let Ok(cwd) = std::env::current_dir() {
        for ancestor in cwd.ancestors() {
            let app_tauri = ancestor.join("apps/desktop/src-tauri");
            if app_tauri.is_dir() {
                push_dir(app_tauri.join("resources"));
                push_dir(app_tauri.join("bin"));
                push_dir(ancestor.join("bin"));
                push_dir(ancestor.join("models"));
                push_dir(ancestor.join("models/mpv"));
                break;
            }
            if ancestor.join("tauri.conf.json").is_file() {
                push_dir(ancestor.join("resources"));
                push_dir(ancestor.join("bin"));
            }
        }
    }

    if let Some(path) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path) {
            push_dir(dir);
        }
    }

    if let Some(local_app_data) = std::env::var_os("LOCALAPPDATA").map(PathBuf::from) {
        for dir in glob_prefix_dirs(&local_app_data.join("Programs"), "mpv") {
            push_dir(dir.join("bin"));
            push_dir(dir);
        }
    }
    if let Some(user_profile) = std::env::var_os("USERPROFILE").map(PathBuf::from) {
        for scoop_dir in [
            user_profile.join("scoop/apps/mpv/current"),
            user_profile.join("scoop/apps/mpv-git/current"),
        ] {
            push_dir(scoop_dir.join("bin"));
            push_dir(scoop_dir);
        }
    }
    for program_files in [
        std::env::var_os("ProgramFiles").map(PathBuf::from),
        Some(PathBuf::from(r"C:\Program Files")),
    ]
    .into_iter()
    .flatten()
    {
        for dir in glob_prefix_dirs(&program_files, "mpv") {
            push_dir(dir.join("bin"));
            push_dir(dir);
        }
    }
    for choco_root in [
        std::env::var_os("ChocolateyInstall").map(PathBuf::from),
        Some(PathBuf::from(r"C:\ProgramData\chocolatey")),
    ]
    .into_iter()
    .flatten()
    {
        for dir in glob_prefix_dirs(&choco_root.join("lib"), "mpv") {
            push_dir(dir.join("tools"));
            push_dir(dir);
        }
    }

    let mut files = Vec::new();
    for dir in dirs {
        for name in names {
            files.push(dir.join(name));
        }
    }
    files
}

#[cfg(windows)]
fn glob_prefix_dirs(parent: &Path, prefix: &str) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(parent) else {
        return Vec::new();
    };
    let mut matched: Vec<PathBuf> = entries
        .filter_map(|entry| entry.ok())
        .filter_map(|entry| {
            let path = entry.path();
            let name = entry.file_name();
            let matches = name
                .to_string_lossy()
                .to_ascii_lowercase()
                .starts_with(prefix);
            (matches && path.is_dir()).then_some(path)
        })
        .collect();
    matched.sort();
    matched
}

#[cfg(windows)]
fn open_library(path: &Path) -> Result<Library> {
    use windows_sys::Win32::System::LibraryLoader::{
        LOAD_LIBRARY_SEARCH_DEFAULT_DIRS, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR,
    };
    // SAFETY: only an installed library selected by the local user is loaded.
    // Dependencies are resolved from its directory and Windows safe locations.
    let library = unsafe {
        libloading::os::windows::Library::load_with_flags(
            path,
            LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_DEFAULT_DIRS,
        )
    }?;
    Ok(library.into())
}

#[cfg(not(windows))]
fn open_library(path: &Path) -> Result<Library> {
    // SAFETY: libmpv comes from the system loader or an explicit user path.
    Ok(unsafe { Library::new(path) }?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explicit_library_reports_missing_dir_candidates_cleanly() {
        let dir = tempfile::tempdir().unwrap();
        let err = open_explicit_library(
            dir.path(),
            "ONEPACE_LIBMPV_PATH",
            &["libmpv-2.dll", "mpv-2.dll", "libmpv-1.dll"],
        )
        .unwrap_err();
        let msg = format!("{err:#}");
        assert!(msg.contains("libmpv-2.dll, mpv-2.dll, libmpv-1.dll"), "{msg}");
    }

    #[test]
    fn explicit_library_resolves_file_inside_directory_before_loading() {
        let dir = tempfile::tempdir().unwrap();
        let fake_dll = dir.path().join("mpv-2.dll");
        std::fs::write(&fake_dll, b"not a valid PE binary").unwrap();
        let err = open_explicit_library(
            dir.path(),
            "ONEPACE_LIBMPV_PATH",
            &["libmpv-2.dll", "mpv-2.dll", "libmpv-1.dll"],
        )
        .unwrap_err();
        let msg = format!("{err:#}");
        assert!(msg.contains("mpv-2.dll"), "{msg}");
    }

    #[cfg(windows)]
    #[test]
    fn windows_candidate_files_include_standard_install_roots_and_dll_names() {
        let candidates = windows_candidate_files(&["libmpv-2.dll", "mpv-2.dll", "libmpv-1.dll"]);
        assert!(candidates.iter().all(|path| path.is_absolute()));
        assert!(candidates.iter().any(|path| path.ends_with("libmpv-2.dll")));
        assert!(candidates.iter().any(|path| path.ends_with("mpv-2.dll")));
        assert!(candidates.iter().any(|path| path.ends_with("libmpv-1.dll")));
        assert!(
            candidates
                .iter()
                .any(|path| path.to_string_lossy().contains("src-tauri\\resources"))
        );
    }
}
