# Graph Report - OnepaceApp  (2026-12-18)

## Corpus Check
- 132 files · ~161,263 words
- Verdict: corpus is large enough that graph structure adds value.
- Unclassified: 14 file(s) not represented in the graph (top: .dll 6, (none) 3, .toml 2)

## Summary
- 3158 nodes · 8261 edges · 124 communities (113 shown, 11 thin omitted)
- Extraction: 96% EXTRACTED · 4% INFERRED · 0% AMBIGUOUS · INFERRED: 350 edges (avg confidence: 0.77)
- Token cost: 0 input · 0 output

## Graph Freshness
- Built from commit: `a53ecbd1`
- Run `git rev-parse HEAD` and compare to check if the graph is stale.
- Run `graphify update .` after code changes (no API cost).

## Community Hubs (Navigation)
- Desktop QA Views & Markers
- safe_cut.rs
- App Settings Management
- Torrent Downloading
- assembly.rs
- ui-locale.tsx
- Timeline Dock API Types
- LocalRunner
- run_job.rs
- Donor URL Probing
- SQLite Storage Repository
- run_job.rs
- PipelineError
- PCM Cache & Stereo Audio
- src-tauri/src/main.rs
- mpv.rs
- Timeline Dock Rendering
- Edl
- Episode Catalog Fetching
- Desktop Package Dependencies
- Voice Mixing & PCM Extraction
- Kodik & Site Adapters
- queue.rs
- Donor Resolution
- Media QA Auditing
- Frame Fingerprint Extraction
- Arc Pairing & Catalog
- Player Timeline Data
- Process Tree Management
- StudioAdapter
- audio-engine/src/lib.rs
- Donor Release Downloads
- Fingerprint Matching
- Player & QA Inspector
- job-console.tsx
- transcription.rs
- contact_sheet.rs
- Fingerprint Search Solver
- leveling.rs
- Tauri Configuration
- CLI Command Dispatch
- MatchError
- match_plot.rs
- vocal_separation.rs
- Audio Engine Build Docs
- pathbuf
- Desktop Features Overview
- donor_check.rs
- core-types/src/lib.rs
- One Pace Release Archives
- media_cache_tests.rs
- job_logs.rs
- mod.rs
- fs
- ResolvedCandidate
- CalibrationError
- src-tauri/src/batch_arc.rs
- FFmpeg Fallback Media
- media_cache.rs
- main.tsx
- EpisodeCatalogEntry
- Layered Audio Mixing
- refine_boundary_with_recovery_bounds
- Windows Release Workflow
- pipeline/src/lib.rs
- Donor Resolver Tests
- Donor Recovery Dialog
- Job Log & Media Tools
- RunScope
- Timeline Audio Playback
- Donor Catalog Templates
- Системные требования и установка
- fetcher/src/tests.rs
- path
- Process Execution Streaming
- Russian Project README
- CLI Batch Arc Runner
- context
- StageOutcome
- Audio Assembly Tests
- Media Language Selection
- qa-auditor/src/lib.rs
- Model Loading & Quantization
- Api
- Project Features Overview
- Mpv
- audit.rs
- pipeline/src/tests.rs
- DubStudio Release Matching
- Matching Test Suite
- settings-dialog.tsx
- Stage Progress Events
- Player Control Events
- TypeScript Configuration
- generate_match_plot
- LIBCLANG_PATH
- Core Types Tests
- Cache<K, V>
- pick_native
- Action
- models.rs
- Update
- run_audit_with_settings
- VisualDebugError
- storage/src/tests.rs
- Automatic GPU builds
- Control
- queue_batch
- btreemap
- Rust Workspace Crates
- Windows GPU Build Script
- command
- RiskReason
- Troubleshooting README
- isolated clip job
- Desktop HTML Entry Points
- Agent Rules & Graphify
- Linux GPU Build Script
- App Icon Assets
- Telegram Bridge

## God Nodes (most connected - your core abstractions)
1. `CalibrationError` - 79 edges
2. `CalibrationOptions` - 72 edges
3. `Edl` - 68 edges
4. `Dashboard` - 67 edges
5. `PipelineError` - 58 edges
6. `EdlSegment` - 57 edges
7. `QueuedJob` - 57 edges
8. `Audio engine build and local models README` - 52 edges
9. `Repository` - 50 edges
10. `BridgeResult` - 48 edges

## Surprising Connections (you probably didn't know these)
- `Десктопный таймлайн-редактор (`apps/desktop`)` --references--> `TimelineAudio`  [INFERRED]
  README.md → apps/desktop/src/timeline-audio.ts
- `preview_clip_nudge_and_trim_render_a_single_clean_stereo_signal()` --calls--> `render_edl_preview_slice_details()`  [INFERRED]
  apps/desktop/src-tauri/src/timeline.rs → crates/audio-engine/src/assembly.rs
- `preview_edl_edit()` --calls--> `render_edl_preview_slice_leveled()`  [INFERRED]
  apps/desktop/src-tauri/src/main.rs → crates/audio-engine/src/assembly.rs
- `attach_local_donor()` --calls--> `studio_slug()`  [INFERRED]
  apps/desktop/src-tauri/src/main.rs → crates/audio-engine/src/donor_resolver.rs
- `attach_local_donor()` --calls--> `validate_media_ffprobe()`  [INFERRED]
  apps/desktop/src-tauri/src/main.rs → crates/audio-engine/src/donor_resolver.rs

