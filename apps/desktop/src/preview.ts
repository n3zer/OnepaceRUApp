import type {
  CutBoundaryView,
  EdlAdjustments,
  EdlSegment,
  Episode,
  Job,
  PlayerTimelineData,
  PreviewSliceView,
  QaView,
  Selection,
  Stage,
  Status,
} from './api'

const episodes: Episode[] = [
  ['wci-11', 'Whole Cake Island', 11, 'The Road to Totto Land'],
  ['wci-12', 'Whole Cake Island', 12, 'Into the Seducing Woods'],
  ['wci-13', 'Whole Cake Island', 13, 'A Deal with the Enemy'],
  ['wci-14', 'Whole Cake Island', 14, 'The Sweet Commanders'],
  ['wci-15', 'Whole Cake Island', 15, 'A Promise in the Rain'],
  ['zou-06', 'Zou', 6, 'The Secret of the Minks'],
  ['zou-07', 'Zou', 7, 'A Letter from Sanji'],
  ['dr-01', 'Dressrosa', 1, 'Arrival in Dressrosa'],
  ['dr-02', 'Dressrosa', 2, 'The Corrida Colosseum'],
].map(([id, arc, number, title]) => ({
  id: String(id), arc: String(arc), episode_number: Number(number), title: String(title),
  arc_order: arc === 'Dressrosa' ? 31 : arc === 'Zou' ? 32 : 33,
  earliest_original_episode_number: null,
}))

function example(episode_id: string, stage: Stage, progress_pct: number, status: Status, last_completed_stage: Stage | null, qa_score: number | null, studio = 'AniLibria'): Job {
  return {
    batch_id: episode_id.startsWith('wci') ? 'dfa183a9-demo' : '840e42cc-demo',
    episode_id, studio, last_completed_stage, error: status === 'Failed' ? 'The donor audio stream could not be read.' : null,
    qa_score, playable: qa_score !== null, reviewable: qa_score !== null, telegram_ready: qa_score !== null,
    event: { job_id: `preview-${episode_id}`, stage, progress_pct, status, queue_state: ['AutoApprove', 'NeedsReview', 'Failed'].includes(status) ? 'Finished' : 'Queued' },
  }
}

let jobs: Job[] = [
  example('wci-12', 'match', 40, 'Running', 'ingest', null),
  example('wci-13', 'calibrate', 52, 'Running', 'match', null),
  example('wci-14', 'audit', 100, 'NeedsReview', 'audit', 84),
  example('wci-11', 'audit', 100, 'AutoApprove', 'audit', 96),
  example('wci-15', 'download', 0, 'Pending', null, null),
  example('zou-06', 'audit', 100, 'AutoApprove', 'audit', 94, 'AniDUB'),
  example('zou-07', 'ingest', 19, 'Failed', 'download', null, 'AniDUB'),
]

const manualOffsets = new Map<string, number>()
const cutShifts = new Map<string, Record<number, number>>()

const listeners = new Set<() => void>()
const notify = () => listeners.forEach((callback) => callback())

function change(id: string, update: (job: Job) => Job) {
  jobs = jobs.map((job) => job.event.job_id === id ? update(job) : job)
  notify()
}

function previewSvg(label: string, subtitle: string) {
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" width="960" height="420" viewBox="0 0 960 420"><rect width="960" height="420" fill="#101721"/><rect x="32" y="32" width="896" height="356" rx="10" fill="#151f2c" stroke="#2b3a4c"/><polyline fill="none" stroke="#75e2be" stroke-width="4" points="70,330 290,210 310,210 560,120 595,120 880,68"/><circle cx="300" cy="210" r="7" fill="#f25f6a"/><text x="60" y="78" fill="#e6edf2" font-family="sans-serif" font-size="20" font-weight="700">${label}</text><text x="60" y="106" fill="#9aa8ba" font-family="sans-serif" font-size="14">${subtitle}</text></svg>`
  return `data:image/svg+xml;utf8,${encodeURIComponent(svg)}`
}

