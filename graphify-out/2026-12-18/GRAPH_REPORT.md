# Graph Report - OnepaceApp  (2026-12-18)

## Corpus Check
- 132 files · ~157,490 words
- Verdict: corpus is large enough that graph structure adds value.
- Unclassified: 14 file(s) not represented in the graph (top: .dll 6, (none) 3, .toml 2)

## Summary
- 3111 nodes · 8091 edges · 113 communities (103 shown, 10 thin omitted)
- Extraction: 96% EXTRACTED · 4% INFERRED · 0% AMBIGUOUS · INFERRED: 334 edges (avg confidence: 0.78)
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
- QueuedJob
- run_job.rs
- Donor URL Probing
- SQLite Storage Repository
- run_job.rs
- Pipeline Stage Manager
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
- PipelineManager
- Tauri Configuration
- CLI Command Dispatch
- MatchError
- qa-auditor/src/lib.rs
- vocal_separation.rs
- Audio Engine Build Docs
- audio.rs
- Desktop Features Overview
- donor_check.rs
- core-types/src/lib.rs
- One Pace Release Archives
- media_cache_tests.rs
- job_logs.rs
- mod.rs
- .extract
- matcher/src/lib.rs
- CalibrationError
- get
- FFmpeg Fallback Media
- media_cache.rs
- main.tsx
- EpisodeCatalogEntry
- Layered Audio Mixing
- refine_boundary_with_recovery_bounds
- Windows Release Workflow
- FinalVerdict
- Donor Resolver Tests
- Donor Recovery Dialog
- Job Log & Media Tools
- Queue
- Timeline Audio Playback
- Donor Catalog Templates
- Системные требования и установка
- Donor Transport Tests
- QueueState
- Process Execution Streaming
- Russian Project README
- CLI Batch Arc Runner
- Side
- Audio Assembly Tests
- Media Language Selection
- .attach
- Model Loading & Quantization
- Project Features Overview
- audit.rs
- pipeline/src/tests.rs
- DubStudio Release Matching
- Matching Test Suite
- settings-dialog.tsx
- Stage Progress Events
- Player Control Events
- TypeScript Configuration
- EdlSegmentKind
- Core Types Tests
- Action
- VisualDebugError
- storage/src/tests.rs
- queue_batch
- path
- Rust Workspace Crates
- Windows GPU Build Script
- command
- RiskReason
- Troubleshooting README
- Kim Vocal 2
- Desktop HTML Entry Points
- Agent Rules & Graphify
- Linux GPU Build Script
- App Icon Assets
- Telegram Bridge

## God Nodes (most connected - your core abstractions)
1. `CalibrationError` - 72 edges
2. `Dashboard` - 67 edges
3. `Edl` - 67 edges
4. `CalibrationOptions` - 67 edges
5. `PipelineError` - 58 edges
6. `EdlSegment` - 57 edges
7. `QueuedJob` - 57 edges
8. `Audio engine build and local models README` - 52 edges
9. `Repository` - 50 edges
10. `BridgeResult` - 48 edges

## Surprising Connections (you probably didn't know these)
- `Десктопный таймлайн-редактор (`apps/desktop`)` --references--> `TimelineAudio`  [INFERRED]
  README.md → apps/desktop/src/timeline-audio.ts
- `Settings` --references--> `Stage`  [EXTRACTED]
  apps/desktop/src-tauri/src/log_tools.rs → crates/pipeline/src/lib.rs
- `attach_local_donor()` --calls--> `studio_slug()`  [INFERRED]
  apps/desktop/src-tauri/src/main.rs → crates/audio-engine/src/donor_resolver.rs
- `attach_local_donor()` --calls--> `validate_media_ffprobe()`  [INFERRED]
  apps/desktop/src-tauri/src/main.rs → crates/audio-engine/src/donor_resolver.rs
- `get_preview_timeline()` --calls--> `latest_preview_slice()`  [INFERRED]
  apps/desktop/src-tauri/src/main.rs → crates/audio-engine/src/assembly.rs

