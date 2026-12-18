# Graph Report - OnepaceApp  (2026-12-17)

## Corpus Check
- 23 files · ~150,445 words
- Verdict: corpus is large enough that graph structure adds value.

## Summary
- 3096 nodes · 7753 edges · 131 communities (116 shown, 15 thin omitted)
- Extraction: 96% EXTRACTED · 4% INFERRED · 0% AMBIGUOUS · INFERRED: 285 edges (avg confidence: 0.77)
- Token cost: 0 input · 0 output

## Community Hubs (Navigation)
- Audio Assembly Rendering
- Local Job Runner
- Audio Engine Calibration
- Safe Cut Boundary Refinement
- Media Tool Calibration
- Matcher Ingest & Probing
- EDL Seam Healing
- App Settings Management
- Donor Resolution
- Job Run & Torrent Hook
- Torrent Downloading
- Desktop QA Views & Markers
- CLI Command Dispatch
- Timeline Dock API Types
- Desktop App Shell
- Cut Calibration & Muxing
- Donor URL Probing
- SQLite Storage Repository
- Media Cache Management
- Pipeline Stage Manager
- Pipeline File & IO Utilities
- Desktop Dialogs & Inspector
- Episode Catalog Fetching
- Frame Fingerprint Extraction
- Donor Release Downloads
- Timeline Dock Rendering
- Process Tree Management
- Arc Pairing & Catalog
- Desktop Editor Bridge
- Kodik & Site Adapters
- Media QA Auditing
- Job Console & Recovery UI
- Fingerprint Search Solver
- Tauri Configuration
- Contact Sheet Rendering
- Job Log Watchers
- Process Execution Streaming
- Audio Engine Build Docs
- LocalRunner Download Stages
- Desktop Package Dependencies
- Desktop Features Overview
- Player Module Commands
- Audit Verdicts
- One Pace Release Archives
- Timeline Audio Playback
- Log Tools & QA Reel
- FFmpeg Fallback Media
- Vocal Separation Providers
- Desktop EDL Edit Commands
- CLI Batch Arc Runner
- Queue Job Processing
- Desktop Player Dependencies
- Desktop Batch Arc
- Player Session State
- Network Test Suite
- Donor Catalog Templates
- Windows Release Workflow
- Player Timeline Data
- Media Cache Tests
- Pipeline Test Harness
- Player Attachment Control
- Batch Queue Requests
- Fingerprint Matching
- libmpv Library Loading
- Kodik Adapter
- Russian Project README
- Windows ONNX Runtime Init
- Matching Test Suite
- Job Log Cursor
- libmpv FFI Bindings
- Layered Audio Mixing
- Model Loading & Quantization
- Project Features Overview
- Core Types & Tempo
- DubStudio Release Matching
- Match Plot Generation
- Stage Progress Events
- Signal Correlation Analysis
- Studio Adapter Modes
- Donor Candidate Resolution
- Perceptual Hash Matching
- QA Auditor Visual Output
- Player Control Events
- Timeline Data Loading
- TypeScript Configuration
- Housekeeping & Output Publishing
- Stage Outcomes
- Log Streaming Buffer
- CLI Run Arguments
- Core Types Tests
- Donor Attachment Flow
- Final Verdict & Status
- Visual Debug Drawing
- Storage Checkpoint Tests
- Windows Build Env Vars
- QA Report & Scoring
- Rust Workspace Crates
- Windows GPU Build Script
- AnimeSpirit Adapter
- Vocal Separation Sessions
- Queue Progress Events
- Audit Test Suite
- Settings Dialog UI
- Job Source Registration
- QA Auditor Tests
- AniLiberty Adapter
- Bounded Cache Eviction
- Required Model Checks
- Pipeline Error Definitions
- Troubleshooting README
- Catalog Sync Commands
- Player Update Events
- Webview Surface Handling
- GPU Build Tooling Docs
- Audio Models & Jobs Docs
- Contact Sheet Side Windows
- Transcription Progress Events
- JamClub Adapter
- Queue Run Scope
- Desktop HTML Entry Points
- Binary Format Parsing
- QA Verdict Variants
- CLI Usage Docs
- Agent Rules & Graphify
- Linux GPU Build Script
- App Icon Assets
- Telegram Bridge

## God Nodes (most connected - your core abstractions)
1. `CalibrationError` - 62 edges
2. `CalibrationOptions` - 61 edges
3. `Dashboard` - 58 edges
4. `PipelineError` - 57 edges
5. `Audio engine build and local models README` - 52 edges
6. `EdlSegment` - 47 edges
7. `Edl` - 44 edges
8. `BridgeResult` - 44 edges
9. `bridge()` - 44 edges
10. `TimelineDock()` - 35 edges

## Surprising Connections (you probably didn't know these)
- `Десктопный таймлайн-редактор (`apps/desktop`)` --references--> `TimelineAudio`  [INFERRED]
  README.md → apps/desktop/src/timeline-audio.ts
- `preview_batch_arc()` --calls--> `pair_arc_directories()`  [INFERRED]
  apps/desktop/src-tauri/src/batch_arc.rs → crates/pipeline/src/pairing.rs
- `preview_clip_nudge_and_trim_render_a_single_clean_stereo_signal()` --calls--> `render_edl_preview_slice_details()`  [INFERRED]
  apps/desktop/src-tauri/src/timeline.rs → crates/audio-engine/src/assembly.rs
