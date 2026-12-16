# Graph Report - OnepaceApp  (2026-12-15)

## Corpus Check
- 11 files · ~64,191 words
- Verdict: corpus is large enough that graph structure adds value.

## Summary
- 1741 nodes · 4033 edges · 75 communities (66 shown, 9 thin omitted)
- Extraction: 96% EXTRACTED · 4% INFERRED · 0% AMBIGUOUS · INFERRED: 158 edges (avg confidence: 0.77)
- Token cost: 0 input · 0 output

## Community Hubs (Navigation)
- Desktop Tauri bridge & cut editor
- Player audio modes & controls
- Media cache leasing
- Matcher audio analysis
- Audio engine calibration
- Audit & EDL tooling
- CLI command arguments
- Process execution & round-trip tests
- Safe audio cut assessment
- Desktop runner job sources
- Fetcher episode registry
- Pipeline errors & manager API
- mpv player API & commands
- Windows process control
- CLI job options & externals
- Donor catalog download
- Pipeline queue & run scope
- QA contact sheet rendering
- Pipeline checkpointing
- Matcher QA artifacts & errors
- Fingerprint cache codec
- Torrent downloader
- Desktop local stage runner
- Matcher index & solver
- Desktop dialogs & entry
- Fingerprint dHash extraction
- MKV assembly & fades
- Desktop job stage harness
- Torrent download tracking & errors
- One Pace archive provider
- Desktop npm dependencies
- Job runner actions & tests
- Desktop API client & cut models
- Player & QA inspector UI
- Pipeline worker tests
- Mux & Telegram output
- Media probe & calibration
- Matcher QA plots
- Core domain types
- SQLite repository API
- Tauri configuration
- Fingerprint matching tests
- Stage outcome types
- Desktop README concepts
- Donor transport tests
- QA auditor rendering & palette
- Storage queries & migrations
- Desktop TypeScript config
- Pipeline stage ordering
- Desktop runtime dependencies
- Fetcher registry tests
- MKV assembly tests
- Pipeline validation errors
- QA auditor error types
- Initial SQL schema
- QA auditor tests
- Workspace crate layout
- Storage repository tests
- Job status types
- Job checkpoint persistence
- Repository agent guidance
- Media track language types
- Desktop npm scripts
- Pipeline control commands
- QA contact sheet helpers
- Donor quality types
- Torrent selection types
- Pipeline queue migrations
- Local donor catalog helpers
- Desktop index entry
- Desktop app icon
- Telegram bridge crate

## God Nodes (most connected - your core abstractions)
1. `PipelineError` - 52 edges
2. `CalibrationError` - 35 edges
3. `FingerprintError` - 28 edges
4. `MediaCacheError` - 27 edges
5. `VisualDebugError` - 25 edges
6. `DownloadError` - 25 edges
7. `DonorError` - 24 edges
8. `CalibrationOptions` - 23 edges
9. `Session` - 23 edges
10. `FrameFingerprint` - 22 edges

## Surprising Connections (you probably didn't know these)
- `range()` --references--> `EpisodeRange`  [INFERRED]
  crates/fetcher/src/tests.rs → crates/fetcher/src/lib.rs
- `write_checkpoint()` --references--> `Json`  [INFERRED]
  crates/storage/src/lib.rs → crates/core-types/src/lib.rs
- `AuditError` --references--> `VisualDebugError`  [INFERRED]
  crates/qa-auditor/src/audit.rs → crates/qa-auditor/src/lib.rs
- `donor()` --references--> `FrameFingerprint`  [INFERRED]
  crates/matcher/src/matching/tests.rs → crates/matcher/src/fingerprint.rs
- `frames()` --references--> `FrameFingerprint`  [INFERRED]
  crates/matcher/src/matching/tests.rs → crates/matcher/src/fingerprint.rs

