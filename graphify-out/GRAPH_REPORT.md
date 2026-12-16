# Graph Report - OnepaceApp  (2026-12-17)

## Corpus Check
- 121 files · ~126,594 words
- Verdict: corpus is large enough that graph structure adds value.
- Unclassified: 14 file(s) not represented in the graph (top: .dll 6, (none) 3, .toml 2)

## Summary
- 2580 nodes · 6509 edges · 114 communities (102 shown, 12 thin omitted)
- Extraction: 96% EXTRACTED · 4% INFERRED · 0% AMBIGUOUS · INFERRED: 260 edges (avg confidence: 0.77)
- Token cost: 0 input · 0 output

## Graph Freshness
- Built from commit: `fb84abe2`
- Run `git rev-parse HEAD` and compare to check if the graph is stale.
- Run `graphify update .` after code changes (no API cost).

## Community Hubs (Navigation)
- Dashboard
- media_cache.rs
- QA contact sheet & drawing
- audio-engine/src/lib.rs
- Repository
- torrent.rs
- run_job.rs
- Vocal separation & signal models
- assembly.rs
- Audio assembly & layering
- Safe audio cut assessment
- Audio engine timing & API
- PCM & media cache
- core-types/src/lib.rs
- Donor catalog download
- audit.rs
- README docs & concepts
- Windows process control
- audit/media.rs
- Desktop player UI & dependencies
- Desktop API & preview models
- fingerprint.rs
- vocal_separation.rs
- audio.rs
- Desktop dialogs & catalog UI
- Job logs & debug events
- run_job.rs
- Desktop build dependencies
- healing.rs
- TimelineDock
- CLI job source options
- job_logs.rs
- Player control surface
- Player fallback & final MKV
- Media
- Audio media probe types
- One Pace archive provider
- player.tsx
- voice_mix.rs
- Player
- src-tauri/src/main.rs
- CalibrationError
- pipeline/src/tests.rs
- assembly/tests.rs
- Pipeline queue & worker locks
- Pipeline job queue API
- mod.rs
- Player controls & fullscreen
- fallback.rs
- src-tauri/src/batch_arc.rs
- Job console UI
- Donor transport & tests
- refine_boundary_with_recovery_bounds
- PipelineManager
- qa-auditor/src/lib.rs
- fetcher/src/tests.rs
- job-console.tsx
- path
- QueuedJob
- media_cache_tests.rs
- CLI run job actions
- model.rs
- windows_runtime.rs
- core-types/src/tests.rs
- MatchError
- AuditReport
- Audio assembly tests
- matching/tests.rs
- OnePace Sync (OnePaceApp)
- batch-arc-dialog.tsx
- Job status & QA types
- qa-auditor/src/lib.rs
- timeline.rs
- Core type conversion errors
- Process tests & semantics
- refine_cuts_with_fixed_boundaries
- donor_tests.rs
- storage/src/tests.rs
- VisualDebugError
- AuditError
- Pipeline queue controls
- Player surface viewport
- checkpoint.rs
- JobLogLine
- transcription.rs
- queue.rs
- storage/src/lib.rs
- audio-engine/src/tests.rs
- Visual Studio Build Tools
- signal.rs
- bootstrap-and-build.mjs
- InferenceDevice
- media/cache.rs
- build-with-gpu.ps1
- storage/build.rs
- tg-bridge/src/lib.rs
- Onepace Desktop App Icon
- tg-bridge
- ready
- result
- calibrate
- measure
- scripts
- Mpv
- path
- Cursor
- pathbuf
- JobCheckpoint
- Update
- Side

## God Nodes (most connected - your core abstractions)
1. `CalibrationError` - 61 edges
2. `Edl` - 61 edges
3. `CalibrationOptions` - 59 edges
4. `PipelineError` - 58 edges
5. `EdlSegment` - 53 edges
6. `Dashboard` - 48 edges
7. `Repository` - 45 edges
8. `QueuedJob` - 44 edges
9. `BridgeResult` - 38 edges
10. `bridge()` - 38 edges

## Surprising Connections (you probably didn't know these)
- `Десктопный таймлайн-редактор (`apps/desktop`)` --references--> `TimelineAudio`  [INFERRED]
  README.md → apps/desktop/src/timeline-audio.ts
- `write_edl_visuals()` --calls--> `generate_cuts_contact_sheet()`  [INFERRED]
  apps/desktop/src-tauri/src/runner.rs → crates/qa-auditor/src/contact_sheet.rs
- `write_edl_visuals()` --calls--> `generate_match_plot()`  [INFERRED]
  apps/desktop/src-tauri/src/runner.rs → crates/qa-auditor/src/match_plot.rs
- `preview_edl_edit()` --calls--> `render_edl_preview_slice_details()`  [INFERRED]
  apps/desktop/src-tauri/src/main.rs → crates/audio-engine/src/assembly.rs
