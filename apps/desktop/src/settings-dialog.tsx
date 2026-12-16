import { useEffect, useRef, useState, type FormEvent } from 'react'
import { CheckCircle2, Cpu, FolderOpen, RotateCcw, Save, Settings as SettingsIcon, Sparkles, TriangleAlert, Volume2, X } from 'lucide-react'
import { api, native, type AppSettings, type RuntimeDiagnostics } from './api'

export const DEFAULT_APP_SETTINGS: AppSettings = {
  jobs_dir: 'jobs',
  cache_dir: 'cache',
  export_library_dir: null,
  models_dir: 'models',
  ffmpeg_path: '',
  ffprobe_path: '',
  auto_clean_cache_on_approve: true,
  generate_telegram_mp4: true,
  libmpv_path: null,
  inference_device: 'auto',
  render_threads: 0,
  pcm_cache_max_mb: 4096,
  default_ducking_db: -11.0,
  enable_self_healing: true,
  max_auto_stretch: 1.13,
  max_l_cut_ms: 450,
  auto_approve_min_score: 85.0,
  preferred_studios: ['AniLibria', 'AniMedia', 'Shachiburi'],
}

function StatusPill({ ok, label, detail }: { ok: boolean; label: string; detail: string }) {
  return (
    <div className={`diag-pill ${ok ? 'diag-ok' : 'diag-warn'}`} title={detail}>
      {ok ? <CheckCircle2 size={14} /> : <TriangleAlert size={14} />}
      <div>
        <strong>{label}</strong>
        <span>{detail}</span>
      </div>
    </div>
  )
}

