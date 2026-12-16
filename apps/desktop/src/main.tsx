import { StrictMode, useCallback, useEffect, useRef, useState } from 'react'
import { createRoot } from 'react-dom/client'
import { Activity, AudioLines, Check, ChevronDown, ChevronRight, CircleAlert, CircleCheck, Clock3, Clapperboard, FolderOpen, Layers, LayoutDashboard, ListVideo, LoaderCircle, Pause, Play, Plus, RotateCcw, Search, Settings as SettingsIcon, ShieldCheck, Terminal, Trash2, X } from 'lucide-react'
import '@fontsource-variable/manrope'
import { api, native, subscribe, type AppSettings, type Episode, type Job, type QaView, type Selection, type Stage } from './api'
import { BatchArcDialog } from './batch-arc-dialog'
import { CatalogDialog, DeleteJobDialog, QaDialog, QueueDialog } from './dialogs'
import { DEFAULT_APP_SETTINGS, SettingsDialog } from './settings-dialog'
import { JobConsole } from './job-console'
import './styles.css'

const stageOrder: Stage[] = ['download', 'ingest', 'match', 'calibrate', 'build-audio', 'audit', 'upload']
const stageNames = ['Download', 'Ingest', 'Match', 'Calibrate', 'Audio', 'QA', 'TG Sync']
const filters = ['All jobs', 'In progress', 'Needs review', 'Completed'] as const
type Filter = typeof filters[number]

function disposition(job: Job) {
  const { status, queue_state } = job.event
  if (queue_state === 'Cancelled') return { label: 'Cancelled', tone: 'muted' }
  if (status === 'WaitUserTrack') return { label: 'Select track', tone: 'warning' }
  if (queue_state === 'Paused') return { label: 'Paused', tone: 'warning' }
  switch (status) {
    case 'Running': return { label: 'Running', tone: 'working' }
    case 'AutoApprove': return { label: 'Approved', tone: 'success' }
    case 'NeedsReview': return { label: 'Needs review', tone: 'warning' }
    case 'Failed': return { label: 'Failed', tone: 'danger' }
    default: return { label: 'Queued', tone: 'muted' }
  }
}

function StageTrack({ job }: { job: Job }) {
  const current = stageOrder.indexOf(job.event.stage)
  const completed = job.last_completed_stage ? stageOrder.indexOf(job.last_completed_stage) : current - 1
  return <ol className="stage-track" aria-label="Stage progress">{stageNames.slice(1).map((name, index) => {
    const ordinal = index + 1
    const exported = ordinal === 6 && job.telegram_ready && current < 6
    const complete = ordinal <= completed
    const active = ordinal === current && !complete && job.event.status === 'Running' && job.event.queue_state !== 'Paused'
    const failed = ordinal === current && !complete && job.event.status === 'Failed'
    const percent = Math.max(0, Math.min(100, Math.round(job.event.progress_pct * 7 - ordinal * 100)))
    const label = complete ? 'Complete' : exported ? 'File ready' : active ? `${percent}%` : failed ? 'Failed' : 'Pending'
    return <li key={name} aria-label={`${name} ${label}`} title={`${name}: ${label}`} className={complete ? 'done' : exported ? 'exported' : active ? 'current' : failed ? 'step-failed' : 'later'}>
      <span className="step-line"><span className="step-dot">{complete && <Check size={9} strokeWidth={3.2} />}{failed && <X size={9} strokeWidth={3} />}{exported && <ChevronRight size={9} strokeWidth={3} />}</span></span>
      <span className="step-label">{name}</span>{active && percent > 0 && <small className="step-progress">{percent}%</small>}
    </li>
  })}</ol>
}

