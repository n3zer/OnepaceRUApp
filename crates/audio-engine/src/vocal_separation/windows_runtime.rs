use std::{
    fs,
    io::{self, Cursor},
    path::{Path, PathBuf},
};

use anyhow::{Context, Result};
use libloading::os::windows::{
    LOAD_LIBRARY_SEARCH_DEFAULT_DIRS, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR, Library,
};
use ort::sys::{ORT_API_VERSION, OrtApiBase};

const RUNTIME: &str = "onnxruntime.dll";

#[derive(Clone, Copy, Default)]
pub(super) struct RuntimeCapabilities {
    #[allow(dead_code)]
    pub custom_dylib: bool,
    pub cuda: bool,
    pub directml: bool,
}

static CAPS: std::sync::OnceLock<RuntimeCapabilities> = std::sync::OnceLock::new();

pub(super) fn capabilities() -> RuntimeCapabilities {
    *CAPS.get().unwrap_or(&RuntimeCapabilities::default())
}

pub(super) fn candidates(models: &Path) -> impl Iterator<Item = PathBuf> {
    let folder = format!("onnxruntime-1.24.2-{}", std::env::consts::ARCH);
    let exe = std::env::current_exe().ok();
    let exe_dir = exe.as_deref().and_then(Path::parent);
    let direct_bundled: Vec<PathBuf> = exe_dir
        .into_iter()
        .flat_map(|dir| {
            [
                dir.join(RUNTIME),
                dir.join("bin").join(RUNTIME),
                dir.join("resources").join(RUNTIME),
                dir.join("resources").join("bin").join(RUNTIME),
                dir.join("resources").join("models").join(&folder).join(RUNTIME),
            ]
        })
        .collect();
    let adjacent = exe_dir.map(|p| p.join("models"));
    let workspace = Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .filter(|root| exe.as_ref().is_some_and(|p| p.starts_with(root)))
        .map(|root| root.join("models"));
    std::env::var_os("ORT_DYLIB_PATH")
        .map(PathBuf::from)
        .into_iter()
        .chain(direct_bundled)
        .chain(
            [adjacent, workspace, Some(models.to_owned())]
                .into_iter()
                .flatten()
                .map(move |root| root.join(&folder).join(RUNTIME)),
        )
        .filter(|p| p.is_file())
}

pub(super) async fn initialize(models: &Path) -> Result<RuntimeCapabilities> {
    static LOADED: tokio::sync::OnceCell<RuntimeCapabilities> = tokio::sync::OnceCell::const_new();
    LOADED.get_or_try_init(|| async {
        for path in candidates(models) {
            match load(&path, true) {
                Ok(caps) => {
                    let _ = CAPS.set(caps);
                    return Ok(caps);
                }
                Err(error) => tracing::debug!(%error, "Could not load the configured ONNX Runtime"),
            }
        }
        let (url, size, digest) = match std::env::consts::ARCH {
            "x86_64" => (
                "https://files.pythonhosted.org/packages/0a/bd/fca80d282bca9848b2c8e101c764432dd61a0e9d2377d1c8b3bab13235d0/onnxruntime-1.24.2-cp314-cp314-win_amd64.whl",
                12_808_967,
                "45b4f68ffec95b2cc0dc96b2b413f69ace9a80a0e5400023c5ac61f73a7a3fdf",
            ),
            "aarch64" => (
                "https://files.pythonhosted.org/packages/6d/eb/6b154dd61cac410cacf27a9f53bbf49f4dbfe5b3982f3f5b0247c7bf7b78/onnxruntime-1.24.2-cp314-cp314-win_arm64.whl",
                12_491_892,
                "6c501aaaaa674e689aaac501e26eb96aba908ebc067fe761fbcbed868bd694a6",
            ),
            arch => anyhow::bail!("No local ONNX Runtime distribution for Windows {arch}"),
        };
        let dir = models.join(format!("onnxruntime-1.24.2-{}-cpu", std::env::consts::ARCH));
        let path = dir.join(RUNTIME);
        if !path.is_file() {
            // Use the C-API DLLs from Microsoft's wheel. Python is not needed at runtime.
            let bytes = super::download(url, size, digest).await
                .context("Could not download ONNX Runtime for Windows")?;
            tokio::task::spawn_blocking(move || unpack(&dir, bytes)).await??;
        }
        let caps = load(&path, false)?;
        let _ = CAPS.set(caps);
        Ok(caps)
    }).await.copied()
}

fn unpack(dir: &Path, bytes: Vec<u8>) -> Result<()> {
    fs::create_dir_all(dir)?;
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes))?;
    for name in ["onnxruntime_providers_shared.dll", RUNTIME] {
        let mut entry = archive.by_name(&format!("onnxruntime/capi/{name}"))?;
        let mut temp = tempfile::NamedTempFile::new_in(dir)?;
        io::copy(&mut entry, &mut temp)?;
        super::publish(temp, &dir.join(name))?;
    }
    Ok(())
}

fn load(path: &Path, custom_dylib: bool) -> Result<RuntimeCapabilities> {
    let path = path.canonicalize()?;
    // The pin-verified or explicitly configured DLL must implement the ONNX Runtime C API.
    // Its module must stay loaded as long as any session can use its API table.
    unsafe {
        let dml = path.with_file_name("DirectML.dll");
        let local = Library::load_with_flags(
            dml,
            LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_DEFAULT_DIRS,
        )
        .ok();
        let lib = Library::load_with_flags(
            &path,
            LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_DEFAULT_DIRS,
        )?;
        let get_base =
            lib.get::<unsafe extern "system" fn() -> *const OrtApiBase>(b"OrtGetApiBase")?;
        let base = get_base()
            .as_ref()
            .context("Missing ONNX Runtime API base")?;
        let api = (base.GetApi)(ORT_API_VERSION)
            .as_ref()
            .context("Incompatible ONNX Runtime API version")?;
        anyhow::ensure!(
            ort::set_api(api.clone()),
            "ONNX Runtime was already initialized"
        );
        let dir = path.parent();
        let has_cuda_dll = dir
            .is_some_and(|parent| parent.join("onnxruntime_providers_cuda.dll").is_file())
            && Library::new("nvcuda.dll").is_ok();
        let has_dml_export = lib
            .get::<*const ()>(b"OrtSessionOptionsAppendExecutionProvider_DML\0")
            .is_ok()
            && (local.is_some() || Library::new("DirectML.dll").is_ok());
        if has_dml_export {
            std::mem::forget(local);
        }
        std::mem::forget(lib);
        Ok(RuntimeCapabilities {
            custom_dylib,
            cuda: has_cuda_dll,
            directml: has_dml_export,
        })
    }
}
