# Graph Report - OnepaceApp  (2026-12-16)

## Corpus Check
- 113 files · ~119,359 words
- Verdict: corpus is large enough that graph structure adds value.
- Unclassified: 11 file(s) not represented in the graph (top: .dll 5, .toml 2, (none) 2)

## Summary
- 2482 nodes · 6479 edges · 102 communities (93 shown, 9 thin omitted)
- Extraction: 96% EXTRACTED · 4% INFERRED · 0% AMBIGUOUS · INFERRED: 267 edges (avg confidence: 0.75)
- Token cost: 0 input · 0 output

## Graph Freshness
- Built from commit: `0daf9ad2`
- Run `git rev-parse HEAD` and compare to check if the graph is stale.
- Run `graphify update .` after code changes (no API cost).

## Community Hubs (Navigation)
- Desktop entrypoint & job bridge
- audio.rs
- QA contact sheet & drawing
- Matcher audio & probe analysis
- Media cache leasing
- voice_mix.rs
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
- fetcher/src/lib.rs
- Desktop player UI & dependencies
- Desktop API & preview models
- Pipeline runner & leases
- Fetcher registry API
- Timeline dock interactions
- Desktop dialogs & catalog UI
- Job logs & debug events
- checkpoint.rs
- Desktop build dependencies
- Local transcription & chunks
- Voice mix & calibration
- CLI job source options
- timeline-dock.tsx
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
- fingerprint.rs
- PipelineManager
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
- DonorRelease
- runner.rs
- Pipeline batch enqueue
- probe.rs
- CLI run job actions
- pipeline/src/tests.rs
- Fetcher behavior tests
- Player controls & chapters
- Desktop TypeScript config
- Fetcher client & retries
- Audio assembly tests
- media/cache.rs
- Job log records
- matcher/src/lib.rs
- Job status & QA types
- Torrent download errors
- build_status_snapshot
- Core type conversion errors
- Process tests & semantics
- assembly.rs
- Workspace crate manifests
- Player & timeline helpers
- windows_runtime.rs
- Player fallback modes
- Pipeline queue controls
- Player surface viewport
- Job source modes
- refine_cuts_with_fixed_boundaries
- Torrent selection & CRC
- path
- AudioMode
- JobStatus
- EpisodeSelection
- Tauri build script
- RiskReason
- Storage build script
- Telegram bridge manifest
- tg-bridge
- run_tool
- Player
- Language
- .prepare_local_batch
- Selection

## God Nodes (most connected - your core abstractions)
1. `CalibrationOptions` - 61 edges
2. `CalibrationError` - 61 edges
3. `Edl` - 60 edges
4. `PipelineError` - 57 edges
5. `EdlSegment` - 52 edges
6. `Dashboard` - 47 edges
7. `Repository` - 45 edges
8. `QueuedJob` - 44 edges
9. `BridgeResult` - 37 edges
10. `bridge()` - 37 edges

## Surprising Connections (you probably didn't know these)
- `preview_batch_arc()` --calls--> `pair_arc_directories()`  [INFERRED]
  apps/desktop/src-tauri/src/batch_arc.rs → crates/pipeline/src/pairing.rs
- `run_if_proxy()` --calls--> `run_process_streaming()`  [INFERRED]
  apps/desktop/src-tauri/src/log_tools.rs → crates/pipeline/src/process.rs
- `preview_edl_edit()` --calls--> `render_edl_preview_slice_details()`  [INFERRED]
  apps/desktop/src-tauri/src/main.rs → crates/audio-engine/src/assembly.rs
- `get_preview_timeline()` --calls--> `latest_preview_slice()`  [INFERRED]
  apps/desktop/src-tauri/src/main.rs → crates/audio-engine/src/assembly.rs
- `qa_artifact_image()` --calls--> `generate_cuts_contact_sheet()`  [INFERRED]
  apps/desktop/src-tauri/src/main.rs → crates/qa-auditor/src/contact_sheet.rs