## Import Cycles
- 1-file cycle: `crates/pipeline/src/queue.rs -> crates/pipeline/src/queue.rs`
- 2-file cycle: `crates/audio-engine/src/assembly.rs -> crates/audio-engine/src/assembly/leveling.rs -> crates/audio-engine/src/assembly.rs`
- 2-file cycle: `crates/audio-engine/src/media.rs -> crates/audio-engine/src/media/cache.rs -> crates/audio-engine/src/media.rs`
- 2-file cycle: `crates/audio-engine/src/media.rs -> crates/audio-engine/src/media/pcm.rs -> crates/audio-engine/src/media.rs`
- 2-file cycle: `crates/audio-engine/src/donor_resolver.rs -> crates/audio-engine/src/donor_resolver/url_extractor.rs -> crates/audio-engine/src/donor_resolver.rs`
- 2-file cycle: `crates/fetcher/src/lib.rs -> crates/fetcher/src/torrent.rs -> crates/fetcher/src/lib.rs`
- 2-file cycle: `crates/fetcher/src/lib.rs -> crates/fetcher/src/one_pace.rs -> crates/fetcher/src/lib.rs`
- 2-file cycle: `crates/qa-auditor/src/contact_sheet.rs -> crates/qa-auditor/src/lib.rs -> crates/qa-auditor/src/contact_sheet.rs`
- 2-file cycle: `crates/qa-auditor/src/lib.rs -> crates/qa-auditor/src/match_plot.rs -> crates/qa-auditor/src/lib.rs`
- 2-file cycle: `crates/pipeline/src/checkpoint.rs -> crates/pipeline/src/lib.rs -> crates/pipeline/src/checkpoint.rs`
- 2-file cycle: `crates/matcher/src/matching.rs -> crates/matcher/src/matching/solver.rs -> crates/matcher/src/matching.rs`
- 2-file cycle: `crates/pipeline/src/housekeeping.rs -> crates/pipeline/src/lib.rs -> crates/pipeline/src/housekeeping.rs`
- 2-file cycle: `crates/matcher/src/audio.rs -> crates/matcher/src/lib.rs -> crates/matcher/src/audio.rs`
- 2-file cycle: `crates/matcher/src/lib.rs -> crates/matcher/src/probe.rs -> crates/matcher/src/lib.rs`
- 2-file cycle: `crates/matcher/src/fingerprint.rs -> crates/matcher/src/fingerprint/cache.rs -> crates/matcher/src/fingerprint.rs`
- 2-file cycle: `apps/desktop/src/dialogs.tsx -> apps/desktop/src/recovery-dialog.tsx -> apps/desktop/src/dialogs.tsx`
- 3-file cycle: `crates/audio-engine/src/media.rs -> crates/audio-engine/src/media/pcm.rs -> crates/audio-engine/src/media/cache.rs -> crates/audio-engine/src/media.rs`
- 3-file cycle: `crates/audio-engine/src/donor_resolver.rs -> crates/audio-engine/src/donor_resolver/url_extractor.rs -> crates/audio-engine/src/donor_resolver/catalog.rs -> crates/audio-engine/src/donor_resolver.rs`
- 3-file cycle: `crates/audio-engine/src/donor_resolver.rs -> crates/audio-engine/src/donor_resolver/url_extractor.rs -> crates/audio-engine/src/donor_resolver/adapters.rs -> crates/audio-engine/src/donor_resolver.rs`
- 3-file cycle: `crates/fetcher/src/donor.rs -> crates/fetcher/src/torrent.rs -> crates/fetcher/src/lib.rs -> crates/fetcher/src/donor.rs`

## Hyperedges (group relationships)
- **GPU build runtime stack** — crates_audio_engine_readme_directml, crates_audio_engine_readme_onnx_runtime, crates_audio_engine_readme_vulkan_sdk, crates_audio_engine_readme_whisper [EXTRACTED 1.00]
- **Windows build toolchain** — crates_audio_engine_readme_visual_studio_build_tools, crates_audio_engine_readme_windows_sdk, crates_audio_engine_readme_cmake, crates_audio_engine_readme_msvc_toolchain [EXTRACTED 1.00]
- **Native Playback Playback Controls** — apps_desktop_readme_native_playback, apps_desktop_readme_tauri_player, apps_desktop_readme_playback_speed_pitch_correction, apps_desktop_readme_stereo_ab [EXTRACTED 1.00]
- **QA Editor Edit and Rebuild Flow** — apps_desktop_readme_qa_editor, apps_desktop_readme_edl_json, apps_desktop_readme_qa_video_reel, apps_desktop_readme_risky_cut_markers [EXTRACTED 1.00]
- **Workspace Catalog Sync Flow** — apps_desktop_readme_workspace, apps_desktop_readme_onepace_db, apps_desktop_readme_episode_catalog, apps_desktop_readme_sync_catalog, apps_desktop_readme_episodes_override_json [EXTRACTED 1.00]
- **Desktop Timeline Editing Flow** — readme_desktop_editor, readme_timeline_editor, readme_libmpv_player, readme_jp_env, readme_whisper, readme_mdx_net [INFERRED 0.85]

## Communities (124 total, 11 thin omitted)

### Community 0 - "Desktop QA Views & Markers"
Cohesion: 0.13
Nodes (53): get_job_logs(), history(), path(), watch_job_logs(), apply_edl_adjustments(), apply_edl_and_rebuild(), attach_local_donor(), attach_url_donor() (+45 more)

