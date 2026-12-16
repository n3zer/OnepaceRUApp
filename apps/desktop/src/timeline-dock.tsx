import { invoke, isTauri } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import { Fragment, memo, useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react'
import { CheckCheck, Headphones, Redo2, RotateCcw, Save, Scissors, Undo2, X, ZoomIn, ZoomOut } from 'lucide-react'
import {
  api,
  onTimelineTranscriptionProgress,
  type DonorAudio,
  type EdlSegment,
  type PlayerTimelineData,
  type PreviewSliceView,
  type QaView,
  type SubtitleEvent,
  type TimelineMarker,
} from './api'
import {
  DEFAULT_DUCKING_DB,
  type EditHistory,
  autoCrossfade,
  crossfades,
  donorLabel,
  dstDuration,
  emptyHistory,
  pushHistory,
  redoHistory,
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
  undoHistory,
} from './timeline-model'
import './timeline.css'

const GUTTER = 84
const RULER_H = 22
const MIN_LANE_H = 28
const MAX_LANE_H = 110
const DEFAULT_LANE_H = 72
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
  provider: string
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
  selectedMarkerId: string | null
  reloadToken: number
  onClose: () => void
  onSeek: (ms: number) => void
  onMarkerSeek: (marker: TimelineMarker) => void
  onPreview: (key: string, render: () => Promise<PreviewSliceView>, isCurrent: () => boolean, seek: boolean) => Promise<void>
  onLiveCuts: (cuts: LiveCut[] | null) => void
  auditionActive: boolean
  loopAudition: boolean
  onToggleLoop: () => void
  onStopAudition: () => void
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

function TimelineProgressBar({ label, percent, provider, elapsed }: {
  label: string
  percent: number
  provider?: string
  elapsed: number
}) {
  const value = Math.round(clamp(percent, 0, 100))
  return <div className="tl-progress">
    <label>
      <span>{label}</span>
      <progress max={100} value={value} />
    </label>
    <span>{value}% · {formatClock(Math.max(0, elapsed), false)}{provider ? ` · ${provider}` : ''}</span>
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
    onClose, onSeek, onMarkerSeek, onPreview, onLiveCuts, onBackToFinal, onRebuilt, onError,
  } = props

  const scrollRef = useRef<HTMLDivElement>(null)
  const jpCanvas = useRef<HTMLCanvasElement>(null)
  const ruCanvas = useRef<HTMLCanvasElement>(null)
  const itemsRef = useRef<Item[]>([])
  const originalSegments = useRef<EdlSegment[]>([])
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
  const historyRef = useRef<EditHistory>(emptyHistory())
  const sliderOriginRef = useRef<EdlSegment[] | null>(null)
  const captionOriginRef = useRef<{ uid: number; segments: EdlSegment[] } | null>(null)

  const [draggingClip, setDraggingClip] = useState(false)
  const [dragBadge, setDragBadge] = useState<{ text: string; warn: boolean; x: number; y: number } | null>(null)
  const [laneHeight, setLaneHeight] = useState(DEFAULT_LANE_H)
  const [data, setData] = useState<PlayerTimelineData | null>(null)
  const [liveCuts, setLiveCuts] = useState<LiveCut[]>([])
  const [auditing, setAuditing] = useState(false)
  const [items, setItems] = useState<Item[]>([])
  const [historyCounts, setHistoryCounts] = useState({ undo: 0, redo: 0 })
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
  const [progress, setProgress] = useState<Partial<Record<TimelineProgress['operation'], TimelineProgress>>>({})
  const [clock, setClock] = useState(Date.now)
  const started = useRef({ load: 0, preview: 0, export: 0, transcription: 0, audit: 0 })
  const [transcriptionProgress, setTranscriptionProgress] = useState<number | null>(null)
  const [transcriptionReload, setTranscriptionReload] = useState(0)
  const activeJob = useRef(jobId)
  activeJob.current = jobId
  const transcribing = transcriptionProgress !== null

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
  const dirty = useMemo(() => {
    const drag = dragRef.current
    return draggingClip && drag ? drag.wasDirty || items !== drag.origin : JSON.stringify(toSegments(items)) !== originalJson
  }, [draggingClip, items, originalJson])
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

  const syncHistory = useCallback((next: EditHistory) => {
    historyRef.current = next
    setHistoryCounts({ undo: next.past.length, redo: next.future.length })
  }, [])

  const recordHistory = useCallback((previous: EdlSegment[]) => {
    syncHistory(pushHistory(historyRef.current, previous))
  }, [syncHistory])

  useEffect(() => {
    let cancelled = false
    started.current.load = Date.now()
    setProgress((current) => ({ ...current, load: undefined }))
    setLoading(true)
    api.getTimelineData(jobId)
      .then((loaded) => {
        if (cancelled) return
        setData(loaded)
        originalSegments.current = loaded.segments
        setOriginalJson(JSON.stringify(loaded.segments))
        syncHistory(emptyHistory())
        sliderOriginRef.current = null
        captionOriginRef.current = null
        setLive(toItems(loaded.segments))
        setSelected(null)
      })
      .catch((cause) => { if (!cancelled) onError(String(cause)) })
      .finally(() => { if (!cancelled) setLoading(false) })
    return () => { cancelled = true }
  }, [jobId, reloadToken, transcriptionReload, onError, setLive, syncHistory])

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
    if (!isOpen.current) return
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
        try {
          const end = segments.reduce((max, segment) => Math.max(max, segment.dst_end_ms), 0) || total
          const start = clamp(job.centerMs - 4_000, 0, Math.max(0, end - 8_000))
          const nearby = segments.filter((seg) => seg.dst_start_ms < start + 8_000 &&
            seg.dst_end_ms + (seg.l_cut_tail_ms ?? 0) > start)
          const layered = segments.some((seg) => seg.track || seg.fade_in_ms || seg.fade_out_ms || seg.l_cut_tail_ms)
          const key = `${end}|${start}|${Boolean(layered)}|${audioSignature(nearby)}`
          await onPreview(key, () => api.previewEdlEdit(jobId, job.centerMs, segments),
            () => isOpen.current && job.revision === previewRevision.current, job.seek)
        } catch (cause) {
          if (isOpen.current && job.revision === previewRevision.current) onError(String(cause))
        }
      }
    } finally {
      previewBusy.current = false
      setPreviewing(false)
    }
  }, [data?.duration_ms, jobId, onError, onPreview])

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
    if (!open || paused || rebuilding || saving || draggingClip || source !== 'edited'
        || mode !== 'final' || manualAudition.current || previewBusy.current || auditionTimer.current) return
    const center = Math.floor(positionMs / 4_000) * 4_000 + 3_000
    if (automaticWindow.current === center) return
    const nearby = changedAudio.some((seg) =>
      seg.dst_start_ms <= positionMs + 1_000 && seg.dst_end_ms + (seg.l_cut_tail_ms ?? 0) > positionMs)
    if (!nearby) return
    automaticWindow.current = center
    void runPreview(center, 'edited')
  }, [changedAudio, draggingClip, mode, open, paused, positionMs, rebuilding, runPreview, saving, source])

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
      seg.kind === 'Match' && ms - seg.dst_start_ms >= MIN_CLIP_MS && seg.dst_end_ms - ms >= MIN_CLIP_MS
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
    const current = toSegments(previous)
    const res = undoHistory(historyRef.current, current)
    if (!res) return
    syncHistory(res.history)
    const nextItems = toItems(res.segments)
    setLive(nextItems)
    setSelected((prevUid) => {
      const prevSeg = previous.find((item) => item.uid === prevUid)?.seg
      const hit = prevSeg
        ? nextItems.find((item) => item.seg.dst_start_ms <= prevSeg.dst_start_ms && prevSeg.dst_start_ms < item.seg.dst_end_ms && trackOf(item.seg) === trackOf(prevSeg))
        : null
      return hit?.uid ?? null
    })
    setEditing(null)
    setSource('edited')
    scheduleAudition(mode === 'other' ? lastCenter.current : Math.round(positionMs))
  }, [mode, positionMs, rebuilding, saving, scheduleAudition, setLive, syncHistory, transcribing])

  const handleRedo = useCallback(() => {
    if (rebuilding || saving || transcribing) return
    const previous = itemsRef.current
    const current = toSegments(previous)
    const res = redoHistory(historyRef.current, current)
    if (!res) return
    syncHistory(res.history)
    const nextItems = toItems(res.segments)
    setLive(nextItems)
    setSelected((prevUid) => {
      const prevSeg = previous.find((item) => item.uid === prevUid)?.seg
      return prevSeg ? nextItems.find(({ seg }) =>
        seg.dst_start_ms <= prevSeg.dst_start_ms && prevSeg.dst_start_ms < seg.dst_end_ms
        && trackOf(seg) === trackOf(prevSeg))?.uid ?? null : null
    })
    setEditing(null)
    setSource('edited')
    scheduleAudition(mode === 'other' ? lastCenter.current : Math.round(positionMs))
  }, [mode, positionMs, rebuilding, saving, scheduleAudition, setLive, syncHistory, transcribing])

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
      return { text: `Stretch ${speed.toFixed(2)}x`, warn: speed > WARN_SPEED }
    }
    return { text: dstDuration(seg) > initialLength ? 'Extend' : 'Trim', warn: false }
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
    if (dragRef.current?.pointerId === pointerId) queueDrag({ clientX, clientY, pointerId, ctrlKey, metaKey })
  }

  const endDrag = (event: React.PointerEvent) => {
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

  const seekFromPointer = (event: React.MouseEvent) => {
    const node = scrollRef.current
    if (!node) return
    const x = event.clientX - node.getBoundingClientRect().left + node.scrollLeft - GUTTER
    if (x < 0) return
    onSeek(Math.max(0, Math.round(x / pxPerMs)))
  }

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
    started.current.export = Date.now()
    setProgress((current) => ({ ...current, export: undefined }))
    props.onStopAudition()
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

  const sortedMarkers = useMemo(() => [...(markers ?? [])].sort((a, b) => a.timestamp_ms - b.timestamp_ms), [markers])
  const riskyMarkersList = useMemo(() => sortedMarkers.filter((marker) => RISKY_CODES.has(marker.code)), [sortedMarkers])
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
      if (event.defaultPrevented || event.isComposing || event.altKey || editing) return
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

      if ((event.key === 'Delete' || event.key === 'Backspace') && selected !== null && !rebuilding && !saving && !transcribing) {
        const hit = itemsRef.current.find((item) => item.uid === selected)
        if (hit?.seg.kind === 'Match') {
          event.preventDefault()
          commit(convertToGap(itemsRef.current, hit.uid), centerOf(hit.seg))
        }
      }
    }
    window.addEventListener('keydown', onKeyDown)
    return () => window.removeEventListener('keydown', onKeyDown)
  }, [open, editing, handleUndo, handleRedo, splitAtPlayhead, riskyMarkersList, selectedMarkerId, positionMs, onMarker, selected, rebuilding, saving, transcribing, commit])

  const risk = (seg: EdlSegment) => {
    let amber = false
    for (let i = markerFrom(seg.dst_start_ms - 60); i < sortedMarkers.length; i += 1) {
      const marker = sortedMarkers[i]
      if (marker.timestamp_ms > seg.dst_end_ms + 60) break
      if (RISKY_CODES.has(marker.code)) return 'risky'
      if (marker.code === 'SUBTITLE_COLLISION') amber = true
    }
    return amber ? 'minor' : 'clean'
  }

  const caption = (seg: EdlSegment) => {
    const text = seg.text?.trim()
    if (text) return text
    return overlappingSubtitle(indexedSubtitles(seg.dst_start_ms, seg.dst_end_ms), seg.dst_start_ms, seg.dst_end_ms)?.text
      ?? (seg.kind === 'Match' ? donorLabel(seg.donor_file) : 'Gap · JP fallback')
  }

  const selectedSeg = selectedItem?.seg
  const selectedSpeed = selectedSeg ? speedOf(selectedSeg) : 1

  return (
    <section className="tl-dock" style={{ height: dockHeight, display: open ? undefined : 'none' }} aria-label="Timeline">
      <div className="tl-resize" onPointerDown={startResize} title="Drag to resize" />
      <header className="tl-header">
        <strong>Timeline</strong>
        {dirty && <span className="tl-dirty">Unsaved edits</span>}
        <span className="tl-header-hint">Drag edge: Trim/Extend · Ctrl+Drag: Speed · C/Ctrl+B: Split · Ctrl+Z/Y: Undo/Redo</span>
        <div className="tl-header-actions">
          <button type="button" className="tl-btn" disabled={!historyCounts.undo || rebuilding || saving || transcribing} title="Undo (Ctrl+Z)" aria-label="Undo" onClick={(event) => { event.currentTarget.blur(); handleUndo() }}><Undo2 size={14} /></button>
          <button type="button" className="tl-btn" disabled={!historyCounts.redo || rebuilding || saving || transcribing} title="Redo (Ctrl+Y / Ctrl+Shift+Z)" aria-label="Redo" onClick={(event) => { event.currentTarget.blur(); handleRedo() }}><Redo2 size={14} /></button>
          <button type="button" className="tl-btn" disabled={splittableIndex < 0 || rebuilding || saving || transcribing} title="Split selected or intersecting clip at playhead (C or Ctrl+B)" onClick={(event) => { event.currentTarget.blur(); splitAtPlayhead() }}><Scissors size={14} /> Split</button>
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
          <select className="tl-select" aria-label="Preview source" value={source} onChange={(event) => { const next = event.currentTarget.value as PreviewSource; setSource(next); audition(next) }}>
            <option value="edited">Edited RU</option>
            <option value="original">Original RU</option>
            <option value="jp">JP Reference</option>
          </select>
          <button type="button" className="tl-btn" disabled={!data || rebuilding || mode === 'other'} onClick={(event) => { event.currentTarget.blur(); audition(source) }} title="Audition eight seconds of edited audio with the video">
            <Headphones size={14} /> Preview Edit
          </button>
          {props.auditionActive && <>
            <button type="button" className="tl-btn" aria-pressed={props.loopAudition} onClick={props.onToggleLoop}>Loop preview</button>
            <button type="button" className="tl-btn" onClick={() => {
              manualAudition.current = true
              previewRevision.current += 1
              previewPending.current = null
              clearTimeout(auditionTimer.current)
              auditionTimer.current = undefined
              props.onStopAudition()
            }}>End preview</button>
          </>}
          {mode === 'preview' && <button type="button" className="tl-btn" onClick={onBackToFinal}>Back to Final MKV</button>}
          <button type="button" className="tl-btn primary" disabled={!dirty || saving || rebuilding || transcribing} onClick={(event) => { event.currentTarget.blur(); void save(false) }}>
            <Save size={14} /> Save &amp; Rebuild MKV
          </button>
          <button type="button" className="tl-btn primary" disabled={!dirty || saving || rebuilding || transcribing} onClick={(event) => { event.currentTarget.blur(); void save(true) }}>
            <CheckCheck size={14} /> Save, Rebuild &amp; Approve
          </button>
          <button type="button" className="tl-btn" aria-label="Close timeline" onClick={onClose}><X size={14} /></button>
        </div>
      </header>
      {(loading || previewing || saving || rebuilding || transcribing || auditing) && <div className="tl-progress-row">
        {loading && <TimelineProgressBar label={progress.load?.label ?? 'Reading timeline'} percent={progress.load?.percent ?? 0} provider="CPU" elapsed={clock - started.current.load} />}
        {previewing && <TimelineProgressBar label={progress.preview?.label ?? 'Preparing edited audio'} percent={progress.preview?.percent ?? 0} provider={progress.preview?.provider ?? 'CPU'} elapsed={clock - started.current.preview} />}
        {transcribing && <TimelineProgressBar label="Transcribing phrases" percent={transcriptionProgress ?? 0} elapsed={clock - started.current.transcription} />}
        {auditing && <TimelineProgressBar label="Auditing changed cuts" percent={0} provider="CPU" elapsed={clock - started.current.audit} />}
        {(saving || rebuilding) && <TimelineProgressBar label={progress.export?.label ?? 'Preparing export'} percent={progress.export?.percent ?? 0} provider={progress.export?.provider ?? 'CPU'} elapsed={started.current.export ? clock - started.current.export : 0} />}
      </div>}

      <div className="tl-scroll" ref={scrollRef} onScroll={(event) => queueScroll(event.currentTarget.scrollLeft)}>
        <div className="tl-content" style={{ width: contentWidth }} onPointerMove={moveDrag} onPointerUp={endDrag}
          onPointerCancel={endDrag} onLostPointerCapture={endDrag}>
          <div className="tl-row tl-ruler" style={{ height: RULER_H }} onClick={seekFromPointer}>
            <div className="tl-label">Time</div>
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
            <div className="tl-label">{track === 0 ? 'RU Main' : 'RU Overlap'}</div>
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
                    onPointerDown={(event) => (seg.kind === 'Match' ? beginDrag(event, item.uid, 'move') : (event.stopPropagation(), setSelected(item.uid)))}
                    onDoubleClick={() => { setSelected(item.uid); setEditing({ uid: item.uid, value: seg.text ?? '' }) }}
                  >
                    {seg.kind === 'Match' && !!donor?.peaks.length && (
                      <ClipWaveform seg={seg} donor={donor} startMs={startMs} endMs={endMs} pxPerMs={pxPerMs} laneHeight={laneHeight} />
                    )}
                    {seg.kind === 'Match' && (['in', 'out'] as const).map((side) => {
                      const fade = side === 'in' ? seg.fade_in_ms ?? 0 : seg.fade_out_ms ?? 0
                      return <div key={side} className={`tl-fade ${side}`} style={{ width: `${100 * Math.min(1, fade / dstDuration(seg))}%` }}>
                        <button type="button" className="tl-fade-handle" aria-label={side === 'in' ? 'Drag fade in' : 'Drag fade out'}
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
                      title={`Isolated L-Cut vocal tail (+${seg.l_cut_tail_ms} ms)`}
                    >
                      <span>+{seg.l_cut_tail_ms}ms</span>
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
                Auto-Crossfade
              </button>
            </div>
          ))}

          <div className="tl-row" style={{ height: QA_H }}>
            <div className="tl-label">QA</div>
            {visibleMarkers.filter((marker) => !liveCuts.some((cut) => cut.original_ms === marker.timestamp_ms)).map((marker) => (
              <button
                key={marker.id}
                type="button"
                className={`tl-flag ${RISKY_CODES.has(marker.code) ? 'risky' : marker.code === 'Gap' ? 'gap' : 'minor'} ${marker.id === selectedMarkerId ? 'selected' : ''}`}
                style={{ left: left(marker.timestamp_ms) }}
                title={`${marker.code} \u00b7 ${formatClock(marker.timestamp_ms, true)}\n${marker.message}`}
                onClick={() => onMarker(marker)}
              >{marker.code === 'Gap' ? 'G' : marker.code === 'SUBTITLE_COLLISION' ? 'S' : 'R'}</button>
            ))}
            {liveCuts.filter((cut) => cut.original_ms >= renderStart && cut.original_ms <= renderEnd).map((cut, index) => (
              <button
                key={`${cut.original_ms}-${index}`}
                type="button"
                className={`tl-flag ${cut.issue ? 'risky' : 'gap'}`}
                style={{ left: left(cut.original_ms) }}
                title={cut.issue?.reason.replaceAll('_', ' ') ?? 'Edited cut passed the boundary audit'}
                onClick={() => onSeek(cut.original_ms)}
              >{cut.issue ? 'R' : 'G'}</button>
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
                    title="Clear L-Cut vocal tail extension"
                    onClick={() => change(selectedItem.uid, (seg) => ({ ...seg, l_cut_tail_ms: 0 }))}
                  >
                    L-Cut +{selectedSeg.l_cut_tail_ms}ms ×
                  </button>
                )}
                <label className="tl-group">Track
                  <select className="tl-select" value={trackOf(selectedSeg)} onChange={(event) =>
                    commit(dragWithBounds(itemsRef.current, selectedItem.uid, 'move', 0, event.currentTarget.value === '1' ? 1 : 0), centerOf(selectedSeg))}>
                    <option value="0">RU Main</option>
                    <option value="1">RU Overlap</option>
                  </select>
                </label>
                {(['fade_in_ms', 'fade_out_ms'] as const).map((key) => <label key={key} className="tl-group">
                  {key === 'fade_in_ms' ? 'Fade In (ms)' : 'Fade Out (ms)'}
                  <input className="tl-fade-ms" type="number" min={0} max={dstDuration(selectedSeg)} step={1} value={selectedSeg[key] ?? 0}
                    onChange={(event) => {
                      const value = clamp(Math.round(event.currentTarget.valueAsNumber || 0), 0, dstDuration(selectedSeg))
                      commit(patchItem(itemsRef.current, selectedItem.uid, (seg) => ({ ...seg, [key]: value })),
                        key === 'fade_in_ms' ? selectedSeg.dst_start_ms : selectedSeg.dst_end_ms)
                    }} />
                </label>)}
                <label className="tl-group">Tempo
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
                <button type="button" className="tl-btn" onClick={() => commit(setClipTempo(itemsRef.current, selectedItem.uid, 1, durationMs), centerOf(selectedSeg))}><RotateCcw size={12} /> Reset 1.00x</button>
                <span className="tl-group">Length
                  <button type="button" className="tl-btn" onClick={() => commit(dragWithBounds(itemsRef.current, selectedItem.uid, 'end', -10), selectedSeg.dst_end_ms)}>−10ms</button>
                  <button type="button" className="tl-btn" onClick={() => commit(dragWithBounds(itemsRef.current, selectedItem.uid, 'end', 10), selectedSeg.dst_end_ms)}>+10ms</button>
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
              <button type="button" className="tl-btn" onClick={() => commit(convertToGap(itemsRef.current, selectedItem.uid), centerOf(selectedSeg))}>Convert to JP Fallback</button>
            ) : (
              <button type="button" className="tl-btn" title="Continues the donor timeline of the closest matched clip" onClick={() => { const next = convertGapToRu(itemsRef.current, selectedItem.uid); if (next) commit(reflow(next), centerOf(selectedSeg)); else onError('No matched clip is available to borrow donor audio from') }}>Convert Gap to RU</button>
            )}
          </>
        ) : <span className="tl-hint">Drag clip edges to Trim/Extend; hold Ctrl+Drag to rate-stretch; drag body across RU Main / Overlap to layer. Ctrl+Wheel zooms time; Ctrl+Shift+Wheel adjusts lane height.</span>}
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