## Import Cycles
- 2-file cycle: `crates/qa-auditor/src/contact_sheet.rs -> crates/qa-auditor/src/lib.rs -> crates/qa-auditor/src/contact_sheet.rs`
- 2-file cycle: `crates/qa-auditor/src/lib.rs -> crates/qa-auditor/src/match_plot.rs -> crates/qa-auditor/src/lib.rs`
- 2-file cycle: `crates/pipeline/src/checkpoint.rs -> crates/pipeline/src/lib.rs -> crates/pipeline/src/checkpoint.rs`
- 2-file cycle: `crates/audio-engine/src/media.rs -> crates/audio-engine/src/media/cache.rs -> crates/audio-engine/src/media.rs`
- 2-file cycle: `crates/audio-engine/src/media.rs -> crates/audio-engine/src/media/pcm.rs -> crates/audio-engine/src/media.rs`
- 2-file cycle: `crates/fetcher/src/lib.rs -> crates/fetcher/src/one_pace.rs -> crates/fetcher/src/lib.rs`
- 2-file cycle: `crates/fetcher/src/lib.rs -> crates/fetcher/src/torrent.rs -> crates/fetcher/src/lib.rs`
- 2-file cycle: `crates/matcher/src/lib.rs -> crates/matcher/src/probe.rs -> crates/matcher/src/lib.rs`
- 2-file cycle: `crates/matcher/src/matching.rs -> crates/matcher/src/matching/solver.rs -> crates/matcher/src/matching.rs`
- 2-file cycle: `crates/matcher/src/audio.rs -> crates/matcher/src/lib.rs -> crates/matcher/src/audio.rs`
- 2-file cycle: `crates/matcher/src/fingerprint.rs -> crates/matcher/src/fingerprint/cache.rs -> crates/matcher/src/fingerprint.rs`
- 3-file cycle: `crates/audio-engine/src/media.rs -> crates/audio-engine/src/media/pcm.rs -> crates/audio-engine/src/media/cache.rs -> crates/audio-engine/src/media.rs`
- 3-file cycle: `crates/fetcher/src/donor.rs -> crates/fetcher/src/torrent.rs -> crates/fetcher/src/lib.rs -> crates/fetcher/src/donor.rs`
- 3-file cycle: `crates/fetcher/src/lib.rs -> crates/fetcher/src/media_cache.rs -> crates/fetcher/src/torrent.rs -> crates/fetcher/src/lib.rs`
- 3-file cycle: `crates/fetcher/src/lib.rs -> crates/fetcher/src/torrent.rs -> crates/fetcher/src/one_pace.rs -> crates/fetcher/src/lib.rs`
- 3-file cycle: `crates/matcher/src/audio.rs -> crates/matcher/src/probe.rs -> crates/matcher/src/lib.rs -> crates/matcher/src/audio.rs`
- 4-file cycle: `crates/fetcher/src/donor.rs -> crates/fetcher/src/torrent.rs -> crates/fetcher/src/lib.rs -> crates/fetcher/src/media_cache.rs -> crates/fetcher/src/donor.rs`
- 4-file cycle: `crates/fetcher/src/donor.rs -> crates/fetcher/src/torrent.rs -> crates/fetcher/src/one_pace.rs -> crates/fetcher/src/lib.rs -> crates/fetcher/src/donor.rs`
- 4-file cycle: `crates/fetcher/src/lib.rs -> crates/fetcher/src/media_cache.rs -> crates/fetcher/src/torrent.rs -> crates/fetcher/src/one_pace.rs -> crates/fetcher/src/lib.rs`
- 5-file cycle: `crates/fetcher/src/donor.rs -> crates/fetcher/src/torrent.rs -> crates/fetcher/src/one_pace.rs -> crates/fetcher/src/lib.rs -> crates/fetcher/src/media_cache.rs -> crates/fetcher/src/donor.rs`

## Hyperedges (group relationships)
- **Kim Vocal 2 first-use download workflow** — crates_audio_engine_readme_isolated_clip_job, crates_audio_engine_readme_kim_vocal_2, crates_audio_engine_readme_kimberleyjensen, crates_audio_engine_readme_sha256_verification, crates_audio_engine_readme_fp16_weight_cache, crates_audio_engine_readme_kim_vocal_2_weights_url [EXTRACTED 1.00]
- **Local separation execution stack** — crates_audio_engine_readme_local_separation, crates_audio_engine_readme_onnx_runtime, crates_audio_engine_readme_directml, crates_audio_engine_readme_fp32_inference, crates_audio_engine_readme_execution_providers [EXTRACTED 1.00]
- **Native Playback Playback Controls** — apps_desktop_readme_native_playback, apps_desktop_readme_tauri_player, apps_desktop_readme_playback_speed_pitch_correction, apps_desktop_readme_stereo_ab [EXTRACTED 1.00]
- **QA Editor Edit and Rebuild Flow** — apps_desktop_readme_qa_editor, apps_desktop_readme_edl_json, apps_desktop_readme_qa_video_reel, apps_desktop_readme_risky_cut_markers [EXTRACTED 1.00]
- **Workspace Catalog Sync Flow** — apps_desktop_readme_workspace, apps_desktop_readme_onepace_db, apps_desktop_readme_episode_catalog, apps_desktop_readme_sync_catalog, apps_desktop_readme_episodes_override_json [EXTRACTED 1.00]