## Import Cycles
- 1-file cycle: `crates/pipeline/src/queue.rs -> crates/pipeline/src/queue.rs`
- 2-file cycle: `crates/qa-auditor/src/lib.rs -> crates/qa-auditor/src/match_plot.rs -> crates/qa-auditor/src/lib.rs`
- 2-file cycle: `crates/qa-auditor/src/contact_sheet.rs -> crates/qa-auditor/src/lib.rs -> crates/qa-auditor/src/contact_sheet.rs`
- 2-file cycle: `crates/matcher/src/fingerprint.rs -> crates/matcher/src/fingerprint/cache.rs -> crates/matcher/src/fingerprint.rs`
- 2-file cycle: `crates/matcher/src/matching.rs -> crates/matcher/src/matching/solver.rs -> crates/matcher/src/matching.rs`
- 2-file cycle: `crates/matcher/src/lib.rs -> crates/matcher/src/probe.rs -> crates/matcher/src/lib.rs`
- 2-file cycle: `crates/matcher/src/audio.rs -> crates/matcher/src/lib.rs -> crates/matcher/src/audio.rs`
- 2-file cycle: `crates/pipeline/src/checkpoint.rs -> crates/pipeline/src/lib.rs -> crates/pipeline/src/checkpoint.rs`
- 3-file cycle: `crates/matcher/src/audio.rs -> crates/matcher/src/probe.rs -> crates/matcher/src/lib.rs -> crates/matcher/src/audio.rs`

## Hyperedges (group relationships)
- **Native libmpv playback feature cluster** — apps_desktop_readme_native_playback, apps_desktop_readme_onepace_libmpv_path, apps_desktop_readme_stereo_ab, apps_desktop_readme_playback_speed_pitch, apps_desktop_player_page [INFERRED 0.85]
- **Workspace configuration and media processing pipeline** — apps_desktop_readme_workspace, apps_desktop_readme_onepace_sync_home, apps_desktop_readme_sources_json, apps_desktop_readme_donor_ru_stream, apps_desktop_readme_local_worker [INFERRED 0.85]

## Communities (75 total, 9 thin omitted)

### Community 0 - "Desktop Tauri bridge & cut editor"
Cohesion: 0.06
Nodes (60): apply_cut_nudge(), apply_edl_adjustments(), base64_encodes_unpadded_and_padded_chunks(), bridge(), BridgeResult, build_cut_views(), build_markers(), build_qa_view() (+52 more)

### Community 1 - "Player audio modes & controls"
Cohesion: 0.05
Nodes (38): AudioMode, Japanese, Russian, StereoAb, AudioTracks, Chapter, Control, Audio (+30 more)

### Community 2 - "Media cache leasing"
Cohesion: 0.06
Nodes (43): CacheLease, CleanupOutcome, InUse, Missing, Removed, directory_exists(), donor_key(), ensure_directory() (+35 more)

### Community 3 - "Matcher audio analysis"
Cohesion: 0.07
Nodes (56): analyze(), audio_output(), AudioSelection, classify(), correlate(), correlated_japanese(), DonorAudioTrack, emphasized() (+48 more)

### Community 4 - "Audio engine calibration"
Cohesion: 0.07
Nodes (45): AB_FILES, AB_MS, Accepted, calibrate(), InsufficientSamples, InUse, CalibrationReport, centered_window() (+37 more)

### Community 5 - "Audit & EDL tooling"
Cohesion: 0.07
Nodes (36): audit(), AuditError, Edl, Io, Json, Timeout, Tool, AuditOptions (+28 more)

### Community 6 - "CLI command arguments"
Cohesion: 0.09
Nodes (26): audio_options(), audit(), AuditArgs, build_audio(), BuildAudioArgs, calibrate(), CalibrateArgs, Cli (+18 more)

### Community 7 - "Process execution & round-trip tests"
Cohesion: 0.06
Nodes (19): assert_round_trip(), dhash_encodes_horizontal_differences_in_row_order(), entropy_masks_flat_or_nearly_flat_frames_before_normalization(), drain(), ProcessError, Cancelled, Exit, Io (+11 more)

