# Graph Report - OnepaceApp  (2026-12-16)

## Corpus Check
- 120 files · ~124,327 words
- Verdict: corpus is large enough that graph structure adds value.
- Unclassified: 13 file(s) not represented in the graph (top: .dll 6, .toml 2, (none) 2)

## Summary
- 2555 nodes · 6522 edges · 100 communities (88 shown, 12 thin omitted)
- Extraction: 96% EXTRACTED · 4% INFERRED · 0% AMBIGUOUS · INFERRED: 274 edges (avg confidence: 0.77)
- Token cost: 0 input · 0 output

## Graph Freshness
- Built from commit: `d4759d75`
- Run `git rev-parse HEAD` and compare to check if the graph is stale.
- Run `graphify update .` after code changes (no API cost).

## Community Hubs (Navigation)
- Dashboard
- media_cache.rs
- QA contact sheet & drawing
- Matcher audio & probe analysis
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
- ffmpeg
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
- Manifest
- storage/src/lib.rs
- CLI run job actions
- model.rs
- media/cache.rs
- core-types/src/tests.rs
- MatchError
- AuditReport
- Audio assembly tests
- matching/tests.rs
- audit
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
- transcription.rs
- pipeline/src/lib.rs
- JobCheckpoint
- Visual Studio Build Tools
- Control
- bootstrap-and-build.mjs
- build-with-gpu.ps1
- storage/build.rs
- tg-bridge/src/lib.rs
- Onepace Desktop App Icon
- tg-bridge
- ready
- run_audit_with_settings
- scripts

## God Nodes (most connected - your core abstractions)
1. `Edl` - 61 edges
2. `CalibrationError` - 61 edges
3. `CalibrationOptions` - 59 edges
4. `PipelineError` - 58 edges
5. `EdlSegment` - 53 edges
6. `Dashboard` - 48 edges
7. `Repository` - 45 edges
8. `QueuedJob` - 44 edges
9. `BridgeResult` - 38 edges
10. `bridge()` - 38 edges

## Surprising Connections (you probably didn't know these)
- `preview_clip_nudge_and_trim_render_a_single_clean_stereo_signal()` --calls--> `render_edl_preview_slice_details()`  [INFERRED]
  apps/desktop/src-tauri/src/timeline.rs → crates/audio-engine/src/assembly.rs
- `get_preview_timeline()` --calls--> `latest_preview_slice()`  [INFERRED]
  apps/desktop/src-tauri/src/main.rs → crates/audio-engine/src/assembly.rs
- `open_job_media()` --calls--> `latest_preview_slice()`  [INFERRED]
  apps/desktop/src-tauri/src/main.rs → crates/audio-engine/src/assembly.rs
- `preview_edl_edit()` --calls--> `render_edl_preview_slice_details()`  [INFERRED]
  apps/desktop/src-tauri/src/main.rs → crates/audio-engine/src/assembly.rs
- `qa_artifact_image()` --calls--> `generate_cuts_contact_sheet()`  [INFERRED]
  apps/desktop/src-tauri/src/main.rs → crates/qa-auditor/src/contact_sheet.rs

## Import Cycles
- 1-file cycle: `crates/pipeline/src/queue.rs -> crates/pipeline/src/queue.rs`
- 2-file cycle: `crates/fetcher/src/lib.rs -> crates/fetcher/src/one_pace.rs -> crates/fetcher/src/lib.rs`
- 2-file cycle: `crates/matcher/src/matching.rs -> crates/matcher/src/matching/solver.rs -> crates/matcher/src/matching.rs`
- 2-file cycle: `crates/qa-auditor/src/contact_sheet.rs -> crates/qa-auditor/src/lib.rs -> crates/qa-auditor/src/contact_sheet.rs`
- 2-file cycle: `crates/qa-auditor/src/lib.rs -> crates/qa-auditor/src/match_plot.rs -> crates/qa-auditor/src/lib.rs`
- 2-file cycle: `crates/matcher/src/lib.rs -> crates/matcher/src/probe.rs -> crates/matcher/src/lib.rs`
- 2-file cycle: `crates/pipeline/src/checkpoint.rs -> crates/pipeline/src/lib.rs -> crates/pipeline/src/checkpoint.rs`
- 2-file cycle: `crates/matcher/src/audio.rs -> crates/matcher/src/lib.rs -> crates/matcher/src/audio.rs`
- 2-file cycle: `crates/matcher/src/fingerprint.rs -> crates/matcher/src/fingerprint/cache.rs -> crates/matcher/src/fingerprint.rs`
- 2-file cycle: `crates/audio-engine/src/media.rs -> crates/audio-engine/src/media/pcm.rs -> crates/audio-engine/src/media.rs`
- 2-file cycle: `crates/audio-engine/src/media.rs -> crates/audio-engine/src/media/cache.rs -> crates/audio-engine/src/media.rs`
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

