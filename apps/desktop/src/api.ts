import { invoke, isTauri } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import { preview } from './preview'

export type Stage = 'download' | 'ingest' | 'match' | 'calibrate' | 'build-audio' | 'audit' | 'upload'
export type Status = 'Pending' | 'Running' | 'WaitUserTrack' | 'AutoApprove' | 'NeedsReview' | 'Failed'
export type QueueState = 'Queued' | 'Paused' | 'Cancelled' | 'Finished'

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

export interface QaView {
  report: {
    quality_score: number
    verdict: Status
    critical_risky_cuts: number
    qa: { coverage_pct: number; gap_pct: number }
  } | null
  issues: Finding[]
}

export const native = isTauri()

export const api = native ? {
  catalog: () => invoke<Episode[]>('list_catalog'),
  jobs: () => invoke<Job[]>('list_jobs'),
  queue: (selection: Selection, studio: string) => invoke('queue_batch', { selection, studio }),
  pause: (jobId: string) => invoke('pause_job', { jobId }),
  retry: (jobId: string) => invoke('retry_job', { jobId }),
  inspect: (jobId: string) => invoke<QaView>('inspect_qa', { jobId }),
  play: (jobId: string) => invoke('play_job', { jobId }),
} : preview

export async function subscribe(refresh: () => void, error: (message: string) => void) {
  if (!native) return preview.subscribe(refresh)
  const listeners: (() => void)[] = []
  try {
    listeners.push(await listen<ProgressEvent>('pipeline-progress', refresh))
    listeners.push(await listen('pipeline-refresh', refresh))
    listeners.push(await listen<string>('pipeline-error', (event) => error(event.payload)))
  } catch (cause) {
    listeners.forEach((stop) => stop())
    throw cause
  }
  return () => listeners.forEach((stop) => stop())
}