### Community 1 - "safe_cut.rs"
Cohesion: 0.10
Nodes (37): alternating_multitrack_overlap_routes_zero_one_zero_on_rapid_dialogue(), audio(), auto_l_cut_triggers_only_when_jp_speech_after_cut_is_quiet(), auto_rate_stretch_fits_speech_overhang_and_isolates_single_track(), AUTO_STRETCH_MIN, contiguous_donor_split_accepts_isolated_l_cut_at_unit_tempo(), DEFAULT_AUTO_STRETCH_MAX, DEFAULT_LCUT_MAX_MS (+29 more)

### Community 2 - "App Settings Management"
Cohesion: 0.10
Nodes (29): check_required_models(), check_tool_binary(), DEFAULT_SETTINGS_FILE, detect_runtime_paths(), download_required_models(), get_app_settings(), GLOBAL_PATHS, global_store() (+21 more)

### Community 3 - "Torrent Downloading"
Cohesion: 0.07
Nodes (29): commit_part(), contains_ass(), DownloadError, ChecksumMismatch, InvalidDestination, Io, MissingVideo, NoReleases (+21 more)

### Community 4 - "assembly.rs"
Cohesion: 0.09
Nodes (45): assemble(), assemble_inner(), assemble_leveled(), assemble_timeline(), AssemblyOptions, AssemblyOutput, donor_clip(), DonorTracks (+37 more)

### Community 5 - "ui-locale.tsx"
Cohesion: 0.14
Nodes (4): basename(), BatchArcDialog(), formatDuration(), stageDisplayName()

### Community 6 - "Timeline Dock API Types"
Cohesion: 0.04
Nodes (6): FLAG_CODES, MultiresolutionWaveform, PreviewSource, RISKY_CODES, TimelineDockProps, TimelineProgress

### Community 7 - "LocalRunner"
Cohesion: 0.16
Nodes (6): desktop_neighbor_donors(), item_job_id(), item_studio_fallback(), LocalRunner, nonempty_regular_file(), TransferLog

### Community 8 - "run_job.rs"
Cohesion: 0.05
Nodes (17): audit_timeline(), audit_timeline_counts_overlapping_matches_once(), DEFAULT_CATALOG_URL, DesktopTorrentHook, JobLeases, JobSourcesFile, ByEpisode, Direct (+9 more)

### Community 9 - "Donor URL Probing"
Cohesion: 0.14
Nodes (33): html_parser_extracts_video_source_m3u8_and_iframes(), analyze_html_players(), classify_content_type(), DEFAULT_BROWSER_UA, detect_block_reason(), detect_russian_or_studio_label(), DonorHttpOptions, DonorUrlProbeResult (+25 more)

### Community 10 - "SQLite Storage Repository"
Cohesion: 0.08
Nodes (17): Json, CHRONOLOGICAL_ORDER, Episode, EPISODES_SELECT, Job, JobCheckpoint, JOBS_SELECT, MIGRATOR (+9 more)

### Community 11 - "run_job.rs"
Cohesion: 0.10
Nodes (21): apply_settings_env(), read_optional_json(), write_manifest(), download_fetches_sources_propagates_progress_and_holds_donor_lease_until_finish(), download_uses_job_directory_sources_json_when_present(), FetcherConfig, JobSourcesFile, ByEpisode (+13 more)

### Community 12 - "PipelineError"
Cohesion: 0.07
Nodes (20): Batch, PipelineError, AudioNotReady, CpuLimit, Database, DeleteActiveJob, EmptyBatch, InvalidControl (+12 more)

### Community 13 - "PCM Cache & Stereo Audio"
Cohesion: 0.06
Nodes (27): clear_leveled_caches(), SOURCE_HASHES, AudioKey, Cache, CacheEntry, FileVersion, Tool, INTEGRATED (+19 more)

### Community 14 - "src-tauri/src/main.rs"
Cohesion: 0.06
Nodes (47): apply_cut_nudge(), base64_encodes_unpadded_and_padded_chunks(), build_cut_views(), build_markers(), build_timeline_spans(), canonicalize_for_explorer(), cut_nudge_updates_destination_and_donor_edges_within_500ms_bounds(), CutBoundaryView (+39 more)

### Community 15 - "mpv.rs"
Cohesion: 0.29
Nodes (8): explicit_library_reports_missing_dir_candidates_cleanly(), explicit_library_resolves_file_inside_directory_before_loading(), glob_prefix_dirs(), load_library(), open_explicit_library(), open_library(), windows_candidate_files(), windows_candidate_files_include_standard_install_roots_and_dll_names()

### Community 16 - "Timeline Dock Rendering"
Cohesion: 0.07
Nodes (33): audioSignature(), ClipWaveform, cutPairs(), drawPeaks(), dstDurationPx(), formatClock(), indexIntervals(), lowerBound() (+25 more)

### Community 17 - "Edl"
Cohesion: 0.15
Nodes (25): cached_power(), CONTEXT_AFTER_MS, CONTEXT_BEFORE_MS, gap_fallback_handles_micro_gaps_and_sizes_min_split_before_phrase_split(), gap_fallback_overhang(), heal_incoming_cut(), heal_outgoing_cut(), HealingOptions (+17 more)

### Community 18 - "Episode Catalog Fetching"
Cohesion: 0.12
Nodes (20): ATTEMPTS, compact_ranges(), DEFAULT_CATALOG_URL, EpisodeRange, EpisodeRegistry, invalid_ranges(), metadata_client(), parse_numbers() (+12 more)

### Community 19 - "Desktop Package Dependencies"
Cohesion: 0.07
Nodes (38): dependencies, @fontsource-variable/manrope@^5.2.0, lucide-react@^0.468.0, react@^19.0.0, react-dom@^19.0.0, @tauri-apps/api@^2.0.0, devDependencies, tailwindcss@^4.0.0 (+30 more)

