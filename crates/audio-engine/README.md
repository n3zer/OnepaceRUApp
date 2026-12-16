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

Local separation uses CPU ONNX Runtime by default. On Windows, the app downloads
and caches Microsoft's CPU DLLs on first use. To enable DirectML
on Windows, set `ORT_DYLIB_PATH` to the absolute path of `onnxruntime.dll` from
`Microsoft.ML.OnnxRuntime.DirectML` version 1.24.2 and put its matching
`DirectML.dll` in the same directory. The app falls back to CPU if DirectML cannot
initialize.

Jobs under `jobs/` share the `models/` directory beside it. The first isolated
clip downloads Kim Vocal 2 by KimberleyJensen, verifies its SHA-256, and caches its
weights in FP16. Inference uses FP32 to support both execution providers. An
offline render can reuse cached stems and models, or use the donor audio when
they are unavailable. [Kim Vocal 2 weights](https://huggingface.co/Politrees/UVR_resources/blob/0472e5cd4e0f77b95ca2df7a8162992e6799fa49/MDXNet_models/Kim_Vocal_2.onnx)
