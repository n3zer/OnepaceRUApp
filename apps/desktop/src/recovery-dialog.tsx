import { useCallback, useEffect, useState, type FormEvent } from 'react'
import { listen } from '@tauri-apps/api/event'
import { getCurrentWebview } from '@tauri-apps/api/webview'
import {
  CheckCircle2,
  ChevronDown,
  CircleAlert,
  FileCheck2,
  FileVideo2,
  FileX2,
  FolderSearch,
  HardDriveDownload,
  Link2,
  LoaderCircle,
  Play,
  RefreshCw,
  SearchCheck,
  Upload,
} from 'lucide-react'
import {
  api,
  native,
  type DonorEpisodeCheck,
  type DonorUrlProbeResult,
  type Job,
  type JobDonorsCheckResult,
  type MissingDonorInfo,
  type ProbedStreamOption,
} from './api'
import { Dialog } from './dialogs'

const ACCEPTED_MEDIA_EXTS = new Set([
  'mkv', 'mp4', 'avi', 'mov', 'webm', 'mka', 'mp3', 'flac', 'wav', 'm4a', 'aac',
])

export type DonorDialogTab = 'status' | 'attach'

type RecoveryProgress = {
  job_id: string
  episode_number: number
  downloaded_bytes: number
  total_bytes: number | null
}

function formatBytes(bytes: number): string {
  if (bytes >= 1024 * 1024 * 1024) return `${(bytes / (1024 * 1024 * 1024)).toFixed(2)} ГБ`
  if (bytes < 1024 * 1024) return `${Math.max(1, Math.round(bytes / 1024))} КБ`
  return `${(bytes / (1024 * 1024)).toFixed(1)} МБ`
}

function hasSupportedExtension(path: string): boolean {
  const dot = path.lastIndexOf('.')
  if (dot < 0) return false
  return ACCEPTED_MEDIA_EXTS.has(path.slice(dot + 1).toLowerCase())
}

/** Проверяет, ожидает ли задача ручного указания источника донора. */
export function isMissingDonorJob(job: Job): boolean {
  if (job.needs_donor) return true
  if (job.event.status !== 'Failed' || job.event.stage !== 'download') return false
  const err = (job.error ?? '').toLowerCase()
  return err.includes('донор') || err.includes('donor') || err.includes('sources.json')
}

export function useDonorUrlProbe({
  url,
  episodeNumber,
  studio,
}: {
  url: string
  episodeNumber: number
  studio: string
}) {
  const [probing, setProbing] = useState(false)
  const [result, setResult] = useState<DonorUrlProbeResult | null>(null)
  const [selectedIndex, setSelectedIndex] = useState(0)

  const runProbe = useCallback(async (targetUrl: string) => {
    const trimmed = targetUrl.trim()
    if (!trimmed.startsWith('http://') && !trimmed.startsWith('https://')) {
      setResult(null)
      return null
    }
    setProbing(true)
    try {
      const res = await api.probeDonorUrl(trimmed, episodeNumber, studio)
      setResult(res)
      setSelectedIndex(res.selected_quality_index ?? 0)
      return res
    } catch (cause) {
      setResult({
        ok: false,
        expanded_url: trimmed,
        player_type: 'Ошибка проверки',
        extractor: 'error',
        qualities: [],
        audio_tracks: [],
        detected_studios: [],
        error: cause instanceof Error ? cause.message : String(cause),
      })
      return null
    } finally {
      setProbing(false)
    }
  }, [episodeNumber, studio])

  useEffect(() => {
    const trimmed = url.trim()
    if (!trimmed.startsWith('http://') && !trimmed.startsWith('https://')) {
      setResult(null)
      return
    }
    const timer = setTimeout(() => {
      void runProbe(trimmed)
    }, 550)
    return () => clearTimeout(timer)
  }, [url, runProbe])

  const selectedStream: ProbedStreamOption | null =
    result?.ok && result.qualities.length
      ? (result.qualities[selectedIndex] ?? result.qualities[0] ?? null)
      : null

  return {
    probing,
    result,
    selectedIndex,
    setSelectedIndex,
    selectedStream,
    runProbe: () => void runProbe(url),
  }
}