- `run_if_proxy()` --calls--> `run_process_streaming()`  [INFERRED]
  apps/desktop/src-tauri/src/log_tools.rs → crates/pipeline/src/process.rs
- `generate()` --calls--> `run_process_with_watchdog()`  [INFERRED]
  apps/desktop/src-tauri/src/qa_reel.rs → crates/pipeline/src/process.rs

## Import Cycles
- 1-file cycle: `crates/pipeline/src/queue.rs -> crates/pipeline/src/queue.rs`
- 2-file cycle: `crates/fetcher/src/lib.rs -> crates/fetcher/src/one_pace.rs -> crates/fetcher/src/lib.rs`
- 2-file cycle: `crates/fetcher/src/lib.rs -> crates/fetcher/src/torrent.rs -> crates/fetcher/src/lib.rs`
- 2-file cycle: `crates/audio-engine/src/media.rs -> crates/audio-engine/src/media/cache.rs -> crates/audio-engine/src/media.rs`
- 2-file cycle: `crates/audio-engine/src/media.rs -> crates/audio-engine/src/media/pcm.rs -> crates/audio-engine/src/media.rs`
- 2-file cycle: `crates/pipeline/src/checkpoint.rs -> crates/pipeline/src/lib.rs -> crates/pipeline/src/checkpoint.rs`
- 2-file cycle: `crates/pipeline/src/housekeeping.rs -> crates/pipeline/src/lib.rs -> crates/pipeline/src/housekeeping.rs`
- 2-file cycle: `crates/matcher/src/matching.rs -> crates/matcher/src/matching/solver.rs -> crates/matcher/src/matching.rs`
- 2-file cycle: `crates/qa-auditor/src/contact_sheet.rs -> crates/qa-auditor/src/lib.rs -> crates/qa-auditor/src/contact_sheet.rs`
- 2-file cycle: `crates/qa-auditor/src/lib.rs -> crates/qa-auditor/src/match_plot.rs -> crates/qa-auditor/src/lib.rs`
- 2-file cycle: `crates/matcher/src/fingerprint.rs -> crates/matcher/src/fingerprint/cache.rs -> crates/matcher/src/fingerprint.rs`
- 2-file cycle: `crates/matcher/src/audio.rs -> crates/matcher/src/lib.rs -> crates/matcher/src/audio.rs`
- 2-file cycle: `crates/matcher/src/lib.rs -> crates/matcher/src/probe.rs -> crates/matcher/src/lib.rs`
- 2-file cycle: `apps/desktop/src/dialogs.tsx -> apps/desktop/src/recovery-dialog.tsx -> apps/desktop/src/dialogs.tsx`
- 2-file cycle: `crates/audio-engine/src/donor_resolver.rs -> crates/audio-engine/src/donor_resolver/url_extractor.rs -> crates/audio-engine/src/donor_resolver.rs`
- 3-file cycle: `crates/fetcher/src/lib.rs -> crates/fetcher/src/torrent.rs -> crates/fetcher/src/one_pace.rs -> crates/fetcher/src/lib.rs`
- 3-file cycle: `crates/fetcher/src/donor.rs -> crates/fetcher/src/torrent.rs -> crates/fetcher/src/lib.rs -> crates/fetcher/src/donor.rs`
- 3-file cycle: `crates/fetcher/src/lib.rs -> crates/fetcher/src/media_cache.rs -> crates/fetcher/src/torrent.rs -> crates/fetcher/src/lib.rs`
- 3-file cycle: `crates/audio-engine/src/media.rs -> crates/audio-engine/src/media/pcm.rs -> crates/audio-engine/src/media/cache.rs -> crates/audio-engine/src/media.rs`
- 3-file cycle: `crates/audio-engine/src/donor_resolver.rs -> crates/audio-engine/src/donor_resolver/url_extractor.rs -> crates/audio-engine/src/donor_resolver/adapters.rs -> crates/audio-engine/src/donor_resolver.rs`

## Hyperedges (group relationships)
- **GPU build runtime stack** — crates_audio_engine_readme_directml, crates_audio_engine_readme_onnx_runtime, crates_audio_engine_readme_vulkan_sdk, crates_audio_engine_readme_whisper [EXTRACTED 1.00]
- **Windows build toolchain** — crates_audio_engine_readme_visual_studio_build_tools, crates_audio_engine_readme_windows_sdk, crates_audio_engine_readme_cmake, crates_audio_engine_readme_msvc_toolchain [EXTRACTED 1.00]
- **Native Playback Playback Controls** — apps_desktop_readme_native_playback, apps_desktop_readme_tauri_player, apps_desktop_readme_playback_speed_pitch_correction, apps_desktop_readme_stereo_ab [EXTRACTED 1.00]
- **QA Editor Edit and Rebuild Flow** — apps_desktop_readme_qa_editor, apps_desktop_readme_edl_json, apps_desktop_readme_qa_video_reel, apps_desktop_readme_risky_cut_markers [EXTRACTED 1.00]
- **Workspace Catalog Sync Flow** — apps_desktop_readme_workspace, apps_desktop_readme_onepace_db, apps_desktop_readme_episode_catalog, apps_desktop_readme_sync_catalog, apps_desktop_readme_episodes_override_json [EXTRACTED 1.00]
- **Desktop Timeline Editing Flow** — readme_desktop_editor, readme_timeline_editor, readme_libmpv_player, readme_jp_env, readme_whisper, readme_mdx_net [INFERRED 0.85]

## Communities (131 total, 15 thin omitted)