export function SettingsDialog({
  initial,
  onSaved,
  onClose,
}: {
  initial: AppSettings
  onSaved: (next: AppSettings) => void
  onClose: () => void
}) {
  const dialog = useRef<HTMLDialogElement>(null)
  const [form, setForm] = useState<AppSettings>(() => ({
    ...initial,
    preferred_studios: [...initial.preferred_studios],
  }))
  const [studiosText, setStudiosText] = useState(() => initial.preferred_studios.join(', '))
  const [diag, setDiag] = useState<RuntimeDiagnostics | null>(null)
  const [probing, setProbing] = useState(false)
  const [saving, setSaving] = useState(false)
  const [error, setError] = useState('')
  const [notice, setNotice] = useState('')

  useEffect(() => {
    const element = dialog.current
    element?.showModal()
    void runProbe(initial)
    return () => element?.close()
  }, [initial])

  async function runProbe(candidate: AppSettings) {
    setProbing(true)
    setError('')
    try {
      const report = await api.detectRuntimePaths(candidate)
      setDiag(report)
      setForm((current) => ({
        ...current,
        ffmpeg_path: current.ffmpeg_path || report.suggested_ffmpeg_path,
        ffprobe_path: current.ffprobe_path || report.suggested_ffprobe_path,
        models_dir: current.models_dir || report.suggested_models_dir,
      }))
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : String(cause))
    } finally {
      setProbing(false)
    }
  }

  async function browse(
    kind: 'file' | 'directory',
    title: string,
    apply: (picked: string) => void,
  ) {
    if (!native) return
    try {
      const picked = await api.pickDirectoryOrFile(kind, title)
      if (picked) apply(picked)
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : String(cause))
    }
  }

  function buildPayload(): AppSettings {
    const studios = studiosText
      .split(',')
      .map((item) => item.trim())
      .filter(Boolean)
    return {
      ...form,
      export_library_dir: form.export_library_dir?.trim() || null,
      libmpv_path: form.libmpv_path?.trim() || null,
      preferred_studios: studios.length ? studios : [...DEFAULT_APP_SETTINGS.preferred_studios],
    }
  }

  async function handleSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()
    setSaving(true)
    setError('')
    setNotice('')
    try {
      const saved = await api.saveAppSettings(buildPayload())
      onSaved(saved)
      onClose()
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : String(cause))
    } finally {
      setSaving(false)
    }
  }

  function handleReset() {
    setForm({
      ...DEFAULT_APP_SETTINGS,
      preferred_studios: [...DEFAULT_APP_SETTINGS.preferred_studios],
    })
    setStudiosText(DEFAULT_APP_SETTINGS.preferred_studios.join(', '))
    setNotice('Reset form to default values (click Save to apply).')
    void runProbe(DEFAULT_APP_SETTINGS)
  }

  return (
    <dialog
      ref={dialog}
      onCancel={(event) => {
        event.preventDefault()
        onClose()
      }}
      aria-labelledby="settings-dialog-title"
      className="dialog settings-dialog"
    >
      <div className="dialog-heading">
        <div className="dialog-icon"><SettingsIcon size={20} /></div>
        <div>
          <h2 id="settings-dialog-title">Workspace & Engine Settings</h2>
          {diag && (
            <p className="settings-subtitle">
              {diag.portable_mode ? 'Portable config: ' : 'Config file: '}
              <code>{diag.settings_path}</code>
            </p>
          )}
        </div>
        <button type="button" className="icon-button" onClick={onClose} aria-label="Close settings">
          <X size={19} />
        </button>
      </div>

      <form onSubmit={handleSubmit} className="settings-form">
        <div className="settings-scroll">
          <section className="settings-section">
            <header className="settings-section-head">
              <FolderOpen size={15} />
              <h3>Paths &amp; Library</h3>
            </header>
            <div className="settings-grid">
              <label className="settings-field">
                <span>Jobs directory</span>
                <div className="path-input-row">
                  <input
                    value={form.jobs_dir}
                    onChange={(e) => setForm({ ...form, jobs_dir: e.target.value })}
                    placeholder="jobs"
                  />
                  <button
                    type="button"
                    className="secondary-button"
                    disabled={!native}
                    onClick={() => void browse('directory', 'Select Jobs Directory', (p) => setForm((c) => ({ ...c, jobs_dir: p })))}
                  >
                    Browse
                  </button>
                </div>
              </label>

              <label className="settings-field">
                <span>Cache directory</span>
                <div className="path-input-row">
                  <input
                    value={form.cache_dir}
                    onChange={(e) => setForm({ ...form, cache_dir: e.target.value })}
                    placeholder="cache"
                  />
                  <button
                    type="button"
                    className="secondary-button"
                    disabled={!native}
                    onClick={() => void browse('directory', 'Select Cache Directory', (p) => setForm((c) => ({ ...c, cache_dir: p })))}
                  >
                    Browse
                  </button>
                </div>
              </label>

              <label className="settings-field">
                <span>Clean Export Library folder (AutoApprove episodes)</span>
                <div className="path-input-row">
                  <input
                    value={form.export_library_dir ?? ''}
                    onChange={(e) => setForm({ ...form, export_library_dir: e.target.value })}
                    placeholder="Optional — leave blank to keep inside jobs/"
                  />
                  <button
                    type="button"
                    className="secondary-button"
                    disabled={!native}
                    onClick={() => void browse('directory', 'Select Export Library Folder', (p) => setForm((c) => ({ ...c, export_library_dir: p })))}
                  >
                    Browse
                  </button>
                </div>
              </label>

              <label className="settings-field">
                <span>AI Models directory (Whisper &amp; Kim_Vocal_2)</span>
                <div className="path-input-row">
                  <input
                    value={form.models_dir}
                    onChange={(e) => setForm({ ...form, models_dir: e.target.value })}
                    placeholder="models"
                  />
                  <button
                    type="button"
                    className="secondary-button"
                    disabled={!native}
                    onClick={() => void browse('directory', 'Select Models Directory', (p) => setForm((c) => ({ ...c, models_dir: p })))}
                  >
                    Browse
                  </button>
                </div>
              </label>

              <label className="settings-field">
                <span>FFmpeg binary path</span>
                <div className="path-input-row">
                  <input
                    value={form.ffmpeg_path}
                    onChange={(e) => setForm({ ...form, ffmpeg_path: e.target.value })}
                    placeholder="Auto-detect from PATH or app folder"
                  />
                  <button
                    type="button"
                    className="secondary-button"
                    disabled={!native}
                    onClick={() => void browse('file', 'Select ffmpeg executable', (p) => setForm((c) => ({ ...c, ffmpeg_path: p })))}
                  >
                    Browse
                  </button>
                </div>
              </label>

              <label className="settings-field">
                <span>FFprobe binary path</span>
                <div className="path-input-row">
                  <input
                    value={form.ffprobe_path}
                    onChange={(e) => setForm({ ...form, ffprobe_path: e.target.value })}
                    placeholder="Auto-detect from PATH or app folder"
                  />
                  <button
                    type="button"
                    className="secondary-button"
                    disabled={!native}
                    onClick={() => void browse('file', 'Select ffprobe executable', (p) => setForm((c) => ({ ...c, ffprobe_path: p })))}
                  >
                    Browse
                  </button>
                </div>
              </label>

              <label className="settings-field">
                <span>libmpv DLL path (optional native player)</span>
                <div className="path-input-row">
                  <input
                    value={form.libmpv_path ?? ''}
                    onChange={(e) => setForm({ ...form, libmpv_path: e.target.value })}
                    placeholder="Auto-detect libmpv-2.dll or WebView2 fallback"
                  />
                  <button
                    type="button"
                    className="secondary-button"
                    disabled={!native}
                    onClick={() => void browse('file', 'Select libmpv-2.dll', (p) => setForm((c) => ({ ...c, libmpv_path: p })))}
                  >
                    Browse
                  </button>
                </div>
              </label>
            </div>

            <label className="settings-toggle">
              <input
                type="checkbox"
                checked={form.auto_clean_cache_on_approve}
                onChange={(e) => setForm({ ...form, auto_clean_cache_on_approve: e.target.checked })}
              />
              <span>Auto-clean temporary vocal stems and intermediate files when an episode reaches AutoApprove</span>
            </label>

            <label className="settings-toggle">
              <input
                type="checkbox"
                checked={form.generate_telegram_mp4}
                onChange={(e) => setForm({ ...form, generate_telegram_mp4: e.target.checked })}
              />
              <span>Also generate lossless copy telegram.mp4 alongside final.mkv</span>
            </label>
          </section>

          <section className="settings-section">
            <header className="settings-section-head">
              <Cpu size={15} />
              <h3>Hardware &amp; Runtime Diagnostics</h3>
              <button
                type="button"
                className="secondary-button settings-probe-btn"
                disabled={probing}
                onClick={() => void runProbe(buildPayload())}
              >
                <Sparkles size={14} />
                {probing ? 'Testing…' : 'Test & Auto-Detect'}
              </button>
            </header>

            <div className="settings-grid settings-grid-3">
              <label className="settings-field">
                <span>Inference device</span>
                <select
                  value={form.inference_device}
                  onChange={(e) =>
                    setForm({
                      ...form,
                      inference_device: e.target.value as AppSettings['inference_device'],
                    })
                  }
                >
                  <option value="auto">Auto (CUDA → DirectML → CPU)</option>
                  <option value="cuda">CUDA (NVIDIA GPU)</option>
                  <option value="directml">DirectML (Windows GPU)</option>
                  <option value="cpu">CPU only</option>
                </select>
              </label>

              <label className="settings-field">
                <span>Render threads (0 = auto)</span>
                <input
                  type="number"
                  min={0}
                  max={64}
                  value={form.render_threads}
                  onChange={(e) => setForm({ ...form, render_threads: Math.max(0, Number(e.target.value) || 0) })}
                />
              </label>

              <label className="settings-field">
                <span>PCM cache budget (MB)</span>
                <input
                  type="number"
                  min={256}
                  max={65536}
                  step={256}
                  value={form.pcm_cache_max_mb}
                  onChange={(e) =>
                    setForm({ ...form, pcm_cache_max_mb: Math.max(256, Number(e.target.value) || 4096) })
                  }
                />
              </label>
            </div>

            {diag && (
              <div className="diag-grid">
                <StatusPill ok={diag.ffmpeg.ok} label="FFmpeg" detail={diag.ffmpeg.detail} />
                <StatusPill ok={diag.kim_vocal_2.ok} label="Kim_Vocal_2.onnx" detail={diag.kim_vocal_2.detail} />
                <StatusPill ok={diag.whisper_model.ok} label="Whisper model" detail={diag.whisper_model.detail} />
                <StatusPill
                  ok={!diag.inference_provider.resolved.includes('CPU') || form.inference_device === 'cpu'}
                  label={`Inference: ${diag.inference_provider.resolved}`}
                  detail={`Selected: ${diag.inference_provider.selected} · Last active: ${diag.inference_provider.active}`}
                />
              </div>
            )}
          </section>

          <section className="settings-section">
            <header className="settings-section-head">
              <Volume2 size={15} />
              <h3>Audio &amp; Self-Healing</h3>
            </header>

            <div className="settings-grid">
              <label className="settings-field">
                <span>Default JP ducking ({form.default_ducking_db.toFixed(1)} dB)</span>
                <input
                  type="range"
                  min={-30}
                  max={0}
                  step={0.5}
                  value={form.default_ducking_db}
                  onChange={(e) => setForm({ ...form, default_ducking_db: Number(e.target.value) })}
                />
              </label>

              <label className="settings-field">
                <span>AutoApprove minimum QA score ({Math.round(form.auto_approve_min_score)})</span>
                <input
                  type="range"
                  min={50}
                  max={100}
                  step={1}
                  value={form.auto_approve_min_score}
                  onChange={(e) => setForm({ ...form, auto_approve_min_score: Number(e.target.value) })}
                />
              </label>

              <label className="settings-field">
                <span>Max Auto-Rate-Stretch ({form.max_auto_stretch.toFixed(2)}x)</span>
                <input
                  type="range"
                  min={1.04}
                  max={1.25}
                  step={0.01}
                  value={form.max_auto_stretch}
                  onChange={(e) => setForm({ ...form, max_auto_stretch: Number(e.target.value) })}
                />
              </label>

              <label className="settings-field">
                <span>Max L-Cut vocal tail (ms)</span>
                <input
                  type="number"
                  min={0}
                  max={2000}
                  step={25}
                  value={form.max_l_cut_ms}
                  onChange={(e) =>
                    setForm({ ...form, max_l_cut_ms: Math.max(0, Math.min(2000, Number(e.target.value) || 0)) })
                  }
                />
              </label>
            </div>

            <label className="settings-toggle">
              <input
                type="checkbox"
                checked={form.enable_self_healing}
                onChange={(e) => setForm({ ...form, enable_self_healing: e.target.checked })}
              />
              <span>Enable closed-loop autonomous speech-cut self-healing pass after audit</span>
            </label>
          </section>

          <section className="settings-section">
            <header className="settings-section-head">
              <h3>Dubbing Defaults</h3>
            </header>
            <label className="settings-field">
              <span>Preferred studios (comma-separated, first entry is default)</span>
              <input
                value={studiosText}
                onChange={(e) => setStudiosText(e.target.value)}
                placeholder="AniLibria, AniMedia, Shachiburi"
              />
            </label>
          </section>
        </div>

        {error && <p className="dialog-error" role="alert">{error}</p>}
        {notice && <p className="settings-notice">{notice}</p>}

        <div className="dialog-footer settings-footer">
          <button type="button" className="secondary-button" disabled={saving} onClick={handleReset}>
            <RotateCcw size={14} />
            Reset to Defaults
          </button>
          <div className="settings-footer-right">
            <button type="button" className="secondary-button" disabled={saving} onClick={onClose}>
              Cancel
            </button>
            <button type="submit" className="primary-button" disabled={saving}>
              <Save size={15} />
              {saving ? 'Saving…' : 'Save'}
            </button>
          </div>
        </div>
      </form>
    </dialog>
  )
}
