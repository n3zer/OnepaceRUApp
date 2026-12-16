# Graph Report - OnepaceApp  (2026-12-16)

## Corpus Check
- cluster-only mode — file stats not available

## Summary
- 2434 nodes · 6386 edges · 97 communities (86 shown, 11 thin omitted)
- Extraction: 96% EXTRACTED · 4% INFERRED · 0% AMBIGUOUS · INFERRED: 265 edges (avg confidence: 0.76)
- Token cost: 0 input · 0 output

## Graph Freshness
- Built from commit: `0daf9ad2`
- Run `git rev-parse HEAD` and compare to check if the graph is stale.
- Run `graphify update .` after code changes (no API cost).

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
- Tauri build script
- App icon assets
- Storage build script
- Telegram bridge manifest
- tg-bridge

## God Nodes (most connected - your core abstractions)
1. `CalibrationError` - 61 edges
2. `CalibrationOptions` - 61 edges
3. `Edl` - 60 edges
4. `PipelineError` - 57 edges
5. `EdlSegment` - 52 edges
6. `Dashboard` - 47 edges
7. `Repository` - 45 edges
8. `QueuedJob` - 44 edges
9. `BridgeResult` - 37 edges
10. `bridge()` - 37 edges

## Surprising Connections (you probably didn't know these)
- `write_edl_visuals()` --calls--> `generate_cuts_contact_sheet()`  [INFERRED]
  apps/desktop/src-tauri/src/runner.rs → crates/qa-auditor/src/contact_sheet.rs
- `write_edl_visuals()` --calls--> `generate_match_plot()`  [INFERRED]
  apps/desktop/src-tauri/src/runner.rs → crates/qa-auditor/src/match_plot.rs
- `preview_batch_arc()` --calls--> `pair_arc_directories()`  [INFERRED]
  apps/desktop/src-tauri/src/batch_arc.rs → crates/pipeline/src/pairing.rs
- `run_if_proxy()` --calls--> `run_process_streaming()`  [INFERRED]
  apps/desktop/src-tauri/src/log_tools.rs → crates/pipeline/src/process.rs
- `generate()` --calls--> `run_process_with_watchdog()`  [INFERRED]
  apps/desktop/src-tauri/src/qa_reel.rs → crates/pipeline/src/process.rs