export function UrlProbeSummaryCard({
  probing,
  result,
  selectedIndex,
  onSelectIndex,
  requestedStudio,
}: {
  probing: boolean
  result: DonorUrlProbeResult | null
  selectedIndex: number
  onSelectIndex: (idx: number) => void
  requestedStudio: string
}) {
  if (!probing && !result) return null

  if (probing) {
    return (
      <div className="url-probe-card url-probe-loading">
        <LoaderCircle size={14} className="animate-spin" />
        <span>Определяем тип плеера, доступные качества и озвучку…</span>
      </div>
    )
  }

  if (!result) return null

  if (!result.ok) {
    return (
      <div className="url-probe-card url-probe-error" role="alert">
        <CircleAlert size={15} />
        <div>
          <strong>{result.player_type}</strong>
          <p>{result.error || 'Не удалось распознать видеоплеер по этой ссылке.'}</p>
        </div>
      </div>
    )
  }

  const normalizedWant = requestedStudio.trim().toLowerCase()
  const matchedStudio = result.detected_studios.find(
    (s) => s.toLowerCase().includes(normalizedWant) || normalizedWant.includes(s.toLowerCase()),
  )
  const tracksLabel = result.detected_studios.length
    ? result.detected_studios.slice(0, 6).join(', ')
    : result.audio_tracks.map((t) => t.label).slice(0, 4).join(', ')

  return (
    <div className="url-probe-card url-probe-ok">
      <div className="url-probe-top">
        <CheckCircle2 size={15} />
        <strong>{result.player_type}</strong>
        {result.title && <span className="url-probe-title" title={result.title}>{result.title}</span>}
        {matchedStudio && <span className="url-probe-match">Совпадает со студией: {matchedStudio}</span>}
      </div>

      <div className="url-probe-meta">
        {result.qualities.length > 0 && (
          <label className="url-probe-quality">
            <span>Качество:</span>
            <span className="select-wrap">
              <select
                value={selectedIndex}
                onChange={(e) => onSelectIndex(Number(e.target.value))}
                aria-label="Выбор качества потока"
              >
                {result.qualities.map((q, idx) => (
                  <option key={`${q.url}-${idx}`} value={idx}>
                    {q.quality_label} ({q.transport.toUpperCase()}){q.studio_or_audio ? ` · ${q.studio_or_audio}` : ''}
                  </option>
                ))}
              </select>
              <ChevronDown size={14} />
            </span>
          </label>
        )}
        {tracksLabel && (
          <span className="url-probe-tracks" title={tracksLabel}>
            Озвучка / дорожки: <b>{tracksLabel}</b>
          </span>
        )}
      </div>
    </div>
  )
}