- `qa_artifact_image()` --calls--> `generate_cuts_contact_sheet()`  [INFERRED]
  apps/desktop/src-tauri/src/main.rs → crates/qa-auditor/src/contact_sheet.rs

## Import Cycles
- 1-file cycle: `crates/pipeline/src/queue.rs -> crates/pipeline/src/queue.rs`
- 2-file cycle: `crates/audio-engine/src/media.rs -> crates/audio-engine/src/media/pcm.rs -> crates/audio-engine/src/media.rs`
- 2-file cycle: `crates/audio-engine/src/media.rs -> crates/audio-engine/src/media/cache.rs -> crates/audio-engine/src/media.rs`
- 2-file cycle: `crates/fetcher/src/lib.rs -> crates/fetcher/src/one_pace.rs -> crates/fetcher/src/lib.rs`
- 2-file cycle: `crates/matcher/src/lib.rs -> crates/matcher/src/probe.rs -> crates/matcher/src/lib.rs`
- 2-file cycle: `crates/matcher/src/matching.rs -> crates/matcher/src/matching/solver.rs -> crates/matcher/src/matching.rs`
- 2-file cycle: `crates/matcher/src/audio.rs -> crates/matcher/src/lib.rs -> crates/matcher/src/audio.rs`
- 2-file cycle: `crates/pipeline/src/checkpoint.rs -> crates/pipeline/src/lib.rs -> crates/pipeline/src/checkpoint.rs`
- 2-file cycle: `crates/matcher/src/fingerprint.rs -> crates/matcher/src/fingerprint/cache.rs -> crates/matcher/src/fingerprint.rs`
- 2-file cycle: `crates/qa-auditor/src/lib.rs -> crates/qa-auditor/src/match_plot.rs -> crates/qa-auditor/src/lib.rs`
- 2-file cycle: `crates/qa-auditor/src/contact_sheet.rs -> crates/qa-auditor/src/lib.rs -> crates/qa-auditor/src/contact_sheet.rs`
- 3-file cycle: `crates/audio-engine/src/media.rs -> crates/audio-engine/src/media/pcm.rs -> crates/audio-engine/src/media/cache.rs -> crates/audio-engine/src/media.rs`
- 3-file cycle: `crates/fetcher/src/lib.rs -> crates/fetcher/src/torrent.rs -> crates/fetcher/src/one_pace.rs -> crates/fetcher/src/lib.rs`
- 3-file cycle: `crates/matcher/src/audio.rs -> crates/matcher/src/probe.rs -> crates/matcher/src/lib.rs -> crates/matcher/src/audio.rs`
- 4-file cycle: `crates/fetcher/src/donor.rs -> crates/fetcher/src/torrent.rs -> crates/fetcher/src/one_pace.rs -> crates/fetcher/src/lib.rs -> crates/fetcher/src/donor.rs`
- 4-file cycle: `crates/fetcher/src/lib.rs -> crates/fetcher/src/media_cache.rs -> crates/fetcher/src/torrent.rs -> crates/fetcher/src/one_pace.rs -> crates/fetcher/src/lib.rs`
- 5-file cycle: `crates/fetcher/src/donor.rs -> crates/fetcher/src/torrent.rs -> crates/fetcher/src/one_pace.rs -> crates/fetcher/src/lib.rs -> crates/fetcher/src/media_cache.rs -> crates/fetcher/src/donor.rs`

## Hyperedges (group relationships)
- **Kim Vocal 2 first-use download workflow** — crates_audio_engine_readme_isolated_clip_job, crates_audio_engine_readme_kim_vocal_2, crates_audio_engine_readme_kimberleyjensen, crates_audio_engine_readme_sha256_verification, crates_audio_engine_readme_fp16_weight_cache, crates_audio_engine_readme_kim_vocal_2_weights_url [EXTRACTED 1.00]
- **Local separation execution stack** — crates_audio_engine_readme_local_separation, crates_audio_engine_readme_onnx_runtime, crates_audio_engine_readme_directml, crates_audio_engine_readme_fp32_inference, crates_audio_engine_readme_execution_providers [EXTRACTED 1.00]
- **Native Playback Playback Controls** — apps_desktop_readme_native_playback, apps_desktop_readme_tauri_player, apps_desktop_readme_playback_speed_pitch_correction, apps_desktop_readme_stereo_ab [EXTRACTED 1.00]
- **QA Editor Edit and Rebuild Flow** — apps_desktop_readme_qa_editor, apps_desktop_readme_edl_json, apps_desktop_readme_qa_video_reel, apps_desktop_readme_risky_cut_markers [EXTRACTED 1.00]
- **Workspace Catalog Sync Flow** — apps_desktop_readme_workspace, apps_desktop_readme_onepace_db, apps_desktop_readme_episode_catalog, apps_desktop_readme_sync_catalog, apps_desktop_readme_episodes_override_json [EXTRACTED 1.00]

## Communities (114 total, 12 thin omitted)

