import { createPortal } from 'react-dom'
import { invoke, isTauri } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import { Fragment, memo, useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState, type MutableRefObject } from 'react'
import { CheckCheck, Headphones, Redo2, RotateCcw, Save, Scissors, Undo2, X, ZoomIn, ZoomOut } from 'lucide-react'
import {
  api,
  audioLevelingHelp,
  audioLevelingOptions,
  audioLevelingTitle,
  type AudioLeveling,
  onTimelineTranscriptionProgress,
  type DonorAudio,
  type EdlSegment,
  type EnvelopePoint,
  type PlayerTimelineData,
  type PreviewSliceView,
  type SubtitleEvent,
  type TimelineMarker,
} from './api'
import {
  DEFAULT_DUCKING_DB,
  type TimelineHistory,
  autoCrossfade,
  crossfades,
  donorLabel,
  dstDuration,
  emptyTimelineHistory,
  evaluateEnvelopeGain,
  insertEnvelopePoint,
  moveEnvelopePoint,
  nearbyEnvelopeSignature,
  normalizeEnvelope,
  pushTimelineHistory,
  redoTimelineHistory,
  removeEnvelopePoint,
  splitClipAtTime,
  trackOf,
  type RuTrack,
  type DragMode,
  type Item,
  type MatchSegment,
  MAX_TEMPO,
  MIN_CLIP_MS,
  MIN_TEMPO,
  WARN_SPEED,
  clamp,
  convertGapToRu,
  convertToGap,
  dragClip,
  patchItem,
  reflow,
  setClipTempo,
  speedOf,
  toItems,
  toSegments,
  undoTimelineHistory,
} from './timeline-model'
import './timeline.css'

const GUTTER = 104
const RULER_H = 22
const MIN_LANE_H = 28
const MAX_LANE_H = 110
const DEFAULT_LANE_H = 72
const ENV_H = 56
const ENV_PAD_Y = 7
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

export interface LiveCut {
  original_ms: number
  issue?: { code: string; reason: string }
}

function cutPairs(segments: EdlSegment[]) {
  return segments.flatMap((left, index): [EdlSegment, EdlSegment][] => {
    const right = segments[index + 1]
    return right && left.dst_end_ms === right.dst_start_ms && (left.kind === 'Match' || right.kind === 'Match')
      ? [[left, right]] : []
  })
}

function audioSignature(segments: EdlSegment[]) {
  return JSON.stringify(segments.map(({ text: _text, ...segment }) => segment))
}

interface TimelineProgress {
  job_id: string
  operation: 'load' | 'preview' | 'export'
  percent: number
  label: string
}

type MultiresolutionWaveform = PlayerTimelineData['waveform'] & {
  overview_bucket_ms?: number
  jp_overview?: number[]
  ru_overview?: number[]
}

export interface TimelineDockProps {
  jobId: string
  open: boolean
  mode: TimelineMode
  positionMs: number
  paused: boolean
  rebuilding: boolean
  saveLocked: boolean
  selectedMarkerId: string | null
  reloadToken: number
  exitRequest: MutableRefObject<((close: () => void) => void) | null>
  onClose: () => void
  onSeek: (ms: number) => void
  onMarkerSeek: (marker: TimelineMarker) => void
  onPreview: (key: string, render: () => Promise<PreviewSliceView>, isCurrent: () => boolean, seek: boolean, leveling: AudioLeveling) => Promise<void>
  onLevelingChange?: (current: AudioLeveling, saved: AudioLeveling) => void
  onLiveCuts: (cuts: LiveCut[] | null) => void
  auditionActive: boolean
  loopAudition: boolean
  onToggleLoop: () => void
  onStopAudition: () => void
  onBackToFinal: () => void
  onSaved: (rebuilding: boolean, reviewedRisks: number[]) => void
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

const OVERSCAN_PX = 120

function useFrameBatch<T>(apply: (value: T) => void) {
  const latest = useRef(apply)
  latest.current = apply
  const pending = useRef<{ value: T } | null>(null)
  const frame = useRef<number | null>(null)
  const cancel = useCallback(() => {
    if (frame.current !== null) cancelAnimationFrame(frame.current)
    frame.current = null
    pending.current = null
  }, [])
  const flush = useCallback(() => {
    const current = pending.current
    cancel()
    if (current) latest.current(current.value)
  }, [cancel])
  const queue = useCallback((value: T) => {
    pending.current = { value }
    if (frame.current === null) frame.current = requestAnimationFrame(flush)
  }, [flush])
  useEffect(() => cancel, [cancel])
  return { queue, flush, cancel }
}

function lowerBound(length: number, before: (index: number) => boolean) {
  let left = 0
  let right = length
  while (left < right) {
    const middle = Math.floor((left + right) / 2)
    if (before(middle)) left = middle + 1
    else right = middle
  }
  return left
}

/** Prefix maximums retain long clips and subtitles that begin before the viewport. */
function indexIntervals<T>(values: readonly T[], start: (item: T) => number, end: (item: T) => number) {
  const sorted = values.some((value, index) => index > 0 && start(values[index - 1]) > start(value))
    ? [...values].sort((a, b) => start(a) - start(b))
    : values
  let max = 0
  const ends = sorted.map((value) => (max = Math.max(max, end(value))))
  return (left: number, right: number) => {
    const first = lowerBound(ends.length, (index) => ends[index] <= left)
    const stop = lowerBound(sorted.length, (index) => start(sorted[index]) < right)
    return sorted.slice(first, stop).filter((value) => end(value) > left)
  }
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
  let lastFrom = -1
  let lastTo = -1
  let peak = 0
  for (let x = 0; x < w; x += 1) {
    const from = Math.floor((scrollLeft + x) / pxPerMs / bucketMs)
    if (from >= peaks.length) break
    const to = Math.max(from, Math.ceil((scrollLeft + x + 1) / pxPerMs / bucketMs) - 1)
    if (from !== lastFrom || to !== lastTo) {
      peak = 0
      for (let i = Math.max(0, from); i <= Math.min(to, peaks.length - 1); i += 1) {
        if (peaks[i] > peak) peak = peaks[i]
      }
      lastFrom = from
      lastTo = to
    }
    const barHeight = Math.max(1, peak * (height - 6))
    context.fillRect(x, middle - barHeight / 2, 1, barHeight)
  }
}

function waveformLevel(waveform: MultiresolutionWaveform, language: 'jp' | 'ru', pxPerMs: number) {
  const overview = waveform.overview_bucket_ms ?? 0
  const peaks = language === 'jp' ? waveform.jp_overview : waveform.ru_overview
  return overview > 0 && overview * pxPerMs <= 1 && peaks?.length
    ? [peaks, overview] as const
    : [waveform[language], waveform.bucket_ms] as const
}

function TimelineProgressBar({ label, percent, elapsed }: {
  label: string
  percent: number
  elapsed: number
}) {
  const value = Math.round(clamp(percent, 0, 100))
  return <div className="tl-progress">
    <label>
      <span>{label}</span>
      <progress max={100} value={value} />
    </label>
    <span>{value}% · {formatClock(Math.max(0, elapsed), false)}</span>
  </div>
}

const ClipWaveform = memo(function ClipWaveform({ seg, donor, startMs, endMs, pxPerMs, laneHeight }: {
  seg: MatchSegment
  donor: DonorAudio
  startMs: number
  endMs: number
  pxPerMs: number
  laneHeight: number
}) {
  const canvas = useRef<HTMLCanvasElement>(null)
  const offsetMs = Math.max(0, startMs - seg.dst_start_ms)
  const width = (Math.min(endMs, seg.dst_end_ms) - seg.dst_start_ms - offsetMs) * pxPerMs
  const speed = speedOf(seg)
  const sourcePxPerMs = pxPerMs / speed
  const sourceMs = seg.src_start_ms + (seg.manual_offset_ms ?? 0) + offsetMs * speed
  const height = Math.max(8, laneHeight - 10)
  useLayoutEffect(() => {
    if (width <= 0) return
    drawPeaks(canvas.current, donor.peaks, donor.bucket_ms, sourceMs * sourcePxPerMs, width, height, sourcePxPerMs, 'rgba(117, 226, 190, 0.42)')
  }, [donor, sourceMs, sourcePxPerMs, width, height])
  return width > 0
    ? <canvas ref={canvas} className="tl-clip-waveform" aria-hidden="true" style={{ left: offsetMs * pxPerMs, width, height }} />
    : null
})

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

export function TimelineDock(props: TimelineDockProps) {
  const {
    jobId, open, mode, positionMs, paused, rebuilding, selectedMarkerId, reloadToken,
    onClose, onSeek, onMarkerSeek, onPreview, onLiveCuts, onBackToFinal, onSaved, onError,
  } = props

  const scrollRef = useRef<HTMLDivElement>(null)
  const envelopeSvg = useRef<SVGSVGElement>(null)
  const jpCanvas = useRef<HTMLCanvasElement>(null)
  const ruCanvas = useRef<HTMLCanvasElement>(null)
  const exitDialog = useRef<HTMLDialogElement>(null)
  const itemsRef = useRef<Item[]>([])
  const originalSegments = useRef<EdlSegment[]>([])
  const envelopeRef = useRef<EnvelopePoint[]>([])
  const originalEnvelopeRef = useRef<EnvelopePoint[]>([])
  const anchorRef = useRef<{ ms: number; cursorX: number } | null>(null)
  const ppmRef = useRef(DEFAULT_PPM)
  const dragRef = useRef<{
    mode: DragMode
    uid: number
    startX: number
    lastClientX: number
    lastClientY: number
    origin: Item[]
    base: Item[]
    moved: boolean
    track: RuTrack
    pointerId: number
    stretch: boolean
    initialLength: number
    lastDelta?: number
    lastTrack?: RuTrack
    lastStretch?: boolean
    wasDirty: boolean
  } | null>(null)
  const auditionTimer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined)
  const previewBusy = useRef(false)
  const previewPending = useRef<{ centerMs: number; source: PreviewSource; seek: boolean; revision: number } | null>(null)
  const previewRevision = useRef(0)
  const automaticWindow = useRef<number | null>(null)
  const manualAudition = useRef(false)
  const isOpen = useRef(open)
  isOpen.current = open
  const lastCenter = useRef(0)
  const historyRef = useRef<TimelineHistory>(emptyTimelineHistory())
  const sliderOriginRef = useRef<EdlSegment[] | null>(null)
  const captionOriginRef = useRef<{ uid: number; segments: EdlSegment[] } | null>(null)
  const envDragRef = useRef<{
    index: number
    pointerId: number
    origin: EnvelopePoint[]
    moved: boolean
    offsetX: number
    offsetY: number
  } | null>(null)
  const savePending = useRef(false)