### Community 20 - "Voice Mixing & PCM Extraction"
Cohesion: 0.14
Nodes (28): apply_gain_and_limit(), bytes_to_f32(), Clip, extract_pcm(), read_tempo_cache(), render_tempo_pcm(), RenderDsp, soft_limit() (+20 more)

### Community 21 - "Kodik & Site Adapters"
Cohesion: 0.08
Nodes (33): ANIDUB_SEARCH_URL, ANILIBERTY_SEARCH_URL, AniLibertyCatalog, AniLibertyEpisode, AniLibertyReleaseDetail, AniLibertyReleaseSummary, AniLibertyTorrent, ANIMESPIRIT_MAIN_URL (+25 more)

### Community 22 - "queue.rs"
Cohesion: 0.17
Nodes (8): checkpoint(), get(), Queue, QueuedJob, replace_issues(), Row, save_manifest_snapshot(), SELECT

### Community 23 - "Donor Resolution"
Cohesion: 0.11
Nodes (17): cache_candidate_paths(), canonical_studio_key(), format_placeholder(), DonorResolver, DonorResolverConfig, DonorResolveRequest, DonorTransferProgress, MediaValidation (+9 more)

### Community 24 - "Media QA Auditing"
Cohesion: 0.14
Nodes (25): QaIssue, AuditError, Edl, Io, Json, Timeout, Tool, AuditOptions (+17 more)

### Community 25 - "Frame Fingerprint Extraction"
Cohesion: 0.12
Nodes (26): extract_cached(), HEADER_BYTES, load_fingerprints(), MAGIC, read(), read_exact(), RECORD_BYTES, save() (+18 more)

### Community 26 - "Arc Pairing & Catalog"
Cohesion: 0.13
Nodes (35): BatchArcPreview, clean_stem_for_parsing(), collect_video_files(), detect_studio_in_text(), extract_bracket_original_episodes(), fake_catalog(), find_catalog_arc(), IGNORED_OUTPUT_NAMES (+27 more)

### Community 27 - "Player Timeline Data"
Cohesion: 0.09
Nodes (27): EditableEdl, append_gap_markers(), build_stamp(), CACHE_FILE, clean_ass_text(), contains_ass_drawing(), DONOR_BUCKET_MS, DonorAudio (+19 more)

### Community 28 - "Process Tree Management"
Cohesion: 0.08
Nodes (4): check(), owned(), ProcessTree, resume_primary_thread()

### Community 29 - "StudioAdapter"
Cohesion: 0.06
Nodes (12): AniDubAdapter, AniLibertyAdapter, AniLibertyEpisodeEntry, AnimeSpiritAdapter, default_adapters(), JamClubAdapter, OprusSiteAdapter, StudioAdapter (+4 more)

### Community 30 - "audio-engine/src/lib.rs"
Cohesion: 0.05
Nodes (60): preview_clip_nudge_and_trim_render_a_single_clean_stereo_signal(), AB_FILES, AB_MS, Accepted, apply_runtime_settings(), build_windows(), CalibrationReport, candidate_windows() (+52 more)

### Community 31 - "Donor Release Downloads"
Cohesion: 0.10
Nodes (23): DonorCatalog, DonorError, CatalogHttp, CatalogJson, EmptyRemux, Fallback, InvalidScheme, Io (+15 more)

### Community 32 - "Fingerprint Matching"
Cohesion: 0.23
Nodes (21): bridge_diagonal_gaps(), DHASH_DISTANCE, diagonal_bridge(), donor_window(), DonorFrames, EDL_FILE, match_fingerprints(), match_media() (+13 more)

### Community 33 - "Player & QA Inspector"
Cohesion: 0.08
Nodes (18): AudioMode, Control, FallbackMedia, FallbackSubtitle, formatTime(), native, PlaybackState, Player() (+10 more)

### Community 34 - "job-console.tsx"
Cohesion: 0.18
Nodes (13): displayTime(), Filter, filters, formatLine(), JobConsole(), copy(), download(), exportText() (+5 more)

### Community 35 - "transcription.rs"
Cohesion: 0.11
Nodes (20): last_phrase_caption(), OFFSET_QA_FILE, BASE_MODEL, BASE_MODEL_BYTES, base_pace(), cached_model(), CHUNK_MS, ensure_model_with_progress() (+12 more)

### Community 36 - "contact_sheet.rs"
Cohesion: 0.10
Nodes (29): capture(), CapturedFrame, ContactSheetOptions, FRAME_H, FRAME_W, grab_error(), GUTTER, HEADER (+21 more)

### Community 37 - "Fingerprint Search Solver"
Cohesion: 0.10
Nodes (15): CLUSTER_GAP_FRAMES, Hit, MAX_BUCKET, MAX_HITS, MultiIndex, MultiIndex<'a>, Position, Row (+7 more)

### Community 38 - "leveling.rs"
Cohesion: 0.09
Nodes (30): audio_input(), ffmpeg(), FRAMES_PER_MS, apply_and_cache_clip(), clear_leveled_caches(), clip_leveling_key(), CONTENT_HASH_CHUNK, copy_f32_to_le_bytes() (+22 more)

### Community 39 - "Tauri Configuration"
Cohesion: 0.06
Nodes (30): app, security, windows, enable, scope, build, beforeBuildCommand, beforeDevCommand (+22 more)

### Community 40 - "CLI Command Dispatch"
Cohesion: 0.07
Nodes (34): validate_studio(), audio_engine::assembly::Leveling, audio_options(), audit(), AuditArgs, build_audio(), BuildAudioArgs, calibrate() (+26 more)

