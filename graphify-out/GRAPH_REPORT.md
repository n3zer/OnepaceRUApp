# Graph Report - OnepaceApp  (2026-12-16)

## Corpus Check
- 30 files · ~97,798 words
- Verdict: corpus is large enough that graph structure adds value.

## Summary
- 2309 nodes · 5671 edges · 94 communities (82 shown, 12 thin omitted)
- Extraction: 97% EXTRACTED · 3% INFERRED · 0% AMBIGUOUS · INFERRED: 165 edges (avg confidence: 0.78)
- Token cost: 0 input · 0 output

## Community Hubs (Navigation)
- Desktop entrypoint & job bridge
- Matcher matching & solver
- QA contact sheet & drawing
- Matcher audio & probe analysis
- Media cache leasing
- MPV player backend & media cache
- Fingerprint extraction & cache
- Vocal separation & signal models
- Storage repository API
- Audio assembly & layering
- Safe audio cut assessment
- Audio engine timing & API
- PCM & media cache
- Desktop timeline model
- Donor catalog download
- Audio & QA tests
- README docs & concepts
- Windows process control
- CLI command arguments
- Desktop player UI & dependencies
- Desktop API & preview models
- Pipeline runner & leases
- Fetcher registry API
- Timeline dock interactions
- Desktop dialogs & catalog UI
- Job logs & debug events
- Desktop timeline cache & types
- Desktop build dependencies
- Local transcription & chunks
- Voice mix & calibration
- CLI job source options
- Audio track selection & mux
- Player control surface
- Player fallback & final MKV
- QA audit loudness & media
- Audio media probe types
- One Pace archive provider
- Torrent download state
- Log tools & process stages
- Pipeline worker tests
- QA audit checkpoints
- Core types & final reports
- Tauri configuration
- Process spawning & errors
- Pipeline queue & worker locks
- Pipeline job queue API
- Player mpv controls & markers
- Player controls & fullscreen
- Episode runner & fetch stages
- Pipeline control commands
- Job console UI
- Donor transport & tests
- CLI run job stages
- Job log cursor & reader
- Pipeline queue recovery API
- Pipeline stage runner
- Dub studio selection
- Torrent DHT & media download
- Pipeline batch enqueue
- Audio local separation docs
- CLI run job actions
- Pipeline checkpoint & verdicts
- Fetcher behavior tests
- Player controls & chapters
- Desktop TypeScript config
- Fetcher client & retries
- Audio assembly tests
- Pipeline command stages
- Job log records
- Desktop runner media cache
- Job status & QA types
- Torrent download errors
- Core types round-trip tests
- Core type conversion errors
- Process tests & semantics
- QA auditor error types
- Workspace crate manifests
- Player & timeline helpers
- QA reel generation
- Player fallback modes
- Pipeline queue controls
- Player surface viewport
- Job source modes
- Audio engine build README
- Torrent selection & CRC
- Queue state enum
- Agent rules docs
- Desktop donor release catalog
- Desktop HTML entry
- App icon assets
- Telegram bridge manifest

## God Nodes (most connected - your core abstractions)
1. `CalibrationError` - 56 edges
2. `PipelineError` - 55 edges
3. `Edl` - 51 edges
4. `CalibrationOptions` - 49 edges
5. `TimelineDock()` - 42 edges
6. `Dashboard` - 37 edges
7. `Repository` - 32 edges
8. `BridgeResult` - 32 edges
9. `bridge()` - 32 edges
10. `StorageError` - 30 edges

## Surprising Connections (you probably didn't know these)
- `run_if_proxy()` --calls--> `run_process_streaming()`  [INFERRED]
  apps/desktop/src-tauri/src/log_tools.rs → crates/pipeline/src/process.rs
- `generate()` --calls--> `run_process_with_watchdog()`  [INFERRED]
  apps/desktop/src-tauri/src/qa_reel.rs → crates/pipeline/src/process.rs
- `preview_edl_edit()` --calls--> `render_edl_preview_slice_details()`  [INFERRED]
  apps/desktop/src-tauri/src/main.rs → crates/audio-engine/src/assembly.rs
- `get_preview_timeline()` --calls--> `latest_preview_slice()`  [INFERRED]
  apps/desktop/src-tauri/src/main.rs → crates/audio-engine/src/assembly.rs
