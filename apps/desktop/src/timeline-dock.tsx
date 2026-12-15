import { invoke } from '@tauri-apps/api/core'
import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react'
import { CheckCheck, Headphones, LoaderCircle, RotateCcw, Save, X, ZoomIn, ZoomOut } from 'lucide-react'
import {
  api,
  onTimelineTranscriptionProgress,
  type EdlSegment,
  type PlayerTimelineData,
  type PreviewSliceView,
  type QaView,
  type SubtitleEvent,
  type TimelineMarker,
} from './api'
import {
  DEFAULT_DUCKING_DB,
  type DragMode,
  type Item,
  WARN_SPEED,
  clamp,
  convertGapToRu,
  convertToGap,
  dragClip,
  patchItem,
  reflow,
  resetSpeed,
  speedOf,
  toItems,
  toSegments,
} from './timeline-model'
import './timeline.css'

const GUTTER = 84
const RULER_H = 22
const JP_H = 64
const RU_H = 84
const QA_H = 28
const MIN_PPM = 0.004
const MAX_PPM = 1
const DEFAULT_PPM = 0.03
const AUDITION_DEBOUNCE_MS = 250
const AUTO_ISOLATE_TEMPO = 1.04
const RISKY_CODES = new Set(['RISKY_CUT', 'SPEECH_ENERGY_AT_CUT'])
const FLAG_CODES = new Set(['RISKY_CUT', 'SPEECH_ENERGY_AT_CUT', 'SUBTITLE_COLLISION', 'Gap'])

export type PreviewSource = 'edited' | 'original' | 'jp'
export type TimelineMode = 'final' | 'preview' | 'other'

export interface TimelineDockProps {
  jobId: string
  open: boolean
  mode: TimelineMode
  positionMs: number
  paused: boolean
  rebuilding: boolean
  selectedMarkerId: string | null
  reloadToken: number
  onClose: () => void
  onSeek: (ms: number) => void
  onMarkerSeek: (marker: TimelineMarker) => void
  onPreviewed: (view: PreviewSliceView) => void
  onBackToFinal: () => void
  onRebuilt: (view: QaView) => void
  onError: (message: string) => void
}

function formatClock(ms: number, fine: boolean) {
  const total = Math.max(0, ms) / 1000
  const hours = Math.floor(total / 3600)
  const minutes = Math.floor((total % 3600) / 60)
  const seconds = total % 60
  const secondText = fine ? seconds.toFixed(1).padStart(4, '0') : String(Math.floor(seconds)).padStart(2, '0')
  return `${hours ? `${hours}:${String(minutes).padStart(2, '0')}` : minutes}:${secondText}`
}

function drawPeaks(
  canvas: HTMLCanvasElement | null,
  peaks: number[] | undefined,
  bucketMs: number,
  scrollLeft: number,
  width: number,
  height: number,
  pxPerMs: number,
  color: string,
) {
  if (!canvas) return
  const ratio = window.devicePixelRatio || 1
  const w = Math.max(1, Math.floor(width))
  if (canvas.width !== Math.floor(w * ratio) || canvas.height !== Math.floor(height * ratio)) {
    canvas.width = Math.floor(w * ratio)
    canvas.height = Math.floor(height * ratio)
  }
  const context = canvas.getContext('2d')
  if (!context) return
  context.setTransform(ratio, 0, 0, ratio, 0, 0)
  context.clearRect(0, 0, w, height)
  if (!peaks || peaks.length === 0 || bucketMs <= 0) return
  context.fillStyle = color
  const middle = height / 2
  for (let x = 0; x < w; x += 1) {
    const from = Math.floor((scrollLeft + x) / pxPerMs / bucketMs)
    if (from >= peaks.length) break
    const to = Math.max(from, Math.ceil((scrollLeft + x + 1) / pxPerMs / bucketMs) - 1)
    let peak = 0
    for (let i = Math.max(0, from); i <= Math.min(to, peaks.length - 1); i += 1) {
      if (peaks[i] > peak) peak = peaks[i]
    }
    const barHeight = Math.max(1, peak * (height - 6))
    context.fillRect(x, middle - barHeight / 2, 1, barHeight)
  }
}