### Community 0 - "Audio Assembly Rendering"
Cohesion: 0.04
Nodes (71): apply_gain_and_limit(), apply_jp_envelope_to_samples(), assemble(), AssemblyOutput, audio_input(), AUTO_ISOLATE_TEMPO, bytes_to_f32(), Clip (+63 more)

### Community 1 - "Local Job Runner"
Cohesion: 0.05
Nodes (22): FILE, audit_timeline(), audit_timeline_counts_overlapping_matches_once(), DEFAULT_CATALOG_URL, desktop_neighbor_donors(), DesktopTorrentHook, item_job_id(), item_studio_fallback() (+14 more)

### Community 2 - "Audio Engine Calibration"
Cohesion: 0.06
Nodes (50): preview_clip_nudge_and_trim_render_a_single_clean_stereo_signal(), AB_FILES, AB_MS, Accepted, apply_runtime_settings(), build_windows(), calibrate(), InsufficientSamples (+42 more)

### Community 3 - "Safe Cut Boundary Refinement"
Cohesion: 0.06
Nodes (68): publish(), alternating_multitrack_overlap_routes_zero_one_zero_on_rapid_dialogue(), apply_cross_track_overlap(), apply_speech_recovery(), apply_speech_recovery_with_limits(), audio(), AudioSide, AudioWindow (+60 more)

### Community 4 - "Media Tool Calibration"
Cohesion: 0.06
Nodes (43): CalibrationOptions, AudioKey, Cache, CacheEntry, FileVersion, Tool, tool_path(), clock_seconds() (+35 more)

### Community 5 - "Matcher Ingest & Probing"
Cohesion: 0.07
Nodes (61): QaIssue, StageQa, analyze(), audio_output(), audio_stream(), AudioSelection, classify(), correlate() (+53 more)

### Community 6 - "EDL Seam Healing"
Cohesion: 0.07
Nodes (51): read_optional_json(), cached_power(), CONTEXT_AFTER_MS, CONTEXT_BEFORE_MS, gap_fallback_handles_micro_gaps_and_sizes_min_split_before_phrase_split(), gap_fallback_overhang(), heal_incoming_cut(), heal_outgoing_cut() (+43 more)

### Community 7 - "App Settings Management"
Cohesion: 0.08
Nodes (35): check_required_models(), check_tool_binary(), DEFAULT_SETTINGS_FILE, detect_runtime_paths(), download_required_models(), get_app_settings(), GLOBAL_PATHS, global_store() (+27 more)

### Community 8 - "Donor Resolution"
Cohesion: 0.07
Nodes (37): default_adapters(), cache_candidate_paths(), cache_target_path(), canonical_studio_key(), detect_single_untagged_donor_audio_stream(), DonorResolver, DonorResolverConfig, DonorResolveRequest (+29 more)

### Community 9 - "Job Run & Torrent Hook"
Cohesion: 0.05
Nodes (18): apply_settings_env(), CliTorrentHook, DEFAULT_CATALOG_URL, download_fetches_sources_propagates_progress_and_holds_donor_lease_until_finish(), download_uses_job_directory_sources_json_when_present(), EPISODE_ID, FetcherConfig, JobLeases (+10 more)

### Community 10 - "Torrent Downloading"
Cohesion: 0.07
Nodes (29): commit_part(), contains_ass(), DownloadError, ChecksumMismatch, InvalidDestination, Io, MissingVideo, NoReleases (+21 more)

### Community 11 - "Desktop QA Views & Markers"
Cohesion: 0.07
Nodes (34): apply_cut_nudge(), base64_encodes_unpadded_and_padded_chunks(), build_cut_views(), build_markers(), build_timeline_spans(), canonicalize_for_explorer(), cut_nudge_updates_destination_and_donor_edges_within_500ms_bounds(), CutBoundaryView (+26 more)

### Community 12 - "CLI Command Dispatch"
Cohesion: 0.08
Nodes (31): audio_options(), audit(), AuditArgs, build_audio(), BuildAudioArgs, calibrate(), CalibrateArgs, Cli (+23 more)

### Community 13 - "Timeline Dock API Types"
Cohesion: 0.04
Nodes (6): FLAG_CODES, MultiresolutionWaveform, PreviewSource, RISKY_CODES, TimelineDockProps, TimelineProgress

### Community 14 - "Desktop App Shell"
Cohesion: 0.07
Nodes (24): lucide-react@^0.468.0, react@^19.0.0, basename(), BatchArcDialog(), formatDuration(), Filter, filters, JobRow() (+16 more)

### Community 15 - "Cut Calibration & Muxing"
Cohesion: 0.09
Nodes (35): AssemblyOptions, ffmpeg(), archival(), dump_attachments(), mobile_input(), mobile_output(), telegram(), video_needs_timestamp_repair() (+27 more)

### Community 16 - "Donor URL Probing"
Cohesion: 0.11
Nodes (38): html_parser_extracts_video_source_m3u8_and_iframes(), analyze_html_players(), classify_content_type(), DEFAULT_BROWSER_UA, detect_block_reason(), detect_russian_or_studio_label(), DonorHttpOptions, DonorUrlProbeResult (+30 more)

### Community 17 - "SQLite Storage Repository"
Cohesion: 0.09
Nodes (16): CHRONOLOGICAL_ORDER, Episode, EPISODES_SELECT, Job, JobCheckpoint, JOBS_SELECT, MIGRATOR, Repository (+8 more)