### Community 8 - "Safe audio cut assessment"
Cohesion: 0.10
Nodes (35): audio(), AudioSide, AudioWindow, CutAssessment, CutIssue, CutIssueCode, RiskyCut, DonorEdge<'a> (+27 more)

### Community 9 - "Desktop runner job sources"
Cohesion: 0.05
Nodes (7): DEFAULT_CATALOG_URL, JobLeases, JobSourcesFile, ByEpisode, Direct, Source, WATCHDOG

### Community 10 - "Fetcher episode registry"
Cohesion: 0.11
Nodes (19): ATTEMPTS, compact_ranges(), DEFAULT_CATALOG_URL, EpisodeRange, EpisodeRegistry, invalid_ranges(), metadata_client(), parse_numbers() (+11 more)

### Community 11 - "Pipeline errors & manager API"
Cohesion: 0.08
Nodes (17): PipelineError, AudioNotReady, CpuLimit, Database, EmptyBatch, InvalidControl, Io, Json (+9 more)

### Community 12 - "mpv player API & commands"
Cohesion: 0.11
Nodes (14): Api, ClientMessage, EndFile, Event, Handle, load_library(), Mpv, open_library() (+6 more)

### Community 13 - "Windows process control"
Cohesion: 0.07
Nodes (4): check(), owned(), ProcessTree, resume_primary_thread()

### Community 14 - "CLI job options & externals"
Cohesion: 0.06
Nodes (5): DEFAULT_CATALOG_URL, EPISODE_ID, JobLeases, read_local_donor_catalog(), RECEIPT

### Community 15 - "Donor catalog download"
Cohesion: 0.11
Nodes (20): DonorCatalog, DonorDownloader, DonorDownloadOptions, DonorError, CatalogHttp, CatalogJson, EmptyRemux, Fallback (+12 more)

### Community 16 - "Pipeline queue & run scope"
Cohesion: 0.14
Nodes (12): RunScope, All, Batch, Job, checkpoint(), get(), Queue, QueuedJob (+4 more)

### Community 17 - "QA contact sheet rendering"
Cohesion: 0.11
Nodes (27): capture(), CapturedFrame, ContactSheetOptions, FRAME_H, FRAME_W, grab_error(), GUTTER, HEADER (+19 more)

### Community 18 - "Pipeline checkpointing"
Cohesion: 0.08
Nodes (19): MANIFEST_CHECKPOINT_KEY, ManifestCheckpoint, snapshot(), Batch, BatchRequest, EpisodeSelection, Arc, Episodes (+11 more)

### Community 19 - "Matcher QA artifacts & errors"
Cohesion: 0.11
Nodes (25): DHASH_DISTANCE, donor_window(), EDL_FILE, match_media(), MATCHER_QA_FILE, MatchError, ChangedFrames, Fingerprint (+17 more)

### Community 20 - "Fingerprint cache codec"
Cohesion: 0.14
Nodes (25): extract_cached(), HEADER_BYTES, load_fingerprints(), MAGIC, read(), read_exact(), RECORD_BYTES, save() (+17 more)

### Community 21 - "Torrent downloader"
Cohesion: 0.09
Nodes (13): contains_ass(), MissingVideo, UnsafePath, is_audio(), is_video(), POLL_INTERVAL, safe_component(), select_media() (+5 more)

### Community 22 - "Desktop local stage runner"
Cohesion: 0.14
Nodes (7): LocalRunner, nonempty_regular_file(), persist_manifest(), report_step_progress(), validate_studio(), write_download_checkpoint(), write_edl_visuals()

### Community 23 - "Matcher index & solver"
Cohesion: 0.12
Nodes (14): Hit, MAX_BUCKET, MAX_HITS, MultiIndex, MultiIndex<'a>, Position, Row, subkey() (+6 more)

### Community 24 - "Desktop dialogs & entry"
Cohesion: 0.11
Nodes (18): Episode, native, Selection, Stage, subscribe(), TimelineMarker, Dialog(), QaDialog() (+10 more)