## Import Cycles
- 1-file cycle: `crates/pipeline/src/queue.rs -> crates/pipeline/src/queue.rs`
- 2-file cycle: `apps/desktop/src/dialogs.tsx -> apps/desktop/src/recovery-dialog.tsx -> apps/desktop/src/dialogs.tsx`
- 2-file cycle: `crates/fetcher/src/lib.rs -> crates/fetcher/src/torrent.rs -> crates/fetcher/src/lib.rs`
- 2-file cycle: `crates/fetcher/src/lib.rs -> crates/fetcher/src/one_pace.rs -> crates/fetcher/src/lib.rs`
- 2-file cycle: `crates/qa-auditor/src/contact_sheet.rs -> crates/qa-auditor/src/lib.rs -> crates/qa-auditor/src/contact_sheet.rs`
- 2-file cycle: `crates/qa-auditor/src/lib.rs -> crates/qa-auditor/src/match_plot.rs -> crates/qa-auditor/src/lib.rs`
- 2-file cycle: `crates/pipeline/src/checkpoint.rs -> crates/pipeline/src/lib.rs -> crates/pipeline/src/checkpoint.rs`
- 2-file cycle: `crates/audio-engine/src/media.rs -> crates/audio-engine/src/media/cache.rs -> crates/audio-engine/src/media.rs`
- 2-file cycle: `crates/audio-engine/src/media.rs -> crates/audio-engine/src/media/pcm.rs -> crates/audio-engine/src/media.rs`
- 2-file cycle: `crates/audio-engine/src/donor_resolver.rs -> crates/audio-engine/src/donor_resolver/url_extractor.rs -> crates/audio-engine/src/donor_resolver.rs`
- 2-file cycle: `crates/audio-engine/src/assembly.rs -> crates/audio-engine/src/assembly/leveling.rs -> crates/audio-engine/src/assembly.rs`
- 2-file cycle: `crates/matcher/src/matching.rs -> crates/matcher/src/matching/solver.rs -> crates/matcher/src/matching.rs`
- 2-file cycle: `crates/pipeline/src/housekeeping.rs -> crates/pipeline/src/lib.rs -> crates/pipeline/src/housekeeping.rs`
- 2-file cycle: `crates/matcher/src/audio.rs -> crates/matcher/src/lib.rs -> crates/matcher/src/audio.rs`
- 2-file cycle: `crates/matcher/src/lib.rs -> crates/matcher/src/probe.rs -> crates/matcher/src/lib.rs`
- 2-file cycle: `crates/matcher/src/fingerprint.rs -> crates/matcher/src/fingerprint/cache.rs -> crates/matcher/src/fingerprint.rs`
- 3-file cycle: `crates/fetcher/src/donor.rs -> crates/fetcher/src/torrent.rs -> crates/fetcher/src/lib.rs -> crates/fetcher/src/donor.rs`
- 3-file cycle: `crates/fetcher/src/lib.rs -> crates/fetcher/src/torrent.rs -> crates/fetcher/src/one_pace.rs -> crates/fetcher/src/lib.rs`
- 3-file cycle: `crates/fetcher/src/lib.rs -> crates/fetcher/src/media_cache.rs -> crates/fetcher/src/torrent.rs -> crates/fetcher/src/lib.rs`
- 3-file cycle: `crates/audio-engine/src/media.rs -> crates/audio-engine/src/media/pcm.rs -> crates/audio-engine/src/media/cache.rs -> crates/audio-engine/src/media.rs`

## Hyperedges (group relationships)
- **GPU build runtime stack** — crates_audio_engine_readme_directml, crates_audio_engine_readme_onnx_runtime, crates_audio_engine_readme_vulkan_sdk, crates_audio_engine_readme_whisper [EXTRACTED 1.00]
- **Windows build toolchain** — crates_audio_engine_readme_visual_studio_build_tools, crates_audio_engine_readme_windows_sdk, crates_audio_engine_readme_cmake, crates_audio_engine_readme_msvc_toolchain [EXTRACTED 1.00]
- **Native Playback Playback Controls** — apps_desktop_readme_native_playback, apps_desktop_readme_tauri_player, apps_desktop_readme_playback_speed_pitch_correction, apps_desktop_readme_stereo_ab [EXTRACTED 1.00]
- **QA Editor Edit and Rebuild Flow** — apps_desktop_readme_qa_editor, apps_desktop_readme_edl_json, apps_desktop_readme_qa_video_reel, apps_desktop_readme_risky_cut_markers [EXTRACTED 1.00]
- **Workspace Catalog Sync Flow** — apps_desktop_readme_workspace, apps_desktop_readme_onepace_db, apps_desktop_readme_episode_catalog, apps_desktop_readme_sync_catalog, apps_desktop_readme_episodes_override_json [EXTRACTED 1.00]
- **Desktop Timeline Editing Flow** — readme_desktop_editor, readme_timeline_editor, readme_libmpv_player, readme_jp_env, readme_whisper, readme_mdx_net [INFERRED 0.85]

## Communities (113 total, 10 thin omitted)

### Community 0 - "Desktop QA Views & Markers"
Cohesion: 0.11
Nodes (61): BatchDonorsSyncResult, check_all_missing_donors(), check_job_donors(), check_job_donors_inner(), JobDonorsCheckResult, link_cached_donors(), link_cached_donors_inner(), get_job_logs() (+53 more)

### Community 1 - "safe_cut.rs"
Cohesion: 0.10
Nodes (37): alternating_multitrack_overlap_routes_zero_one_zero_on_rapid_dialogue(), audio(), auto_l_cut_triggers_only_when_jp_speech_after_cut_is_quiet(), auto_rate_stretch_fits_speech_overhang_and_isolates_single_track(), AUTO_STRETCH_MIN, contiguous_donor_split_accepts_isolated_l_cut_at_unit_tempo(), DEFAULT_AUTO_STRETCH_MAX, DEFAULT_LCUT_MAX_MS (+29 more)