### Community 0 - "Dashboard"
Cohesion: 0.17
Nodes (31): get_job_logs(), history(), path(), watch_job_logs(), bridge(), BridgeResult, Dashboard, delete_job() (+23 more)

### Community 1 - "media_cache.rs"
Cohesion: 0.12
Nodes (32): CacheLease, CleanupOutcome, InUse, Missing, Removed, directory_exists(), donor_key(), ensure_directory() (+24 more)

### Community 2 - "QA contact sheet & drawing"
Cohesion: 0.10
Nodes (38): audio(), auto_l_cut_triggers_only_when_jp_speech_after_cut_is_quiet(), auto_rate_stretch_fits_speech_overhang_and_isolates_single_track(), AUTO_STRETCH_MIN, contiguous_donor_split_accepts_isolated_l_cut_at_unit_tempo(), CutAssessment, CutIssue, CutIssueCode (+30 more)

### Community 3 - "audio-engine/src/lib.rs"
Cohesion: 0.14
Nodes (17): AB_FILES, AB_MS, Accepted, CalibrationReport, DRIFT_THRESHOLD_MS, effective_render_threads(), MAX_CALIBRATION_ATTEMPTS, MIN_CONFIDENCE (+9 more)

### Community 4 - "Repository"
Cohesion: 0.16
Nodes (6): Episode, Job, Repository, StorageError, CheckpointConflict, Migration

### Community 5 - "torrent.rs"
Cohesion: 0.07
Nodes (29): commit_part(), contains_ass(), DownloadError, ChecksumMismatch, InvalidDestination, Io, MissingVideo, NoReleases (+21 more)

### Community 6 - "run_job.rs"
Cohesion: 0.05
Nodes (21): MediaTools, audit_timeline(), audit_timeline_counts_overlapping_matches_once(), DEFAULT_CATALOG_URL, desktop_neighbor_donors(), JobLeases, JobSourcesFile, ByEpisode (+13 more)

### Community 7 - "Vocal separation & signal models"
Cohesion: 0.09
Nodes (19): AudioKey, Cache, CacheEntry, INTEGRATED, analysis_workers(), ASSEMBLY_RATE, clear_episode_caches(), convert() (+11 more)

### Community 8 - "assembly.rs"
Cohesion: 0.08
Nodes (38): apply_gain_and_limit(), assemble(), AssemblyOutput, audio_input(), AUTO_ISOLATE_TEMPO, donor_clip(), DonorTracks, extract_pcm() (+30 more)

### Community 9 - "Audio assembly & layering"
Cohesion: 0.11
Nodes (31): active_settings(), check_tool_binary(), DEFAULT_SETTINGS_FILE, detect_runtime_paths(), get_app_settings(), GLOBAL_PATHS, global_store(), InferenceProbeStatus (+23 more)

### Community 10 - "Safe audio cut assessment"
Cohesion: 0.17
Nodes (14): Api, ClientMessage, EndFile, Event, explicit_library_reports_missing_dir_candidates_cleanly(), explicit_library_resolves_file_inside_directory_before_loading(), glob_prefix_dirs(), Handle (+6 more)

### Community 11 - "Audio engine timing & API"
Cohesion: 0.05
Nodes (6): FLAG_CODES, MultiresolutionWaveform, PreviewSource, RISKY_CODES, TimelineDockProps, TimelineProgress

### Community 12 - "PCM & media cache"
Cohesion: 0.14
Nodes (17): compact_ranges(), EpisodeRange, EpisodeRegistry, invalid_ranges(), metadata_client(), parse_numbers(), parse_original_episodes(), RegistryError (+9 more)

### Community 13 - "core-types/src/lib.rs"
Cohesion: 0.10
Nodes (12): clamp_segment_tempo(), DEFAULT_DUCKING_DB, deserialize_tempo_factor(), FinalQaReport, MAX_SEGMENT_TEMPO, MIN_SEGMENT_TEMPO, QaVerdict, Fail (+4 more)

### Community 14 - "Donor catalog download"
Cohesion: 0.07
Nodes (37): OnePace Sync Player HTML page, /src/player.tsx module entry, Browser Preview, donor_ru_stream, edl.json, LIBCLANG_PATH, ONEPACE_LIBMPV_PATH, ONEPACE_SYNC_HOME (+29 more)

### Community 15 - "audit.rs"
Cohesion: 0.09
Nodes (22): audit(), disposition(), disposition_with_min_score(), IngestAudioMeta, IngestQaMeta, is_single_track_voice_over(), MAX_DELTA_MS, MAX_JUMP_LU (+14 more)

### Community 16 - "README docs & concepts"
Cohesion: 0.08
Nodes (4): check(), owned(), ProcessTree, resume_primary_thread()

### Community 17 - "Windows process control"
Cohesion: 0.08
Nodes (22): PipelineError, AudioNotReady, CpuLimit, Database, DeleteActiveJob, EmptyBatch, InvalidControl, Io (+14 more)