### Community 41 - "MatchError"
Cohesion: 0.22
Nodes (9): MatchError, ChangedFrames, Fingerprint, InUse, InvalidMinimum, InvalidTimeline, Io, Json (+1 more)

### Community 42 - "match_plot.rs"
Cohesion: 0.14
Nodes (11): EdlSegmentKind, Gap, Match, MATCH_PLOT_FILE, GAP_SHADE, LEGEND_COLS, LEGEND_ROW, LOW_CONFIDENCE (+3 more)

### Community 43 - "vocal_separation.rs"
Cohesion: 0.09
Nodes (23): active_inference_provider(), active_provider_store(), BINS, download(), download_with_progress(), FFT, has_cuda_runtime(), has_directml_runtime() (+15 more)

### Community 44 - "Audio Engine Build Docs"
Cohesion: 0.12
Nodes (29): Audio engine build and local models README, apps/desktop, CMake, CMAKE_GENERATOR, CPU DLL network cache, ONNX CPU fallback, Desktop development with C++ workload, DirectML 1.15.4 (+21 more)

### Community 45 - "pathbuf"
Cohesion: 0.07
Nodes (59): analyze(), audio_output(), audio_stream(), AudioSelection, classify(), correlate(), correlated_japanese(), DonorAudioTrack (+51 more)

### Community 46 - "Desktop Features Overview"
Cohesion: 0.09
Nodes (28): Browser Preview, donor_ru_stream, edl.json, ONEPACE_LIBMPV_PATH, ONEPACE_SYNC_HOME, Episode Catalog, episodes_override.json, FFmpeg and ffprobe (+20 more)

### Community 47 - "donor_check.rs"
Cohesion: 0.10
Nodes (39): BatchDonorsSyncResult, check_all_missing_donors(), check_and_link_impel_down_donors_distinguishes_ready_missing_and_invalid(), check_job_donors(), check_job_donors_inner(), check_job_donors_with_paths(), DONOR_MEDIA_EXTENSIONS, DonorEpisodeCheck (+31 more)

### Community 48 - "core-types/src/lib.rs"
Cohesion: 0.08
Nodes (19): clamp_segment_tempo(), DEFAULT_DUCKING_DB, deserialize_tempo_factor(), FinalQaReport, MAX_SEGMENT_TEMPO, MIN_SEGMENT_TEMPO, PipelineError, InvalidInput (+11 more)

### Community 49 - "One Pace Release Archives"
Cohesion: 0.14
Nodes (18): ArchiveEntry, ArchiveFile, deduplicates_by_crc_and_keeps_distinct_files_in_a_batch(), DEFAULT_ARCHIVE_URL, nyaa_torrent_url(), OnePaceArchive, OnePaceProvider, OnePaceRelease (+10 more)

### Community 50 - "media_cache_tests.rs"
Cohesion: 0.18
Nodes (9): approve(), cleanup_rejects_a_job_directory_linked_outside_the_cache(), concurrent_and_reopened_managers_share_one_donor_per_episode_and_studio(), create_job(), donor_cleanup_can_only_remove_an_idle_entry_with_confirmed_upload(), job_cleanup_checks_the_approved_job_and_its_exact_upload(), RECEIPT, record_upload() (+1 more)

### Community 51 - "job_logs.rs"
Cohesion: 0.05
Nodes (31): Cursor, decode(), decodes_existing_tracing_logs(), DEFAULT_LINES, Fields, FILE, follows_late_creation_partial_lines_rotation_and_truncation(), HISTORY_BYTES (+23 more)

### Community 52 - "mod.rs"
Cohesion: 0.07
Nodes (38): AudioMode, Japanese, Russian, StereoAb, AudioTracks, browse_dll_file(), browse_libmpv_path(), Chapter (+30 more)

### Community 53 - "fs"
Cohesion: 0.10
Nodes (16): dhash(), FILTER, InvalidTimestamp, FRAME_BYTES, FRAME_HEIGHT, FRAME_WIDTH, luminance_variance(), MIN_ENTROPY (+8 more)

### Community 54 - "ResolvedCandidate"
Cohesion: 0.16
Nodes (13): attr_value(), extract_media_urls(), fetch_text(), KodikAdapter, KodikEpisodeRef, KodikTranslationMeta, parse_kodik_episode_options(), parse_kodik_translations() (+5 more)

### Community 55 - "CalibrationError"
Cohesion: 0.12
Nodes (44): heal_risky_cuts(), heal_risky_cuts_with_options(), calibrate(), CalibrationError, InsufficientSamples, InUse, InvalidDrift, InvalidEdl (+36 more)

### Community 56 - "src-tauri/src/batch_arc.rs"
Cohesion: 0.21
Nodes (15): BatchArcEpisodeProgress, BatchArcRunStatus, BatchArcState, build_status_snapshot(), cancel_batch_arc(), emit_if_tracked(), get_batch_arc_status(), preview_batch_arc() (+7 more)

### Community 57 - "FFmpeg Fallback Media"
Cohesion: 0.21
Nodes (15): FallbackMedia, FallbackSubtitle, ffmpeg_command(), is_nonempty_file(), prepare(), prepare_remuxes_multi_audio_mkv_and_extracts_vtt(), probe_media(), ProbeChapter (+7 more)

### Community 58 - "media_cache.rs"
Cohesion: 0.11
Nodes (34): RECEIPT, CleanupOutcome, InUse, Missing, Removed, directory_exists(), donor_key(), ensure_directory() (+26 more)