### Community 2 - "App Settings Management"
Cohesion: 0.06
Nodes (51): BatchArcEpisodeProgress, BatchArcRunStatus, BatchArcState, build_status_snapshot(), cancel_batch_arc(), emit_if_tracked(), get_batch_arc_status(), preview_batch_arc() (+43 more)

### Community 3 - "Torrent Downloading"
Cohesion: 0.07
Nodes (29): commit_part(), contains_ass(), DownloadError, ChecksumMismatch, InvalidDestination, Io, MissingVideo, NoReleases (+21 more)

### Community 4 - "assembly.rs"
Cohesion: 0.08
Nodes (51): apply_jp_envelope_to_samples(), assemble(), assemble_inner(), assemble_leveled(), assemble_timeline(), AssemblyOptions, AssemblyOutput, donor_clip() (+43 more)

### Community 5 - "ui-locale.tsx"
Cohesion: 0.10
Nodes (9): basename(), BatchArcDialog(), formatDuration(), CATALOG_ONLY_STUDIOS, mergeStudioChoices(), POPULAR_DUB_STUDIOS, STAGE_LABELS, StudioSelect() (+1 more)

### Community 6 - "Timeline Dock API Types"
Cohesion: 0.04
Nodes (6): FLAG_CODES, MultiresolutionWaveform, PreviewSource, RISKY_CODES, TimelineDockProps, TimelineProgress

### Community 7 - "QueuedJob"
Cohesion: 0.11
Nodes (15): item_job_id(), item_studio_fallback(), JobLeases, LocalRunner, nonempty_regular_file(), report_step_progress(), TransferLog, write_download_checkpoint() (+7 more)

### Community 8 - "run_job.rs"
Cohesion: 0.05
Nodes (14): FILE, audit_timeline(), audit_timeline_counts_overlapping_matches_once(), DEFAULT_CATALOG_URL, desktop_neighbor_donors(), JobSourcesFile, ByEpisode, Direct (+6 more)

### Community 9 - "Donor URL Probing"
Cohesion: 0.13
Nodes (37): analyze_html_players(), classify_content_type(), classify_url_kind(), DEFAULT_BROWSER_UA, detect_block_reason(), detect_russian_or_studio_label(), DonorHttpOptions, DonorUrlProbeResult (+29 more)

### Community 10 - "SQLite Storage Repository"
Cohesion: 0.09
Nodes (16): CHRONOLOGICAL_ORDER, Episode, EPISODES_SELECT, Job, JobCheckpoint, JOBS_SELECT, MIGRATOR, Repository (+8 more)

### Community 11 - "run_job.rs"
Cohesion: 0.11
Nodes (15): validate_media_ffprobe(), download_fetches_sources_propagates_progress_and_holds_donor_lease_until_finish(), download_uses_job_directory_sources_json_when_present(), DownloadStageHarness, FetcherConfig, JobLeases, JobSourcesFile, ByEpisode (+7 more)

### Community 12 - "Pipeline Stage Manager"
Cohesion: 0.09
Nodes (18): snapshot(), PipelineError, AudioNotReady, CpuLimit, Database, DeleteActiveJob, EmptyBatch, InvalidControl (+10 more)

### Community 13 - "PCM Cache & Stereo Audio"
Cohesion: 0.06
Nodes (24): AudioKey, Cache, CacheEntry, FileVersion, Tool, INTEGRATED, analysis_workers(), ASSEMBLY_RATE (+16 more)

### Community 14 - "src-tauri/src/main.rs"
Cohesion: 0.06
Nodes (51): apply_cut_nudge(), base64_encodes_unpadded_and_padded_chunks(), build_cut_views(), build_markers(), build_timeline_spans(), canonicalize_for_explorer(), cut_nudge_updates_destination_and_donor_edges_within_500ms_bounds(), CutBoundaryView (+43 more)

### Community 15 - "mpv.rs"
Cohesion: 0.11
Nodes (20): Api, ClientMessage, EndFile, Event, explicit_library_reports_missing_dir_candidates_cleanly(), explicit_library_resolves_file_inside_directory_before_loading(), glob_prefix_dirs(), Handle (+12 more)

### Community 16 - "Timeline Dock Rendering"
Cohesion: 0.07
Nodes (33): audioSignature(), ClipWaveform, cutPairs(), drawPeaks(), dstDurationPx(), formatClock(), indexIntervals(), lowerBound() (+25 more)

### Community 17 - "Edl"
Cohesion: 0.15
Nodes (24): cached_power(), CONTEXT_AFTER_MS, CONTEXT_BEFORE_MS, gap_fallback_handles_micro_gaps_and_sizes_min_split_before_phrase_split(), gap_fallback_overhang(), heal_incoming_cut(), heal_outgoing_cut(), heal_risky_cuts() (+16 more)

### Community 18 - "Episode Catalog Fetching"
Cohesion: 0.09
Nodes (24): compact_ranges(), EpisodeRange, EpisodeRegistry, invalid_ranges(), metadata_client(), parse_numbers(), parse_original_episodes(), RegistryError (+16 more)