function JobRow({ job, episode, busy, action, onOpenFolder, onConsole, onDelete }: { job: Job; episode?: Episode; busy: boolean; action: (name: 'pause' | 'retry' | 'inspect' | 'play', job: Job) => void; onOpenFolder: (job: Job) => void; onConsole: (job: Job) => void; onDelete: (job: Job) => void }) {
  const status = disposition(job)
  const retryable = job.event.queue_state === 'Paused' || (job.event.queue_state === 'Finished' && ['Failed', 'NeedsReview'].includes(job.event.status))
  const pausable = job.event.queue_state === 'Queued'
  const running = pausable && job.event.status === 'Running'
  const qaTone = job.qa_score === null ? 'unscored' : job.qa_score >= 90 ? 'score-good' : job.qa_score >= 70 ? 'score-review' : 'score-bad'
  const title = episode?.title ?? job.episode_id
  return <tr>
    <td><div className="job-cell"><span className={`episode-icon ${status.tone}`}><Clapperboard size={18} strokeWidth={1.65} /></span><div className="job-name"><strong title={title}>{title}</strong><span>{episode ? `${episode.arc} · EP ${String(episode.episode_number).padStart(2, '0')}` : job.episode_id} · {job.studio}</span></div></div></td>
    <td><StageTrack job={job} /></td>
    <td><span className={`status-pill ${status.tone}`} title={job.error ?? undefined}><span />{status.label}</span></td>
    <td><span className={`score ${qaTone}`}>{job.qa_score === null ? '—' : job.qa_score}</span></td>
    <td><div className="row-actions">
      <button className="icon-button" title="Play" aria-label={`Play ${title}`} disabled={busy || !job.playable} onClick={() => action('play', job)}><Play size={15} /></button>
      <button className="icon-button" title="Inspect QA" aria-label={`Inspect QA for ${title}`} disabled={busy || (!job.reviewable && !job.error && !retryable)} onClick={() => action('inspect', job)}><ShieldCheck size={16} /></button>
      <button type="button" className="icon-button console-action" title="Console" aria-label={`Console for ${title}`} onClick={(event) => { event.stopPropagation(); onConsole(job) }}><Terminal size={16} /></button>
      <button type="button" className="icon-button open-folder-action" title="Open project folder" aria-label={`Open project folder for ${title}`} onClick={(event) => { event.stopPropagation(); onOpenFolder(job) }}><FolderOpen size={16} /></button>
      {retryable ? <button className="icon-button" title={job.event.queue_state === 'Paused' ? 'Resume' : 'Retry'} aria-label={`Retry or resume ${title}`} disabled={busy} onClick={() => action('retry', job)}><RotateCcw size={16} /></button>
      : <button className="icon-button" title="Pause" aria-label={`Pause ${title}`} disabled={busy || !pausable} onClick={() => action('pause', job)}><Pause size={16} /></button>}
      <button type="button" className="icon-button delete-job-action" title={running ? 'Pause processing before deleting' : 'Delete queue entry'} aria-label={`Delete ${title} from queue`} disabled={busy || running} onClick={() => onDelete(job)}><Trash2 size={15} /></button>
    </div></td>
  </tr>
}

const waveform = [12, 20, 15, 30, 24, 43, 35, 56, 30, 46, 64, 39, 70, 53, 88, 64, 39, 78, 51, 95, 72, 50, 69, 42, 52, 30, 44, 26, 36, 19, 25, 14]