## Communities (100 total, 12 thin omitted)

### Community 0 - "Dashboard"
Cohesion: 0.16
Nodes (36): preview_batch_arc(), PreviewBatchArcRequest, get_job_logs(), history(), path(), watch_job_logs(), audit_timeline_cuts(), bridge() (+28 more)

### Community 1 - "media_cache.rs"
Cohesion: 0.07
Nodes (45): JobLeases, RECEIPT, CacheLease, CleanupOutcome, InUse, Missing, Removed, directory_exists() (+37 more)

### Community 2 - "QA contact sheet & drawing"
Cohesion: 0.09
Nodes (40): audio(), auto_l_cut_triggers_only_when_jp_speech_after_cut_is_quiet(), auto_rate_stretch_fits_speech_overhang_and_isolates_single_track(), AUTO_STRETCH_MIN, contiguous_donor_split_accepts_isolated_l_cut_at_unit_tempo(), CutAssessment, CutIssue, CutIssueCode (+32 more)

### Community 3 - "Matcher audio & probe analysis"
Cohesion: 0.05
Nodes (65): preview_clip_nudge_and_trim_render_a_single_clean_stereo_signal(), AB_FILES, AB_MS, Accepted, apply_runtime_settings(), build_windows(), calibrate(), InsufficientSamples (+57 more)

### Community 4 - "Repository"
Cohesion: 0.15
Nodes (6): Episode, Job, Repository, StorageError, CheckpointConflict, Migration

### Community 5 - "torrent.rs"
Cohesion: 0.07
Nodes (29): commit_part(), contains_ass(), DownloadError, ChecksumMismatch, InvalidDestination, Io, MissingVideo, NoReleases (+21 more)

### Community 6 - "run_job.rs"
Cohesion: 0.06
Nodes (16): audit_timeline(), audit_timeline_counts_overlapping_matches_once(), DEFAULT_CATALOG_URL, desktop_neighbor_donors(), JobSourcesFile, ByEpisode, Direct, nonempty_regular_file() (+8 more)

### Community 7 - "Vocal separation & signal models"
Cohesion: 0.10
Nodes (21): AudioKey, Cache, INTEGRATED, parse_integrated(), analysis_workers(), ASSEMBLY_RATE, convert(), decoded_pcm() (+13 more)

### Community 8 - "assembly.rs"
Cohesion: 0.08
Nodes (44): apply_gain_and_limit(), assemble(), AssemblyOutput, audio_input(), bytes_to_f32(), donor_clip(), DonorTracks, extract_pcm() (+36 more)

### Community 9 - "Audio assembly & layering"
Cohesion: 0.11
Nodes (31): active_settings(), check_tool_binary(), DEFAULT_SETTINGS_FILE, detect_runtime_paths(), get_app_settings(), GLOBAL_PATHS, global_store(), InferenceProbeStatus (+23 more)

### Community 10 - "Safe audio cut assessment"
Cohesion: 0.10
Nodes (21): Api, ClientMessage, EndFile, Event, explicit_library_reports_missing_dir_candidates_cleanly(), explicit_library_resolves_file_inside_directory_before_loading(), glob_prefix_dirs(), Handle (+13 more)

### Community 11 - "Audio engine timing & API"
Cohesion: 0.05
Nodes (6): FLAG_CODES, MultiresolutionWaveform, PreviewSource, RISKY_CODES, TimelineDockProps, TimelineProgress

### Community 12 - "PCM & media cache"
Cohesion: 0.12
Nodes (20): ATTEMPTS, compact_ranges(), DEFAULT_CATALOG_URL, EpisodeRange, EpisodeRegistry, invalid_ranges(), metadata_client(), parse_numbers() (+12 more)