export const preview = {
  async catalog() { return episodes },
  async syncCatalog() { return episodes },
  async jobs() { return jobs },
  async queue(selection: Selection, studio: string) {
    const batch = crypto.randomUUID()
    const selected = selection.kind === 'arc'
      ? episodes.filter((episode) => episode.arc === selection.name).map((episode) => episode.id)
      : selection.ids
    jobs = [...selected.map((id) => {
      const job = example(id, 'download', 0, 'Pending', null, null, studio)
      return { ...job, batch_id: batch, event: { ...job.event, job_id: crypto.randomUUID() } }
    }), ...jobs]
    notify()
  },
  async pause(id: string) {
    change(id, (job) => ({ ...job, event: { ...job.event, status: 'Pending', queue_state: 'Paused' } }))
  },
  async deleteJob(id: string) {
    jobs = jobs.filter((job) => job.event.job_id !== id)
    cutShifts.delete(id)
    manualOffsets.delete(id)
    notify()
  },
  async retry(id: string) {
    change(id, (job) => {
      const review = job.event.status === 'NeedsReview'
      return {
        ...job, error: null, last_completed_stage: review ? 'calibrate' : job.last_completed_stage,
        event: { ...job.event, stage: review ? 'build-audio' : job.event.stage, progress_pct: review ? 400 / 7 : job.event.progress_pct, status: 'Pending', queue_state: 'Queued' },
      }
    })
  },
  async inspect(id: string): Promise<QaView> {
    const job = jobs.find((item) => item.event.job_id === id)
    const episode = episodes.find((item) => item.id === job?.episode_id)
    const shifts = cutShifts.get(id) ?? {}
    const cut0 = 645_200 + (shifts[0] ?? 0)
    const cut1 = 682_000 + (shifts[1] ?? 0)
    const manual = manualOffsets.get(id) ?? 0
    const risky = job?.event.status === 'NeedsReview'
    const cuts: CutBoundaryView[] = [
      {
        cut_index: 0, raw_ms: cut0, refined_ms: cut0, min_nudge_ms: -500, max_nudge_ms: 500,
        outgoing_kind: 'match', incoming_kind: 'gap', risky,
        risk_reason: risky ? 'Speech energy remains across the cut boundary' : null,
        pre_rms_50ms: 0.084, post_rms_50ms: 0.0,
      },
      {
        cut_index: 1, raw_ms: cut1, refined_ms: cut1, min_nudge_ms: -500, max_nudge_ms: 500,
        outgoing_kind: 'gap', incoming_kind: 'match', risky: false,
        risk_reason: null, pre_rms_50ms: 0.0, post_rms_50ms: 0.012,
      },
    ]
    const issues = risky ? [
      { stage: 'audit', code: 'RISKY_CUT', message: 'Speech energy remains at the edit point.', timestamp_ms: cut0 },
      { stage: 'audit', code: 'GAP_TRANSITION', message: 'Japanese audio transition at the end of the gap.', timestamp_ms: cut1 },
    ] : []
    return {
      job_id: id,
      title: episode?.title ?? id,
      status: job?.event.status ?? 'Pending',
      queue_state: job?.event.queue_state ?? 'Queued',
      rebuilding: false,
      duration_ms: 1_420_000,
      calibrated_global_offset_ms: 38.5,
      manual_global_offset_ms: manual,
      spans: [
        { kind: 'match', start_ms: 0, end_ms: cut0, donor_file: 'episode-791.mkv', src_start_ms: 92_000, src_end_ms: 737_200, confidence: 0.96, manual_offset_ms: manual || null },
        { kind: 'gap', start_ms: cut0, end_ms: cut1, donor_file: null, src_start_ms: null, src_end_ms: null, confidence: null, manual_offset_ms: null },
        { kind: 'match', start_ms: cut1, end_ms: 1_420_000, donor_file: 'episode-792.mkv', src_start_ms: 115_000, src_end_ms: 853_000, confidence: 0.94, manual_offset_ms: manual || null },
      ],
      markers: risky ? [
        { id: 'issue-0', stage: 'audit', code: 'RISKY_CUT', message: 'Speech energy remains at the edit point.', timestamp_ms: cut0, cut_index: 0, pre_rms_50ms: 0.084, post_rms_50ms: 0.0 },
      ] : [],
      cuts,
      artifacts: { final_mkv: job?.playable ?? false, qa_reel: risky, match_plot: true, cuts_contact_sheet: true },
      report: job?.qa_score == null ? null : {
        quality_score: job.qa_score, verdict: job.event.status, critical_risky_cuts: risky ? 1 : 0,
        qa: { coverage_pct: 97.4, gap_pct: 2.6 },
      },
      issues,
    }
  },
  async artifactImage(_jobId: string, kind: 'match_plot' | 'cuts_contact_sheet') {
    return kind === 'match_plot'
      ? previewSvg('Match Plot Preview', 'Destination timeline vs donor source alignment (match_plot.png)')
      : previewSvg('Cuts Contact Sheet Preview', 'Before / after frame transitions across EDL cuts (cuts_contact_sheet.jpg)')
  },
  async play() { throw new Error('Open the desktop app to play a local MKV in libmpv.') },
  async playQaReel() { throw new Error('Open the desktop app to play qa_reel.mp4 in libmpv.') },
  async seekMarker() { throw new Error('Open the desktop app to seek libmpv.') },
  async applyEdl(id: string, adjustments: EdlAdjustments): Promise<QaView> {
    manualOffsets.set(id, (manualOffsets.get(id) ?? 0) + adjustments.global_offset_delta_ms)
    const current = { ...(cutShifts.get(id) ?? {}) }
    for (const nudge of adjustments.nudges) {
      current[nudge.cut_index] = (current[nudge.cut_index] ?? 0) + nudge.delta_ms
    }
    cutShifts.set(id, current)
    change(id, (job) => ({ ...job, qa_score: 95, event: { ...job.event, status: 'AutoApprove', queue_state: 'Finished' } }))
    return preview.inspect(id)
  },
  async getTimelineData(id: string): Promise<PlayerTimelineData> {
    const view = await preview.inspect(id)
    const buckets = 360
    const bucketMs = Math.max(50, Math.floor(view.duration_ms / buckets))
    const wave = (seed: number) =>
      Array.from({ length: buckets }, (_, i) => {
        const v = Math.abs(Math.sin((i + 1) * seed) * 0.65 + Math.cos(i * 0.37) * 0.25)
        return Math.round(Math.min(1, v) * 1000) / 1000
      })
    const segments: EdlSegment[] = view.spans.map((span, idx) =>
      span.kind === 'match'
        ? {
            kind: 'Match',
            dst_start_ms: span.start_ms,
            dst_end_ms: span.end_ms,
            donor_file: span.donor_file ?? 'donor.mkv',
            src_start_ms: span.src_start_ms ?? span.start_ms,
            src_end_ms: span.src_end_ms ?? span.end_ms,
            confidence: span.confidence ?? 0.95,
            avg_hamming: 1.5,
            manual_offset_ms: span.manual_offset_ms,
            tempo_factor: 1.0,
            text: idx === 0 ? 'We are going to Fishman Island!' : 'Set sail for the deep sea!',
            isolate_vocals: false,
            ducking_db: -11.0,
          }
        : {
            kind: 'Gap',
            dst_start_ms: span.start_ms,
            dst_end_ms: span.end_ms,
            tempo_factor: 1.0,
            text: null,
            isolate_vocals: false,
            ducking_db: -11.0,
          },
    )
    return {
      job_id: id,
      duration_ms: view.duration_ms,
      segments,
      subtitles: [
        { start_ms: 4_000, end_ms: 8_500, text: 'We are going to Fishman Island!' },
        { start_ms: 644_000, end_ms: 648_000, text: 'Watch out for the Sea King!' },
        { start_ms: 682_000, end_ms: 686_000, text: 'Set sail for the deep sea!' },
      ],
      markers: view.markers,
      waveform: { bucket_ms: bucketMs, jp: wave(0.23), ru: wave(0.41) },
    }
  },
  async previewEdlEdit(id: string, centerMs: number): Promise<PreviewSliceView> {
    return {
      job_id: id,
      path: `jobs/${id}/preview_slice.m4a`,
      center_ms: Math.max(0, Math.round(centerMs)),
      window_ms: 8_000,
    }
  },
  async applyEdlAndRebuild(id: string, _segments: EdlSegment[], approveAfter: boolean): Promise<QaView> {
    change(id, (job) => ({
      ...job,
      qa_score: approveAfter ? 96 : 92,
      event: { ...job.event, status: approveAfter ? 'AutoApprove' : 'NeedsReview', queue_state: 'Finished' },
    }))
    return preview.inspect(id)
  },
  subscribe(refresh: () => void) {
    listeners.add(refresh)
    return () => { listeners.delete(refresh) }
  },
}