  const [draggingClip, setDraggingClip] = useState(false)
  const [draggingEnv, setDraggingEnv] = useState(false)
  const [dragBadge, setDragBadge] = useState<{ text: string; warn: boolean; x: number; y: number } | null>(null)
  const [laneHeight, setLaneHeight] = useState(DEFAULT_LANE_H)
  const [data, setData] = useState<PlayerTimelineData | null>(null)
  const [liveCuts, setLiveCuts] = useState<LiveCut[]>([])
  const [auditing, setAuditing] = useState(false)
  const [items, setItems] = useState<Item[]>([])
  const [envelope, setEnvelope] = useState<EnvelopePoint[]>([])
  const [historyCounts, setHistoryCounts] = useState({ undo: 0, redo: 0 })
  const [originalJson, setOriginalJson] = useState('[]')
  const [originalEnvelopeJson, setOriginalEnvelopeJson] = useState('[]')
  const [loading, setLoading] = useState(false)
  const [selected, setSelected] = useState<number | null>(null)
  const [selectedEnvIdx, setSelectedEnvIdx] = useState<number | null>(null)
  const [editing, setEditing] = useState<{ uid: number; value: string } | null>(null)
  const [closeAfter, setCloseAfter] = useState<(() => void) | null>(null)
  const [closeError, setCloseError] = useState('')
  const [pxPerMs, setPxPerMs] = useState(DEFAULT_PPM)
  const [scrollLeft, setScrollLeft] = useState(0)
  const [viewport, setViewport] = useState({ width: 800, height: 220 })
  const [dockHeight, setDockHeight] = useState(() => Math.round(window.innerHeight * 0.38))
  const [source, setSource] = useState<PreviewSource>('edited')
  const [previewing, setPreviewing] = useState(false)
  const [saving, setSaving] = useState(false)
  const [progress, setProgress] = useState<Partial<Record<TimelineProgress['operation'], TimelineProgress>>>({})
  const [clock, setClock] = useState(Date.now)
  const started = useRef({ load: 0, preview: 0, export: 0, transcription: 0, audit: 0 })
  const [transcriptionProgress, setTranscriptionProgress] = useState<number | null>(null)
  const [transcriptionReload, setTranscriptionReload] = useState(0)
  const activeJob = useRef(jobId)
  activeJob.current = jobId
  const transcribing = transcriptionProgress !== null
  const [reviewed, setReviewed] = useState<number[]>([])
  const [leveling, setLeveling] = useState<AudioLeveling>('off')
  const metadata = useRef({ reviewedRisks: [] as number[], leveling: 'off' as AudioLeveling })
  const [savedMetadata, setSavedMetadata] = useState(metadata.current)
  const [menu, setMenu] = useState<{ x: number; y: number; time: number; uid?: number; risk?: number } | null>(null)
  const menuRef = useRef<HTMLDivElement>(null)
  const reviewedTimes = useMemo(() => new Set(reviewed), [reviewed])
  const setMetadata = useCallback((reviewedRisks: number[], mode: AudioLeveling) => {
    metadata.current = { reviewedRisks, leveling: mode }
    setReviewed(reviewedRisks)
    setLeveling(mode)
  }, [])
  useEffect(() => {
    props.onLevelingChange?.(leveling, savedMetadata.leveling)
  }, [leveling, savedMetadata.leveling, props.onLevelingChange])

  useLayoutEffect(() => {
    const node = menuRef.current
    if (!menu || !node) return
    node.style.left = `${Math.max(4, Math.min(menu.x, window.innerWidth - node.offsetWidth - 4))}px`
    node.style.top = `${Math.max(4, Math.min(menu.y, window.innerHeight - node.offsetHeight - 4))}px`
    node.querySelector<HTMLButtonElement>('button:enabled')?.focus({ preventScroll: true })
    const outside = (event: PointerEvent) => { if (!node.contains(event.target as Node)) setMenu(null) }
    const escape = (event: KeyboardEvent) => {
      if (event.key === 'Escape') {
        event.stopPropagation()
        setMenu(null)
      }
    }
    const close = () => setMenu(null)
    window.addEventListener('pointerdown', outside, true)
    window.addEventListener('keydown', escape, true)
    window.addEventListener('scroll', close, true)
    window.addEventListener('resize', close)
    return () => {
      window.removeEventListener('pointerdown', outside, true)
      window.removeEventListener('keydown', escape, true)
      window.removeEventListener('scroll', close, true)
      window.removeEventListener('resize', close)
    }
  }, [menu])
  useEffect(() => { setMenu(null) }, [pxPerMs, open, jobId, rebuilding])

  useEffect(() => {
    if (!isTauri()) return
    let disposed = false
    const subscriptions = [
      listen<TimelineProgress>('timeline-progress', ({ payload }) => {
        if (!disposed && payload.job_id === jobId) setProgress((current) => ({ ...current, [payload.operation]: payload }))
      }),
    ]
    subscriptions.forEach((subscription) => void subscription.catch(() => {}))
    return () => {
      disposed = true
      subscriptions.forEach((subscription) => void subscription.then((stop) => stop()).catch(() => {}))
    }
  }, [jobId])

  useEffect(() => {
    if (!loading && !previewing && !saving && !rebuilding && !transcribing && !auditing) return
    setClock(Date.now())
    const timer = setInterval(() => setClock(Date.now()), 250)
    return () => clearInterval(timer)
  }, [loading, previewing, saving, rebuilding, transcribing, auditing])

  ppmRef.current = pxPerMs
  const durationMs = data?.duration_ms ?? 0
  const envelopeJson = useMemo(() => JSON.stringify(envelope), [envelope])
  const dirty = useMemo(() => {
    const drag = dragRef.current
    const clipDirty = draggingClip && drag ? drag.wasDirty || items !== drag.origin : JSON.stringify(toSegments(items)) !== originalJson
    return clipDirty || draggingEnv || envelopeJson !== originalEnvelopeJson
      || leveling !== savedMetadata.leveling || JSON.stringify(reviewed) !== JSON.stringify(savedMetadata.reviewedRisks)
  }, [draggingClip, draggingEnv, items, originalJson, envelopeJson, originalEnvelopeJson, leveling, reviewed, savedMetadata])
  const changedAudio = useMemo(() => {
    if (!dirty || draggingClip) return []
    const previous = new Map(originalSegments.current.map((seg) => [audioSignature([seg]), seg]))
    const modified = toSegments(items).filter((seg) => !previous.delete(audioSignature([seg])))
    return [...modified, ...previous.values()]
  }, [dirty, draggingClip, items, originalJson])
  const subtitles = data?.subtitles
  const markers = data?.markers

  const setLive = useCallback((next: Item[]) => {
    itemsRef.current = next
    setItems(next)
  }, [])

  const setLiveEnvelope = useCallback((next: EnvelopePoint[]) => {
    envelopeRef.current = next
    setEnvelope(next)
  }, [])

  const syncHistory = useCallback((next: TimelineHistory) => {
    historyRef.current = next
    setHistoryCounts({ undo: next.past.length, redo: next.future.length })
  }, [])

  const recordHistory = useCallback((previousSegments: EdlSegment[], previousEnvelope: EnvelopePoint[] = envelopeRef.current) => {
    syncHistory(pushTimelineHistory(historyRef.current, { segments: previousSegments, envelope: previousEnvelope, ...metadata.current }))
  }, [syncHistory])

  useEffect(() => {
    let cancelled = false
    started.current.load = Date.now()
    setProgress((current) => ({ ...current, load: undefined }))
    setLoading(true)
    api.getTimelineData(jobId)
      .then((loaded) => {
        if (cancelled) return
        const normEnv = normalizeEnvelope(loaded.jp_volume_envelope ?? [], loaded.duration_ms)
        setData(loaded)
        setMetadata(loaded.reviewed_risks ?? [], loaded.audio_leveling ?? 'off')
        setSavedMetadata(metadata.current)
        originalSegments.current = loaded.segments
        originalEnvelopeRef.current = normEnv
        setOriginalJson(JSON.stringify(loaded.segments))
        setOriginalEnvelopeJson(JSON.stringify(normEnv))
        syncHistory(emptyTimelineHistory())
        sliderOriginRef.current = null
        captionOriginRef.current = null
        setLive(toItems(loaded.segments))
        setLiveEnvelope(normEnv)
        setSelected(null)
        setSelectedEnvIdx(null)
      })
      .catch((cause) => { if (!cancelled) onError(String(cause)) })
      .finally(() => { if (!cancelled) setLoading(false) })
    return () => { cancelled = true }
  }, [jobId, reloadToken, transcriptionReload, onError, setLive, setLiveEnvelope, setMetadata, syncHistory])

  const inspectedCuts = useRef(new Map<string, LiveCut[]>())
  useEffect(() => {
    inspectedCuts.current.clear()
    setLiveCuts([])
    onLiveCuts(null)
  }, [jobId, reloadToken, transcriptionReload, onLiveCuts])

  useEffect(() => {
    if (draggingClip || loading || !open || !isTauri()) return
    const original = new Set(cutPairs(originalSegments.current).map(audioSignature))
    const changed = cutPairs(toSegments(items)).filter((pair) => !original.has(audioSignature(pair)))
    if (!changed.length) {
      setAuditing(false)
      setLiveCuts([])
      onLiveCuts(null)
      return
    }
    let current = true
    const cache = inspectedCuts.current
    const fresh = changed.filter((pair) => !cache.has(audioSignature(pair)))
    const publish = () => {
      const cuts = changed.flatMap((pair) => cache.get(audioSignature(pair)) ?? [])
      setLiveCuts(cuts)
      onLiveCuts(cuts)
    }
    publish()
    if (!fresh.length) {
      setAuditing(false)
      return
    }
    const timer = setTimeout(async () => {
      started.current.audit = Date.now()
      setAuditing(true)
      try {
        const assessments = await invoke<LiveCut[][]>('audit_timeline_cuts', { jobId, cuts: fresh })
        if (!current) return
        fresh.forEach((pair, index) => cache.set(audioSignature(pair), assessments[index] ?? []))
        publish()
        while (cache.size > 512) cache.delete(cache.keys().next().value!)
      } catch (cause) {
        if (current) onError(String(cause))
      } finally {
        if (current) setAuditing(false)
      }
    }, AUDITION_DEBOUNCE_MS)
    return () => { current = false; clearTimeout(timer); setAuditing(false) }
  }, [draggingClip, items, jobId, loading, onError, onLiveCuts, open])

  useEffect(() => {
    const node = scrollRef.current
    if (!node) return
    const observer = new ResizeObserver(() => setViewport({ width: node.clientWidth, height: node.clientHeight }))
    observer.observe(node)
    setViewport({ width: node.clientWidth, height: node.clientHeight })
    return () => observer.disconnect()
  }, [open])

  const zoomFactor = useRef(1)
  const { queue: queueScroll, cancel: cancelScroll } = useFrameBatch(setScrollLeft)
  const { queue: queueZoom, cancel: cancelZoom } = useFrameBatch((clientX: number | null) => {
    const factor = zoomFactor.current
    zoomFactor.current = 1
    const node = scrollRef.current
    if (!node) return
    const next = clamp(ppmRef.current * factor, MIN_PPM, MAX_PPM)
    if (next === ppmRef.current) return
    const cursorX = clientX === null ? GUTTER + (node.clientWidth - GUTTER) / 2 : clientX - node.getBoundingClientRect().left
    anchorRef.current = { ms: (node.scrollLeft + cursorX - GUTTER) / ppmRef.current, cursorX }
    setPxPerMs(next)
  })