- `open_job_media()` --calls--> `latest_preview_slice()`  [INFERRED]
  apps/desktop/src-tauri/src/main.rs → crates/audio-engine/src/assembly.rs

## Import Cycles
- 1-file cycle: `crates/pipeline/src/queue.rs -> crates/pipeline/src/queue.rs`
- 2-file cycle: `crates/qa-auditor/src/lib.rs -> crates/qa-auditor/src/match_plot.rs -> crates/qa-auditor/src/lib.rs`
- 2-file cycle: `crates/qa-auditor/src/contact_sheet.rs -> crates/qa-auditor/src/lib.rs -> crates/qa-auditor/src/contact_sheet.rs`
- 2-file cycle: `crates/matcher/src/fingerprint.rs -> crates/matcher/src/fingerprint/cache.rs -> crates/matcher/src/fingerprint.rs`
- 2-file cycle: `crates/matcher/src/audio.rs -> crates/matcher/src/lib.rs -> crates/matcher/src/audio.rs`
- 2-file cycle: `crates/audio-engine/src/media.rs -> crates/audio-engine/src/media/cache.rs -> crates/audio-engine/src/media.rs`
- 2-file cycle: `crates/audio-engine/src/media.rs -> crates/audio-engine/src/media/pcm.rs -> crates/audio-engine/src/media.rs`
- 3-file cycle: `crates/audio-engine/src/media.rs -> crates/audio-engine/src/media/pcm.rs -> crates/audio-engine/src/media/cache.rs -> crates/audio-engine/src/media.rs`

## Hyperedges (group relationships)
- **Native Playback Playback Controls** — apps_desktop_readme_native_playback, apps_desktop_readme_tauri_player, apps_desktop_readme_playback_speed_pitch_correction, apps_desktop_readme_stereo_ab [EXTRACTED 1.00]
- **QA Editor Edit and Rebuild Flow** — apps_desktop_readme_qa_editor, apps_desktop_readme_edl_json, apps_desktop_readme_qa_video_reel, apps_desktop_readme_risky_cut_markers [EXTRACTED 1.00]
- **Workspace Catalog Sync Flow** — apps_desktop_readme_workspace, apps_desktop_readme_onepace_db, apps_desktop_readme_episode_catalog, apps_desktop_readme_sync_catalog, apps_desktop_readme_episodes_override_json [EXTRACTED 1.00]
- **Local separation execution stack** — crates_audio_engine_readme_local_separation, crates_audio_engine_readme_onnx_runtime, crates_audio_engine_readme_directml, crates_audio_engine_readme_fp32_inference, crates_audio_engine_readme_execution_providers [EXTRACTED 1.00]
- **Kim Vocal 2 first-use download workflow** — crates_audio_engine_readme_isolated_clip_job, crates_audio_engine_readme_kim_vocal_2, crates_audio_engine_readme_kimberleyjensen, crates_audio_engine_readme_sha256_verification, crates_audio_engine_readme_fp16_weight_cache, crates_audio_engine_readme_kim_vocal_2_weights_url [EXTRACTED 1.00]

## Communities (94 total, 12 thin omitted)

### Community 0 - "Desktop entrypoint & job bridge"
Cohesion: 0.06
Nodes (79): get_job_logs(), history(), path(), watch_job_logs(), apply_cut_nudge(), apply_edl_adjustments(), apply_edl_and_rebuild(), base64_encodes_unpadded_and_padded_chunks() (+71 more)

### Community 1 - "Matcher matching & solver"
Cohesion: 0.05
Nodes (56): bridge_diagonal_gaps(), DHASH_DISTANCE, diagonal_bridge(), donor_window(), DonorFrames, EDL_FILE, gap(), CLUSTER_GAP_FRAMES (+48 more)

### Community 2 - "QA contact sheet & drawing"
Cohesion: 0.05
Nodes (63): EdlSegment, EdlSegmentKind, Gap, Match, absolute(), capture(), CapturedFrame, ContactSheetOptions (+55 more)

### Community 3 - "Matcher audio & probe analysis"
Cohesion: 0.06
Nodes (56): analyze(), audio_output(), AudioSelection, classify(), correlate(), correlated_japanese(), DonorAudioTrack, emphasized() (+48 more)

### Community 4 - "Media cache leasing"
Cohesion: 0.07
Nodes (43): CacheLease, CleanupOutcome, InUse, Missing, Removed, directory_exists(), donor_key(), ensure_directory() (+35 more)

