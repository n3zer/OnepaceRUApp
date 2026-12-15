import type { Episode, Job, QaView, Selection, Stage, Status } from './api'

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
].map(([id, arc, number, title]) => ({ id: String(id), arc: String(arc), episode_number: Number(number), title: String(title) }))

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

const listeners = new Set<() => void>()
const notify = () => listeners.forEach((callback) => callback())

function change(id: string, update: (job: Job) => Job) {
  jobs = jobs.map((job) => job.event.job_id === id ? update(job) : job)
  notify()
}

export const preview = {
  async catalog() { return episodes },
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
    return {
      report: job?.qa_score == null ? null : {
        quality_score: job.qa_score, verdict: job.event.status, critical_risky_cuts: job.qa_score < 90 ? 1 : 0,
        qa: { coverage_pct: 97.4, gap_pct: 2.6 },
      },
      issues: job?.event.status === 'NeedsReview' ? [
        { stage: 'audit', code: 'RISKY_CUT', message: 'Speech energy remains at the edit point.', timestamp_ms: 645_200 },
        { stage: 'audit', code: 'GAP_TRANSITION', message: 'Japanese audio transition at the end of the gap.', timestamp_ms: 649_420 },
      ] : [],
    }
  },
  async play() { throw new Error('Open the desktop app to play a local MKV.') },
  subscribe(refresh: () => void) {
    listeners.add(refresh)
    return () => { listeners.delete(refresh) }
  },
}