  useEffect(() => {
    const node = scrollRef.current
    if (!node) return
    const onWheel = (event: WheelEvent) => {
      if (!(event.ctrlKey || event.metaKey)) return
      const wheelDelta = event.deltaY || (event.shiftKey ? event.deltaX : 0)
      if (!wheelDelta) return
      event.preventDefault()
      if (event.shiftKey) {
        setLaneHeight((current) => clamp(current + (wheelDelta < 0 ? 8 : -8), MIN_LANE_H, MAX_LANE_H))
        return
      }
      zoomFactor.current *= wheelDelta < 0 ? 1.15 : 1 / 1.15
      queueZoom(event.clientX)
    }
    node.addEventListener('wheel', onWheel, { passive: false })
    return () => {
      node.removeEventListener('wheel', onWheel)
      cancelZoom()
      cancelScroll()
      zoomFactor.current = 1
    }
  }, [open, queueZoom, cancelZoom, cancelScroll])

  useLayoutEffect(() => {
    const anchor = anchorRef.current
    const node = scrollRef.current
    if (!anchor || !node) return
    anchorRef.current = null
    node.scrollLeft = Math.max(0, GUTTER + anchor.ms * pxPerMs - anchor.cursorX)
    cancelScroll()
    setScrollLeft(node.scrollLeft)
  }, [pxPerMs, cancelScroll])

  const zoomBy = (factor: number) => {
    zoomFactor.current *= factor
    queueZoom(null)
  }

  const visibleWidth = Math.max(1, viewport.width - GUTTER)
  const startMs = scrollLeft / pxPerMs
  const endMs = (scrollLeft + visibleWidth) / pxPerMs

  const indexedClips = useMemo(() => indexIntervals(items, (item) => item.seg.dst_start_ms, (item) => item.seg.dst_end_ms), [items])
  const indexedSubtitles = useMemo(() => indexIntervals(subtitles ?? [], (item) => item.start_ms, (item) => item.end_ms), [subtitles])
  const renderStart = Math.max(0, startMs - OVERSCAN_PX / pxPerMs)
  const renderEnd = endMs + OVERSCAN_PX / pxPerMs
  const visibleItems = useMemo(() => indexedClips(renderStart, renderEnd), [indexedClips, renderStart, renderEnd])
  const visibleSubtitles = useMemo(() => indexedSubtitles(renderStart, renderEnd), [indexedSubtitles, renderStart, renderEnd])

  useEffect(() => {
    if (!open || !data) return
    const [peaks, bucket] = waveformLevel(data.waveform, 'jp', pxPerMs)
    drawPeaks(jpCanvas.current, peaks, bucket, scrollLeft, visibleWidth, laneHeight, pxPerMs, 'rgba(120, 170, 255, 0.85)')
  }, [open, data, scrollLeft, visibleWidth, laneHeight, pxPerMs])

  useEffect(() => {
    if (!open || !data) return
    const [peaks, bucket] = waveformLevel(data.waveform, 'ru', pxPerMs)
    drawPeaks(ruCanvas.current, peaks, bucket, scrollLeft, visibleWidth, laneHeight, pxPerMs, 'rgba(117, 226, 190, 0.45)')
    const ruContext = ruCanvas.current?.getContext('2d')
    for (const { seg } of visibleItems) {
      if (seg.kind === 'Match' && trackOf(seg) === 0 && data.donor_audio[seg.donor_file]?.peaks.length) {
        const x = seg.dst_start_ms * pxPerMs - scrollLeft
        ruContext?.clearRect(x, 0, (seg.dst_end_ms - seg.dst_start_ms) * pxPerMs, laneHeight)
      }
    }
  }, [open, data, visibleItems, scrollLeft, visibleWidth, laneHeight, pxPerMs])

  useEffect(() => {
    const node = scrollRef.current
    if (!open || paused || mode === 'other' || !node) return
    const x = positionMs * pxPerMs
    if (x < node.scrollLeft || x > node.scrollLeft + visibleWidth * 0.92) {
      node.scrollLeft = Math.max(0, x - visibleWidth * 0.1)
    }
  }, [open, paused, mode, positionMs, pxPerMs, visibleWidth])

  const runPreview = useCallback(async (centerMs: number, chosen: PreviewSource, seek = false) => {
    if (!isOpen.current || envDragRef.current || savePending.current) return
    previewPending.current = { centerMs, source: chosen, seek, revision: ++previewRevision.current }
    if (previewBusy.current) return
    previewBusy.current = true
    setPreviewing(true)
    try {
      while (previewPending.current) {
        const job = previewPending.current
        previewPending.current = null
        started.current.preview = Date.now()
        setProgress((current) => ({ ...current, preview: undefined }))
        const total = data?.duration_ms ?? 0
        const segments: EdlSegment[] = job.source === 'edited'
          ? toSegments(itemsRef.current)
          : job.source === 'original'
            ? originalSegments.current
            : [{ kind: 'Gap', dst_start_ms: 0, dst_end_ms: Math.max(1, total), tempo_factor: 1, text: null, isolate_vocals: false, ducking_db: DEFAULT_DUCKING_DB }]
        const activeEnvelope: EnvelopePoint[] = job.source === 'edited'
          ? envelopeRef.current
          : job.source === 'original'
            ? originalEnvelopeRef.current
            : []
        try {
          const end = segments.reduce((max, segment) => Math.max(max, segment.dst_end_ms), 0) || total
          const start = clamp(job.centerMs - 4_000, 0, Math.max(0, end - 8_000))
          const nearby = segments.filter((seg) => seg.dst_start_ms < start + 8_000 &&
            seg.dst_end_ms + (seg.l_cut_tail_ms ?? 0) > start)
          const layered = segments.some((seg) => seg.track || seg.fade_in_ms || seg.fade_out_ms || seg.l_cut_tail_ms)
          const envKey = nearbyEnvelopeSignature(activeEnvelope, start, start + 8_000)
          const activeLeveling = job.source === 'edited' ? metadata.current.leveling
            : job.source === 'original' ? savedMetadata.leveling : 'off'
          const key = `${activeLeveling}|${end}|${start}|${Boolean(layered)}|${audioSignature(nearby)}|${envKey}`
          await onPreview(key, () => api.previewEdlEdit(jobId, job.centerMs, segments, activeEnvelope, activeLeveling),
            () => isOpen.current && job.revision === previewRevision.current, job.seek, activeLeveling)
        } catch (cause) {
          if (isOpen.current && job.revision === previewRevision.current) onError(String(cause))
        }
      }
    } finally {
      previewBusy.current = false
      setPreviewing(false)
    }
  }, [data?.duration_ms, jobId, onError, onPreview, savedMetadata.leveling])

  const scheduleAudition = useCallback((centerMs: number, chosen: PreviewSource = 'edited') => {
    lastCenter.current = centerMs
    manualAudition.current = false
    automaticWindow.current = null
    previewRevision.current += 1
    previewPending.current = null
    clearTimeout(auditionTimer.current)
    auditionTimer.current = setTimeout(() => {
      auditionTimer.current = undefined
      void runPreview(centerMs, chosen)
    }, AUDITION_DEBOUNCE_MS)
  }, [runPreview])

  useEffect(() => {
    if (open) return
    clearTimeout(auditionTimer.current)
    auditionTimer.current = undefined
    previewRevision.current += 1
    previewPending.current = null
  }, [open])
  useEffect(() => () => {
    isOpen.current = false
    clearTimeout(auditionTimer.current)
    previewPending.current = null
  }, [])

  useEffect(() => {
    // Keep edited regions audible when the playhead returns to them. Windows overlap so
    // the next render can start while the current buffer still covers the playhead.
    if (!open || paused || rebuilding || saving || draggingClip || draggingEnv || source !== 'edited'
        || mode !== 'final' || manualAudition.current || previewBusy.current || auditionTimer.current) return
    const center = Math.floor(positionMs / 4_000) * 4_000 + 3_000
    if (automaticWindow.current === center) return
    const envelopeChanged = envelopeJson !== originalEnvelopeJson
    const nearby = leveling !== savedMetadata.leveling || changedAudio.some((seg) =>
      seg.dst_start_ms <= positionMs + 1_000 && seg.dst_end_ms + (seg.l_cut_tail_ms ?? 0) > positionMs)
      || (envelopeChanged && nearbyEnvelopeSignature(envelopeRef.current, Math.max(0, center - 4_000), center + 4_000) !== nearbyEnvelopeSignature(originalEnvelopeRef.current, Math.max(0, center - 4_000), center + 4_000))
    if (!nearby) return
    automaticWindow.current = center
    void runPreview(center, 'edited')
  }, [changedAudio, draggingClip, draggingEnv, envelopeJson, originalEnvelopeJson, leveling, mode, open, paused, positionMs, rebuilding, runPreview, savedMetadata.leveling, saving, source])

  const selectedItem = items.find((item) => item.uid === selected) ?? null

  const commit = useCallback((next: Item[], centerMs: number, saveHistory = true) => {
    if (saveHistory && next !== itemsRef.current) {
      recordHistory(toSegments(itemsRef.current))
    }
    setLive(next)
    setSource('edited')
    scheduleAudition(centerMs)
  }, [recordHistory, scheduleAudition, setLive])

  const findSplittableIndex = useCallback((list: Item[], selUid: number | null, playhead: number) => {
    const ms = Math.round(playhead)
    const fits = (seg: EdlSegment) =>
      ms - seg.dst_start_ms >= MIN_CLIP_MS && seg.dst_end_ms - ms >= MIN_CLIP_MS
    if (selUid !== null) {
      const idx = list.findIndex((item) => item.uid === selUid)
      if (idx >= 0 && fits(list[idx].seg)) return idx
    }
    const mainIdx = list.findIndex((item) => trackOf(item.seg) === 0 && fits(item.seg))
    if (mainIdx >= 0) return mainIdx
    return list.findIndex((item) => fits(item.seg))
  }, [])

  const splitAtPlayhead = useCallback(() => {
    if (rebuilding || saving || transcribing || mode === 'other') return
    const currentItems = itemsRef.current
    const idx = findSplittableIndex(currentItems, selected, positionMs)
    if (idx < 0) return
    const previous = toSegments(currentItems)
    const split = splitClipAtTime(previous, idx, positionMs)
    if (!split) return
    recordHistory(previous)
    const nextItems = toItems(split)
    setLive(nextItems)
    setSelected(nextItems[idx + 1]?.uid ?? nextItems[idx]?.uid ?? null)
    setSource('edited')
    scheduleAudition(Math.round(positionMs))
  }, [findSplittableIndex, mode, positionMs, rebuilding, recordHistory, saving, scheduleAudition, selected, setLive, transcribing])

