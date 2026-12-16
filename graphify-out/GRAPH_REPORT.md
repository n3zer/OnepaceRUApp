# Graph Report - OnepaceApp  (2026-12-17)

## Corpus Check
- 121 files · ~126,948 words
- Verdict: corpus is large enough that graph structure adds value.
- Unclassified: 14 file(s) not represented in the graph (top: .dll 6, (none) 3, .toml 2)

## Summary
- 2587 nodes · 6516 edges · 109 communities (98 shown, 11 thin omitted)
- Extraction: 96% EXTRACTED · 4% INFERRED · 0% AMBIGUOUS · INFERRED: 262 edges (avg confidence: 0.77)
- Token cost: 0 input · 0 output

## Graph Freshness
- Built from commit: `353ef5de`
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
- mpv.rs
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
- LocalRunner
- path
- Job console UI
- build_status_snapshot
- refine_boundary_with_recovery_bounds
- audit
- qa-auditor/src/lib.rs
- fetcher/src/tests.rs
- job-console.tsx
- path
- StageOutcome
- JobStatus
- CLI run job actions
- render_pcm_for_spans
- windows_runtime.rs
- core-types/src/tests.rs
- Cache<K, V>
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
- EdlSegment
- donor_tests.rs
- PipelineError
- VisualDebugError
- AuditError
- Pipeline queue controls
- Player surface viewport
- checkpoint.rs
- JobLogLine
- transcription.rs
- Write
- RiskReason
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
- RunScope
- Control
- capabilities
- scripts
- path
- Cursor

## God Nodes (most connected - your core abstractions)
1. `Edl` - 61 edges
2. `CalibrationError` - 61 edges
3. `CalibrationOptions` - 59 edges
4. `PipelineError` - 58 edges
5. `EdlSegment` - 53 edges
6. `Dashboard` - 49 edges
7. `Repository` - 45 edges
8. `QueuedJob` - 44 edges
9. `BridgeResult` - 39 edges
10. `bridge()` - 39 edges

## Surprising Connections (you probably didn't know these)
- `Десктопный таймлайн-редактор (`apps/desktop`)` --references--> `TimelineAudio`  [INFERRED]
  README.md → apps/desktop/src/timeline-audio.ts
- `preview_edl_edit()` --calls--> `render_edl_preview_slice_details()`  [INFERRED]
  apps/desktop/src-tauri/src/main.rs → crates/audio-engine/src/assembly.rs
- `qa_artifact_image()` --calls--> `generate_cuts_contact_sheet()`  [INFERRED]
  apps/desktop/src-tauri/src/main.rs → crates/qa-auditor/src/contact_sheet.rs
- `qa_artifact_image()` --calls--> `generate_match_plot()`  [INFERRED]
  apps/desktop/src-tauri/src/main.rs → crates/qa-auditor/src/match_plot.rs
- `generate()` --calls--> `run_process_with_watchdog()`  [INFERRED]
  apps/desktop/src-tauri/src/qa_reel.rs → crates/pipeline/src/process.rs

## Import Cycles
- 1-file cycle: `crates/pipeline/src/queue.rs -> crates/pipeline/src/queue.rs`
- 2-file cycle: `crates/fetcher/src/lib.rs -> crates/fetcher/src/one_pace.rs -> crates/fetcher/src/lib.rs`
- 2-file cycle: `crates/matcher/src/lib.rs -> crates/matcher/src/probe.rs -> crates/matcher/src/lib.rs`
- 2-file cycle: `crates/matcher/src/matching.rs -> crates/matcher/src/matching/solver.rs -> crates/matcher/src/matching.rs`
- 2-file cycle: `crates/pipeline/src/checkpoint.rs -> crates/pipeline/src/lib.rs -> crates/pipeline/src/checkpoint.rs`
- 2-file cycle: `crates/audio-engine/src/media.rs -> crates/audio-engine/src/media/pcm.rs -> crates/audio-engine/src/media.rs`
- 2-file cycle: `crates/audio-engine/src/media.rs -> crates/audio-engine/src/media/cache.rs -> crates/audio-engine/src/media.rs`
- 2-file cycle: `crates/matcher/src/audio.rs -> crates/matcher/src/lib.rs -> crates/matcher/src/audio.rs`
- 2-file cycle: `crates/matcher/src/fingerprint.rs -> crates/matcher/src/fingerprint/cache.rs -> crates/matcher/src/fingerprint.rs`
- 2-file cycle: `crates/qa-auditor/src/lib.rs -> crates/qa-auditor/src/match_plot.rs -> crates/qa-auditor/src/lib.rs`
- 2-file cycle: `crates/qa-auditor/src/contact_sheet.rs -> crates/qa-auditor/src/lib.rs -> crates/qa-auditor/src/contact_sheet.rs`
- 3-file cycle: `crates/fetcher/src/lib.rs -> crates/fetcher/src/torrent.rs -> crates/fetcher/src/one_pace.rs -> crates/fetcher/src/lib.rs`
- 3-file cycle: `crates/audio-engine/src/media.rs -> crates/audio-engine/src/media/pcm.rs -> crates/audio-engine/src/media/cache.rs -> crates/audio-engine/src/media.rs`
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