### Community 5 - "MPV player backend & media cache"
Cohesion: 0.06
Nodes (27): Api, ClientMessage, EndFile, Event, explicit_library_reports_missing_dir_candidates_cleanly(), explicit_library_resolves_file_inside_directory_before_loading(), glob_prefix_dirs(), Handle (+19 more)

### Community 6 - "Fingerprint extraction & cache"
Cohesion: 0.07
Nodes (41): extract_cached(), HEADER_BYTES, load_fingerprints(), MAGIC, read(), read_exact(), RECORD_BYTES, save() (+33 more)

### Community 7 - "Vocal separation & signal models"
Cohesion: 0.05
Nodes (40): CorrelationMethod, JapaneseWaveform, RussianEnvelope, envelope(), ENVELOPE_HOP, lag(), lag_with(), Peak (+32 more)

### Community 8 - "Storage repository API"
Cohesion: 0.07
Nodes (24): CHRONOLOGICAL_ORDER, Episode, EPISODES_SELECT, Job, JobCheckpoint, JOBS_SELECT, MIGRATOR, Repository (+16 more)

### Community 9 - "Audio assembly & layering"
Cohesion: 0.08
Nodes (38): assemble(), AssemblyOutput, AUTO_ISOLATE_TEMPO, DonorTracks, FINAL_MKV_FILE, FRAME_BYTES, FRAMES_PER_MS, gain_for_target() (+30 more)

### Community 10 - "Safe audio cut assessment"
Cohesion: 0.10
Nodes (37): audio(), AudioSide, AudioWindow, CutAssessment, CutIssue, CutIssueCode, RiskyCut, DonorEdge (+29 more)

### Community 11 - "Audio engine timing & API"
Cohesion: 0.11
Nodes (31): AB_FILES, AB_MS, Accepted, build_windows(), calibrate(), InsufficientSamples, CalibrationReport, candidate_windows() (+23 more)

### Community 12 - "PCM & media cache"
Cohesion: 0.08
Nodes (22): AudioKey, Cache, CacheEntry, FileVersion, Tool, INTEGRATED, parse_integrated(), analysis_workers() (+14 more)

### Community 13 - "Desktop timeline model"
Cohesion: 0.13
Nodes (34): EdlSegment, FLAG_CODES, PreviewSource, RISKY_CODES, autoCrossfade(), byTime(), clamp(), clampTempo() (+26 more)

### Community 14 - "Donor catalog download"
Cohesion: 0.10
Nodes (19): DonorCatalog, DonorDownloader, DonorDownloadOptions, DonorError, CatalogHttp, CatalogJson, EmptyRemux, Fallback (+11 more)

### Community 15 - "Audio & QA tests"
Cohesion: 0.07
Nodes (18): calibrates_real_media_and_writes_ten_second_stereo_samples(), fft_measures_waveform_lag_and_russian_envelope_lag(), fits_signed_global_offset_and_atempo_direction(), matched(), measured_waveform_lags_recover_end_to_end_drift(), noise(), selects_longest_high_confidence_windows_across_the_timeline(), wav() (+10 more)

### Community 16 - "README docs & concepts"
Cohesion: 0.07
Nodes (37): OnePace Sync Player HTML page, /src/player.tsx module entry, Browser Preview, donor_ru_stream, edl.json, LIBCLANG_PATH, ONEPACE_LIBMPV_PATH, ONEPACE_SYNC_HOME (+29 more)

### Community 17 - "Windows process control"
Cohesion: 0.07
Nodes (4): check(), owned(), ProcessTree, resume_primary_thread()

### Community 18 - "CLI command arguments"
Cohesion: 0.13
Nodes (26): audio_options(), audit(), AuditArgs, build_audio(), BuildAudioArgs, calibrate(), CalibrateArgs, Cli (+18 more)

### Community 19 - "Desktop player UI & dependencies"
Cohesion: 0.08
Nodes (27): dependencies, @fontsource-variable/manrope@^5.2.0, lucide-react@^0.468.0, react@^19.0.0, react-dom@^19.0.0, @tauri-apps/api@^2.0.0, api, HighlightMarkerEvent (+19 more)

### Community 20 - "Desktop API & preview models"
Cohesion: 0.09
Nodes (29): CutBoundaryView, CutNudge, DonorAudio, EdlAdjustments, EdlSegmentKind, Episode, Finding, Job (+21 more)