  const handleUndo = useCallback(() => {
    if (rebuilding || saving || transcribing) return
    const previous = itemsRef.current
    const current = { segments: toSegments(previous), envelope: envelopeRef.current, ...metadata.current }
    const res = undoTimelineHistory(historyRef.current, current)
    if (!res) return
    syncHistory(res.history)
    const nextItems = toItems(res.snapshot.segments)
    setLive(nextItems)
    setLiveEnvelope(res.snapshot.envelope)
    setMetadata(res.snapshot.reviewedRisks ?? [], res.snapshot.leveling ?? 'off')
    setSelected((prevUid) => {
      const prevSeg = previous.find((item) => item.uid === prevUid)?.seg
      const hit = prevSeg
        ? nextItems.find((item) => item.seg.dst_start_ms <= prevSeg.dst_start_ms && prevSeg.dst_start_ms < item.seg.dst_end_ms && trackOf(item.seg) === trackOf(prevSeg))
        : null
      return hit?.uid ?? null
    })
    setSelectedEnvIdx((idx) => (idx !== null && idx < res.snapshot.envelope.length ? idx : null))
    setEditing(null)
    if (audioSignature(current.segments) !== audioSignature(res.snapshot.segments)
      || current.leveling !== res.snapshot.leveling
      || JSON.stringify(current.envelope) !== JSON.stringify(res.snapshot.envelope)) {
      setSource('edited')
      scheduleAudition(mode === 'other' ? lastCenter.current : Math.round(positionMs))
    }
  }, [mode, positionMs, rebuilding, saving, scheduleAudition, setLive, setLiveEnvelope, setMetadata, syncHistory, transcribing])

  const handleRedo = useCallback(() => {
    if (rebuilding || saving || transcribing) return
    const previous = itemsRef.current
    const current = { segments: toSegments(previous), envelope: envelopeRef.current, ...metadata.current }
    const res = redoTimelineHistory(historyRef.current, current)
    if (!res) return
    syncHistory(res.history)
    const nextItems = toItems(res.snapshot.segments)
    setLive(nextItems)
    setLiveEnvelope(res.snapshot.envelope)
    setMetadata(res.snapshot.reviewedRisks ?? [], res.snapshot.leveling ?? 'off')
    setSelected((prevUid) => {
      const prevSeg = previous.find((item) => item.uid === prevUid)?.seg
      return prevSeg ? nextItems.find(({ seg }) =>
        seg.dst_start_ms <= prevSeg.dst_start_ms && prevSeg.dst_start_ms < seg.dst_end_ms
        && trackOf(seg) === trackOf(prevSeg))?.uid ?? null : null
    })
    setSelectedEnvIdx((idx) => (idx !== null && idx < res.snapshot.envelope.length ? idx : null))
    setEditing(null)
    if (audioSignature(current.segments) !== audioSignature(res.snapshot.segments)
      || current.leveling !== res.snapshot.leveling
      || JSON.stringify(current.envelope) !== JSON.stringify(res.snapshot.envelope)) {
      setSource('edited')
      scheduleAudition(mode === 'other' ? lastCenter.current : Math.round(positionMs))
    }
  }, [mode, positionMs, rebuilding, saving, scheduleAudition, setLive, setLiveEnvelope, setMetadata, syncHistory, transcribing])

  const centerOf = (seg: EdlSegment) => Math.round((seg.dst_start_ms + seg.dst_end_ms) / 2)

  const dragWithBounds = (base: Item[], uid: number, mode: DragMode, deltaMs: number, track?: RuTrack, stretch = false) => {
    const segment = base.find((item) => item.uid === uid)?.seg
    const bounds = segment?.kind === 'Match' ? data?.donor_audio[segment.donor_file] : undefined
    return dragClip(base, uid, mode, deltaMs, durationMs, bounds?.duration_ms, track, stretch)
  }

  const badgeForDrag = (seg: EdlSegment | undefined, dragMode: DragMode, stretch: boolean, initialLength: number) => {
    if (!seg || seg.kind !== 'Match' || (dragMode !== 'start' && dragMode !== 'end')) return null
    if (stretch) {
      const speed = speedOf(seg)
      return { text: `Темп ${speed.toFixed(2)}x`, warn: speed > WARN_SPEED }
    }
    return { text: dstDuration(seg) > initialLength ? 'Удлинение' : 'Обрезка', warn: false }
  }

  const beginDrag = (event: React.PointerEvent, uid: number, dragMode: DragMode) => {
    if (event.button !== 0 || rebuilding) return
    event.stopPropagation()
    const segment = itemsRef.current.find((item) => item.uid === uid)?.seg
    if (!segment) return
    event.currentTarget.closest('.tl-content')?.setPointerCapture(event.pointerId)
    const stretch = event.ctrlKey || event.metaKey
    const initialLength = dstDuration(segment)
    dragRef.current = {
      mode: dragMode, uid, startX: event.clientX, lastClientX: event.clientX, lastClientY: event.clientY,
      origin: itemsRef.current, base: itemsRef.current, moved: false, track: trackOf(segment), pointerId: event.pointerId,
      stretch, initialLength, wasDirty: dirty,
    }
    setSelected(uid)
    setSelectedEnvIdx(null)
    setDraggingClip(true)
    const badge = badgeForDrag(segment, dragMode, stretch, initialLength)
    setDragBadge(badge ? { ...badge, x: event.clientX, y: event.clientY } : null)
  }

  type DragPointer = Pick<PointerEvent, 'clientX' | 'clientY' | 'pointerId' | 'ctrlKey' | 'metaKey'>
  const applyDrag = (event: DragPointer) => {
    const drag = dragRef.current
    if (!drag || drag.pointerId !== event.pointerId) return
    drag.lastClientX = event.clientX
    drag.lastClientY = event.clientY
    const nextStretch = Boolean(event.ctrlKey || event.metaKey)
    if ((drag.mode === 'start' || drag.mode === 'end') && nextStretch !== drag.stretch) {
      drag.base = itemsRef.current
      drag.startX = event.clientX
      drag.lastDelta = undefined
      drag.stretch = nextStretch
    }
    const dx = event.clientX - drag.startX
    if (drag.mode === 'move') {
      const row = document.elementFromPoint(event.clientX, event.clientY)?.closest<HTMLElement>('[data-ru-track]')
      if (row) {
        const track = row.dataset.ruTrack === '1' ? 1 : 0
        if (track !== drag.track) drag.moved = true
        drag.track = track
      }
    }
    if (Math.abs(dx) > 2) drag.moved = true
    const delta = Math.round(dx / ppmRef.current)
    let currentItems = itemsRef.current
    if (drag.moved && (delta !== drag.lastDelta || drag.track !== drag.lastTrack || drag.stretch !== drag.lastStretch)) {
      drag.lastDelta = delta
      drag.lastTrack = drag.track
      drag.lastStretch = drag.stretch
      currentItems = dragWithBounds(drag.base, drag.uid, drag.mode, delta, drag.track, drag.stretch)
      setLive(currentItems)
    }
    const seg = currentItems.find((item) => item.uid === drag.uid)?.seg
    const badge = badgeForDrag(seg, drag.mode, drag.stretch, drag.initialLength)
    setDragBadge(badge ? { ...badge, x: event.clientX, y: event.clientY } : null)
  }

  const { queue: queueDrag, flush: flushDrag, cancel: cancelDrag } = useFrameBatch(applyDrag)
  useEffect(() => {
    cancelDrag()
    dragRef.current = null
    setDraggingClip(false)
    setDragBadge(null)
  }, [jobId, open, reloadToken, transcriptionReload, cancelDrag])

  useEffect(() => {
    if (!draggingClip) return
    const syncModifier = (event: KeyboardEvent) => {
      const drag = dragRef.current
      if (!drag || (drag.mode !== 'start' && drag.mode !== 'end')) return
      const nextStretch = event.ctrlKey || event.metaKey
      if (nextStretch === drag.stretch) return
      drag.base = itemsRef.current
      drag.startX = drag.lastClientX
      drag.lastDelta = undefined
      drag.stretch = nextStretch
      drag.lastStretch = nextStretch
      const seg = itemsRef.current.find((item) => item.uid === drag.uid)?.seg
      const badge = badgeForDrag(seg, drag.mode, nextStretch, drag.initialLength)
      setDragBadge(badge ? { ...badge, x: drag.lastClientX, y: drag.lastClientY } : null)
    }
    window.addEventListener('keydown', syncModifier)
    window.addEventListener('keyup', syncModifier)
    return () => {
      window.removeEventListener('keydown', syncModifier)
      window.removeEventListener('keyup', syncModifier)
    }
  }, [draggingClip])

  const moveDrag = ({ clientX, clientY, pointerId, ctrlKey, metaKey }: React.PointerEvent) => {
    const envDrag = envDragRef.current
    if (envDrag && envDrag.pointerId === pointerId) {
      const point = envelopePointAt(clientX - envDrag.offsetX, clientY - envDrag.offsetY)
      if (!point) return
      envDrag.moved = true
      const next = moveEnvelopePoint(envelopeRef.current, envDrag.index, point.time_ms, point.gain, durationMs)
      setLiveEnvelope(next)
      const pt = next[envDrag.index]
      if (pt) {
        setDragBadge({ text: `${formatClock(pt.time_ms, true)} · ${Math.round(pt.gain * 100)}%`, warn: pt.gain === 0, x: clientX, y: clientY })
      }
      return
    }
    if (dragRef.current?.pointerId === pointerId) queueDrag({ clientX, clientY, pointerId, ctrlKey, metaKey })
  }

  const endDrag = (event: React.PointerEvent) => {
    const envDrag = envDragRef.current
    if (envDrag && envDrag.pointerId === event.pointerId) {
      envDragRef.current = null
      setDraggingEnv(false)
      setDragBadge(null)
      if (envDrag.moved && JSON.stringify(envelopeRef.current) !== JSON.stringify(envDrag.origin)) {
        recordHistory(toSegments(itemsRef.current), envDrag.origin)
        setSource('edited')
        const pt = envelopeRef.current[envDrag.index]
        scheduleAudition(pt ? pt.time_ms : lastCenter.current)
      }
      return
    }
    const drag = dragRef.current
    if (drag?.pointerId !== event.pointerId) return
    if (event.type === 'pointercancel' || event.type === 'lostpointercapture') flushDrag()
    else {
      cancelDrag()
      applyDrag(event)
    }
    dragRef.current = null
    setDraggingClip(false)
    setDragBadge(null)
    if (!drag?.moved || itemsRef.current === drag.origin) return
    const seg = itemsRef.current.find((item) => item.uid === drag.uid)?.seg
    if (!seg) return
    recordHistory(toSegments(drag.origin))
    setSource('edited')
    scheduleAudition(drag.mode === 'start' || drag.mode === 'fade-in'
      ? seg.dst_start_ms
      : drag.mode === 'end' || drag.mode === 'fade-out' ? seg.dst_end_ms : centerOf(seg))
  }

  const change = (uid: number, update: (seg: EdlSegment) => EdlSegment) => {
    const next = patchItem(itemsRef.current, uid, update)
    const seg = next.find((item) => item.uid === uid)?.seg
    commit(next, seg ? centerOf(seg) : lastCenter.current)
  }