function App() {
  const [jobs, setJobs] = useState<Job[]>([])
  const [catalog, setCatalog] = useState<Episode[]>([])
  const [filter, setFilter] = useState<Filter>('All jobs')
  const [batchId, setBatchId] = useState('')
  const [search, setSearch] = useState('')
  const [loading, setLoading] = useState(true)
  const [error, setError] = useState('')
  const [catalogOpen, setCatalogOpen] = useState(false)
  const [batchArcOpen, setBatchArcOpen] = useState(false)
  const [settingsOpen, setSettingsOpen] = useState(false)
  const [appSettings, setAppSettings] = useState<AppSettings>(DEFAULT_APP_SETTINGS)
  const [queueArc, setQueueArc] = useState<string | null>(null)
  const [syncingCatalog, setSyncingCatalog] = useState(false)
  const [catalogError, setCatalogError] = useState('')
  const catalogRevision = useRef(0)
  const [inspecting, setInspecting] = useState<{ jobId: string; title: string; data: QaView } | null>(null)
  const [consoleJob, setConsoleJob] = useState<Job | null>(null)
  const [deletingJob, setDeletingJob] = useState<Job | null>(null)
  const inspectingId = useRef<string | null>(null)
  inspectingId.current = inspecting?.jobId ?? null
  const [busy, setBusy] = useState<Set<string>>(() => new Set())
  const request = useRef(0)
  const episodeById = new Map(catalog.map((episode) => [episode.id, episode]))

  const refresh = useCallback(async () => {
    const revision = ++request.current
    try {
      const snapshot = await api.jobs()
      if (revision === request.current) {
        setJobs(snapshot)
        setBatchId((current) => current && !snapshot.some((job) => job.batch_id === current) ? '' : current)
        const openJobId = inspectingId.current
        if (openJobId) {
          api.inspect(openJobId).then((fresh) => {
            setInspecting((current) => current && current.jobId === openJobId ? { ...current, data: fresh } : current)
          }).catch(() => {})
        }
      }
    } catch (cause) {
      if (revision === request.current) setError(cause instanceof Error ? cause.message : String(cause))
    } finally { if (revision === request.current) setLoading(false) }
  }, [])

  useEffect(() => {
    let stop: (() => void) | undefined
    let timer: ReturnType<typeof setTimeout> | undefined
    let mounted = true
    const schedule = () => { clearTimeout(timer); timer = setTimeout(() => void refresh(), 90) }
    const readCatalog = async () => {
      const revision = catalogRevision.current
      try {
        const episodes = await api.catalog()
        if (mounted && revision === catalogRevision.current) setCatalog(episodes)
      } catch (cause) { if (mounted && revision === catalogRevision.current) setCatalogError(String(cause)) }
    }
    subscribe(schedule, (message) => { if (mounted) setError(message) }, (episodes) => {
      if (mounted) { catalogRevision.current += 1; setCatalog(episodes); setCatalogError('') }
    }).then((unsubscribe) => {
      if (mounted) { stop = unsubscribe; void readCatalog(); void refresh() } else unsubscribe()
    }, (cause: unknown) => { if (mounted) { setError(String(cause)); void readCatalog(); void refresh() } })
    void refresh()
    api.getAppSettings().then((loaded) => { if (mounted) setAppSettings(loaded) }).catch(() => {})
    const interval = native ? setInterval(schedule, 5_000) : undefined
    return () => { mounted = false; request.current += 1; stop?.(); clearTimeout(timer); clearInterval(interval) }
  }, [refresh])

  async function syncCatalog() {
    setSyncingCatalog(true)
    setCatalogError('')
    try {
      const episodes = await api.syncCatalog()
      catalogRevision.current += 1
      setCatalog(episodes)
      if (!episodes.length) setCatalogError('The catalog source returned no episodes.')
    } catch (cause) { setCatalogError(cause instanceof Error ? cause.message : String(cause)) }
    finally { setSyncingCatalog(false) }
  }

  const catalogSync = { sync: () => void syncCatalog(), syncing: syncingCatalog, syncError: catalogError }

  async function action(name: 'pause' | 'retry' | 'inspect' | 'play', job: Job) {
    const id = job.event.job_id
    setBusy((current) => new Set(current).add(id))
    try {
      if (name === 'inspect') {
        const data = await api.inspect(id)
        if (job.error && !data.issues.length) data.issues.push({ stage: job.event.stage, code: 'STAGE_ERROR', message: job.error, timestamp_ms: null })
        setInspecting({ jobId: id, title: episodeById.get(job.episode_id)?.title ?? 'Inspect QA', data })
      } else { await api[name](id); await refresh() }
    } catch (cause) { setError(cause instanceof Error ? cause.message : String(cause)) }
    finally { setBusy((current) => { const next = new Set(current); next.delete(id); return next }) }
  }

  async function queue(selection: Selection, studio: string) {
    await api.queue(selection, studio)
    setBatchId('')
    setFilter('All jobs')
    setSearch('')
    await refresh()
  }

  const batches = new Map<string, Job[]>()
  for (const job of jobs) {
    const batch = batches.get(job.batch_id)
    if (batch) batch.push(job)
    else batches.set(job.batch_id, [job])
  }
  const batchTitle = (items: Job[]) => {
    const arcs = new Set(items.map((job) => episodeById.get(job.episode_id)?.arc).filter(Boolean))
    return arcs.size === 1 ? [...arcs][0] ?? 'Episode batch' : arcs.size > 1 ? 'Mixed arcs' : 'Episode batch'
  }
  const working = jobs.filter((job) => job.event.status === 'Running' && job.event.queue_state === 'Queued')
  const queued = jobs.filter((job) => job.event.status === 'Pending' && job.event.queue_state === 'Queued')
  const review = jobs.filter((job) => job.event.status === 'NeedsReview' || job.event.status === 'WaitUserTrack')
  const approved = jobs.filter((job) => job.event.status === 'AutoApprove')
  const focusBatch = working[0]?.batch_id ?? queued[0]?.batch_id ?? jobs[0]?.batch_id
  const focus = focusBatch ? batches.get(focusBatch) ?? [] : []
  const batchConsoleJob = working[0] ?? queued[0] ?? focus[0]
  const finished = focus.filter((job) => job.event.queue_state === 'Finished').length
  const batchProgress = focus.length ? Math.round(focus.reduce((sum, job) => sum + job.event.progress_pct, 0) / focus.length) : 0
  const scoped = batchId ? batches.get(batchId) ?? [] : jobs
  const matchesFilter = (job: Job, item: Filter) => item === 'All jobs' || (item === 'In progress' && job.event.queue_state === 'Queued') ||
    (item === 'Needs review' && (job.event.status === 'NeedsReview' || job.event.status === 'WaitUserTrack')) || (item === 'Completed' && job.event.queue_state === 'Finished')
  const visible = scoped.filter((job) => {
    const episode = episodeById.get(job.episode_id)
    return matchesFilter(job, filter) && `${episode?.title ?? ''} ${episode?.arc ?? ''} ${episode?.episode_number ?? ''} ${job.studio} ${job.episode_id}`.toLowerCase().includes(search.trim().toLowerCase())
  })

  return <div className="shell">
    <aside className="sidebar">
      <a href="#dashboard" className="brand" aria-label="OnePace Sync dashboard"><span className="brand-icon"><AudioLines size={23} strokeWidth={2.4} /></span><span>OnePace <b>Sync</b></span></a>
      <nav aria-label="Workspace" className="sidebar-nav">
        <button type="button" className="nav-link selected" aria-current="page"><LayoutDashboard size={18} /> <span>Dashboard</span></button>
        <button type="button" className="nav-link" onClick={() => setCatalogOpen(true)} aria-label="Episode catalog"><ListVideo size={18} /> <span>Episode catalog</span></button>
      </nav>
      <div className="sidebar-footer" title="Local workspace"><span className="workspace-icon"><Activity size={17} /></span><div><strong>Local workspace</strong><span>OnePace Sync</span></div></div>
    </aside>
    <main id="dashboard" className="workspace">
      <header className="topbar"><div>Workspace <ChevronRight size={13} /> <strong>Dashboard</strong></div><div className="topbar-actions"><button type="button" className="topbar-settings-btn" onClick={() => setBatchArcOpen(true)}><Layers size={14} />Batch Arc</button><button type="button" className="topbar-settings-btn" onClick={() => setSettingsOpen(true)}><SettingsIcon size={14} />Settings</button><span className="connection"><i />{native ? 'Desktop connected' : 'Preview data'}</span></div></header>
      <div className="content">
        <div className="page-title"><div><h1>Sync dashboard</h1><p>Track episode batches and review sync quality.</p></div><button className="primary-button" type="button" onClick={() => setQueueArc('')}><Plus size={18} strokeWidth={2.4} />Queue batch</button></div>

        {error && <div className="error-banner" role="alert"><CircleAlert size={18} /><span>{error}</span><button type="button" aria-label="Dismiss message" className="icon-button" onClick={() => setError('')}><X size={16} /></button></div>}

        <section className="batch-card" aria-label="Batch overview">
          <div className="batch-copy"><div className="batch-label"><span />{working.length || queued.length ? 'Active batch' : focus.length ? 'Recent batch' : 'Batch overview'}</div><h2>{focus.length ? batchTitle(focus) : 'No batches queued'}</h2><p>{focus.length ? `${focus[0].studio} · ${finished} of ${focus.length} jobs complete` : 'Select episodes or an entire arc to get started.'}</p></div>
          <div className="waveform" aria-hidden="true">{waveform.map((height, index) => <i key={index} style={{ height: `${height}%`, opacity: 0.17 + (index / waveform.length) * 0.55 }} />)}</div>
          <div className="batch-meter"><div><span>Batch progress</span><strong>{batchProgress}%</strong></div><progress max="100" value={batchProgress} aria-label="Batch progress" />{batchConsoleJob && <button type="button" className="batch-console-button" onClick={() => setConsoleJob(batchConsoleJob)}><Terminal size={15} />Console</button>}</div>
        </section>

        <section className="stats" aria-label="Queue summary">
          {([{ label: 'Queued', count: queued.length, icon: Clock3, tone: 'blue' }, { label: 'Processing', count: working.length, icon: Activity, tone: 'mint' }, { label: 'Needs review', count: review.length, icon: CircleAlert, tone: 'amber' }, { label: 'Approved', count: approved.length, icon: CircleCheck, tone: 'green' }]).map(({ label, count, icon: Icon, tone }) => <div className="stat" key={label}><div className="stat-copy"><span>{label}</span><strong>{count.toString().padStart(2, '0')}</strong></div><span className={`stat-icon ${tone}`}><Icon size={20} strokeWidth={1.75} /></span></div>)}
        </section>

        <section className="queue-section" aria-labelledby="queue-heading">
          <div className="queue-heading"><div><h2 id="queue-heading">Batch queue</h2><p>{jobs.length} {jobs.length === 1 ? 'job' : 'jobs'} across {batches.size} {batches.size === 1 ? 'batch' : 'batches'}</p></div><label className="batch-select"><select aria-label="Filter by batch" value={batchId} onChange={(event) => setBatchId(event.target.value)}><option value="">All batches</option>{[...batches.entries()].map(([id, items]) => <option value={id} key={id}>{batchTitle(items)} · {id.slice(0, 8)}</option>)}</select><ChevronDown size={15} /></label></div>
          <div className="queue-board">
            <div className="queue-toolbar"><div className="filter-tabs" aria-label="Filter job status">{filters.map((item) => <button type="button" key={item} onClick={() => setFilter(item)} aria-pressed={filter === item}>{item}<span>{scoped.filter((job) => matchesFilter(job, item)).length}</span></button>)}</div><label className="job-search"><Search size={15} /><input type="search" aria-label="Search jobs" placeholder="Search jobs" value={search} onChange={(event) => setSearch(event.target.value)} /></label></div>
            <div className="table-scroll"><table><thead><tr><th scope="col">Episode</th><th scope="col">Pipeline stages</th><th scope="col">Status</th><th scope="col">QA score</th><th scope="col" className="actions-heading">Actions</th></tr></thead><tbody>{visible.map((job) => <JobRow key={job.event.job_id} job={job} episode={episodeById.get(job.episode_id)} busy={busy.has(job.event.job_id)} action={(name, selected) => void action(name, selected)} onOpenFolder={(selected) => { void api.openJobFolder(selected.event.job_id).catch((cause) => setError(cause instanceof Error ? cause.message : String(cause))) }} onConsole={setConsoleJob} onDelete={setDeletingJob} />)}</tbody></table></div>
            {!visible.length && <div className="queue-empty">{loading ? <LoaderCircle size={24} className="animate-spin" /> : <ListVideo size={26} />}<strong>{loading ? 'Loading jobs…' : jobs.length ? 'No matching jobs' : 'Your queue is empty'}</strong>{!loading && !jobs.length && <button type="button" className="text-button" onClick={() => setCatalogOpen(true)}>Browse the episode catalog <ChevronRight size={15} /></button>}</div>}
            {visible.length > 0 && <div className="queue-footer">Showing {visible.length} of {scoped.length} jobs<span><i /> Stage updates live</span></div>}
          </div>
        </section>
      </div>
    </main>
    {catalogOpen && <CatalogDialog episodes={catalog} catalogSync={catalogSync} onQueue={(arc) => { setCatalogOpen(false); setQueueArc(arc) }} onClose={() => setCatalogOpen(false)} />}
    {batchArcOpen && <BatchArcDialog settings={appSettings} onQueueUpdated={() => void refresh()} onOpenTimeline={(jobId) => { void api.play(jobId).catch((cause) => setError(cause instanceof Error ? cause.message : String(cause))) }} onClose={() => setBatchArcOpen(false)} />}
    {settingsOpen && <SettingsDialog initial={appSettings} onSaved={(next) => setAppSettings(next)} onClose={() => setSettingsOpen(false)} />}
    {queueArc !== null && <QueueDialog episodes={catalog} initialArc={queueArc} preferredStudios={appSettings.preferred_studios} catalogSync={catalogSync} onQueue={queue} onClose={() => setQueueArc(null)} />}
    {inspecting && <QaDialog title={inspecting.title} data={inspecting.data} onUpdate={(next) => setInspecting((current) => current ? { ...current, data: next } : null)} onClose={() => setInspecting(null)} />}
    {consoleJob && <JobConsole key={consoleJob.event.job_id} jobId={consoleJob.event.job_id} title={episodeById.get(consoleJob.episode_id)?.title ?? consoleJob.episode_id} onClose={() => setConsoleJob(null)} />}
    {deletingJob && <DeleteJobDialog title={episodeById.get(deletingJob.episode_id)?.title ?? deletingJob.episode_id} onClose={() => setDeletingJob(null)} onDelete={async () => {
      const id = deletingJob.event.job_id
      await api.deleteJob(id)
      setJobs((current) => current.filter((job) => job.event.job_id !== id))
      await refresh()
    }} />}
  </div>
}

createRoot(document.getElementById('root')!).render(<StrictMode><App /></StrictMode>)