### Community 59 - "main.tsx"
Cohesion: 0.07
Nodes (25): catalogArcs(), CatalogDialog(), CatalogSync, DeleteJobDialog(), Dialog(), ModelOnboardingDialog(), QaDialog(), QueueDialog() (+17 more)

### Community 60 - "EpisodeCatalogEntry"
Cohesion: 0.29
Nodes (11): post_approve_housekeeping(), AppSettings, EpisodeCatalogEntry, human_output_paths(), link_or_copy_replace(), post_approve_housekeeping(), publish_job_outputs(), publish_job_outputs_formats_sanitized_arc_names_hardlinks_and_replaces() (+3 more)

### Community 61 - "Layered Audio Mixing"
Cohesion: 0.15
Nodes (26): apply_jp_envelope_to_samples(), AUTO_ISOLATE_TEMPO, assign_overlap_isolation(), eval_envelope_cursor(), gain(), in_fade(), l_cut_tail_extends_voice_onto_ducked_japanese_bed_with_fade_out(), Layer (+18 more)

### Community 62 - "refine_boundary_with_recovery_bounds"
Cohesion: 0.26
Nodes (12): apply_cross_track_overlap(), apply_speech_recovery(), apply_speech_recovery_with_limits(), AudioSide, AudioWindow, DonorEdge<'a>, measure_speech_onset_lead(), measure_speech_overhang() (+4 more)

### Community 63 - "Windows Release Workflow"
Cohesion: 0.09
Nodes (22): runs-on, steps, jobs, build-windows, name, on, push, workflow_dispatch (+14 more)

### Community 64 - "pipeline/src/lib.rs"
Cohesion: 0.09
Nodes (21): MANIFEST_CHECKPOINT_KEY, ManifestCheckpoint, snapshot(), BatchRequest, EpisodeSelection, Arc, Episodes, FinalVerdict (+13 more)

### Community 65 - "Donor Resolver Tests"
Cohesion: 0.10
Nodes (25): cp1251_to_utf8(), cache_target_path(), detect_single_untagged_donor_audio_stream(), ResolutionOrigin, AutoAdapter, Catalog, DirectUrl, LocalCache (+17 more)

### Community 66 - "Donor Recovery Dialog"
Cohesion: 0.13
Nodes (12): ACCEPTED_MEDIA_EXTS, DonorDialogTab, DonorRecoveryDialog(), handlePickForEpisode(), handleRecoveryResult(), DonorRecoveryPanel(), episodeBadgeText(), formatBytes() (+4 more)

### Community 67 - "Job Log & Media Tools"
Cohesion: 0.17
Nodes (9): JobLog, active_tools(), groups_ffmpeg_progress_even_when_split_across_reads(), MediaTools, proxy_name(), run_if_proxy(), set_parent_death_signal(), StderrRelay (+1 more)

### Community 68 - "RunScope"
Cohesion: 0.40
Nodes (4): RunScope, All, Batch, Job

### Community 69 - "Timeline Audio Playback"
Cohesion: 0.10
Nodes (7): LevelingCurve, resolveFallbackCurve(), TimelineAudio, WebAudioLeveler, buffer, init(), TestAudioContext

### Community 70 - "Donor Catalog Templates"
Cohesion: 0.14
Nodes (20): CatalogDocument, Array, Object, CatalogRule, default_quality(), expand_template(), load_catalog_candidates(), parse_catalog_bytes() (+12 more)

### Community 71 - "Системные требования и установка"
Cohesion: 0.33
Nodes (6): Базовые инструменты для сборки из исходников, Десктопный редактор, Модели, Портативная сборка и bootstrap, Системные требования и установка, Установка для конечных пользователей (Windows)

### Community 72 - "fetcher/src/tests.rs"
Cohesion: 0.10
Nodes (14): DonorTransport, Hls, Http, Torrent, check_fallback(), stalled_torrent_falls_back_to_hls_and_remuxes_locally(), stalled_torrent_falls_back_to_http_and_remuxes_locally(), catalog() (+6 more)

### Community 73 - "path"
Cohesion: 0.14
Nodes (9): command(), FILE, generate(), seconds(), command(), DIR, MODE, preserves_bounded_stderr_on_success_and_failure() (+1 more)

### Community 74 - "Process Execution Streaming"
Cohesion: 0.19
Nodes (12): drain(), ProcessError, Cancelled, Exit, Io, Timeout, ProcessOutput, render() (+4 more)

### Community 75 - "Russian Project README"
Cohesion: 0.12
Nodes (20): MIT License (Kirill Mel, 2026), CLI и пакетная обработка (`onepace-cli`), final.mkv output container, onepace-cli (headless Rust pipeline CLI), onepace.db (SQLite job queue and catalog state), OnePace Sync (OnePaceApp), Processing Pipeline (Download → Ingest → Match → Calibrate → BuildAudio → Audit → Upload), QA Verdicts (AutoApprove / NeedsReview) (+12 more)

### Community 76 - "CLI Batch Arc Runner"
Cohesion: 0.16
Nodes (11): apply_tool_env(), BatchArcArgs, export_completed(), ExportCompletedArgs, fetch_onepace(), FetchOnepaceArgs, load_app_settings(), print_summary_table() (+3 more)

### Community 77 - "context"
Cohesion: 0.17
Nodes (7): candidates(), CAPS, initialize(), load(), RUNTIME, RuntimeCapabilities, unpack()

### Community 78 - "StageOutcome"
Cohesion: 0.19
Nodes (6): DownloadStageHarness, StageError, StageOutcome, Advance, Finish, WaitUserTrack

