import { useCallback, useEffect, useRef, useState } from 'react'
import { createRoot } from 'react-dom/client'
import { invoke, isTauri } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import { AudioLines, CircleAlert, Film, LoaderCircle, Maximize2, Minimize2, Pause, Play, RotateCcw, RotateCw, Scissors, ShieldAlert, Volume2, VolumeX, X } from 'lucide-react'
import '@fontsource-variable/manrope'
import { api, type HighlightMarkerEvent, type MediaKind, type QaView, type TimelineMarker } from './api'
import { formatTimecodeMs, QaInspector } from './qa-inspector'
import './styles.css'
import './player.css'

type AudioMode = 'russian' | 'japanese' | 'stereo_ab'
type Control =
  | { kind: 'toggle_pause' | 'toggle_mute' | 'fullscreen' | 'exit_fullscreen' }
  | { kind: 'seek' | 'jump'; seconds: number }
  | { kind: 'speed' | 'volume'; value: number }
  | { kind: 'speed_step'; direction: -1 | 1 }
  | { kind: 'audio'; mode: AudioMode }
  | { kind: 'subtitle'; id: number | null }
  | { kind: 'chapter'; index: number }

interface PlaybackState {
  job_id: string | null
  media_kind: MediaKind | null
  rebuilding: boolean
  title: string
  embedded: boolean
  loaded: boolean
  error: string | null
  position: number
  duration: number
  paused: boolean
  muted: boolean
  volume: number
  speed: number
  fullscreen: boolean
  russian_available: boolean
  japanese_available: boolean
  audio_mode: AudioMode | null
  subtitles: { id: number; label: string }[]
  subtitle: number | null
  chapters: { index: number; title: string; seconds: number }[]
  chapter: number | null
}

const presets = [0.5, 0.75, 1, 1.25, 1.5, 1.75, 2, 2.5, 3]
const native = isTauri()

function formatTime(value: number) {
  const seconds = Math.max(0, Math.floor(value))
  const parts = [Math.floor(seconds / 3600), Math.floor(seconds % 3600 / 60), seconds % 60]
  return (parts[0] ? parts : parts.slice(1)).map((part) => String(part).padStart(2, '0')).join(':')
}