### Community 19 - "Desktop Package Dependencies"
Cohesion: 0.07
Nodes (38): dependencies, @fontsource-variable/manrope@^5.2.0, lucide-react@^0.468.0, react@^19.0.0, react-dom@^19.0.0, @tauri-apps/api@^2.0.0, devDependencies, tailwindcss@^4.0.0 (+30 more)

### Community 20 - "Voice Mixing & PCM Extraction"
Cohesion: 0.12
Nodes (28): apply_gain_and_limit(), bytes_to_f32(), Clip, extract_pcm(), read_tempo_cache(), render_tempo_pcm(), RenderDsp, soft_limit() (+20 more)

### Community 21 - "Kodik & Site Adapters"
Cohesion: 0.07
Nodes (45): ANIDUB_SEARCH_URL, ANILIBERTY_SEARCH_URL, AniLibertyCatalog, AniLibertyEpisode, AniLibertyReleaseDetail, AniLibertyReleaseSummary, AniLibertyTorrent, ANIMESPIRIT_MAIN_URL (+37 more)

### Community 22 - "queue.rs"
Cohesion: 0.12
Nodes (13): Batch, BatchRequest, EpisodeSelection, Arc, Episodes, checkpoint(), Control, Cancel (+5 more)

### Community 23 - "Donor Resolution"
Cohesion: 0.13
Nodes (18): default_adapters(), cache_candidate_paths(), cache_target_path(), canonical_studio_key(), format_placeholder(), DonorResolver, DonorResolverConfig, DonorResolveRequest (+10 more)

### Community 24 - "Media QA Auditing"
Cohesion: 0.14
Nodes (25): QaIssue, AuditError, Edl, Io, Json, Timeout, Tool, AuditOptions (+17 more)

### Community 25 - "Frame Fingerprint Extraction"
Cohesion: 0.09
Nodes (28): extract_cached(), HEADER_BYTES, load_fingerprints(), MAGIC, read(), read_exact(), RECORD_BYTES, save() (+20 more)

### Community 26 - "Arc Pairing & Catalog"
Cohesion: 0.14
Nodes (33): BatchArcPreview, clean_stem_for_parsing(), collect_video_files(), detect_studio_in_text(), extract_bracket_original_episodes(), fake_catalog(), find_catalog_arc(), IGNORED_OUTPUT_NAMES (+25 more)

### Community 27 - "Player Timeline Data"
Cohesion: 0.09
Nodes (26): build_stamp(), CACHE_FILE, clean_ass_text(), contains_ass_drawing(), DONOR_BUCKET_MS, DonorAudio, extract_donor_audio(), extract_subtitles() (+18 more)

### Community 28 - "Process Tree Management"
Cohesion: 0.07
Nodes (4): check(), owned(), ProcessTree, resume_primary_thread()

### Community 29 - "StudioAdapter"
Cohesion: 0.07
Nodes (10): AniDubAdapter, AniLibertyAdapter, AniLibertyEpisodeEntry, AnimeSpiritAdapter, JamClubAdapter, OprusSiteAdapter, StudioAdapter, StudioSupportMode (+2 more)

### Community 30 - "audio-engine/src/lib.rs"
Cohesion: 0.05
Nodes (64): preview_clip_nudge_and_trim_render_a_single_clean_stereo_signal(), AB_FILES, AB_MS, Accepted, apply_runtime_settings(), build_windows(), calibrate(), InsufficientSamples (+56 more)

### Community 31 - "Donor Release Downloads"
Cohesion: 0.11
Nodes (17): DonorCatalog, DonorDownloader, DonorDownloadOptions, DonorError, CatalogHttp, CatalogJson, EmptyRemux, Fallback (+9 more)

### Community 32 - "Fingerprint Matching"
Cohesion: 0.23
Nodes (18): FrameFingerprint, bridge_diagonal_gaps(), DHASH_DISTANCE, diagonal_bridge(), donor_window(), DonorFrames, EDL_FILE, match_media() (+10 more)

### Community 33 - "Player & QA Inspector"
Cohesion: 0.09
Nodes (15): AudioMode, Control, FallbackMedia, FallbackSubtitle, formatTime(), native, PlaybackState, Player() (+7 more)

### Community 34 - "job-console.tsx"
Cohesion: 0.18
Nodes (14): displayTime(), Filter, filters, formatLine(), JobConsole(), copy(), download(), exportText() (+6 more)

### Community 35 - "transcription.rs"
Cohesion: 0.10
Nodes (24): last_phrase_caption(), pick_phrase_split(), OFFSET_QA_FILE, BASE_MODEL, BASE_MODEL_BYTES, base_pace(), cached_model(), CHUNK_MS (+16 more)

### Community 36 - "contact_sheet.rs"
Cohesion: 0.12
Nodes (26): absolute(), capture(), CapturedFrame, ContactSheetOptions, FRAME_H, FRAME_W, grab_error(), GUTTER (+18 more)

### Community 37 - "Fingerprint Search Solver"
Cohesion: 0.11
Nodes (16): CLUSTER_GAP_FRAMES, Hit, MAX_BUCKET, MAX_HITS, MultiIndex, MultiIndex<'a>, Position, Row (+8 more)