export function DonorRecoveryPanel({
  job,
  episodeTitle,
  compact = false,
  hideHeaderNote = false,
  targetEpisodeNumber = null,
  missingEpisodes = [],
  onSelectTargetEpisode,
  onRecovered,
}: {
  job: Job
  episodeTitle: string
  compact?: boolean
  hideHeaderNote?: boolean
  targetEpisodeNumber?: number | null
  missingEpisodes?: number[]
  onSelectTargetEpisode?: (ep: number) => void
  onRecovered: (updated?: JobDonorsCheckResult) => void | Promise<void>
}) {
  const info: MissingDonorInfo | null = job.needs_donor
  const effectiveEpisode = targetEpisodeNumber ?? info?.episode_number ?? missingEpisodes[0] ?? 1
  const [dragOver, setDragOver] = useState(false)
  const [url, setUrl] = useState('')
  const [busyMode, setBusyMode] = useState<'file' | 'url' | null>(null)
  const [progress, setProgress] = useState<RecoveryProgress | null>(null)
  const [error, setError] = useState('')
  const probe = useDonorUrlProbe({
    url,
    episodeNumber: effectiveEpisode,
    studio: job.studio,
  })

  const attachFile = useCallback(async (filePath: string) => {
    setBusyMode('file')
    setError('')
    setProgress(null)
    try {
      const updated = await api.attachLocalDonor(job.event.job_id, filePath, targetEpisodeNumber)
      await onRecovered(updated)
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : String(cause))
    } finally {
      setBusyMode(null)
    }
  }, [job.event.job_id, onRecovered, targetEpisodeNumber])

  useEffect(() => {
    if (!native) return
    let active = true
    let unlistenDrop: (() => void) | undefined
    let unlistenProgress: (() => void) | undefined

    getCurrentWebview()
      .onDragDropEvent(async (event) => {
        if (!active) return
        if (event.payload.type === 'enter' || event.payload.type === 'over') {
          setDragOver(true)
          return
        }
        if (event.payload.type === 'leave') {
          setDragOver(false)
          return
        }
        if (event.payload.type === 'drop') {
          setDragOver(false)
          const picked = event.payload.paths?.[0]
          if (!picked) return
          if (!hasSupportedExtension(picked)) {
            setError('Неподдерживаемый формат файла. Используйте .mkv, .mp4, .avi, .mov, .webm, .mka, .mp3, .flac или .wav.')
            return
          }
          await attachFile(picked)
        }
      })
      .then((fn) => {
        if (active) unlistenDrop = fn
        else fn()
      })
      .catch(() => {})

    listen<RecoveryProgress>('donor-recovery-progress', ({ payload }) => {
      if (active && payload.job_id === job.event.job_id) {
        setProgress(payload)
      }
    })
      .then((fn) => {
        if (active) unlistenProgress = fn
        else fn()
      })
      .catch(() => {})

    return () => {
      active = false
      unlistenDrop?.()
      unlistenProgress?.()
    }
  }, [attachFile, job.event.job_id])

  async function handleBrowse() {
    setError('')
    try {
      const epHint = targetEpisodeNumber ? ` (серия ${targetEpisodeNumber})` : ''
      const picked = await api.pickDirectoryOrFile('media', `Выберите видео или аудиофайл донора${epHint}`)
      if (picked) {
        await attachFile(picked)
      }
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : String(cause))
    }
  }

  async function handleUrlSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()
    const trimmed = url.trim()
    if (!trimmed) return
    setBusyMode('url')
    setError('')
    setProgress(null)
    try {
      const updated = await api.attachUrlDonor(
        job.event.job_id,
        trimmed,
        probe.selectedStream?.url ?? null,
        probe.selectedStream?.referer ?? null,
        targetEpisodeNumber,
      )
      setUrl('')
      await onRecovered(updated)
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : String(cause))
    } finally {
      setBusyMode(null)
      setProgress(null)
    }
  }

  const epNumLabel = targetEpisodeNumber
    ? `ориг. серия ${targetEpisodeNumber}`
    : info?.episode_number
      ? `ориг. серия ${info.episode_number}`
      : episodeTitle
  const reasonText = info?.reason || job.error || 'Не найден источник озвучки для данной серии.'

  return (
    <div className={`recovery-panel ${compact ? 'recovery-panel-compact' : ''}`}>
      {!hideHeaderNote && (
        <div className="recovery-header-note">
          <CircleAlert size={16} />
          <div>
            <strong>
              Требуется источник донора: {job.studio} · {epNumLabel}
            </strong>
            <p title={reasonText}>{reasonText}</p>
          </div>
        </div>
      )}

      {missingEpisodes.length > 1 && onSelectTargetEpisode && (
        <div className="donor-target-row">
          <span>Целевая серия для файла / прямой ссылки:</span>
          <div className="donor-target-chips" role="radiogroup" aria-label="Выбор недостающей серии">
            {missingEpisodes.map((ep) => (
              <button
                key={ep}
                type="button"
                className={`donor-target-chip ${effectiveEpisode === ep ? 'active' : ''}`}
                onClick={() => onSelectTargetEpisode(ep)}
              >
                EP {ep}
              </button>
            ))}
          </div>
        </div>
      )}

      <div
        className={`recovery-dropzone ${dragOver ? 'recovery-dropzone-active' : ''}`}
        role="region"
        aria-label="Перетащите файл донора сюда"
      >
        <div className="recovery-drop-copy">
          {busyMode === 'file' ? <LoaderCircle size={20} className="animate-spin" /> : <Upload size={20} />}
          <div>
            <strong>
              Перетащите файл озвучки сюда{targetEpisodeNumber ? ` (EP ${targetEpisodeNumber})` : ''}
            </strong>
            <span>Поддерживаются .mkv, .mp4, .avi, .mov, .webm, .mka, .mp3, .flac, .wav. Видео One Pace сохранено.</span>
          </div>
        </div>
        <button
          type="button"
          className="secondary-button"
          disabled={busyMode !== null || !native}
          onClick={() => void handleBrowse()}
        >
          <FolderSearch size={15} />
          Выбрать файл…
        </button>
      </div>

      <form className="recovery-url-form" onSubmit={(e) => void handleUrlSubmit(e)}>
        <label className="settings-field">
          <span>
            Или вставьте ссылку на серию / .m3u8 / шаблон URL
            {targetEpisodeNumber ? ` (для EP ${targetEpisodeNumber})` : ''}
          </span>
          <div className="path-input-row">
            <input
              type="url"
              value={url}
              disabled={busyMode !== null}
              onChange={(e) => setUrl(e.target.value)}
              placeholder={`https://…/episode-${effectiveEpisode}.html или https://…/ep_{ep:03d}.m3u8`}
              required
            />
            <button
              type="button"
              className="secondary-button"
              disabled={busyMode !== null || probe.probing || !url.trim()}
              onClick={() => probe.runProbe()}
              title="Определить тип плеера и доступные качества"
            >
              <SearchCheck size={15} />
              Проверить
            </button>
            <button type="submit" className="primary-button" disabled={busyMode !== null || !url.trim()}>
              {busyMode === 'url' ? <LoaderCircle size={15} className="animate-spin" /> : <Link2 size={15} />}
              {busyMode === 'url' ? 'Загрузка…' : 'Скачать и продолжить'}
            </button>
          </div>
        </label>
        <UrlProbeSummaryCard
          probing={probe.probing}
          result={probe.result}
          selectedIndex={probe.selectedIndex}
          onSelectIndex={probe.setSelectedIndex}
          requestedStudio={job.studio}
        />
      </form>

      {busyMode === 'url' && progress && (
        <p className="recovery-progress-line">
          <LoaderCircle size={14} className="animate-spin" />
          Серия {progress.episode_number}: загружено {formatBytes(progress.downloaded_bytes)}
          {progress.total_bytes ? ` из ${formatBytes(progress.total_bytes)}` : ''}
        </p>
      )}

      {error && (
        <p className="dialog-error" role="alert">
          {error}
        </p>
      )}
    </div>
  )
}

