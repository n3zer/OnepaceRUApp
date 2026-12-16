# Graph Report - OnepaceApp  (2026-12-16)

## Corpus Check
- 40 files · ~72,153 words
- Verdict: corpus is large enough that graph structure adds value.

## Summary
- 1831 nodes · 4477 edges · 83 communities (73 shown, 10 thin omitted)
- Extraction: 96% EXTRACTED · 4% INFERRED · 0% AMBIGUOUS · INFERRED: 157 edges (avg confidence: 0.75)
- Token cost: 0 input · 0 output

## Community Hubs (Navigation)
- Community 0
- Community 1
- Community 2
- Community 3
- Community 4
- Community 5
- Community 6
- Community 7
- Community 8
- Community 9
- Community 10
- Community 11
- Community 12
- Community 13
- Community 14
- Community 15
- Community 16
- Community 17
- Community 18
- Community 19
- Community 20
- Community 21
- Community 22
- Community 23
- Community 24
- Community 25
- Community 26
- Community 27
- Community 28
- Community 29
- Community 30
- Community 31
- Community 32
- Community 33
- Community 34
- Community 35
- Community 36
- Community 37
- Community 38
- Community 39
- Community 40
- Community 41
- Community 42
- Community 43
- Community 44
- Community 45
- Community 46
- Community 47
- Community 48
- Community 49
- Community 50
- Community 51
- Community 52
- Community 53
- Community 54
- Community 55
- Community 56
- Community 57
- Community 58
- Community 59
- Community 60
- Community 61
- Community 62
- Community 63
- Community 64
- Community 65
- Community 66
- Community 67
- Community 68
- Community 69
- Community 70
- Community 71
- Community 72
- Community 73
- Community 74
- Community 75
- Community 76
- Community 77
- Community 79
- Community 82

## God Nodes (most connected - your core abstractions)
1. `PipelineError` - 56 edges
2. `Repository` - 41 edges
3. `QueuedJob` - 40 edges
4. `Edl` - 36 edges
5. `StorageError` - 32 edges
6. `CalibrationError` - 29 edges
7. `Dashboard` - 29 edges
8. `FingerprintError` - 28 edges
9. `MediaCacheError` - 26 edges
10. `VisualDebugError` - 25 edges

## Surprising Connections (you probably didn't know these)
- `generate()` --calls--> `run_process_with_watchdog()`  [INFERRED]
  apps/desktop/src-tauri/src/qa_reel.rs → crates/pipeline/src/process.rs
- `run_if_proxy()` --calls--> `run_process_streaming()`  [INFERRED]
  apps/desktop/src-tauri/src/log_tools.rs → crates/pipeline/src/process.rs
- `Dashboard` --references--> `PipelineManager`  [EXTRACTED]
  apps/desktop/src-tauri/src/main.rs → crates/pipeline/src/lib.rs
- `Dashboard` --references--> `Repository`  [EXTRACTED]
  apps/desktop/src-tauri/src/main.rs → crates/storage/src/lib.rs
- `query_catalog()` --references--> `Repository`  [EXTRACTED]
  apps/desktop/src-tauri/src/main.rs → crates/storage/src/lib.rs

## Import Cycles
- 1-file cycle: `crates/pipeline/src/queue.rs -> crates/pipeline/src/queue.rs`
- 2-file cycle: `crates/qa-auditor/src/lib.rs -> crates/qa-auditor/src/match_plot.rs -> crates/qa-auditor/src/lib.rs`
- 2-file cycle: `crates/qa-auditor/src/contact_sheet.rs -> crates/qa-auditor/src/lib.rs -> crates/qa-auditor/src/contact_sheet.rs`
- 2-file cycle: `crates/matcher/src/matching.rs -> crates/matcher/src/matching/solver.rs -> crates/matcher/src/matching.rs`
- 2-file cycle: `crates/matcher/src/fingerprint.rs -> crates/matcher/src/fingerprint/cache.rs -> crates/matcher/src/fingerprint.rs`
- 2-file cycle: `crates/matcher/src/audio.rs -> crates/matcher/src/lib.rs -> crates/matcher/src/audio.rs`