### Community 39 - "Tauri Configuration"
Cohesion: 0.06
Nodes (30): app, security, windows, enable, scope, build, beforeBuildCommand, beforeDevCommand (+22 more)

### Community 40 - "CLI Command Dispatch"
Cohesion: 0.08
Nodes (31): print_summary_table(), audio_options(), audit(), AuditArgs, build_audio(), BuildAudioArgs, calibrate(), CalibrateArgs (+23 more)

### Community 41 - "MatchError"
Cohesion: 0.13
Nodes (14): FRAME_BYTES, FRAME_WIDTH, MatchError, ChangedFrames, Fingerprint, InUse, InvalidMinimum, InvalidTimeline (+6 more)

### Community 42 - "qa-auditor/src/lib.rs"
Cohesion: 0.12
Nodes (20): generate_cuts_contact_sheet(), BACKGROUND, canvas(), CUTS_CONTACT_SHEET_FILE, INK, MATCH_PLOT_FILE, MUTED, save() (+12 more)

### Community 43 - "vocal_separation.rs"
Cohesion: 0.05
Nodes (33): Cache<K, V>, concurrent_requests_load_once_and_failed_entries_retry(), dynamic_budget_evicts_older_entries_over_memory_limit(), active_inference_provider(), active_provider_store(), BINS, download(), download_with_progress() (+25 more)

### Community 44 - "Audio Engine Build Docs"
Cohesion: 0.09
Nodes (39): LIBCLANG_PATH, Audio engine build and local models README, apps/desktop, apt-get, Cached stems, Cargo configs, CMake, CMAKE_GENERATOR (+31 more)

### Community 45 - "audio.rs"
Cohesion: 0.12
Nodes (30): analyze(), audio_output(), audio_stream(), AudioSelection, classify(), correlate(), correlated_japanese(), DonorAudioTrack (+22 more)

### Community 46 - "Desktop Features Overview"
Cohesion: 0.09
Nodes (28): Browser Preview, donor_ru_stream, edl.json, ONEPACE_LIBMPV_PATH, ONEPACE_SYNC_HOME, Episode Catalog, episodes_override.json, FFmpeg and ffprobe (+20 more)

### Community 47 - "donor_check.rs"
Cohesion: 0.10
Nodes (28): check_and_link_impel_down_donors_distinguishes_ready_missing_and_invalid(), check_job_donors_with_paths(), DONOR_MEDIA_EXTENSIONS, DonorEpisodeCheck, evaluate_episode_candidates(), find_donor_candidates_in_studio_dir(), is_missing_donor_job(), link_cached_donors_with_parts() (+20 more)

### Community 48 - "core-types/src/lib.rs"
Cohesion: 0.08
Nodes (19): clamp_segment_tempo(), DEFAULT_DUCKING_DB, deserialize_tempo_factor(), FinalQaReport, MAX_SEGMENT_TEMPO, MIN_SEGMENT_TEMPO, PipelineError, InvalidInput (+11 more)

### Community 49 - "One Pace Release Archives"
Cohesion: 0.14
Nodes (18): ArchiveEntry, ArchiveFile, deduplicates_by_crc_and_keeps_distinct_files_in_a_batch(), DEFAULT_ARCHIVE_URL, nyaa_torrent_url(), OnePaceArchive, OnePaceProvider, OnePaceRelease (+10 more)

### Community 50 - "media_cache_tests.rs"
Cohesion: 0.16
Nodes (10): approve(), cancelling_cleanup_keeps_the_exclusive_lock_until_deletion_finishes(), cleanup_rejects_a_job_directory_linked_outside_the_cache(), concurrent_and_reopened_managers_share_one_donor_per_episode_and_studio(), create_job(), donor_cleanup_can_only_remove_an_idle_entry_with_confirmed_upload(), job_cleanup_checks_the_approved_job_and_its_exact_upload(), RECEIPT (+2 more)

### Community 51 - "job_logs.rs"
Cohesion: 0.05
Nodes (30): Cursor, decode(), decodes_existing_tracing_logs(), DEFAULT_LINES, Fields, FILE, follows_late_creation_partial_lines_rotation_and_truncation(), HISTORY_BYTES (+22 more)

### Community 52 - "mod.rs"
Cohesion: 0.07
Nodes (34): AudioMode, Japanese, Russian, StereoAb, AudioTracks, browse_dll_file(), browse_libmpv_path(), close_player() (+26 more)

### Community 53 - ".extract"
Cohesion: 0.33
Nodes (4): dhash(), luminance_variance(), dhash_encodes_horizontal_differences_in_row_order(), entropy_masks_flat_or_nearly_flat_frames_before_normalization()

### Community 54 - "matcher/src/lib.rs"
Cohesion: 0.13
Nodes (29): diagnostics(), ingest(), INGEST_QA_FILE, IngestError, InUse, Io, Json, issue() (+21 more)