### Community 18 - "Media Cache Management"
Cohesion: 0.11
Nodes (34): CacheLease, CleanupOutcome, InUse, Missing, Removed, directory_exists(), donor_key(), ensure_directory() (+26 more)

### Community 19 - "Pipeline Stage Manager"
Cohesion: 0.07
Nodes (21): PipelineError, AudioNotReady, CpuLimit, Database, DeleteActiveJob, EmptyBatch, InvalidControl, Io (+13 more)

### Community 20 - "Pipeline File & IO Utilities"
Cohesion: 0.08
Nodes (14): decode(), stem_times(), transcribe_and_preview_fishman_island_ep09(), dhash(), FILTER, FRAME_HEIGHT, luminance_variance(), MIN_ENTROPY (+6 more)

### Community 21 - "Desktop Dialogs & Inspector"
Cohesion: 0.08
Nodes (17): catalogArcs(), CatalogDialog(), CatalogSync, DeleteJobDialog(), Dialog(), ModelOnboardingDialog(), QaDialog(), QueueDialog() (+9 more)

### Community 22 - "Episode Catalog Fetching"
Cohesion: 0.12
Nodes (20): ATTEMPTS, compact_ranges(), DEFAULT_CATALOG_URL, EpisodeRange, EpisodeRegistry, invalid_ranges(), metadata_client(), parse_numbers() (+12 more)

### Community 23 - "Frame Fingerprint Extraction"
Cohesion: 0.11
Nodes (29): extract_cached(), HEADER_BYTES, load_fingerprints(), MAGIC, read(), read_exact(), RECORD_BYTES, save() (+21 more)

### Community 24 - "Donor Release Downloads"
Cohesion: 0.08
Nodes (25): DonorCatalog, DonorDownloader, DonorDownloadOptions, DonorError, CatalogHttp, CatalogJson, EmptyRemux, Fallback (+17 more)

### Community 25 - "Timeline Dock Rendering"
Cohesion: 0.07
Nodes (28): audioSignature(), ClipWaveform, cutPairs(), drawPeaks(), dstDurationPx(), formatClock(), indexIntervals(), lowerBound() (+20 more)

### Community 26 - "Process Tree Management"
Cohesion: 0.07
Nodes (4): check(), owned(), ProcessTree, resume_primary_thread()

### Community 27 - "Arc Pairing & Catalog"
Cohesion: 0.13
Nodes (35): EpisodeCatalogEntry, QueuedJob, BatchArcPreview, clean_stem_for_parsing(), collect_video_files(), detect_studio_in_text(), extract_bracket_original_episodes(), fake_catalog() (+27 more)

### Community 28 - "Desktop Editor Bridge"
Cohesion: 0.21
Nodes (30): get_job_logs(), history(), path(), watch_job_logs(), attach_local_donor(), bridge(), BridgeResult, Dashboard (+22 more)

### Community 29 - "Kodik & Site Adapters"
Cohesion: 0.08
Nodes (33): ANIDUB_SEARCH_URL, ANILIBERTY_SEARCH_URL, AniLibertyCatalog, AniLibertyEpisode, AniLibertyReleaseDetail, AniLibertyReleaseSummary, AniLibertyTorrent, ANIMESPIRIT_MAIN_URL (+25 more)

### Community 30 - "Media QA Auditing"
Cohesion: 0.15
Nodes (23): AuditError, Edl, Io, Json, Timeout, Tool, AuditOptions, build_reel() (+15 more)

### Community 31 - "Job Console & Recovery UI"
Cohesion: 0.10
Nodes (21): displayTime(), Filter, filters, formatLine(), JobConsole(), copy(), download(), exportText() (+13 more)

### Community 32 - "Fingerprint Search Solver"
Cohesion: 0.11
Nodes (17): CLUSTER_GAP_FRAMES, Hit, MAX_BUCKET, MAX_HITS, MultiIndex, MultiIndex<'a>, Position, Row (+9 more)

### Community 33 - "Tauri Configuration"
Cohesion: 0.06
Nodes (30): app, security, windows, enable, scope, build, beforeBuildCommand, beforeDevCommand (+22 more)

### Community 34 - "Contact Sheet Rendering"
Cohesion: 0.11
Nodes (26): absolute(), capture(), CapturedFrame, ContactSheetOptions, FRAME_H, FRAME_W, grab_error(), GUTTER (+18 more)

### Community 35 - "Job Log Watchers"
Cohesion: 0.09
Nodes (9): DEFAULT_LINES, Fields, HISTORY_BYTES, JobLayer, LINE_BYTES, LogWatchers, MAX_LINES, POLL_BYTES (+1 more)

### Community 36 - "Process Execution Streaming"
Cohesion: 0.12
Nodes (17): drain(), ProcessError, Cancelled, Exit, Io, Timeout, ProcessOutput, render() (+9 more)

### Community 37 - "Audio Engine Build Docs"
Cohesion: 0.12
Nodes (29): Audio engine build and local models README, apps/desktop, CMake, CMAKE_GENERATOR, CPU DLL network cache, ONNX CPU fallback, Desktop development with C++ workload, DirectML 1.15.4 (+21 more)

### Community 38 - "LocalRunner Download Stages"
Cohesion: 0.14
Nodes (6): DownloadStageHarness, LocalRunner, maybe_neighbor_donors(), nonempty_regular_file(), report_step_progress(), write_download_checkpoint()

