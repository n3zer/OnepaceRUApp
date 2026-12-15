import { invoke, isTauri } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import { preview } from './preview'

export type Stage = 'download' | 'ingest' | 'match' | 'calibrate' | 'build-audio' | 'audit' | 'upload'
export type Status = 'Pending' | 'Running' | 'WaitUserTrack' | 'AutoApprove' | 'NeedsReview' | 'Failed'
export type QueueState = 'Queued' | 'Paused' | 'Cancelled' | 'Finished'
export type MediaKind = 'final_mkv' | 'qa_reel'

export interface ProgressEvent {
  job_id: string
  stage: Stage
  progress_pct: number
  status: Status
  queue_state: QueueState
}

export interface Episode {
  id: string
  arc: string
  episode_number: number
  title: string
}

export interface Job {
  event: ProgressEvent
  batch_id: string
  episode_id: string
  studio: string
  last_completed_stage: Stage | null
  error: string | null
  qa_score: number | null
  playable: boolean
  reviewable: boolean
  telegram_ready: boolean
}

export type Selection = { kind: 'episodes'; ids: string[] } | { kind: 'arc'; name: string }

export interface Finding {
  stage: string
  code: string
  message: string
  timestamp_ms: number | null
}

export interface TimelineSpan {
  kind: 'match' | 'gap'
  start_ms: number
  end_ms: number
  donor_file: string | null
  src_start_ms: number | null
  src_end_ms: number | null
  confidence: number | null
  manual_offset_ms: number | null
}

export interface CutBoundaryView {
  cut_index: number
  raw_ms: number
  refined_ms: number | null
  min_nudge_ms: number
  max_nudge_ms: number
  outgoing_kind: 'match' | 'gap'
  incoming_kind: 'match' | 'gap'
  risky: boolean
  risk_reason: string | null
  pre_rms_50ms: number | null
  post_rms_50ms: number | null
}

export interface TimelineMarker {
  id: string
  stage: string
  code: string
  message: string
  timestamp_ms: number
  cut_index: number | null
  pre_rms_50ms: number | null
  post_rms_50ms: number | null
}

export interface QaArtifactsView {
  final_mkv: boolean
  qa_reel: boolean
  match_plot: boolean
  cuts_contact_sheet: boolean
}

export interface QaView {
  job_id: string
  title: string
  status: Status
  queue_state: QueueState
  rebuilding: boolean
  duration_ms: number
  calibrated_global_offset_ms: number
  manual_global_offset_ms: number
  spans: TimelineSpan[]
  markers: TimelineMarker[]
  cuts: CutBoundaryView[]
  artifacts: QaArtifactsView
  report: {
    quality_score: number
    verdict: Status
    critical_risky_cuts: number
    qa: { coverage_pct: number; gap_pct: number }
  } | null
  issues: Finding[]
}

export interface CutNudge {
  cut_index: number
  delta_ms: number
}

export interface EdlAdjustments {
  global_offset_delta_ms: number
  nudges: CutNudge[]
}

export interface HighlightMarkerEvent {
  job_id: string
  marker_ms: number
  marker_id: string | null
}

export const native = isTauri()

export const api = native ? {
  catalog: () => invoke<Episode[]>('list_catalog'),
  syncCatalog: () => invoke<Episode[]>('sync_catalog'),
  jobs: () => invoke<Job[]>('list_jobs'),
  queue: (selection: Selection, studio: string) => invoke<void>('queue_batch', { selection, studio }),
  pause: (jobId: string) => invoke<void>('pause_job', { jobId }),
  retry: (jobId: string) => invoke<void>('retry_job', { jobId }),
  inspect: (jobId: string) => invoke<QaView>('inspect_qa', { jobId }),
  artifactImage: (jobId: string, kind: 'match_plot' | 'cuts_contact_sheet') =>
    invoke<string>('qa_artifact_image', { jobId, kind }),
  play: (jobId: string) => invoke<void>('play_job', { jobId }),
  playQaReel: (jobId: string) => invoke<void>('play_qa_reel', { jobId }),
  seekMarker: (jobId: string, markerMs: number, markerId?: string | null) =>
    invoke<void>('seek_job_marker', { jobId, markerMs: Math.max(0, Math.round(markerMs)), markerId: markerId ?? null }),
  applyEdl: (jobId: string, adjustments: EdlAdjustments) =>
    invoke<QaView>('apply_edl_adjustments', { jobId, adjustments }),
} : preview

export async function subscribe(
  refresh: () => void,
  error: (message: string) => void,
  onCatalog?: (episodes: Episode[]) => void,
) {
  if (!native) return preview.subscribe(refresh)
  const listeners: (() => void)[] = []
  try {
    listeners.push(await listen<ProgressEvent>('pipeline-progress', refresh))
    listeners.push(await listen('pipeline-refresh', refresh))
    listeners.push(await listen('player-reloaded', refresh))
    listeners.push(await listen<Episode[]>('catalog-updated', (event) => onCatalog?.(event.payload)))
    listeners.push(await listen<string>('pipeline-error', (event) => error(event.payload)))
  } catch (cause) {
    listeners.forEach((stop) => stop())
    throw cause
  }
  return () => listeners.forEach((stop) => stop())
}