### Community 79 - "Audio Assembly Tests"
Cohesion: 0.20
Nodes (12): join_piece(), join_piece_samples(), tempo_filters(), assembles_mixed_donors_and_japanese_gap_preserving_mkv_and_capping_mp4(), crossfade_overlaps_both_handles_without_losing_timeline_frames(), donor(), layered_preview_and_full_pcm_keep_both_voices_and_duck_the_bed(), matched() (+4 more)

### Community 80 - "Media Language Selection"
Cohesion: 0.14
Nodes (16): archival(), dump_attachments(), mobile_input(), mobile_output(), telegram(), video_needs_timestamp_repair(), DonorStreams, Attachment (+8 more)

### Community 81 - "qa-auditor/src/lib.rs"
Cohesion: 0.21
Nodes (4): BACKGROUND, CUTS_CONTACT_SHEET_FILE, INK, MUTED

### Community 82 - "Model Loading & Quantization"
Cohesion: 0.15
Nodes (15): bytes(), cached_model(), cached_model_with_progress(), Field, Fields, Fields<'a>, integer(), MODEL_FILE (+7 more)

### Community 83 - "Api"
Cohesion: 0.27
Nodes (4): Api, ClientMessage, EndFile, Event

### Community 84 - "Project Features Overview"
Cohesion: 0.15
Nodes (12): Node.js, onepace-cli, Desktop Timeline Editor (apps/desktop, Tauri v2), EDL (edl.json edit list), JP Env (JP volume automation keyframe curve), libmpv Video Backend (libmpv-2.dll with WebView2/HTML5 fallback), MDX-Net (Kim_Vocal_2 vocal isolation), Timeline Editor (separate A/V playback, multiscale waveforms, DSP/ML segment render) (+4 more)

### Community 86 - "audit.rs"
Cohesion: 0.07
Nodes (30): JobStatus, AutoApprove, Failed, NeedsReview, Pending, Running, WaitUserTrack, audit() (+22 more)

### Community 87 - "pipeline/src/tests.rs"
Cohesion: 0.22
Nodes (16): StageRunner, a_reopened_worker_retries_an_interrupted_stage(), active_pause_checkpoints_and_active_cancel_interrupts_the_stage(), batches_are_atomic_and_arc_is_in_episode_order(), BlockingStage, controls_and_wait_user_track_persist_across_manager_reopen(), deleting_a_job_is_scoped_to_its_queue_entry_and_rejects_active_work(), failed_stage_can_resume_from_the_last_committed_stage() (+8 more)

### Community 88 - "DubStudio Release Matching"
Cohesion: 0.23
Nodes (11): ani_media_and_shachiburi_share_catalog_and_torznab_aliases(), contains_keyword(), DEFAULT_DUB_STUDIOS, DubStudio, AniDub, AniLibria, AniMedia, Shachiburi (+3 more)

### Community 89 - "Matching Test Suite"
Cohesion: 0.39
Nodes (12): gap(), anchors_keep_static_scenes_on_one_diagonal_and_reject_short_matches(), assert_match(), bridges_a_three_second_black_span_and_leaves_longer_black_spans_as_gaps(), codes(), donor(), frames(), phash_is_brightness_tolerant_and_recovery_stays_inside_long_gaps() (+4 more)

### Community 90 - "settings-dialog.tsx"
Cohesion: 0.16
Nodes (8): DEFAULT_APP_SETTINGS, SettingsDialog(), buildPayload(), handleReset(), handleSubmit(), runProbe(), StatusPill(), POPULAR_DUB_STUDIOS

### Community 91 - "Stage Progress Events"
Cohesion: 0.12
Nodes (10): Settings, Stage, .ALL, Audit, BuildAudio, Calibrate, Download, Ingest (+2 more)

### Community 92 - "Player Control Events"
Cohesion: 0.14
Nodes (14): Control, Audio, AuditionAudio, Chapter, ExitFullscreen, Fullscreen, Jump, Seek (+6 more)

### Community 93 - "TypeScript Configuration"
Cohesion: 0.15
Nodes (12): compilerOptions, jsx, lib, module, moduleResolution, noEmit, noUnusedLocals, noUnusedParameters (+4 more)

### Community 94 - "generate_match_plot"
Cohesion: 0.27
Nodes (10): write_edl_visuals(), absolute(), generate_cuts_contact_sheet(), canvas(), save(), shorten(), validate(), generate_match_plot() (+2 more)

### Community 95 - "LIBCLANG_PATH"
Cohesion: 0.22
Nodes (9): LIBCLANG_PATH, Cargo configs, libclang.dll, LLVM, ONEPACE_CPU_ONLY, Plain Cargo builds, Vulkan SDK, Whisper (+1 more)

### Community 97 - "Cache<K, V>"
Cohesion: 0.28
Nodes (3): Cache<K, V>, concurrent_requests_load_once_and_failed_entries_retry(), dynamic_budget_evicts_older_entries_over_memory_limit()

### Community 98 - "pick_native"
Cohesion: 0.43
Nodes (6): pick_directory_or_file(), pick_directory_win32(), pick_file_win32(), pick_file_win32_with_filter(), pick_media_file_win32(), pick_native()

### Community 99 - "Action"
Cohesion: 0.17
Nodes (12): Action, Cancel, Enqueue, Pause, ProbeUrl, Reprioritize, Resume, Status (+4 more)

### Community 100 - "models.rs"
Cohesion: 0.57
Nodes (6): check_required_models(), ensure_required_models(), ModelDownloadProgress, RequiredModelsStatus, has_cached_model(), is_cached()

### Community 101 - "Update"
Cohesion: 0.47
Nodes (5): Update, Failed, Loaded, Shortcut, Shutdown