## Hyperedges (group relationships)
- **Native Player Stack (libmpv, Tauri player, playback)** — apps_desktop_readme_libmpv, apps_desktop_readme_tauri_player, apps_desktop_readme_native_playback, apps_desktop_readme_onepace_libmpv_path [EXTRACTED 1.00]
- **QA Edit and Rebuild Flow** — apps_desktop_readme_qa_editor, apps_desktop_readme_edl_json, apps_desktop_readme_local_worker, apps_desktop_readme_tauri_player [EXTRACTED 1.00]
- **Workspace Data Files (onepace.db, jobs, sources.json)** — apps_desktop_readme_workspace, apps_desktop_readme_onepace_db, apps_desktop_readme_sources_json, apps_desktop_readme_episodes_override_json [EXTRACTED 1.00]

## Communities (83 total, 10 thin omitted)

### Community 0 - "Community 0"
Cohesion: 0.05
Nodes (39): AudioMode, Japanese, Russian, StereoAb, AudioTracks, Chapter, Control, Audio (+31 more)

### Community 1 - "Community 1"
Cohesion: 0.07
Nodes (43): CacheLease, CleanupOutcome, InUse, Missing, Removed, directory_exists(), donor_key(), ensure_directory() (+35 more)

### Community 2 - "Community 2"
Cohesion: 0.07
Nodes (45): EditableEdl, audio(), AudioSide, AudioWindow, CutAssessment, CutIssue, CutIssueCode, RiskyCut (+37 more)

### Community 3 - "Community 3"
Cohesion: 0.05
Nodes (35): JobLog, LogLevel, Debug, Error, Info, Trace, Warn, LogSource (+27 more)

### Community 4 - "Community 4"
Cohesion: 0.07
Nodes (25): QaFinding, CHRONOLOGICAL_ORDER, Episode, EPISODES_SELECT, Job, JobCheckpoint, JOBS_SELECT, MIGRATOR (+17 more)

### Community 5 - "Community 5"
Cohesion: 0.07
Nodes (23): Cursor, decode(), decodes_existing_tracing_logs(), DEFAULT_LINES, Fields, FILE, follows_late_creation_partial_lines_rotation_and_truncation(), get_job_logs() (+15 more)

### Community 6 - "Community 6"
Cohesion: 0.05
Nodes (14): active_tools(), command(), FILE, generate(), seconds(), DEFAULT_CATALOG_URL, JobLeases, JobSourcesFile (+6 more)

### Community 7 - "Community 7"
Cohesion: 0.08
Nodes (35): install_tracing(), apply_cut_nudge(), base64_encodes_unpadded_and_padded_chunks(), build_cut_views(), build_markers(), build_timeline_spans(), cut_nudge_updates_destination_and_donor_edges_within_500ms_bounds(), CutBoundaryView (+27 more)

### Community 8 - "Community 8"
Cohesion: 0.07
Nodes (4): check(), owned(), ProcessTree, resume_primary_thread()

### Community 9 - "Community 9"
Cohesion: 0.14
Nodes (27): audit(), AuditError, Edl, Io, Json, Timeout, Tool, AuditOptions (+19 more)

### Community 10 - "Community 10"
Cohesion: 0.07
Nodes (22): PipelineError, AudioNotReady, CpuLimit, Database, DeleteActiveJob, EmptyBatch, InvalidControl, Io (+14 more)

### Community 11 - "Community 11"
Cohesion: 0.10
Nodes (29): absolute(), capture(), CapturedFrame, ContactSheetOptions, FRAME_H, FRAME_W, grab_error(), GUTTER (+21 more)

### Community 12 - "Community 12"
Cohesion: 0.19
Nodes (31): path(), apply_edl_adjustments(), bridge(), BridgeResult, build_qa_view(), Dashboard, delete_job(), episode_title() (+23 more)

### Community 13 - "Community 13"
Cohesion: 0.12
Nodes (14): Api, ClientMessage, EndFile, Event, Handle, load_library(), Mpv, open_library() (+6 more)

