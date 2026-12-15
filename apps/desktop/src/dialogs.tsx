import { useEffect, useRef, useState, type FormEvent, type ReactNode } from 'react'
import { ArrowRight, ListVideo, ShieldAlert, X } from 'lucide-react'
import type { Episode, QaView, Selection } from './api'

function Dialog({ title, onClose, children, icon }: { title: string; onClose: () => void; children: ReactNode; icon: ReactNode }) {
  const dialog = useRef<HTMLDialogElement>(null)
  useEffect(() => {
    const element = dialog.current
    element?.showModal()
    return () => element?.close()
  }, [])
  return <dialog ref={dialog} onCancel={(event) => { event.preventDefault(); onClose() }} aria-labelledby="dialog-title" className="dialog">
    <div className="dialog-heading">
      <div className="dialog-icon">{icon}</div>
      <h2 id="dialog-title">{title}</h2>
      <button type="button" className="icon-button" onClick={onClose} aria-label="Close dialog"><X size={19} /></button>
    </div>
    {children}
  </dialog>
}

export function QueueDialog({ episodes, onQueue, onClose }: {
  episodes: Episode[]; onQueue: (selection: Selection, studio: string) => Promise<void>; onClose: () => void
}) {
  const arcs = Array.from(new Set(episodes.map((episode) => episode.arc)))
  const [arc, setArc] = useState(arcs[0] ?? '')
  const [studio, setStudio] = useState('AniLibria')
  const [checked, setChecked] = useState<Set<string>>(() => new Set())
  const [entireArc, setEntireArc] = useState(false)
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState('')
  const visible = episodes.filter((episode) => episode.arc === arc)
  const count = entireArc ? visible.length : checked.size

  function toggle(id: string) {
    setChecked((previous) => {
      const next = new Set(previous)
      if (next.has(id)) next.delete(id)
      else next.add(id)
      return next
    })
  }

  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()
    if (!count || !studio.trim()) return
    setBusy(true)
    setError('')
    try {
      await onQueue(entireArc ? { kind: 'arc', name: arc } : { kind: 'episodes', ids: [...checked] }, studio.trim())
      onClose()
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : String(cause))
    } finally { setBusy(false) }
  }

  return <Dialog title="Queue a batch" icon={<ListVideo size={20} />} onClose={onClose}>
    {episodes.length ? <form onSubmit={submit}>
      <div className="grid grid-cols-2 gap-3 dialog-fields">
        <label>Arc<select value={arc} onChange={(event) => setArc(event.target.value)}>{arcs.map((item) => <option key={item}>{item}</option>)}</select></label>
        <label>Dub studio<input required list="studios" value={studio} onChange={(event) => setStudio(event.target.value)} /><datalist id="studios"><option value="AniLibria"/><option value="AniDUB"/><option value="Shachiburi"/></datalist></label>
      </div>
      <label className="arc-toggle"><input type="checkbox" checked={entireArc} onChange={(event) => setEntireArc(event.target.checked)} /> Queue the entire arc</label>
      <div className="episode-list">
        {visible.map((episode) => <label key={episode.id} className="episode-option">
          <input type="checkbox" disabled={entireArc} checked={entireArc || checked.has(episode.id)} onChange={() => toggle(episode.id)} />
          <span className="episode-code">EP {String(episode.episode_number).padStart(2, '0')}</span><span>{episode.title}</span>
        </label>)}
      </div>
      {error && <p className="dialog-error" role="alert">{error}</p>}
      <div className="dialog-footer"><span>{count} {count === 1 ? 'episode' : 'episodes'} selected</span><button type="submit" className="primary-button" disabled={busy || count === 0 || !studio.trim()}>{busy ? 'Queueing…' : 'Queue batch'}<ArrowRight size={16} /></button></div>
    </form> : <div className="dialog-empty">No episodes are available in the workspace catalog. Populate the catalog in <code>onepace.db</code> to create a batch.</div>}
  </Dialog>
}

function timecode(ms: number) {
  const seconds = Math.floor(ms / 1_000)
  return `${Math.floor(seconds / 60)}:${String(seconds % 60).padStart(2, '0')}.${String(ms % 1_000).padStart(3, '0')}`
}

export function QaDialog({ title, data, onClose }: { title: string; data: QaView; onClose: () => void }) {
  const { report, issues } = data
  return <Dialog title={title} icon={<ShieldAlert size={20} />} onClose={onClose}>
    {report && <dl className="qa-metrics">
      <div><dt>QA score</dt><dd>{report.quality_score}<small> / 100</small></dd></div>
      <div><dt>Coverage</dt><dd>{report.qa.coverage_pct.toFixed(1)}%</dd></div>
      <div><dt>Risky cuts</dt><dd>{report.critical_risky_cuts}</dd></div>
    </dl>}
    {issues.length ? <ul className="finding-list">{issues.map((issue, index) => <li key={`${issue.stage}-${issue.code}-${index}`}>
      <div><strong>{issue.code.replaceAll('_', ' ')}</strong><span>{issue.timestamp_ms == null ? issue.stage : timecode(issue.timestamp_ms)}</span></div><p>{issue.message}</p>
    </li>)}</ul> : <p className="dialog-empty">{report ? 'No QA findings for this job.' : 'QA findings will appear after auditing.'}</p>}
  </Dialog>
}