## Import Cycles
- 2-file cycle: `crates/matcher/src/lib.rs -> crates/matcher/src/probe.rs -> crates/matcher/src/lib.rs`
- 2-file cycle: `crates/matcher/src/audio.rs -> crates/matcher/src/lib.rs -> crates/matcher/src/audio.rs`
- 2-file cycle: `crates/pipeline/src/checkpoint.rs -> crates/pipeline/src/lib.rs -> crates/pipeline/src/checkpoint.rs`
- 2-file cycle: `crates/audio-engine/src/media.rs -> crates/audio-engine/src/media/pcm.rs -> crates/audio-engine/src/media.rs`
- 2-file cycle: `crates/audio-engine/src/media.rs -> crates/audio-engine/src/media/cache.rs -> crates/audio-engine/src/media.rs`
- 2-file cycle: `crates/fetcher/src/lib.rs -> crates/fetcher/src/one_pace.rs -> crates/fetcher/src/lib.rs`
- 2-file cycle: `crates/fetcher/src/lib.rs -> crates/fetcher/src/torrent.rs -> crates/fetcher/src/lib.rs`
- 2-file cycle: `crates/qa-auditor/src/contact_sheet.rs -> crates/qa-auditor/src/lib.rs -> crates/qa-auditor/src/contact_sheet.rs`
- 2-file cycle: `crates/qa-auditor/src/lib.rs -> crates/qa-auditor/src/match_plot.rs -> crates/qa-auditor/src/lib.rs`
- 2-file cycle: `crates/matcher/src/fingerprint.rs -> crates/matcher/src/fingerprint/cache.rs -> crates/matcher/src/fingerprint.rs`
- 2-file cycle: `crates/matcher/src/matching.rs -> crates/matcher/src/matching/solver.rs -> crates/matcher/src/matching.rs`
- 3-file cycle: `crates/audio-engine/src/media.rs -> crates/audio-engine/src/media/pcm.rs -> crates/audio-engine/src/media/cache.rs -> crates/audio-engine/src/media.rs`
- 3-file cycle: `crates/matcher/src/audio.rs -> crates/matcher/src/probe.rs -> crates/matcher/src/lib.rs -> crates/matcher/src/audio.rs`
- 3-file cycle: `crates/fetcher/src/donor.rs -> crates/fetcher/src/torrent.rs -> crates/fetcher/src/lib.rs -> crates/fetcher/src/donor.rs`
- 3-file cycle: `crates/fetcher/src/lib.rs -> crates/fetcher/src/torrent.rs -> crates/fetcher/src/one_pace.rs -> crates/fetcher/src/lib.rs`
- 3-file cycle: `crates/fetcher/src/lib.rs -> crates/fetcher/src/media_cache.rs -> crates/fetcher/src/torrent.rs -> crates/fetcher/src/lib.rs`
- 4-file cycle: `crates/fetcher/src/donor.rs -> crates/fetcher/src/torrent.rs -> crates/fetcher/src/one_pace.rs -> crates/fetcher/src/lib.rs -> crates/fetcher/src/donor.rs`
- 4-file cycle: `crates/fetcher/src/donor.rs -> crates/fetcher/src/torrent.rs -> crates/fetcher/src/lib.rs -> crates/fetcher/src/media_cache.rs -> crates/fetcher/src/donor.rs`
- 4-file cycle: `crates/fetcher/src/lib.rs -> crates/fetcher/src/media_cache.rs -> crates/fetcher/src/torrent.rs -> crates/fetcher/src/one_pace.rs -> crates/fetcher/src/lib.rs`
- 5-file cycle: `crates/fetcher/src/donor.rs -> crates/fetcher/src/torrent.rs -> crates/fetcher/src/one_pace.rs -> crates/fetcher/src/lib.rs -> crates/fetcher/src/media_cache.rs -> crates/fetcher/src/donor.rs`

## Hyperedges (group relationships)
- **Kim Vocal 2 first-use download workflow** — crates_audio_engine_readme_isolated_clip_job, crates_audio_engine_readme_kim_vocal_2, crates_audio_engine_readme_kimberleyjensen, crates_audio_engine_readme_sha256_verification, crates_audio_engine_readme_fp16_weight_cache, crates_audio_engine_readme_kim_vocal_2_weights_url [EXTRACTED 1.00]
- **Local separation execution stack** — crates_audio_engine_readme_local_separation, crates_audio_engine_readme_onnx_runtime, crates_audio_engine_readme_directml, crates_audio_engine_readme_fp32_inference, crates_audio_engine_readme_execution_providers [EXTRACTED 1.00]
- **Native Playback Playback Controls** — apps_desktop_readme_native_playback, apps_desktop_readme_tauri_player, apps_desktop_readme_playback_speed_pitch_correction, apps_desktop_readme_stereo_ab [EXTRACTED 1.00]
- **QA Editor Edit and Rebuild Flow** — apps_desktop_readme_qa_editor, apps_desktop_readme_edl_json, apps_desktop_readme_qa_video_reel, apps_desktop_readme_risky_cut_markers [EXTRACTED 1.00]
- **Workspace Catalog Sync Flow** — apps_desktop_readme_workspace, apps_desktop_readme_onepace_db, apps_desktop_readme_episode_catalog, apps_desktop_readme_sync_catalog, apps_desktop_readme_episodes_override_json [EXTRACTED 1.00]

## Communities (97 total, 11 thin omitted)

### Community 0 - "Desktop entrypoint & job bridge"
Cohesion: 0.05
Nodes (66): AB_FILES, AB_MS, Accepted, apply_runtime_settings(), build_windows(), calibrate(), InsufficientSamples, InUse (+58 more)

### Community 1 - "Matcher matching & solver"
Cohesion: 0.07
Nodes (59): analyze(), audio_output(), audio_stream(), AudioSelection, classify(), correlate(), correlated_japanese(), DonorAudioTrack (+51 more)