### Community 18 - "audit/media.rs"
Cohesion: 0.17
Nodes (21): ebu_track(), EbuTrack, tool_command(), QaIssue, AuditOptions, issue(), build_reel(), checked() (+13 more)

### Community 19 - "Desktop player UI & dependencies"
Cohesion: 0.11
Nodes (20): read_local_donor_catalog(), DonorCatalog, DonorDownloader, DonorDownloadOptions, DonorError, CatalogHttp, CatalogJson, EmptyRemux (+12 more)

### Community 20 - "Desktop API & preview models"
Cohesion: 0.13
Nodes (36): EpisodeCatalogEntry, BatchArcPreview, clean_stem_for_parsing(), collect_video_files(), detect_studio_in_text(), extract_bracket_original_episodes(), fake_catalog(), find_catalog_arc() (+28 more)

### Community 21 - "fingerprint.rs"
Cohesion: 0.11
Nodes (13): dhash(), FILTER, InvalidTimestamp, FingerprintExtractor, FRAME_HEIGHT, luminance_variance(), MIN_ENTROPY, PresentationTimestamp (+5 more)

### Community 22 - "vocal_separation.rs"
Cohesion: 0.10
Nodes (21): active_inference_provider(), active_provider_store(), BINS, FFT, has_cuda_runtime(), has_directml_runtime(), HOP, infer() (+13 more)

### Community 23 - "audio.rs"
Cohesion: 0.07
Nodes (58): analyze(), audio_output(), audio_stream(), AudioSelection, classify(), correlate(), correlated_japanese(), DonorAudioTrack (+50 more)

### Community 24 - "Desktop dialogs & catalog UI"
Cohesion: 0.11
Nodes (23): extract_cached(), HEADER_BYTES, load_fingerprints(), MAGIC, read(), read_exact(), RECORD_BYTES, save() (+15 more)

### Community 25 - "Job logs & debug events"
Cohesion: 0.11
Nodes (27): absolute(), capture(), CapturedFrame, ContactSheetOptions, FRAME_H, FRAME_W, grab_error(), GUTTER (+19 more)

### Community 26 - "run_job.rs"
Cohesion: 0.11
Nodes (18): Action, Cancel, Enqueue, Pause, Reprioritize, Resume, Status, download_fetches_sources_propagates_progress_and_holds_donor_lease_until_finish() (+10 more)

### Community 27 - "Desktop build dependencies"
Cohesion: 0.10
Nodes (17): catalogArcs(), CatalogDialog(), CatalogSync, DeleteJobDialog(), Dialog(), QaDialog(), QueueDialog(), SyncCatalogButton() (+9 more)

### Community 28 - "healing.rs"
Cohesion: 0.15
Nodes (26): cached_power(), CONTEXT_AFTER_MS, CONTEXT_BEFORE_MS, gap_fallback_handles_micro_gaps_and_sizes_min_split_before_phrase_split(), gap_fallback_overhang(), heal_incoming_cut(), heal_outgoing_cut(), heal_risky_cuts() (+18 more)

### Community 29 - "TimelineDock"
Cohesion: 0.08
Nodes (25): audioSignature(), ClipWaveform, cutPairs(), drawPeaks(), dstDurationPx(), formatClock(), indexIntervals(), lowerBound() (+17 more)

### Community 30 - "CLI job source options"
Cohesion: 0.21
Nodes (19): FrameFingerprint, bridge_diagonal_gaps(), DHASH_DISTANCE, diagonal_bridge(), donor_window(), DonorFrames, EDL_FILE, match_media() (+11 more)

### Community 31 - "job_logs.rs"
Cohesion: 0.09
Nodes (11): decode(), decodes_existing_tracing_logs(), DEFAULT_LINES, Fields, HISTORY_BYTES, JobLayer, LINE_BYTES, LogWatchers (+3 more)

### Community 32 - "Player control surface"
Cohesion: 0.10
Nodes (24): audio_options(), audit(), AuditArgs, build_audio(), BuildAudioArgs, calibrate(), CalibrateArgs, ingest() (+16 more)

### Community 33 - "Player fallback & final MKV"
Cohesion: 0.11
Nodes (16): post_approve_housekeeping(), resolve_path_from(), sanitize_filename_part(), SELF_HEAL_METADATA_KEY, drain(), ProcessError, Cancelled, Exit (+8 more)

### Community 34 - "Media"
Cohesion: 0.13
Nodes (16): AssemblyOptions, archival(), dump_attachments(), mobile_input(), mobile_output(), telegram(), video_needs_timestamp_repair(), Attachment (+8 more)

### Community 35 - "Audio media probe types"
Cohesion: 0.14
Nodes (18): ArchiveEntry, ArchiveFile, deduplicates_by_crc_and_keeps_distinct_files_in_a_batch(), DEFAULT_ARCHIVE_URL, nyaa_torrent_url(), OnePaceArchive, OnePaceProvider, OnePaceRelease (+10 more)