## Communities (109 total, 11 thin omitted)

### Community 0 - "Dashboard"
Cohesion: 0.17
Nodes (36): preview_batch_arc(), get_job_logs(), history(), path(), watch_job_logs(), audit_timeline_cuts(), bridge(), BridgeResult (+28 more)

### Community 1 - "media_cache.rs"
Cohesion: 0.07
Nodes (43): CacheLease, CleanupOutcome, InUse, Missing, Removed, directory_exists(), donor_key(), ensure_directory() (+35 more)

### Community 2 - "QA contact sheet & drawing"
Cohesion: 0.10
Nodes (39): alternating_multitrack_overlap_routes_zero_one_zero_on_rapid_dialogue(), audio(), auto_l_cut_triggers_only_when_jp_speech_after_cut_is_quiet(), auto_rate_stretch_fits_speech_overhang_and_isolates_single_track(), AUTO_STRETCH_MIN, contiguous_donor_split_accepts_isolated_l_cut_at_unit_tempo(), DEFAULT_AUTO_STRETCH_MAX, DEFAULT_LCUT_MAX_MS (+31 more)

### Community 3 - "audio-engine/src/lib.rs"
Cohesion: 0.08
Nodes (41): AB_FILES, AB_MS, Accepted, apply_runtime_settings(), build_windows(), calibrate(), InsufficientSamples, InUse (+33 more)

### Community 4 - "Repository"
Cohesion: 0.07
Nodes (24): CHRONOLOGICAL_ORDER, Episode, EPISODES_SELECT, Job, JobCheckpoint, JOBS_SELECT, MIGRATOR, Repository (+16 more)

### Community 5 - "torrent.rs"
Cohesion: 0.07
Nodes (29): commit_part(), contains_ass(), DownloadError, ChecksumMismatch, InvalidDestination, Io, MissingVideo, NoReleases (+21 more)

### Community 6 - "run_job.rs"
Cohesion: 0.06
Nodes (10): FILE, audit_timeline(), audit_timeline_counts_overlapping_matches_once(), DEFAULT_CATALOG_URL, desktop_neighbor_donors(), WATCHDOG, DEFAULT_CATALOG_URL, EPISODE_ID (+2 more)

### Community 7 - "Vocal separation & signal models"
Cohesion: 0.09
Nodes (23): AudioKey, Cache, INTEGRATED, parse_integrated(), analysis_workers(), ASSEMBLY_RATE, clear_episode_caches(), convert() (+15 more)

### Community 8 - "assembly.rs"
Cohesion: 0.10
Nodes (30): apply_gain_and_limit(), assemble(), AssemblyOutput, audio_input(), donor_clip(), DonorTracks, extract_pcm(), ffmpeg() (+22 more)

### Community 9 - "Audio assembly & layering"
Cohesion: 0.07
Nodes (47): FallbackMedia, FallbackSubtitle, ffmpeg_command(), is_nonempty_file(), prepare(), prepare_remuxes_multi_audio_mkv_and_extracts_vtt(), probe_media(), ProbeChapter (+39 more)

### Community 10 - "mpv.rs"
Cohesion: 0.06
Nodes (35): Api, ClientMessage, EndFile, Event, explicit_library_reports_missing_dir_candidates_cleanly(), explicit_library_resolves_file_inside_directory_before_loading(), glob_prefix_dirs(), Handle (+27 more)

### Community 11 - "Audio engine timing & API"
Cohesion: 0.05
Nodes (6): FLAG_CODES, MultiresolutionWaveform, PreviewSource, RISKY_CODES, TimelineDockProps, TimelineProgress