## Communities (102 total, 9 thin omitted)

### Community 0 - "Desktop entrypoint & job bridge"
Cohesion: 0.05
Nodes (64): AB_FILES, AB_MS, Accepted, apply_runtime_settings(), build_windows(), calibrate(), InsufficientSamples, InUse (+56 more)

### Community 1 - "audio.rs"
Cohesion: 0.17
Nodes (23): analyze(), audio_output(), audio_stream(), AudioSelection, classify(), correlate(), correlated_japanese(), DonorAudioTrack (+15 more)

### Community 2 - "QA contact sheet & drawing"
Cohesion: 0.11
Nodes (31): active_settings(), check_tool_binary(), DEFAULT_SETTINGS_FILE, detect_runtime_paths(), get_app_settings(), GLOBAL_PATHS, global_store(), InferenceProbeStatus (+23 more)

### Community 3 - "Matcher audio & probe analysis"
Cohesion: 0.07
Nodes (45): cached_model(), RECEIPT, CacheLease, CleanupOutcome, InUse, Missing, Removed, directory_exists() (+37 more)

### Community 4 - "Media cache leasing"
Cohesion: 0.11
Nodes (20): Api, ClientMessage, EndFile, Event, explicit_library_reports_missing_dir_candidates_cleanly(), explicit_library_resolves_file_inside_directory_before_loading(), glob_prefix_dirs(), Handle (+12 more)

### Community 5 - "voice_mix.rs"
Cohesion: 0.09
Nodes (27): apply_gain_and_limit(), audio_input(), Clip, extract_pcm(), FRAMES_PER_MS, OwnedClip, PieceTask, soft_limit() (+19 more)

### Community 6 - "Fingerprint extraction & cache"
Cohesion: 0.07
Nodes (29): commit_part(), contains_ass(), DownloadError, ChecksumMismatch, InvalidDestination, Io, MissingVideo, NoReleases (+21 more)

### Community 7 - "Vocal separation & signal models"
Cohesion: 0.06
Nodes (34): active_inference_provider(), active_provider_store(), BINS, FFT, has_cuda_runtime(), has_directml_runtime(), HOP, infer() (+26 more)

### Community 8 - "Storage repository API"
Cohesion: 0.08
Nodes (33): apply_cut_nudge(), base64_encodes_unpadded_and_padded_chunks(), build_cut_views(), build_markers(), build_timeline_spans(), cut_nudge_updates_destination_and_donor_edges_within_500ms_bounds(), CutBoundaryView, CutNudge (+25 more)

### Community 9 - "Audio assembly & layering"
Cohesion: 0.07
Nodes (27): parse_job_id(), Action, Cancel, Enqueue, Pause, Reprioritize, Resume, Status (+19 more)

### Community 10 - "Safe audio cut assessment"
Cohesion: 0.11
Nodes (18): MediaTools, JobLeases, LocalRunner, nonempty_regular_file(), persist_manifest(), report_step_progress(), TransferLog, write_download_checkpoint() (+10 more)

### Community 11 - "Audio engine timing & API"
Cohesion: 0.06
Nodes (33): Cursor, decode(), decodes_existing_tracing_logs(), DEFAULT_LINES, Fields, FILE, follows_late_creation_partial_lines_rotation_and_truncation(), history() (+25 more)

### Community 12 - "PCM & media cache"
Cohesion: 0.10
Nodes (31): audio_options(), audit(), AuditArgs, build_audio(), BuildAudioArgs, calibrate(), CalibrateArgs, Cli (+23 more)

### Community 13 - "Desktop timeline model"
Cohesion: 0.08
Nodes (22): PipelineError, AudioNotReady, CpuLimit, Database, DeleteActiveJob, EmptyBatch, InvalidControl, Io (+14 more)

### Community 14 - "Donor catalog download"
Cohesion: 0.15
Nodes (31): cached_power(), CalibrationError, InvalidDrift, InvalidEdl, Io, Json, Tool, Track (+23 more)