### Community 14 - "Community 14"
Cohesion: 0.10
Nodes (15): DonorCatalog, DonorError, CatalogHttp, CatalogJson, EmptyRemux, Fallback, InvalidScheme, Io (+7 more)

### Community 15 - "Community 15"
Cohesion: 0.10
Nodes (22): extract_cached(), HEADER_BYTES, MAGIC, read(), read_exact(), RECORD_BYTES, save(), save_fingerprints() (+14 more)

### Community 16 - "Community 16"
Cohesion: 0.14
Nodes (25): AB_FILES, AB_MS, Accepted, calibrate(), InsufficientSamples, CalibrationReport, centered_window(), Donor (+17 more)

### Community 17 - "Community 17"
Cohesion: 0.11
Nodes (20): Episode, Selection, subscribe(), catalogArcs(), CatalogDialog(), CatalogSync, DeleteJobDialog(), Dialog() (+12 more)

### Community 18 - "Community 18"
Cohesion: 0.15
Nodes (16): compact_ranges(), EpisodeRange, EpisodeRegistry, invalid_ranges(), parse_numbers(), parse_original_episodes(), RegistryError, Http (+8 more)

### Community 19 - "Community 19"
Cohesion: 0.14
Nodes (27): FrameFingerprint, DHASH_DISTANCE, donor_window(), DonorFrames, EDL_FILE, match_fingerprints(), match_media(), MATCHER_QA_FILE (+19 more)

### Community 20 - "Community 20"
Cohesion: 0.08
Nodes (19): load_fingerprints(), dhash(), FILTER, InvalidTimestamp, FRAME_BYTES, FRAME_HEIGHT, FRAME_WIDTH, luminance_variance() (+11 more)

### Community 21 - "Community 21"
Cohesion: 0.11
Nodes (20): audit(), AuditArgs, BuildAudioArgs, CalibrateArgs, Cli, Command, Audit, BuildAudio (+12 more)

### Community 22 - "Community 22"
Cohesion: 0.10
Nodes (14): FinalQaReport, QaScore, QaVerdict, Fail, Pass, Warn, u8, AuditReport (+6 more)

### Community 23 - "Community 23"
Cohesion: 0.11
Nodes (18): read_optional_json(), DEFAULT_CATALOG_URL, download_fetches_sources_propagates_progress_and_holds_donor_lease_until_finish(), download_uses_job_directory_sources_json_when_present(), EPISODE_ID, FetcherConfig, JobLeases, JobSourcesFile (+10 more)

### Community 24 - "Community 24"
Cohesion: 0.12
Nodes (15): Hit, MAX_BUCKET, MAX_HITS, MultiIndex, MultiIndex<'a>, Position, Row, subkey() (+7 more)

### Community 25 - "Community 25"
Cohesion: 0.10
Nodes (26): devDependencies, tailwindcss@^4.0.0, @tailwindcss/vite@^4.0.0, @tauri-apps/cli@^2.0.0, @types/react@^19.0.0, @types/react-dom@^19.0.0, typescript@~5.9.0, vite@^7.0.0 (+18 more)

### Community 26 - "Community 26"
Cohesion: 0.15
Nodes (17): ArchiveEntry, ArchiveFile, deduplicates_by_crc_and_keeps_distinct_files_in_a_batch(), DEFAULT_ARCHIVE_URL, nyaa_torrent_url(), OnePaceArchive, OnePaceProvider, OnePaceRelease (+9 more)

### Community 27 - "Community 27"
Cohesion: 0.14
Nodes (8): MediaTools, LocalRunner, persist_manifest(), report_step_progress(), TransferLog, write_download_checkpoint(), write_edl_visuals(), Manifest

### Community 28 - "Community 28"
Cohesion: 0.17
Nodes (21): analyze(), audio_output(), AudioSelection, classify(), correlate(), correlated_japanese(), DonorAudioTrack, emphasized() (+13 more)

### Community 29 - "Community 29"
Cohesion: 0.11
Nodes (20): CutBoundaryView, CutNudge, EdlAdjustments, Finding, HighlightMarkerEvent, Job, ProgressEvent, QaArtifactsView (+12 more)