### Community 36 - "One Pace archive provider"
Cohesion: 0.09
Nodes (32): dependencies, @fontsource-variable/manrope@^5.2.0, lucide-react@^0.468.0, react@^19.0.0, react-dom@^19.0.0, @tauri-apps/api@^2.0.0, devDependencies, tailwindcss@^4.0.0 (+24 more)

### Community 37 - "player.tsx"
Cohesion: 0.08
Nodes (18): AudioMode, Control, FallbackMedia, FallbackSubtitle, formatTime(), native, PlaybackState, Player() (+10 more)

### Community 38 - "voice_mix.rs"
Cohesion: 0.10
Nodes (21): Clip, FRAMES_PER_MS, OwnedClip, PieceTask, ATTACK_MS, cached_range(), cached_tile(), CONTEXT_MS (+13 more)

### Community 39 - "Player"
Cohesion: 0.14
Nodes (4): TimelineAudio, buffer, init(), TestAudioContext

### Community 40 - "src-tauri/src/main.rs"
Cohesion: 0.08
Nodes (53): apply_cut_nudge(), apply_edl_adjustments(), apply_edl_and_rebuild(), audit_timeline_cuts(), base64_encodes_unpadded_and_padded_chunks(), build_cut_views(), build_markers(), build_qa_view() (+45 more)

### Community 41 - "CalibrationError"
Cohesion: 0.15
Nodes (28): CalibrationError, InvalidDrift, InvalidEdl, Io, Json, Tool, Track, CalibrationOptions (+20 more)

### Community 42 - "pipeline/src/tests.rs"
Cohesion: 0.22
Nodes (16): StageRunner, a_reopened_worker_retries_an_interrupted_stage(), active_pause_checkpoints_and_active_cancel_interrupts_the_stage(), batches_are_atomic_and_arc_is_in_episode_order(), BlockingStage, controls_and_wait_user_track_persist_across_manager_reopen(), deleting_a_job_is_scoped_to_its_queue_entry_and_rejects_active_work(), failed_stage_can_resume_from_the_last_committed_stage() (+8 more)

### Community 43 - "assembly/tests.rs"
Cohesion: 0.22
Nodes (11): bytes_to_f32(), join_piece(), join_piece_samples(), assembles_mixed_donors_and_japanese_gap_preserving_mkv_and_capping_mp4(), crossfade_overlaps_both_handles_without_losing_timeline_frames(), donor(), layered_preview_and_full_pcm_keep_both_voices_and_duck_the_bed(), matched() (+3 more)

### Community 44 - "Pipeline queue & worker locks"
Cohesion: 0.11
Nodes (17): CLUSTER_GAP_FRAMES, Hit, MAX_BUCKET, MAX_HITS, MultiIndex, MultiIndex<'a>, Position, Row (+9 more)

### Community 45 - "Pipeline job queue API"
Cohesion: 0.16
Nodes (12): checkpoint(), Control, Cancel, Pause, Prioritize, Resume, get(), QueuedJob (+4 more)

### Community 46 - "mod.rs"
Cohesion: 0.08
Nodes (27): AudioMode, Japanese, Russian, StereoAb, AudioTracks, browse_dll_file(), browse_libmpv_path(), get_player_backend_status() (+19 more)

### Community 47 - "Player controls & fullscreen"
Cohesion: 0.28
Nodes (16): assign_overlap_isolation(), gain(), in_fade(), l_cut_tail_extends_voice_onto_ducked_japanese_bed_with_fade_out(), Layer, merged_overlaps(), mix_layers(), neighbor_layer_rms() (+8 more)

### Community 48 - "fallback.rs"
Cohesion: 0.17
Nodes (20): FallbackMedia, FallbackSubtitle, ffmpeg_command(), is_nonempty_file(), prepare(), prepare_remuxes_multi_audio_mkv_and_extracts_vtt(), probe_media(), ProbeChapter (+12 more)

### Community 49 - "src-tauri/src/batch_arc.rs"
Cohesion: 0.10
Nodes (18): apply_tool_env(), BatchArcArgs, fetch_onepace(), FetchOnepaceArgs, load_app_settings(), print_summary_table(), resolve_rel(), run() (+10 more)

### Community 50 - "Job console UI"
Cohesion: 0.09
Nodes (21): app, security, windows, enable, scope, build, beforeBuildCommand, beforeDevCommand (+13 more)

### Community 51 - "Donor transport & tests"
Cohesion: 0.14
Nodes (22): BatchArcEpisodeProgress, BatchArcRunStatus, BatchArcState, build_status_snapshot(), cancel_batch_arc(), emit_if_tracked(), get_batch_arc_status(), preview_batch_arc() (+14 more)

### Community 52 - "refine_boundary_with_recovery_bounds"
Cohesion: 0.23
Nodes (14): apply_cross_track_overlap(), apply_speech_recovery(), apply_speech_recovery_with_limits(), AudioSide, AudioWindow, DonorEdge<'a>, isolated_stretch_pause_uses_relaxed_right_floor_for_single_track(), measure_speech_onset_lead() (+6 more)