### Community 15 - "Audio & QA tests"
Cohesion: 0.11
Nodes (36): audio(), auto_l_cut_triggers_only_when_jp_speech_after_cut_is_quiet(), auto_rate_stretch_fits_speech_overhang_and_isolates_single_track(), AUTO_STRETCH_MIN, contiguous_donor_split_accepts_isolated_l_cut_at_unit_tempo(), CutAssessment, DEFAULT_AUTO_STRETCH_MAX, DEFAULT_LCUT_MAX_MS (+28 more)

### Community 16 - "README docs & concepts"
Cohesion: 0.09
Nodes (21): ClipWaveform, drawPeaks(), dstDurationPx(), formatClock(), indexIntervals(), lowerBound(), overlappingSubtitle(), TimelineDock() (+13 more)

### Community 17 - "Windows process control"
Cohesion: 0.09
Nodes (23): AudioKey, Cache, FileVersion, Tool, INTEGRATED, analysis_workers(), ASSEMBLY_RATE, clear_episode_caches() (+15 more)

### Community 18 - "fetcher/src/lib.rs"
Cohesion: 0.05
Nodes (49): ani_media_and_shachiburi_share_catalog_and_torznab_aliases(), ATTEMPTS, compact_ranges(), DEFAULT_CATALOG_URL, EpisodeRange, EpisodeRegistry, invalid_ranges(), metadata_client() (+41 more)

### Community 19 - "Desktop player UI & dependencies"
Cohesion: 0.07
Nodes (37): OnePace Sync Player HTML page, /src/player.tsx module entry, Browser Preview, donor_ru_stream, edl.json, LIBCLANG_PATH, ONEPACE_LIBMPV_PATH, ONEPACE_SYNC_HOME (+29 more)

### Community 20 - "Desktop API & preview models"
Cohesion: 0.24
Nodes (7): checkpoint(), get(), QueuedJob, replace_issues(), Row, save_manifest_snapshot(), SELECT

### Community 21 - "Pipeline runner & leases"
Cohesion: 0.07
Nodes (4): check(), owned(), ProcessTree, resume_primary_thread()

### Community 22 - "Fetcher registry API"
Cohesion: 0.14
Nodes (34): EpisodeCatalogEntry, BatchArcPreview, clean_stem_for_parsing(), collect_video_files(), detect_studio_in_text(), extract_bracket_original_episodes(), fake_catalog(), find_catalog_arc() (+26 more)

### Community 23 - "Timeline dock interactions"
Cohesion: 0.10
Nodes (29): absolute(), capture(), CapturedFrame, ContactSheetOptions, FRAME_H, FRAME_W, grab_error(), GUTTER (+21 more)

### Community 24 - "Desktop dialogs & catalog UI"
Cohesion: 0.09
Nodes (20): dependencies, @fontsource-variable/manrope@^5.2.0, lucide-react@^0.468.0, react@^19.0.0, react-dom@^19.0.0, @tauri-apps/api@^2.0.0, AudioMode, Control (+12 more)

### Community 25 - "Job logs & debug events"
Cohesion: 0.12
Nodes (19): DonorCatalog, DonorError, CatalogHttp, CatalogJson, EmptyRemux, Fallback, InvalidScheme, Io (+11 more)

### Community 26 - "checkpoint.rs"
Cohesion: 0.16
Nodes (10): BatchArcEpisodeProgress, MANIFEST_CHECKPOINT_KEY, ManifestCheckpoint, snapshot(), JobStatus, QueueState, Cancelled, Finished (+2 more)

### Community 27 - "Desktop build dependencies"
Cohesion: 0.09
Nodes (28): extract_cached(), HEADER_BYTES, load_fingerprints(), MAGIC, read(), read_exact(), RECORD_BYTES, save() (+20 more)

### Community 28 - "Local transcription & chunks"
Cohesion: 0.10
Nodes (17): CLUSTER_GAP_FRAMES, Hit, MAX_BUCKET, MAX_HITS, MultiIndex, MultiIndex<'a>, Position, Row (+9 more)

### Community 29 - "Voice mix & calibration"
Cohesion: 0.10
Nodes (20): FinalVerdict, AutoApprove, Failed, NeedsReview, SELF_HEAL_METADATA_KEY, verdict_from_audit(), verdict_from_audit_with_min_score(), drain() (+12 more)

### Community 30 - "CLI job source options"
Cohesion: 0.28
Nodes (21): preview_batch_arc(), get_job_logs(), bridge(), BridgeResult, Dashboard, delete_job(), get_preview_timeline(), inspect_qa() (+13 more)