### Community 12 - "PCM & media cache"
Cohesion: 0.13
Nodes (20): ATTEMPTS, compact_ranges(), DEFAULT_CATALOG_URL, EpisodeRange, EpisodeRegistry, invalid_ranges(), metadata_client(), parse_numbers() (+12 more)

### Community 13 - "core-types/src/lib.rs"
Cohesion: 0.11
Nodes (9): run_audit_with_self_healing(), run_audit_with_settings(), clamp_segment_tempo(), DEFAULT_DUCKING_DB, deserialize_tempo_factor(), Manifest, MAX_SEGMENT_TEMPO, MIN_SEGMENT_TEMPO (+1 more)

### Community 14 - "Donor catalog download"
Cohesion: 0.07
Nodes (37): OnePace Sync Player HTML page, /src/player.tsx module entry, Browser Preview, donor_ru_stream, edl.json, LIBCLANG_PATH, ONEPACE_LIBMPV_PATH, ONEPACE_SYNC_HOME (+29 more)

### Community 15 - "audit.rs"
Cohesion: 0.14
Nodes (11): IngestAudioMeta, IngestQaMeta, MAX_DELTA_MS, MAX_JUMP_LU, MAX_TRUE_PEAK_DBTP, QA_REEL_FILE, REPORT_FILE, SEVERE_SUBTITLE_CUT_RMS (+3 more)

### Community 16 - "README docs & concepts"
Cohesion: 0.07
Nodes (4): check(), owned(), ProcessTree, resume_primary_thread()

### Community 17 - "Windows process control"
Cohesion: 0.08
Nodes (19): PipelineError, AudioNotReady, CpuLimit, Database, DeleteActiveJob, EmptyBatch, InvalidControl, Io (+11 more)

### Community 18 - "audit/media.rs"
Cohesion: 0.19
Nodes (18): QaIssue, AuditOptions, issue(), build_reel(), checked(), failure(), ffmpeg(), ffprobe() (+10 more)

### Community 19 - "Desktop player UI & dependencies"
Cohesion: 0.12
Nodes (19): DonorCatalog, DonorDownloader, DonorDownloadOptions, DonorError, CatalogHttp, CatalogJson, EmptyRemux, Fallback (+11 more)

### Community 20 - "Desktop API & preview models"
Cohesion: 0.11
Nodes (39): EpisodeCatalogEntry, post_approve_housekeeping(), resolve_path_from(), sanitize_filename_part(), BatchArcPreview, clean_stem_for_parsing(), collect_video_files(), detect_studio_in_text() (+31 more)

### Community 21 - "fingerprint.rs"
Cohesion: 0.09
Nodes (16): dhash(), FILTER, InvalidTimestamp, FRAME_BYTES, FRAME_HEIGHT, FRAME_WIDTH, luminance_variance(), MIN_ENTROPY (+8 more)

### Community 22 - "vocal_separation.rs"
Cohesion: 0.10
Nodes (11): active_inference_provider(), active_provider_store(), BINS, FFT, HOP, OVERLAP, publish(), Sessions (+3 more)

### Community 23 - "audio.rs"
Cohesion: 0.07
Nodes (59): analyze(), audio_output(), audio_stream(), AudioSelection, classify(), correlate(), correlated_japanese(), DonorAudioTrack (+51 more)

### Community 24 - "Desktop dialogs & catalog UI"
Cohesion: 0.12
Nodes (25): extract_cached(), HEADER_BYTES, load_fingerprints(), MAGIC, read(), read_exact(), RECORD_BYTES, save() (+17 more)

### Community 25 - "Job logs & debug events"
Cohesion: 0.10
Nodes (29): absolute(), capture(), CapturedFrame, ContactSheetOptions, FRAME_H, FRAME_W, grab_error(), GUTTER (+21 more)

### Community 26 - "run_job.rs"
Cohesion: 0.07
Nodes (24): init_logging(), Action, Cancel, Enqueue, Pause, Reprioritize, Resume, Status (+16 more)

### Community 27 - "Desktop build dependencies"
Cohesion: 0.10
Nodes (17): catalogArcs(), CatalogDialog(), CatalogSync, DeleteJobDialog(), Dialog(), QaDialog(), QueueDialog(), SyncCatalogButton() (+9 more)