### Community 13 - "core-types/src/lib.rs"
Cohesion: 0.10
Nodes (12): clamp_segment_tempo(), DEFAULT_DUCKING_DB, deserialize_tempo_factor(), FinalQaReport, MAX_SEGMENT_TEMPO, MIN_SEGMENT_TEMPO, QaVerdict, Fail (+4 more)

### Community 14 - "Donor catalog download"
Cohesion: 0.07
Nodes (37): OnePace Sync Player HTML page, /src/player.tsx module entry, Browser Preview, donor_ru_stream, edl.json, LIBCLANG_PATH, ONEPACE_LIBMPV_PATH, ONEPACE_SYNC_HOME (+29 more)

### Community 15 - "audit.rs"
Cohesion: 0.10
Nodes (22): JobStatus, AutoApprove, Failed, NeedsReview, Pending, Running, WaitUserTrack, disposition() (+14 more)

### Community 16 - "README docs & concepts"
Cohesion: 0.07
Nodes (4): check(), owned(), ProcessTree, resume_primary_thread()

### Community 17 - "Windows process control"
Cohesion: 0.07
Nodes (21): PipelineError, AudioNotReady, CpuLimit, Database, DeleteActiveJob, EmptyBatch, InvalidControl, Io (+13 more)

### Community 18 - "audit/media.rs"
Cohesion: 0.19
Nodes (18): QaIssue, AuditOptions, issue(), build_reel(), checked(), failure(), ffmpeg(), ffprobe() (+10 more)

### Community 19 - "Desktop player UI & dependencies"
Cohesion: 0.12
Nodes (19): DonorCatalog, DonorDownloader, DonorDownloadOptions, DonorError, CatalogHttp, CatalogJson, EmptyRemux, Fallback (+11 more)

### Community 20 - "Desktop API & preview models"
Cohesion: 0.13
Nodes (36): EpisodeCatalogEntry, BatchArcPreview, clean_stem_for_parsing(), collect_video_files(), detect_studio_in_text(), extract_bracket_original_episodes(), fake_catalog(), find_catalog_arc() (+28 more)

### Community 21 - "fingerprint.rs"
Cohesion: 0.10
Nodes (15): dhash(), FILTER, InvalidTimestamp, FRAME_BYTES, FRAME_HEIGHT, FRAME_WIDTH, luminance_variance(), MIN_ENTROPY (+7 more)

### Community 22 - "vocal_separation.rs"
Cohesion: 0.05
Nodes (31): Cache<K, V>, concurrent_requests_load_once_and_failed_entries_retry(), dynamic_budget_evicts_older_entries_over_memory_limit(), active_inference_provider(), active_provider_store(), BINS, FFT, has_cuda_runtime() (+23 more)

### Community 23 - "audio.rs"
Cohesion: 0.07
Nodes (57): analyze(), audio_output(), audio_stream(), AudioSelection, classify(), correlate(), correlated_japanese(), DonorAudioTrack (+49 more)

### Community 24 - "Desktop dialogs & catalog UI"
Cohesion: 0.13
Nodes (26): extract_cached(), HEADER_BYTES, load_fingerprints(), MAGIC, read(), read_exact(), RECORD_BYTES, save() (+18 more)

### Community 25 - "Job logs & debug events"
Cohesion: 0.10
Nodes (29): absolute(), capture(), CapturedFrame, ContactSheetOptions, FRAME_H, FRAME_W, grab_error(), GUTTER (+21 more)

### Community 26 - "run_job.rs"
Cohesion: 0.09
Nodes (22): read_optional_json(), Action, Cancel, Enqueue, Pause, Reprioritize, Resume, Status (+14 more)

### Community 27 - "Desktop build dependencies"
Cohesion: 0.10
Nodes (17): catalogArcs(), CatalogDialog(), CatalogSync, DeleteJobDialog(), Dialog(), QaDialog(), QueueDialog(), SyncCatalogButton() (+9 more)

### Community 28 - "healing.rs"
Cohesion: 0.12
Nodes (31): EditableEdl, cached_power(), CONTEXT_AFTER_MS, CONTEXT_BEFORE_MS, gap_fallback_handles_micro_gaps_and_sizes_min_split_before_phrase_split(), gap_fallback_overhang(), heal_incoming_cut(), heal_outgoing_cut() (+23 more)