### Community 39 - "Desktop Package Dependencies"
Cohesion: 0.09
Nodes (27): devDependencies, tailwindcss@^4.0.0, @tailwindcss/vite@^4.0.0, @tauri-apps/cli@^2.0.0, @types/react@^19.0.0, @types/react-dom@^19.0.0, typescript@~5.9.0, vite@^7.0.0 (+19 more)

### Community 40 - "Desktop Features Overview"
Cohesion: 0.09
Nodes (28): Browser Preview, donor_ru_stream, edl.json, ONEPACE_LIBMPV_PATH, ONEPACE_SYNC_HOME, Episode Catalog, episodes_override.json, FFmpeg and ffprobe (+20 more)

### Community 41 - "Player Module Commands"
Cohesion: 0.12
Nodes (15): AudioTracks, browse_dll_file(), browse_libmpv_path(), close_player(), LABEL, MarkerSeek, MAX_SPEED, MIN_SPEED (+7 more)

### Community 42 - "Audit Verdicts"
Cohesion: 0.09
Nodes (25): JobStatus, AutoApprove, Failed, NeedsReview, Pending, Running, WaitUserTrack, audit() (+17 more)

### Community 43 - "One Pace Release Archives"
Cohesion: 0.14
Nodes (18): ArchiveEntry, ArchiveFile, deduplicates_by_crc_and_keeps_distinct_files_in_a_batch(), DEFAULT_ARCHIVE_URL, nyaa_torrent_url(), OnePaceArchive, OnePaceProvider, OnePaceRelease (+10 more)

### Community 44 - "Timeline Audio Playback"
Cohesion: 0.09
Nodes (11): formatTime(), Player(), seekFromPlayer(), timelineSeek(), TimelineAudio, buffer, init(), TestAudioContext (+3 more)

### Community 45 - "Log Tools & QA Reel"
Cohesion: 0.15
Nodes (12): JobLog, active_tools(), groups_ffmpeg_progress_even_when_split_across_reads(), MediaTools, proxy_name(), run_if_proxy(), set_parent_death_signal(), StderrRelay (+4 more)

### Community 46 - "FFmpeg Fallback Media"
Cohesion: 0.16
Nodes (20): FallbackMedia, FallbackSubtitle, ffmpeg_command(), is_nonempty_file(), prepare(), prepare_remuxes_multi_audio_mkv_and_extracts_vtt(), probe_media(), ProbeChapter (+12 more)

### Community 47 - "Vocal Separation Providers"
Cohesion: 0.09
Nodes (15): active_inference_provider(), active_provider_store(), BINS, download(), download_with_progress(), FFT, HOP, OVERLAP (+7 more)

### Community 48 - "Desktop EDL Edit Commands"
Cohesion: 0.17
Nodes (18): apply_edl_adjustments(), apply_edl_and_rebuild(), audit_timeline_cuts(), build_qa_view(), EditableEdl, episode_title(), handle_finished_progress(), job_dir() (+10 more)

### Community 49 - "CLI Batch Arc Runner"
Cohesion: 0.13
Nodes (11): apply_tool_env(), BatchArcArgs, export_completed(), ExportCompletedArgs, fetch_onepace(), FetchOnepaceArgs, load_app_settings(), print_summary_table() (+3 more)

### Community 50 - "Queue Job Processing"
Cohesion: 0.23
Nodes (7): checkpoint(), get(), Queue, QueuedJob, replace_issues(), Row, save_manifest_snapshot()

### Community 51 - "Desktop Player Dependencies"
Cohesion: 0.09
Nodes (17): dependencies, @fontsource-variable/manrope@^5.2.0, react-dom@^19.0.0, @tauri-apps/api@^2.0.0, AudioMode, Control, FallbackMedia, FallbackSubtitle (+9 more)

### Community 52 - "Desktop Batch Arc"
Cohesion: 0.21
Nodes (15): BatchArcEpisodeProgress, BatchArcRunStatus, BatchArcState, build_status_snapshot(), cancel_batch_arc(), emit_if_tracked(), get_batch_arc_status(), preview_batch_arc() (+7 more)

### Community 53 - "Player Session State"
Cohesion: 0.20
Nodes (7): AudioMode, Japanese, Russian, StereoAb, PlaybackState, Session, Subtitle

### Community 54 - "Network Test Suite"
Cohesion: 0.12
Nodes (14): DonorTransport, Hls, Http, Torrent, check_fallback(), stalled_torrent_falls_back_to_hls_and_remuxes_locally(), stalled_torrent_falls_back_to_http_and_remuxes_locally(), catalog() (+6 more)

### Community 55 - "Donor Catalog Templates"
Cohesion: 0.13
Nodes (21): CatalogDocument, Array, Object, CatalogRule, default_quality(), expand_template(), format_placeholder(), load_catalog_candidates() (+13 more)

### Community 56 - "Windows Release Workflow"
Cohesion: 0.09
Nodes (22): runs-on, steps, jobs, build-windows, name, on, push, workflow_dispatch (+14 more)

### Community 57 - "Player Timeline Data"
Cohesion: 0.16
Nodes (18): CACHE_FILE, clean_ass_text(), contains_ass_drawing(), DONOR_BUCKET_MS, DonorAudio, extract_donor_audio(), extract_subtitles(), extract_waveform() (+10 more)

### Community 58 - "Media Cache Tests"
Cohesion: 0.17
Nodes (9): approve(), cleanup_rejects_a_job_directory_linked_outside_the_cache(), concurrent_and_reopened_managers_share_one_donor_per_episode_and_studio(), create_job(), donor_cleanup_can_only_remove_an_idle_entry_with_confirmed_upload(), fill(), job_cleanup_checks_the_approved_job_and_its_exact_upload(), record_upload() (+1 more)

