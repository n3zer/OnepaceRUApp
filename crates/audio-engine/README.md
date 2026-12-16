# Audio engine build and local models

Windows builds need Visual Studio Build Tools with the Desktop development with
C++ workload, a Windows SDK, and CMake on `PATH`. CMake discovers the installed
MSVC toolchain and uses the Visual Studio generator by default. If you select
Ninja via `CMAKE_GENERATOR`, use a Visual Studio Developer PowerShell and make
sure Ninja is on `PATH`.

Whisper uses a matching-architecture `libclang.dll` to generate bindings. Both
Cargo configs default to the permanent per-user LLVM directory on this machine.
On another Windows installation, use Visual Studio's LLVM component or
`winget install -e --id LLVM.LLVM`, then set `LIBCLANG_PATH` in the Windows User
environment to the directory containing your LLVM DLL. The User value overrides
the Cargo defaults. Open a new terminal or restart the IDE so it inherits the
User setting.

## Automatic GPU builds

From the repository root run `node scripts/bootstrap-and-build.mjs --release`
for onepace-cli. From apps/desktop run `npm run tauri -- dev` or
`npm run tauri -- build` after installing frontend dependencies.

Windows x64 builds download checksum-verified DirectML 1.15.4 and ONNX Runtime
1.24.2 from NuGet when missing and try a silent Vulkan SDK installation with
winget. Linux builds try apt-get with root or noninteractive sudo. macOS uses
the default backend. Set `ONEPACE_CPU_ONLY=1` to skip GPU installation and
build Whisper without Vulkan. Plain Cargo builds also omit Vulkan by default.

Windows separation checks `ORT_DYLIB_PATH` first, then looks for
`models/onnxruntime-1.24.2-x86_64/` beside the executable, in the development
workspace and in the job models directory. Copy that folder with both DLLs
when moving the binary. ONNX falls back to CPU if DirectML fails. If no usable
runtime exists, first use requires network access to cache the CPU DLLs.

Jobs under `jobs/` share the `models/` directory beside it. The first isolated
clip downloads Kim Vocal 2 by KimberleyJensen, verifies its SHA-256, and caches its
weights in FP16. Inference uses FP32 to support both execution providers. An
offline render can reuse cached stems and models, or use the donor audio when
they are unavailable. [Kim Vocal 2 weights](https://huggingface.co/Politrees/UVR_resources/blob/0472e5cd4e0f77b95ca2df7a8162992e6799fa49/MDXNet_models/Kim_Vocal_2.onnx)