### Community 29 - "TimelineDock"
Cohesion: 0.08
Nodes (25): audioSignature(), ClipWaveform, cutPairs(), drawPeaks(), dstDurationPx(), formatClock(), indexIntervals(), lowerBound() (+17 more)

### Community 30 - "CLI job source options"
Cohesion: 0.20
Nodes (21): write_artifact(), bridge_diagonal_gaps(), DHASH_DISTANCE, diagonal_bridge(), donor_window(), DonorFrames, EDL_FILE, match_media() (+13 more)

### Community 31 - "job_logs.rs"
Cohesion: 0.06
Nodes (30): Cursor, decode(), decodes_existing_tracing_logs(), DEFAULT_LINES, Fields, FILE, follows_late_creation_partial_lines_rotation_and_truncation(), HISTORY_BYTES (+22 more)

### Community 32 - "Player control surface"
Cohesion: 0.11
Nodes (22): audit(), AuditArgs, BuildAudioArgs, CalibrateArgs, Cli, Command, Audit, BatchArc (+14 more)

### Community 33 - "Player fallback & final MKV"
Cohesion: 0.13
Nodes (17): drain(), ProcessError, Cancelled, Exit, Io, Timeout, ProcessOutput, render() (+9 more)

### Community 34 - "Media"
Cohesion: 0.19
Nodes (9): DonorStreams, AudioTrack, Language, Japanese, Other, Russian, Unknown, Media (+1 more)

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
Cohesion: 0.11
Nodes (21): Clip, FRAMES_PER_MS, OwnedClip, PieceTask, ATTACK_MS, cached_range(), cached_tile(), CONTEXT_MS (+13 more)

### Community 39 - "Player"
Cohesion: 0.14
Nodes (4): TimelineAudio, buffer, init(), TestAudioContext

### Community 40 - "src-tauri/src/main.rs"
Cohesion: 0.07
Nodes (49): apply_cut_nudge(), apply_edl_adjustments(), apply_edl_and_rebuild(), base64_encodes_unpadded_and_padded_chunks(), build_cut_views(), build_markers(), build_qa_view(), build_timeline_spans() (+41 more)

### Community 41 - "CalibrationError"
Cohesion: 0.15
Nodes (30): CalibrationError, InvalidDrift, InvalidEdl, Io, Json, Tool, Track, CalibrationOptions (+22 more)

### Community 42 - "pipeline/src/tests.rs"
Cohesion: 0.22
Nodes (16): StageRunner, a_reopened_worker_retries_an_interrupted_stage(), active_pause_checkpoints_and_active_cancel_interrupts_the_stage(), batches_are_atomic_and_arc_is_in_episode_order(), BlockingStage, controls_and_wait_user_track_persist_across_manager_reopen(), deleting_a_job_is_scoped_to_its_queue_entry_and_rejects_active_work(), failed_stage_can_resume_from_the_last_committed_stage() (+8 more)

### Community 43 - "ffmpeg"
Cohesion: 0.19
Nodes (16): AssemblyOptions, ffmpeg(), archival(), dump_attachments(), mobile_input(), mobile_output(), telegram(), video_needs_timestamp_repair() (+8 more)

### Community 44 - "Pipeline queue & worker locks"
Cohesion: 0.11
Nodes (15): CLUSTER_GAP_FRAMES, Hit, MAX_BUCKET, MAX_HITS, MultiIndex, MultiIndex<'a>, Position, Row (+7 more)

### Community 45 - "Pipeline job queue API"
Cohesion: 0.18
Nodes (8): checkpoint(), get(), Queue, QueuedJob, replace_issues(), Row, save_manifest_snapshot(), SELECT

### Community 46 - "mod.rs"
Cohesion: 0.07
Nodes (32): AudioMode, Japanese, Russian, StereoAb, AudioTracks, browse_dll_file(), browse_libmpv_path(), Chapter (+24 more)

### Community 47 - "Player controls & fullscreen"
Cohesion: 0.20
Nodes (17): AUTO_ISOLATE_TEMPO, assign_overlap_isolation(), gain(), in_fade(), l_cut_tail_extends_voice_onto_ducked_japanese_bed_with_fade_out(), Layer, merged_overlaps(), mix_layers() (+9 more)