### Community 59 - "Pipeline Test Harness"
Cohesion: 0.22
Nodes (16): StageRunner, a_reopened_worker_retries_an_interrupted_stage(), active_pause_checkpoints_and_active_cancel_interrupts_the_stage(), batches_are_atomic_and_arc_is_in_episode_order(), BlockingStage, controls_and_wait_user_track_persist_across_manager_reopen(), deleting_a_job_is_scoped_to_its_queue_entry_and_rejects_active_work(), failed_stage_can_resume_from_the_last_committed_stage() (+8 more)

### Community 60 - "Player Attachment Control"
Cohesion: 0.20
Nodes (7): get_player_backend_status(), Inner, Player, player_attach(), PlayerBackendStatus, ReloadRestore, Viewport

### Community 61 - "Batch Queue Requests"
Cohesion: 0.10
Nodes (11): Batch, BatchRequest, EpisodeSelection, Arc, Episodes, Control, Cancel, Pause (+3 more)

### Community 62 - "Fingerprint Matching"
Cohesion: 0.19
Nodes (16): bridge_diagonal_gaps(), DHASH_DISTANCE, diagonal_bridge(), donor_window(), DonorFrames, EDL_FILE, match_media(), MATCHER_QA_FILE (+8 more)

### Community 63 - "libmpv Library Loading"
Cohesion: 0.18
Nodes (11): ClientMessage, EndFile, explicit_library_reports_missing_dir_candidates_cleanly(), explicit_library_resolves_file_inside_directory_before_loading(), glob_prefix_dirs(), load_library(), open_explicit_library(), open_library() (+3 more)

### Community 64 - "Kodik Adapter"
Cohesion: 0.25
Nodes (10): attr_value(), fetch_text(), KodikAdapter, KodikEpisodeRef, KodikIframeProbe, KodikTranslationMeta, parse_kodik_episode_options(), parse_kodik_translations() (+2 more)

### Community 65 - "Russian Project README"
Cohesion: 0.13
Nodes (19): MIT License (Kirill Mel, 2026), final.mkv output container, onepace-cli (headless Rust pipeline CLI), onepace.db (SQLite job queue and catalog state), OnePace Sync (OnePaceApp), Processing Pipeline (Download → Ingest → Match → Calibrate → BuildAudio → Audit → Upload), QA Verdicts (AutoApprove / NeedsReview), telegram.mp4 lightweight export (+11 more)

### Community 66 - "Windows ONNX Runtime Init"
Cohesion: 0.15
Nodes (8): concurrent_requests_load_once_and_failed_entries_retry(), candidates(), CAPS, initialize(), load(), RUNTIME, RuntimeCapabilities, unpack()

### Community 67 - "Matching Test Suite"
Cohesion: 0.33
Nodes (15): gap(), match_fingerprints(), MatchReport, report(), anchors_keep_static_scenes_on_one_diagonal_and_reject_short_matches(), assert_match(), bridges_a_three_second_black_span_and_leaves_longer_black_spans_as_gaps(), codes() (+7 more)

### Community 68 - "Job Log Cursor"
Cohesion: 0.21
Nodes (12): Cursor, decode(), decodes_existing_tracing_logs(), FILE, follows_late_creation_partial_lines_rotation_and_truncation(), JobLogLine, LineEvent, messages() (+4 more)

### Community 69 - "libmpv FFI Bindings"
Cohesion: 0.24
Nodes (4): Api, Event, Mpv, SetString

### Community 70 - "Layered Audio Mixing"
Cohesion: 0.31
Nodes (16): assign_overlap_isolation(), gain(), in_fade(), l_cut_tail_extends_voice_onto_ducked_japanese_bed_with_fade_out(), Layer, merged_overlaps(), mix_layers(), neighbor_layer_rms() (+8 more)

### Community 71 - "Model Loading & Quantization"
Cohesion: 0.18
Nodes (14): bytes(), cached_model(), cached_model_with_progress(), Field, Fields, integer(), MODEL_FILE, quantize() (+6 more)

### Community 72 - "Project Features Overview"
Cohesion: 0.15
Nodes (12): Node.js, onepace-cli, Desktop Timeline Editor (apps/desktop, Tauri v2), EDL (edl.json edit list), JP Env (JP volume automation keyframe curve), libmpv Video Backend (libmpv-2.dll with WebView2/HTML5 fallback), MDX-Net (Kim_Vocal_2 vocal isolation), Timeline Editor (separate A/V playback, multiscale waveforms, DSP/ML segment render) (+4 more)

### Community 73 - "Core Types & Tempo"
Cohesion: 0.13
Nodes (7): AudioOffsetSample, clamp_segment_tempo(), DEFAULT_DUCKING_DB, deserialize_tempo_factor(), MAX_SEGMENT_TEMPO, MIN_SEGMENT_TEMPO, resolve_job_file()

### Community 74 - "DubStudio Release Matching"
Cohesion: 0.23
Nodes (11): ani_media_and_shachiburi_share_catalog_and_torznab_aliases(), contains_keyword(), DEFAULT_DUB_STUDIOS, DubStudio, AniDub, AniLibria, AniMedia, Shachiburi (+3 more)

### Community 75 - "Match Plot Generation"
Cohesion: 0.17
Nodes (13): MATCH_PLOT_FILE, shorten(), validate(), GAP_SHADE, generate_match_plot(), LEGEND_COLS, legend_position(), LEGEND_ROW (+5 more)