### Community 21 - "Pipeline runner & leases"
Cohesion: 0.07
Nodes (6): audit_timeline(), audit_timeline_counts_overlapping_matches_once(), DEFAULT_CATALOG_URL, JobLeases, nonempty_regular_file(), WATCHDOG

### Community 22 - "Fetcher registry API"
Cohesion: 0.15
Nodes (16): compact_ranges(), EpisodeRange, EpisodeRegistry, invalid_ranges(), parse_numbers(), parse_original_episodes(), RegistryError, Http (+8 more)

### Community 23 - "Timeline dock interactions"
Cohesion: 0.09
Nodes (24): onTimelineTranscriptionProgress(), ClipWaveform, drawPeaks(), dstDurationPx(), formatClock(), indexIntervals(), lowerBound(), TimelineDock() (+16 more)

### Community 24 - "Desktop dialogs & catalog UI"
Cohesion: 0.11
Nodes (19): Selection, subscribe(), catalogArcs(), CatalogDialog(), CatalogSync, DeleteJobDialog(), Dialog(), QaDialog() (+11 more)

### Community 25 - "Job logs & debug events"
Cohesion: 0.09
Nodes (9): DEFAULT_LINES, Fields, HISTORY_BYTES, JobLayer, LINE_BYTES, LogWatchers, MAX_LINES, POLL_BYTES (+1 more)

### Community 26 - "Desktop timeline cache & types"
Cohesion: 0.13
Nodes (24): EditableEdl, append_gap_markers(), build_stamp(), CACHE_FILE, clean_ass_text(), contains_ass_drawing(), DONOR_BUCKET_MS, DonorAudio (+16 more)

### Community 27 - "Desktop build dependencies"
Cohesion: 0.10
Nodes (26): devDependencies, tailwindcss@^4.0.0, @tailwindcss/vite@^4.0.0, @tauri-apps/cli@^2.0.0, @types/react@^19.0.0, @types/react-dom@^19.0.0, typescript@~5.9.0, vite@^7.0.0 (+18 more)

### Community 28 - "Local transcription & chunks"
Cohesion: 0.12
Nodes (20): read_optional_json(), OFFSET_QA_FILE, BASE_MODEL, BASE_MODEL_BYTES, base_pace(), cached_model(), CHUNK_MS, infer() (+12 more)

### Community 29 - "Voice mix & calibration"
Cohesion: 0.15
Nodes (22): audio_input(), Clip, donor_clip(), extract(), render(), ATTACK_MS, cached_range(), cached_tile() (+14 more)

### Community 30 - "CLI job source options"
Cohesion: 0.09
Nodes (11): parse_job_id(), DEFAULT_CATALOG_URL, EPISODE_ID, JobLeases, JobSourcesFile, ByEpisode, Direct, LocalSources (+3 more)

### Community 31 - "Audio track selection & mux"
Cohesion: 0.13
Nodes (18): AssemblyOptions, archival(), dump_attachments(), mobile_input(), mobile_output(), telegram(), CalibrationError, InUse (+10 more)

### Community 32 - "Player control surface"
Cohesion: 0.20
Nodes (11): get_player_backend_status(), Inner, PlaybackState, Player, player_attach(), player_control(), player_state(), PlayerBackendStatus (+3 more)

### Community 33 - "Player fallback & final MKV"
Cohesion: 0.16
Nodes (20): FallbackMedia, FallbackSubtitle, ffmpeg_command(), is_nonempty_file(), prepare(), prepare_remuxes_multi_audio_mkv_and_extracts_vtt(), probe_media(), ProbeChapter (+12 more)

### Community 34 - "QA audit loudness & media"
Cohesion: 0.21
Nodes (16): AuditOptions, build_reel(), checked(), failure(), ffmpeg(), ffprobe(), inspect(), inspect_uncached() (+8 more)

### Community 35 - "Audio media probe types"
Cohesion: 0.16
Nodes (22): AudioTrack, tool_path(), clock_seconds(), decode(), Disposition, encode_ab(), Format, integrated_lufs() (+14 more)

### Community 36 - "One Pace archive provider"
Cohesion: 0.16
Nodes (16): ArchiveEntry, ArchiveFile, deduplicates_by_crc_and_keeps_distinct_files_in_a_batch(), DEFAULT_ARCHIVE_URL, nyaa_torrent_url(), OnePaceArchive, OnePaceProvider, OnePaceRelease (+8 more)