### Community 2 - "QA contact sheet & drawing"
Cohesion: 0.07
Nodes (45): BatchArcEpisodeProgress, BatchArcRunStatus, BatchArcState, build_status_snapshot(), cancel_batch_arc(), emit_if_tracked(), get_batch_arc_status(), preview_batch_arc() (+37 more)

### Community 3 - "Matcher audio & probe analysis"
Cohesion: 0.07
Nodes (43): CacheLease, CleanupOutcome, InUse, Missing, Removed, directory_exists(), donor_key(), ensure_directory() (+35 more)

### Community 4 - "Media cache leasing"
Cohesion: 0.06
Nodes (34): Api, ClientMessage, EndFile, Event, explicit_library_reports_missing_dir_candidates_cleanly(), explicit_library_resolves_file_inside_directory_before_loading(), glob_prefix_dirs(), Handle (+26 more)

### Community 5 - "MPV player backend & media cache"
Cohesion: 0.06
Nodes (49): apply_gain_and_limit(), audio_input(), bytes_to_f32(), Clip, extract_pcm(), FINAL_MKV_FILE, FRAME_BYTES, IngestAudioHints (+41 more)

### Community 6 - "Fingerprint extraction & cache"
Cohesion: 0.07
Nodes (29): commit_part(), contains_ass(), DownloadError, ChecksumMismatch, InvalidDestination, Io, MissingVideo, NoReleases (+21 more)

### Community 7 - "Vocal separation & signal models"
Cohesion: 0.05
Nodes (30): Cache<K, V>, concurrent_requests_load_once_and_failed_entries_retry(), dynamic_budget_evicts_older_entries_over_memory_limit(), active_inference_provider(), active_provider_store(), BINS, FFT, has_cuda_runtime() (+22 more)

### Community 8 - "Storage repository API"
Cohesion: 0.07
Nodes (38): install_tracing(), apply_cut_nudge(), base64_encodes_unpadded_and_padded_chunks(), build_cut_views(), build_markers(), build_timeline_spans(), cut_nudge_updates_destination_and_donor_edges_within_500ms_bounds(), CutBoundaryView (+30 more)

### Community 9 - "Audio assembly & layering"
Cohesion: 0.06
Nodes (27): init_logging(), Action, Cancel, Enqueue, Pause, Reprioritize, Resume, Status (+19 more)

### Community 10 - "Safe audio cut assessment"
Cohesion: 0.07
Nodes (20): MediaTools, audit_timeline(), audit_timeline_counts_overlapping_matches_once(), DEFAULT_CATALOG_URL, desktop_neighbor_donors(), JobLeases, JobSourcesFile, ByEpisode (+12 more)

### Community 11 - "Audio engine timing & API"
Cohesion: 0.08
Nodes (24): Cursor, decode(), decodes_existing_tracing_logs(), DEFAULT_LINES, Fields, FILE, follows_late_creation_partial_lines_rotation_and_truncation(), get_job_logs() (+16 more)

### Community 12 - "PCM & media cache"
Cohesion: 0.09
Nodes (30): audio_options(), audit(), AuditArgs, build_audio(), BuildAudioArgs, calibrate(), CalibrateArgs, Cli (+22 more)

### Community 13 - "Desktop timeline model"
Cohesion: 0.07
Nodes (21): PipelineError, AudioNotReady, CpuLimit, Database, DeleteActiveJob, EmptyBatch, InvalidControl, Io (+13 more)

### Community 14 - "Donor catalog download"
Cohesion: 0.11
Nodes (35): CalibrationError, InvalidDrift, InvalidEdl, Io, Json, Tool, Track, CalibrationOptions (+27 more)

### Community 15 - "Audio & QA tests"
Cohesion: 0.09
Nodes (39): audio(), auto_l_cut_triggers_only_when_jp_speech_after_cut_is_quiet(), auto_rate_stretch_fits_speech_overhang_and_isolates_single_track(), AUTO_STRETCH_MIN, CutAssessment, CutIssue, CutIssueCode, RiskyCut (+31 more)

### Community 16 - "README docs & concepts"
Cohesion: 0.07
Nodes (24): ClipWaveform, drawPeaks(), dstDurationPx(), FLAG_CODES, formatClock(), indexIntervals(), lowerBound(), overlappingSubtitle() (+16 more)