### Community 76 - "Stage Progress Events"
Cohesion: 0.14
Nodes (10): Settings, Stage, .ALL, Audit, BuildAudio, Calibrate, Download, Ingest (+2 more)

### Community 77 - "Signal Correlation Analysis"
Cohesion: 0.28
Nodes (13): CorrelationMethod, JapaneseWaveform, RussianEnvelope, envelope(), ENVELOPE_HOP, lag(), lag_with(), Peak (+5 more)

### Community 78 - "Studio Adapter Modes"
Cohesion: 0.13
Nodes (5): AniDubAdapter, OprusSiteAdapter, StudioSupportMode, AutoSite, CatalogOrLocal

### Community 79 - "Donor Candidate Resolution"
Cohesion: 0.25
Nodes (4): extract_media_urls(), ResolveContext, ResolvedCandidate, studio_matches()

### Community 80 - "Perceptual Hash Matching"
Cohesion: 0.14
Nodes (14): FRAME_BYTES, FRAME_WIDTH, MatchError, ChangedFrames, Fingerprint, InUse, InvalidMinimum, InvalidTimeline (+6 more)

### Community 81 - "QA Auditor Visual Output"
Cohesion: 0.20
Nodes (7): generate_cuts_contact_sheet(), BACKGROUND, canvas(), CUTS_CONTACT_SHEET_FILE, INK, MUTED, save()

### Community 82 - "Player Control Events"
Cohesion: 0.14
Nodes (14): Control, Audio, AuditionAudio, Chapter, ExitFullscreen, Fullscreen, Jump, Seek (+6 more)

### Community 83 - "Timeline Data Loading"
Cohesion: 0.18
Nodes (9): append_gap_markers(), build_stamp(), japanese_waveform_covers_reference_past_the_edl_duration(), load_timeline_data(), load_timeline_data_with_progress(), metadata_stream(), overview_peaks(), Progress (+1 more)

### Community 84 - "TypeScript Configuration"
Cohesion: 0.15
Nodes (12): compilerOptions, jsx, lib, module, moduleResolution, noEmit, noUnusedLocals, noUnusedParameters (+4 more)

### Community 85 - "Housekeeping & Output Publishing"
Cohesion: 0.31
Nodes (9): AppSettings, human_output_paths(), link_or_copy_replace(), post_approve_housekeeping(), publish_job_outputs(), publish_job_outputs_formats_sanitized_arc_names_hardlinks_and_replaces(), PublishedOutputs, resolve_path_from() (+1 more)

### Community 86 - "Stage Outcomes"
Cohesion: 0.23
Nodes (6): StageError, StageOutcome, Advance, Finish, WaitUserTrack, StageProgress

### Community 87 - "Log Streaming Buffer"
Cohesion: 0.20
Nodes (10): LogLevel, Debug, Error, Info, Trace, Warn, LogSource, Download (+2 more)

### Community 88 - "CLI Run Arguments"
Cohesion: 0.17
Nodes (12): Action, Cancel, Enqueue, Pause, ProbeUrl, Reprioritize, Resume, Status (+4 more)

### Community 90 - "Donor Attachment Flow"
Cohesion: 0.33
Nodes (9): attach_url_donor(), finalize_donor_attachment(), find_existing_cached_donor(), JobView, missing_or_first_episode(), read_or_default_manifest(), resolve_preserved_one_pace(), resolve_episode_numbers_from_repo() (+1 more)

### Community 91 - "Final Verdict & Status"
Cohesion: 0.24
Nodes (9): ManifestCheckpoint, FinalVerdict, AutoApprove, Failed, NeedsReview, JobStatus, verdict_from_audit(), verdict_from_audit_with_min_score() (+1 more)

### Community 92 - "Visual Debug Drawing"
Cohesion: 0.22
Nodes (9): draw_error(), VisualDebugError, CanvasTooLarge, Draw, FrameGrab, Image, InvalidEdl, Io (+1 more)

### Community 93 - "Storage Checkpoint Tests"
Cohesion: 0.40
Nodes (8): checkpoint(), checkpoint_updates_atomically_and_rejects_stale_revisions(), episode(), episode_progress_survives_catalog_updates_and_jobs_follow_story_order(), migrations_enable_foreign_keys_and_create_catalog(), qa_replacement_and_checkpoint_share_one_transaction(), queued_job(), uploads_are_deduplicated_by_episode_chat_and_size()

### Community 94 - "Windows Build Env Vars"
Cohesion: 0.22
Nodes (9): LIBCLANG_PATH, Cargo configs, libclang.dll, LLVM, ONEPACE_CPU_ONLY, Plain Cargo builds, Vulkan SDK, Whisper (+1 more)

### Community 95 - "QA Report & Scoring"
Cohesion: 0.33
Nodes (4): FinalQaReport, QaScore, u8, AuditReport

### Community 96 - "Rust Workspace Crates"
Cohesion: 0.67
Nodes (9): audio-engine, core-types, fetcher, matcher, onepace-cli, onepace-desktop, pipeline, qa-auditor (+1 more)

### Community 97 - "Windows GPU Build Script"
Cohesion: 0.36
Nodes (6): Get-ArchiveSha256(), Install-Libmpv(), Install-RuntimeFile(), Stage-RuntimeFile(), Sync-BundledResources(), Test-RealBinary()

