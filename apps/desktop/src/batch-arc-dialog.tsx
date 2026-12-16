import { useEffect, useRef, useState } from 'react'
import {
  CheckCircle2,
  CircleAlert,
  FolderOpen,
  Layers,
  LoaderCircle,
  Play,
  RefreshCw,
  Square,
  TriangleAlert,
  X,
} from 'lucide-react'
import {
  api,
  native,
  onBatchArcUpdated,
  type AppSettings,
  type BatchArcPreview,
  type BatchArcRunStatus,
  type PairedEpisodePreview,
} from './api'

function basename(path: string) {
  return path.split(/[/\\]/).pop() ?? path
}

function formatDuration(secs: number) {
  const whole = Math.max(0, Math.round(secs))
  const m = Math.floor(whole / 60)
  const s = whole % 60
  return `${String(m).padStart(2, '0')}:${String(s).padStart(2, '0')}`
}

export function BatchArcDialog({
  settings,
  onOpenTimeline,
  onQueueUpdated,
  onClose,
}: {
  settings: AppSettings
  onOpenTimeline: (jobId: string) => void
  onQueueUpdated: () => void
  onClose: () => void
}) {
  const dialog = useRef<HTMLDialogElement>(null)
  const [onepaceDir, setOnepaceDir] = useState('')
  const [donorDir, setDonorDir] = useState('')
  const [studio, setStudio] = useState(settings.preferred_studios[0] ?? 'AniMedia')
  const [startEpisode, setStartEpisode] = useState('')
  const [limit, setLimit] = useState('')
  const [reverifyApproved, setReverifyApproved] = useState(false)

  const [scanning, setScanning] = useState(false)
  const [starting, setStarting] = useState(false)
  const [cancelling, setCancelling] = useState(false)
  const [error, setError] = useState('')

  const [preview, setPreview] = useState<BatchArcPreview | null>(null)
  const [rows, setRows] = useState<PairedEpisodePreview[]>([])
  const [runStatus, setRunStatus] = useState<BatchArcRunStatus | null>(null)

  useEffect(() => {
    const element = dialog.current
    element?.showModal()
    void api.getBatchArcStatus().then((status) => {
      if (status) setRunStatus(status)
    }).catch(() => {})
    let stop: (() => void) | undefined
    void onBatchArcUpdated((status) => {
      setRunStatus(status)
      onQueueUpdated()
    }).then((unsub) => {
      stop = unsub
    })
    return () => {
      stop?.()
      element?.close()
    }
  }, [onQueueUpdated])

  useEffect(() => {
    if (!runStatus?.active) return
    const timer = setInterval(() => {
      void api.getBatchArcStatus().then((fresh) => {
        if (fresh) setRunStatus(fresh)
      }).catch(() => {})
    }, 1500)
    return () => clearInterval(timer)
  }, [runStatus?.active])

  async function browseDir(title: string, apply: (path: string) => void) {
    if (!native) return
    try {
      const picked = await api.pickDirectoryOrFile('directory', title)
      if (picked) apply(picked)
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : String(cause))
    }
  }

  async function scanPairs() {
    if (!onepaceDir.trim() || !donorDir.trim()) {
      setError('Select both a One Pace folder and a Donor folder first.')
      return
    }
    setScanning(true)
    setError('')
    try {
      const result = await api.previewBatchArc({
        onepace_dir: onepaceDir.trim(),
        donor_dir: donorDir.trim(),
        studio: studio.trim() || null,
        start_episode: startEpisode.trim() ? Number(startEpisode) : null,
        limit: limit.trim() ? Number(limit) : null,
      })
      setPreview(result)
      setRows(result.pairs)
      if (!studio.trim() && result.resolved_studio) {
        setStudio(result.resolved_studio)
      }
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : String(cause))
    } finally {
      setScanning(false)
    }
  }

  function toggleRow(episodeId: string) {
    setRows((current) =>
      current.map((row) =>
        row.episode_id === episodeId ? { ...row, enabled: !row.enabled } : row,
      ),
    )
  }

  function updatePrimaryDonor(episodeId: string, donorPath: string) {
    setRows((current) =>
      current.map((row) => {
        if (row.episode_id !== episodeId) return row
        const nextDonors = donorPath ? [donorPath] : []
        return {
          ...row,
          donor_paths: nextDonors,
          enabled: nextDonors.length > 0,
          warnings: nextDonors.length > 0 ? row.warnings.filter((w) => !w.startsWith('No matching')) : ['No donor selected'],
        }
      }),
    )
  }

  function addExtraDonor(episodeId: string, donorPath: string) {
    if (!donorPath) return
    setRows((current) =>
      current.map((row) => {
        if (row.episode_id !== episodeId) return row
        if (row.donor_paths.includes(donorPath)) return row
        return {
          ...row,
          donor_paths: [...row.donor_paths, donorPath],
          enabled: true,
        }
      }),
    )
  }

  async function startBatch() {
    if (!preview) return
    const enabledCount = rows.filter((r) => r.enabled && r.donor_paths.length > 0).length
    if (enabledCount === 0) {
      setError('Check at least one episode with matching donor media.')
      return
    }
    setStarting(true)
    setError('')
    try {
      const status = await api.startBatchArc({
        onepace_dir: preview.onepace_dir,
        donor_dir: preview.donor_dir,
        studio: studio.trim() || preview.resolved_studio,
        arc: preview.detected_arc,
        pairs: rows.map((r) => ({
          episode_id: r.episode_id,
          studio: studio.trim() || r.studio,
          one_pace_path: r.one_pace_path,
          donor_paths: r.donor_paths,
          enabled: r.enabled,
        })),
        reverify_approved: reverifyApproved,
      })
      setRunStatus(status)
      onQueueUpdated()
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : String(cause))
    } finally {
      setStarting(false)
    }
  }

  async function cancelBatch() {
    setCancelling(true)
    try {
      const status = await api.cancelBatchArc()
      if (status) setRunStatus(status)
      onQueueUpdated()
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : String(cause))
    } finally {
      setCancelling(false)
    }
  }

  const enabledRows = rows.filter((r) => r.enabled && r.donor_paths.length > 0).length

  return (
    <dialog
      ref={dialog}
      onCancel={(event) => {
        event.preventDefault()
        onClose()
      }}
      aria-labelledby="batch-arc-title"
      className="dialog batch-arc-dialog"
    >
      <div className="dialog-heading">
        <div className="dialog-icon"><Layers size={20} /></div>
        <div>
          <h2 id="batch-arc-title">Batch Arc Queue</h2>
          <p className="settings-subtitle">
            Pair local One Pace episodes with donor dubs sequentially
            {settings.export_library_dir ? ` · Auto-export to ${settings.export_library_dir}` : ''}
          </p>
        </div>
        <button type="button" className="icon-button" onClick={onClose} aria-label="Close Batch Arc">
          <X size={19} />
        </button>
      </div>

      {error && <p className="dialog-error" role="alert">{error}</p>}

      <div className="batch-arc-scroll">
        <section className="settings-section">
          <div className="settings-grid">
            <label className="settings-field">
              One Pace Arc Folder
              <div className="path-input-row">
                <input
                  value={onepaceDir}
                  placeholder="Select One Pace episodes directory"
                  onChange={(e) => setOnepaceDir(e.target.value)}
                />
                <button
                  type="button"
                  className="secondary-button"
                  disabled={!native}
                  onClick={() => void browseDir('Select One Pace Arc Folder', setOnepaceDir)}
                >
                  <FolderOpen size={14} />Browse
                </button>
              </div>
            </label>

            <label className="settings-field">
              Donor Dub Folder
              <div className="path-input-row">
                <input
                  value={donorDir}
                  placeholder="Select Russian donor episodes directory"
                  onChange={(e) => setDonorDir(e.target.value)}
                />
                <button
                  type="button"
                  className="secondary-button"
                  disabled={!native}
                  onClick={() => void browseDir('Select Donor Dub Folder', setDonorDir)}
                >
                  <FolderOpen size={14} />Browse
                </button>
              </div>
            </label>
          </div>

          <div className="settings-grid settings-grid-3">
            <label className="settings-field">
              Studio
              <input
                list="batch-studio-options"
                value={studio}
                placeholder="AniMedia"
                onChange={(e) => setStudio(e.target.value)}
              />
              <datalist id="batch-studio-options">
                {settings.preferred_studios.map((s) => <option key={s} value={s} />)}
              </datalist>
            </label>
            <label className="settings-field">
              Start Episode (optional)
              <input
                type="number"
                min={1}
                placeholder="e.g. 9"
                value={startEpisode}
                onChange={(e) => setStartEpisode(e.target.value)}
              />
            </label>
            <label className="settings-field">
              Limit Episodes (optional)
              <input
                type="number"
                min={1}
                placeholder="All / 20"
                value={limit}
                onChange={(e) => setLimit(e.target.value)}
              />
            </label>
          </div>

          <div className="batch-arc-actions-row">
            <label className="settings-toggle">
              <input
                type="checkbox"
                checked={reverifyApproved}
                onChange={(e) => setReverifyApproved(e.target.checked)}
              />
              <span>Re-verify existing AutoApprove episodes</span>
            </label>
            <button
              type="button"
              className="primary-button"
              disabled={scanning || starting}
              onClick={() => void scanPairs()}
            >
              <RefreshCw size={15} className={scanning ? 'animate-spin' : undefined} />
              {scanning ? 'Scanning folders…' : 'Scan & Match Pairings'}
            </button>
          </div>
        </section>

        {preview && (
          <section className="settings-section">
            <div className="settings-section-head">
              <Layers size={15} />
              <h3>
                Matched Pairs ({enabledRows} / {rows.length})
                {preview.detected_arc ? ` · ${preview.detected_arc}` : ''}
              </h3>
              <button
                type="button"
                className="primary-button settings-probe-btn"
                disabled={starting || enabledRows === 0 || Boolean(runStatus?.active)}
                onClick={() => void startBatch()}
              >
                <Play size={14} />
                {starting ? 'Starting…' : `Start Batch (${enabledRows})`}
              </button>
            </div>

            {preview.unmatched_onepace.length > 0 && (
              <div className="batch-arc-unmatched">
                <TriangleAlert size={14} />
                <span>{preview.unmatched_onepace.length} One Pace file(s) could not be paired automatically.</span>
              </div>
            )}

            <div className="batch-arc-table-wrap">
              <table className="batch-arc-table">
                <thead>
                  <tr>
                    <th style={{ width: 32 }} />
                    <th>Episode</th>
                    <th>One Pace File</th>
                    <th>Matched Donor(s)</th>
                    <th>Status</th>
                  </tr>
                </thead>
                <tbody>
                  {rows.map((row) => (
                    <tr key={row.episode_id} className={row.enabled ? '' : 'batch-row-dim'}>
                      <td>
                        <input
                          type="checkbox"
                          aria-label={`Include EP ${row.episode_number}`}
                          checked={row.enabled}
                          onChange={() => toggleRow(row.episode_id)}
                        />
                      </td>
                      <td>
                        <strong>EP {String(row.episode_number).padStart(2, '0')}</strong>
                        <div className="batch-sub">{row.title}</div>
                        <div className="batch-sub">Orig: {row.original_episode_numbers.join(', ') || '—'}</div>
                      </td>
                      <td>
                        <span className="batch-file" title={row.one_pace_path}>
                          {basename(row.one_pace_path)}
                        </span>
                        <div className="batch-sub">{row.match_reason} ({Math.round(row.confidence * 100)}%)</div>
                      </td>
                      <td>
                        <select
                          className="batch-donor-select"
                          value={row.donor_paths[0] ?? ''}
                          onChange={(e) => updatePrimaryDonor(row.episode_id, e.target.value)}
                        >
                          <option value="">-- Select primary donor --</option>
                          {preview.available_donors.map((d) => (
                            <option key={d.path} value={d.path}>
                              {d.filename} {d.episode_numbers.length ? `[${d.episode_numbers.join(',')}]` : ''}
                            </option>
                          ))}
                        </select>
                        {row.donor_paths.length > 1 && (
                          <div className="batch-sub">
                            +{row.donor_paths.slice(1).map(basename).join(', ')}
                          </div>
                        )}
                        {preview.available_donors.length > 1 && (
                          <select
                            className="batch-donor-select batch-donor-add"
                            value=""
                            onChange={(e) => addExtraDonor(row.episode_id, e.target.value)}
                          >
                            <option value="">+ Add multi-episode donor…</option>
                            {preview.available_donors.map((d) => (
                              <option key={d.path} value={d.path}>{d.filename}</option>
                            ))}
                          </select>
                        )}
                        {row.warnings.map((w, idx) => (
                          <div key={idx} className="batch-warn-text">{w}</div>
                        ))}
                      </td>
                      <td>
                        {row.existing_status ? (
                          <span className={`status-pill ${row.existing_status === 'AutoApprove' ? 'success' : row.existing_status === 'Failed' ? 'danger' : 'warning'}`}>
                            <span />{row.existing_status}
                          </span>
                        ) : (
                          <span className="batch-sub">New</span>
                        )}
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          </section>
        )}

        {runStatus && (
          <section className="settings-section">
            <div className="settings-section-head">
              {runStatus.active ? <LoaderCircle size={15} className="animate-spin" /> : <CheckCircle2 size={15} />}
              <h3>
                Live Queue ({runStatus.completed}/{runStatus.total}) · {runStatus.arc ?? 'Arc'} [{runStatus.studio}]
              </h3>
              <span className="batch-run-counts">
                OK {runStatus.approved} · Review {runStatus.needs_review} · Fail {runStatus.failed} · {formatDuration(runStatus.elapsed_secs)}
              </span>
              {runStatus.active && (
                <button
                  type="button"
                  className="secondary-button batch-cancel-btn"
                  disabled={cancelling}
                  onClick={() => void cancelBatch()}
                >
                  <Square size={13} />{cancelling ? 'Cancelling…' : 'Cancel Batch'}
                </button>
              )}
            </div>

            <div className="batch-arc-queue-list">
              {runStatus.episodes.map((ep) => (
                <div key={ep.job_id} className="batch-queue-item">
                  <div className="batch-queue-main">
                    <strong>EP {String(ep.episode_number).padStart(2, '0')} · {ep.title}</strong>
                    <div className="batch-sub">
                      Stage: {ep.stage} ({Math.round(ep.progress_pct)}%) · Elapsed: {formatDuration(ep.elapsed_secs)}
                      {ep.qa_score !== null ? ` · QA Score: ${ep.qa_score}` : ''}
                    </div>
                    {ep.risky_cuts.length > 0 && (
                      <div className="batch-warn-text">Markers: {ep.risky_cuts.join(' | ')}</div>
                    )}
                    {ep.error && (
                      <div className="batch-error-text"><CircleAlert size={12} /> {ep.error}</div>
                    )}
                  </div>
                  <div className="batch-queue-right">
                    <span
                      className={`status-pill ${
                        ep.status === 'AutoApprove'
                          ? 'success'
                          : ep.status === 'Failed'
                            ? 'danger'
                            : ep.status === 'Running'
                              ? 'working'
                              : ep.status === 'NeedsReview' || ep.status === 'WaitUserTrack'
                                ? 'warning'
                                : 'muted'
                      }`}
                    >
                      <span />{ep.status}
                    </span>
                    {(ep.status === 'NeedsReview' || ep.status === 'AutoApprove') && (
                      <button
                        type="button"
                        className="secondary-button"
                        onClick={() => onOpenTimeline(ep.job_id)}
                      >
                        <Play size={13} />Open in Timeline
                      </button>
                    )}
                  </div>
                </div>
              ))}
            </div>
          </section>
        )}
      </div>
    </dialog>
  )
}