### Community 54 - "qa-auditor/src/lib.rs"
Cohesion: 0.13
Nodes (16): EdlSegmentKind, Gap, Match, MATCH_PLOT_FILE, shorten(), validate(), GAP_SHADE, generate_match_plot() (+8 more)

### Community 55 - "fetcher/src/tests.rs"
Cohesion: 0.19
Nodes (7): catalog(), EPISODE_ID, falls_back_to_persisted_cache_on_404_and_when_offline(), fetch_caches_disjoint_ranges_and_refresh_retries_temporary_errors(), range(), serve(), sync_catalog_populates_all_arcs_and_falls_back_to_overrides_when_offline()

### Community 56 - "job-console.tsx"
Cohesion: 0.18
Nodes (14): displayTime(), Filter, filters, formatLine(), JobConsole(), copy(), download(), exportText() (+6 more)

### Community 57 - "path"
Cohesion: 0.18
Nodes (8): JobLog, active_tools(), groups_ffmpeg_progress_even_when_split_across_reads(), proxy_name(), run_if_proxy(), set_parent_death_signal(), StderrRelay, TOOLS

### Community 58 - "QueuedJob"
Cohesion: 0.13
Nodes (14): DownloadStageHarness, JobLeases, LocalRunner, maybe_neighbor_donors(), nonempty_regular_file(), report_step_progress(), write_download_checkpoint(), QueuedJob (+6 more)

### Community 59 - "media_cache_tests.rs"
Cohesion: 0.15
Nodes (11): approve(), cancelling_cleanup_keeps_the_exclusive_lock_until_deletion_finishes(), cleanup_rejects_a_job_directory_linked_outside_the_cache(), concurrent_and_reopened_managers_share_one_donor_per_episode_and_studio(), create_job(), donor_cleanup_can_only_remove_an_idle_entry_with_confirmed_upload(), fill(), job_cleanup_checks_the_approved_job_and_its_exact_upload() (+3 more)

### Community 60 - "CLI run job actions"
Cohesion: 0.12
Nodes (10): Settings, Stage, .ALL, Audit, BuildAudio, Calibrate, Download, Ingest (+2 more)

### Community 61 - "model.rs"
Cohesion: 0.14
Nodes (14): bytes(), cached_model(), Field, Fields, Fields<'a>, integer(), MODEL_FILE, quantize() (+6 more)

### Community 62 - "windows_runtime.rs"
Cohesion: 0.17
Nodes (7): candidates(), CAPS, initialize(), load(), RUNTIME, RuntimeCapabilities, unpack()

### Community 64 - "MatchError"
Cohesion: 0.13
Nodes (14): FRAME_BYTES, FRAME_WIDTH, MatchError, ChangedFrames, Fingerprint, InUse, InvalidMinimum, InvalidTimeline (+6 more)

### Community 65 - "AuditReport"
Cohesion: 0.16
Nodes (9): PipelineError, InvalidInput, InvalidQaScore, Io, Json, StageFailed, QaScore, u8 (+1 more)

### Community 66 - "Audio assembly tests"
Cohesion: 0.17
Nodes (13): ATTEMPTS, DEFAULT_CATALOG_URL, RETRY_DELAY, contains_keyword(), DEFAULT_DUB_STUDIOS, DubStudio, AniDub, AniLibria (+5 more)

### Community 67 - "matching/tests.rs"
Cohesion: 0.38
Nodes (13): gap(), match_fingerprints(), anchors_keep_static_scenes_on_one_diagonal_and_reject_short_matches(), assert_match(), bridges_a_three_second_black_span_and_leaves_longer_black_spans_as_gaps(), codes(), donor(), frames() (+5 more)

### Community 68 - "OnePace Sync (OnePaceApp)"
Cohesion: 0.08
Nodes (23): CLI и пакетная обработка (`onepace-cli`), GPU vs. CPU fallback, `libmpv-2.dll` не найден / не загружается, OnePace Sync (OnePaceApp), Базовые инструменты, Быстрый старт: примеры команд, Восстановление задач, Горячие клавиши редактора (+15 more)

### Community 69 - "batch-arc-dialog.tsx"
Cohesion: 0.09
Nodes (10): basename(), BatchArcDialog(), formatDuration(), DEFAULT_APP_SETTINGS, SettingsDialog(), buildPayload(), handleReset(), handleSubmit() (+2 more)

### Community 70 - "Job status & QA types"
Cohesion: 0.17
Nodes (15): DirectML, DirectML.dll, Execution providers, FP16 weight cache, FP32 inference, Isolated clip job, Kim Vocal 2, Kim Vocal 2 weights on HuggingFace (+7 more)

### Community 71 - "qa-auditor/src/lib.rs"
Cohesion: 0.18
Nodes (7): generate_cuts_contact_sheet(), BACKGROUND, canvas(), CUTS_CONTACT_SHEET_FILE, INK, MUTED, save()