### Community 17 - "Windows process control"
Cohesion: 0.08
Nodes (18): AudioKey, Cache, CacheEntry, FileVersion, Tool, INTEGRATED, analysis_workers(), ASSEMBLY_RATE (+10 more)

### Community 18 - "CLI command arguments"
Cohesion: 0.13
Nodes (20): ATTEMPTS, compact_ranges(), DEFAULT_CATALOG_URL, EpisodeRange, EpisodeRegistry, invalid_ranges(), metadata_client(), parse_numbers() (+12 more)

### Community 19 - "Desktop player UI & dependencies"
Cohesion: 0.07
Nodes (37): OnePace Sync Player HTML page, /src/player.tsx module entry, Browser Preview, donor_ru_stream, edl.json, LIBCLANG_PATH, ONEPACE_LIBMPV_PATH, ONEPACE_SYNC_HOME (+29 more)

### Community 20 - "Desktop API & preview models"
Cohesion: 0.14
Nodes (13): Batch, RunScope, All, Batch, Job, checkpoint(), get(), Queue (+5 more)

### Community 21 - "Pipeline runner & leases"
Cohesion: 0.07
Nodes (4): check(), owned(), ProcessTree, resume_primary_thread()

### Community 22 - "Fetcher registry API"
Cohesion: 0.13
Nodes (34): EpisodeCatalogEntry, BatchArcPreview, clean_stem_for_parsing(), collect_video_files(), detect_studio_in_text(), extract_bracket_original_episodes(), fake_catalog(), find_catalog_arc() (+26 more)

### Community 23 - "Timeline dock interactions"
Cohesion: 0.10
Nodes (29): absolute(), capture(), CapturedFrame, ContactSheetOptions, FRAME_H, FRAME_W, grab_error(), GUTTER (+21 more)

### Community 24 - "Desktop dialogs & catalog UI"
Cohesion: 0.08
Nodes (28): dependencies, @fontsource-variable/manrope@^5.2.0, lucide-react@^0.468.0, react@^19.0.0, react-dom@^19.0.0, @tauri-apps/api@^2.0.0, AudioMode, Control (+20 more)

### Community 25 - "Job logs & debug events"
Cohesion: 0.11
Nodes (19): read_local_donor_catalog(), DonorCatalog, DonorDownloader, DonorDownloadOptions, DonorError, CatalogHttp, CatalogJson, EmptyRemux (+11 more)

### Community 26 - "Desktop timeline cache & types"
Cohesion: 0.08
Nodes (21): MANIFEST_CHECKPOINT_KEY, ManifestCheckpoint, snapshot(), BatchRequest, EpisodeSelection, Arc, Episodes, FinalVerdict (+13 more)

### Community 27 - "Desktop build dependencies"
Cohesion: 0.12
Nodes (24): extract_cached(), HEADER_BYTES, load_fingerprints(), MAGIC, read(), read_exact(), RECORD_BYTES, save() (+16 more)

### Community 28 - "Local transcription & chunks"
Cohesion: 0.10
Nodes (15): CLUSTER_GAP_FRAMES, Hit, MAX_BUCKET, MAX_HITS, MultiIndex, MultiIndex<'a>, Position, Row (+7 more)

### Community 29 - "Voice mix & calibration"
Cohesion: 0.12
Nodes (17): drain(), ProcessError, Cancelled, Exit, Io, Timeout, ProcessOutput, render() (+9 more)

### Community 30 - "CLI job source options"
Cohesion: 0.23
Nodes (25): bridge(), BridgeResult, Dashboard, delete_job(), episode_title(), get_preview_timeline(), inspect_qa(), list_catalog() (+17 more)

### Community 31 - "Audio track selection & mux"
Cohesion: 0.14
Nodes (18): ArchiveEntry, ArchiveFile, deduplicates_by_crc_and_keeps_distinct_files_in_a_batch(), DEFAULT_ARCHIVE_URL, nyaa_torrent_url(), OnePaceArchive, OnePaceProvider, OnePaceRelease (+10 more)

