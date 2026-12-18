import { useEffect, useLayoutEffect, useRef, useState } from 'react'
import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import { getCurrentWebviewWindow } from '@tauri-apps/api/webviewWindow'
import { ArrowDown, Copy, Download, Search, Terminal, X } from 'lucide-react'
import { native, type Job } from './api'
import { DonorRecoveryPanel, isMissingDonorJob } from './recovery-dialog'
import { stageDisplayName } from './ui-locale'
import './job-console.css'

type Line = {
  timestamp: string | null
  stage: string | null
  level: 'TRACE' | 'DEBUG' | 'INFO' | 'WARN' | 'ERROR'
  source: 'pipeline' | 'ffmpeg' | 'download'
  message: string
}
type LineEvent = { job_id: string; watch_id: string; line: Line }
type Snapshot = { watch_id: string; lines: Line[] }
const maxLines = 2000
const filters = ['Все', 'Предупр. и ошибки', 'FFmpeg / Загрузчик'] as const
type Filter = typeof filters[number]

const stageLabel = (line: Line) => line.stage ? stageDisplayName(line.stage) : null
const sourceLabel = (line: Line) => line.source === 'ffmpeg' ? 'FFMPEG' : line.source === 'download' ? 'DL' : ''
const formatLine = (line: Line) => [line.timestamp, stageLabel(line) ? `[${stageLabel(line)}]` : '', line.level, sourceLabel(line), line.message].filter(Boolean).join(' ')
const displayTime = (timestamp: string | null) => {
  if (!timestamp) return '—'
  const date = new Date(timestamp)
  return Number.isNaN(date.valueOf()) ? timestamp : date.toLocaleTimeString([], { hour12: false })
}