  const commitText = () => {
    if (!editing) return
    const text = editing.value.trim()
    const current = itemsRef.current.find((item) => item.uid === editing.uid)?.seg
    if (current && (current.text ?? '') !== text) {
      recordHistory(toSegments(itemsRef.current))
    }
    setLive(patchItem(itemsRef.current, editing.uid, (seg) => ({ ...seg, text: text || null })))
    setEditing(null)
  }

  const onMarker = useCallback((marker: TimelineMarker) => {
    const hit = itemsRef.current.find((item) => marker.timestamp_ms >= item.seg.dst_start_ms && marker.timestamp_ms <= item.seg.dst_end_ms)
    if (hit) setSelected(hit.uid)
    onMarkerSeek(marker)
  }, [onMarkerSeek])

  const pointerTime = (clientX: number) => {
    const node = scrollRef.current
    if (!node) return 0
    const x = clientX - node.getBoundingClientRect().left - node.clientLeft + node.scrollLeft - GUTTER
    return clamp(Math.round(x / ppmRef.current), 0, durationMs)
  }

  const openContextMenu = (event: React.MouseEvent, uid?: number, risk?: number) => {
    event.preventDefault()
    if (saving || rebuilding || transcribing || loading) return
    setMenu({ x: event.clientX, y: event.clientY, time: pointerTime(event.clientX), uid, risk })
  }

  const menuItems = itemsRef.current
  const menuIndex = menu ? menuItems.findIndex(({ uid, seg }) => menu.uid === undefined
    ? menu.time >= seg.dst_start_ms && menu.time < seg.dst_end_ms
    : uid === menu.uid) : -1
  const menuItem = menuItems[menuIndex]
  const menuSplit = menu && menuIndex >= 0 ? splitClipAtTime(toSegments(menuItems), menuIndex, menu.time) : null
  const menuRisk = menu?.risk ?? (menuItem && menu ? markers?.filter((marker) =>
    RISKY_CODES.has(marker.code) && marker.timestamp_ms >= menuItem.seg.dst_start_ms - 60 &&
    marker.timestamp_ms <= menuItem.seg.dst_end_ms + 60)
    .reduce<TimelineMarker | undefined>((best, marker) =>
      !best || Math.abs(marker.timestamp_ms - menu.time) < Math.abs(best.timestamp_ms - menu.time) ? marker : best, undefined)
    ?.timestamp_ms : undefined)

  const audition = (chosen: PreviewSource) => {
    clearTimeout(auditionTimer.current)
    auditionTimer.current = undefined
    manualAudition.current = true
    const center = selectedItem ? centerOf(selectedItem.seg) : mode === 'other' ? lastCenter.current : Math.round(positionMs)
    lastCenter.current = center
    void runPreview(center, chosen, true)
  }

  const transcribe = async (scope: 'range' | 'full') => {
    setEditing(null)
    started.current.transcription = Date.now()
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
    if (savePending.current || envDragRef.current || props.saveLocked) return false
    savePending.current = true
    commitText()
    clearTimeout(auditionTimer.current)
    auditionTimer.current = undefined
    previewPending.current = null
    previewRevision.current += 1
    const saveStarted = performance.now()
    started.current.export = Date.now()
    setProgress((current) => ({ ...current, export: undefined }))
    props.onStopAudition()
    setSaving(true)
    try {
      const segments = toSegments(itemsRef.current)
      const env = envelopeRef.current
      const saved = metadata.current
      const queued = await api.applyEdlAndRebuild(jobId, segments, approve, env, saved.reviewedRisks, saved.leveling)
      console.info('Таймлайн: правки сохранены', { jobId, elapsedMs: Math.round(performance.now() - saveStarted) })
      if (activeJob.current !== jobId) return false
      setSavedMetadata(saved)
      originalSegments.current = segments
      originalEnvelopeRef.current = env
      setOriginalJson(JSON.stringify(segments))
      setOriginalEnvelopeJson(JSON.stringify(env))
      onSaved(queued, saved.reviewedRisks)
      return true
    } catch (cause) {
      setCloseError(String(cause))
      onError(String(cause))
      return false
    } finally {
      savePending.current = false
      setSaving(false)
    }
  }

  const requestExit = (close: () => void) => {
    const draftTextChanged = editing && (itemsRef.current.find((item) => item.uid === editing.uid)?.seg.text ?? '') !== editing.value.trim()
    if (!dirty && !draftTextChanged && !savePending.current) {
      close()
      return
    }
    setCloseError('')
    setCloseAfter(() => close)
  }
  useLayoutEffect(() => {
    props.exitRequest.current = requestExit
    return () => { props.exitRequest.current = null }
  })
  useLayoutEffect(() => {
    const dialog = exitDialog.current
    if (closeAfter && !dialog?.open) dialog?.showModal()
    if (!closeAfter && dialog?.open) dialog.close()
  }, [closeAfter])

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

  const contentWidth = Math.max(viewport.width, GUTTER + Math.max(durationMs, 1) * pxPerMs + 120)
  const playheadVisible = mode !== 'other' && positionMs * pxPerMs >= scrollLeft
  const left = (ms: number) => GUTTER + ms * pxPerMs

  const sortedMarkers = useMemo(() => [...(markers ?? [])].sort((a, b) => a.timestamp_ms - b.timestamp_ms), [markers])
  const riskyMarkersList = useMemo(() => sortedMarkers.filter((marker) => RISKY_CODES.has(marker.code) && !reviewedTimes.has(marker.timestamp_ms)), [sortedMarkers, reviewedTimes])
  const markerFrom = (ms: number) => lowerBound(sortedMarkers.length, (index) => sortedMarkers[index].timestamp_ms < ms)
  const visibleMarkers = sortedMarkers.slice(markerFrom(renderStart - 500), markerFrom(renderEnd + 1))
    .filter((marker) => FLAG_CODES.has(marker.code))
  const splittableIndex = useMemo(
    () => (mode === 'other' ? -1 : findSplittableIndex(items, selected, positionMs)),
    [findSplittableIndex, items, mode, positionMs, selected],
  )

  useEffect(() => {
    if (!open) return
    const onKeyDown = (event: KeyboardEvent) => {
      if (envDragRef.current || event.defaultPrevented || event.isComposing || event.altKey || editing) return
      const target = event.target as HTMLElement | null
      if (target?.closest('input, textarea, select, [contenteditable]')) return

      const mod = event.ctrlKey || event.metaKey
      const key = event.key.toLowerCase()
      if (mod && key === 'z') {
        event.preventDefault()
        if (event.shiftKey) handleRedo()
        else handleUndo()
        return
      }
      if (mod && key === 'y' && !event.shiftKey) {
        event.preventDefault()
        handleRedo()
        return
      }
      if ((mod && key === 'b' && !event.shiftKey) || (!mod && !event.shiftKey && key === 'c')) {
        event.preventDefault()
        splitAtPlayhead()
        return
      }
      if (mod || event.shiftKey) return

      if (event.key === 'ArrowUp' || event.key === 'ArrowDown') {
        if (!riskyMarkersList.length) return
        event.preventDefault()
        const dir = event.key === 'ArrowDown' ? 1 : -1
        const currentIdx = selectedMarkerId ? riskyMarkersList.findIndex((m) => m.id === selectedMarkerId) : -1
        let nextMarker: TimelineMarker | undefined
        if (currentIdx >= 0) {
          nextMarker = riskyMarkersList[clamp(currentIdx + dir, 0, riskyMarkersList.length - 1)]
        } else if (dir > 0) {
          nextMarker = riskyMarkersList.find((m) => m.timestamp_ms > positionMs + 50) ?? riskyMarkersList[riskyMarkersList.length - 1]
        } else {
          for (let i = riskyMarkersList.length - 1; i >= 0; i -= 1) {
            if (riskyMarkersList[i].timestamp_ms < positionMs - 50) {
              nextMarker = riskyMarkersList[i]
              break
            }
          }
          nextMarker ??= riskyMarkersList[0]
        }
        if (nextMarker) onMarker(nextMarker)
        return
      }

      if ((event.key === 'Delete' || event.key === 'Backspace') && !rebuilding && !saving && !transcribing) {
        if (selectedEnvIdx !== null) {
          event.preventDefault()
          const previousEnv = envelopeRef.current
          const removed = previousEnv[selectedEnvIdx]
          if (removed) {
            recordHistory(toSegments(itemsRef.current), previousEnv)
            setLiveEnvelope(removeEnvelopePoint(previousEnv, selectedEnvIdx))
            setSelectedEnvIdx(null)
            setSource('edited')
            scheduleAudition(removed.time_ms)
          }
          return
        }
        if (selected !== null) {
          const hit = itemsRef.current.find((item) => item.uid === selected)
          if (hit?.seg.kind === 'Match') {
            event.preventDefault()
            commit(convertToGap(itemsRef.current, hit.uid), centerOf(hit.seg))
          }
        }
      }
    }
    window.addEventListener('keydown', onKeyDown)
    return () => window.removeEventListener('keydown', onKeyDown)
  }, [open, editing, handleUndo, handleRedo, splitAtPlayhead, riskyMarkersList, selectedMarkerId, positionMs, onMarker, selected, selectedEnvIdx, rebuilding, saving, transcribing, commit, recordHistory, setLiveEnvelope, scheduleAudition])

  const risk = (seg: EdlSegment) => {
    let amber = false
    for (let i = markerFrom(seg.dst_start_ms - 60); i < sortedMarkers.length; i += 1) {
      const marker = sortedMarkers[i]
      if (marker.timestamp_ms > seg.dst_end_ms + 60) break
      if (RISKY_CODES.has(marker.code) && !reviewedTimes.has(marker.timestamp_ms)) return 'risky'
      if (marker.code === 'SUBTITLE_COLLISION') amber = true
    }
    return amber ? 'minor' : 'clean'
  }

  const caption = (seg: EdlSegment) => {
    const text = seg.text?.trim()
    if (text) return text
    return overlappingSubtitle(indexedSubtitles(seg.dst_start_ms, seg.dst_end_ms), seg.dst_start_ms, seg.dst_end_ms)?.text
      ?? (seg.kind === 'Match' ? donorLabel(seg.donor_file) : 'Пропуск · Оригинал JP')
  }

  const selectedSeg = selectedItem?.seg
  const selectedSpeed = selectedSeg ? speedOf(selectedSeg) : 1
  const envIsMuted = envelope.length > 0 && envelope.every((point) => point.gain === 0)
  const envY = (gain: number) => ENV_PAD_Y + (1 - clamp(gain, 0, 1)) * (ENV_H - ENV_PAD_Y * 2)
  const envX = (timeMs: number) => timeMs * pxPerMs - scrollLeft
  const plotEnd = Math.min(endMs, durationMs)
  const envLowerBound = (ms: number) => lowerBound(envelope.length, (index) => envelope[index].time_ms < ms)
  const firstVisible = envLowerBound(startMs)
  const afterVisible = envLowerBound(Math.floor(plotEnd) + 1)
  const envPolylineAttr = plotEnd < startMs ? '' : [
    [0, envY(evaluateEnvelopeGain(envelope, startMs))],
    ...envelope.slice(firstVisible, afterVisible).map((point) => [envX(point.time_ms), envY(point.gain)]),
    [envX(plotEnd), envY(evaluateEnvelopeGain(envelope, plotEnd))],
  ].map((point) => point.join(',')).join(' ')
  const envAreaAttr = envPolylineAttr ? `0,${envY(0)} ${envPolylineAttr} ${envX(plotEnd)},${envY(0)}` : ''
  const firstNode = envLowerBound(startMs - 8 / pxPerMs)
  const envVisiblePoints = envelope.slice(firstNode, envLowerBound(endMs + 8 / pxPerMs))