### Community 55 - "CalibrationError"
Cohesion: 0.12
Nodes (41): render_edl_preview_slice(), render_edl_preview_slice_with_options(), CalibrationError, InvalidDrift, InvalidEdl, Io, Json, Tool (+33 more)

### Community 56 - "get"
Cohesion: 0.25
Nodes (7): LocalBatchPairSpec, PreparedBatchArc, write_job_sources_file(), get(), QueuedJob, Row, save_manifest_snapshot()

### Community 57 - "FFmpeg Fallback Media"
Cohesion: 0.20
Nodes (17): FallbackMedia, FallbackSubtitle, ffmpeg_command(), is_nonempty_file(), prepare(), prepare_remuxes_multi_audio_mkv_and_extracts_vtt(), probe_media(), ProbeChapter (+9 more)

### Community 58 - "media_cache.rs"
Cohesion: 0.10
Nodes (35): DesktopTorrentHook, CliTorrentHook, CacheLease, CleanupOutcome, InUse, Missing, Removed, directory_exists() (+27 more)

### Community 59 - "main.tsx"
Cohesion: 0.07
Nodes (23): catalogArcs(), CatalogDialog(), CatalogSync, DeleteJobDialog(), Dialog(), ModelOnboardingDialog(), QaDialog(), QueueDialog() (+15 more)

### Community 60 - "EpisodeCatalogEntry"
Cohesion: 0.47
Nodes (9): EpisodeCatalogEntry, human_output_paths(), link_or_copy_replace(), post_approve_housekeeping(), publish_job_outputs(), publish_job_outputs_formats_sanitized_arc_names_hardlinks_and_replaces(), PublishedOutputs, resolve_path_from() (+1 more)

### Community 61 - "Layered Audio Mixing"
Cohesion: 0.17
Nodes (18): AUTO_ISOLATE_TEMPO, FRAMES_PER_MS, assign_overlap_isolation(), gain(), in_fade(), l_cut_tail_extends_voice_onto_ducked_japanese_bed_with_fade_out(), Layer, merged_overlaps() (+10 more)

### Community 62 - "refine_boundary_with_recovery_bounds"
Cohesion: 0.26
Nodes (12): apply_cross_track_overlap(), apply_speech_recovery(), apply_speech_recovery_with_limits(), AudioSide, AudioWindow, DonorEdge<'a>, measure_speech_onset_lead(), measure_speech_overhang() (+4 more)

### Community 63 - "Windows Release Workflow"
Cohesion: 0.09
Nodes (22): runs-on, steps, jobs, build-windows, name, on, push, workflow_dispatch (+14 more)

### Community 64 - "FinalVerdict"
Cohesion: 0.28
Nodes (8): FinalVerdict, AutoApprove, Failed, NeedsReview, JobStatus, verdict_from_audit(), verdict_from_audit_with_min_score(), verdict_from_audit_promotes_only_when_risky_cuts_drop_to_zero()

### Community 65 - "Donor Resolver Tests"
Cohesion: 0.10
Nodes (18): cp1251_to_utf8(), detect_single_untagged_donor_audio_stream(), ResolutionOrigin, AutoAdapter, Catalog, DirectUrl, LocalCache, StudioFallback (+10 more)

### Community 66 - "Donor Recovery Dialog"
Cohesion: 0.13
Nodes (12): ACCEPTED_MEDIA_EXTS, DonorDialogTab, DonorRecoveryDialog(), handlePickForEpisode(), handleRecoveryResult(), DonorRecoveryPanel(), episodeBadgeText(), formatBytes() (+4 more)

### Community 67 - "Job Log & Media Tools"
Cohesion: 0.10
Nodes (18): JobLog, active_tools(), groups_ffmpeg_progress_even_when_split_across_reads(), MediaTools, proxy_name(), run_if_proxy(), set_parent_death_signal(), Settings (+10 more)

### Community 68 - "Queue"
Cohesion: 0.14
Nodes (5): RunScope, All, Batch, Job, Queue

### Community 69 - "Timeline Audio Playback"
Cohesion: 0.12
Nodes (7): TimelineAudio, buffer, init(), TestAudioContext, CLI и пакетная обработка (`onepace-cli`), Десктопный таймлайн-редактор (`apps/desktop`), Основной функционал

### Community 70 - "Donor Catalog Templates"
Cohesion: 0.11
Nodes (24): CatalogDocument, Array, Object, CatalogRule, default_quality(), expand_template(), load_catalog_candidates(), parse_catalog_bytes() (+16 more)

### Community 71 - "Системные требования и установка"
Cohesion: 0.33
Nodes (6): Базовые инструменты для сборки из исходников, Десктопный редактор, Модели, Портативная сборка и bootstrap, Системные требования и установка, Установка для конечных пользователей (Windows)

### Community 72 - "Donor Transport Tests"
Cohesion: 0.14
Nodes (16): DonorQuality, BdRip, Other, WebDl, DonorRelease, DonorTransport, Hls, Http (+8 more)

### Community 73 - "QueueState"
Cohesion: 0.40
Nodes (5): QueueState, Cancelled, Finished, Paused, Queued