### Community 31 - "timeline-dock.tsx"
Cohesion: 0.05
Nodes (4): FLAG_CODES, PreviewSource, RISKY_CODES, TimelineDockProps

### Community 32 - "Player control surface"
Cohesion: 0.10
Nodes (26): devDependencies, tailwindcss@^4.0.0, @tailwindcss/vite@^4.0.0, @tauri-apps/cli@^2.0.0, @types/react@^19.0.0, @types/react-dom@^19.0.0, typescript@~5.9.0, vite@^7.0.0 (+18 more)

### Community 33 - "Player fallback & final MKV"
Cohesion: 0.10
Nodes (24): last_phrase_caption(), OFFSET_QA_FILE, SAMPLE_RATE, BASE_MODEL, BASE_MODEL_BYTES, base_pace(), CHUNK_MS, infer() (+16 more)

### Community 34 - "QA audit loudness & media"
Cohesion: 0.09
Nodes (16): CHRONOLOGICAL_ORDER, Episode, EPISODES_SELECT, Job, JobCheckpoint, JOBS_SELECT, MIGRATOR, Repository (+8 more)

### Community 35 - "Audio media probe types"
Cohesion: 0.10
Nodes (14): JobLog, active_tools(), groups_ffmpeg_progress_even_when_split_across_reads(), proxy_name(), run_if_proxy(), set_parent_death_signal(), StderrRelay, TOOLS (+6 more)

### Community 36 - "One Pace archive provider"
Cohesion: 0.14
Nodes (25): audit(), AuditError, Edl, Io, Json, Timeout, Tool, AuditOptions (+17 more)

### Community 37 - "Torrent download state"
Cohesion: 0.17
Nodes (18): AssemblyOptions, ffmpeg(), archival(), dump_attachments(), mobile_input(), mobile_output(), telegram(), video_needs_timestamp_repair() (+10 more)

### Community 38 - "Log tools & process stages"
Cohesion: 0.13
Nodes (23): EditableEdl, append_gap_markers(), build_stamp(), CACHE_FILE, clean_ass_text(), contains_ass_drawing(), DONOR_BUCKET_MS, DonorAudio (+15 more)

### Community 39 - "Pipeline worker tests"
Cohesion: 0.13
Nodes (27): CONTEXT_AFTER_MS, CONTEXT_BEFORE_MS, gap_fallback_handles_micro_gaps_and_sizes_min_split_before_phrase_split(), gap_fallback_overhang(), heal_incoming_cut(), heal_outgoing_cut(), heal_risky_cuts(), heal_risky_cuts_with_options() (+19 more)

### Community 40 - "QA audit checkpoints"
Cohesion: 0.23
Nodes (17): FrameFingerprint, bridge_diagonal_gaps(), DHASH_DISTANCE, diagonal_bridge(), donor_window(), DonorFrames, EDL_FILE, match_media() (+9 more)

### Community 41 - "Core types & final reports"
Cohesion: 0.15
Nodes (20): FallbackMedia, FallbackSubtitle, ffmpeg_command(), is_nonempty_file(), prepare(), prepare_remuxes_multi_audio_mkv_and_extracts_vtt(), probe_media(), ProbeChapter (+12 more)

### Community 42 - "fingerprint.rs"
Cohesion: 0.16
Nodes (8): dhash(), FILTER, FRAME_HEIGHT, luminance_variance(), MIN_ENTROPY, SHOWINFO, dhash_encodes_horizontal_differences_in_row_order(), entropy_masks_flat_or_nearly_flat_frames_before_normalization()

### Community 44 - "Pipeline queue & worker locks"
Cohesion: 0.31
Nodes (16): assign_overlap_isolation(), gain(), in_fade(), l_cut_tail_extends_voice_onto_ducked_japanese_bed_with_fade_out(), Layer, merged_overlaps(), mix_layers(), neighbor_layer_rms() (+8 more)

### Community 45 - "Pipeline job queue API"
Cohesion: 0.12
Nodes (13): IngestAudioMeta, IngestQaMeta, is_single_track_voice_over(), MAX_DELTA_MS, MAX_JUMP_LU, MAX_TRUE_PEAK_DBTP, QA_REEL_FILE, REPORT_FILE (+5 more)

### Community 46 - "Player mpv controls & markers"
Cohesion: 0.10
Nodes (15): disposition(), Filter, filters, JobRow(), stageNames, stageOrder, StageTrack(), waveform (+7 more)