### Community 28 - "healing.rs"
Cohesion: 0.13
Nodes (28): cached_power(), CONTEXT_AFTER_MS, CONTEXT_BEFORE_MS, gap_fallback_handles_micro_gaps_and_sizes_min_split_before_phrase_split(), gap_fallback_overhang(), heal_incoming_cut(), heal_outgoing_cut(), heal_risky_cuts() (+20 more)

### Community 29 - "TimelineDock"
Cohesion: 0.08
Nodes (25): audioSignature(), ClipWaveform, cutPairs(), drawPeaks(), dstDurationPx(), formatClock(), indexIntervals(), lowerBound() (+17 more)

### Community 30 - "CLI job source options"
Cohesion: 0.15
Nodes (30): FrameFingerprint, bridge_diagonal_gaps(), DHASH_DISTANCE, diagonal_bridge(), donor_window(), DonorFrames, EDL_FILE, match_fingerprints() (+22 more)

### Community 31 - "job_logs.rs"
Cohesion: 0.09
Nodes (9): DEFAULT_LINES, Fields, HISTORY_BYTES, JobLayer, LINE_BYTES, LogWatchers, MAX_LINES, POLL_BYTES (+1 more)

### Community 32 - "Player control surface"
Cohesion: 0.10
Nodes (29): audio_options(), audit(), AuditArgs, build_audio(), BuildAudioArgs, calibrate(), CalibrateArgs, Cli (+21 more)

### Community 33 - "Player fallback & final MKV"
Cohesion: 0.19
Nodes (12): drain(), ProcessError, Cancelled, Exit, Io, Timeout, ProcessOutput, render() (+4 more)

### Community 34 - "Media"
Cohesion: 0.10
Nodes (30): AssemblyOptions, archival(), dump_attachments(), mobile_input(), mobile_output(), telegram(), video_needs_timestamp_repair(), render_edl_preview_slice() (+22 more)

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
Nodes (22): Clip, FRAMES_PER_MS, OwnedClip, PieceTask, ATTACK_MS, cached_range(), cached_tile(), CONTEXT_MS (+14 more)

### Community 39 - "Player"
Cohesion: 0.14
Nodes (4): TimelineAudio, buffer, init(), TestAudioContext

### Community 40 - "src-tauri/src/main.rs"
Cohesion: 0.07
Nodes (55): apply_cut_nudge(), apply_edl_adjustments(), apply_edl_and_rebuild(), base64_encodes_unpadded_and_padded_chunks(), build_cut_views(), build_markers(), build_qa_view(), build_timeline_spans() (+47 more)

### Community 41 - "CalibrationError"
Cohesion: 0.21
Nodes (18): tool_path(), clock_seconds(), decode(), decode_speech_band(), decode_with_filter(), Disposition, encode_ab(), Format (+10 more)

### Community 42 - "pipeline/src/tests.rs"
Cohesion: 0.34
Nodes (12): a_reopened_worker_retries_an_interrupted_stage(), active_pause_checkpoints_and_active_cancel_interrupts_the_stage(), batches_are_atomic_and_arc_is_in_episode_order(), controls_and_wait_user_track_persist_across_manager_reopen(), deleting_a_job_is_scoped_to_its_queue_entry_and_rejects_active_work(), failed_stage_can_resume_from_the_last_committed_stage(), fixture(), manifest_checkpoint() (+4 more)

### Community 43 - "assembly/tests.rs"
Cohesion: 0.44
Nodes (7): assembles_mixed_donors_and_japanese_gap_preserving_mkv_and_capping_mp4(), donor(), layered_preview_and_full_pcm_keep_both_voices_and_duck_the_bed(), matched(), probe_json(), tempo_stretched_segment_and_preview_slice_render_cleanly(), tone()

### Community 44 - "Pipeline queue & worker locks"
Cohesion: 0.10
Nodes (16): CLUSTER_GAP_FRAMES, Hit, MAX_BUCKET, MAX_HITS, MultiIndex, MultiIndex<'a>, Position, Row (+8 more)

### Community 45 - "Pipeline job queue API"
Cohesion: 0.16
Nodes (8): checkpoint(), get(), Queue, QueuedJob, replace_issues(), Row, save_manifest_snapshot(), SELECT

### Community 46 - "mod.rs"
Cohesion: 0.08
Nodes (31): AudioMode, Japanese, Russian, StereoAb, AudioTracks, browse_dll_file(), browse_libmpv_path(), get_player_backend_status() (+23 more)

