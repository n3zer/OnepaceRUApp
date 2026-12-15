import { useEffect, useState } from 'react'
import { CircleAlert, Film, Image as ImageIcon, LoaderCircle, Maximize2, Play, RotateCcw, Scissors, SlidersHorizontal, Sparkles, X } from 'lucide-react'
import { api, type MediaKind, type QaView, type TimelineMarker } from './api'

export type QaTab = 'findings' | 'visuals' | 'edl'

export function formatTimecodeMs(ms: number) {
  const clamped = Math.max(0, Math.round(ms))
  const seconds = Math.floor(clamped / 1_000)
  return `${Math.floor(seconds / 60)}:${String(seconds % 60).padStart(2, '0')}.${String(clamped % 1_000).padStart(3, '0')}`
}

function formatRms(rms: number | null) {
  if (rms == null) return '—'
  if (rms <= 0.00001) return '-∞ dBFS'
  return `${(20 * Math.log10(rms)).toFixed(1)} dBFS`
}

export function QaInspector({
  data,
  activeMarkerId,
  focusedCutIndex,
  activeMediaKind,
  onSelectMarker,
  onPlayFinal,
  onPlayQaReel,
  onDataChange,
  onVisualExpandedChange,
  initialTab,
}: {
  data: QaView
  activeMarkerId: string | null
  focusedCutIndex?: number | null
  activeMediaKind?: MediaKind | null
  onSelectMarker: (marker: TimelineMarker) => void
  onPlayFinal: () => Promise<void>
  onPlayQaReel: () => Promise<void>
  onDataChange: (next: QaView) => void
  onVisualExpandedChange?: (expanded: boolean) => void
  initialTab?: QaTab
}) {
  const [tab, setTab] = useState<QaTab>(initialTab ?? 'findings')
  const [offsetDelta, setOffsetDelta] = useState(0)
  const [nudges, setNudges] = useState<Record<number, number>>({})
  const [submitting, setSubmitting] = useState(false)
  const [actionError, setActionError] = useState('')
  const [plotSrc, setPlotSrc] = useState<string | null>(null)
  const [sheetSrc, setSheetSrc] = useState<string | null>(null)
  const [loadingVisuals, setLoadingVisuals] = useState(false)
  const [expandedVisual, setExpandedVisual] = useState<{ title: string; src: string } | null>(null)

  useEffect(() => {
    if (!expandedVisual) return
    onVisualExpandedChange?.(true)
    return () => onVisualExpandedChange?.(false)
  }, [expandedVisual, onVisualExpandedChange])

  useEffect(() => {
    if (initialTab) setTab(initialTab)
  }, [initialTab])

  useEffect(() => {
    if (focusedCutIndex != null) setTab('edl')
  }, [focusedCutIndex])

  useEffect(() => {
    setOffsetDelta(0)
    setNudges({})
    setPlotSrc(null)
    setSheetSrc(null)
    setActionError('')
  }, [data.job_id])

  useEffect(() => {
    if (tab !== 'visuals' || data.rebuilding) return
    let cancelled = false
    const load = async () => {
      setLoadingVisuals(true)
      setActionError('')
      try {
        const [plot, sheet] = await Promise.all([
          data.artifacts.match_plot ? api.artifactImage(data.job_id, 'match_plot').catch(() => null) : Promise.resolve(null),
          data.artifacts.cuts_contact_sheet ? api.artifactImage(data.job_id, 'cuts_contact_sheet').catch(() => null) : Promise.resolve(null),
        ])
        if (!cancelled) {
          setPlotSrc(plot)
          setSheetSrc(sheet)
        }
      } catch (cause) {
        if (!cancelled) setActionError(cause instanceof Error ? cause.message : String(cause))
      } finally {
        if (!cancelled) setLoadingVisuals(false)
      }
    }
    void load()
    return () => { cancelled = true }
  }, [tab, data.job_id, data.rebuilding, data.artifacts.match_plot, data.artifacts.cuts_contact_sheet, data.report?.quality_score])

  const activeMarker = data.markers.find((marker) => marker.id === activeMarkerId) ?? null
  const activeNudgeEntries = Object.entries(nudges)
    .map(([index, delta]) => ({ cut_index: Number(index), delta_ms: delta }))
    .filter((entry) => entry.delta_ms !== 0)
  const hasEdits = offsetDelta !== 0 || activeNudgeEntries.length > 0
  const busyRebuilding = submitting || data.rebuilding || (data.queue_state === 'Queued' && data.status === 'Running')

  function setCutNudge(cutIndex: number, min: number, max: number, value: number) {
    const clamped = Math.max(min, Math.min(max, Math.round(value)))
    setNudges((previous) => ({ ...previous, [cutIndex]: clamped }))
  }

  async function handleRebuild() {
    if (!hasEdits || busyRebuilding) return
    setSubmitting(true)
    setActionError('')
    try {
      const updated = await api.applyEdl(data.job_id, {
        global_offset_delta_ms: Math.round(offsetDelta),
        nudges: activeNudgeEntries,
      })
      setOffsetDelta(0)
      setNudges({})
      setPlotSrc(null)
      setSheetSrc(null)
      onDataChange(updated)
    } catch (cause) {
      setActionError(cause instanceof Error ? cause.message : String(cause))
    } finally {
      setSubmitting(false)
    }
  }

  async function runMediaAction(run: () => Promise<void>) {
    setActionError('')
    try {
      await run()
    } catch (cause) {
      setActionError(cause instanceof Error ? cause.message : String(cause))
    }
  }

  const effectiveGlobalMs = data.calibrated_global_offset_ms + data.manual_global_offset_ms + offsetDelta

  return <div className="qa-inspector">
    {data.report && <dl className="qa-metrics">
      <div><dt>QA score</dt><dd>{data.report.quality_score}<small> / 100</small></dd></div>
      <div><dt>Coverage</dt><dd>{data.report.qa.coverage_pct.toFixed(1)}%</dd></div>
      <div><dt>Risky cuts</dt><dd className={data.report.critical_risky_cuts > 0 ? 'metric-warn' : undefined}>{data.report.critical_risky_cuts}</dd></div>
    </dl>}

    <div className="qa-media-actions" role="group" aria-label="QA playback targets">
      <button
        type="button"
        className={`secondary-button ${activeMediaKind === 'qa_reel' ? 'active-target' : ''}`}
        disabled={!data.artifacts.qa_reel || busyRebuilding}
        onClick={() => void runMediaAction(onPlayQaReel)}
        title={data.artifacts.qa_reel ? 'Play the QA reel in libmpv' : 'A QA reel is available for risky cuts and gap transitions'}
      >
        <Film size={15} /> Play QA Reel
      </button>
      <button
        type="button"
        className={`secondary-button ${activeMediaKind === 'final_mkv' ? 'active-target' : ''}`}
        disabled={!data.artifacts.final_mkv || busyRebuilding}
        onClick={() => void runMediaAction(onPlayFinal)}
      >
        <Play size={14} /> Play Final MKV
      </button>
    </div>

    {busyRebuilding && <div className="qa-rebuild-banner" role="status">
      <LoaderCircle size={15} className="animate-spin" />
      <span>Rebuilding audio track & auditing QA… Player will reload automatically.</span>
    </div>}

    {actionError && <div className="qa-inline-error" role="alert"><CircleAlert size={15} /><span>{actionError}</span></div>}

    <div className="qa-tabs" role="tablist" aria-label="QA debugging sections">
      <button type="button" role="tab" aria-selected={tab === 'findings'} className={tab === 'findings' ? 'selected' : ''} onClick={() => setTab('findings')}>
        Findings <span>{data.issues.length || data.markers.length}</span>
      </button>
      <button type="button" role="tab" aria-selected={tab === 'visuals'} className={tab === 'visuals' ? 'selected' : ''} onClick={() => setTab('visuals')}>
        <ImageIcon size={13} /> Visuals
      </button>
      <button type="button" role="tab" aria-selected={tab === 'edl'} className={tab === 'edl' ? 'selected' : ''} onClick={() => setTab('edl')}>
        <SlidersHorizontal size={13} /> EDL & Offset <span>{data.cuts.length}</span>
      </button>
    </div>

    {tab === 'findings' && <div className="qa-tab-panel" role="tabpanel">
      {activeMarker && <div className="highlighted-issue" role="region" aria-label="Selected marker details">
        <div className="highlighted-issue-head">
          <span className="risky-badge">{activeMarker.code.replaceAll('_', ' ')}</span>
          <code>{formatTimecodeMs(activeMarker.timestamp_ms)}</code>
          <small>Review from {formatTimecodeMs(Math.max(0, activeMarker.timestamp_ms - 2_000))}</small>
        </div>
        <p>{activeMarker.message}</p>
        {(activeMarker.pre_rms_50ms != null || activeMarker.post_rms_50ms != null) && (
          <div className="rms-readout">
            <span>Pre-cut 50ms: <b>{formatRms(activeMarker.pre_rms_50ms)}</b></span>
            <span>Post-cut 50ms: <b>{formatRms(activeMarker.post_rms_50ms)}</b></span>
          </div>
        )}
        {activeMarker.cut_index != null && (
          <button type="button" className="text-button" onClick={() => setTab('edl')}>
            <Scissors size={13} /> Nudge Cut #{activeMarker.cut_index + 1} boundary
          </button>
        )}
      </div>}

      {data.markers.length > 0 || data.issues.length > 0 ? <ul className="finding-list">
        {data.markers.map((marker) => {
          const isSelected = marker.id === activeMarkerId
          return <li key={marker.id} className={`${isSelected ? 'selected-finding' : ''} ${marker.code === 'RISKY_CUT' ? 'risky-finding' : ''}`}>
            <button type="button" className="finding-trigger" onClick={() => onSelectMarker(marker)}>
              <div>
                <strong>{marker.code.replaceAll('_', ' ')}</strong>
                <span>{formatTimecodeMs(marker.timestamp_ms)} · Seek -2s</span>
              </div>
              <p>{marker.message}</p>
            </button>
          </li>
        })}
        {data.issues.filter((issue) => issue.timestamp_ms == null).map((issue, index) => (
          <li key={`untimed-${issue.stage}-${issue.code}-${index}`}>
            <div><strong>{issue.code.replaceAll('_', ' ')}</strong><span>{issue.stage}</span></div>
            <p>{issue.message}</p>
          </li>
        ))}
      </ul> : <p className="dialog-empty">{data.report ? 'No QA findings for this job.' : 'QA findings will appear after auditing.'}</p>}
    </div>}

    {tab === 'visuals' && <div className="qa-tab-panel qa-visuals-panel" role="tabpanel">
      {loadingVisuals && <div className="visual-loading"><LoaderCircle size={18} className="animate-spin" /><span>Rendering QA diagnostics…</span></div>}

      <section className="visual-card">
        <header>
          <div><strong>Match Plot</strong><span>match_plot.png</span></div>
          {plotSrc && <button type="button" className="icon-button" aria-label="Expand match_plot.png" onClick={() => setExpandedVisual({ title: 'match_plot.png', src: plotSrc })}><Maximize2 size={14} /></button>}
        </header>
        {plotSrc ? (
          <img src={plotSrc} alt="EDL destination-to-donor match plot" onClick={() => setExpandedVisual({ title: 'match_plot.png', src: plotSrc })} />
        ) : !loadingVisuals && <p className="visual-empty">match_plot.png is unavailable until matching completes.</p>}
      </section>

      <section className="visual-card">
        <header>
          <div><strong>Cuts Contact Sheet</strong><span>cuts_contact_sheet.jpg</span></div>
          {sheetSrc && <button type="button" className="icon-button" aria-label="Expand cuts_contact_sheet.jpg" onClick={() => setExpandedVisual({ title: 'cuts_contact_sheet.jpg', src: sheetSrc })}><Maximize2 size={14} /></button>}
        </header>
        {sheetSrc ? (
          <img src={sheetSrc} alt="Before and after frame transitions across EDL cuts" onClick={() => setExpandedVisual({ title: 'cuts_contact_sheet.jpg', src: sheetSrc })} />
        ) : !loadingVisuals && <p className="visual-empty">cuts_contact_sheet.jpg is unavailable for this job.</p>}
      </section>
    </div>}

    {tab === 'edl' && <div className="qa-tab-panel qa-edl-panel" role="tabpanel">
      <section className="offset-box" aria-label="Global audio offset adjustment">
        <div className="offset-head">
          <div>
            <strong>Global audio offset</strong>
            <span>Calibrated {data.calibrated_global_offset_ms >= 0 ? '+' : ''}{data.calibrated_global_offset_ms.toFixed(1)} ms · Manual {data.manual_global_offset_ms >= 0 ? '+' : ''}{data.manual_global_offset_ms} ms</span>
          </div>
          <code className={offsetDelta !== 0 ? 'edited-val' : ''}>
            {effectiveGlobalMs >= 0 ? '+' : ''}{effectiveGlobalMs.toFixed(1)} ms
          </code>
        </div>
        <div className="offset-controls">
          <input
            type="range"
            aria-label="Global offset delta in milliseconds"
            min={-2000}
            max={2000}
            step={10}
            value={offsetDelta}
            disabled={busyRebuilding || !data.cuts.length && !data.spans.length}
            onChange={(event) => setOffsetDelta(event.currentTarget.valueAsNumber)}
          />
          <input
            type="number"
            aria-label="Global offset delta ms input"
            min={-5000}
            max={5000}
            step={10}
            value={offsetDelta}
            disabled={busyRebuilding}
            onChange={(event) => setOffsetDelta(Number.isFinite(event.currentTarget.valueAsNumber) ? event.currentTarget.valueAsNumber : 0)}
          />
        </div>
        <div className="step-pills">
          {[-100, -25, 0, 25, 100].map((step) => (
            <button
              key={step}
              type="button"
              disabled={busyRebuilding}
              onClick={() => setOffsetDelta((current) => step === 0 ? 0 : current + step)}
            >
              {step === 0 ? 'Reset Δ' : `${step > 0 ? '+' : ''}${step}ms`}
            </button>
          ))}
        </div>
      </section>

      <section className="cuts-box" aria-label="Per-cut boundary nudges">
        <div className="cuts-heading">
          <strong>Per-cut boundary nudge (-500ms .. +500ms)</strong>
          <span>{data.cuts.length} {data.cuts.length === 1 ? 'cut' : 'cuts'} in edl.json</span>
        </div>
        {data.cuts.length ? <ul className="cut-list">
          {data.cuts.map((cut) => {
            const delta = nudges[cut.cut_index] ?? 0
            const committedMs = cut.refined_ms ?? cut.raw_ms
            const focused = focusedCutIndex === cut.cut_index || activeMarker?.cut_index === cut.cut_index
            return <li key={cut.cut_index} className={`cut-row ${cut.risky ? 'cut-risky' : ''} ${focused ? 'cut-focused' : ''}`}>
              <div className="cut-meta">
                <div>
                  <strong>Cut #{cut.cut_index + 1}</strong>
                  <span className="cut-transition">{cut.outgoing_kind} → {cut.incoming_kind}</span>
                  {cut.risky && <span className="risky-badge">RISKY CUT</span>}
                </div>
                <button
                  type="button"
                  className="text-button"
                  onClick={() => onSelectMarker({
                    id: `cut-${cut.cut_index}`,
                    stage: 'edl',
                    code: cut.risky ? 'RISKY_CUT' : 'CUT_BOUNDARY',
                    message: cut.risk_reason ?? `Cut #${cut.cut_index + 1} (${cut.outgoing_kind} → ${cut.incoming_kind})`,
                    timestamp_ms: committedMs,
                    cut_index: cut.cut_index,
                    pre_rms_50ms: cut.pre_rms_50ms,
                    post_rms_50ms: cut.post_rms_50ms,
                  })}
                >
                  {formatTimecodeMs(committedMs)} · Seek -2s
                </button>
              </div>
              {delta !== 0 && <p className="cut-reason">After rebuild {formatTimecodeMs(committedMs + delta)}</p>}
              {cut.risk_reason && <p className="cut-reason">{cut.risk_reason}</p>}
              <div className="cut-slider-row">
                <span className="bound-label">{cut.min_nudge_ms}ms</span>
                <input
                  type="range"
                  aria-label={`Nudge Cut #${cut.cut_index + 1} boundary`}
                  min={cut.min_nudge_ms}
                  max={cut.max_nudge_ms}
                  step={10}
                  value={delta}
                  disabled={busyRebuilding || (cut.min_nudge_ms === 0 && cut.max_nudge_ms === 0)}
                  onChange={(event) => setCutNudge(cut.cut_index, cut.min_nudge_ms, cut.max_nudge_ms, event.currentTarget.valueAsNumber)}
                />
                <span className="bound-label">+{cut.max_nudge_ms}ms</span>
                <code className={delta !== 0 ? 'edited-val' : ''}>{delta > 0 ? `+${delta}` : delta} ms</code>
              </div>
              <div className="step-pills">
                {[-100, -50, 0, 50, 100].map((step) => (
                  <button
                    key={step}
                    type="button"
                    disabled={busyRebuilding}
                    onClick={() => setCutNudge(cut.cut_index, cut.min_nudge_ms, cut.max_nudge_ms, step === 0 ? 0 : delta + step)}
                  >
                    {step === 0 ? '0ms' : `${step > 0 ? '+' : ''}${step}ms`}
                  </button>
                ))}
              </div>
            </li>
          })}
        </ul> : <p className="dialog-empty">No editable cut boundaries found in edl.json.</p>}
      </section>

      <div className="edl-apply-footer">
        <div className="edl-summary">
          {hasEdits
            ? `${activeNudgeEntries.length} cut ${activeNudgeEntries.length === 1 ? 'nudge' : 'nudges'} · ${offsetDelta >= 0 ? '+' : ''}${offsetDelta}ms offset`
            : 'Adjust cut boundaries or global offset to rebuild audio'}
        </div>
        <div className="edl-actions">
          {hasEdits && (
            <button type="button" className="secondary-button" disabled={busyRebuilding} onClick={() => { setOffsetDelta(0); setNudges({}) }}>
              <RotateCcw size={14} /> Reset
            </button>
          )}
          <button type="button" className="primary-button" disabled={!hasEdits || busyRebuilding} onClick={() => void handleRebuild()}>
            {busyRebuilding ? <LoaderCircle size={15} className="animate-spin" /> : <Sparkles size={15} />}
            {busyRebuilding ? 'Rebuilding…' : 'Apply & Rebuild Audio'}
          </button>
        </div>
      </div>
    </div>}

    {expandedVisual && <div className="visual-lightbox" role="dialog" aria-label={expandedVisual.title} onClick={() => setExpandedVisual(null)}>
      <div className="visual-lightbox-inner" onClick={(event) => event.stopPropagation()}>
        <header>
          <strong>{expandedVisual.title}</strong>
          <button type="button" className="icon-button" aria-label="Close preview" onClick={() => setExpandedVisual(null)}><X size={18} /></button>
        </header>
        <img src={expandedVisual.src} alt={expandedVisual.title} />
      </div>
    </div>}
  </div>
}