### Community 99 - "Vocal Separation Sessions"
Cohesion: 0.36
Nodes (7): has_cuda_runtime(), has_directml_runtime(), infer(), open_session(), probe_inference_provider(), separate(), capabilities()

### Community 100 - "Queue Progress Events"
Cohesion: 0.25
Nodes (6): ProgressEvent, QueueState, Cancelled, Finished, Paused, Queued

### Community 101 - "Audit Test Suite"
Cohesion: 0.39
Nodes (5): audits_real_mkv_builds_reel_and_replaces_sqlite_findings_on_retry(), matched(), merges_adjacent_gap_events_and_counts_uncovered_edl_time(), overlapping_multitrack_matches_count_full_coverage_without_false_gaps(), separates_minor_subtitle_overlaps_and_tolerates_voiceover_jumps()

### Community 102 - "Settings Dialog UI"
Cohesion: 0.38
Nodes (6): SettingsDialog(), buildPayload(), handleReset(), handleSubmit(), runProbe(), StatusPill()

### Community 103 - "Job Source Registration"
Cohesion: 0.33
Nodes (6): missing_donor_recovery_preserves_one_pace_and_supports_local_and_url(), queue_batch(), Selection, Arc, Episodes, register_job_sources()

### Community 104 - "QA Auditor Tests"
Cohesion: 0.38
Nodes (3): contact_sheet_shows_both_sources_on_each_side_of_a_cut(), generates_match_plot_from_mock_edl(), matched()

### Community 107 - "Required Model Checks"
Cohesion: 0.57
Nodes (6): check_required_models(), ensure_required_models(), ModelDownloadProgress, RequiredModelsStatus, has_cached_model(), is_cached()

### Community 108 - "Pipeline Error Definitions"
Cohesion: 0.29
Nodes (6): PipelineError, InvalidInput, InvalidQaScore, Io, Json, StageFailed

### Community 109 - "Troubleshooting README"
Cohesion: 0.29
Nodes (6): GPU vs. CPU fallback, `libmpv-2.dll` не найден / не загружается, Восстановление задач, Десктопный редактор и экспорт, Решение частых проблем (Troubleshooting), Скачивание релизов One Pace

### Community 110 - "Catalog Sync Commands"
Cohesion: 0.53
Nodes (3): list_catalog(), perform_catalog_sync(), query_catalog()

### Community 111 - "Player Update Events"
Cohesion: 0.47
Nodes (5): Update, Failed, Loaded, Shortcut, Shutdown

### Community 112 - "Webview Surface Handling"
Cohesion: 0.53
Nodes (3): destroy(), position(), Surface

### Community 113 - "GPU Build Tooling Docs"
Cohesion: 0.33
Nodes (5): apt-get, LLVM.LLVM package, macOS default backend, NuGet, winget

### Community 114 - "Audio Models & Jobs Docs"
Cohesion: 0.40
Nodes (6): Cached stems, Donor audio, isolated clip job, jobs/, models/, Offline render

### Community 115 - "Contact Sheet Side Windows"
Cohesion: 0.40
Nodes (4): near_edge(), Side, After, Before

### Community 118 - "Queue Run Scope"
Cohesion: 0.40
Nodes (4): RunScope, All, Batch, Job

### Community 119 - "Desktop HTML Entry Points"
Cohesion: 0.50
Nodes (4): OnePace Sync Desktop Entry HTML, /src/main.tsx, OnePace Sync Player HTML, /src/player.tsx

### Community 121 - "QA Verdict Variants"
Cohesion: 0.50
Nodes (4): QaVerdict, Fail, Pass, Warn

### Community 122 - "CLI Usage Docs"
Cohesion: 0.50
Nodes (4): Быстрый старт: примеры команд, Одиночная задача (отладка по стадиям), Очередь и пакетная обработка арки, Синхронизация выходной папки output/<Arc Name>/ для завершённых задач

## Knowledge Gaps
- **253 isolated node(s):** `InUse`, `Missing`, `Removed`, `Exclusive`, `Shared` (+248 more)
  These have ≤1 connection - possible missing edges or undocumented components. (Counts symbols only; 911 node(s) total have ≤1 connection when file, concept and rationale nodes are included.)
- **15 thin communities (<3 nodes) omitted from report** — run `graphify query` to explore isolated nodes.

## Suggested Questions
_Questions this graph is uniquely positioned to answer:_

- **Why does `runner` connect `Tauri Configuration` to `Desktop Batch Arc`?**
  _High betweenness centrality (0.034) - this node is a cross-community bridge._
- **Are the 6 inferred relationships involving `Dashboard` (e.g. with `SettingsManager` and `check_required_models()`) actually correct?**
  _`Dashboard` has 6 INFERRED edges - model-reasoned connections that need verification._
- **What connects `InUse`, `Missing`, `Removed` to the rest of the system?**
  _253 weakly-connected nodes found - possible documentation gaps or missing edges._
- **Should `Audio Assembly Rendering` be split into smaller, more focused modules?**
  _Cohesion score 0.04443309499489275 - nodes in this community are weakly interconnected._
- **Why does `Control` connect `Player Control Events` to `Player Module Commands`, `Player Session State`?**
  _High betweenness centrality (0.021) - this node is a cross-community bridge._
- **Should `Local Job Runner` be split into smaller, more focused modules?**
  _Cohesion score 0.045037292025243834 - nodes in this community are weakly interconnected._
- **Should `Audio Engine Calibration` be split into smaller, more focused modules?**
  _Cohesion score 0.05765765765765766 - nodes in this community are weakly interconnected._