### Community 47 - "Player controls & fullscreen"
Cohesion: 0.20
Nodes (15): AUTO_ISOLATE_TEMPO, assign_overlap_isolation(), gain(), in_fade(), l_cut_tail_extends_voice_onto_ducked_japanese_bed_with_fade_out(), Layer, merged_overlaps(), mix_layers() (+7 more)

### Community 48 - "LocalRunner"
Cohesion: 0.11
Nodes (14): JobLeases, JobSourcesFile, ByEpisode, Direct, LocalRunner, nonempty_regular_file(), persist_manifest(), read_json() (+6 more)

### Community 49 - "path"
Cohesion: 0.09
Nodes (16): PreviewBatchArcRequest, StartBatchArcPair, StartBatchArcRequest, TrackedBatch, TrackedEpisode, decode(), stem_times(), transcribe_and_preview_fishman_island_ep09() (+8 more)

### Community 50 - "Job console UI"
Cohesion: 0.09
Nodes (21): app, security, windows, enable, scope, build, beforeBuildCommand, beforeDevCommand (+13 more)

### Community 51 - "build_status_snapshot"
Cohesion: 0.35
Nodes (7): BatchArcRunStatus, BatchArcState, build_status_snapshot(), cancel_batch_arc(), emit_if_tracked(), get_batch_arc_status(), start_batch_arc()

### Community 52 - "refine_boundary_with_recovery_bounds"
Cohesion: 0.26
Nodes (12): apply_cross_track_overlap(), apply_speech_recovery(), apply_speech_recovery_with_limits(), AudioSide, AudioWindow, DonorEdge<'a>, measure_speech_onset_lead(), measure_speech_overhang() (+4 more)

### Community 53 - "audit"
Cohesion: 0.22
Nodes (8): audit(), is_single_track_voice_over(), audits_real_mkv_builds_reel_and_replaces_sqlite_findings_on_retry(), matched(), merges_adjacent_gap_events_and_counts_uncovered_edl_time(), overlapping_multitrack_matches_count_full_coverage_without_false_gaps(), separates_minor_subtitle_overlaps_and_tolerates_voiceover_jumps(), Timeline

### Community 54 - "qa-auditor/src/lib.rs"
Cohesion: 0.18
Nodes (12): MATCH_PLOT_FILE, validate(), GAP_SHADE, generate_match_plot(), LEGEND_COLS, legend_position(), LEGEND_ROW, LOW_CONFIDENCE (+4 more)

### Community 55 - "fetcher/src/tests.rs"
Cohesion: 0.23
Nodes (7): catalog(), EPISODE_ID, falls_back_to_persisted_cache_on_404_and_when_offline(), fetch_caches_disjoint_ranges_and_refresh_retries_temporary_errors(), range(), serve(), sync_catalog_populates_all_arcs_and_falls_back_to_overrides_when_offline()

### Community 56 - "job-console.tsx"
Cohesion: 0.18
Nodes (14): displayTime(), Filter, filters, formatLine(), JobConsole(), copy(), download(), exportText() (+6 more)

### Community 57 - "path"
Cohesion: 0.14
Nodes (13): JobLog, active_tools(), groups_ffmpeg_progress_even_when_split_across_reads(), MediaTools, proxy_name(), run_if_proxy(), set_parent_death_signal(), StderrRelay (+5 more)

### Community 58 - "StageOutcome"
Cohesion: 0.12
Nodes (11): DownloadStageHarness, StageError, StageOutcome, Advance, Finish, WaitUserTrack, StageProgress, StageRunner (+3 more)

### Community 59 - "JobStatus"
Cohesion: 0.22
Nodes (10): JobStatus, AutoApprove, Failed, NeedsReview, Pending, Running, WaitUserTrack, disposition() (+2 more)

### Community 60 - "CLI run job actions"
Cohesion: 0.14
Nodes (10): Settings, Stage, .ALL, Audit, BuildAudio, Calibrate, Download, Ingest (+2 more)

### Community 61 - "render_pcm_for_spans"
Cohesion: 0.42
Nodes (7): half_fade(), render_pcm(), render_pcm_for_spans(), slice_rms_f32(), slice_spans(), Span, spans()