### Community 37 - "Torrent download state"
Cohesion: 0.10
Nodes (10): contains_ass(), MissingVideo, UnsafePath, is_audio(), is_video(), POLL_INTERVAL, safe_component(), select_media() (+2 more)

### Community 38 - "Log tools & process stages"
Cohesion: 0.15
Nodes (10): JobLog, active_tools(), groups_ffmpeg_progress_even_when_split_across_reads(), MediaTools, proxy_name(), run_if_proxy(), set_parent_death_signal(), Settings (+2 more)

### Community 39 - "Pipeline worker tests"
Cohesion: 0.20
Nodes (16): StageRunner, a_reopened_worker_retries_an_interrupted_stage(), active_pause_checkpoints_and_active_cancel_interrupts_the_stage(), batches_are_atomic_and_arc_is_in_episode_order(), BlockingStage, controls_and_wait_user_track_persist_across_manager_reopen(), deleting_a_job_is_scoped_to_its_queue_entry_and_rejects_active_work(), failed_stage_can_resume_from_the_last_committed_stage() (+8 more)

### Community 40 - "QA audit checkpoints"
Cohesion: 0.11
Nodes (13): QaIssue, IngestAudioMeta, IngestQaMeta, issue(), MAX_DELTA_MS, MAX_JUMP_LU, MAX_TRUE_PEAK_DBTP, QA_REEL_FILE (+5 more)

### Community 41 - "Core types & final reports"
Cohesion: 0.10
Nodes (12): clamp_segment_tempo(), DEFAULT_DUCKING_DB, deserialize_tempo_factor(), FinalQaReport, MAX_SEGMENT_TEMPO, MIN_SEGMENT_TEMPO, QaVerdict, Fail (+4 more)

### Community 42 - "Tauri configuration"
Cohesion: 0.10
Nodes (20): app, security, windows, enable, scope, build, beforeBuildCommand, beforeDevCommand (+12 more)

### Community 43 - "Process spawning & errors"
Cohesion: 0.17
Nodes (12): drain(), ProcessError, Cancelled, Exit, Io, Timeout, ProcessOutput, render() (+4 more)

### Community 44 - "Pipeline queue & worker locks"
Cohesion: 0.10
Nodes (17): PipelineError, AudioNotReady, CpuLimit, Database, DeleteActiveJob, EmptyBatch, InvalidControl, Io (+9 more)

### Community 45 - "Pipeline job queue API"
Cohesion: 0.22
Nodes (6): checkpoint(), get(), replace_issues(), Row, save_manifest_snapshot(), SELECT

### Community 46 - "Player mpv controls & markers"
Cohesion: 0.11
Nodes (10): AudioTracks, browse_dll_file(), browse_libmpv_path(), LABEL, MarkerSeek, MAX_SPEED, MIN_SPEED, PlayerSettings (+2 more)

### Community 48 - "Episode runner & fetch stages"
Cohesion: 0.25
Nodes (6): persist_manifest(), report_step_progress(), TransferLog, write_download_checkpoint(), write_edl_visuals(), Manifest

### Community 50 - "Job console UI"
Cohesion: 0.17
Nodes (15): native, displayTime(), Filter, filters, formatLine(), JobConsole(), copy(), download() (+7 more)

### Community 51 - "Donor transport & tests"
Cohesion: 0.13
Nodes (13): DonorQuality, BdRip, Other, WebDl, DonorTransport, Hls, Http, Torrent (+5 more)

### Community 52 - "CLI run job stages"
Cohesion: 0.16
Nodes (6): DownloadStageHarness, LocalRunner, nonempty_regular_file(), read_local_donor_catalog(), report_step_progress(), write_download_checkpoint()

### Community 53 - "Job log cursor & reader"
Cohesion: 0.21
Nodes (11): Cursor, decode(), decodes_existing_tracing_logs(), FILE, follows_late_creation_partial_lines_rotation_and_truncation(), JobLogLine, LineEvent, messages() (+3 more)

### Community 54 - "Pipeline queue recovery API"
Cohesion: 0.16
Nodes (6): RunScope, All, Batch, Job, Queue, QueuedJob

