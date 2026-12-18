import { useEffect, useRef, useState, type FormEvent, type ReactNode } from 'react'
import { ArrowRight, ChevronDown, Download, ListVideo, RotateCw, SearchCheck, ShieldAlert, Trash2, X } from 'lucide-react'
import { api, onModelDownloadProgress, type Episode, type ModelDownloadProgress, type QaView, type RequiredModelsStatus, type Selection, type TimelineMarker } from './api'
import { QaInspector } from './qa-inspector'
import { UrlProbeSummaryCard, useDonorUrlProbe } from './recovery-dialog'
import { mergeStudioChoices, pluralRu, StudioSelect } from './ui-locale'

export function Dialog({ title, onClose, children, icon, drawer = false }: {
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
      <button type="button" className="icon-button" onClick={onClose} aria-label="Закрыть окно"><X size={19} /></button>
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
  return <Dialog title="Удалить задачу из очереди" icon={<Trash2 size={19} />} onClose={() => { if (!busy) onClose() }}>
    <p className="delete-job-copy">Удалить <strong>{title}</strong> из очереди задач?</p>
    {error && <p className="dialog-error" role="alert">{error}</p>}
    <div className="dialog-footer delete-job-footer">
      <button type="button" className="secondary-button" disabled={busy} onClick={onClose}>Отмена</button>
      <button type="button" className="delete-job-button" disabled={busy} onClick={() => void confirm()}>
        <Trash2 size={15} />{busy ? 'Удаление…' : 'Удалить'}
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
    <RotateCw size={16} className={syncing ? 'animate-spin' : undefined} />{syncing ? 'Синхронизация…' : 'Обновить каталог'}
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
  return <Dialog title="Каталог серий" icon={<ListVideo size={20} />} onClose={onClose}>
    <div className="catalog-toolbar">
      {arcs.length ? <div className="dialog-fields"><label>Арка<span className="select-wrap"><select value={arc} onChange={(event) => setSelected(event.target.value)}>{arcs.map((name) => <option key={name}>{name}</option>)}</select><ChevronDown size={15} /></span></label></div> : <p>В каталоге пока нет серий.</p>}
      <SyncCatalogButton {...catalogSync} />
    </div>
    {catalogSync.syncError && <p className="dialog-error" role="alert">{catalogSync.syncError}</p>}
    {arc && <>
      <ul className="episode-list catalog-episodes">
        {episodes.filter((episode) => episode.arc === arc).map((episode) => <li key={episode.id} className="episode-option">
          <span className="episode-code">Серия {String(episode.episode_number).padStart(2, '0')}</span><span>{episode.title}</span>
        </li>)}
      </ul>
      <div className="dialog-footer"><button type="button" className="text-button" onClick={() => onQueue(arc)}>Добавить пакет в очередь <ArrowRight size={16} /></button></div>
    </>}
  </Dialog>
}

export function QueueDialog({ episodes, initialArc, preferredStudios, catalogSync, onQueue, onClose }: {
  episodes: Episode[]; initialArc?: string; preferredStudios?: string[]; catalogSync: CatalogSync;
  onQueue: (selection: Selection, studio: string, donorUrlTemplate?: string | null) => Promise<void>; onClose: () => void
}) {
  const studioChoices = mergeStudioChoices(preferredStudios)
  const defaultStudio = preferredStudios?.find((item) => item.trim())?.trim() || studioChoices[0] || 'AniLibria'
  const arcs = catalogArcs(episodes)
  const [selected, setSelected] = useState(initialArc ?? '')
  const arc = arcs.includes(selected) ? selected : (arcs[0] ?? '')
  const [studio, setStudio] = useState(defaultStudio)
  const [donorUrlTemplate, setDonorUrlTemplate] = useState('')
  const [checked, setChecked] = useState<Set<string>>(() => new Set())
  const [entireArc, setEntireArc] = useState(false)
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState('')
  const visible = episodes.filter((episode) => episode.arc === arc)
  const count = entireArc ? visible.length : checked.size
  const sampleEpisodeNumber = visible[0]?.earliest_original_episode_number ?? 1
  const urlProbe = useDonorUrlProbe({
    url: donorUrlTemplate,
    episodeNumber: sampleEpisodeNumber,
    studio,
  })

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
      await onQueue(
        entireArc ? { kind: 'arc', name: arc } : { kind: 'episodes', ids: [...checked] },
        studio.trim(),
        donorUrlTemplate.trim() || null,
      )
      onClose()
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : String(cause))
    } finally { setBusy(false) }
  }

  return <Dialog title="Добавить пакет в очередь" icon={<ListVideo size={20} />} onClose={onClose}>
    {episodes.length ? <form onSubmit={submit}>
      <div className="grid grid-cols-2 gap-3 dialog-fields items-start">
        <label>Арка<span className="select-wrap"><select value={arc} onChange={(event) => setSelected(event.target.value)}>{arcs.map((item) => <option key={item}>{item}</option>)}</select><ChevronDown size={15} /></span></label>
        <StudioSelect
          label="Студия озвучки"
          value={studio}
          onChange={setStudio}
          preferredStudios={preferredStudios}
          required
        />
      </div>
      <div className="settings-field queue-url-field">
        <label>
          <span>Ссылка на серию / шаблон URL (необяз.)</span>
          <div className="path-input-row">
            <input
              type="text"
              value={donorUrlTemplate}
              onChange={(event) => setDonorUrlTemplate(event.target.value)}
              placeholder="https://…/episode-{ep}.html или https://…/ep_{ep:03d}.mp4"
            />
            <button
              type="button"
              className="secondary-button"
              disabled={urlProbe.probing || !donorUrlTemplate.trim()}
              onClick={() => urlProbe.runProbe()}
            >
              <SearchCheck size={14} />
              Проверить
            </button>
          </div>
        </label>
        <UrlProbeSummaryCard
          probing={urlProbe.probing}
          result={urlProbe.result}
          selectedIndex={urlProbe.selectedIndex}
          onSelectIndex={urlProbe.setSelectedIndex}
          requestedStudio={studio}
        />
      </div>
      <label className="arc-toggle"><input type="checkbox" checked={entireArc} onChange={(event) => setEntireArc(event.target.checked)} /> Выбрать всю арку</label>
      <div className="episode-list">
        {visible.map((episode) => <label key={episode.id} className="episode-option">
          <input type="checkbox" disabled={entireArc} checked={entireArc || checked.has(episode.id)} onChange={() => toggle(episode.id)} />
          <span className="episode-code">Серия {String(episode.episode_number).padStart(2, '0')}</span><span>{episode.title}</span>
        </label>)}
      </div>
      {error && <p className="dialog-error" role="alert">{error}</p>}
      <div className="dialog-footer"><span>{count} {pluralRu(count, 'серия выбрана', 'серии выбраны', 'серий выбрано')}</span><button type="submit" className="primary-button" disabled={busy || count === 0 || !studio.trim()}>{busy ? 'Добавление…' : 'В очередь'}<ArrowRight size={16} /></button></div>
    </form> : <div className="dialog-empty">
      <p>Синхронизируйте каталог серий, чтобы создать пакет.</p>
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

export function ModelOnboardingDialog({
  initialStatus,
  onComplete,
  onClose,
}: {
  initialStatus: RequiredModelsStatus
  onComplete: () => void
  onClose: () => void
}) {
  const [downloading, setDownloading] = useState(false)
  const [error, setError] = useState('')
  const [progress, setProgress] = useState<ModelDownloadProgress | null>(null)
  const started = useRef(false)

  const runDownload = async () => {
    setDownloading(true)
    setError('')
    try {
      const result = await api.downloadRequiredModels()
      if (result.ready) onComplete()
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : String(cause))
    } finally {
      setDownloading(false)
    }
  }

  useEffect(() => {
    let stop: (() => void) | undefined
    void onModelDownloadProgress((next) => setProgress(next)).then((fn) => { stop = fn })
    if (!started.current) {
      started.current = true
      void runDownload()
    }
    return () => stop?.()
  }, [])

  const mb = (bytes: number) => `${(bytes / (1024 * 1024)).toFixed(1)} МБ`
  const pct = progress?.percent ?? 0

  return (
    <Dialog title="Первичная загрузка ИИ-моделей" icon={<Download size={19} />} onClose={() => { if (!downloading) onClose() }}>
      <p className="delete-job-copy">
        Загрузка необходимых ИИ-моделей в папку <code>{initialStatus.models_dir}</code>:
      </p>
      <ul style={{ margin: '8px 0 12px 18px', fontSize: 13, color: 'var(--secondary)' }}>
        <li>Речевая модель Whisper (<code>ggml-base-q5_1.bin</code>): {initialStatus.whisper_ready ? 'Готова' : 'Отсутствует'}</li>
        <li>Разделитель вокала MDX-Net (<code>Kim_Vocal_2</code>): {initialStatus.kim_vocal_ready ? 'Готов' : 'Отсутствует'}</li>
      </ul>
      {downloading && (
        <div style={{ display: 'grid', gap: 6, marginBottom: 12 }}>
          <div style={{ display: 'flex', justifyContent: 'space-between', fontSize: 12 }}>
            <span>{progress?.label ?? 'Подключение к серверу моделей…'}</span>
            <strong>
              {progress && progress.total_bytes > 1
                ? `${mb(progress.downloaded_bytes)} / ${mb(progress.total_bytes)} (${pct}%)`
                : `${pct}%`}
            </strong>
          </div>
          <progress max={100} value={pct} style={{ width: '100%', accentColor: 'var(--mint)' }} />
        </div>
      )}
      {error && <p className="dialog-error" role="alert">{error}</p>}
      <div className="dialog-footer">
        <button type="button" className="secondary-button" disabled={downloading} onClick={onClose}>
          Пропустить пока
        </button>
        {error && (
          <button type="button" className="primary-button" disabled={downloading} onClick={() => void runDownload()}>
            Повторить загрузку
          </button>
        )}
      </div>
    </Dialog>
  )
}