function episodeBadgeText(ep: DonorEpisodeCheck): string {
  if (ep.status === 'ready') {
    const size = ep.size_bytes != null ? ` (${formatBytes(ep.size_bytes)})` : ''
    return `EP ${ep.episode_number} — Скачан${size}`
  }
  if (ep.status === 'invalid') {
    return `EP ${ep.episode_number} — Повреждён`
  }
  return `EP ${ep.episode_number} — Отсутствует`
}

export function DonorRecoveryDialog({
  job,
  episodeTitle,
  initialTab = 'status',
  onRecovered,
  onClose,
}: {
  job: Job
  episodeTitle: string
  initialTab?: DonorDialogTab
  onRecovered: () => void | Promise<void>
  onClose: () => void
}) {
  const [tab, setTab] = useState<DonorDialogTab>(initialTab)
  const [checkResult, setCheckResult] = useState<JobDonorsCheckResult | null>(null)
  const [checking, setChecking] = useState(true)
  const [linking, setLinking] = useState(false)
  const [attachingRowEp, setAttachingRowEp] = useState<number | null>(null)
  const [error, setError] = useState('')
  const [targetEpisode, setTargetEpisode] = useState<number | null>(
    job.needs_donor?.episode_number ?? null,
  )

  useEffect(() => {
    setTab(initialTab)
  }, [initialTab, job.event.job_id])

  const runCheck = useCallback(async () => {
    setChecking(true)
    setError('')
    try {
      const res = await api.checkJobDonors(job.event.job_id)
      setCheckResult(res)
      setTargetEpisode((current) => {
        if (current !== null && res.missing_episodes.includes(current)) {
          return current
        }
        return res.missing_episodes[0] ?? null
      })
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : String(cause))
    } finally {
      setChecking(false)
    }
  }, [job.event.job_id])

  useEffect(() => {
    void runCheck()
  }, [runCheck])

  async function handleLinkAndResume() {
    setLinking(true)
    setError('')
    try {
      await api.linkCachedDonors(job.event.job_id)
      await onRecovered()
      onClose()
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : String(cause))
    } finally {
      setLinking(false)
    }
  }

  async function handlePickForEpisode(epNumber: number) {
    setAttachingRowEp(epNumber)
    setError('')
    try {
      const picked = await api.pickDirectoryOrFile(
        'media',
        `Выберите файл донора для серии EP ${epNumber}`,
      )
      if (!picked) return
      const updated = await api.attachLocalDonor(job.event.job_id, picked, epNumber)
      await handleRecoveryResult(updated)
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : String(cause))
    } finally {
      setAttachingRowEp(null)
    }
  }

  async function handleRecoveryResult(updated?: JobDonorsCheckResult) {
    if (updated) {
      setCheckResult(updated)
      setTargetEpisode(updated.missing_episodes[0] ?? null)
      await onRecovered()
      if (updated.can_link_and_resume && updated.missing_episodes.length === 0) {
        onClose()
      }
      return
    }
    await onRecovered()
    onClose()
  }

  const missingList = checkResult?.missing_episodes ?? []
  const busy = checking || linking || attachingRowEp !== null

  return (
    <Dialog
      title={`Источники доноров · ${episodeTitle}`}
      icon={<FileVideo2 size={20} />}
      onClose={onClose}
    >
      <div className="donor-dialog-tabs" role="tablist" aria-label="Разделы источника донора">
        <button
          type="button"
          role="tab"
          aria-selected={tab === 'status'}
          className={`donor-tab-btn ${tab === 'status' ? 'active' : ''}`}
          onClick={() => setTab('status')}
        >
          Статус доноров
          {checkResult && (
            <span className={`donor-tab-count ${checkResult.can_link_and_resume ? 'ready' : ''}`}>
              {checkResult.found_count}/{checkResult.total_required}
            </span>
          )}
        </button>
        <button
          type="button"
          role="tab"
          aria-selected={tab === 'attach'}
          className={`donor-tab-btn ${tab === 'attach' ? 'active' : ''}`}
          onClick={() => setTab('attach')}
        >
          Указать источник
        </button>
      </div>

      {tab === 'status' ? (
        <div className="donor-status-body">
          <div className="donor-status-summary">
            <div className="donor-summary-row">
              <span className="donor-summary-label">Видео One Pace:</span>
              {checking && !checkResult ? (
                <span className="donor-pill muted">
                  <LoaderCircle size={12} className="animate-spin" />
                  Проверка…
                </span>
              ) : checkResult?.one_pace_ready ? (
                <span
                  className="donor-pill ready"
                  title={checkResult.one_pace_path ?? undefined}
                >
                  <FileCheck2 size={13} />
                  Скачан
                  {checkResult.one_pace_size_bytes != null
                    ? ` (${formatBytes(checkResult.one_pace_size_bytes)})`
                    : ''}
                </span>
              ) : (
                <span className="donor-pill warning">
                  <CircleAlert size={13} />
                  Отсутствует (скачается при запуске)
                </span>
              )}
            </div>

            {checkResult && (
              <div className="donor-summary-meta">
                <span>Студия: <b>{checkResult.studio}</b></span>
                <span className="donor-cache-path" title={checkResult.donor_cache_dir}>
                  Кэш: <code>{checkResult.donor_cache_dir}</code>
                </span>
              </div>
            )}
          </div>

          <div className="donor-episodes-section">
            <div className="donor-episodes-head">
              <strong>
                Требуемые серии донора
                {checkResult ? ` (${checkResult.found_count} из ${checkResult.total_required})` : ''}
              </strong>
              <button
                type="button"
                className="secondary-button donor-recheck-btn"
                disabled={busy}
                onClick={() => void runCheck()}
              >
                <RefreshCw size={13} className={checking ? 'animate-spin' : undefined} />
                {checking ? 'Проверка…' : 'Перепроверить'}
              </button>
            </div>

            {checking && !checkResult ? (
              <div className="donor-check-loading">
                <LoaderCircle size={16} className="animate-spin" />
                <span>Сканируем локальный кэш, sources.json и проверяем аудиодорожки через ffprobe…</span>
              </div>
            ) : checkResult ? (
              <ul className="donor-episode-list">
                {checkResult.episodes.map((ep) => {
                  const isReady = ep.status === 'ready'
                  const isTarget = !isReady && (targetEpisode ?? missingList[0]) === ep.episode_number
                  return (
                    <li
                      key={ep.episode_number}
                      className={`donor-episode-item ${ep.status} ${isTarget ? 'targeted' : ''}`}
                    >
                      <div className="donor-episode-main">
                        <span
                          className={`donor-pill ${isReady ? 'ready' : 'danger'}`}
                          title={ep.path ?? ep.error ?? undefined}
                        >
                          {isReady ? <FileCheck2 size={13} /> : <FileX2 size={13} />}
                          {episodeBadgeText(ep)}
                        </span>
                        {ep.path && (
                          <span className="donor-episode-path" title={ep.path}>
                            {ep.path}
                          </span>
                        )}
                        {ep.error && (
                          <span className="donor-episode-err" title={ep.error}>
                            {ep.error}
                          </span>
                        )}
                      </div>
                      {!isReady && (
                        <div className="donor-episode-actions">
                          {missingList.length > 1 && (
                            <button
                              type="button"
                              className={`donor-target-chip ${isTarget ? 'active' : ''}`}
                              onClick={() => setTargetEpisode(ep.episode_number)}
                              title="Направлять перетаскивание и одиночную ссылку в эту серию"
                            >
                              {isTarget ? 'Выбрана' : 'Выбрать'}
                            </button>
                          )}
                          <button
                            type="button"
                            className="secondary-button donor-inline-pick-btn"
                            disabled={busy || !native}
                            onClick={() => void handlePickForEpisode(ep.episode_number)}
                          >
                            {attachingRowEp === ep.episode_number ? (
                              <LoaderCircle size={13} className="animate-spin" />
                            ) : (
                              <FolderSearch size={13} />
                            )}
                            Файл…
                          </button>
                        </div>
                      )}
                    </li>
                  )
                })}
              </ul>
            ) : null}
          </div>

          {error && (
            <p className="dialog-error" role="alert">
              {error}
            </p>
          )}

          {checkResult?.can_link_and_resume ? (
            <div className="donor-ready-footer">
              <div className="donor-ready-note">
                <CheckCircle2 size={16} />
                <span>
                  Все требуемые файлы доноров найдены и прошли проверку.{' '}
                  {checkResult.one_pace_ready
                    ? 'Будет обновлён sources.json, задача перейдёт к импорту и сверке.'
                    : 'Задача продолжит обработку без повторной загрузки доноров.'}
                </span>
              </div>
              <button
                type="button"
                className="primary-button"
                disabled={busy}
                onClick={() => void handleLinkAndResume()}
              >
                {linking ? (
                  <LoaderCircle size={15} className="animate-spin" />
                ) : (
                  <HardDriveDownload size={15} />
                )}
                {linking ? 'Подключение…' : 'Подхватить из кэша и продолжить'}
              </button>
            </div>
          ) : checkResult && missingList.length > 0 ? (
            <div className="donor-quick-recovery">
              <DonorRecoveryPanel
                job={job}
                episodeTitle={episodeTitle}
                compact
                hideHeaderNote
                targetEpisodeNumber={targetEpisode ?? missingList[0] ?? null}
                missingEpisodes={missingList}
                onSelectTargetEpisode={setTargetEpisode}
                onRecovered={handleRecoveryResult}
              />
            </div>
          ) : null}
        </div>
      ) : (
        <div className="donor-attach-body">
          {checkResult?.can_link_and_resume && (
            <div className="donor-ready-footer">
              <div className="donor-ready-note">
                <CheckCircle2 size={16} />
                <span>Все доноры ({checkResult.found_count}/{checkResult.total_required}) уже есть в кэше!</span>
              </div>
              <button
                type="button"
                className="primary-button"
                disabled={busy}
                onClick={() => void handleLinkAndResume()}
              >
                {linking ? <LoaderCircle size={15} className="animate-spin" /> : <Play size={15} />}
                Подхватить из кэша и продолжить
              </button>
            </div>
          )}
          <DonorRecoveryPanel
            job={job}
            episodeTitle={episodeTitle}
            targetEpisodeNumber={targetEpisode ?? missingList[0] ?? null}
            missingEpisodes={missingList}
            onSelectTargetEpisode={setTargetEpisode}
            onRecovered={handleRecoveryResult}
          />
        </div>
      )}
    </Dialog>
  )
}