### Community 62 - "windows_runtime.rs"
Cohesion: 0.16
Nodes (8): concurrent_requests_load_once_and_failed_entries_retry(), candidates(), CAPS, initialize(), load(), RUNTIME, RuntimeCapabilities, unpack()

### Community 65 - "AuditReport"
Cohesion: 0.21
Nodes (9): FinalQaReport, QaScore, QaVerdict, Fail, Pass, Warn, StageQa, u8 (+1 more)

### Community 66 - "Audio assembly tests"
Cohesion: 0.23
Nodes (11): ani_media_and_shachiburi_share_catalog_and_torznab_aliases(), contains_keyword(), DEFAULT_DUB_STUDIOS, DubStudio, AniDub, AniLibria, AniMedia, Shachiburi (+3 more)

### Community 67 - "matching/tests.rs"
Cohesion: 0.39
Nodes (12): gap(), anchors_keep_static_scenes_on_one_diagonal_and_reject_short_matches(), assert_match(), bridges_a_three_second_black_span_and_leaves_longer_black_spans_as_gaps(), codes(), donor(), frames(), phash_is_brightness_tolerant_and_recovery_stays_inside_long_gaps() (+4 more)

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
Nodes (9): generate_cuts_contact_sheet(), BACKGROUND, canvas(), clock(), CUTS_CONTACT_SHEET_FILE, INK, MUTED, save() (+1 more)

### Community 72 - "timeline.rs"
Cohesion: 0.12
Nodes (29): EditableEdl, TimelineMarker, append_gap_markers(), build_stamp(), CACHE_FILE, clean_ass_text(), contains_ass_drawing(), DONOR_BUCKET_MS (+21 more)

### Community 73 - "Core type conversion errors"
Cohesion: 0.10
Nodes (18): Control, Audio, AuditionAudio, Chapter, ExitFullscreen, Fullscreen, Jump, Seek (+10 more)

### Community 74 - "Process tests & semantics"
Cohesion: 0.15
Nodes (12): compilerOptions, jsx, lib, module, moduleResolution, noEmit, noUnusedLocals, noUnusedParameters (+4 more)

### Community 75 - "EdlSegment"
Cohesion: 0.33
Nodes (6): Voice, voices(), EdlSegment, EdlSegmentKind, Gap, Match

### Community 76 - "donor_tests.rs"
Cohesion: 0.12
Nodes (13): DonorQuality, BdRip, Other, WebDl, DonorTransport, Hls, Http, Torrent (+5 more)

### Community 77 - "PipelineError"
Cohesion: 0.29
Nodes (6): PipelineError, InvalidInput, InvalidQaScore, Io, Json, StageFailed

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
Cohesion: 0.08
Nodes (22): BatchArcEpisodeProgress, MANIFEST_CHECKPOINT_KEY, ManifestCheckpoint, snapshot(), BatchRequest, EpisodeSelection, Arc, Episodes (+14 more)

### Community 83 - "JobLogLine"
Cohesion: 0.13
Nodes (12): follows_late_creation_partial_lines_rotation_and_truncation(), LogLevel, Debug, Error, Info, Trace, Warn, LogSource (+4 more)

### Community 84 - "transcription.rs"
Cohesion: 0.11
Nodes (21): last_phrase_caption(), pick_phrase_split(), OFFSET_QA_FILE, BASE_MODEL, BASE_MODEL_BYTES, base_pace(), cached_model(), CHUNK_MS (+13 more)

### Community 85 - "Write"
Cohesion: 0.40
Nodes (4): bytes_to_f32(), join_piece(), join_piece_samples(), crossfade_overlaps_both_handles_without_losing_timeline_frames()

### Community 86 - "RiskReason"
Cohesion: 0.33
Nodes (6): CutIssue, CutIssueCode, RiskyCut, RiskReason, SpeechEnergyAtCut, SubtitleCollision

### Community 87 - "audio-engine/src/tests.rs"
Cohesion: 0.39
Nodes (8): preview_clip_nudge_and_trim_render_a_single_clean_stereo_signal(), calibrates_real_media_and_writes_ten_second_stereo_samples(), fft_measures_waveform_lag_and_russian_envelope_lag(), matched(), measured_waveform_lags_recover_end_to_end_drift(), noise(), selects_longest_high_confidence_windows_across_the_timeline(), wav()

### Community 88 - "Visual Studio Build Tools"
Cohesion: 0.33
Nodes (6): CMake, CMAKE_GENERATOR, Ninja, Audio engine build and local models README, Visual Studio Build Tools, Windows SDK