### Community 103 - "VisualDebugError"
Cohesion: 0.22
Nodes (9): draw_error(), VisualDebugError, CanvasTooLarge, Draw, FrameGrab, Image, InvalidEdl, Io (+1 more)

### Community 104 - "storage/src/tests.rs"
Cohesion: 0.40
Nodes (8): checkpoint(), checkpoint_updates_atomically_and_rejects_stale_revisions(), episode(), episode_progress_survives_catalog_updates_and_jobs_follow_story_order(), migrations_enable_foreign_keys_and_create_catalog(), qa_replacement_and_checkpoint_share_one_transaction(), queued_job(), uploads_are_deduplicated_by_episode_chat_and_size()

### Community 105 - "Automatic GPU builds"
Cohesion: 0.33
Nodes (5): apt-get, LLVM.LLVM package, macOS default backend, NuGet, winget

### Community 106 - "Control"
Cohesion: 0.40
Nodes (5): Control, Cancel, Pause, Prioritize, Resume

### Community 108 - "queue_batch"
Cohesion: 0.67
Nodes (4): queue_batch(), Selection, Arc, Episodes

### Community 109 - "btreemap"
Cohesion: 0.24
Nodes (4): transcribe_edl_range(), decode(), stem_times(), transcribe_and_preview_fishman_island_ep09()

### Community 111 - "Rust Workspace Crates"
Cohesion: 0.67
Nodes (9): audio-engine, core-types, fetcher, matcher, onepace-cli, onepace-desktop, pipeline, qa-auditor (+1 more)

### Community 112 - "Windows GPU Build Script"
Cohesion: 0.36
Nodes (6): Get-ArchiveSha256(), Install-Libmpv(), Install-RuntimeFile(), Stage-RuntimeFile(), Sync-BundledResources(), Test-RealBinary()

### Community 113 - "command"
Cohesion: 0.32
Nodes (3): contact_sheet_shows_both_sources_on_each_side_of_a_cut(), generates_match_plot_from_mock_edl(), matched()

### Community 115 - "RiskReason"
Cohesion: 0.33
Nodes (6): CutIssue, CutIssueCode, RiskyCut, RiskReason, SpeechEnergyAtCut, SubtitleCollision

### Community 117 - "Troubleshooting README"
Cohesion: 0.29
Nodes (6): GPU vs. CPU fallback, `libmpv-2.dll` не найден / не загружается, Восстановление задач, Десктопный редактор и экспорт, Решение частых проблем (Troubleshooting), Скачивание релизов One Pace

### Community 120 - "isolated clip job"
Cohesion: 0.40
Nodes (6): Cached stems, Donor audio, isolated clip job, jobs/, models/, Offline render

### Community 126 - "Desktop HTML Entry Points"
Cohesion: 0.50
Nodes (4): OnePace Sync Desktop Entry HTML, /src/main.tsx, OnePace Sync Player HTML, /src/player.tsx

## Knowledge Gaps
- **263 isolated node(s):** `Off`, `Gentle`, `Strong`, `Japanese`, `Russian` (+258 more)
  These have ≤1 connection - possible missing edges or undocumented components. (Counts symbols only; 922 node(s) total have ≤1 connection when file, concept and rationale nodes are included.)
- **11 thin communities (<3 nodes) omitted from report** — run `graphify query` to explore isolated nodes.

## Suggested Questions
_Questions this graph is uniquely positioned to answer:_

- **Why does `Edl` connect `assembly.rs` to `Desktop QA Views & Markers`, `safe_cut.rs`, `LocalRunner`, `run_job.rs`, `src-tauri/src/main.rs`, `Edl`, `Player Timeline Data`, `audio-engine/src/lib.rs`, `Fingerprint Matching`, `transcription.rs`, `contact_sheet.rs`, `CLI Command Dispatch`, `match_plot.rs`, `core-types/src/lib.rs`, `CalibrationError`, `Layered Audio Mixing`, `qa-auditor/src/lib.rs`, `audit.rs`, `generate_match_plot`, `run_audit_with_settings`, `btreemap`?**
  _High betweenness centrality (0.032) - this node is a cross-community bridge._
- **Are the 6 inferred relationships involving `Dashboard` (e.g. with `SettingsManager` and `check_required_models()`) actually correct?**
  _`Dashboard` has 6 INFERRED edges - model-reasoned connections that need verification._
- **What connects `Off`, `Gentle`, `Strong` to the rest of the system?**
  _263 weakly-connected nodes found - possible documentation gaps or missing edges._
- **Should `Desktop QA Views & Markers` be split into smaller, more focused modules?**
  _Cohesion score 0.132486388384755 - nodes in this community are weakly interconnected._
- **Why does `Command` connect `CLI Command Dispatch` to `Action`, `CLI Batch Arc Runner`?**
  _High betweenness centrality (0.019) - this node is a cross-community bridge._
- **Should `safe_cut.rs` be split into smaller, more focused modules?**
  _Cohesion score 0.10121457489878542 - nodes in this community are weakly interconnected._
- **Why does `Repository` connect `SQLite Storage Repository` to `Desktop QA Views & Markers`, `App Settings Management`, `Arc Pairing & Catalog`, `LocalRunner`, `run_job.rs`, `storage/src/tests.rs`, `run_job.rs`, `CLI Batch Arc Runner`, `src-tauri/src/main.rs`, `donor_check.rs`, `Episode Catalog Fetching`, `audit.rs`, `media_cache.rs`?**
  _High betweenness centrality (0.017) - this node is a cross-community bridge._