### Community 32 - "Player control surface"
Cohesion: 0.10
Nodes (26): devDependencies, tailwindcss@^4.0.0, @tailwindcss/vite@^4.0.0, @tauri-apps/cli@^2.0.0, @types/react@^19.0.0, @types/react-dom@^19.0.0, typescript@~5.9.0, vite@^7.0.0 (+18 more)

### Community 33 - "Player fallback & final MKV"
Cohesion: 0.12
Nodes (22): parse_calibration(), read_optional_json(), last_phrase_caption(), pick_phrase_split(), BASE_MODEL, BASE_MODEL_BYTES, base_pace(), cached_model() (+14 more)

### Community 34 - "QA audit loudness & media"
Cohesion: 0.15
Nodes (7): Episode, Job, Repository, StorageError, CheckpointConflict, IssueTimestampOutOfRange, Migration

### Community 35 - "Audio media probe types"
Cohesion: 0.12
Nodes (11): active_tools(), groups_ffmpeg_progress_even_when_split_across_reads(), proxy_name(), run_if_proxy(), set_parent_death_signal(), StderrRelay, TOOLS, command() (+3 more)

### Community 36 - "One Pace archive provider"
Cohesion: 0.20
Nodes (16): AuditOptions, build_reel(), checked(), failure(), ffmpeg(), ffprobe(), inspect(), inspect_uncached() (+8 more)

### Community 37 - "Torrent download state"
Cohesion: 0.18
Nodes (19): assemble(), AssemblyOptions, AssemblyOutput, ffmpeg(), gain_for_target(), archival(), dump_attachments(), mobile_input() (+11 more)

### Community 38 - "Log tools & process stages"
Cohesion: 0.16
Nodes (23): TimelineMarker, append_gap_markers(), build_stamp(), CACHE_FILE, clean_ass_text(), contains_ass_drawing(), DONOR_BUCKET_MS, DonorAudio (+15 more)

### Community 39 - "Pipeline worker tests"
Cohesion: 0.14
Nodes (21): cached_power(), CONTEXT_AFTER_MS, CONTEXT_BEFORE_MS, heal_incoming_cut(), heal_outgoing_cut(), heal_risky_cuts(), heal_risky_cuts_with_options(), HealingOptions (+13 more)

### Community 40 - "QA audit checkpoints"
Cohesion: 0.22
Nodes (21): bridge_diagonal_gaps(), DHASH_DISTANCE, diagonal_bridge(), donor_window(), DonorFrames, EDL_FILE, match_fingerprints(), match_media() (+13 more)

### Community 41 - "Core types & final reports"
Cohesion: 0.17
Nodes (20): FallbackMedia, FallbackSubtitle, ffmpeg_command(), is_nonempty_file(), prepare(), prepare_remuxes_multi_audio_mkv_and_extracts_vtt(), probe_media(), ProbeChapter (+12 more)

### Community 42 - "Tauri configuration"
Cohesion: 0.12
Nodes (13): dhash(), FILTER, InvalidTimestamp, FingerprintExtractor, FRAME_HEIGHT, luminance_variance(), MIN_ENTROPY, PresentationTimestamp (+5 more)

### Community 43 - "Process spawning & errors"
Cohesion: 0.13
Nodes (10): DownloadStageHarness, StageError, StageOutcome, Advance, Finish, WaitUserTrack, StageProgress, StageRunner (+2 more)

### Community 44 - "Pipeline queue & worker locks"
Cohesion: 0.20
Nodes (20): AUTO_ISOLATE_TEMPO, donor_clip(), DonorTracks, FRAMES_PER_MS, assign_overlap_isolation(), gain(), in_fade(), l_cut_tail_extends_voice_onto_ducked_japanese_bed_with_fade_out() (+12 more)

### Community 45 - "Pipeline job queue API"
Cohesion: 0.11
Nodes (20): JobStatus, AutoApprove, Failed, NeedsReview, Pending, Running, WaitUserTrack, disposition() (+12 more)

### Community 46 - "Player mpv controls & markers"
Cohesion: 0.13
Nodes (15): disposition(), Filter, filters, JobRow(), stageNames, stageOrder, StageTrack(), waveform (+7 more)

### Community 47 - "Player controls & fullscreen"
Cohesion: 0.25
Nodes (19): apply_edl_adjustments(), apply_edl_and_rebuild(), build_qa_view(), find_job(), get_player_timeline_data(), handle_finished_progress(), job_dir(), JobView (+11 more)