### Community 72 - "timeline.rs"
Cohesion: 0.11
Nodes (26): append_gap_markers(), build_stamp(), CACHE_FILE, clean_ass_text(), contains_ass_drawing(), DONOR_BUCKET_MS, DonorAudio, extract_donor_audio() (+18 more)

### Community 73 - "Core type conversion errors"
Cohesion: 0.14
Nodes (14): Control, Audio, AuditionAudio, Chapter, ExitFullscreen, Fullscreen, Jump, Seek (+6 more)

### Community 74 - "Process tests & semantics"
Cohesion: 0.15
Nodes (12): compilerOptions, jsx, lib, module, moduleResolution, noEmit, noUnusedLocals, noUnusedParameters (+4 more)

### Community 75 - "refine_cuts_with_fixed_boundaries"
Cohesion: 0.24
Nodes (11): alternating_multitrack_overlap_routes_zero_one_zero_on_rapid_dialogue(), DonorEdge, load_donor_power(), load_side(), reads_embedded_ass_and_srt_and_publishes_refinement(), refine_cuts(), refine_cuts_with_fixed_boundaries(), refine_edl_file() (+3 more)

### Community 76 - "donor_tests.rs"
Cohesion: 0.14
Nodes (14): DonorQuality, BdRip, Other, WebDl, DonorTransport, Hls, Http, Torrent (+6 more)

### Community 77 - "storage/src/tests.rs"
Cohesion: 0.40
Nodes (8): checkpoint(), checkpoint_updates_atomically_and_rejects_stale_revisions(), episode(), episode_progress_survives_catalog_updates_and_jobs_follow_story_order(), migrations_enable_foreign_keys_and_create_catalog(), qa_replacement_and_checkpoint_share_one_transaction(), queued_job(), uploads_are_deduplicated_by_episode_chat_and_size()

### Community 78 - "VisualDebugError"
Cohesion: 0.22
Nodes (9): draw_error(), VisualDebugError, CanvasTooLarge, Draw, FrameGrab, Image, InvalidEdl, Io (+1 more)

### Community 79 - "AuditError"
Cohesion: 0.25
Nodes (7): AuditError, Edl, Io, Json, Timeout, Tool, media_error()

### Community 80 - "Pipeline queue controls"
Cohesion: 0.67
Nodes (9): audio-engine, core-types, fetcher, matcher, onepace-cli, onepace-desktop, pipeline, qa-auditor (+1 more)

### Community 81 - "Player surface viewport"
Cohesion: 0.32
Nodes (3): contact_sheet_shows_both_sources_on_each_side_of_a_cut(), generates_match_plot_from_mock_edl(), matched()

### Community 82 - "checkpoint.rs"
Cohesion: 0.11
Nodes (16): MANIFEST_CHECKPOINT_KEY, ManifestCheckpoint, snapshot(), FinalVerdict, AutoApprove, Failed, NeedsReview, JobStatus (+8 more)

### Community 83 - "JobLogLine"
Cohesion: 0.12
Nodes (15): follows_late_creation_partial_lines_rotation_and_truncation(), JobLogLine, LineEvent, LogLevel, Debug, Error, Info, Trace (+7 more)

### Community 84 - "transcription.rs"
Cohesion: 0.13
Nodes (21): parse_calibration(), read_optional_json(), last_phrase_caption(), BASE_MODEL, BASE_MODEL_BYTES, base_pace(), cached_model(), CHUNK_MS (+13 more)

### Community 85 - "queue.rs"
Cohesion: 0.33
Nodes (5): Batch, BatchRequest, EpisodeSelection, Arc, Episodes

### Community 86 - "storage/src/lib.rs"
Cohesion: 0.14
Nodes (7): QaFinding, CHRONOLOGICAL_ORDER, EPISODES_SELECT, JOBS_SELECT, MIGRATOR, StoredQaIssue, TgUpload

### Community 87 - "audio-engine/src/tests.rs"
Cohesion: 0.29
Nodes (10): preview_clip_nudge_and_trim_render_a_single_clean_stereo_signal(), interpolate(), calibrates_real_media_and_writes_ten_second_stereo_samples(), fft_measures_waveform_lag_and_russian_envelope_lag(), matched(), measured_waveform_lags_recover_end_to_end_drift(), noise(), selects_longest_high_confidence_windows_across_the_timeline() (+2 more)

### Community 88 - "Visual Studio Build Tools"
Cohesion: 0.33
Nodes (6): CMake, CMAKE_GENERATOR, Ninja, Audio engine build and local models README, Visual Studio Build Tools, Windows SDK

### Community 89 - "signal.rs"
Cohesion: 0.25
Nodes (13): CorrelationMethod, JapaneseWaveform, RussianEnvelope, envelope(), ENVELOPE_HOP, lag(), lag_with(), Peak (+5 more)

### Community 90 - "bootstrap-and-build.mjs"
Cohesion: 0.33
Nodes (3): args, result, script

