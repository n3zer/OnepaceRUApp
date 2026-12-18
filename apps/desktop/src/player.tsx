import { useCallback, useEffect, useLayoutEffect, useRef, useState } from 'react'
import { createRoot } from 'react-dom/client'
import { convertFileSrc, invoke, isTauri } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import { AudioLines, CircleAlert, Film, FolderOpen, Layers, LoaderCircle, Maximize2, Minimize2, Pause, Play, RotateCcw, RotateCw, Scissors, ShieldAlert, Volume2, VolumeX, X } from 'lucide-react'
import '@fontsource-variable/manrope'
import { api, type AudioLeveling, type HighlightMarkerEvent, type MediaKind, type PreviewSliceView, type QaView, type TimelineMarker } from './api'
import { TimelineDock, type LiveCut, type TimelineMode } from './timeline-dock'
import { TimelineAudio, WebAudioLeveler } from './timeline-audio'
import { donorLabel } from './timeline-model'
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
  marker_id: string | null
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
  seeking?: boolean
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

interface PlayerBackendStatus {
  backend: 'libmpv' | 'webview2_fallback'
  libmpv_loaded: boolean
  libmpv_path: string | null
  configured_libmpv_path: string | null
  diagnostic: string | null
}

interface FallbackSubtitle {
  id: number
  label: string
  path: string
}

interface FallbackMedia {
  job_id: string | null
  media_kind: MediaKind | null
  title: string
  video_path: string
  is_audio_only: boolean
  duration: number
  initial_seek: number | null
  audio_mode: AudioMode | null
  russian_available: boolean
  japanese_available: boolean
  stereo_ab_available: boolean
  subtitles: FallbackSubtitle[]
  chapters: { index: number; title: string; seconds: number }[]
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
  const videoRef = useRef<HTMLVideoElement>(null)
  const audioRef = useRef<HTMLAudioElement>(null)
  const dragging = useRef(false)
  const revision = useRef(0)
  const nativeClock = useRef<{ state: PlaybackState; at: number } | null>(null)
  const timelineAudio = useRef<TimelineAudio | null>(null)
  const fallbackLeveler = useRef<{
    context: AudioContext
    leveler: WebAudioLeveler
    sources: WeakMap<HTMLMediaElement, MediaElementAudioSourceNode>
  } | null>(null)
  const auditionRequest = useRef(0)
  const timelineExit = useRef<((close: () => void) => void) | null>(null)
  const fallbackAuditionMute = useRef<{ element: HTMLMediaElement; muted: boolean } | null>(null)
  const [audition, setAudition] = useState<{ view: PreviewSliceView; buffer: AudioBuffer; leveling: AudioLeveling } | null>(null)
  const auditionCache = useRef(new Map<string, { view: PreviewSliceView; buffer: AudioBuffer; leveling: AudioLeveling }>())
  const [timelineLeveling, setTimelineLeveling] = useState<{ current: AudioLeveling; saved: AudioLeveling }>({
    current: 'off',
    saved: 'off',
  })
  const timelineLevelingRef = useRef(timelineLeveling)
  timelineLevelingRef.current = timelineLeveling
  const [liveCuts, setLiveCuts] = useState<LiveCut[] | null>(null)
  const [loopAudition, setLoopAudition] = useState(false)
  const nativeMuteQueue = useRef(Promise.resolve())
  const qaRequest = useRef(0)
  const fallbackRequest = useRef(0)
  const fallbackRestoreRef = useRef<{
    position: number
    paused: boolean
    speed: number
    volume: number
    muted: boolean
  } | null>(null)
  const [state, setState] = useState<PlaybackState | null>(null)
  const [qa, setQa] = useState<QaView | null>(null)
  const [selectedMarkerId, setSelectedMarkerId] = useState<string | null>(null)
  const [focusedCutIndex, setFocusedCutIndex] = useState<number | null>(null)
  const [drawerOpen, setDrawerOpen] = useState(false)
  const [visualExpanded, setVisualExpanded] = useState(false)
  const [error, setError] = useState('')
  const [ready, setReady] = useState(false)
  const [backendStatus, setBackendStatus] = useState<PlayerBackendStatus | null>(null)
  const [pillDismissed, setPillDismissed] = useState(false)
  const [locatingMpv, setLocatingMpv] = useState(false)
  const [fallbackMedia, setFallbackMedia] = useState<FallbackMedia | null>(null)
  const [fallbackGeneration, setFallbackGeneration] = useState(0)
  const [fallbackPreparing, setFallbackPreparing] = useState(false)
  const [fallbackSubtitleId, setFallbackSubtitleId] = useState<number | null>(null)
  const [retry, setRetry] = useState(0)
  const [scrub, setScrub] = useState<number | null>(null)
  const [timelineOpen, setTimelineOpen] = useState(false)
  const [timelineMounted, setTimelineMounted] = useState(false)
  const [timelineReload, setTimelineReload] = useState(0)
  const [previewMeta, setPreviewMeta] = useState<PreviewSliceView | null>(null)

  const isFallback = native && backendStatus?.backend === 'webview2_fallback'
  const engineReady = ready || (isFallback && fallbackMedia !== null)
  const activeJobId = state?.job_id ?? fallbackMedia?.job_id ?? (!native ? 'preview-wci-14' : null)

  const activeMediaElement = useCallback((): HTMLMediaElement | null => {
    if (fallbackMedia?.is_audio_only) return audioRef.current
    return videoRef.current
  }, [fallbackMedia?.is_audio_only])