### Community 25 - "Fingerprint dHash extraction"
Cohesion: 0.10
Nodes (14): dhash(), FILTER, InvalidTimestamp, FRAME_BYTES, FRAME_HEIGHT, FRAME_WIDTH, luminance_variance(), MIN_ENTROPY (+6 more)

### Community 26 - "MKV assembly & fades"
Cohesion: 0.13
Nodes (16): assemble(), AssemblyOutput, Clip, extract(), FINAL_MKV_FILE, FRAME_BYTES, FRAMES_PER_MS, half_fade() (+8 more)

### Community 27 - "Desktop job stage harness"
Cohesion: 0.16
Nodes (5): DownloadStageHarness, LocalRunner, nonempty_regular_file(), report_step_progress(), write_download_checkpoint()

### Community 28 - "Torrent download tracking & errors"
Cohesion: 0.15
Nodes (16): commit_part(), DownloadError, ChecksumMismatch, InvalidDestination, Io, NoReleases, NoSource, PoorSwarm (+8 more)

### Community 29 - "One Pace archive provider"
Cohesion: 0.16
Nodes (16): ArchiveEntry, ArchiveFile, deduplicates_by_crc_and_keeps_distinct_files_in_a_batch(), DEFAULT_ARCHIVE_URL, nyaa_torrent_url(), OnePaceArchive, OnePaceProvider, OnePaceRelease (+8 more)

### Community 30 - "Desktop npm dependencies"
Cohesion: 0.13
Nodes (21): devDependencies, tailwindcss@^4.0.0, @tailwindcss/vite@^4.0.0, @tauri-apps/cli@^2.0.0, @types/react@^19.0.0, @types/react-dom@^19.0.0, typescript@~5.9.0, vite@^7.0.0 (+13 more)

### Community 31 - "Job runner actions & tests"
Cohesion: 0.10
Nodes (18): Action, Cancel, Enqueue, Pause, Reprioritize, Resume, Status, download_fetches_sources_propagates_progress_and_holds_donor_lease_until_finish() (+10 more)

### Community 32 - "Desktop API client & cut models"
Cohesion: 0.12
Nodes (18): CutBoundaryView, CutNudge, EdlAdjustments, Finding, Job, ProgressEvent, QaArtifactsView, QueueState (+10 more)

### Community 33 - "Player & QA inspector UI"
Cohesion: 0.14
Nodes (15): api, HighlightMarkerEvent, MediaKind, QaView, AudioMode, Control, formatTime(), native (+7 more)

### Community 34 - "Pipeline worker tests"
Cohesion: 0.22
Nodes (15): StageRunner, a_reopened_worker_retries_an_interrupted_stage(), active_pause_checkpoints_and_active_cancel_interrupts_the_stage(), batches_are_atomic_and_arc_is_in_episode_order(), BlockingStage, controls_and_wait_user_track_persist_across_manager_reopen(), failed_stage_can_resume_from_the_last_committed_stage(), FailsOnce (+7 more)

### Community 35 - "Mux & Telegram output"
Cohesion: 0.18
Nodes (13): AssemblyOptions, mobile_input(), mobile_output(), telegram(), CalibrationError, InvalidDrift, InvalidEdl, Io (+5 more)

### Community 36 - "Media probe & calibration"
Cohesion: 0.20
Nodes (17): archival(), CalibrationOptions, DonorStreams, clock_seconds(), decode(), Disposition, encode_ab(), Format (+9 more)

### Community 37 - "Matcher QA plots"
Cohesion: 0.15
Nodes (14): canvas(), MATCH_PLOT_FILE, save(), source_name(), GAP_SHADE, generate_match_plot(), LEGEND_COLS, legend_position() (+6 more)

### Community 38 - "Core domain types"
Cohesion: 0.15
Nodes (15): AudioOffsetReport, AudioOffsetSample, Edl, EdlSegment, EdlSegmentKind, Gap, Match, FinalQaReport (+7 more)

### Community 39 - "SQLite repository API"
Cohesion: 0.19
Nodes (6): Episode, Job, Repository, StorageError, CheckpointConflict, Migration