  const envelopePointAt = (clientX: number, clientY: number) => {
    const node = scrollRef.current
    const rect = envelopeSvg.current?.getBoundingClientRect()
    if (!node || !rect?.height) return null
    const time_ms = (clientX - node.getBoundingClientRect().left + node.scrollLeft - GUTTER) / ppmRef.current
    const y = (clientY - rect.top) * ENV_H / rect.height
    return { time_ms, gain: clamp(1 - (y - ENV_PAD_Y) / (ENV_H - ENV_PAD_Y * 2), 0, 1) }
  }

  const addEnvelopePointFromEvent = (event: React.MouseEvent<SVGElement>) => {
    if (rebuilding || saving || loading || transcribing || mode === 'other' || event.altKey || !durationMs) return
    const point = envelopePointAt(event.clientX, event.clientY)
    if (!point || point.time_ms > durationMs) return
    const { time_ms: timeMs, gain } = point
    const previousEnv = envelopeRef.current
    const { envelope: next, index } = insertEnvelopePoint(previousEnv, timeMs, gain, durationMs || undefined)
    recordHistory(toSegments(itemsRef.current), previousEnv)
    setLiveEnvelope(next)
    setSelected(null)
    setSelectedEnvIdx(index)
    setSource('edited')
    scheduleAudition(timeMs)
  }