  const syncFallbackState = useCallback((overrides?: Partial<PlaybackState>) => {
    const media = fallbackMedia
    const el = media?.is_audio_only ? audioRef.current : videoRef.current
    if (!media) return
    const pos = el && Number.isFinite(el.currentTime) ? el.currentTime : 0
    const dur = el && Number.isFinite(el.duration) && el.duration > 0 ? el.duration : media.duration
    const activeChapter = media.chapters.reduce<number | null>(
      (found, chapter) => (chapter.seconds <= pos + 0.5 ? chapter.index : found),
      null,
    )
    setState((prev) => ({
      marker_id: prev?.marker_id ?? null,
      job_id: media.job_id,
      media_kind: media.media_kind,
      rebuilding: prev?.rebuilding ?? false,
      title: media.title,
      embedded: true,
      loaded: true,
      error: el?.error ? `Ошибка воспроизведения WebView2 (${el.error.code})` : null,
      position: pos,
      duration: dur,
      paused: el ? el.paused : true,
      muted: fallbackAuditionMute.current?.element === el
        ? fallbackAuditionMute.current?.muted ?? false : el?.muted ?? false,
      volume: el ? Math.round(el.volume * 100) : 100,
      speed: el ? el.playbackRate : 1,
      fullscreen: Boolean(document.fullscreenElement),
      russian_available: media.russian_available,
      japanese_available: media.japanese_available,
      audio_mode: media.audio_mode,
      subtitles: media.subtitles.map((sub) => ({ id: sub.id, label: sub.label })),
      subtitle: fallbackSubtitleId,
      chapters: media.chapters,
      chapter: activeChapter,
      ...overrides,
    }))
  }, [fallbackMedia, fallbackSubtitleId])

  const loadFallbackMedia = useCallback(async (audioMode?: AudioMode, preservePlayback = false) => {
    const req = ++fallbackRequest.current
    if (preservePlayback) {
      const el = activeMediaElement()
      if (el) {
        fallbackRestoreRef.current = {
          position: Number.isFinite(el.currentTime) ? el.currentTime : 0,
          paused: el.paused,
          speed: el.playbackRate || 1,
          volume: el.volume ?? 1,
          muted: fallbackAuditionMute.current?.element === el
            ? fallbackAuditionMute.current.muted : el.muted,
        }
      }
    } else {
      fallbackRestoreRef.current = null
    }
    setFallbackPreparing(true)
    try {
      const media = await invoke<FallbackMedia>('player_prepare_fallback', {
        audioMode: audioMode ?? null,
      })
      if (req !== fallbackRequest.current) return
      setFallbackMedia(media)
      setFallbackGeneration((g) => g + 1)
      setFallbackSubtitleId((current) =>
        current !== null && media.subtitles.some((sub) => sub.id === current) ? current : null,
      )
      setError('')
      setState((prev) => ({
        marker_id: prev?.marker_id ?? null,
        job_id: media.job_id,
        media_kind: media.media_kind,
        rebuilding: false,
        title: media.title,
        embedded: true,
        loaded: true,
        error: null,
        position: fallbackRestoreRef.current?.position ?? media.initial_seek ?? 0,
        duration: media.duration,
        paused: fallbackRestoreRef.current?.paused ?? true,
        muted: fallbackRestoreRef.current?.muted ?? false,
        volume: Math.round((fallbackRestoreRef.current?.volume ?? 1) * 100),
        speed: fallbackRestoreRef.current?.speed ?? 1,
        fullscreen: Boolean(document.fullscreenElement),
        russian_available: media.russian_available,
        japanese_available: media.japanese_available,
        audio_mode: media.audio_mode,
        subtitles: media.subtitles.map((sub) => ({ id: sub.id, label: sub.label })),
        subtitle: null,
        chapters: media.chapters,
        chapter: null,
      }))
    } catch (cause) {
      if (req === fallbackRequest.current) setError(String(cause))
    } finally {
      if (req === fallbackRequest.current) setFallbackPreparing(false)
    }
  }, [activeMediaElement])

  const loadQa = useCallback(async (jobId: string) => {
    const request = ++qaRequest.current
    try {
      const view = await api.inspect(jobId)
      if (request === qaRequest.current) setQa(view)
    } catch {
      // Job may still be initializing its manifest or EDL.
    }
  }, [])

  useEffect(() => {
    if (!activeJobId) return
    setFocusedCutIndex(null)
    setQa((previous) => previous?.job_id === activeJobId ? previous : null)
    void loadQa(activeJobId)
  }, [activeJobId, loadQa])