### Community 48 - "fallback.rs"
Cohesion: 0.17
Nodes (19): FallbackMedia, FallbackSubtitle, ffmpeg_command(), is_nonempty_file(), prepare(), prepare_remuxes_multi_audio_mkv_and_extracts_vtt(), probe_media(), ProbeChapter (+11 more)

### Community 49 - "src-tauri/src/batch_arc.rs"
Cohesion: 0.08
Nodes (12): StartBatchArcPair, StartBatchArcRequest, TrackedBatch, TrackedEpisode, apply_tool_env(), BatchArcArgs, fetch_onepace(), FetchOnepaceArgs (+4 more)

### Community 50 - "Job console UI"
Cohesion: 0.09
Nodes (21): app, security, windows, enable, scope, build, beforeBuildCommand, beforeDevCommand (+13 more)

### Community 51 - "Donor transport & tests"
Cohesion: 0.31
Nodes (7): BatchArcRunStatus, BatchArcState, build_status_snapshot(), cancel_batch_arc(), emit_if_tracked(), get_batch_arc_status(), start_batch_arc()

### Community 52 - "refine_boundary_with_recovery_bounds"
Cohesion: 0.21
Nodes (14): apply_cross_track_overlap(), apply_speech_recovery(), apply_speech_recovery_with_limits(), AudioSide, AudioWindow, DonorEdge<'a>, isolated_stretch_pause_uses_relaxed_right_floor_for_single_track(), measure_speech_onset_lead() (+6 more)

### Community 54 - "qa-auditor/src/lib.rs"
Cohesion: 0.17
Nodes (13): MATCH_PLOT_FILE, shorten(), source_name(), GAP_SHADE, generate_match_plot(), LEGEND_COLS, legend_position(), LEGEND_ROW (+5 more)

### Community 55 - "fetcher/src/tests.rs"
Cohesion: 0.23
Nodes (7): catalog(), EPISODE_ID, falls_back_to_persisted_cache_on_404_and_when_offline(), fetch_caches_disjoint_ranges_and_refresh_retries_temporary_errors(), range(), serve(), sync_catalog_populates_all_arcs_and_falls_back_to_overrides_when_offline()

### Community 56 - "job-console.tsx"
Cohesion: 0.18
Nodes (14): displayTime(), Filter, filters, formatLine(), JobConsole(), copy(), download(), exportText() (+6 more)

### Community 57 - "path"
Cohesion: 0.08
Nodes (17): JobLog, active_tools(), groups_ffmpeg_progress_even_when_split_across_reads(), MediaTools, proxy_name(), run_if_proxy(), set_parent_death_signal(), StderrRelay (+9 more)

### Community 58 - "Manifest"
Cohesion: 0.10
Nodes (23): JobLeases, LocalRunner, persist_manifest(), read_local_donor_catalog(), report_step_progress(), TransferLog, write_download_checkpoint(), write_edl_visuals() (+15 more)

### Community 59 - "storage/src/lib.rs"
Cohesion: 0.16
Nodes (6): CHRONOLOGICAL_ORDER, EPISODES_SELECT, JOBS_SELECT, MIGRATOR, StoredQaIssue, TgUpload

### Community 60 - "CLI run job actions"
Cohesion: 0.08
Nodes (19): BatchArcEpisodeProgress, Settings, MANIFEST_CHECKPOINT_KEY, ManifestCheckpoint, snapshot(), QueueState, Cancelled, Finished (+11 more)

### Community 61 - "model.rs"
Cohesion: 0.16
Nodes (14): bytes(), cached_model(), Field, Fields, Fields<'a>, integer(), MODEL_FILE, quantize() (+6 more)

### Community 62 - "media/cache.rs"
Cohesion: 0.18
Nodes (4): CacheEntry, FileVersion, Tool, tool_path()

### Community 64 - "MatchError"
Cohesion: 0.22
Nodes (10): MatchError, ChangedFrames, Fingerprint, InUse, InvalidMinimum, InvalidTimeline, Io, Json (+2 more)

### Community 65 - "AuditReport"
Cohesion: 0.16
Nodes (9): PipelineError, InvalidInput, InvalidQaScore, Io, Json, StageFailed, QaScore, u8 (+1 more)