### Community 48 - "Episode runner & fetch stages"
Cohesion: 0.14
Nodes (14): AudioTracks, browse_dll_file(), browse_libmpv_path(), LABEL, MAX_SPEED, MIN_SPEED, PlaybackState, player_control() (+6 more)

### Community 49 - "Pipeline control commands"
Cohesion: 0.10
Nodes (20): app, security, windows, enable, scope, build, beforeBuildCommand, beforeDevCommand (+12 more)

### Community 50 - "Job console UI"
Cohesion: 0.20
Nodes (18): alternating_multitrack_overlap_routes_zero_one_zero_on_rapid_dialogue(), apply_cross_track_overlap(), apply_speech_recovery(), apply_speech_recovery_with_limits(), AudioSide, DonorEdge, DonorEdge<'a>, load_side() (+10 more)

### Community 51 - "Donor transport & tests"
Cohesion: 0.11
Nodes (12): clamp_segment_tempo(), DEFAULT_DUCKING_DB, deserialize_tempo_factor(), FinalQaReport, MAX_SEGMENT_TEMPO, MIN_SEGMENT_TEMPO, QaVerdict, Fail (+4 more)

### Community 52 - "CLI run job stages"
Cohesion: 0.11
Nodes (18): AudioMode, Japanese, Russian, StereoAb, Control, Audio, Chapter, ExitFullscreen (+10 more)

### Community 53 - "Job log cursor & reader"
Cohesion: 0.17
Nodes (9): catalogArcs(), CatalogDialog(), CatalogSync, DeleteJobDialog(), Dialog(), QaDialog(), QueueDialog(), SyncCatalogButton() (+1 more)

### Community 54 - "Pipeline queue recovery API"
Cohesion: 0.20
Nodes (7): get_player_backend_status(), Inner, MarkerSeek, Player, PlayerBackendStatus, ReloadRestore, probe_library()

### Community 55 - "Pipeline stage runner"
Cohesion: 0.15
Nodes (8): apply_tool_env(), BatchArcArgs, fetch_onepace(), FetchOnepaceArgs, load_app_settings(), print_summary_table(), resolve_rel(), run()

### Community 56 - "Dub studio selection"
Cohesion: 0.13
Nodes (15): DonorQuality, BdRip, Other, WebDl, DonorTransport, Hls, Http, Torrent (+7 more)

### Community 57 - "Torrent DHT & media download"
Cohesion: 0.14
Nodes (8): CHRONOLOGICAL_ORDER, EPISODES_SELECT, JobCheckpoint, JOBS_SELECT, MIGRATOR, Database, TgUpload, write_checkpoint()

### Community 58 - "Pipeline batch enqueue"
Cohesion: 0.18
Nodes (14): displayTime(), Filter, filters, formatLine(), JobConsole(), copy(), download(), exportText() (+6 more)

### Community 59 - "Audio local separation docs"
Cohesion: 0.14
Nodes (11): JobLog, LogLevel, Debug, Error, Info, Trace, Warn, LogSource (+3 more)

### Community 61 - "Pipeline checkpoint & verdicts"
Cohesion: 0.29
Nodes (13): a_reopened_worker_retries_an_interrupted_stage(), active_pause_checkpoints_and_active_cancel_interrupts_the_stage(), batches_are_atomic_and_arc_is_in_episode_order(), controls_and_wait_user_track_persist_across_manager_reopen(), deleting_a_job_is_scoped_to_its_queue_entry_and_rejects_active_work(), failed_stage_can_resume_from_the_last_committed_stage(), FailsOnce, fixture() (+5 more)

### Community 62 - "Fetcher behavior tests"
Cohesion: 0.18
Nodes (10): DonorStreams, Attachment, AudioTrack, Language, Japanese, Other, Russian, Unknown (+2 more)

### Community 63 - "Player controls & chapters"
Cohesion: 0.12
Nodes (14): FRAME_BYTES, FRAME_WIDTH, MatchError, ChangedFrames, Fingerprint, InUse, InvalidMinimum, InvalidTimeline (+6 more)