  return (
    <section className="tl-dock" style={{ height: dockHeight, display: open ? undefined : 'none' }} aria-label="Таймлайн">
      <dialog ref={exitDialog} className="dialog" aria-labelledby="timeline-exit-title"
        style={{ inset: 'auto 0 78px', maxHeight: 'min(220px, 40vh)' }}
        onKeyDown={(event) => event.stopPropagation()}
        onCancel={(event) => { event.preventDefault(); if (!saving) setCloseAfter(null) }}>
        <div className="dialog-heading"><h2 id="timeline-exit-title">Сохранить изменения таймлайна?</h2></div>
        {saving ? (
          <TimelineProgressBar label={progress.export?.label ?? 'Подготовка экспорта'}
            percent={progress.export?.percent ?? 0}
            elapsed={started.current.export ? clock - started.current.export : 0} />
        ) : <p>Сохраните ваши правки перед закрытием редактора таймлайна.</p>}
        {closeError && <p className="dialog-error" role="alert">{closeError}</p>}
        <div className="dialog-footer">
          <button type="button" className="secondary-button" autoFocus disabled={saving} onClick={() => setCloseAfter(null)}>Отмена</button>
          <button type="button" className="secondary-button" disabled={saving} onClick={() => {
            setLive(toItems(originalSegments.current))
            setLiveEnvelope(originalEnvelopeRef.current)
            syncHistory(emptyTimelineHistory())
            setEditing(null)
            setSelectedEnvIdx(null)
            setCloseAfter(null)
            closeAfter?.()
          }}>Не сохранять</button>
          <button type="button" className="primary-button" disabled={saving || rebuilding || transcribing} onClick={async () => {
            if (await save(false)) {
              setCloseAfter(null)
              closeAfter?.()
            }
          }}>Сохранить и продолжить</button>
        </div>
      </dialog>
      <div className="tl-resize" onPointerDown={startResize} title="Потяните для изменения высоты" />
      <header className="tl-header">
        <strong>Таймлайн</strong>
        <span className="tl-dirty" style={{ visibility: dirty ? undefined : 'hidden' }}>Несохранённые правки</span>
        <span className="tl-header-hint">Край: обрезка · Ctrl+край: темп · C/Ctrl+B: разрез · Ctrl+Z/Y: отмена/повтор</span>
        <div className="tl-header-actions">
          <select className="tl-btn tl-leveling" aria-label={audioLevelingTitle} title={audioLevelingHelp}
            value={leveling} disabled={saving || rebuilding || transcribing || loading}
            onChange={(event) => {
              const next = event.currentTarget.value as AudioLeveling
              recordHistory(toSegments(itemsRef.current))
              setMetadata(reviewed, next)
              setSource('edited')
              const center = mode === 'other' ? lastCenter.current : Math.round(positionMs)
              lastCenter.current = center
              manualAudition.current = false
              automaticWindow.current = null
              clearTimeout(auditionTimer.current)
              auditionTimer.current = undefined
              void runPreview(center, 'edited', false)
            }}>
            {Object.entries(audioLevelingOptions).map(([value, label]) => <option value={value} key={value}>{audioLevelingTitle} · {label}</option>)}
          </select>
          <button type="button" className="tl-btn" disabled={!historyCounts.undo || rebuilding || saving || transcribing} title="Отменить (Ctrl+Z)" aria-label="Отменить" onClick={(event) => { event.currentTarget.blur(); handleUndo() }}><Undo2 size={14} /></button>
          <button type="button" className="tl-btn" disabled={!historyCounts.redo || rebuilding || saving || transcribing} title="Повторить (Ctrl+Y / Ctrl+Shift+Z)" aria-label="Повторить" onClick={(event) => { event.currentTarget.blur(); handleRedo() }}><Redo2 size={14} /></button>
          <button type="button" className="tl-btn" disabled={splittableIndex < 0 || rebuilding || saving || transcribing} title="Разрезать выбранный клип по курсору (C или Ctrl+B)" onClick={(event) => { event.currentTarget.blur(); splitAtPlayhead() }}><Scissors size={14} /> Разрезать</button>
          <button type="button" className="tl-btn" title="Отдалить (Ctrl + колесо)" onClick={() => zoomBy(1 / 1.3)}><ZoomOut size={14} /></button>
          <button type="button" className="tl-btn" title="Приблизить (Ctrl + колесо)" onClick={() => zoomBy(1.3)}><ZoomIn size={14} /></button>
          <select
            className="tl-select"
            aria-label="Транскрибация фраз"
            title={dirty ? 'Сохраните правки таймлайна перед транскрибацией' : undefined}
            value=""
            disabled={dirty || !!editing || loading || !durationMs || rebuilding || saving || transcribing}
            onChange={(event) => {
              const scope = event.currentTarget.value
              event.currentTarget.blur()
              if (scope === 'range' || scope === 'full') void transcribe(scope)
            }}
          >
            <option value="" disabled>Транскрибация фраз</option>
            <option value="range">Вокруг курсора</option>
            <option value="full">Вся серия</option>
          </select>
          <select className="tl-select" aria-label="Источник предпрослушки" value={source} onChange={(event) => { const next = event.currentTarget.value as PreviewSource; setSource(next); audition(next) }}>
            <option value="edited">Изменённая RU</option>
            <option value="original">Исходная RU</option>
            <option value="jp">Оригинал JP</option>
          </select>
          <button type="button" className="tl-btn" disabled={!data || rebuilding || mode === 'other'} onClick={(event) => { event.currentTarget.blur(); audition(source) }} title="Прослушать 8 секунд изменённого аудио с видео">
            <Headphones size={14} /> Предпрослушка
          </button>
          <div className="tl-audition-actions" style={{ visibility: props.auditionActive ? undefined : 'hidden' }}>
            <button type="button" className="tl-btn" aria-pressed={props.loopAudition} onClick={props.onToggleLoop}>Повтор</button>
            <button type="button" className="tl-btn" onClick={() => {
              manualAudition.current = true
              previewRevision.current += 1
              previewPending.current = null
              clearTimeout(auditionTimer.current)
              auditionTimer.current = undefined
              props.onStopAudition()
            }}>Стоп</button>
          </div>
          <button type="button" className="tl-btn" style={{ visibility: mode === 'preview' ? undefined : 'hidden' }} onClick={onBackToFinal}>К итоговому MKV</button>
          <button type="button" className="tl-btn primary" disabled={!dirty || draggingEnv || saving || rebuilding || props.saveLocked || transcribing} onClick={(event) => { event.currentTarget.blur(); void save(false) }}>
            <Save size={14} /> Сохранить и продолжить
          </button>
          <button type="button" className="tl-btn primary" disabled={!dirty || draggingEnv || saving || rebuilding || props.saveLocked || transcribing} onClick={(event) => { event.currentTarget.blur(); void save(true) }}>
            <CheckCheck size={14} /> Сохранить и одобрить
          </button>
          <button type="button" className="tl-btn" aria-label="Закрыть таймлайн" onClick={onClose}><X size={14} /></button>
        </div>
      </header>
      <div className="tl-progress-row">
        {(saving || rebuilding) ? <TimelineProgressBar label={progress.export?.label ?? (saving ? 'Сохранение правок' : 'Подготовка новой аудиодорожки в фоне')} percent={progress.export?.percent ?? 0} elapsed={started.current.export ? clock - started.current.export : 0} />
          : loading ? <TimelineProgressBar label={progress.load?.label ?? 'Чтение таймлайна'} percent={progress.load?.percent ?? 0} elapsed={clock - started.current.load} />
          : transcribing ? <TimelineProgressBar label="Распознавание речи" percent={transcriptionProgress ?? 0} elapsed={clock - started.current.transcription} />
          : previewing ? <TimelineProgressBar label={progress.preview?.label ?? 'Подготовка прослушивания'} percent={progress.preview?.percent ?? 0} elapsed={clock - started.current.preview} />
          : auditing ? <TimelineProgressBar label="Проверка склеек" percent={0} elapsed={clock - started.current.audit} /> : null}
      </div>

      <div className="tl-scroll" ref={scrollRef} onScroll={(event) => queueScroll(event.currentTarget.scrollLeft)}>
        <div className="tl-content" style={{ width: contentWidth }} onPointerMove={moveDrag} onPointerUp={endDrag}
          onPointerCancel={endDrag} onLostPointerCapture={endDrag} onPointerDown={(event) => {
            const target = event.target as Element
            if (event.button === 0 && !target.closest('.tl-ruler')
              && (target === event.currentTarget || target.matches('.tl-row, canvas.tl-canvas'))) {
              onSeek(pointerTime(event.clientX))
            }
          }}>
          <div className="tl-row tl-ruler" style={{ height: RULER_H }}
            onClick={(event) => event.stopPropagation()}
            onPointerDown={(event) => {
              if (event.button !== 0 || (event.target as Element).closest('.tl-label')) return
              event.currentTarget.setPointerCapture(event.pointerId)
              onSeek(pointerTime(event.clientX))
            }}
            onPointerMove={(event) => {
              if (event.currentTarget.hasPointerCapture(event.pointerId)) onSeek(pointerTime(event.clientX))
            }}>
            <div className="tl-label">Время</div>
            {ticks.map((tick) => (
              <span key={tick} className="tl-tick" style={{ left: left(tick) }}>{formatClock(tick, tickStep < 1_000)}</span>
            ))}
          </div>

          <div className="tl-row" style={{ height: laneHeight }}>
            <div className="tl-label">JP + ASS</div>
            <canvas ref={jpCanvas} className="tl-canvas" style={{ width: visibleWidth, height: laneHeight }} />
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

          {([0, 1] as const).map((track) => <div key={track} className="tl-row" data-ru-track={track} style={{ height: laneHeight }} inert={transcribing || loading}>
            <div className="tl-label">{track === 0 ? 'RU Основн.' : 'RU Нахлёст'}</div>
            {track === 0 && <canvas ref={ruCanvas} className="tl-canvas" style={{ width: visibleWidth, height: laneHeight }} />}
            {visibleItems.filter(({ seg }) => trackOf(seg) === track).map((item) => {
              const seg = item.seg
              const speed = speedOf(seg)
              const state = seg.kind === 'Gap' ? 'gap' : risk(seg)
              const active = item.uid === selected
              const isEditing = editing?.uid === item.uid
              const donor = seg.kind === 'Match' ? data?.donor_audio[seg.donor_file] : undefined
              return (
                <Fragment key={item.uid}>
                  <div
                    className={`tl-clip ${state} ${active ? 'selected' : ''}`}
                    style={{ left: left(seg.dst_start_ms), width: Math.max(6, dstDurationPx(seg, pxPerMs)) }}
                    title={`${formatClock(seg.dst_start_ms, true)} \u2013 ${formatClock(seg.dst_end_ms, true)}
${caption(seg)}`}
                    onPointerDown={(event) => (seg.kind === 'Match' ? beginDrag(event, item.uid, 'move') : (event.stopPropagation(), setSelected(item.uid), setSelectedEnvIdx(null)))}
                    onContextMenu={(event) => openContextMenu(event, item.uid)}
                    onDoubleClick={() => { setSelected(item.uid); setEditing({ uid: item.uid, value: seg.text ?? '' }) }}
                  >
                    {seg.kind === 'Match' && !!donor?.peaks.length && (
                      <ClipWaveform seg={seg} donor={donor} startMs={startMs} endMs={endMs} pxPerMs={pxPerMs} laneHeight={laneHeight} />
                    )}
                    {seg.kind === 'Match' && (['in', 'out'] as const).map((side) => {
                      const fade = side === 'in' ? seg.fade_in_ms ?? 0 : seg.fade_out_ms ?? 0
                      return <div key={side} className={`tl-fade ${side}`} style={{ width: `${100 * Math.min(1, fade / dstDuration(seg))}%` }}>
                        <button type="button" className="tl-fade-handle" aria-label={side === 'in' ? 'Плавное появление' : 'Плавное затухание'}
                          onPointerDown={(event) => beginDrag(event, item.uid, side === 'in' ? 'fade-in' : 'fade-out')} />
                      </div>
                    })}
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
                  {seg.kind === 'Match' && (seg.l_cut_tail_ms ?? 0) > 0 && (
                    <div
                      className="tl-lcut-tail"
                      style={{ left: left(seg.dst_end_ms), width: Math.max(4, (seg.l_cut_tail_ms ?? 0) * pxPerMs) }}
                      title={`Изолированный хвост вокала L-Cut (+${seg.l_cut_tail_ms} мс)`}
                    >
                      <span>+{seg.l_cut_tail_ms} мс</span>
                    </div>
                  )}
                </Fragment>
              )
            })}
          </div>)}
          {crossfades(visibleItems).filter(({ start, end }) => start < endMs && end > startMs).map(({ outgoing, incoming, start, end }) => (
            <div className="tl-crossfade" key={`${outgoing.uid}-${incoming.uid}`}
              style={{
                top: RULER_H + laneHeight * 2 - 11,
                left: left(Math.max(start, startMs)),
                width: (Math.min(end, endMs) - Math.max(start, startMs)) * pxPerMs,
              }}>
              <button type="button" className="tl-btn" disabled={transcribing || loading || rebuilding}
                onClick={() => commit(autoCrossfade(itemsRef.current, outgoing, incoming, end - start), Math.round((start + end) / 2))}>
                Авто-кроссфейд
              </button>
            </div>
          ))}

          <div className="tl-row tl-env-row" style={{ height: ENV_H }} aria-label="Огибающая громкости JP">
            <div className="tl-label tl-env-label">
              <span>JP Громк.</span>
              <div className="tl-env-actions">
                <button
                  type="button"
                  className={`tl-env-btn ${envIsMuted ? 'active' : ''}`}
                  disabled={rebuilding || saving || loading || transcribing}
                  title={envIsMuted ? 'Включить громкость JP (100%)' : 'Заглушить дорожку JP (0%)'}
                  onClick={() => {
                    const prev = envelopeRef.current
                    recordHistory(toSegments(itemsRef.current), prev)
                    const next = envIsMuted ? [] : [{ time_ms: 0, gain: 0 }]
                    setLiveEnvelope(next)
                    setSelectedEnvIdx(null)
                    setSource('edited')
                    scheduleAudition(mode === 'other' ? lastCenter.current : Math.round(positionMs))
                  }}
                >
                  {envIsMuted ? 'Вкл.' : 'Тихо'}
                </button>
                <button
                  type="button"
                  className="tl-env-btn"
                  disabled={!envelope.length || rebuilding || saving || loading || transcribing}
                  title="Сбросить кривую громкости JP на 100%"
                  onClick={() => {
                    const prev = envelopeRef.current
                    recordHistory(toSegments(itemsRef.current), prev)
                    setLiveEnvelope([])
                    setSelectedEnvIdx(null)
                    setSource('edited')
                    scheduleAudition(mode === 'other' ? lastCenter.current : Math.round(positionMs))
                  }}
                >
                  Сброс
                </button>
              </div>
            </div>
            {visibleItems.filter(({ seg }) => seg.kind === 'Gap').map((item) => (
              <div
                key={`env-gap-${item.uid}`}
                className="tl-env-gap"
                style={{ left: left(item.seg.dst_start_ms), width: Math.max(2, dstDurationPx(item.seg, pxPerMs)) }}
                title="Участок с оригинальной японской дорожкой"
              >
                {dstDurationPx(item.seg, pxPerMs) >= 54 && <span className="tl-env-gap-tag">JP Оригинал</span>}
              </div>
            ))}
            <svg
              ref={envelopeSvg}
              className="tl-canvas tl-env-svg"
              width={visibleWidth}
              height={ENV_H}
              viewBox={`0 0 ${visibleWidth} ${ENV_H}`}
              onClick={addEnvelopePointFromEvent}
              aria-label="Кривая громкости JP"
            >
              {[1, 0.5, 0].map((level) => (
                <g key={level}>
                  <line
                    x1={0}
                    y1={envY(level)}
                    x2={visibleWidth}
                    y2={envY(level)}
                    stroke="rgba(160, 185, 215, 0.16)"
                    strokeDasharray={level === 0.5 ? '3 3' : undefined}
                  />
                  <text x={4} y={envY(level) + (level === 0 ? -2 : 9)} fill="rgba(160, 185, 215, 0.45)" fontSize={8}>
                    {Math.round(level * 100)}%
                  </text>
                </g>
              ))}
              <polygon points={envAreaAttr} fill="rgba(103, 183, 255, 0.14)" pointerEvents="none" />
              <polyline
                points={envPolylineAttr}
                fill="none"
                stroke="#67b7ff"
                strokeWidth={2}
                strokeDasharray={!envelope.length ? '4 3' : undefined}
                pointerEvents="none"
              />
              <polyline
                className="tl-env-hit-curve"
                points={envPolylineAttr}
                fill="none"
                stroke="transparent"
                strokeWidth={14}
              />
              {envVisiblePoints.map((point, offset) => {
                const index = firstNode + offset
                const cx = envX(point.time_ms)
                const cy = envY(point.gain)
                const isSel = selectedEnvIdx === index
                return (
                  <g key={index}>
                    <circle
                      className="tl-env-node"
                      cx={cx}
                      cy={cy}
                      r={isSel ? 6 : 4.5}
                      fill={point.gain <= 0.001 ? '#f06875' : isSel ? '#ffffff' : '#67b7ff'}
                      stroke="#0e141c"
                      strokeWidth={1.5}
                      onClick={(event) => event.stopPropagation()}
                      onContextMenu={(event) => {
                        event.preventDefault()
                        event.stopPropagation()
                        if (rebuilding || saving || loading || transcribing) return
                        const prev = envelopeRef.current
                        recordHistory(toSegments(itemsRef.current), prev)
                        setLiveEnvelope(removeEnvelopePoint(prev, index))
                        setSelectedEnvIdx(null)
                        setSource('edited')
                        scheduleAudition(point.time_ms)
                      }}
                      onPointerDown={(event) => {
                        if (rebuilding || saving || loading || transcribing) return
                        event.stopPropagation()
                        if (event.altKey && event.button === 0) {
                          const prev = envelopeRef.current
                          recordHistory(toSegments(itemsRef.current), prev)
                          setLiveEnvelope(removeEnvelopePoint(prev, index))
                          setSelectedEnvIdx(null)
                          setSource('edited')
                          scheduleAudition(point.time_ms)
                          return
                        }
                        if (event.button !== 0) return
                        const svgRect = event.currentTarget.ownerSVGElement?.getBoundingClientRect()
                        if (!svgRect) return
                        clearTimeout(auditionTimer.current)
                        auditionTimer.current = undefined
                        previewPending.current = null
                        previewRevision.current += 1
                        event.currentTarget.closest('.tl-content')?.setPointerCapture(event.pointerId)
                        envDragRef.current = {
                          index,
                          pointerId: event.pointerId,
                          origin: envelopeRef.current,
                          moved: false,
                          offsetX: event.clientX - svgRect.left - cx,
                          offsetY: event.clientY - svgRect.top - cy * svgRect.height / ENV_H,
                        }
                        setSelected(null)
                        setSelectedEnvIdx(index)
                        setDraggingEnv(true)
                        setDragBadge({
                          text: `${formatClock(point.time_ms, true)} · ${Math.round(point.gain * 100)}%`,
                          warn: point.gain === 0,
                          x: event.clientX,
                          y: event.clientY,
                        })
                      }}
                    >
                      <title>{`${formatClock(point.time_ms, true)} · ${Math.round(point.gain * 100)}% (ПКМ, Alt+клик или Delete — удалить)`}</title>
                    </circle>
                  </g>
                )
              })}
            </svg>
          </div>

          <div className="tl-row" style={{ height: QA_H }}>
            <div className="tl-label">QA</div>
            {visibleMarkers.filter((marker) => !liveCuts.some((cut) => cut.original_ms === marker.timestamp_ms)).map((marker) => (
              <button
                key={marker.id}
                type="button"
                className={`tl-flag ${RISKY_CODES.has(marker.code) ? reviewedTimes.has(marker.timestamp_ms) ? 'reviewed' : 'risky' : marker.code === 'Gap' ? 'gap' : 'minor'} ${marker.id === selectedMarkerId ? 'selected' : ''}`}
                style={{ left: left(marker.timestamp_ms) }}
                title={`${RISKY_CODES.has(marker.code) && reviewedTimes.has(marker.timestamp_ms) ? 'Риск проверен' : marker.code} \u00b7 ${formatClock(marker.timestamp_ms, true)}\n${marker.message}`}
                onContextMenu={(event) => openContextMenu(event, undefined, RISKY_CODES.has(marker.code) ? marker.timestamp_ms : undefined)}
                onClick={() => onMarker(marker)}
              >{marker.code === 'Gap' ? 'G' : marker.code === 'SUBTITLE_COLLISION' ? 'S' : reviewedTimes.has(marker.timestamp_ms) ? '✓' : 'R'}</button>
            ))}
            {liveCuts.filter((cut) => cut.original_ms >= renderStart && cut.original_ms <= renderEnd).map((cut, index) => (
              <button
                key={`${cut.original_ms}-${index}`}
                type="button"
                className={`tl-flag ${reviewedTimes.has(cut.original_ms) ? 'reviewed' : cut.issue ? 'risky' : 'gap'}`}
                style={{ left: left(cut.original_ms) }}
                title={cut.issue?.reason.replaceAll('_', ' ') ?? 'Изменённая склейка прошла проверку границы'}
                onContextMenu={(event) => openContextMenu(event, undefined, cut.issue ? cut.original_ms : undefined)}
                onClick={() => onSeek(cut.original_ms)}
              >{reviewedTimes.has(cut.original_ms) ? '✓' : cut.issue ? 'R' : 'G'}</button>
            ))}
          </div>

          {playheadVisible && <div className="tl-playhead" style={{ left: left(positionMs) }} />}
        </div>
      </div>

      {menu && createPortal(
        <div className="tl-context-menu" ref={menuRef} aria-label="Действия с фрагментом" onContextMenu={(event) => event.preventDefault()}>
          <button type="button" disabled={!menuSplit} onClick={() => {
            if (menuSplit) commit(toItems(menuSplit), menu.time)
            setMenu(null)
          }}>Разрезать здесь <kbd>C</kbd></button>
          <button type="button" disabled={menuItem?.seg.kind !== 'Match'} onClick={() => {
            if (menuItem) commit(convertToGap(itemsRef.current, menuItem.uid), menu.time)
            setMenu(null)
          }}>Удалить фрагмент <kbd>Delete</kbd></button>
          <button type="button" disabled={menuRisk === undefined} onClick={() => {
            if (menuRisk !== undefined) {
              recordHistory(toSegments(itemsRef.current))
              const risks = reviewedTimes.has(menuRisk)
                ? reviewed.filter((time) => time !== menuRisk)
                : [...reviewed, menuRisk].sort((a, b) => a - b)
              setMetadata(risks, leveling)
            }
            setMenu(null)
          }}>{menuRisk !== undefined && reviewedTimes.has(menuRisk) ? 'Вернуть пометку риска' : 'Пометить как проверенный риск'}</button>
        </div>, document.body)}
      <div className="tl-inspector" inert={transcribing || loading}>
        {selectedItem && selectedSeg ? (
          <>
            <span className="tl-inspector-title">Клип {items.indexOf(selectedItem) + 1} · {selectedSeg.kind === 'Match' ? 'Совпадение' : 'Пропуск'}</span>
            <input
              className="tl-text"
              aria-label="Подпись клипа"
              placeholder="Подпись"
              value={selectedSeg.text ?? ''}
              onFocus={() => { captionOriginRef.current = { uid: selectedItem.uid, segments: toSegments(itemsRef.current) } }}
              onChange={(event) => { const value = event.currentTarget.value; setLive(patchItem(itemsRef.current, selectedItem.uid, (seg) => ({ ...seg, text: value || null }))) }}
              onBlur={() => {
                const origin = captionOriginRef.current
                captionOriginRef.current = null
                if (origin && origin.uid === selectedItem.uid && JSON.stringify(origin.segments) !== JSON.stringify(toSegments(itemsRef.current))) {
                  recordHistory(origin.segments)
                }
              }}
              onKeyDown={(event) => {
                event.stopPropagation()
                if (event.key === 'Enter') event.currentTarget.blur()
              }}
            />
            {selectedSeg.kind === 'Match' ? (
              <>
                <b className={`tl-speed inline ${selectedSpeed > WARN_SPEED ? 'warn' : ''}`}>{selectedSpeed.toFixed(2)}x</b>
                {(selectedSeg.l_cut_tail_ms ?? 0) > 0 && (
                  <button
                    type="button"
                    className="tl-btn"
                    title="Убрать удлинение хвоста вокала L-Cut"
                    onClick={() => change(selectedItem.uid, (seg) => ({ ...seg, l_cut_tail_ms: 0 }))}
                  >
                    L-Cut +{selectedSeg.l_cut_tail_ms} мс ×
                  </button>
                )}
                <label className="tl-group">Дорожка
                  <select className="tl-select" value={trackOf(selectedSeg)} onChange={(event) =>
                    commit(dragWithBounds(itemsRef.current, selectedItem.uid, 'move', 0, event.currentTarget.value === '1' ? 1 : 0), centerOf(selectedSeg))}>
                    <option value="0">RU Основная</option>
                    <option value="1">RU Нахлёст</option>
                  </select>
                </label>
                {(['fade_in_ms', 'fade_out_ms'] as const).map((key) => <label key={key} className="tl-group">
                  {key === 'fade_in_ms' ? 'Появление (мс)' : 'Затухание (мс)'}
                  <input className="tl-fade-ms" type="number" min={0} max={dstDuration(selectedSeg)} step={1} value={selectedSeg[key] ?? 0}
                    onChange={(event) => {
                      const value = clamp(Math.round(event.currentTarget.valueAsNumber || 0), 0, dstDuration(selectedSeg))
                      commit(patchItem(itemsRef.current, selectedItem.uid, (seg) => ({ ...seg, [key]: value })),
                        key === 'fade_in_ms' ? selectedSeg.dst_start_ms : selectedSeg.dst_end_ms)
                    }} />
                </label>)}
                <label className="tl-group">Темп
                  <input type="range" min={MIN_TEMPO} max={MAX_TEMPO} step={0.01} value={selectedSpeed}
                    onPointerDown={() => { sliderOriginRef.current = toSegments(itemsRef.current) }}
                    onChange={(event) => {
                      const prev = sliderOriginRef.current === null
                      commit(setClipTempo(itemsRef.current, selectedItem.uid, event.currentTarget.valueAsNumber, durationMs), centerOf(selectedSeg), prev)
                    }}
                    onPointerUp={() => {
                      const origin = sliderOriginRef.current
                      sliderOriginRef.current = null
                      if (origin && JSON.stringify(origin) !== JSON.stringify(toSegments(itemsRef.current))) recordHistory(origin)
                    }} />
                </label>
                <button type="button" className="tl-btn" onClick={() => commit(setClipTempo(itemsRef.current, selectedItem.uid, 1, durationMs), centerOf(selectedSeg))}><RotateCcw size={12} /> Сброс 1.00x</button>
                <span className="tl-group">Длина
                  <button type="button" className="tl-btn" onClick={() => commit(dragWithBounds(itemsRef.current, selectedItem.uid, 'end', -10), selectedSeg.dst_end_ms)}>−10 мс</button>
                  <button type="button" className="tl-btn" onClick={() => commit(dragWithBounds(itemsRef.current, selectedItem.uid, 'end', 10), selectedSeg.dst_end_ms)}>+10 мс</button>
                </span>
                <span className="tl-group">Сдвиг
                  <button type="button" className="tl-btn" onClick={() => commit(dragClip(itemsRef.current, selectedItem.uid, 'move', -10, durationMs), centerOf(selectedSeg))}>−10 мс</button>
                  <button type="button" className="tl-btn" onClick={() => commit(dragClip(itemsRef.current, selectedItem.uid, 'move', 10, durationMs), centerOf(selectedSeg))}>+10 мс</button>
                </span>
                <label
                  className={`tl-group ${(selectedSeg.tempo_factor ?? 1) > AUTO_ISOLATE_TEMPO ? 'tl-speed inline warn' : ''}`}
                  title="Изоляция вокала также запускается автоматически выше 1.04x для доноров с одной аудиодорожкой"
                >
                  <input type="checkbox" checked={selectedSeg.isolate_vocals ?? false} onChange={(event) => { const checked = event.currentTarget.checked; change(selectedItem.uid, (seg) => ({ ...seg, isolate_vocals: checked })) }} /> Изоляция голоса
                </label>
              </>
            ) : null}
            <label className="tl-group" title={selectedSeg.kind === 'Match' ? 'Приглушение японского звука во время изолированной русской речи' : 'Уровень громкости японского оригинала в пропуске'}>Приглушение {(selectedSeg.ducking_db ?? DEFAULT_DUCKING_DB).toFixed(0)} дБ
              <input type="range" min={-30} max={0} step={1} value={selectedSeg.ducking_db ?? DEFAULT_DUCKING_DB}
                onPointerDown={() => { sliderOriginRef.current = toSegments(itemsRef.current) }}
                onChange={(event) => {
                  const value = event.currentTarget.valueAsNumber
                  const next = patchItem(itemsRef.current, selectedItem.uid, (seg) => ({ ...seg, ducking_db: value }))
                  commit(next, centerOf(selectedSeg), sliderOriginRef.current === null)
                }}
                onPointerUp={() => {
                  const origin = sliderOriginRef.current
                  sliderOriginRef.current = null
                  if (origin && JSON.stringify(origin) !== JSON.stringify(toSegments(itemsRef.current))) recordHistory(origin)
                }} />
            </label>
            {selectedSeg.kind === 'Match' ? (
              <button type="button" className="tl-btn" onClick={() => commit(convertToGap(itemsRef.current, selectedItem.uid), centerOf(selectedSeg))}>Заменить на JP-оригинал</button>
            ) : (
              <button type="button" className="tl-btn" title="Продолжает таймлайн донора ближайшего совпавшего клипа" onClick={() => { const next = convertGapToRu(itemsRef.current, selectedItem.uid); if (next) commit(reflow(next), centerOf(selectedSeg)); else onError('Нет соседнего совпавшего клипа для заимствования аудио донора') }}>Заменить пропуск на RU</button>
            )}
          </>
        ) : <span className="tl-hint">Потяните край клипа для обрезки/удлинения; Ctrl+край — темп; перетащите тело между RU Основная / Нахлёст для наложения. Ctrl+колесо — масштаб времени; Ctrl+Shift+колесо — высота дорожек.</span>}
      </div>
      {dragBadge && (
        <div
          className={`tl-drag-badge ${dragBadge.warn ? 'warn' : ''}`}
          style={{
            left: Math.min(window.innerWidth - 110, Math.max(8, dragBadge.x + 12)),
            top: Math.max(8, dragBadge.y - 30),
          }}
        >
          {dragBadge.text}
        </div>
      )}
    </section>
  )
}

function dstDurationPx(seg: EdlSegment, pxPerMs: number) {
  return (seg.dst_end_ms - seg.dst_start_ms) * pxPerMs
}