### Community 55 - "Pipeline stage runner"
Cohesion: 0.26
Nodes (7): QueuedJob, StageError, StageOutcome, Advance, Finish, WaitUserTrack, StageProgress

### Community 56 - "Dub studio selection"
Cohesion: 0.23
Nodes (11): ani_media_and_shachiburi_share_catalog_and_torznab_aliases(), contains_keyword(), DEFAULT_DUB_STUDIOS, DubStudio, AniDub, AniLibria, AniMedia, Shachiburi (+3 more)

### Community 57 - "Torrent DHT & media download"
Cohesion: 0.26
Nodes (5): Stalled, DownloadProgress, downloads_the_crc_matched_file_from_a_local_batch_torrent(), TorrentDownloader, TorrentRequest

### Community 58 - "Pipeline batch enqueue"
Cohesion: 0.16
Nodes (5): Batch, BatchRequest, EpisodeSelection, Arc, Episodes

### Community 59 - "Audio local separation docs"
Cohesion: 0.17
Nodes (15): DirectML, DirectML.dll, Execution providers, FP16 weight cache, FP32 inference, Isolated clip job, Kim Vocal 2, Kim Vocal 2 weights on HuggingFace (+7 more)

### Community 60 - "CLI run job actions"
Cohesion: 0.14
Nodes (12): Action, Cancel, Enqueue, Pause, Reprioritize, Resume, Status, download_fetches_sources_propagates_progress_and_holds_donor_lease_until_finish() (+4 more)

### Community 61 - "Pipeline checkpoint & verdicts"
Cohesion: 0.17
Nodes (8): MANIFEST_CHECKPOINT_KEY, ManifestCheckpoint, snapshot(), FinalVerdict, AutoApprove, Failed, NeedsReview, JobStatus

### Community 62 - "Fetcher behavior tests"
Cohesion: 0.21
Nodes (7): catalog(), EPISODE_ID, falls_back_to_persisted_cache_on_404_and_when_offline(), fetch_caches_disjoint_ranges_and_refresh_retries_temporary_errors(), range(), serve(), sync_catalog_populates_all_arcs_and_falls_back_to_overrides_when_offline()

### Community 63 - "Player controls & chapters"
Cohesion: 0.15
Nodes (13): Control, Audio, Chapter, ExitFullscreen, Fullscreen, Jump, Seek, Speed (+5 more)

### Community 64 - "Desktop TypeScript config"
Cohesion: 0.15
Nodes (12): compilerOptions, jsx, lib, module, moduleResolution, noEmit, noUnusedLocals, noUnusedParameters (+4 more)

### Community 65 - "Fetcher client & retries"
Cohesion: 0.17
Nodes (4): ATTEMPTS, DEFAULT_CATALOG_URL, metadata_client(), RETRY_DELAY

### Community 66 - "Audio assembly tests"
Cohesion: 0.29
Nodes (10): ffmpeg(), tempo_filters(), assembles_mixed_donors_and_japanese_gap_preserving_mkv_and_capping_mp4(), donor(), layered_preview_and_full_pcm_keep_both_voices_and_duck_the_bed(), matched(), probe_json(), tempo_filters_prefers_rubberband_and_falls_back_to_atempo() (+2 more)

### Community 67 - "Pipeline command stages"
Cohesion: 0.17
Nodes (9): Stage, .ALL, Audit, BuildAudio, Calibrate, Download, Ingest, Match (+1 more)

### Community 68 - "Job log records"
Cohesion: 0.20
Nodes (10): LogLevel, Debug, Error, Info, Trace, Warn, LogSource, Download (+2 more)

### Community 70 - "Job status & QA types"
Cohesion: 0.17
Nodes (11): JobStatus, AutoApprove, Failed, NeedsReview, Pending, Running, WaitUserTrack, audit() (+3 more)

### Community 71 - "Torrent download errors"
Cohesion: 0.20
Nodes (12): commit_part(), DownloadError, ChecksumMismatch, InvalidDestination, Io, NoReleases, NoSource, PoorSwarm (+4 more)

### Community 73 - "Core type conversion errors"
Cohesion: 0.22
Nodes (8): PipelineError, InvalidInput, InvalidQaScore, Io, Json, StageFailed, QaScore, u8

### Community 74 - "Process tests & semantics"
Cohesion: 0.28
Nodes (5): command(), DIR, MODE, preserves_bounded_stderr_on_success_and_failure(), timeout_and_cancel_stop_grandchildren()