### Community 47 - "Player controls & fullscreen"
Cohesion: 0.23
Nodes (21): path(), apply_edl_adjustments(), apply_edl_and_rebuild(), build_qa_view(), episode_title(), find_job(), get_player_timeline_data(), job_dir() (+13 more)

### Community 48 - "Episode runner & fetch stages"
Cohesion: 0.15
Nodes (6): AudioTracks, LABEL, MAX_SPEED, MIN_SPEED, PlayerSettings, stereo_graph()

### Community 49 - "Pipeline control commands"
Cohesion: 0.10
Nodes (20): app, security, windows, enable, scope, build, beforeBuildCommand, beforeDevCommand (+12 more)

### Community 50 - "Job console UI"
Cohesion: 0.26
Nodes (12): apply_cross_track_overlap(), apply_speech_recovery(), apply_speech_recovery_with_limits(), AudioSide, AudioWindow, DonorEdge<'a>, measure_speech_onset_lead(), measure_speech_overhang() (+4 more)

### Community 51 - "Donor transport & tests"
Cohesion: 0.07
Nodes (19): clamp_segment_tempo(), DEFAULT_DUCKING_DB, deserialize_tempo_factor(), FinalQaReport, MAX_SEGMENT_TEMPO, MIN_SEGMENT_TEMPO, PipelineError, InvalidInput (+11 more)

### Community 52 - "CLI run job stages"
Cohesion: 0.15
Nodes (13): Control, Audio, Chapter, ExitFullscreen, Fullscreen, Jump, Seek, Speed (+5 more)

### Community 53 - "Job log cursor & reader"
Cohesion: 0.11
Nodes (13): catalogArcs(), CatalogDialog(), CatalogSync, DeleteJobDialog(), Dialog(), QaDialog(), QueueDialog(), SyncCatalogButton() (+5 more)

### Community 54 - "Pipeline queue recovery API"
Cohesion: 0.18
Nodes (9): get_player_backend_status(), Inner, MarkerSeek, Player, player_attach(), PlayerBackendStatus, ReloadRestore, set_libmpv_path() (+1 more)

### Community 55 - "Pipeline stage runner"
Cohesion: 0.11
Nodes (13): PreviewBatchArcRequest, StartBatchArcPair, StartBatchArcRequest, TrackedBatch, TrackedEpisode, apply_tool_env(), BatchArcArgs, fetch_onepace() (+5 more)

### Community 56 - "DonorRelease"
Cohesion: 0.43
Nodes (4): read_local_donor_catalog(), read_local_donor_catalog(), DonorRelease, rank_releases()

### Community 57 - "runner.rs"
Cohesion: 0.07
Nodes (13): FILE, audit_timeline(), audit_timeline_counts_overlapping_matches_once(), DEFAULT_CATALOG_URL, desktop_neighbor_donors(), JobSourcesFile, ByEpisode, Direct (+5 more)

### Community 58 - "Pipeline batch enqueue"
Cohesion: 0.18
Nodes (14): displayTime(), Filter, filters, formatLine(), JobConsole(), copy(), download(), exportText() (+6 more)

### Community 59 - "probe.rs"
Cohesion: 0.21
Nodes (17): analyze_timing(), Disposition, elapsed_ticks(), ffprobe(), fraction(), inspect(), MediaProbe, MediaStream (+9 more)

### Community 60 - "CLI run job actions"
Cohesion: 0.23
Nodes (8): browse_dll_file(), browse_libmpv_path(), PlaybackState, player_control(), player_state(), require_player(), Session, Subtitle

### Community 61 - "pipeline/src/tests.rs"
Cohesion: 0.07
Nodes (31): DonorQuality, BdRip, Other, WebDl, check_fallback(), release(), stalled_torrent_falls_back_to_hls_and_remuxes_locally(), stalled_torrent_falls_back_to_http_and_remuxes_locally() (+23 more)

### Community 62 - "Fetcher behavior tests"
Cohesion: 0.19
Nodes (9): DonorStreams, AudioTrack, Language, Japanese, Other, Russian, Unknown, Media (+1 more)

### Community 63 - "Player controls & chapters"
Cohesion: 0.13
Nodes (14): FRAME_BYTES, FRAME_WIDTH, MatchError, ChangedFrames, Fingerprint, InUse, InvalidMinimum, InvalidTimeline (+6 more)

