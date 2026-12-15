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
    fn load() -> Result<Self> {
        let library = load_library()?;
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

impl Mpv {
    pub fn new(window_id: Option<u32>) -> Result<Self> {
        let api = Api::load().context("Could not load the libmpv client API")?;
        // SAFETY: this symbol has no inputs and returns the library's ABI version.
        let version = unsafe { (api.version)() };
        ensure!(version >> 16 == 2, "libmpv client ABI 2 is required");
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
        Ok(mpv)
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

fn load_library() -> Result<Library> {
    if let Some(path) = std::env::var_os("ONEPACE_LIBMPV_PATH") {
        let path = PathBuf::from(path);
        ensure!(
            path.is_absolute() && path.is_file(),
            "ONEPACE_LIBMPV_PATH must name an existing absolute library path"
        );
        return open_library(&path).with_context(|| format!("Could not open {}", path.display()));
    }
    #[cfg(windows)]
    {
        let executable = std::env::current_exe()?;
        let path = std::env::var_os("PATH");
        let directories = executable
            .parent()
            .map(Path::to_owned)
            .into_iter()
            .chain(path.iter().flat_map(std::env::split_paths));
        for directory in directories.filter(|directory| directory.is_absolute()) {
            let path = directory.join("libmpv-2.dll");
            if path.is_file() {
                return open_library(&path).with_context(|| {
                    format!("Could not load {} and its dependencies", path.display())
                });
            }
        }
        bail!("Install the matching-architecture libmpv-2.dll or set ONEPACE_LIBMPV_PATH");
    }
    #[cfg(not(windows))]
    {
        #[cfg(target_os = "macos")]
        let names = ["libmpv.2.dylib", "libmpv.dylib"];
        #[cfg(not(target_os = "macos"))]
        let names = ["libmpv.so.2", "libmpv.so"];
        for name in names {
            if let Ok(library) = open_library(Path::new(name)) {
                return Ok(library);
            }
        }
        bail!("Install libmpv with client ABI 2 or set ONEPACE_LIBMPV_PATH");
    }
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