### Community 75 - "QA auditor error types"
Cohesion: 0.22
Nodes (7): AuditError, Edl, Io, Json, Timeout, Tool, media_error()

### Community 76 - "Workspace crate manifests"
Cohesion: 0.67
Nodes (9): audio-engine, core-types, fetcher, matcher, onepace-cli, onepace-desktop, pipeline, qa-auditor (+1 more)

### Community 77 - "Player & timeline helpers"
Cohesion: 0.29
Nodes (7): formatTime(), Player(), seekFromPlayer(), timelineSeek(), overlappingSubtitle(), caption(), donorLabel()

### Community 78 - "QA reel generation"
Cohesion: 0.36
Nodes (4): command(), FILE, generate(), seconds()

### Community 79 - "Player fallback modes"
Cohesion: 0.38
Nodes (5): AudioMode, Japanese, Russian, StereoAb, player_prepare_fallback()

### Community 80 - "Pipeline queue controls"
Cohesion: 0.33
Nodes (5): Control, Cancel, Pause, Prioritize, Resume

### Community 81 - "Player surface viewport"
Cohesion: 0.53
Nodes (3): destroy(), position(), Surface

### Community 82 - "Job source modes"
Cohesion: 0.33
Nodes (5): JobSourcesFile, ByEpisode, Direct, Source, validate_studio()

### Community 83 - "Audio engine build README"
Cohesion: 0.33
Nodes (6): CMake, CMAKE_GENERATOR, Ninja, Audio engine build and local models README, Visual Studio Build Tools, Windows SDK

### Community 84 - "Torrent selection & CRC"
Cohesion: 0.40
Nodes (4): TorrentRequest<'a>, TorrentSelection, DonorFile, OnePaceCrc

### Community 85 - "Queue state enum"
Cohesion: 0.40
Nodes (5): QueueState, Cancelled, Finished, Paused, Queued

## Knowledge Gaps
- **224 isolated node(s):** `After`, `Before`, `CanvasTooLarge`, `FrameGrab`, `Image` (+219 more)
  These have ≤1 connection - possible missing edges or undocumented components. (Counts symbols only; 703 node(s) total have ≤1 connection when file, concept and rationale nodes are included.)
- **12 thin communities (<3 nodes) omitted from report** — run `graphify query` to explore isolated nodes.

## Suggested Questions
_Questions this graph is uniquely positioned to answer:_

- **Why does `PipelineError` connect `Pipeline queue & worker locks` to `Pipeline job queue API`, `Pipeline queue controls`, `Pipeline control commands`, `Queue state enum`, `Pipeline queue recovery API`, `Pipeline batch enqueue`, `Pipeline checkpoint & verdicts`?**
  _High betweenness centrality (0.024) - this node is a cross-community bridge._
- **What connects `After`, `Before`, `CanvasTooLarge` to the rest of the system?**
  _224 weakly-connected nodes found - possible documentation gaps or missing edges._
- **Should `Desktop entrypoint & job bridge` be split into smaller, more focused modules?**
  _Cohesion score 0.05904118404118404 - nodes in this community are weakly interconnected._
- **Why does `Edl` connect `Audio engine timing & API` to `Desktop entrypoint & job bridge`, `Matcher matching & solver`, `QA contact sheet & drawing`, `Job status & QA types`, `QA audit checkpoints`, `Audio assembly & layering`, `Safe audio cut assessment`, `Core types & final reports`, `Episode runner & fetch stages`, `CLI command arguments`, `Pipeline runner & leases`, `Desktop timeline cache & types`, `Local transcription & chunks`, `Voice mix & calibration`?**
  _High betweenness centrality (0.021) - this node is a cross-community bridge._
- **Should `Matcher matching & solver` be split into smaller, more focused modules?**
  _Cohesion score 0.05362614913176711 - nodes in this community are weakly interconnected._
- **Why does `Repository` connect `Storage repository API` to `Fetcher client & retries`, `Media cache leasing`, `CLI run job stages`, `Fetcher registry API`, `CLI run job actions`, `CLI job source options`?**
  _High betweenness centrality (0.018) - this node is a cross-community bridge._
- **Should `QA contact sheet & drawing` be split into smaller, more focused modules?**
  _Cohesion score 0.05269497139415839 - nodes in this community are weakly interconnected._