  useEffect(() => {
    setSelectedMarkerId(state?.marker_id ?? null)
  }, [activeJobId, state?.marker_id])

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
      stops.push(await listen<string>('pipeline-error', ({ payload }) => {
        if (mounted && activeJobId) setError(`Ошибка фоновой обработки: ${payload}`)
      }))
      stops.push(await listen<string>('player-reloaded', (event) => {
        if (mounted && (!activeJobId || event.payload === activeJobId)) {
          void loadQa(event.payload)
          setTimelineReload((value) => value + 1)
          if (isFallback) void loadFallbackMedia(undefined, true)
        }
      }))
      stops.push(await listen('player-media-changed', () => {
        if (mounted && isFallback) void loadFallbackMedia(undefined, false)
      }))
      stops.push(await listen<PreviewSliceView>('player-preview-slice', ({ payload }) => {
        if (mounted && (!activeJobId || payload.job_id === activeJobId)) setPreviewMeta(payload)
      }))
      stops.push(await listen<HighlightMarkerEvent>('player-highlight-marker', (event) => {
        if (!mounted) return
        if (event.payload.marker_id) setSelectedMarkerId(event.payload.marker_id)
        if (isFallback) {
          const targetSeconds = Math.max(0, (event.payload.marker_ms - 2_000) / 1_000)
          const el = activeMediaElement()
          if (el && Number.isFinite(el.duration)) {
            el.currentTime = Math.min(targetSeconds, el.duration || targetSeconds)
            syncFallbackState({ position: el.currentTime, marker_id: event.payload.marker_id })
          }
        }
        void loadQa(event.payload.job_id)
      }))
    }
    void register().finally(() => { if (!mounted) stops.splice(0).forEach((stop) => stop()) })
    return () => { mounted = false; stops.forEach((stop) => stop()) }
  }, [activeJobId, activeMediaElement, isFallback, loadFallbackMedia, loadQa, syncFallbackState])

  useEffect(() => {
    const node = viewport.current
    if (!node || !native) return
    let disposed = false
    let attaching = false
    let failed = false
    let fallbackActive = false
    let lastRect = ''
    let frame = 0

    const attach = async () => {
      if (disposed || attaching || failed || fallbackActive) return
      const bounds = node.getBoundingClientRect()
      const ratio = window.devicePixelRatio
      const rect = { x: Math.round(bounds.x * ratio), y: Math.round(bounds.y * ratio), width: Math.round(bounds.width * ratio), height: Math.round(bounds.height * ratio), hidden: visualExpanded }
      if (rect.width < 1 || rect.height < 1) return
      const signature = JSON.stringify(rect)
      if (signature === lastRect) return
      attaching = true
      try {
        const status = await invoke<PlayerBackendStatus>('player_attach', { rect })
        if (disposed) return
        setBackendStatus(status)
        lastRect = signature
        if (status.backend === 'webview2_fallback') {
          fallbackActive = true
          setReady(false)
          void loadFallbackMedia()
        } else {
          setReady(true)
        }
      } catch (cause) {
        failed = true
        if (!disposed) setError(String(cause))
      } finally {
        attaching = false
        if (!disposed && !failed && !fallbackActive) schedule()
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
  }, [loadFallbackMedia, retry, visualExpanded])

  useEffect(() => {
    if (!isFallback) return
    const onFsChange = () => syncFallbackState({ fullscreen: Boolean(document.fullscreenElement) })
    document.addEventListener('fullscreenchange', onFsChange)
    return () => document.removeEventListener('fullscreenchange', onFsChange)
  }, [isFallback, syncFallbackState])

  useEffect(() => {
    const el = activeMediaElement()
    if (!isFallback || !el) return
    const tracks = el.textTracks
    for (let i = 0; i < tracks.length; i += 1) {
      const sub = fallbackMedia?.subtitles[i]
      tracks[i].mode = sub && sub.id === fallbackSubtitleId ? 'showing' : 'hidden'
    }
  }, [activeMediaElement, fallbackMedia?.subtitles, fallbackSubtitleId, isFallback])

  useEffect(() => {
    if (!ready) return
    let disposed = false
    let timer: ReturnType<typeof setTimeout> | undefined
    const poll = async () => {
      const request = revision.current
      try {
        const started = performance.now()
        const current = await invoke<PlaybackState>('player_state')
        if (!disposed && request === revision.current) {
          nativeClock.current = { state: current, at: (started + performance.now()) / 2 }
          setState(current)
        }
      } catch (cause) {
        if (!disposed) setError(String(cause))
      } finally {
        if (!disposed) {
          const playingAudition = audition && !nativeClock.current?.state.paused
          timer = setTimeout(() => void poll(), playingAudition ? 24 : 120)
        }
      }
    }
    void poll()
    return () => { disposed = true; clearTimeout(timer) }
  }, [ready, Boolean(audition)])

  const control = useCallback(async (action: Control) => {
    timelineAudio.current?.resume()
    if (action.kind === 'seek' || action.kind === 'jump' || action.kind === 'toggle_pause'
        || action.kind === 'chapter' || action.kind === 'speed' || action.kind === 'speed_step') {
      timelineAudio.current?.stop()
      nativeClock.current = null
    }
    if (isFallback) {
      const el = activeMediaElement()
      if (!el && action.kind !== 'audio' && action.kind !== 'fullscreen' && action.kind !== 'exit_fullscreen') return
      switch (action.kind) {
        case 'toggle_pause':
          if (el) {
            if (el.paused) await el.play().catch((cause) => setError(String(cause)))
            else el.pause()
          }
          break
        case 'seek':
          if (el && Number.isFinite(action.seconds)) {
            el.currentTime = Math.max(0, Math.min(action.seconds, Number.isFinite(el.duration) ? el.duration : action.seconds))
          }
          break
        case 'jump':
          if (el && Number.isFinite(action.seconds)) {
            el.currentTime = Math.max(0, Math.min(el.currentTime + action.seconds, Number.isFinite(el.duration) ? el.duration : el.currentTime + action.seconds))
          }
          break
        case 'volume':
          if (el && Number.isFinite(action.value)) {
            el.volume = Math.max(0, Math.min(1, action.value / 100))
            if (action.value > 0) {
              if (fallbackAuditionMute.current?.element === el) fallbackAuditionMute.current.muted = false
              else if (el.muted) el.muted = false
            }
          }
          break
        case 'toggle_mute':
          if (el) {
            const muted = fallbackAuditionMute.current
            if (muted?.element === el) muted.muted = !muted.muted
            else el.muted = !el.muted
          }
          break
        case 'speed':
          if (el && Number.isFinite(action.value)) el.playbackRate = Math.max(0.5, Math.min(3, action.value))
          break
        case 'speed_step': {
          if (el) {
            const idx = presets.findIndex((preset) => Math.abs(preset - el.playbackRate) < 0.01)
            const nextIdx = idx === -1 ? presets.findIndex((p) => p >= 1) : Math.max(0, Math.min(presets.length - 1, idx + action.direction))
            el.playbackRate = presets[nextIdx]
          }
          break
        }
        case 'audio':
          await loadFallbackMedia(action.mode, true)
          return
        case 'subtitle':
          setFallbackSubtitleId(action.id)
          break
        case 'chapter': {
          const target = fallbackMedia?.chapters.find((chapter) => chapter.index === action.index)
          if (el && target) el.currentTime = target.seconds
          break
        }
        case 'fullscreen':
          if (document.fullscreenElement) await document.exitFullscreen()
          else await viewport.current?.requestFullscreen()
          break
        case 'exit_fullscreen':
          if (document.fullscreenElement) await document.exitFullscreen()
          break
      }
      syncFallbackState()
      return
    }
    if (!ready) return
    const request = ++revision.current
    try {
      const result = await invoke<PlaybackState>('player_control', { control: action })
      if (request === revision.current) {
        nativeClock.current = { state: result, at: performance.now() }
        setState(result)
        setError('')
      }
    } catch (cause) { if (request === revision.current) setError(String(cause)) }
  }, [activeMediaElement, fallbackMedia?.chapters, isFallback, loadFallbackMedia, ready, syncFallbackState])

  const locateLibmpv = useCallback(async () => {
    setLocatingMpv(true)
    try {
      const chosen = await invoke<string | null>('browse_libmpv_path')
      if (!chosen) return
      const nextStatus = await invoke<PlayerBackendStatus>('set_libmpv_path', { path: chosen })
      setBackendStatus(nextStatus)
      setPillDismissed(false)
      setError('')
      if (nextStatus.backend === 'libmpv') {
        activeMediaElement()?.pause()
        setFallbackMedia(null)
        setReady(false)
        setRetry((value) => value + 1)
      }
    } catch (cause) {
      setError(String(cause))
    } finally {
      setLocatingMpv(false)
    }
  }, [activeMediaElement])

  const loaded = state?.loaded ?? false
  useEffect(() => {
    const keys = (event: KeyboardEvent) => {
      if (event.defaultPrevented || event.isComposing || event.altKey || event.ctrlKey || event.metaKey || !loaded) return
      const target = event.target as HTMLElement | null
      if (target?.closest('input, textarea, select, [contenteditable]')) return
      if (event.key === ' ' && target?.closest('button')) return
      if (event.key === 'ArrowLeft' || event.key === 'ArrowRight') {
        event.preventDefault()
        const step = event.shiftKey ? 0.042 : 1
        void control({ kind: 'jump', seconds: event.key === 'ArrowLeft' ? -step : step })
        return
      }
      if (event.shiftKey) return
      const action: Control | undefined = ({
        '[': { kind: 'speed_step', direction: -1 }, ']': { kind: 'speed_step', direction: 1 },
        ' ': { kind: 'toggle_pause' },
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
    if (!native || !activeJobId) return
    try {
      await api.seekMarker(activeJobId, marker.timestamp_ms, marker.id)
      setError('')
    } catch (cause) {
      setError(String(cause))
    }
  }, [activeJobId])

  const timelineError = useCallback((message: string) => setError(message), [])
  const handleLevelingChange = useCallback((current: AudioLeveling, saved: AudioLeveling) => {
    setTimelineLeveling((prev) => (prev.current === current && prev.saved === saved ? prev : { current, saved }))
  }, [])
  const timelinePreview = useCallback(async (
    key: string,
    render: () => Promise<PreviewSliceView>,
    isCurrent: () => boolean,
    seek: boolean,
    leveling: AudioLeveling,
  ) => {
    const request = ++auditionRequest.current
    const cache = auditionCache.current
    let next = cache.get(key)
    if (!next) {
      const view = await render()
      if (request !== auditionRequest.current || !isCurrent()) return
      const response = await fetch(convertFileSrc(view.path))
      if (!response.ok) throw new Error(`Не удалось прочитать аудио предпросмотра (${response.status})`)
      const bytes = await response.arrayBuffer()
      if (request !== auditionRequest.current || !isCurrent()) return
      const audio = timelineAudio.current ??= new TimelineAudio()
      const buffer = await audio.decode(bytes)
      if (request !== auditionRequest.current || !isCurrent()) return
      next = { view, buffer, leveling }
    }
    cache.delete(key)
    cache.set(key, next)
    if (cache.size > 8) cache.delete(cache.keys().next().value!)
    timelineAudio.current?.setFallbackLeveling(timelineLevelingRef.current.current, next.leveling)
    timelineAudio.current?.resume()
    setAudition(next)
    if (seek) await control({ kind: 'seek', seconds: next.view.preview_offset_ms / 1_000 })
    setError('')
  }, [control])
  const stopAudition = useCallback(() => {
    auditionRequest.current += 1
    timelineAudio.current?.stop()
    setAudition(null)
    setLoopAudition(false)
  }, [])

  useEffect(() => () => {
    auditionRequest.current += 1
    timelineAudio.current?.dispose()
    if (fallbackLeveler.current) {
      fallbackLeveler.current.leveler.dispose()
      void fallbackLeveler.current.context.close()
      fallbackLeveler.current = null
    }
  }, [])
  useEffect(() => {
    stopAudition()
    auditionCache.current.clear()
    setLiveCuts(null)
  }, [activeJobId, timelineReload, stopAudition])
  useEffect(() => {
    if (!timelineOpen) stopAudition()
  }, [timelineOpen, stopAudition])

  const onMasterVideo = state?.media_kind === 'final_mkv'
  const auditionActive = audition !== null
  useEffect(() => {
    timelineAudio.current?.setFallbackLeveling(
      timelineLeveling.current,
      audition?.leveling ?? timelineLeveling.saved,
    )
  }, [audition?.leveling, timelineLeveling.current, timelineLeveling.saved])
  useEffect(() => {
    if (!isFallback) return
    const el = activeMediaElement()
    const shouldLevel = timelineOpen && onMasterVideo && !auditionActive
      && timelineLeveling.current !== timelineLeveling.saved
    if (!el || !shouldLevel) {
      fallbackLeveler.current?.leveler.update('off', 'off')
      return
    }
    let graph = fallbackLeveler.current
    if (!graph) {
      const context = new AudioContext({ latencyHint: 'interactive' })
      const leveler = new WebAudioLeveler(context)
      leveler.output.connect(context.destination)
      graph = { context, leveler, sources: new WeakMap() }
      fallbackLeveler.current = graph
    }
    if (!graph.sources.has(el)) {
      const src = graph.context.createMediaElementSource(el)
      src.connect(graph.leveler.entry)
      graph.sources.set(el, src)
    }
    if (graph.context.state === 'suspended') {
      void graph.context.resume().catch(() => {})
    }
    graph.leveler.update(timelineLeveling.current, timelineLeveling.saved)
  }, [activeMediaElement, auditionActive, fallbackGeneration, isFallback, onMasterVideo, timelineLeveling.current, timelineLeveling.saved, timelineOpen])
  const auditionTransport = useRef({ audition, loop: loopAudition })
  useLayoutEffect(() => {
    auditionTransport.current = { audition, loop: loopAudition }
  }, [audition, loopAudition])
  useEffect(() => {
    if (!auditionActive || !onMasterVideo || !timelineOpen) return
    const audio = timelineAudio.current
    if (!audio) return
    const video = isFallback ? activeMediaElement() : null
    let frame = 0
    let muteRequested = false
    let muteConfirmed = false
    let muteRevision = 0
    let loopPending = false
    let previouslyInside = false
    let lastBuffer: AudioBuffer | null = null
    let disposed = false
    const setMuted = (active: boolean) => {
      if (active === muteRequested) return
      muteRequested = active
      muteConfirmed = false
      const request = ++muteRevision
      if (video) {
        if (active) {
          fallbackAuditionMute.current = { element: video, muted: video.muted }
          video.muted = true
          muteConfirmed = video.muted
        } else {
          const previous = fallbackAuditionMute.current
          fallbackAuditionMute.current = null
          if (previous) video.muted = previous.muted
        }
      } else if (ready) {
        nativeMuteQueue.current = nativeMuteQueue.current.then(async () => {
          if (active && (disposed || request !== muteRevision)) return
          await invoke('player_control', { control: { kind: 'audition_audio', active, job_id: activeJobId } })
          if (!disposed && request === muteRevision) muteConfirmed = active
        }).catch((cause) => { if (!disposed && request === muteRevision) setError(String(cause)) })
      }
    }
    const update = (now: number) => {
      const { audition: current, loop } = auditionTransport.current
      if (!current || current.view.job_id !== activeJobId) {
        audio.stop()
        setMuted(false)
        frame = requestAnimationFrame(update)
        return
      }
      audio.setFallbackLeveling(timelineLevelingRef.current.current, current.leveling)
      if (current.buffer !== lastBuffer) {
        previouslyInside = false
        loopPending = false
        lastBuffer = current.buffer
      }
      const start = current.view.preview_offset_ms / 1_000
      const end = start + Math.min(current.buffer.duration, current.view.window_ms / 1_000)
      const clock = nativeClock.current
      const master = clock?.state
      const speed = video?.playbackRate ?? master?.speed ?? 1
      const uncertain = video ? video.seeking || video.readyState < 3
        : !clock || !master?.loaded || master.seeking || now - clock.at > 250
      const paused = uncertain || (video ? video.paused : master?.paused !== false)
      const position = video?.currentTime ?? (clock
        ? clock.state.position + (paused ? 0 : Math.max(0, now - clock.at) * speed / 1_000)
        : -1)
      const inside = position >= start && position < end
      if (inside) loopPending = false
      if (loop && !paused && previouslyInside && position >= end && !loopPending) {
        loopPending = true
        void control({ kind: 'seek', seconds: start })
      }
      previouslyInside = inside || (paused && previouslyInside)
      const volume = video
        ? ((fallbackAuditionMute.current?.muted ?? video.muted) ? 0 : video.volume)
        : master?.muted ? 0 : (master?.volume ?? 100) / 100
      if (!audio.running || (!inside && !(uncertain && muteRequested))) {
        // Stop the preview before restoring native output, including on WebView2.
        audio.stop()
        setMuted(false)
      } else {
        setMuted(true)
        if (paused || !muteConfirmed || (video && !video.muted)
          || !audio.play(current.buffer, position - start, speed, volume)) audio.stop()
      }
      frame = requestAnimationFrame(update)
    }
    frame = requestAnimationFrame(update)
    return () => {
      disposed = true
      cancelAnimationFrame(frame)
      audio.stop()
      setMuted(false)
    }
  }, [activeJobId, activeMediaElement, auditionActive, control, isFallback, onMasterVideo, ready, timelineOpen])
  const toggleTimeline = useCallback(() => {
    if (timelineOpen) {
      timelineExit.current?.(() => setTimelineOpen(false))
    } else {
      setTimelineMounted(true)
      setTimelineOpen(true)
    }
  }, [timelineOpen])

  useEffect(() => {
    if (!native) return
    const subscription = listen<boolean>('player-close-requested', ({ payload: closeApp }) => {
      const close = () => void invoke('close_player', { closeApp }).catch((cause) => setError(String(cause)))
      if (timelineExit.current) timelineExit.current(close)
      else close()
    })
    return () => { void subscription.then((stop) => stop()) }
  }, [])

  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (event.defaultPrevented || event.ctrlKey || event.metaKey || event.altKey || event.key.toLowerCase() !== 't') return
      if ((event.target as HTMLElement | null)?.closest('input, textarea, select, [contenteditable]')) return
      event.preventDefault()
      toggleTimeline()
    }
    window.addEventListener('keydown', onKey)
    return () => window.removeEventListener('keydown', onKey)
  }, [toggleTimeline])

  const inPreview = state?.media_kind === 'preview_slice'
  const toggleAuditionLoop = () => {
    if (!audition) return
    if (!loopAudition) {
      const start = audition.view.preview_offset_ms / 1_000
      const end = start + audition.view.window_ms / 1_000
      const position = activeMediaElement()?.currentTime ?? nativeClock.current?.state.position ?? -1
      if (position < start || position >= end) void control({ kind: 'seek', seconds: start })
    }
    setLoopAudition(!loopAudition)
  }
  useEffect(() => {
    if (!native || !inPreview || !activeJobId) return
    let cancelled = false
    void invoke<PreviewSliceView | null>('get_preview_timeline', { jobId: activeJobId })
      .then((view) => { if (!cancelled && view) setPreviewMeta(view) })
      .catch(() => {})
    return () => { cancelled = true }
  }, [inPreview, activeJobId])

  const timelineMode: TimelineMode = inPreview ? 'preview' : state?.media_kind === 'qa_reel' ? 'other' : 'final'
  const preview = previewMeta?.job_id === activeJobId ? previewMeta : null
  const sliceStartMs = preview?.preview_offset_ms ?? 0
  const timelinePositionMs = (state?.position ?? 0) * 1_000 + (inPreview ? sliceStartMs : 0)

  const timelineSeek = async (ms: number) => {
    if (inPreview && preview) {
      const relative = ms - sliceStartMs
      if (relative >= 0 && relative < preview.window_ms) { void control({ kind: 'seek', seconds: relative / 1_000 }); return }
    }
    if (!state?.media_kind || state.media_kind === 'final_mkv') { void control({ kind: 'seek', seconds: ms / 1_000 }); return }
    if (!activeJobId) return
    try { await api.seekMarker(activeJobId, ms + 2_000, null); setError('') } catch (cause) { setError(String(cause)) }
  }
  const seekFromPlayer = (seconds: number) => inPreview
    ? timelineSeek(seconds * 1_000)
    : control({ kind: 'seek', seconds })

  const timelineMarkerSeek = async (marker: TimelineMarker) => {
    setSelectedMarkerId(marker.id)
    const target = Math.max(0, marker.timestamp_ms - 3_000)
    if (!state?.media_kind || state.media_kind === 'final_mkv') { void control({ kind: 'seek', seconds: target / 1_000 }); return }
    if (!activeJobId) return
    try { await api.seekMarker(activeJobId, target + 2_000, marker.id); setError('') } catch (cause) { setError(String(cause)) }
  }

  const activeSpeed = state?.speed ?? 1
  const speeds = presets.includes(activeSpeed) ? presets : [...presets, activeSpeed].sort((a, b) => a - b)
  const position = scrub ?? timelinePositionMs / 1_000
  const duration = inPreview
    ? (preview?.total_duration_ms || qa?.duration_ms || sliceStartMs + (state?.duration ?? 0) * 1_000) / 1_000
    : state?.duration ?? (qa ? qa.duration_ms / 1_000 : 0)
  const rebuilding = state?.rebuilding || qa?.rebuilding || false
  const status = error || state?.error
  const unavailable = !native || !loaded || rebuilding || fallbackPreparing
  const isQaReel = state?.media_kind === 'qa_reel'
  const timelineDurationMs = Math.max(Math.round(duration * 1_000), qa?.duration_ms ?? 0, 1)
  const riskyMarkers = qa?.markers.filter((marker) => marker.code === 'RISKY_CUT' && !qa.reviewed_risks?.includes(marker.timestamp_ms)) ?? []
  const selectedMarker = qa?.markers.find((marker) => marker.id === selectedMarkerId
    && !qa.reviewed_risks?.includes(marker.timestamp_ms)) ?? null
  const riskyCount = riskyMarkers.length
  const liveRiskyCount = liveCuts?.filter((cut) => cut.issue).length

  return <main className="player-app">
    <header className="player-heading">
      <span className="brand-icon"><AudioLines size={20} strokeWidth={2.4} /></span>
      <div className="player-title-block">
        <h1>{state?.title || qa?.title || 'Видеоплеер'}</h1>
        <p>OnePace Sync {isQaReel ? '· Нарезка QA' : ''}</p>
      </div>
      <div className="player-header-actions">
        {backendStatus && !pillDismissed && (
          <div
            className={`backend-pill ${isFallback ? 'fallback' : ''}`}
            title={backendStatus.libmpv_path ?? backendStatus.diagnostic ?? undefined}
          >
            <span>{isFallback ? 'Плеер: WebView2 (резерв)' : 'Плеер: libmpv'}</span>
            {isFallback && (
              <button
                type="button"
                className="backend-pill-action"
                disabled={locatingMpv}
                onClick={() => void locateLibmpv()}
              >
                <FolderOpen size={11} />
                <span>{locatingMpv ? 'Выбор…' : 'Указать libmpv-2.dll'}</span>
              </button>
            )}
            <button
              type="button"
              className="backend-pill-dismiss"
              aria-label="Скрыть индикатор плеера"
              onClick={() => setPillDismissed(true)}
            >
              <X size={11} />
            </button>
          </div>
        )}
        {(isQaReel || inPreview) && qa?.artifacts.final_mkv && (
          <button type="button" className="secondary-button compact-btn" onClick={() => void api.play(qa.job_id)}>
            <Play size={13} /> К итоговому MKV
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
            <span>Панель QA</span>
            {liveRiskyCount !== undefined
              ? <b title="Опасные склейки в несохранённых правках">{liveRiskyCount}</b>
              : riskyCount > 0 && <b>{riskyCount}</b>}
          </button>
        )}
        <button className="icon-button player-fullscreen" aria-label={state?.fullscreen ? 'Выйти из полноэкранного режима' : 'На весь экран'} title="Полный экран (F)" disabled={!engineReady} onClick={() => void control({ kind: 'fullscreen' })}>
          {state?.fullscreen ? <Minimize2 size={18} /> : <Maximize2 size={18} />}
        </button>
      </div>
    </header>

    <div className="player-stage">
      <section ref={viewport} className="player-viewport" aria-label="Область видео">
        {isFallback && fallbackMedia && !rebuilding && !fallbackMedia.is_audio_only && (
          <video
            key={`${fallbackMedia.video_path}:${fallbackGeneration}`}
            ref={videoRef}
            className="fallback-video"
            src={convertFileSrc(fallbackMedia.video_path)}
            playsInline
            preload="auto"
            onClick={() => void control({ kind: 'toggle_pause' })}
            onLoadedMetadata={(event) => {
              const el = event.currentTarget
              const restore = fallbackRestoreRef.current
              fallbackRestoreRef.current = null
              if (restore) {
                el.playbackRate = restore.speed
                el.volume = restore.volume
                el.muted = restore.muted
                el.currentTime = Math.min(restore.position, Number.isFinite(el.duration) ? el.duration : restore.position)
                if (!restore.paused) void el.play().catch(() => {})
              } else if (fallbackMedia.initial_seek != null) {
                el.currentTime = Math.min(fallbackMedia.initial_seek, Number.isFinite(el.duration) ? el.duration : fallbackMedia.initial_seek)
              }
              syncFallbackState({ loaded: true })
            }}
            onTimeUpdate={() => { if (!dragging.current) syncFallbackState() }}
            onPlay={() => syncFallbackState({ paused: false })}
            onPause={() => syncFallbackState({ paused: true })}
            onRateChange={() => syncFallbackState()}
            onVolumeChange={() => syncFallbackState()}
            onEnded={() => syncFallbackState({ paused: true })}
            onError={() => syncFallbackState()}
          >
            {fallbackMedia.subtitles.map((sub) => (
              <track
                key={sub.id}
                kind="subtitles"
                label={sub.label}
                src={convertFileSrc(sub.path)}
              />
            ))}
          </video>
        )}
        {isFallback && fallbackMedia && !rebuilding && fallbackMedia.is_audio_only && (
          <div className="fallback-audio-stage">
            <AudioLines size={36} strokeWidth={2.2} />
            <strong>{fallbackMedia.title || 'Нарезка проверки QA'}</strong>
            <span>Воспроизведение аудио через WebView2</span>
            <audio
              key={`${fallbackMedia.video_path}:${fallbackGeneration}`}
              ref={audioRef}
              src={fallbackMedia.media_kind === 'preview_slice' ? `${convertFileSrc(fallbackMedia.video_path)}?v=${fallbackGeneration}` : convertFileSrc(fallbackMedia.video_path)}
              preload="auto"
              onLoadedMetadata={(event) => {
                const el = event.currentTarget
                const restore = fallbackRestoreRef.current
                fallbackRestoreRef.current = null
                if (restore) {
                  el.playbackRate = restore.speed
                  el.volume = restore.volume
                  el.muted = restore.muted
                  el.currentTime = Math.min(restore.position, Number.isFinite(el.duration) ? el.duration : restore.position)
                  if (!restore.paused) void el.play().catch(() => {})
                } else if (fallbackMedia.initial_seek != null) {
                  el.currentTime = Math.min(fallbackMedia.initial_seek, Number.isFinite(el.duration) ? el.duration : fallbackMedia.initial_seek)
                }
                syncFallbackState({ loaded: true })
              }}
              onTimeUpdate={() => { if (!dragging.current) syncFallbackState() }}
              onPlay={() => syncFallbackState({ paused: false })}
              onPause={() => syncFallbackState({ paused: true })}
              onRateChange={() => syncFallbackState()}
              onVolumeChange={() => syncFallbackState()}
              onEnded={() => syncFallbackState({ paused: true })}
              onError={() => syncFallbackState()}
            />
          </div>
        )}
        {((!isFallback && (!ready || state?.embedded === false)) || (isFallback && (!fallbackMedia || fallbackPreparing))) && <div className="player-placeholder">
          {fallbackPreparing ? <LoaderCircle size={29} className="animate-spin" /> : <Film size={29} />}
          <span>
            {fallbackPreparing
                ? 'Подготовка потока WebView2…'
                : !native
                  ? 'Режим предпросмотра в браузере — таймлайн EDL и панель QA интерактивны ниже.'
                  : status
                    ? 'Не удалось запустить плеер.'
                    : state?.embedded === false
                      ? 'Видео воспроизводится в отдельном окне mpv.'
                      : 'Запуск плеера…'}
          </span>
        </div>}
      </section>

      {drawerOpen && qa && (
        <aside className="player-qa-drawer" aria-label="Панель инспектора QA">
          <div className="player-drawer-head">
            <strong>Инспектор QA</strong>
            {liveRiskyCount !== undefined && <span>{liveRiskyCount} риск. · проверено склеек: {liveCuts?.length}</span>}
            <button type="button" className="icon-button" aria-label="Закрыть панель QA" onClick={() => setDrawerOpen(false)}><X size={16} /></button>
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
              onDataChange={(next) => { qaRequest.current += 1; setQa(next) }}
              onVisualExpandedChange={setVisualExpanded}
            />
          </div>
        </aside>
      )}
    </div>

    {timelineMounted && activeJobId && (
      <TimelineDock
        key={activeJobId}
        jobId={activeJobId}
        open={timelineOpen}
        mode={timelineMode}
        positionMs={timelinePositionMs}
        paused={state?.paused ?? true}
        rebuilding={rebuilding}
        saveLocked={qa?.queue_state === 'Queued' || qa?.status === 'Running'}
        selectedMarkerId={selectedMarkerId}
        reloadToken={timelineReload}
        exitRequest={timelineExit}
        onClose={() => {
          if (timelineExit.current) timelineExit.current(() => setTimelineOpen(false))
          else setTimelineOpen(false)
        }}
        onSeek={(ms) => void timelineSeek(ms)}
        onMarkerSeek={(marker) => void timelineMarkerSeek(marker)}
        onPreview={timelinePreview}
        onLevelingChange={handleLevelingChange}
        onLiveCuts={setLiveCuts}
        auditionActive={audition !== null}
        loopAudition={loopAudition}
        onToggleLoop={toggleAuditionLoop}
        onStopAudition={stopAudition}
        onBackToFinal={() => void api.play(activeJobId).catch((cause) => setError(String(cause)))}
        onSaved={(queued, reviewedRisks) => {
          qaRequest.current += 1
          setQa((view) => view?.job_id === activeJobId
            ? { ...view, rebuilding: queued, reviewed_risks: reviewedRisks }
            : view)
          setError('')
          if (activeJobId) void loadQa(activeJobId)
        }}
        onError={timelineError}
      />
    )}

    {status && (!rebuilding || error) && <div className="player-error" role="alert"><CircleAlert size={15} /><span>{status}</span>{!engineReady && <button className="text-button" onClick={() => { setError(''); setRetry((value) => value + 1) }}>Повторить</button>}</div>}

    <section className="player-controls" aria-label="Управление воспроизведением">
      {selectedMarker && (
        <div className="player-marker-highlight" role="region" aria-label="Выбранное замечание QA">
          <span className="risky-badge">{selectedMarker.code.replaceAll('_', ' ')}</span>
          <code>{formatTimecodeMs(selectedMarker.timestamp_ms)}</code>
          <span className="seek-note">Проверка с {formatTimecodeMs(Math.max(0, selectedMarker.timestamp_ms - 2_000))}</span>
          <p>{selectedMarker.message}</p>
          {selectedMarker.cut_index != null && (
            <button
              type="button"
              className="text-button"
              onClick={() => { setFocusedCutIndex(selectedMarker.cut_index); setDrawerOpen(true) }}
            >
              <Scissors size={13} /> Сдвинуть склейку #{selectedMarker.cut_index + 1}
            </button>
          )}
          <button type="button" className="icon-button" aria-label="Скрыть замечание" onClick={() => setSelectedMarkerId(null)}><X size={14} /></button>
        </div>
      )}

      {!isQaReel && qa && qa.spans.length > 0 && (
        <div className="edl-timeline-row">
          <span className="edl-label" title="Зелёный: русская озвучка · Серый: японский пропуск · Красный: RISKY_CUT">EDL</span>
          <div
            className="edl-bar"
            role="group"
            aria-label="Интерактивная шкала EDL"
            onClick={(event) => {
              if (unavailable || (event.target as HTMLElement).closest('button')) return
              const bounds = event.currentTarget.getBoundingClientRect()
              if (bounds.width <= 0) return
              const ratio = Math.max(0, Math.min(1, (event.clientX - bounds.left) / bounds.width))
              void timelineSeek(ratio * timelineDurationMs)
            }}
          >
            {qa.spans.map((span, index) => {
              const leftPct = (span.start_ms / timelineDurationMs) * 100
              const widthPct = Math.max(0.15, ((span.end_ms - span.start_ms) / timelineDurationMs) * 100)
              const label = span.kind === 'match'
                ? `Совпадение (${formatTimecodeMs(span.start_ms)} – ${formatTimecodeMs(span.end_ms)}${span.donor_file ? ` · ${donorLabel(span.donor_file)}` : ''})`
                : `Пропуск (${formatTimecodeMs(span.start_ms)} – ${formatTimecodeMs(span.end_ms)})`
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
                  aria-label={`ОПАСНАЯ СКЛЕЙКА на ${formatTimecodeMs(marker.timestamp_ms)}: ${marker.message}`}
                  aria-pressed={active}
                  disabled={rebuilding}
                  title={`ОПАСНАЯ СКЛЕЙКА · ${formatTimecodeMs(marker.timestamp_ms)} — Нажмите для перехода к ${formatTimecodeMs(Math.max(0, marker.timestamp_ms - 2_000))}`}
                  onClick={(event) => {
                    event.stopPropagation()
                    void handleMarkerClick(marker)
                  }}
                />
              )
            })}
          </div>
          <span className="edl-legend" aria-hidden="true">
            <i className="dot-match" />Озвучка
            <i className="dot-gap" />Пропуск
            <i className="dot-risky" />Риск
          </span>
        </div>
      )}

      <div className="player-timeline">
        <span>{formatTime(position)}</span>
        <input type="range" aria-label="Перемотка" min={0} max={duration || 1} step={0.1} value={Math.min(position, duration || 1)} disabled={unavailable || duration === 0}
          style={{ '--fill': `${duration ? Math.min(100, position / duration * 100) : 0}%` } as React.CSSProperties}
          onPointerDown={(event) => { dragging.current = true; event.currentTarget.setPointerCapture(event.pointerId) }}
          onPointerCancel={() => { dragging.current = false; setScrub(null) }}
          onPointerUp={(event) => { dragging.current = false; setScrub(null); void seekFromPlayer(event.currentTarget.valueAsNumber) }}
          onChange={(event) => { const seconds = event.currentTarget.valueAsNumber; if (dragging.current) setScrub(seconds); else void seekFromPlayer(seconds) }} />
        <span>{formatTime(duration)}</span>
      </div>
      <div className="player-toolbar">
        <div className="transport">
          <button className="icon-button" aria-label="Назад на 10 секунд" title="Назад на 10 секунд" disabled={unavailable} onClick={() => void control({ kind: 'jump', seconds: -10 })}><RotateCcw size={16} /></button>
          <button className="play-toggle" aria-label={state?.paused ? 'Воспроизвести' : 'Пауза'} title="Воспроизведение / пауза (Пробел)" disabled={unavailable} onClick={() => void control({ kind: 'toggle_pause' })}>{state?.paused ? <Play size={17} fill="currentColor" /> : <Pause size={17} fill="currentColor" />}</button>
          <button className="icon-button" aria-label="Вперёд на 10 секунд" title="Вперёд на 10 секунд" disabled={unavailable} onClick={() => void control({ kind: 'jump', seconds: 10 })}><RotateCw size={16} /></button>
          <button className="icon-button" aria-label={state?.muted ? 'Включить звук' : 'Выключить звук'} disabled={unavailable} onClick={() => void control({ kind: 'toggle_mute' })}>{state?.muted ? <VolumeX size={17} /> : <Volume2 size={17} />}</button>
          <input className="player-volume" type="range" aria-label="Громкость" min={0} max={100} value={state?.volume ?? 100} disabled={unavailable} onChange={(event) => void control({ kind: 'volume', value: event.currentTarget.valueAsNumber })} />
          <button type="button" className={`secondary-button compact-btn ${timelineOpen ? 'active' : ''}`} aria-pressed={timelineOpen} title="Редактор таймлайна (T)" onClick={(event) => { event.currentTarget.blur(); toggleTimeline() }}><Layers size={14} /> Таймлайн [T]</button>
        </div>
        <div className="player-selects">
          <label>Скорость<select aria-label="Скорость воспроизведения" title="Регулируйте скорость клавишами [ и ]" disabled={unavailable} value={activeSpeed} onChange={(event) => void control({ kind: 'speed', value: Number(event.currentTarget.value) })}>
            {speeds.map((speed) => <option key={speed} value={speed}>{Number.isInteger(speed) ? speed.toFixed(1) : speed}×</option>)}
          </select></label>
          <label>Звук<select aria-label="Аудиодорожка" disabled={unavailable || (!state?.russian_available && !state?.japanese_available)} value={state?.audio_mode ?? ''} onChange={(event) => void control({ kind: 'audio', mode: event.currentTarget.value as AudioMode })}>
            {!state?.audio_mode && <option value="" disabled>Текущая</option>}
            <option value="russian" disabled={!state?.russian_available}>Русская озвучка</option><option value="japanese" disabled={!state?.japanese_available}>Оригинал JP</option>
            <option value="stereo_ab" disabled={!state?.japanese_available || !state?.russian_available} title="Японский слева, русский справа">Стерео A/B</option>
          </select></label>
          <label>Субтитры<select aria-label="Дорожка субтитров" disabled={unavailable || !state?.subtitles.length} value={state?.subtitle ?? ''} onChange={(event) => void control({ kind: 'subtitle', id: event.currentTarget.value === '' ? null : Number(event.currentTarget.value) })}>
            <option value="">Выкл</option>{state?.subtitles.map((track) => <option key={track.id} value={track.id}>{track.label}</option>)}
          </select></label>
          <label>Главы<select aria-label="Глава" disabled={unavailable || !state?.chapters.length} value={state?.chapter ?? ''} onChange={(event) => void control({ kind: 'chapter', index: Number(event.currentTarget.value) })}>
            {state?.chapter == null && <option value="" disabled>{state?.chapters.length ? 'Выбрать' : 'Нет'}</option>}
            {state?.chapters.map((chapter) => <option key={chapter.index} value={chapter.index}>{formatTime(chapter.seconds)} · {chapter.title}</option>)}
          </select></label>
        </div>
      </div>
    </section>
  </main>
}

createRoot(document.getElementById('root')!).render(<Player />)