### Community 30 - "Community 30"
Cohesion: 0.16
Nodes (16): AssemblyOptions, ffmpeg(), archival(), mobile_input(), mobile_output(), telegram(), assembles_mixed_donors_and_japanese_gap_preserving_mkv_and_capping_mp4(), crossfade_overlaps_both_handles_without_losing_timeline_frames() (+8 more)

### Community 31 - "Community 31"
Cohesion: 0.11
Nodes (22): OnePace Sync Player HTML page, /src/player.tsx module entry, Browser Preview with Sample Data, Background Catalog Sync, Job Dashboard, donor_ru_stream Override, edl.json, episodes_override.json (+14 more)

### Community 32 - "Community 32"
Cohesion: 0.13
Nodes (10): check_fallback(), stalled_torrent_falls_back_to_hls_and_remuxes_locally(), stalled_torrent_falls_back_to_http_and_remuxes_locally(), catalog(), EPISODE_ID, falls_back_to_persisted_cache_on_404_and_when_offline(), fetch_caches_disjoint_ranges_and_refresh_retries_temporary_errors(), range() (+2 more)

### Community 33 - "Community 33"
Cohesion: 0.21
Nodes (15): a_reopened_worker_retries_an_interrupted_stage(), active_pause_checkpoints_and_active_cancel_interrupts_the_stage(), batches_are_atomic_and_arc_is_in_episode_order(), BlockingStage, controls_and_wait_user_track_persist_across_manager_reopen(), deleting_a_job_is_scoped_to_its_queue_entry_and_rejects_active_work(), failed_stage_can_resume_from_the_last_committed_stage(), FailsOnce (+7 more)

### Community 34 - "Community 34"
Cohesion: 0.11
Nodes (6): DonorDownloader, DonorDownloadOptions, ATTEMPTS, DEFAULT_CATALOG_URL, metadata_client(), RETRY_DELAY

### Community 35 - "Community 35"
Cohesion: 0.16
Nodes (15): assemble(), AssemblyOutput, Clip, extract(), FINAL_MKV_FILE, FRAME_BYTES, FRAMES_PER_MS, half_fade() (+7 more)

### Community 36 - "Community 36"
Cohesion: 0.22
Nodes (7): checkpoint(), get(), QueuedJob, replace_issues(), Row, save_manifest_snapshot(), SELECT

### Community 37 - "Community 37"
Cohesion: 0.15
Nodes (15): api, MediaKind, QaView, TimelineMarker, AudioMode, Control, formatTime(), native (+7 more)

### Community 38 - "Community 38"
Cohesion: 0.22
Nodes (16): analyze_timing(), Disposition, elapsed_ticks(), ffprobe(), fraction(), inspect(), MediaProbe, MediaStream (+8 more)

### Community 39 - "Community 39"
Cohesion: 0.12
Nodes (7): commit_part(), downloads_the_crc_matched_file_from_a_local_batch_torrent(), POLL_INTERVAL, publish(), publishes_verified_part_without_overwriting_a_destination(), SwarmStall, TORRENT_FOLDER

### Community 41 - "Community 41"
Cohesion: 0.17
Nodes (15): native, displayTime(), Filter, filters, formatLine(), JobConsole(), copy(), download() (+7 more)

### Community 42 - "Community 42"
Cohesion: 0.11
Nodes (17): app, security, windows, build, beforeBuildCommand, beforeDevCommand, devUrl, frontendDist (+9 more)

### Community 43 - "Community 43"
Cohesion: 0.23
Nodes (8): audio_options(), build_audio(), calibrate(), lock_manifest(), match_episode(), write_manifest(), LocalRunner, write_download_checkpoint()

### Community 44 - "Community 44"
Cohesion: 0.22
Nodes (5): contains_ass(), Stalled, DownloadProgress, TorrentDownloader, TorrentRequest

### Community 45 - "Community 45"
Cohesion: 0.26
Nodes (7): QueuedJob, StageError, StageOutcome, Advance, Finish, WaitUserTrack, StageProgress