function overlappingSubtitle(subtitles: SubtitleEvent[], start: number, end: number) {
  let best: SubtitleEvent | null = null
  let bestOverlap = 0
  for (const subtitle of subtitles) {
    if (subtitle.start_ms >= end) break
    const overlap = Math.min(end, subtitle.end_ms) - Math.max(start, subtitle.start_ms)
    if (overlap > bestOverlap) {
      best = subtitle
      bestOverlap = overlap
    }
  }
  return best
}

function baseName(path: string) {
  return path.split(/[\\/]/).pop() ?? path
}

export function TimelineDock(props: TimelineDockProps) {
  const {
    jobId, open, mode, positionMs, paused, rebuilding, selectedMarkerId, reloadToken,
    onClose, onSeek, onMarkerSeek, onPreviewed, onBackToFinal, onRebuilt, onError,
  } = props

  const scrollRef = useRef<HTMLDivElement>(null)
  const jpCanvas = useRef<HTMLCanvasElement>(null)
  const ruCanvas = useRef<HTMLCanvasElement>(null)
  const itemsRef = useRef<Item[]>([])
  const originalSegments = useRef<EdlSegment[]>([])
  const anchorRef = useRef<{ ms: number; cursorX: number } | null>(null)
  const ppmRef = useRef(DEFAULT_PPM)
  const dragRef = useRef<{ mode: DragMode; uid: number; startX: number; base: Item[]; moved: boolean } | null>(null)
  const auditionTimer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined)
  const previewBusy = useRef(false)
  const previewPending = useRef<{ centerMs: number; source: PreviewSource } | null>(null)
  const lastCenter = useRef(0)

  const [data, setData] = useState<PlayerTimelineData | null>(null)
  const [items, setItems] = useState<Item[]>([])
  const [originalJson, setOriginalJson] = useState('[]')
  const [loading, setLoading] = useState(false)
  const [selected, setSelected] = useState<number | null>(null)
  const [editing, setEditing] = useState<{ uid: number; value: string } | null>(null)
  const [pxPerMs, setPxPerMs] = useState(DEFAULT_PPM)
  const [scrollLeft, setScrollLeft] = useState(0)
  const [viewport, setViewport] = useState({ width: 800, height: 220 })
  const [dockHeight, setDockHeight] = useState(() => Math.round(window.innerHeight * 0.38))
  const [source, setSource] = useState<PreviewSource>('edited')
  const [previewing, setPreviewing] = useState(false)
  const [saving, setSaving] = useState(false)
  const [transcriptionProgress, setTranscriptionProgress] = useState<number | null>(null)
  const [transcriptionReload, setTranscriptionReload] = useState(0)
  const activeJob = useRef(jobId)
  activeJob.current = jobId
  const transcribing = transcriptionProgress !== null

  ppmRef.current = pxPerMs
  const durationMs = data?.duration_ms ?? 0
  const dirty = useMemo(() => JSON.stringify(toSegments(items)) !== originalJson, [items, originalJson])
  const subtitles = data?.subtitles
  const markers = data?.markers

  const setLive = useCallback((next: Item[]) => {
    itemsRef.current = next
    setItems(next)
  }, [])

  useEffect(() => {
    let cancelled = false
    setLoading(true)
    api.getTimelineData(jobId)
      .then((loaded) => {
        if (cancelled) return
        setData(loaded)
        originalSegments.current = loaded.segments
        setOriginalJson(JSON.stringify(loaded.segments))
        setLive(toItems(loaded.segments))
        setSelected(null)
      })
      .catch((cause) => { if (!cancelled) onError(String(cause)) })
      .finally(() => { if (!cancelled) setLoading(false) })
    return () => { cancelled = true }
  }, [jobId, reloadToken, transcriptionReload, onError, setLive])

  useEffect(() => {
    const node = scrollRef.current
    if (!node) return
    const observer = new ResizeObserver(() => setViewport({ width: node.clientWidth, height: node.clientHeight }))
    observer.observe(node)
    setViewport({ width: node.clientWidth, height: node.clientHeight })
    return () => observer.disconnect()
  }, [open])

  useEffect(() => {
    const node = scrollRef.current
    if (!node) return
    const onWheel = (event: WheelEvent) => {
      if (!event.ctrlKey) return
      event.preventDefault()
      const cursorX = event.clientX - node.getBoundingClientRect().left
      anchorRef.current = { ms: (node.scrollLeft + cursorX - GUTTER) / ppmRef.current, cursorX }
      setPxPerMs(clamp(ppmRef.current * (event.deltaY < 0 ? 1.15 : 1 / 1.15), MIN_PPM, MAX_PPM))
    }
    node.addEventListener('wheel', onWheel, { passive: false })
    return () => node.removeEventListener('wheel', onWheel)
  }, [open])

  useLayoutEffect(() => {
    const anchor = anchorRef.current
    const node = scrollRef.current
    if (!anchor || !node) return
    anchorRef.current = null
    node.scrollLeft = Math.max(0, GUTTER + anchor.ms * pxPerMs - anchor.cursorX)
    setScrollLeft(node.scrollLeft)
  }, [pxPerMs])

  const zoomBy = (factor: number) => {
    const node = scrollRef.current
    const cursorX = GUTTER + (viewport.width - GUTTER) / 2
    if (node) anchorRef.current = { ms: (node.scrollLeft + cursorX - GUTTER) / pxPerMs, cursorX }
    setPxPerMs((value) => clamp(value * factor, MIN_PPM, MAX_PPM))
  }

  const visibleWidth = Math.max(1, viewport.width - GUTTER)
  const startMs = scrollLeft / pxPerMs
  const endMs = (scrollLeft + visibleWidth) / pxPerMs

  useEffect(() => {
    if (!open || !data) return
    const bucket = data.waveform.bucket_ms
    drawPeaks(jpCanvas.current, data.waveform.jp, bucket, scrollLeft, visibleWidth, JP_H, pxPerMs, 'rgba(120, 170, 255, 0.85)')
    drawPeaks(ruCanvas.current, data.waveform.ru, bucket, scrollLeft, visibleWidth, RU_H, pxPerMs, 'rgba(117, 226, 190, 0.45)')
  }, [open, data, scrollLeft, visibleWidth, pxPerMs])

  useEffect(() => {
    const node = scrollRef.current
    if (!open || paused || mode === 'other' || !node) return
    const x = positionMs * pxPerMs
    if (x < node.scrollLeft || x > node.scrollLeft + visibleWidth * 0.92) {
      node.scrollLeft = Math.max(0, x - visibleWidth * 0.1)
    }
  }, [open, paused, mode, positionMs, pxPerMs, visibleWidth])

  const runPreview = useCallback(async (centerMs: number, chosen: PreviewSource) => {
    previewPending.current = { centerMs, source: chosen }
    if (previewBusy.current) return
    previewBusy.current = true
    setPreviewing(true)
    try {
      while (previewPending.current) {
        const job = previewPending.current
        previewPending.current = null
        const total = data?.duration_ms ?? 0
        const segments: EdlSegment[] = job.source === 'edited'
          ? toSegments(itemsRef.current)
          : job.source === 'original'
            ? originalSegments.current
            : [{ kind: 'Gap', dst_start_ms: 0, dst_end_ms: Math.max(1, total), tempo_factor: 1, text: null, isolate_vocals: false, ducking_db: DEFAULT_DUCKING_DB }]
        onPreviewed(await api.previewEdlEdit(jobId, job.centerMs, segments))
      }
    } catch (cause) {
      onError(String(cause))
    } finally {
      previewBusy.current = false
      setPreviewing(false)
    }
  }, [data?.duration_ms, jobId, onError, onPreviewed])

  const scheduleAudition = useCallback((centerMs: number, chosen: PreviewSource = 'edited') => {
    lastCenter.current = centerMs
    clearTimeout(auditionTimer.current)
    auditionTimer.current = setTimeout(() => void runPreview(centerMs, chosen), AUDITION_DEBOUNCE_MS)
  }, [runPreview])

  useEffect(() => () => clearTimeout(auditionTimer.current), [])

  const selectedItem = items.find((item) => item.uid === selected) ?? null

  const commit = useCallback((next: Item[], centerMs: number) => {
    setLive(next)
    scheduleAudition(centerMs, source === 'jp' ? 'edited' : source)
  }, [scheduleAudition, setLive, source])

  const centerOf = (seg: EdlSegment) => Math.round((seg.dst_start_ms + seg.dst_end_ms) / 2)

  const beginDrag = (event: React.PointerEvent, uid: number, dragMode: DragMode) => {
    if (event.button !== 0 || rebuilding) return
    event.stopPropagation()
    event.currentTarget.setPointerCapture(event.pointerId)
    dragRef.current = { mode: dragMode, uid, startX: event.clientX, base: itemsRef.current, moved: false }
    setSelected(uid)
  }

  const moveDrag = (event: React.PointerEvent) => {
    const drag = dragRef.current
    if (!drag) return
    const dx = event.clientX - drag.startX
    if (Math.abs(dx) > 2) drag.moved = true
    if (!drag.moved) return
    setLive(dragClip(drag.base, drag.uid, drag.mode, dx / pxPerMs, durationMs))
  }

  const endDrag = () => {
    const drag = dragRef.current
    dragRef.current = null
    if (!drag?.moved) return
    const seg = itemsRef.current.find((item) => item.uid === drag.uid)?.seg
    if (!seg) return
    scheduleAudition(drag.mode === 'start' ? seg.dst_start_ms : drag.mode === 'end' ? seg.dst_end_ms : centerOf(seg), source === 'jp' ? 'edited' : source)
  }

  const change = (uid: number, update: (seg: EdlSegment) => EdlSegment) => {
    const next = patchItem(itemsRef.current, uid, update)
    const seg = next.find((item) => item.uid === uid)?.seg
    setLive(next)
    setSource('edited')
    scheduleAudition(seg ? centerOf(seg) : lastCenter.current)
  }

  const commitText = () => {
    if (!editing) return
    const text = editing.value.trim()
    setLive(patchItem(itemsRef.current, editing.uid, (seg) => ({ ...seg, text: text || null })))
    setEditing(null)
  }

  const seekFromPointer = (event: React.MouseEvent) => {
    const node = scrollRef.current
    if (!node) return
    const x = event.clientX - node.getBoundingClientRect().left + node.scrollLeft - GUTTER
    if (x < 0) return
    onSeek(Math.max(0, Math.round(x / pxPerMs)))
  }

  const onMarker = (marker: TimelineMarker) => {
    const hit = itemsRef.current.find((item) => marker.timestamp_ms >= item.seg.dst_start_ms && marker.timestamp_ms <= item.seg.dst_end_ms)
    if (hit) setSelected(hit.uid)
    onMarkerSeek(marker)
  }

  const audition = (chosen: PreviewSource) => {
    clearTimeout(auditionTimer.current)
    const center = selectedItem ? centerOf(selectedItem.seg) : mode === 'other' ? lastCenter.current : Math.round(positionMs)
    lastCenter.current = center
    void runPreview(center, chosen)
  }

  const transcribe = async (scope: 'range' | 'full') => {
    setEditing(null)
    setTranscriptionProgress(0)
    let stop: (() => void) | undefined
    try {
      stop = await onTimelineTranscriptionProgress(({ job_id, percent }) => {
        if (job_id === jobId && activeJob.current === jobId) setTranscriptionProgress(percent)
      })
      if (scope === 'full') {
        await invoke('transcribe_full_episode', { jobId })
      } else {
        const center = mode === 'other' ? lastCenter.current : positionMs
        const startMs = clamp(Math.round(center) - 1_000, 0, Math.max(0, durationMs - 2_000))
        await invoke('transcribe_timeline_range', { jobId, startMs, endMs: Math.min(durationMs, startMs + 2_000) })
      }
      if (activeJob.current === jobId) {
        setLoading(true)
        setTranscriptionReload((value) => value + 1)
      }
    } catch (cause) {
      if (activeJob.current === jobId) onError(String(cause))
    } finally {
      stop?.()
      if (activeJob.current === jobId) setTranscriptionProgress(null)
    }
  }

  useEffect(() => setTranscriptionProgress(null), [jobId])

  const save = async (approve: boolean) => {
    setSaving(true)
    try {
      const segments = toSegments(itemsRef.current)
      const view = await api.applyEdlAndRebuild(jobId, segments, approve)
      setOriginalJson(JSON.stringify(segments))
      onRebuilt(view)
    } catch (cause) {
      onError(String(cause))
    } finally {
      setSaving(false)
    }
  }

  const startResize = (event: React.PointerEvent) => {
    event.currentTarget.setPointerCapture(event.pointerId)
    const startY = event.clientY
    const startHeight = dockHeight
    const move = (next: PointerEvent) => setDockHeight(clamp(startHeight + startY - next.clientY, 170, Math.round(window.innerHeight * 0.7)))
    const stop = () => { window.removeEventListener('pointermove', move); window.removeEventListener('pointerup', stop) }
    window.addEventListener('pointermove', move)
    window.addEventListener('pointerup', stop)
  }

  const tickStep = [100, 250, 500, 1_000, 2_000, 5_000, 10_000, 15_000, 30_000, 60_000, 120_000, 300_000, 600_000]
    .find((step) => step * pxPerMs >= 72) ?? 600_000
  const ticks: number[] = []
  for (let t = Math.floor(startMs / tickStep) * tickStep; t <= endMs; t += tickStep) ticks.push(t)

  const contentWidth = GUTTER + Math.max(durationMs, 1) * pxPerMs + 120
  const playheadVisible = mode !== 'other'
  const left = (ms: number) => GUTTER + ms * pxPerMs

  const visibleSubtitles = (subtitles ?? []).filter((event) => event.end_ms >= startMs && event.start_ms <= endMs)
  const visibleItems = items.filter((item) => item.seg.dst_end_ms >= startMs && item.seg.dst_start_ms <= endMs)
  const visibleMarkers = (markers ?? []).filter((marker) => FLAG_CODES.has(marker.code) && marker.timestamp_ms >= startMs - 500 && marker.timestamp_ms <= endMs)

  const risk = (seg: EdlSegment) => {
    let amber = false
    for (const marker of markers ?? []) {
      if (marker.timestamp_ms < seg.dst_start_ms - 60 || marker.timestamp_ms > seg.dst_end_ms + 60) continue
      if (RISKY_CODES.has(marker.code)) return 'risky'
      if (marker.code === 'SUBTITLE_COLLISION') amber = true
    }
    return amber ? 'minor' : 'clean'
  }

  const caption = (seg: EdlSegment) => {
    const text = seg.text?.trim()
    if (text) return text
    if (seg.kind === 'Match') return `Match · ${baseName(seg.donor_file)}`
    return overlappingSubtitle(subtitles ?? [], seg.dst_start_ms, seg.dst_end_ms)?.text ?? 'Gap · JP fallback'
  }

  const selectedSeg = selectedItem?.seg
  const selectedSpeed = selectedSeg ? speedOf(selectedSeg) : 1

  return (
    <section className="tl-dock" style={{ height: dockHeight, display: open ? undefined : 'none' }} aria-label="Timeline">
      <div className="tl-resize" onPointerDown={startResize} title="Drag to resize" />
      <header className="tl-header">
        <strong>Timeline</strong>
        {loading && <LoaderCircle size={14} className="animate-spin" />}
        {dirty && <span className="tl-dirty">Unsaved edits</span>}
        <div className="tl-header-actions">
          <button type="button" className="tl-btn" title="Zoom out (Ctrl + Wheel)" onClick={() => zoomBy(1 / 1.3)}><ZoomOut size={14} /></button>
          <button type="button" className="tl-btn" title="Zoom in (Ctrl + Wheel)" onClick={() => zoomBy(1.3)}><ZoomIn size={14} /></button>
          <select
            className="tl-select"
            aria-label="Transcribe Phrases"
            title={dirty ? 'Save timeline edits before transcribing' : undefined}
            value=""
            disabled={dirty || !!editing || loading || !durationMs || rebuilding || saving || transcribing}
            onChange={(event) => {
              const scope = event.currentTarget.value
              event.currentTarget.blur()
              if (scope === 'range' || scope === 'full') void transcribe(scope)
            }}
          >
            <option value="" disabled>Transcribe Phrases</option>
            <option value="range">Around Playhead</option>
            <option value="full">Full Episode</option>
          </select>
          {transcribing && <span role="status">Transcribing {transcriptionProgress}%</span>}
          <select className="tl-select" aria-label="Preview source" value={source} onChange={(event) => { const next = event.currentTarget.value as PreviewSource; setSource(next); audition(next) }}>
            <option value="edited">Edited RU</option>
            <option value="original">Original RU</option>
            <option value="jp">JP Reference</option>
          </select>
          <button type="button" className="tl-btn" disabled={previewing || !data || rebuilding} onClick={(event) => { event.currentTarget.blur(); audition(source) }} title="Render and audition an 8 second snippet, then press Space">
            {previewing ? <LoaderCircle size={14} className="animate-spin" /> : <Headphones size={14} />} Preview Edit
          </button>
          {mode === 'preview' && <button type="button" className="tl-btn" onClick={onBackToFinal}>Back to Final MKV</button>}
          <button type="button" className="tl-btn primary" disabled={!dirty || saving || rebuilding || transcribing} onClick={(event) => { event.currentTarget.blur(); void save(false) }}>
            {saving ? <LoaderCircle size={14} className="animate-spin" /> : <Save size={14} />} Save &amp; Rebuild MKV
          </button>
          <button type="button" className="tl-btn primary" disabled={!dirty || saving || rebuilding || transcribing} onClick={(event) => { event.currentTarget.blur(); void save(true) }}>
            <CheckCheck size={14} /> Save, Rebuild &amp; Approve
          </button>
          <button type="button" className="tl-btn" aria-label="Close timeline" onClick={onClose}><X size={14} /></button>
        </div>
      </header>

      <div className="tl-scroll" ref={scrollRef} onScroll={(event) => setScrollLeft(event.currentTarget.scrollLeft)}>
        <div className="tl-content" style={{ width: contentWidth }}>
          <div className="tl-row tl-ruler" style={{ height: RULER_H }} onClick={seekFromPointer}>
            <div className="tl-label">Time</div>
            {ticks.map((tick) => (
              <span key={tick} className="tl-tick" style={{ left: left(tick) }}>{formatClock(tick, tickStep < 1_000)}</span>
            ))}
          </div>

          <div className="tl-row" style={{ height: JP_H }}>
            <div className="tl-label">JP + ASS</div>
            <canvas ref={jpCanvas} className="tl-canvas" style={{ width: visibleWidth, height: JP_H }} />
            {visibleSubtitles.map((event, index) => (
              <div
                key={`${event.start_ms}-${index}`}
                className="tl-sub"
                style={{ left: left(event.start_ms), width: Math.max(3, (event.end_ms - event.start_ms) * pxPerMs) }}
                title={`${formatClock(event.start_ms, true)} \u2013 ${formatClock(event.end_ms, true)}\n${event.text}`}
                onClick={() => onSeek(event.start_ms)}
              >{event.text}</div>
            ))}
          </div>

          <div className="tl-row" style={{ height: RU_H }} inert={transcribing || loading}>
            <div className="tl-label">RU Dub</div>
            <canvas ref={ruCanvas} className="tl-canvas" style={{ width: visibleWidth, height: RU_H }} />
            {visibleItems.map((item) => {
              const seg = item.seg
              const speed = speedOf(seg)
              const state = seg.kind === 'Gap' ? 'gap' : risk(seg)
              const active = item.uid === selected
              const isEditing = editing?.uid === item.uid
              return (
                <div
                  key={item.uid}
                  className={`tl-clip ${state} ${active ? 'selected' : ''}`}
                  style={{ left: left(seg.dst_start_ms), width: Math.max(6, dstDurationPx(seg, pxPerMs)) }}
                  title={`${formatClock(seg.dst_start_ms, true)} \u2013 ${formatClock(seg.dst_end_ms, true)}
${caption(seg)}`}
                  onPointerDown={(event) => (seg.kind === 'Match' ? beginDrag(event, item.uid, 'move') : (event.stopPropagation(), setSelected(item.uid)))}
                  onPointerMove={moveDrag}
                  onPointerUp={endDrag}
                  onPointerCancel={endDrag}
                  onDoubleClick={() => { setSelected(item.uid); setEditing({ uid: item.uid, value: seg.text ?? '' }) }}
                >
                  {seg.kind === 'Match' && <i className="tl-handle left" onPointerDown={(event) => beginDrag(event, item.uid, 'start')} />}
                  {isEditing ? (
                    <input
                      className="tl-inline"
                      autoFocus
                      value={editing.value}
                      onPointerDown={(event) => event.stopPropagation()}
                      onChange={(event) => setEditing({ uid: item.uid, value: event.currentTarget.value })}
                      onBlur={commitText}
                      onKeyDown={(event) => { event.stopPropagation(); if (event.key === 'Enter') commitText(); if (event.key === 'Escape') setEditing(null) }}
                    />
                  ) : <span className="tl-caption">{caption(seg)}</span>}
                  {seg.kind === 'Match' && <b className={`tl-speed ${speed > WARN_SPEED ? 'warn' : ''}`}>{speed.toFixed(2)}x</b>}
                  {seg.kind === 'Match' && <i className="tl-handle right" onPointerDown={(event) => beginDrag(event, item.uid, 'end')} />}
                </div>
              )
            })}
          </div>

          <div className="tl-row" style={{ height: QA_H }}>
            <div className="tl-label">QA</div>
            {visibleMarkers.map((marker) => (
              <button
                key={marker.id}
                type="button"
                className={`tl-flag ${RISKY_CODES.has(marker.code) ? 'risky' : marker.code === 'Gap' ? 'gap' : 'minor'} ${marker.id === selectedMarkerId ? 'selected' : ''}`}
                style={{ left: left(marker.timestamp_ms) }}
                title={`${marker.code} \u00b7 ${formatClock(marker.timestamp_ms, true)}\n${marker.message}`}
                onClick={() => onMarker(marker)}
              >{marker.code === 'Gap' ? 'G' : marker.code === 'SUBTITLE_COLLISION' ? 'S' : 'R'}</button>
            ))}
          </div>

          {playheadVisible && <div className="tl-playhead" style={{ left: left(positionMs) }} />}
        </div>
      </div>

      <div className="tl-inspector" inert={transcribing || loading}>
        {selectedItem && selectedSeg ? (
          <>
            <span className="tl-inspector-title">Clip {items.indexOf(selectedItem) + 1} · {selectedSeg.kind}</span>
            <input
              className="tl-text"
              aria-label="Clip caption"
              placeholder="Caption"
              value={selectedSeg.text ?? ''}
              onChange={(event) => { const value = event.currentTarget.value; setLive(patchItem(itemsRef.current, selectedItem.uid, (seg) => ({ ...seg, text: value || null }))) }}
              onKeyDown={(event) => event.stopPropagation()}
            />
            {selectedSeg.kind === 'Match' ? (
              <>
                <b className={`tl-speed inline ${selectedSpeed > WARN_SPEED ? 'warn' : ''}`}>{selectedSpeed.toFixed(2)}x</b>
                <button type="button" className="tl-btn" onClick={() => commit(resetSpeed(itemsRef.current, selectedItem.uid, durationMs), centerOf(selectedSeg))}><RotateCcw size={12} /> Reset 1.00x</button>
                <span className="tl-group">Length
                  <button type="button" className="tl-btn" onClick={() => commit(dragClip(itemsRef.current, selectedItem.uid, 'end', -10, durationMs), centerOf(selectedSeg))}>−10ms</button>
                  <button type="button" className="tl-btn" onClick={() => commit(dragClip(itemsRef.current, selectedItem.uid, 'end', 10, durationMs), centerOf(selectedSeg))}>+10ms</button>
                </span>
                <span className="tl-group">Shift
                  <button type="button" className="tl-btn" onClick={() => commit(dragClip(itemsRef.current, selectedItem.uid, 'move', -10, durationMs), centerOf(selectedSeg))}>−10ms</button>
                  <button type="button" className="tl-btn" onClick={() => commit(dragClip(itemsRef.current, selectedItem.uid, 'move', 10, durationMs), centerOf(selectedSeg))}>+10ms</button>
                </span>
                <label
                  className={`tl-group ${(selectedSeg.tempo_factor ?? 1) > AUTO_ISOLATE_TEMPO ? 'tl-speed inline warn' : ''}`}
                  title="Voice isolation also runs automatically above 1.04x for donors with one audio track"
                >
                  <input type="checkbox" checked={selectedSeg.isolate_vocals ?? false} onChange={(event) => { const checked = event.currentTarget.checked; change(selectedItem.uid, (seg) => ({ ...seg, isolate_vocals: checked })) }} /> Isolate Voice
                </label>
              </>
            ) : null}
            <label className="tl-group" title={selectedSeg.kind === 'Match' ? 'Japanese audio attenuation while isolated Russian voice is active' : 'Level offset for Japanese fallback audio'}>Ducking {(selectedSeg.ducking_db ?? DEFAULT_DUCKING_DB).toFixed(0)} dB
              <input type="range" min={-30} max={0} step={1} value={selectedSeg.ducking_db ?? DEFAULT_DUCKING_DB} onChange={(event) => { const value = event.currentTarget.valueAsNumber; change(selectedItem.uid, (seg) => ({ ...seg, ducking_db: value })) }} />
            </label>
            {selectedSeg.kind === 'Match' ? (
              <button type="button" className="tl-btn" onClick={() => commit(convertToGap(itemsRef.current, selectedItem.uid), centerOf(selectedSeg))}>Convert to JP Fallback</button>
            ) : (
              <button type="button" className="tl-btn" title="Continues the donor timeline of the closest matched clip" onClick={() => { const next = convertGapToRu(itemsRef.current, selectedItem.uid); if (next) commit(reflow(next), centerOf(selectedSeg)); else onError('No matched clip is available to borrow donor audio from') }}>Convert Gap to RU</button>
            )}
          </>
        ) : <span className="tl-hint">Click a clip to inspect it. Drag edges to speed up or slow down without trimming words, drag the body to move, double-click to rename. Ctrl + Wheel zooms. Press Space after Preview Edit to audition.</span>}
      </div>
    </section>
  )
}

function dstDurationPx(seg: EdlSegment, pxPerMs: number) {
  return (seg.dst_end_ms - seg.dst_start_ms) * pxPerMs
}