### Community 64 - "Desktop TypeScript config"
Cohesion: 0.19
Nodes (8): generate_cuts_contact_sheet(), BACKGROUND, canvas(), CUTS_CONTACT_SHEET_FILE, INK, MUTED, save(), validate()

### Community 65 - "Fetcher client & retries"
Cohesion: 0.15
Nodes (3): basename(), BatchArcDialog(), formatDuration()

### Community 66 - "Audio assembly tests"
Cohesion: 0.12
Nodes (10): Settings, Stage, .ALL, Audit, BuildAudio, Calibrate, Download, Ingest (+2 more)

### Community 67 - "media/cache.rs"
Cohesion: 0.13
Nodes (4): Cache<K, V>, CacheEntry, concurrent_requests_load_once_and_failed_entries_retry(), dynamic_budget_evicts_older_entries_over_memory_limit()

### Community 68 - "Job log records"
Cohesion: 0.17
Nodes (15): DirectML, DirectML.dll, Execution providers, FP16 weight cache, FP32 inference, Isolated clip job, Kim Vocal 2, Kim Vocal 2 weights on HuggingFace (+7 more)

### Community 69 - "matcher/src/lib.rs"
Cohesion: 0.18
Nodes (11): QaIssue, StageQa, ingest(), INGEST_QA_FILE, IngestError, InUse, Io, Json (+3 more)

### Community 70 - "Job status & QA types"
Cohesion: 0.33
Nodes (15): gap(), match_fingerprints(), MatchReport, report(), anchors_keep_static_scenes_on_one_diagonal_and_reject_short_matches(), assert_match(), bridges_a_three_second_black_span_and_leaves_longer_black_spans_as_gaps(), codes() (+7 more)

### Community 71 - "Torrent download errors"
Cohesion: 0.17
Nodes (13): MATCH_PLOT_FILE, shorten(), source_name(), GAP_SHADE, generate_match_plot(), LEGEND_COLS, legend_position(), LEGEND_ROW (+5 more)

### Community 72 - "build_status_snapshot"
Cohesion: 0.31
Nodes (7): BatchArcRunStatus, BatchArcState, build_status_snapshot(), cancel_batch_arc(), emit_if_tracked(), get_batch_arc_status(), start_batch_arc()

### Community 73 - "Core type conversion errors"
Cohesion: 0.33
Nodes (5): audits_real_mkv_builds_reel_and_replaces_sqlite_findings_on_retry(), matched(), merges_adjacent_gap_events_and_counts_uncovered_edl_time(), overlapping_multitrack_matches_count_full_coverage_without_false_gaps(), separates_minor_subtitle_overlaps_and_tolerates_voiceover_jumps()

### Community 74 - "Process tests & semantics"
Cohesion: 0.15
Nodes (12): compilerOptions, jsx, lib, module, moduleResolution, noEmit, noUnusedLocals, noUnusedParameters (+4 more)

### Community 75 - "assembly.rs"
Cohesion: 0.08
Nodes (37): assemble(), AssemblyOutput, AUTO_ISOLATE_TEMPO, bytes_to_f32(), donor_clip(), DonorTracks, FINAL_MKV_FILE, FRAME_BYTES (+29 more)

### Community 76 - "Workspace crate manifests"
Cohesion: 0.36
Nodes (4): Viewport, destroy(), position(), Surface

### Community 78 - "windows_runtime.rs"
Cohesion: 0.22
Nodes (6): CAPS, initialize(), load(), RUNTIME, RuntimeCapabilities, unpack()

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
Cohesion: 0.38
Nodes (3): contact_sheet_shows_both_sources_on_each_side_of_a_cut(), generates_match_plot_from_mock_edl(), matched()

### Community 83 - "refine_cuts_with_fixed_boundaries"
Cohesion: 0.27
Nodes (10): alternating_multitrack_overlap_routes_zero_one_zero_on_rapid_dialogue(), DonorEdge, load_side(), reads_embedded_ass_and_srt_and_publishes_refinement(), refine_cuts(), refine_cuts_with_fixed_boundaries(), refine_edl_file(), SafeCutReport (+2 more)

### Community 84 - "Torrent selection & CRC"
Cohesion: 0.33
Nodes (6): CMake, CMAKE_GENERATOR, Ninja, Audio engine build and local models README, Visual Studio Build Tools, Windows SDK

### Community 85 - "path"
Cohesion: 0.28
Nodes (5): command(), DIR, MODE, preserves_bounded_stderr_on_success_and_failure(), timeout_and_cancel_stop_grandchildren()