### Community 66 - "Audio assembly tests"
Cohesion: 0.23
Nodes (11): ani_media_and_shachiburi_share_catalog_and_torznab_aliases(), contains_keyword(), DEFAULT_DUB_STUDIOS, DubStudio, AniDub, AniLibria, AniMedia, Shachiburi (+3 more)

### Community 67 - "matching/tests.rs"
Cohesion: 0.35
Nodes (13): gap(), match_fingerprints(), anchors_keep_static_scenes_on_one_diagonal_and_reject_short_matches(), assert_match(), bridges_a_three_second_black_span_and_leaves_longer_black_spans_as_gaps(), codes(), donor(), frames() (+5 more)

### Community 68 - "audit"
Cohesion: 0.24
Nodes (7): audit(), audits_real_mkv_builds_reel_and_replaces_sqlite_findings_on_retry(), matched(), merges_adjacent_gap_events_and_counts_uncovered_edl_time(), overlapping_multitrack_matches_count_full_coverage_without_false_gaps(), separates_minor_subtitle_overlaps_and_tolerates_voiceover_jumps(), Timeline

### Community 69 - "batch-arc-dialog.tsx"
Cohesion: 0.09
Nodes (10): basename(), BatchArcDialog(), formatDuration(), DEFAULT_APP_SETTINGS, SettingsDialog(), buildPayload(), handleReset(), handleSubmit() (+2 more)

### Community 70 - "Job status & QA types"
Cohesion: 0.17
Nodes (15): DirectML, DirectML.dll, Execution providers, FP16 weight cache, FP32 inference, Isolated clip job, Kim Vocal 2, Kim Vocal 2 weights on HuggingFace (+7 more)

### Community 71 - "qa-auditor/src/lib.rs"
Cohesion: 0.21
Nodes (4): BACKGROUND, CUTS_CONTACT_SHEET_FILE, INK, MUTED

### Community 72 - "timeline.rs"
Cohesion: 0.12
Nodes (23): append_gap_markers(), build_stamp(), CACHE_FILE, clean_ass_text(), contains_ass_drawing(), DONOR_BUCKET_MS, DonorAudio, extract_donor_audio() (+15 more)

### Community 73 - "Core type conversion errors"
Cohesion: 0.14
Nodes (14): Control, Audio, AuditionAudio, Chapter, ExitFullscreen, Fullscreen, Jump, Seek (+6 more)

### Community 74 - "Process tests & semantics"
Cohesion: 0.15
Nodes (12): compilerOptions, jsx, lib, module, moduleResolution, noEmit, noUnusedLocals, noUnusedParameters (+4 more)

### Community 75 - "refine_cuts_with_fixed_boundaries"
Cohesion: 0.27
Nodes (10): alternating_multitrack_overlap_routes_zero_one_zero_on_rapid_dialogue(), DonorEdge, load_side(), reads_embedded_ass_and_srt_and_publishes_refinement(), refine_cuts(), refine_cuts_with_fixed_boundaries(), refine_edl_file(), SafeCutReport (+2 more)

### Community 76 - "donor_tests.rs"
Cohesion: 0.12
Nodes (13): DonorQuality, BdRip, Other, WebDl, DonorTransport, Hls, Http, Torrent (+5 more)

### Community 77 - "storage/src/tests.rs"
Cohesion: 0.40
Nodes (8): checkpoint(), checkpoint_updates_atomically_and_rejects_stale_revisions(), episode(), episode_progress_survives_catalog_updates_and_jobs_follow_story_order(), migrations_enable_foreign_keys_and_create_catalog(), qa_replacement_and_checkpoint_share_one_transaction(), queued_job(), uploads_are_deduplicated_by_episode_chat_and_size()

### Community 78 - "VisualDebugError"
Cohesion: 0.18
Nodes (13): generate_cuts_contact_sheet(), canvas(), draw_error(), save(), validate(), VisualDebugError, CanvasTooLarge, Draw (+5 more)

### Community 79 - "AuditError"
Cohesion: 0.25
Nodes (7): AuditError, Edl, Io, Json, Timeout, Tool, media_error()

### Community 80 - "Pipeline queue controls"
Cohesion: 0.67
Nodes (9): audio-engine, core-types, fetcher, matcher, onepace-cli, onepace-desktop, pipeline, qa-auditor (+1 more)