### Community 89 - "signal.rs"
Cohesion: 0.28
Nodes (13): CorrelationMethod, JapaneseWaveform, RussianEnvelope, envelope(), ENVELOPE_HOP, lag(), lag_with(), Peak (+5 more)

### Community 90 - "bootstrap-and-build.mjs"
Cohesion: 0.33
Nodes (3): args, result, script

### Community 91 - "InferenceDevice"
Cohesion: 0.19
Nodes (10): InferenceDevice, Auto, Cpu, Cuda, DirectMl, infer(), open_session(), record_active_provider() (+2 more)

### Community 92 - "media/cache.rs"
Cohesion: 0.18
Nodes (3): CacheEntry, FileVersion, Tool

### Community 93 - "build-with-gpu.ps1"
Cohesion: 0.60
Nodes (3): Get-ArchiveSha256(), Install-Libmpv(), Install-RuntimeFile()

### Community 103 - "RunScope"
Cohesion: 0.40
Nodes (4): RunScope, All, Batch, Job

### Community 104 - "Control"
Cohesion: 0.40
Nodes (5): Control, Cancel, Pause, Prioritize, Resume

### Community 105 - "capabilities"
Cohesion: 0.67
Nodes (4): has_cuda_runtime(), has_directml_runtime(), probe_inference_provider(), capabilities()

### Community 106 - "scripts"
Cohesion: 0.40
Nodes (5): scripts, build, dev, preview, tauri

### Community 108 - "path"
Cohesion: 0.28
Nodes (5): command(), DIR, MODE, preserves_bounded_stderr_on_success_and_failure(), timeout_and_cancel_stop_grandchildren()

### Community 109 - "Cursor"
Cohesion: 0.27
Nodes (9): Cursor, decode(), decodes_existing_tracing_logs(), FILE, JobLogLine, LineEvent, open_log(), Snapshot (+1 more)

## Knowledge Gaps
- **231 isolated node(s):** `Arc`, `Pause`, `Resume`, `Cancel`, `Prioritize` (+226 more)
  These have ≤1 connection - possible missing edges or undocumented components. (Counts symbols only; 784 node(s) total have ≤1 connection when file, concept and rationale nodes are included.)
- **11 thin communities (<3 nodes) omitted from report** — run `graphify query` to explore isolated nodes.

## Suggested Questions
_Questions this graph is uniquely positioned to answer:_

- **Why does `PipelineError` connect `Windows process control` to `src-tauri/src/main.rs`, `checkpoint.rs`, `Pipeline job queue API`, `RunScope`?**
  _High betweenness centrality (0.035) - this node is a cross-community bridge._
- **What connects `Arc`, `Pause`, `Resume` to the rest of the system?**
  _231 weakly-connected nodes found - possible documentation gaps or missing edges._
- **Should `media_cache.rs` be split into smaller, more focused modules?**
  _Cohesion score 0.06905370843989769 - nodes in this community are weakly interconnected._
- **Why does `Edl` connect `healing.rs` to `QA contact sheet & drawing`, `audio-engine/src/lib.rs`, `run_job.rs`, `assembly.rs`, `core-types/src/lib.rs`, `audit.rs`, `Job logs & debug events`, `CLI job source options`, `Player control surface`, `Media`, `src-tauri/src/main.rs`, `Player controls & fullscreen`, `audit`, `qa-auditor/src/lib.rs`, `path`, `render_pcm_for_spans`, `qa-auditor/src/lib.rs`, `timeline.rs`, `EdlSegment`, `transcription.rs`?**
  _High betweenness centrality (0.029) - this node is a cross-community bridge._
- **Should `QA contact sheet & drawing` be split into smaller, more focused modules?**
  _Cohesion score 0.0975609756097561 - nodes in this community are weakly interconnected._
- **Why does `Repository` connect `Repository` to `Dashboard`, `media_cache.rs`, `run_job.rs`, `src-tauri/src/main.rs`, `PCM & media cache`, `audit.rs`, `LocalRunner`, `path`, `Desktop API & preview models`, `run_job.rs`?**
  _High betweenness centrality (0.020) - this node is a cross-community bridge._
- **Should `audio-engine/src/lib.rs` be split into smaller, more focused modules?**
  _Cohesion score 0.08345428156748912 - nodes in this community are weakly interconnected._