### Community 40 - "Tauri configuration"
Cohesion: 0.11
Nodes (17): app, security, windows, build, beforeBuildCommand, beforeDevCommand, devUrl, frontendDist (+9 more)

### Community 41 - "Fingerprint matching tests"
Cohesion: 0.36
Nodes (14): DonorFrames, gap(), match_fingerprints(), report(), anchors_keep_static_scenes_on_one_diagonal_and_reject_short_matches(), assert_match(), bridges_a_three_second_black_span_and_leaves_longer_black_spans_as_gaps(), codes() (+6 more)

### Community 42 - "Stage outcome types"
Cohesion: 0.22
Nodes (7): QueuedJob, StageError, StageOutcome, Advance, Finish, WaitUserTrack, StageProgress

### Community 43 - "Desktop README concepts"
Cohesion: 0.18
Nodes (14): OnePace Sync Player HTML page, /src/player.tsx module entry, Browser preview via npm run dev, Dashboard Telegram export vs upload status, donor_ru_stream track override, Local worker (telegram.mp4 packaging and final QA), Native playback via libmpv, ONEPACE_LIBMPV_PATH (+6 more)

### Community 44 - "Donor transport tests"
Cohesion: 0.16
Nodes (7): DonorTransport, Hls, Http, Torrent, check_fallback(), stalled_torrent_falls_back_to_hls_and_remuxes_locally(), stalled_torrent_falls_back_to_http_and_remuxes_locally()

### Community 45 - "QA auditor rendering & palette"
Cohesion: 0.19
Nodes (5): BACKGROUND, CUTS_CONTACT_SHEET_FILE, INK, MUTED, validate()

### Community 46 - "Storage queries & migrations"
Cohesion: 0.19
Nodes (5): EPISODES_SELECT, JOBS_SELECT, MIGRATOR, StoredQaIssue, TgUpload

### Community 47 - "Desktop TypeScript config"
Cohesion: 0.15
Nodes (12): compilerOptions, jsx, lib, module, moduleResolution, noEmit, noUnusedLocals, noUnusedParameters (+4 more)

### Community 48 - "Pipeline stage ordering"
Cohesion: 0.17
Nodes (9): Stage, .ALL, Audit, BuildAudio, Calibrate, Download, Ingest, Match (+1 more)

### Community 49 - "Desktop runtime dependencies"
Cohesion: 0.18
Nodes (11): dependencies, @fontsource-variable/manrope@^5.2.0, lucide-react@^0.468.0, react@^19.0.0, react-dom@^19.0.0, @tauri-apps/api@^2.0.0, @fontsource-variable/manrope, lucide-react (+3 more)

### Community 50 - "Fetcher registry tests"
Cohesion: 0.27
Nodes (6): catalog(), EPISODE_ID, falls_back_to_persisted_cache_on_404_and_when_offline(), fetch_caches_disjoint_ranges_and_refresh_retries_temporary_errors(), range(), serve()

### Community 51 - "MKV assembly tests"
Cohesion: 0.31
Nodes (6): ffmpeg(), assembles_mixed_donors_and_japanese_gap_preserving_mkv_and_capping_mp4(), donor(), matched(), probe_json(), tone()

### Community 52 - "Pipeline validation errors"
Cohesion: 0.22
Nodes (8): PipelineError, InvalidInput, InvalidQaScore, Io, Json, StageFailed, QaScore, u8

### Community 53 - "QA auditor error types"
Cohesion: 0.22
Nodes (9): draw_error(), VisualDebugError, CanvasTooLarge, Draw, FrameGrab, Image, InvalidEdl, Io (+1 more)

### Community 54 - "Initial SQL schema"
Cohesion: 0.38
Nodes (9): episode_original_numbers, episode_original_numbers_lookup, episodes, jobs, jobs_batch_queue, jobs_episode, qa_issues, qa_issues_job_stage (+1 more)