### Community 86 - "AudioMode"
Cohesion: 0.38
Nodes (5): AudioMode, Japanese, Russian, StereoAb, player_prepare_fallback()

### Community 87 - "JobStatus"
Cohesion: 0.16
Nodes (11): JobStatus, AutoApprove, Failed, NeedsReview, Pending, Running, WaitUserTrack, AuditReport (+3 more)

### Community 88 - "EpisodeSelection"
Cohesion: 0.17
Nodes (10): Batch, BatchRequest, EpisodeSelection, Arc, Episodes, Control, Cancel, Pause (+2 more)

### Community 90 - "RiskReason"
Cohesion: 0.33
Nodes (6): CutIssue, CutIssueCode, RiskyCut, RiskReason, SpeechEnergyAtCut, SubtitleCollision

### Community 97 - "run_tool"
Cohesion: 0.60
Nodes (5): diagnostics(), run_tool(), fixture(), ingest_produces_qa_and_previews_for_untagged_avi_tracks(), watchdog_stops_a_slow_media_tool()

### Community 98 - "Player"
Cohesion: 0.50
Nodes (4): formatTime(), Player(), seekFromPlayer(), timelineSeek()

### Community 99 - "Language"
Cohesion: 0.40
Nodes (5): Language, Japanese, Other, Russian, Unknown

### Community 100 - ".prepare_local_batch"
Cohesion: 0.60
Nodes (3): LocalBatchPairSpec, PreparedBatchArc, write_job_sources_file()

### Community 101 - "Selection"
Cohesion: 0.67
Nodes (3): Selection, Arc, Episodes

## Knowledge Gaps
- **230 isolated node(s):** `Trace`, `Debug`, `Info`, `Warn`, `Error` (+225 more)
  These have ≤1 connection - possible missing edges or undocumented components. (Counts symbols only; 744 node(s) total have ≤1 connection when file, concept and rationale nodes are included.)
- **9 thin communities (<3 nodes) omitted from report** — run `graphify query` to explore isolated nodes.

## Suggested Questions
_Questions this graph is uniquely positioned to answer:_

- **Why does `Stage` connect `Audio assembly tests` to `Audio media probe types`, `Storage repository API`, `Audio assembly & layering`, `Safe audio cut assessment`, `Audio engine timing & API`, `pipeline/src/tests.rs`, `Desktop API & preview models`, `Fetcher registry API`, `Pipeline stage runner`, `runner.rs`, `checkpoint.rs`, `Voice mix & calibration`?**
  _High betweenness centrality (0.022) - this node is a cross-community bridge._
- **What connects `Trace`, `Debug`, `Info` to the rest of the system?**
  _230 weakly-connected nodes found - possible documentation gaps or missing edges._
- **Should `Desktop entrypoint & job bridge` be split into smaller, more focused modules?**
  _Cohesion score 0.053776079929473995 - nodes in this community are weakly interconnected._
- **Why does `CalibrationOptions` connect `Donor catalog download` to `Desktop entrypoint & job bridge`, `Player fallback & final MKV`, `One Pace archive provider`, `voice_mix.rs`, `Torrent download state`, `Log tools & process stages`, `Pipeline worker tests`, `assembly.rs`, `Pipeline queue & worker locks`, `Audio & QA tests`, `Windows process control`, `refine_cuts_with_fixed_boundaries`, `runner.rs`, `Fetcher behavior tests`?**
  _High betweenness centrality (0.021) - this node is a cross-community bridge._
- **Should `QA contact sheet & drawing` be split into smaller, more focused modules?**
  _Cohesion score 0.10638297872340426 - nodes in this community are weakly interconnected._
- **Why does `EdlSegment` connect `Pipeline worker tests` to `Desktop entrypoint & job bridge`, `Player fallback & final MKV`, `Torrent download state`, `Log tools & process stages`, `Job status & QA types`, `Storage repository API`, `QA audit checkpoints`, `Core type conversion errors`, `assembly.rs`, `Pipeline queue & worker locks`, `Player controls & fullscreen`, `Audio & QA tests`, `Job console UI`, `refine_cuts_with_fixed_boundaries`, `Donor transport & tests`, `Job source modes`, `Timeline dock interactions`?**
  _High betweenness centrality (0.019) - this node is a cross-community bridge._
- **Should `Matcher audio & probe analysis` be split into smaller, more focused modules?**
  _Cohesion score 0.0670807453416149 - nodes in this community are weakly interconnected._