### Community 91 - "InferenceDevice"
Cohesion: 0.19
Nodes (10): apply_runtime_settings(), InferenceDevice, Auto, Cpu, Cuda, DirectMl, pcm_cache_budget_bytes(), runtime_settings() (+2 more)

### Community 92 - "media/cache.rs"
Cohesion: 0.12
Nodes (6): Cache<K, V>, concurrent_requests_load_once_and_failed_entries_retry(), dynamic_budget_evicts_older_entries_over_memory_limit(), FileVersion, Tool, tool_path()

### Community 93 - "build-with-gpu.ps1"
Cohesion: 0.60
Nodes (3): Get-ArchiveSha256(), Install-Libmpv(), Install-RuntimeFile()

### Community 103 - "result"
Cohesion: 0.17
Nodes (8): Viewport, destroy(), position(), Surface, command(), FILE, generate(), seconds()

### Community 104 - "calibrate"
Cohesion: 0.27
Nodes (10): calibrate(), InsufficientSamples, InUse, fit(), issue(), median(), Model, preview() (+2 more)

### Community 105 - "measure"
Cohesion: 0.35
Nodes (8): build_windows(), candidate_windows(), centered_window(), Donor, measure(), Segment, Window, windows()

### Community 106 - "scripts"
Cohesion: 0.40
Nodes (5): scripts, build, dev, preview, tauri

### Community 108 - "path"
Cohesion: 0.24
Nodes (5): command(), DIR, MODE, preserves_bounded_stderr_on_success_and_failure(), timeout_and_cancel_stop_grandchildren()

### Community 109 - "Cursor"
Cohesion: 0.47
Nodes (4): Cursor, FILE, open_log(), Tail

### Community 110 - "pathbuf"
Cohesion: 0.28
Nodes (3): decode(), stem_times(), transcribe_and_preview_fishman_island_ep09()

### Community 111 - "JobCheckpoint"
Cohesion: 0.32
Nodes (4): JobCheckpoint, Database, IssueTimestampOutOfRange, write_checkpoint()

### Community 112 - "Update"
Cohesion: 0.38
Nodes (5): Update, Failed, Loaded, Shortcut, Shutdown

### Community 113 - "Side"
Cohesion: 0.50
Nodes (3): Side, After, Before

## Knowledge Gaps
- **231 isolated node(s):** `FinalMkv`, `QaReel`, `PreviewSlice`, `TogglePause`, `Seek` (+226 more)
  These have ≤1 connection - possible missing edges or undocumented components. (Counts symbols only; 786 node(s) total have ≤1 connection when file, concept and rationale nodes are included.)
- **12 thin communities (<3 nodes) omitted from report** — run `graphify query` to explore isolated nodes.

## Suggested Questions
_Questions this graph is uniquely positioned to answer:_

- **Why does `PipelineError` connect `Windows process control` to `Player fallback & final MKV`, `src-tauri/src/main.rs`, `Pipeline job queue API`, `checkpoint.rs`, `queue.rs`, `PipelineManager`?**
  _High betweenness centrality (0.047) - this node is a cross-community bridge._
- **What connects `FinalMkv`, `QaReel`, `PreviewSlice` to the rest of the system?**
  _231 weakly-connected nodes found - possible documentation gaps or missing edges._
- **Should `media_cache.rs` be split into smaller, more focused modules?**
  _Cohesion score 0.11616161616161616 - nodes in this community are weakly interconnected._
- **Why does `Repository` connect `Repository` to `Dashboard`, `Player control surface`, `Audio assembly tests`, `run_job.rs`, `media_cache.rs`, `run_job.rs`, `src-tauri/src/main.rs`, `PCM & media cache`, `storage/src/tests.rs`, `audit.rs`, `JobCheckpoint`, `src-tauri/src/batch_arc.rs`, `Desktop API & preview models`, `storage/src/lib.rs`, `QueuedJob`?**
  _High betweenness centrality (0.035) - this node is a cross-community bridge._
- **Should `QA contact sheet & drawing` be split into smaller, more focused modules?**
  _Cohesion score 0.09615384615384616 - nodes in this community are weakly interconnected._
- **Why does `Edl` connect `src-tauri/src/main.rs` to `Player control surface`, `QA contact sheet & drawing`, `audio-engine/src/lib.rs`, `run_job.rs`, `qa-auditor/src/lib.rs`, `timeline.rs`, `assembly.rs`, `measure`, `calibrate`, `refine_cuts_with_fixed_boundaries`, `core-types/src/lib.rs`, `Player controls & fullscreen`, `audit.rs`, `transcription.rs`, `qa-auditor/src/lib.rs`, `Job logs & debug events`, `healing.rs`, `CLI job source options`?**
  _High betweenness centrality (0.023) - this node is a cross-community bridge._
- **Should `audio-engine/src/lib.rs` be split into smaller, more focused modules?**
  _Cohesion score 0.14035087719298245 - nodes in this community are weakly interconnected._