### Community 55 - "QA auditor tests"
Cohesion: 0.31
Nodes (3): contact_sheet_shows_both_sources_on_each_side_of_a_cut(), generates_match_plot_from_mock_edl(), matched()

### Community 56 - "Workspace crate layout"
Cohesion: 0.67
Nodes (9): audio-engine, core-types, fetcher, matcher, onepace-cli, onepace-desktop, pipeline, qa-auditor (+1 more)

### Community 57 - "Storage repository tests"
Cohesion: 0.50
Nodes (7): checkpoint(), checkpoint_updates_atomically_and_rejects_stale_revisions(), episode(), migrations_enable_foreign_keys_and_create_catalog(), qa_replacement_and_checkpoint_share_one_transaction(), queued_job(), uploads_are_deduplicated_by_episode_chat_and_size()

### Community 58 - "Job status types"
Cohesion: 0.29
Nodes (7): JobStatus, AutoApprove, Failed, NeedsReview, Pending, Running, WaitUserTrack

### Community 59 - "Job checkpoint persistence"
Cohesion: 0.38
Nodes (4): JobCheckpoint, Database, IssueTimestampOutOfRange, write_checkpoint()

### Community 60 - "Repository agent guidance"
Cohesion: 0.33
Nodes (6): Agent Rules, Graph Report, Graph Update After Code Changes, Graphify, Repository Knowledge Graph, Targeted Structural Lookup

### Community 61 - "Media track language types"
Cohesion: 0.33
Nodes (6): AudioTrack, Language, Japanese, Other, Russian, Unknown

### Community 62 - "Desktop npm scripts"
Cohesion: 0.40
Nodes (5): scripts, build, dev, preview, tauri

### Community 63 - "Pipeline control commands"
Cohesion: 0.40
Nodes (5): Control, Cancel, Pause, Prioritize, Resume

### Community 64 - "QA contact sheet helpers"
Cohesion: 0.40
Nodes (4): absolute(), generate_cuts_contact_sheet(), clock(), shorten()

### Community 65 - "Donor quality types"
Cohesion: 0.50
Nodes (4): DonorQuality, BdRip, Other, WebDl

## Knowledge Gaps
- **196 isolated node(s):** `Graph Report`, `Graph Update After Code Changes`, `Repository Knowledge Graph`, `Targeted Structural Lookup`, `Agent Rules` (+191 more)
  These have ≤1 connection - possible missing edges or undocumented components. (Counts symbols only; 522 node(s) total have ≤1 connection when file, concept and rationale nodes are included.)
- **9 thin communities (<3 nodes) omitted from report** — run `graphify query` to explore isolated nodes.

## Suggested Questions
_Questions this graph is uniquely positioned to answer:_

- **Why does `PipelineError` connect `Pipeline errors & manager API` to `Pipeline queue & run scope`, `Pipeline checkpointing`?**
  _High betweenness centrality (0.020) - this node is a cross-community bridge._
- **What connects `Graph Report`, `Graph Update After Code Changes`, `Repository Knowledge Graph` to the rest of the system?**
  _196 weakly-connected nodes found - possible documentation gaps or missing edges._
- **Should `Desktop Tauri bridge & cut editor` be split into smaller, more focused modules?**
  _Cohesion score 0.06491885143570537 - nodes in this community are weakly interconnected._
- **Why does `FingerprintError` connect `Fingerprint cache codec` to `Fingerprint dHash extraction`, `Matcher QA artifacts & errors`?**
  _High betweenness centrality (0.016) - this node is a cross-community bridge._
- **Should `Player audio modes & controls` be split into smaller, more focused modules?**
  _Cohesion score 0.05058717253839205 - nodes in this community are weakly interconnected._
- **Should `Media cache leasing` be split into smaller, more focused modules?**
  _Cohesion score 0.06293965198074787 - nodes in this community are weakly interconnected._
- **Should `Matcher audio analysis` be split into smaller, more focused modules?**
  _Cohesion score 0.06924882629107981 - nodes in this community are weakly interconnected._