### Community 74 - "Process Execution Streaming"
Cohesion: 0.19
Nodes (12): drain(), ProcessError, Cancelled, Exit, Io, Timeout, ProcessOutput, render() (+4 more)

### Community 75 - "Russian Project README"
Cohesion: 0.15
Nodes (17): MIT License (Kirill Mel, 2026), final.mkv output container, onepace-cli (headless Rust pipeline CLI), onepace.db (SQLite job queue and catalog state), OnePace Sync (OnePaceApp), Processing Pipeline (Download → Ingest → Match → Calibrate → BuildAudio → Audit → Upload), QA Verdicts (AutoApprove / NeedsReview), telegram.mp4 lightweight export (+9 more)

### Community 76 - "CLI Batch Arc Runner"
Cohesion: 0.11
Nodes (16): apply_settings_env(), apply_tool_env(), BatchArcArgs, export_completed(), ExportCompletedArgs, fetch_onepace(), FetchOnepaceArgs, load_app_settings() (+8 more)

### Community 77 - "Side"
Cohesion: 0.40
Nodes (3): Side, After, Before

### Community 79 - "Audio Assembly Tests"
Cohesion: 0.21
Nodes (13): join_piece(), join_piece_samples(), tempo_filters(), assembles_mixed_donors_and_japanese_gap_preserving_mkv_and_capping_mp4(), crossfade_overlaps_both_handles_without_losing_timeline_frames(), donor(), layered_preview_and_full_pcm_keep_both_voices_and_duck_the_bed(), matched() (+5 more)

### Community 80 - "Media Language Selection"
Cohesion: 0.12
Nodes (18): audio_input(), ffmpeg(), lifts_quiet_audio_and_limits_peaks(), archival(), dump_attachments(), mobile_input(), mobile_output(), telegram() (+10 more)

### Community 81 - ".attach"
Cohesion: 0.43
Nodes (3): destroy(), position(), Surface

### Community 82 - "Model Loading & Quantization"
Cohesion: 0.12
Nodes (21): check_required_models(), ensure_required_models(), ModelDownloadProgress, RequiredModelsStatus, has_cached_model(), bytes(), cached_model(), cached_model_with_progress() (+13 more)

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
Cohesion: 0.16
Nodes (13): ATTEMPTS, DEFAULT_CATALOG_URL, RETRY_DELAY, contains_keyword(), DEFAULT_DUB_STUDIOS, DubStudio, AniDub, AniLibria (+5 more)

### Community 89 - "Matching Test Suite"
Cohesion: 0.33
Nodes (15): gap(), match_fingerprints(), MatchReport, report(), anchors_keep_static_scenes_on_one_diagonal_and_reject_short_matches(), assert_match(), bridges_a_three_second_black_span_and_leaves_longer_black_spans_as_gaps(), codes() (+7 more)

### Community 90 - "settings-dialog.tsx"
Cohesion: 0.18
Nodes (7): DEFAULT_APP_SETTINGS, SettingsDialog(), buildPayload(), handleReset(), handleSubmit(), runProbe(), StatusPill()

### Community 91 - "Stage Progress Events"
Cohesion: 0.12
Nodes (9): Stage, .ALL, Audit, BuildAudio, Calibrate, Download, Ingest, Match (+1 more)

### Community 92 - "Player Control Events"
Cohesion: 0.14
Nodes (14): Control, Audio, AuditionAudio, Chapter, ExitFullscreen, Fullscreen, Jump, Seek (+6 more)

### Community 93 - "TypeScript Configuration"
Cohesion: 0.15
Nodes (12): compilerOptions, jsx, lib, module, moduleResolution, noEmit, noUnusedLocals, noUnusedParameters (+4 more)

### Community 94 - "EdlSegmentKind"
Cohesion: 0.50
Nodes (3): EdlSegmentKind, Gap, Match

### Community 99 - "Action"
Cohesion: 0.17
Nodes (12): Action, Cancel, Enqueue, Pause, ProbeUrl, Reprioritize, Resume, Status (+4 more)

### Community 103 - "VisualDebugError"
Cohesion: 0.22
Nodes (9): draw_error(), VisualDebugError, CanvasTooLarge, Draw, FrameGrab, Image, InvalidEdl, Io (+1 more)

### Community 104 - "storage/src/tests.rs"
Cohesion: 0.40
Nodes (8): checkpoint(), checkpoint_updates_atomically_and_rejects_stale_revisions(), episode(), episode_progress_survives_catalog_updates_and_jobs_follow_story_order(), migrations_enable_foreign_keys_and_create_catalog(), qa_replacement_and_checkpoint_share_one_transaction(), queued_job(), uploads_are_deduplicated_by_episode_chat_and_size()

### Community 108 - "queue_batch"
Cohesion: 0.67
Nodes (4): queue_batch(), Selection, Arc, Episodes