function Player() {
  const viewport = useRef<HTMLElement>(null)
  const dragging = useRef(false)
  const revision = useRef(0)
  const [state, setState] = useState<PlaybackState | null>(null)
  const [qa, setQa] = useState<QaView | null>(null)
  const [selectedMarkerId, setSelectedMarkerId] = useState<string | null>(null)
  const [focusedCutIndex, setFocusedCutIndex] = useState<number | null>(null)
  const [drawerOpen, setDrawerOpen] = useState(false)
  const [error, setError] = useState('')
  const [ready, setReady] = useState(false)
  const [retry, setRetry] = useState(0)
  const [scrub, setScrub] = useState<number | null>(null)

  const activeJobId = state?.job_id ?? (!native ? 'preview-wci-14' : null)

  const loadQa = useCallback(async (jobId: string) => {
    try {
      const view = await api.inspect(jobId)
      setQa(view)
    } catch {
      // Job may still be initializing its manifest or EDL.
    }
  }, [])

  useEffect(() => {
    if (!activeJobId) return
    setSelectedMarkerId(null)
    setFocusedCutIndex(null)
    void loadQa(activeJobId)
  }, [activeJobId, loadQa])

  useEffect(() => {
    if (!native) return
    const stops: (() => void)[] = []
    let mounted = true
    const register = async () => {
      stops.push(await listen<{ job_id: string }>('pipeline-progress', (event) => {
        if (mounted && activeJobId && event.payload.job_id === activeJobId) void loadQa(activeJobId)
      }))
      stops.push(await listen('pipeline-refresh', () => {
        if (mounted && activeJobId) void loadQa(activeJobId)
      }))
      stops.push(await listen<string>('player-reloaded', (event) => {
        if (mounted && (!activeJobId || event.payload === activeJobId)) {
          void loadQa(event.payload)
        }
      }))
      stops.push(await listen<HighlightMarkerEvent>('player-highlight-marker', (event) => {
        if (!mounted) return
        if (event.payload.marker_id) setSelectedMarkerId(event.payload.marker_id)
        void loadQa(event.payload.job_id)
      }))
    }
    void register()
    return () => { mounted = false; stops.forEach((stop) => stop()) }
  }, [activeJobId, loadQa])

  useEffect(() => {
    const node = viewport.current
    if (!node || !native) return
    let disposed = false
    let attaching = false
    let failed = false
    let lastRect = ''
    let frame = 0

    const attach = async () => {
      if (disposed || attaching || failed) return
      const bounds = node.getBoundingClientRect()
      const ratio = window.devicePixelRatio
      const rect = { x: Math.round(bounds.x * ratio), y: Math.round(bounds.y * ratio), width: Math.round(bounds.width * ratio), height: Math.round(bounds.height * ratio) }
      if (rect.width < 1 || rect.height < 1) return
      const signature = JSON.stringify(rect)
      if (signature === lastRect) return
      attaching = true
      try {
        await invoke('player_attach', { rect })
        lastRect = signature
        if (!disposed) setReady(true)
      } catch (cause) {
        failed = true
        if (!disposed) setError(String(cause))
      } finally {
        attaching = false
        if (!disposed && !failed) schedule()
      }
    }
    const schedule = () => {
      cancelAnimationFrame(frame)
      frame = requestAnimationFrame(() => void attach())
    }
    const observer = new ResizeObserver(schedule)
    observer.observe(node)
    window.addEventListener('resize', schedule)
    schedule()
    return () => {
      disposed = true
      cancelAnimationFrame(frame)
      observer.disconnect()
      window.removeEventListener('resize', schedule)
    }
  }, [retry])

  useEffect(() => {
    if (!ready) return
    let disposed = false
    let timer: ReturnType<typeof setTimeout> | undefined
    const poll = async () => {
      const request = revision.current
      try {
        const current = await invoke<PlaybackState>('player_state')
        if (!disposed && request === revision.current) setState(current)
      } catch (cause) {
        if (!disposed) setError(String(cause))
      } finally { if (!disposed) timer = setTimeout(() => void poll(), 160) }
    }
    void poll()
    return () => { disposed = true; clearTimeout(timer) }
  }, [ready])

  const control = useCallback(async (action: Control) => {
    if (!ready) return
    const request = ++revision.current
    try {
      const result = await invoke<PlaybackState>('player_control', { control: action })
      if (request === revision.current) { setState(result); setError('') }
    } catch (cause) { if (request === revision.current) setError(String(cause)) }
  }, [ready])

  const loaded = state?.loaded ?? false
  useEffect(() => {
    const keys = (event: KeyboardEvent) => {
      if (event.defaultPrevented || event.isComposing || event.altKey || event.ctrlKey || event.metaKey || !loaded) return
      const target = event.target as HTMLElement | null
      if (target?.closest('input:not([type=range]), [contenteditable]')) return
      if ([' ', 'ArrowLeft', 'ArrowRight'].includes(event.key) && target?.closest('input, select, button')) return
      const action: Control | undefined = ({
        '[': { kind: 'speed_step', direction: -1 }, ']': { kind: 'speed_step', direction: 1 },
        ' ': { kind: 'toggle_pause' }, ArrowLeft: { kind: 'jump', seconds: -5 }, ArrowRight: { kind: 'jump', seconds: 5 },
        f: { kind: 'fullscreen' }, Escape: { kind: 'exit_fullscreen' },
      } as Record<string, Control>)[event.key]
      if (action) { event.preventDefault(); void control(action) }
    }
    window.addEventListener('keydown', keys)
    return () => window.removeEventListener('keydown', keys)
  }, [control, loaded])

  const handleMarkerClick = useCallback(async (marker: TimelineMarker) => {
    setSelectedMarkerId(marker.id)
    setFocusedCutIndex(null)
    const targetSeconds = Math.max(0, (marker.timestamp_ms - 2_000) / 1_000)
    if (!native) return
    if (state?.media_kind === 'qa_reel' && qa) {
      try {
        await api.seekMarker(qa.job_id, marker.timestamp_ms, marker.id)
      } catch (cause) {
        setError(String(cause))
      }
      return
    }
    await control({ kind: 'seek', seconds: targetSeconds })
  }, [control, qa, state?.media_kind])

  const activeSpeed = state?.speed ?? 1
  const speeds = presets.includes(activeSpeed) ? presets : [...presets, activeSpeed].sort((a, b) => a - b)
  const position = scrub ?? state?.position ?? 0
  const duration = state?.duration ?? (qa ? qa.duration_ms / 1_000 : 0)
  const rebuilding = state?.rebuilding || qa?.rebuilding || false
  const status = error || state?.error
  const unavailable = !native || !loaded || rebuilding
  const isQaReel = state?.media_kind === 'qa_reel'
  const timelineDurationMs = Math.max(Math.round(duration * 1_000), qa?.duration_ms ?? 0, 1)
  const riskyMarkers = qa?.markers.filter((marker) => marker.code === 'RISKY_CUT') ?? []
  const selectedMarker = qa?.markers.find((marker) => marker.id === selectedMarkerId) ?? null
  const riskyCount = qa?.report?.critical_risky_cuts ?? riskyMarkers.length

  return <main className="player-app">
    <header className="player-heading">
      <span className="brand-icon"><AudioLines size={20} strokeWidth={2.4} /></span>
      <div className="player-title-block">
        <h1>{state?.title || qa?.title || 'Video player'}</h1>
        <p>OnePace Sync {isQaReel ? '· QA Reel (qa_reel.mp4)' : ''}</p>
      </div>
      <div className="player-header-actions">
        {isQaReel && qa?.artifacts.final_mkv && (
          <button type="button" className="secondary-button compact-btn" onClick={() => void api.play(qa.job_id)}>
            <Play size={13} /> Back to Final MKV
          </button>
        )}
        {qa && (
          <button
            type="button"
            className={`qa-drawer-toggle ${drawerOpen ? 'active' : ''} ${riskyCount > 0 ? 'has-risks' : ''}`}
            aria-expanded={drawerOpen}
            onClick={() => setDrawerOpen((open) => !open)}
          >
            <ShieldAlert size={15} />
            <span>QA Drawer</span>
            {riskyCount > 0 && <b>{riskyCount}</b>}
          </button>
        )}
        <button className="icon-button player-fullscreen" aria-label={state?.fullscreen ? 'Exit fullscreen' : 'Fullscreen'} title="Fullscreen (F)" disabled={!ready} onClick={() => void control({ kind: 'fullscreen' })}>
          {state?.fullscreen ? <Minimize2 size={18} /> : <Maximize2 size={18} />}
        </button>
      </div>
    </header>

    <div className="player-stage">
      <section ref={viewport} className="player-viewport" aria-label="Native video viewport">
        {(!ready || state?.embedded === false || rebuilding) && <div className="player-placeholder">
          {rebuilding ? <LoaderCircle size={29} className="animate-spin" /> : <Film size={29} />}
          <span>
            {rebuilding
              ? 'Rebuilding audio track and running QA…'
              : !native
                ? 'Browser preview mode — EDL timeline & QA drawer interactive below.'
                : status
                  ? 'The player could not start.'
                  : state?.embedded === false
                    ? 'Video plays in the native mpv window.'
                    : 'Starting the native player…'}
          </span>
        </div>}
      </section>

      {drawerOpen && qa && (
        <aside className="player-qa-drawer" aria-label="QA inspector drawer">
          <div className="player-drawer-head">
            <strong>QA Inspector</strong>
            <button type="button" className="icon-button" aria-label="Close QA drawer" onClick={() => setDrawerOpen(false)}><X size={16} /></button>
          </div>
          <div className="player-drawer-body">
            <QaInspector
              data={qa}
              activeMarkerId={selectedMarkerId}
              focusedCutIndex={focusedCutIndex}
              activeMediaKind={state?.media_kind ?? 'final_mkv'}
              onSelectMarker={(marker) => void handleMarkerClick(marker)}
              onPlayFinal={() => api.play(qa.job_id)}
              onPlayQaReel={() => api.playQaReel(qa.job_id)}
              onDataChange={(next) => setQa(next)}
            />
          </div>
        </aside>
      )}
    </div>

    {status && !rebuilding && <div className="player-error" role="alert"><CircleAlert size={15} /><span>{status}</span>{!ready && <button className="text-button" onClick={() => { setError(''); setRetry((value) => value + 1) }}>Retry</button>}</div>}

    <section className="player-controls" aria-label="Playback controls">
      {selectedMarker && (
        <div className="player-marker-highlight" role="region" aria-label="Highlighted QA issue">
          <span className="risky-badge">{selectedMarker.code.replaceAll('_', ' ')}</span>
          <code>{formatTimecodeMs(selectedMarker.timestamp_ms)}</code>
          <span className="seek-note">Seeked to {formatTimecodeMs(Math.max(0, selectedMarker.timestamp_ms - 2_000))} (-2.0s)</span>
          <p>{selectedMarker.message}</p>
          {selectedMarker.cut_index != null && (
            <button
              type="button"
              className="text-button"
              onClick={() => { setFocusedCutIndex(selectedMarker.cut_index); setDrawerOpen(true) }}
            >
              <Scissors size={13} /> Nudge Cut #{selectedMarker.cut_index + 1}
            </button>
          )}
          <button type="button" className="icon-button" aria-label="Dismiss highlighted issue" onClick={() => setSelectedMarkerId(null)}><X size={14} /></button>
        </div>
      )}

      {!isQaReel && qa && qa.spans.length > 0 && (
        <div className="edl-timeline-row">
          <span className="edl-label" title="Green: matched donor audio · Gray: Japanese gap · Red: RISKY_CUT">EDL</span>
          <div
            className="edl-bar"
            role="group"
            aria-label="Interactive EDL timeline"
            onClick={(event) => {
              if (unavailable || (event.target as HTMLElement).closest('button')) return
              const bounds = event.currentTarget.getBoundingClientRect()
              if (bounds.width <= 0) return
              const ratio = Math.max(0, Math.min(1, (event.clientX - bounds.left) / bounds.width))
              void control({ kind: 'seek', seconds: (ratio * timelineDurationMs) / 1_000 })
            }}
          >
            {qa.spans.map((span, index) => {
              const leftPct = (span.start_ms / timelineDurationMs) * 100
              const widthPct = Math.max(0.15, ((span.end_ms - span.start_ms) / timelineDurationMs) * 100)
              const label = span.kind === 'match'
                ? `Matched (${formatTimecodeMs(span.start_ms)} – ${formatTimecodeMs(span.end_ms)}${span.donor_file ? ` · ${span.donor_file}` : ''})`
                : `Gap (${formatTimecodeMs(span.start_ms)} – ${formatTimecodeMs(span.end_ms)})`
              return (
                <div
                  key={`${span.kind}-${span.start_ms}-${index}`}
                  className={`edl-span ${span.kind}`}
                  style={{ left: `${leftPct}%`, width: `${widthPct}%` }}
                  title={label}
                />
              )
            })}

            <div
              className="edl-playhead"
              style={{ left: `${Math.min(100, Math.max(0, ((position * 1_000) / timelineDurationMs) * 100))}%` }}
              aria-hidden="true"
            />

            {riskyMarkers.map((marker) => {
              const leftPct = Math.min(99.6, Math.max(0.4, (marker.timestamp_ms / timelineDurationMs) * 100))
              const active = marker.id === selectedMarkerId
              return (
                <button
                  key={marker.id}
                  type="button"
                  className={`edl-marker risky ${active ? 'selected' : ''}`}
                  style={{ left: `${leftPct}%` }}
                  aria-label={`RISKY CUT at ${formatTimecodeMs(marker.timestamp_ms)}: ${marker.message}`}
                  title={`RISKY CUT · ${formatTimecodeMs(marker.timestamp_ms)} — Click to seek to ${formatTimecodeMs(Math.max(0, marker.timestamp_ms - 2_000))}`}
                  onClick={(event) => {
                    event.stopPropagation()
                    void handleMarkerClick(marker)
                  }}
                />
              )
            })}
          </div>
          <span className="edl-legend" aria-hidden="true">
            <i className="dot-match" />Match
            <i className="dot-gap" />Gap
            <i className="dot-risky" />Risky
          </span>
        </div>
      )}

      <div className="player-timeline">
        <span>{formatTime(position)}</span>
        <input type="range" aria-label="Seek" min={0} max={duration || 1} step={0.1} value={Math.min(position, duration || 1)} disabled={unavailable || duration === 0}
          style={{ '--fill': `${duration ? Math.min(100, position / duration * 100) : 0}%` } as React.CSSProperties}
          onPointerDown={(event) => { dragging.current = true; event.currentTarget.setPointerCapture(event.pointerId) }}
          onPointerCancel={() => { dragging.current = false; setScrub(null) }}
          onPointerUp={(event) => { dragging.current = false; setScrub(null); void control({ kind: 'seek', seconds: event.currentTarget.valueAsNumber }) }}
          onChange={(event) => { const seconds = event.currentTarget.valueAsNumber; if (dragging.current) setScrub(seconds); else void control({ kind: 'seek', seconds }) }} />
        <span>{formatTime(duration)}</span>
      </div>
      <div className="player-toolbar">
        <div className="transport">
          <button className="icon-button" aria-label="Back 10 seconds" title="Back 10 seconds" disabled={unavailable} onClick={() => void control({ kind: 'jump', seconds: -10 })}><RotateCcw size={16} /></button>
          <button className="play-toggle" aria-label={state?.paused ? 'Play' : 'Pause'} title="Play or pause (Space)" disabled={unavailable} onClick={() => void control({ kind: 'toggle_pause' })}>{state?.paused ? <Play size={17} fill="currentColor" /> : <Pause size={17} fill="currentColor" />}</button>
          <button className="icon-button" aria-label="Forward 10 seconds" title="Forward 10 seconds" disabled={unavailable} onClick={() => void control({ kind: 'jump', seconds: 10 })}><RotateCw size={16} /></button>
          <button className="icon-button" aria-label={state?.muted ? 'Unmute' : 'Mute'} disabled={unavailable} onClick={() => void control({ kind: 'toggle_mute' })}>{state?.muted ? <VolumeX size={17} /> : <Volume2 size={17} />}</button>
          <input className="player-volume" type="range" aria-label="Volume" min={0} max={100} value={state?.volume ?? 100} disabled={unavailable} onChange={(event) => void control({ kind: 'volume', value: event.currentTarget.valueAsNumber })} />
        </div>
        <div className="player-selects">
          <label>Speed<select aria-label="Playback speed" title="Adjust speed with [ and ]" disabled={unavailable} value={activeSpeed} onChange={(event) => void control({ kind: 'speed', value: Number(event.currentTarget.value) })}>
            {speeds.map((speed) => <option key={speed} value={speed}>{Number.isInteger(speed) ? speed.toFixed(1) : speed}×</option>)}
          </select></label>
          <label>Audio<select aria-label="Audio track" disabled={unavailable || (!state?.russian_available && !state?.japanese_available)} value={state?.audio_mode ?? ''} onChange={(event) => void control({ kind: 'audio', mode: event.currentTarget.value as AudioMode })}>
            {!state?.audio_mode && <option value="" disabled>Current track</option>}
            <option value="russian" disabled={!state?.russian_available}>RU Dub</option><option value="japanese" disabled={!state?.japanese_available}>Original JP</option>
            <option value="stereo_ab" disabled={!state?.japanese_available || !state?.russian_available} title="Japanese left, Russian right">Stereo A/B</option>
          </select></label>
          <label>Subtitles<select aria-label="Subtitle track" disabled={unavailable || !state?.subtitles.length} value={state?.subtitle ?? ''} onChange={(event) => void control({ kind: 'subtitle', id: event.currentTarget.value === '' ? null : Number(event.currentTarget.value) })}>
            <option value="">Off</option>{state?.subtitles.map((track) => <option key={track.id} value={track.id}>{track.label}</option>)}
          </select></label>
          <label>Chapters<select aria-label="Chapter" disabled={unavailable || !state?.chapters.length} value={state?.chapter ?? ''} onChange={(event) => void control({ kind: 'chapter', index: Number(event.currentTarget.value) })}>
            {state?.chapter == null && <option value="" disabled>{state?.chapters.length ? 'Select' : 'None'}</option>}
            {state?.chapters.map((chapter) => <option key={chapter.index} value={chapter.index}>{formatTime(chapter.seconds)} · {chapter.title}</option>)}
          </select></label>
        </div>
      </div>
    </section>
  </main>
}

createRoot(document.getElementById('root')!).render(<Player />)
