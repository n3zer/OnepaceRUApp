# OnePace Sync desktop

Run `npm ci` and then `npm run tauri dev` from this directory. Install FFmpeg and ffprobe on `PATH` to process media. Verify the scaffold with `npm run build` and `cargo check --manifest-path src-tauri/Cargo.toml`.

Local Whisper transcription builds with CMake, a C++ toolchain, and libclang. If Cargo cannot locate libclang, set `LIBCLANG_PATH` to the directory containing the shared library before building. Timeline transcription downloads the multilingual base model on first use and caches it in the application's `models/` directory. For offline use, place `ggml-base-q5_1.bin` or `ggml-small-q5_1.bin` there before transcribing.

The app discovers the repository when launched from a directory inside it. Set `ONEPACE_SYNC_HOME` to select a different workspace, or leave it unset to use the application’s local data directory when launched outside the repository. The workspace holds `onepace.db`, `jobs/`, and `sources.json`. Use the existing SQLite episode catalog and identifier for each entry in `sources.json`. Media paths can be absolute or relative to the workspace.

OnePace Sync refreshes `onepace.db` in the background when the desktop app starts. You can also choose **Sync catalog** in **Episode catalog**, or in **Queue a batch** when the catalog is empty. When upstream is unavailable, the app uses `episodes_override.json` from the workspace or the existing catalog in SQLite. Local overrides map One Pace IDs to original episode ranges, for example `{"1122135437-002": "1-3, 19"}`. The numbered catalog currently skips specials with episode number zero.

```json
{
  "catalog-episode-id": {
    "one_pace": "media/one-pace.mkv",
    "donor": "media/russian-donor.mkv",
    "studio": "AniLibria",
    "donor_ru_stream": 2
  }
}
```

The studio and stream overrides are optional. For ambiguous tracks, set `donor_ru_stream` to the ffprobe stream index and resume the job. The local worker packages `telegram.mp4` and runs final QA. The dashboard distinguishes an available Telegram export from a completed upload.

`npm run dev` also serves a browser preview with sample data for front-end work. The native app always shows its own SQLite queue.

## Native playback

Install a recent [libmpv release](https://github.com/mpv-player/mpv/releases) with client ABI 2, HEVC decoding, and libass. OnePace Sync loads the shared library at runtime, so `cargo check` and the frontend build can run without it.

- **Windows** uses an embedded native video surface. Install the `libmpv-2.dll` matching the app’s architecture and put it beside the app executable, on `PATH`, or select it explicitly with `ONEPACE_LIBMPV_PATH`. Keep any DLL dependencies in the same directory. For development, set `$env:ONEPACE_LIBMPV_PATH = 'C:\path\to\libmpv-2.dll'` before `npm run tauri dev`.
- **Linux and macOS** use a separate native mpv video window controlled by the Tauri player. Make `libmpv.so.2` or `libmpv.2.dylib` visible to the system loader, or set `ONEPACE_LIBMPV_PATH` to its absolute path.

Use **Play** on a job with a final MKV. The player reads embedded chapters and subtitles, including ASS, and offers `0.5×` to `3.0×` speed presets. Press `[` or `]` to change speed by `0.1×` with pitch correction enabled. Stereo A/B is available when both audio streams are present and routes Original JP to the left channel and RU Dub to the right.

Open **QA** in the player to inspect the match plot and contact sheet, play the QA video reel, or adjust cuts and the global offset. Risky cut markers seek back two seconds in the final MKV. Applying an edit saves `edl.json`, keeps nudged cuts at their chosen positions, and rebuilds audio and final QA. The player reloads the output when the rebuild finishes.