### Community 109 - "path"
Cohesion: 0.09
Nodes (10): decode(), stem_times(), transcribe_and_preview_fishman_island_ep09(), FILTER, FRAME_HEIGHT, MIN_ENTROPY, SHOWINFO, MANIFEST_CHECKPOINT_KEY (+2 more)

### Community 111 - "Rust Workspace Crates"
Cohesion: 0.67
Nodes (9): audio-engine, core-types, fetcher, matcher, onepace-cli, onepace-desktop, pipeline, qa-auditor (+1 more)

### Community 112 - "Windows GPU Build Script"
Cohesion: 0.36
Nodes (6): Get-ArchiveSha256(), Install-Libmpv(), Install-RuntimeFile(), Stage-RuntimeFile(), Sync-BundledResources(), Test-RealBinary()

### Community 113 - "command"
Cohesion: 0.38
Nodes (3): contact_sheet_shows_both_sources_on_each_side_of_a_cut(), generates_match_plot_from_mock_edl(), matched()

### Community 115 - "RiskReason"
Cohesion: 0.33
Nodes (6): CutIssue, CutIssueCode, RiskyCut, RiskReason, SpeechEnergyAtCut, SubtitleCollision

### Community 117 - "Troubleshooting README"
Cohesion: 0.29
Nodes (6): GPU vs. CPU fallback, `libmpv-2.dll` не найден / не загружается, Восстановление задач, Десктопный редактор и экспорт, Решение частых проблем (Troubleshooting), Скачивание релизов One Pace

### Community 120 - "Kim Vocal 2"
Cohesion: 0.22
Nodes (10): Execution providers, FP16 cached weights, FP32 inference, Kim Vocal 2 weights on Hugging Face, isolated clip job, jobs/, Kim Vocal 2, KimberleyJensen (+2 more)

### Community 126 - "Desktop HTML Entry Points"
Cohesion: 0.50
Nodes (4): OnePace Sync Desktop Entry HTML, /src/main.tsx, OnePace Sync Player HTML, /src/player.tsx

## Knowledge Gaps
- **261 isolated node(s):** `Pause`, `Resume`, `Cancel`, `Prioritize`, `Migration` (+256 more)
  These have ≤1 connection - possible missing edges or undocumented components. (Counts symbols only; 914 node(s) total have ≤1 connection when file, concept and rationale nodes are included.)
- **10 thin communities (<3 nodes) omitted from report** — run `graphify query` to explore isolated nodes.

## Suggested Questions
_Questions this graph is uniquely positioned to answer:_

- **Why does `Edl` connect `src-tauri/src/main.rs` to `Desktop QA Views & Markers`, `safe_cut.rs`, `assembly.rs`, `run_job.rs`, `Edl`, `Player Timeline Data`, `audio-engine/src/lib.rs`, `Fingerprint Matching`, `transcription.rs`, `contact_sheet.rs`, `CLI Command Dispatch`, `qa-auditor/src/lib.rs`, `donor_check.rs`, `core-types/src/lib.rs`, `CalibrationError`, `Layered Audio Mixing`, `Audio Assembly Tests`, `audit.rs`, `Matching Test Suite`?**
  _High betweenness centrality (0.032) - this node is a cross-community bridge._
- **Are the 6 inferred relationships involving `Dashboard` (e.g. with `SettingsManager` and `check_required_models()`) actually correct?**
  _`Dashboard` has 6 INFERRED edges - model-reasoned connections that need verification._
- **What connects `Pause`, `Resume`, `Cancel` to the rest of the system?**
  _261 weakly-connected nodes found - possible documentation gaps or missing edges._
- **Should `Desktop QA Views & Markers` be split into smaller, more focused modules?**
  _Cohesion score 0.11237928007023705 - nodes in this community are weakly interconnected._
- **Why does `EdlSegment` connect `src-tauri/src/main.rs` to `Desktop QA Views & Markers`, `safe_cut.rs`, `Fingerprint Matching`, `transcription.rs`, `assembly.rs`, `Matching Test Suite`, `contact_sheet.rs`, `Audio Assembly Tests`, `core-types/src/lib.rs`, `Edl`, `command`, `audio-engine/src/lib.rs`, `audit.rs`, `CalibrationError`, `EdlSegmentKind`, `Player Timeline Data`, `Layered Audio Mixing`, `refine_boundary_with_recovery_bounds`?**
  _High betweenness centrality (0.025) - this node is a cross-community bridge._
- **Should `safe_cut.rs` be split into smaller, more focused modules?**
  _Cohesion score 0.10121457489878542 - nodes in this community are weakly interconnected._
- **Why does `Repository` connect `SQLite Storage Repository` to `Desktop QA Views & Markers`, `Arc Pairing & Catalog`, `QueuedJob`, `run_job.rs`, `CLI Command Dispatch`, `storage/src/tests.rs`, `run_job.rs`, `CLI Batch Arc Runner`, `src-tauri/src/main.rs`, `donor_check.rs`, `Episode Catalog Fetching`, `audit.rs`, `DubStudio Release Matching`, `media_cache.rs`?**
  _High betweenness centrality (0.024) - this node is a cross-community bridge._