### Community 46 - "Community 46"
Cohesion: 0.17
Nodes (15): AudioTrack, clock_seconds(), Disposition, Format, Language, Japanese, Other, Russian (+7 more)

### Community 47 - "Community 47"
Cohesion: 0.15
Nodes (15): EdlSegmentKind, Gap, Match, MATCH_PLOT_FILE, shorten(), GAP_SHADE, generate_match_plot(), LEGEND_COLS (+7 more)

### Community 48 - "Community 48"
Cohesion: 0.18
Nodes (9): generate_cuts_contact_sheet(), BACKGROUND, canvas(), clock(), CUTS_CONTACT_SHEET_FILE, INK, MUTED, save() (+1 more)

### Community 49 - "Community 49"
Cohesion: 0.20
Nodes (11): CalibrationError, InUse, InvalidDrift, InvalidEdl, Io, Json, Tool, Track (+3 more)

### Community 50 - "Community 50"
Cohesion: 0.23
Nodes (11): ani_media_and_shachiburi_share_catalog_and_torznab_aliases(), contains_keyword(), DEFAULT_DUB_STUDIOS, DubStudio, AniDub, AniLibria, AniMedia, Shachiburi (+3 more)

### Community 51 - "Community 51"
Cohesion: 0.15
Nodes (15): DownloadError, ChecksumMismatch, InvalidDestination, Io, MissingVideo, NoReleases, NoSource, PoorSwarm (+7 more)

### Community 52 - "Community 52"
Cohesion: 0.17
Nodes (8): MANIFEST_CHECKPOINT_KEY, ManifestCheckpoint, snapshot(), FinalVerdict, AutoApprove, Failed, NeedsReview, JobStatus

### Community 53 - "Community 53"
Cohesion: 0.18
Nodes (5): Batch, BatchRequest, EpisodeSelection, Arc, Episodes

### Community 54 - "Community 54"
Cohesion: 0.23
Nodes (11): QaIssue, StageQa, ingest(), INGEST_QA_FILE, IngestError, InUse, Io, Json (+3 more)

### Community 55 - "Community 55"
Cohesion: 0.42
Nodes (11): gap(), anchors_keep_static_scenes_on_one_diagonal_and_reject_short_matches(), assert_match(), bridges_a_three_second_black_span_and_leaves_longer_black_spans_as_gaps(), codes(), donor(), frames(), phash_is_brightness_tolerant_and_recovery_stays_inside_long_gaps() (+3 more)

### Community 56 - "Community 56"
Cohesion: 0.15
Nodes (12): compilerOptions, jsx, lib, module, moduleResolution, noEmit, noUnusedLocals, noUnusedParameters (+4 more)

### Community 57 - "Community 57"
Cohesion: 0.27
Nodes (10): measure(), CorrelationMethod, JapaneseWaveform, RussianEnvelope, envelope(), ENVELOPE_HOP, lag(), Peak (+2 more)

### Community 58 - "Community 58"
Cohesion: 0.17
Nodes (9): Stage, .ALL, Audit, BuildAudio, Calibrate, Download, Ingest, Match (+1 more)

### Community 59 - "Community 59"
Cohesion: 0.25
Nodes (5): diagnostics(), run_tool(), fixture(), ingest_produces_qa_and_previews_for_untagged_avi_tracks(), watchdog_stops_a_slow_media_tool()

### Community 60 - "Community 60"
Cohesion: 0.18
Nodes (11): dependencies, @fontsource-variable/manrope@^5.2.0, lucide-react@^0.468.0, react@^19.0.0, react-dom@^19.0.0, @tauri-apps/api@^2.0.0, @fontsource-variable/manrope, lucide-react (+3 more)

### Community 61 - "Community 61"
Cohesion: 0.25
Nodes (9): read_local_donor_catalog(), DonorQuality, BdRip, Other, WebDl, DonorRelease, rank_releases(), release() (+1 more)

### Community 62 - "Community 62"
Cohesion: 0.33
Nodes (9): interpolate(), calibrates_real_media_and_writes_ten_second_stereo_samples(), fft_measures_waveform_lag_and_russian_envelope_lag(), fits_signed_global_offset_and_atempo_direction(), matched(), measured_waveform_lags_recover_end_to_end_drift(), noise(), selects_longest_high_confidence_windows_across_the_timeline() (+1 more)