### Community 64 - "Desktop TypeScript config"
Cohesion: 0.18
Nodes (9): generate_cuts_contact_sheet(), BACKGROUND, canvas(), clock(), CUTS_CONTACT_SHEET_FILE, INK, MUTED, save() (+1 more)

### Community 65 - "Fetcher client & retries"
Cohesion: 0.15
Nodes (3): basename(), BatchArcDialog(), formatDuration()

### Community 66 - "Audio assembly tests"
Cohesion: 0.14
Nodes (10): Settings, Stage, .ALL, Audit, BuildAudio, Calibrate, Download, Ingest (+2 more)

### Community 67 - "Pipeline command stages"
Cohesion: 0.19
Nodes (7): catalog(), EPISODE_ID, falls_back_to_persisted_cache_on_404_and_when_offline(), fetch_caches_disjoint_ranges_and_refresh_retries_temporary_errors(), range(), serve(), sync_catalog_populates_all_arcs_and_falls_back_to_overrides_when_offline()

### Community 68 - "Job log records"
Cohesion: 0.17
Nodes (15): DirectML, DirectML.dll, Execution providers, FP16 weight cache, FP32 inference, Isolated clip job, Kim Vocal 2, Kim Vocal 2 weights on HuggingFace (+7 more)

### Community 69 - "Desktop runner media cache"
Cohesion: 0.25
Nodes (10): contains_keyword(), DEFAULT_DUB_STUDIOS, DubStudio, AniDub, AniLibria, AniMedia, Shachiburi, studio_matches() (+2 more)

### Community 70 - "Job status & QA types"
Cohesion: 0.39
Nodes (12): gap(), anchors_keep_static_scenes_on_one_diagonal_and_reject_short_matches(), assert_match(), bridges_a_three_second_black_span_and_leaves_longer_black_spans_as_gaps(), codes(), donor(), frames(), phash_is_brightness_tolerant_and_recovery_stays_inside_long_gaps() (+4 more)

### Community 71 - "Torrent download errors"
Cohesion: 0.18
Nodes (12): MATCH_PLOT_FILE, validate(), GAP_SHADE, generate_match_plot(), LEGEND_COLS, legend_position(), LEGEND_ROW, LOW_CONFIDENCE (+4 more)

### Community 72 - "Core types round-trip tests"
Cohesion: 0.18
Nodes (3): post_approve_housekeeping(), resolve_path_from(), sanitize_filename_part()

### Community 73 - "Core type conversion errors"
Cohesion: 0.20
Nodes (9): audit(), is_single_track_voice_over(), applies_score_and_risky_cut_boundaries(), audits_real_mkv_builds_reel_and_replaces_sqlite_findings_on_retry(), matched(), merges_adjacent_gap_events_and_counts_uncovered_edl_time(), overlapping_multitrack_matches_count_full_coverage_without_false_gaps(), separates_minor_subtitle_overlaps_and_tolerates_voiceover_jumps() (+1 more)

### Community 74 - "Process tests & semantics"
Cohesion: 0.15
Nodes (12): compilerOptions, jsx, lib, module, moduleResolution, noEmit, noUnusedLocals, noUnusedParameters (+4 more)

### Community 75 - "QA auditor error types"
Cohesion: 0.26
Nodes (9): half_fade(), OwnedClip, PieceTask, render_pcm(), render_pcm_for_spans(), slice_rms_f32(), slice_spans(), Span (+1 more)

### Community 76 - "Workspace crate manifests"
Cohesion: 0.29
Nodes (5): player_attach(), Viewport, destroy(), position(), Surface

### Community 78 - "QA reel generation"
Cohesion: 0.22
Nodes (8): PipelineError, InvalidInput, InvalidQaScore, Io, Json, StageFailed, QaScore, u8

### Community 79 - "Player fallback modes"
Cohesion: 0.22
Nodes (9): draw_error(), VisualDebugError, CanvasTooLarge, Draw, FrameGrab, Image, InvalidEdl, Io (+1 more)