### Community 81 - "Player surface viewport"
Cohesion: 0.38
Nodes (3): contact_sheet_shows_both_sources_on_each_side_of_a_cut(), generates_match_plot_from_mock_edl(), matched()

### Community 84 - "transcription.rs"
Cohesion: 0.10
Nodes (21): last_phrase_caption(), OFFSET_QA_FILE, BASE_MODEL, BASE_MODEL_BYTES, base_pace(), cached_model(), CHUNK_MS, infer() (+13 more)

### Community 85 - "pipeline/src/lib.rs"
Cohesion: 0.12
Nodes (14): Batch, BatchRequest, EpisodeSelection, Arc, Episodes, FinalVerdict, AutoApprove, Failed (+6 more)

### Community 87 - "JobCheckpoint"
Cohesion: 0.32
Nodes (4): JobCheckpoint, Database, IssueTimestampOutOfRange, write_checkpoint()

### Community 88 - "Visual Studio Build Tools"
Cohesion: 0.33
Nodes (6): CMake, CMAKE_GENERATOR, Ninja, Audio engine build and local models README, Visual Studio Build Tools, Windows SDK

### Community 89 - "Control"
Cohesion: 0.40
Nodes (5): Control, Cancel, Pause, Prioritize, Resume

### Community 90 - "bootstrap-and-build.mjs"
Cohesion: 0.33
Nodes (3): args, result, script

### Community 93 - "build-with-gpu.ps1"
Cohesion: 0.60
Nodes (3): Get-ArchiveSha256(), Install-Libmpv(), Install-RuntimeFile()

### Community 106 - "scripts"
Cohesion: 0.40
Nodes (5): scripts, build, dev, preview, tauri

## Knowledge Gaps
- **231 isolated node(s):** `Ingest`, `Match`, `Calibrate`, `BuildAudio`, `Audit` (+226 more)
  These have ≤1 connection - possible missing edges or undocumented components. (Counts symbols only; 767 node(s) total have ≤1 connection when file, concept and rationale nodes are included.)
- **12 thin communities (<3 nodes) omitted from report** — run `graphify query` to explore isolated nodes.

## Suggested Questions
_Questions this graph is uniquely positioned to answer:_

- **Why does `PipelineError` connect `Windows process control` to `src-tauri/src/main.rs`, `Pipeline job queue API`, `PipelineManager`, `pipeline/src/lib.rs`, `CLI run job actions`?**
  _High betweenness centrality (0.028) - this node is a cross-community bridge._
- **What connects `Ingest`, `Match`, `Calibrate` to the rest of the system?**
  _231 weakly-connected nodes found - possible documentation gaps or missing edges._
- **Should `media_cache.rs` be split into smaller, more focused modules?**
  _Cohesion score 0.0670807453416149 - nodes in this community are weakly interconnected._
- **Why does `Edl` connect `healing.rs` to `QA contact sheet & drawing`, `Matcher audio & probe analysis`, `run_job.rs`, `assembly.rs`, `core-types/src/lib.rs`, `audit.rs`, `Job logs & debug events`, `CLI job source options`, `Player control surface`, `src-tauri/src/main.rs`, `Player controls & fullscreen`, `qa-auditor/src/lib.rs`, `Manifest`, `audit`, `qa-auditor/src/lib.rs`, `timeline.rs`, `refine_cuts_with_fixed_boundaries`, `VisualDebugError`, `transcription.rs`, `run_audit_with_settings`?**
  _High betweenness centrality (0.027) - this node is a cross-community bridge._
- **Should `QA contact sheet & drawing` be split into smaller, more focused modules?**
  _Cohesion score 0.09268292682926829 - nodes in this community are weakly interconnected._
- **Why does `Repository` connect `Repository` to `Dashboard`, `media_cache.rs`, `run_job.rs`, `run_job.rs`, `src-tauri/src/main.rs`, `PCM & media cache`, `storage/src/tests.rs`, `audit.rs`, `src-tauri/src/batch_arc.rs`, `Desktop API & preview models`, `JobCheckpoint`, `Manifest`, `storage/src/lib.rs`?**
  _High betweenness centrality (0.026) - this node is a cross-community bridge._
- **Should `Matcher audio & probe analysis` be split into smaller, more focused modules?**
  _Cohesion score 0.050888286660644384 - nodes in this community are weakly interconnected._