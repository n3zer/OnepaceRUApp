import { useEffect, useRef, useState, type FormEvent, type ReactNode } from 'react'
import { ArrowRight, ListVideo, RotateCw, ShieldAlert, Trash2, X } from 'lucide-react'
import { api, type Episode, type QaView, type Selection, type TimelineMarker } from './api'
import { QaInspector } from './qa-inspector'

function Dialog({ title, onClose, children, icon, drawer = false }: {
  title: string; onClose: () => void; children: ReactNode; icon: ReactNode; drawer?: boolean
}) {
  const dialog = useRef<HTMLDialogElement>(null)
  useEffect(() => {
    const element = dialog.current
    element?.showModal()
    return () => element?.close()
  }, [])
  return <dialog ref={dialog} onCancel={(event) => { event.preventDefault(); onClose() }} aria-labelledby="dialog-title" className={drawer ? 'dialog qa-drawer-dialog' : 'dialog'}>
    <div className="dialog-heading">
      <div className="dialog-icon">{icon}</div>
      <h2 id="dialog-title">{title}</h2>
      <button type="button" className="icon-button" onClick={onClose} aria-label="Close dialog"><X size={19} /></button>
    </div>
    {children}
  </dialog>
}

export function DeleteJobDialog({ title, onDelete, onClose }: {
  title: string; onDelete: () => Promise<void>; onClose: () => void
}) {
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState('')
  async function confirm() {
    setBusy(true)
    setError('')
    try {
      await onDelete()
      onClose()
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : String(cause))
      setBusy(false)
    }
  }
  return <Dialog title="Delete queue entry" icon={<Trash2 size={19} />} onClose={() => { if (!busy) onClose() }}>
    <p className="delete-job-copy">Remove <strong>{title}</strong> from the batch queue?</p>
    {error && <p className="dialog-error" role="alert">{error}</p>}
    <div className="dialog-footer delete-job-footer">
      <button type="button" className="secondary-button" disabled={busy} onClick={onClose}>Cancel</button>
      <button type="button" className="delete-job-button" disabled={busy} onClick={() => void confirm()}>
        <Trash2 size={15} />{busy ? 'Deleting…' : 'Delete queue entry'}
      </button>
    </div>
  </Dialog>
}

interface CatalogSync {
  sync: () => void
  syncing: boolean
  syncError: string
}

function SyncCatalogButton({ sync, syncing }: Omit<CatalogSync, 'syncError'>) {
  return <button type="button" className="primary-button" onClick={sync} disabled={syncing}>
    <RotateCw size={16} className={syncing ? 'animate-spin' : undefined} />{syncing ? 'Syncing catalog…' : 'Sync catalog'}
  </button>
}

function catalogArcs(episodes: Episode[]) {
  const arcs = new Map<string, { order: number; firstOriginal: number }>()
  for (const episode of episodes) {
    const order = episode.arc_order > 0 ? episode.arc_order : Infinity
    const firstOriginal = episode.earliest_original_episode_number ?? Infinity
    const current = arcs.get(episode.arc)
    arcs.set(episode.arc, {
      order: Math.min(current?.order ?? Infinity, order),
      firstOriginal: Math.min(current?.firstOriginal ?? Infinity, firstOriginal),
    })
  }
  return [...arcs.entries()]
    .sort(([, a], [, b]) => a.order - b.order || a.firstOriginal - b.firstOriginal)
    .map(([name]) => name)
}

export function CatalogDialog({ episodes, catalogSync, onQueue, onClose }: {
  episodes: Episode[]; catalogSync: CatalogSync; onQueue: (arc: string) => void; onClose: () => void
}) {
  const arcs = catalogArcs(episodes)
  const [selected, setSelected] = useState('')
  const arc = arcs.includes(selected) ? selected : (arcs[0] ?? '')
  return <Dialog title="Episode catalog" icon={<ListVideo size={20} />} onClose={onClose}>
    <div className="catalog-toolbar">
      {arcs.length ? <div className="dialog-fields"><label>Arc<select value={arc} onChange={(event) => setSelected(event.target.value)}>{arcs.map((name) => <option key={name}>{name}</option>)}</select></label></div> : <p>No episodes in the catalog yet.</p>}
      <SyncCatalogButton {...catalogSync} />
    </div>
    {catalogSync.syncError && <p className="dialog-error" role="alert">{catalogSync.syncError}</p>}
    {arc && <>
      <ul className="episode-list catalog-episodes">
        {episodes.filter((episode) => episode.arc === arc).map((episode) => <li key={episode.id} className="episode-option">
          <span className="episode-code">EP {String(episode.episode_number).padStart(2, '0')}</span><span>{episode.title}</span>
        </li>)}
      </ul>
      <div className="dialog-footer"><button type="button" className="text-button" onClick={() => onQueue(arc)}>Queue a batch <ArrowRight size={16} /></button></div>
    </>}
  </Dialog>
}

export function QueueDialog({ episodes, initialArc, preferredStudios, catalogSync, onQueue, onClose }: {
  episodes: Episode[]; initialArc?: string; preferredStudios?: string[]; catalogSync: CatalogSync;
  onQueue: (selection: Selection, studio: string) => Promise<void>; onClose: () => void
}) {
  const studioChoices = preferredStudios?.length ? preferredStudios : ['AniLibria', 'AniMedia', 'Shachiburi']
  const arcs = catalogArcs(episodes)
  const [selected, setSelected] = useState(initialArc ?? '')
  const arc = arcs.includes(selected) ? selected : (arcs[0] ?? '')
  const [studio, setStudio] = useState(studioChoices[0] ?? 'AniLibria')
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
        <label>Arc<select value={arc} onChange={(event) => setSelected(event.target.value)}>{arcs.map((item) => <option key={item}>{item}</option>)}</select></label>
        <label>Dub studio<input required list="studios" value={studio} onChange={(event) => setStudio(event.target.value)} /><datalist id="studios">{studioChoices.map((name) => <option key={name} value={name} />)}</datalist></label>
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
    </form> : <div className="dialog-empty">
      <p>Sync the episode catalog to create a batch.</p>
      <SyncCatalogButton {...catalogSync} />
      {catalogSync.syncError && <p className="dialog-error" role="alert">{catalogSync.syncError}</p>}
    </div>}
  </Dialog>
}

export function QaDialog({
  title,
  data,
  onUpdate,
  onClose,
}: {
  title: string
  data: QaView
  onUpdate: (next: QaView) => void
  onClose: () => void
}) {
  const [activeMarkerId, setActiveMarkerId] = useState<string | null>(null)

  async function handleSelectMarker(marker: TimelineMarker) {
    setActiveMarkerId(marker.id)
    try {
      await api.seekMarker(data.job_id, marker.timestamp_ms, marker.id)
    } catch {
      // Non-fatal in preview mode when native player is unavailable.
    }
  }

  return <Dialog title={title} icon={<ShieldAlert size={20} />} onClose={onClose} drawer>
    <QaInspector
      data={data}
      activeMarkerId={activeMarkerId}
      onSelectMarker={(marker) => void handleSelectMarker(marker)}
      onPlayFinal={() => api.play(data.job_id)}
      onPlayQaReel={() => api.playQaReel(data.job_id)}
      onDataChange={onUpdate}
    />
  </Dialog>
}