### Community 80 - "Pipeline queue controls"
Cohesion: 0.40
Nodes (8): checkpoint(), checkpoint_updates_atomically_and_rejects_stale_revisions(), episode(), episode_progress_survives_catalog_updates_and_jobs_follow_story_order(), migrations_enable_foreign_keys_and_create_catalog(), qa_replacement_and_checkpoint_share_one_transaction(), queued_job(), uploads_are_deduplicated_by_episode_chat_and_size()

### Community 81 - "Player surface viewport"
Cohesion: 0.67
Nodes (9): audio-engine, core-types, fetcher, matcher, onepace-cli, onepace-desktop, pipeline, qa-auditor (+1 more)

### Community 82 - "Job source modes"
Cohesion: 0.32
Nodes (3): contact_sheet_shows_both_sources_on_each_side_of_a_cut(), generates_match_plot_from_mock_edl(), matched()

### Community 83 - "Audio engine build README"
Cohesion: 0.25
Nodes (7): AuditError, Edl, Io, Json, Timeout, Tool, media_error()

### Community 84 - "Torrent selection & CRC"
Cohesion: 0.33
Nodes (6): CMake, CMAKE_GENERATOR, Ninja, Audio engine build and local models README, Visual Studio Build Tools, Windows SDK

### Community 85 - "Queue state enum"
Cohesion: 0.40
Nodes (5): snap_split_to_donor_pause(), EdlSegment, EdlSegmentKind, Gap, Match

### Community 87 - "Desktop donor release catalog"
Cohesion: 0.40
Nodes (3): QaIssue, AuditReport, issue()

### Community 88 - "Desktop HTML entry"
Cohesion: 0.40
Nodes (5): Control, Cancel, Pause, Prioritize, Resume

## Knowledge Gaps
- **230 isolated node(s):** `Auto`, `Cpu`, `Cuda`, `DirectMl`, `JapaneseWaveform` (+225 more)
  These have ≤1 connection - possible missing edges or undocumented components. (Counts symbols only; 713 node(s) total have ≤1 connection when file, concept and rationale nodes are included.)
- **11 thin communities (<3 nodes) omitted from report** — run `graphify query` to explore isolated nodes.

## Suggested Questions
_Questions this graph is uniquely positioned to answer:_

- **Why does `PipelineError` connect `Desktop timeline model` to `Desktop timeline cache & types`, `Desktop API & preview models`?**
  _High betweenness centrality (0.028) - this node is a cross-community bridge._
- **What connects `Auto`, `Cpu`, `Cuda` to the rest of the system?**
  _230 weakly-connected nodes found - possible documentation gaps or missing edges._
- **Should `Desktop entrypoint & job bridge` be split into smaller, more focused modules?**
  _Cohesion score 0.053482221569203646 - nodes in this community are weakly interconnected._
- **Why does `Repository` connect `QA audit loudness & media` to `Matcher audio & probe analysis`, `Storage repository API`, `Audio assembly & layering`, `Safe audio cut assessment`, `Pipeline job queue API`, `Pipeline queue controls`, `CLI command arguments`, `Fetcher registry API`, `Pipeline stage runner`, `Torrent DHT & media download`, `CLI job source options`?**
  _High betweenness centrality (0.024) - this node is a cross-community bridge._
- **Should `Matcher matching & solver` be split into smaller, more focused modules?**
  _Cohesion score 0.0715372907153729 - nodes in this community are weakly interconnected._
- **Why does `Edl` connect `Storage repository API` to `Desktop entrypoint & job bridge`, `MPV player backend & media cache`, `Safe audio cut assessment`, `PCM & media cache`, `Audio & QA tests`, `Timeline dock interactions`, `Player fallback & final MKV`, `Torrent download state`, `Log tools & process stages`, `Pipeline worker tests`, `QA audit checkpoints`, `Pipeline queue & worker locks`, `Pipeline job queue API`, `Player controls & fullscreen`, `Job console UI`, `Donor transport & tests`, `Desktop TypeScript config`, `Torrent download errors`, `Core type conversion errors`, `QA auditor error types`, `Queue state enum`, `Agent rules docs`?**
  _High betweenness centrality (0.023) - this node is a cross-community bridge._
- **Should `QA contact sheet & drawing` be split into smaller, more focused modules?**
  _Cohesion score 0.07122153209109731 - nodes in this community are weakly interconnected._