export function JobConsole({
  jobId,
  title,
  job,
  onRecovered,
  onClose,
}: {
  jobId: string
  title: string
  job?: Job
  onRecovered?: () => void | Promise<void>
  onClose: () => void
}) {
  const dialog = useRef<HTMLDialogElement>(null)
  const output = useRef<HTMLDivElement>(null)
  const lastScrollTop = useRef(0)
  const nextKey = useRef(0)
  const [lines, setLines] = useState<{ key: number; line: Line }[]>([])
  const [filter, setFilter] = useState<Filter>('Все')
  const [search, setSearch] = useState('')
  const [follow, setFollow] = useState(true)
  const [connection, setConnection] = useState(native ? 'Подключение…' : 'Предпросмотр')
  const [notice, setNotice] = useState('')

  useLayoutEffect(() => {
    const element = dialog.current
    element?.showModal()
    return () => element?.close()
  }, [])

  useEffect(() => {
    let disposed = false
    let watchId: string | undefined
    let unlisten: (() => void) | undefined
    const pending: LineEvent[] = []
    let incoming: Line[] = []
    let flush: ReturnType<typeof setTimeout> | undefined
    const keys = (batch: Line[]) => batch.map((line) => ({ key: nextKey.current++, line }))
    const stop = (id: string) => invoke('unwatch_job_logs', { jobId, watchId: id }).catch(() => {})
    const start = async () => {
      if (!native) {
        setLines(keys([
          { timestamp: new Date().toISOString(), stage: 'download', level: 'INFO', source: 'download', message: 'Предпросмотр: загрузка исходника завершена' },
          { timestamp: new Date().toISOString(), stage: 'ingest', level: 'INFO', source: 'ffmpeg', message: 'Предпросмотр: frame=240 out_time=00:00:10.000 speed=22.6x' },
          { timestamp: new Date().toISOString(), stage: 'audit', level: 'WARN', source: 'pipeline', message: 'Предпросмотр: RISKY_CUT на 00:04:28.500' },
        ]))
        return
      }
      try {
        unlisten = await listen<LineEvent>('job-log-line', ({ payload }) => {
          if (disposed || payload.job_id !== jobId) return
          if (watchId === undefined) {
            if (pending.length >= maxLines) pending.shift()
            pending.push(payload)
          } else if (watchId === payload.watch_id) {
            if (incoming.length >= maxLines) incoming.shift()
            incoming.push(payload.line)
            flush ??= setTimeout(() => {
              flush = undefined
              const batch = keys(incoming)
              incoming = []
              if (!disposed) setLines((current) => [...current, ...batch].slice(-maxLines))
            }, 75)
          }
        }, { target: getCurrentWebviewWindow().label })
        if (disposed) { unlisten(); return }
        const snapshot = await invoke<Snapshot>('watch_job_logs', { jobId })
        if (disposed) { await stop(snapshot.watch_id); return }
        watchId = snapshot.watch_id
        const early = pending.filter((event) => event.watch_id === watchId).map((event) => event.line)
        setLines(keys([...snapshot.lines, ...early].slice(-maxLines)))
        setConnection('Онлайн')
      } catch (error) {
        if (disposed) return
        setConnection('Отключено')
        setNotice(String(error))
        try {
          const history = await invoke<Line[]>('get_job_logs', { jobId, tailLines: 600 })
          if (!disposed) setLines(keys(history))
        } catch { /* The streaming error is already visible. */ }
      }
    }
    void start()
    return () => {
      disposed = true
      clearTimeout(flush)
      unlisten?.()
      if (watchId !== undefined) void stop(watchId)
    }
  }, [jobId])

  const term = search.trim().toLowerCase()
  const visible = lines.filter(({ line }) =>
    (filter === 'Все' || (filter === 'Предупр. и ошибки' && ['WARN', 'ERROR'].includes(line.level))
      || (filter === 'FFmpeg / Загрузчик' && line.source !== 'pipeline'))
    && (!term || formatLine(line).toLowerCase().includes(term)),
  )
  const scrollToEnd = () => {
    const element = output.current
    if (element) {
      element.scrollTop = element.scrollHeight
      lastScrollTop.current = element.scrollTop
    }
  }
  useLayoutEffect(() => { if (follow) scrollToEnd() }, [follow, lines, filter, search])

  const exportText = () => lines.map(({ line }) => formatLine(line)).join('\n') + '\n'
  const copy = async () => {
    try {
      await navigator.clipboard.writeText(exportText())
      setNotice('Логи скопированы.')
    } catch {
      setNotice('Нет доступа к буферу обмена. Используйте «Скачать .log».')
    }
  }
  const download = () => {
    const url = URL.createObjectURL(new Blob([exportText()], { type: 'text/plain;charset=utf-8' }))
    const link = document.createElement('a')
    link.href = url
    link.download = `${jobId}.log`
    link.click()
    setTimeout(() => URL.revokeObjectURL(url), 1000)
  }

  return <dialog className="job-console" ref={dialog} aria-labelledby="job-console-title" onCancel={(event) => { event.preventDefault(); onClose() }}>
    <div className="job-console-content">
      <header className="job-console-header">
        <div className="job-console-icon"><Terminal size={20} /></div>
        <div><h2 id="job-console-title">Консоль сборки</h2><p>{title}</p></div>
        <span className="job-console-connection" data-live={connection === 'Онлайн'}><i />{connection}</span>
        <button type="button" className="icon-button" onClick={onClose} aria-label="Закрыть консоль"><X size={20} /></button>
      </header>
      <div className="job-console-toolbar">
        <div className="job-console-filters" aria-label="Фильтр вывода консоли">
          {filters.map((name) => <button type="button" key={name} aria-pressed={filter === name} onClick={() => setFilter(name)}>{name}</button>)}
        </div>
        <label className="job-search"><Search size={15} /><input type="search" aria-label="Поиск в логах" placeholder="Поиск в логах" value={search} onChange={(event) => setSearch(event.target.value)} /></label>
      </div>
      {job && isMissingDonorJob(job) && (
        <div className="job-console-recovery">
          <DonorRecoveryPanel
            job={job}
            episodeTitle={title}
            compact
            onRecovered={async () => {
              await onRecovered?.()
              setNotice('Источник донора прикреплён, задача возобновлена.')
            }}
          />
        </div>
      )}
      <div className="job-console-terminal" role="region" aria-label="Вывод логов" tabIndex={0} ref={output} onScroll={(event) => {
        const element = event.currentTarget
        if (element.scrollTop < lastScrollTop.current && element.scrollHeight - element.clientHeight - element.scrollTop > 24) setFollow(false)
        lastScrollTop.current = element.scrollTop
      }}>
        {visible.length ? visible.map(({ key, line }) => {
          const source = sourceLabel(line)
          const stage = stageLabel(line)
          return <div className="job-console-line" key={key} data-level={line.level}>
            <time dateTime={line.timestamp ?? undefined} title={line.timestamp ?? undefined}>{displayTime(line.timestamp)}</time>
            <span className="job-console-stage">{stage ? `[${stage}]` : ''}</span>
            <span className="job-console-level">{line.level}</span>
            <span className="job-console-message">{source && <strong>{source} </strong>}{line.message}</span>
          </div>
        }) : <p className="job-console-empty">{lines.length ? 'Нет строк по выбранным фильтрам.' : 'Ожидание вывода задачи…'}</p>}
      </div>
      <footer className="job-console-footer">
        <label className="job-console-follow"><input type="checkbox" checked={follow} onChange={(event) => setFollow(event.target.checked)} />Автопрокрутка</label>
        {!follow && <button type="button" onClick={() => setFollow(true)}><ArrowDown size={14} />В конец</button>}
        <span className="job-console-notice" aria-live="polite">{notice}</span>
        <button type="button" disabled={!lines.length} onClick={() => void copy()} title="Скопировать все загруженные строки лога"><Copy size={14} />Копировать</button>
        <button type="button" disabled={!lines.length} onClick={download} title="Скачать все загруженные строки лога"><Download size={14} />Скачать .log</button>
      </footer>
    </div>
  </dialog>
}