### Community 64 - "Community 64"
Cohesion: 0.22
Nodes (9): draw_error(), VisualDebugError, CanvasTooLarge, Draw, FrameGrab, Image, InvalidEdl, Io (+1 more)

### Community 65 - "Community 65"
Cohesion: 0.22
Nodes (9): JobStatus, AutoApprove, Failed, NeedsReview, Pending, Running, WaitUserTrack, disposition() (+1 more)

### Community 66 - "Community 66"
Cohesion: 0.67
Nodes (9): audio-engine, core-types, fetcher, matcher, onepace-cli, onepace-desktop, pipeline, qa-auditor (+1 more)

### Community 67 - "Community 67"
Cohesion: 0.25
Nodes (8): Action, Cancel, Enqueue, Pause, Reprioritize, Resume, Status, RunJobArgs

### Community 68 - "Community 68"
Cohesion: 0.29
Nodes (6): PipelineError, InvalidInput, InvalidQaScore, Io, Json, StageFailed

### Community 69 - "Community 69"
Cohesion: 0.33
Nodes (5): Control, Cancel, Pause, Prioritize, Resume

### Community 71 - "Community 71"
Cohesion: 0.40
Nodes (5): Language, Japanese, Other, Russian, Unknown

### Community 72 - "Community 72"
Cohesion: 0.40
Nodes (5): QueueState, Cancelled, Finished, Paused, Queued

### Community 73 - "Community 73"
Cohesion: 0.50
Nodes (4): DonorTransport, Hls, Http, Torrent

### Community 75 - "Community 75"
Cohesion: 0.67
Nodes (3): Selection, Arc, Episodes

### Community 76 - "Community 76"
Cohesion: 0.67
Nodes (3): TorrentSelection, DonorFile, OnePaceCrc

## Knowledge Gaps
- **206 isolated node(s):** `Loaded`, `Shutdown`, `InUse`, `Missing`, `Removed` (+201 more)
  These have ≤1 connection - possible missing edges or undocumented components. (Counts symbols only; 555 node(s) total have ≤1 connection when file, concept and rationale nodes are included.)
- **10 thin communities (<3 nodes) omitted from report** — run `graphify query` to explore isolated nodes.

## Suggested Questions
_Questions this graph is uniquely positioned to answer:_

- **Why does `PipelineError` connect `Community 10` to `Community 36`, `Community 69`, `Community 7`, `Community 72`, `Community 40`, `Community 52`, `Community 53`?**
  _High betweenness centrality (0.046) - this node is a cross-community bridge._
- **Are the 4 inferred relationships involving `QueuedJob` (e.g. with `.run_stage()` and `.run_stage()`) actually correct?**
  _`QueuedJob` has 4 INFERRED edges - model-reasoned connections that need verification._
- **What connects `Loaded`, `Shutdown`, `InUse` to the rest of the system?**
  _206 weakly-connected nodes found - possible documentation gaps or missing edges._
- **Should `Community 0` be split into smaller, more focused modules?**
  _Cohesion score 0.054203180785459264 - nodes in this community are weakly interconnected._
- **Why does `Repository` connect `Community 4` to `Community 1`, `Community 34`, `Community 6`, `Community 7`, `Community 43`, `Community 12`, `Community 18`, `Community 22`, `Community 23`, `Community 27`?**
  _High betweenness centrality (0.043) - this node is a cross-community bridge._
- **Should `Community 1` be split into smaller, more focused modules?**
  _Cohesion score 0.06905370843989769 - nodes in this community are weakly interconnected._
- **Why does `Edl` connect `Community 2` to `Community 35`, `Community 6`, `Community 7`, `Community 9`, `Community 43`, `Community 12`, `Community 11`, `Community 47`, `Community 16`, `Community 48`, `Community 19`, `Community 21`, `Community 22`, `Community 27`?**
  _High betweenness centrality (0.032) - this node is a cross-community bridge._