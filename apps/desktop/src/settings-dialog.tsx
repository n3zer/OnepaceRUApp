import { useEffect, useRef, useState, type FormEvent } from 'react'
import { CheckCircle2, ChevronDown, Cpu, FolderOpen, RotateCcw, Save, Settings as SettingsIcon, Sparkles, TriangleAlert, Volume2, X } from 'lucide-react'
import { api, native, audioLevelingHelp, audioLevelingOptions, audioLevelingTitle, type AudioLeveling, type AppSettings, type RuntimeDiagnostics } from './api'
import { POPULAR_DUB_STUDIOS } from './ui-locale'

export const DEFAULT_APP_SETTINGS: AppSettings = {
  jobs_dir: 'jobs',
  audio_leveling: 'gentle',
  cache_dir: 'cache',
  output_dir: 'output',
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
  preferred_studios: [...POPULAR_DUB_STUDIOS],
  donor_cache_dir: 'cache/donors',
  donor_catalog_url: null,
  allow_studio_fallback: false,
  default_donor_url_templates: {},
  donor_user_agent: null,
  donor_cookie: null,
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
    default_donor_url_templates: { ...(initial.default_donor_url_templates ?? {}) },
  }))
  const [studiosText, setStudiosText] = useState(() => initial.preferred_studios.join(', '))
  const [templatesText, setTemplatesText] = useState(() =>
    Object.entries(initial.default_donor_url_templates ?? {})
      .map(([k, v]) => `${k}=${v}`)
      .join('\n'),
  )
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
    const templates: Record<string, string> = {}
    for (const line of templatesText.split('\n')) {
      const idx = line.indexOf('=')
      if (idx <= 0) continue
      const studioKey = line.slice(0, idx).trim()
      const tplVal = line.slice(idx + 1).trim()
      if (studioKey && tplVal) templates[studioKey] = tplVal
    }
    return {
      ...form,
      export_library_dir: form.export_library_dir?.trim() || null,
      libmpv_path: form.libmpv_path?.trim() || null,
      donor_cache_dir: form.donor_cache_dir?.trim() || 'cache/donors',
      donor_catalog_url: form.donor_catalog_url?.trim() || null,
      donor_user_agent: form.donor_user_agent?.trim() || null,
      donor_cookie: form.donor_cookie?.trim() || null,
      default_donor_url_templates: templates,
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
      default_donor_url_templates: {},
    })
    setStudiosText(DEFAULT_APP_SETTINGS.preferred_studios.join(', '))
    setTemplatesText('')
    setNotice('Значения сброшены к стандартным (нажмите «Сохранить» для применения).')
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
          <h2 id="settings-dialog-title">Настройки среды и движка</h2>
          {diag && (
            <p className="settings-subtitle">
              {diag.portable_mode ? 'Портативный конфиг: ' : 'Файл настроек: '}
              <code>{diag.settings_path}</code>
            </p>
          )}
        </div>
        <button type="button" className="icon-button" onClick={onClose} aria-label="Закрыть настройки">
          <X size={19} />
        </button>
      </div>

      <form onSubmit={handleSubmit} className="settings-form">
        <div className="settings-scroll">
          <section className="settings-section">
            <header className="settings-section-head">
              <FolderOpen size={15} />
              <h3>Пути и библиотека</h3>
            </header>
            <div className="settings-grid">
              <label className="settings-field">
                <span>Папка задач</span>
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
                    onClick={() => void browse('directory', 'Выберите папку задач', (p) => setForm((c) => ({ ...c, jobs_dir: p })))}
                  >
                    Обзор
                  </button>
                </div>
              </label>

              <label className="settings-field">
                <span>Папка кэша</span>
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
                    onClick={() => void browse('directory', 'Выберите папку кэша', (p) => setForm((c) => ({ ...c, cache_dir: p })))}
                  >
                    Обзор
                  </button>
                </div>
              </label>

              <label className="settings-field">
                <span>Папка кэша доноров</span>
                <div className="path-input-row">
                  <input
                    value={form.donor_cache_dir}
                    onChange={(e) => setForm({ ...form, donor_cache_dir: e.target.value })}
                    placeholder="cache/donors"
                  />
                  <button
                    type="button"
                    className="secondary-button"
                    disabled={!native}
                    onClick={() => void browse('directory', 'Выберите папку кэша доноров', (p) => setForm((c) => ({ ...c, donor_cache_dir: p })))}
                  >
                    Обзор
                  </button>
                </div>
              </label>

              <label className="settings-field">
                <span>Папка вывода (ссылки по аркам и сериям)</span>
                <div className="path-input-row">
                  <input
                    value={form.output_dir}
                    onChange={(e) => setForm({ ...form, output_dir: e.target.value })}
                    placeholder="output"
                  />
                  <button
                    type="button"
                    className="secondary-button"
                    disabled={!native}
                    onClick={() => void browse('directory', 'Выберите папку вывода', (p) => setForm((c) => ({ ...c, output_dir: p })))}
                  >
                    Обзор
                  </button>
                </div>
              </label>

              <label className="settings-field">
                <span>Папка чистового экспорта (для AutoApprove)</span>
                <div className="path-input-row">
                  <input
                    value={form.export_library_dir ?? ''}
                    onChange={(e) => setForm({ ...form, export_library_dir: e.target.value })}
                    placeholder="Необязательно — оставьте пустым для хранения в jobs/"
                  />
                  <button
                    type="button"
                    className="secondary-button"
                    disabled={!native}
                    onClick={() => void browse('directory', 'Выберите папку чистового экспорта', (p) => setForm((c) => ({ ...c, export_library_dir: p })))}
                  >
                    Обзор
                  </button>
                </div>
              </label>

              <label className="settings-field">
                <span>Папка ИИ-моделей (Whisper и Kim_Vocal_2)</span>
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
                    onClick={() => void browse('directory', 'Выберите папку моделей', (p) => setForm((c) => ({ ...c, models_dir: p })))}
                  >
                    Обзор
                  </button>
                </div>
              </label>

              <label className="settings-field">
                <span>Путь к FFmpeg</span>
                <div className="path-input-row">
                  <input
                    value={form.ffmpeg_path}
                    onChange={(e) => setForm({ ...form, ffmpeg_path: e.target.value })}
                    placeholder="Автопоиск в PATH или папке приложения"
                  />
                  <button
                    type="button"
                    className="secondary-button"
                    disabled={!native}
                    onClick={() => void browse('file', 'Выберите исполняемый файл ffmpeg', (p) => setForm((c) => ({ ...c, ffmpeg_path: p })))}
                  >
                    Обзор
                  </button>
                </div>
              </label>

              <label className="settings-field">
                <span>Путь к FFprobe</span>
                <div className="path-input-row">
                  <input
                    value={form.ffprobe_path}
                    onChange={(e) => setForm({ ...form, ffprobe_path: e.target.value })}
                    placeholder="Автопоиск в PATH или папке приложения"
                  />
                  <button
                    type="button"
                    className="secondary-button"
                    disabled={!native}
                    onClick={() => void browse('file', 'Выберите исполняемый файл ffprobe', (p) => setForm((c) => ({ ...c, ffprobe_path: p })))}
                  >
                    Обзор
                  </button>
                </div>
              </label>

              <label className="settings-field">
                <span>Путь к libmpv DLL (встроенный плеер)</span>
                <div className="path-input-row">
                  <input
                    value={form.libmpv_path ?? ''}
                    onChange={(e) => setForm({ ...form, libmpv_path: e.target.value })}
                    placeholder="Автопоиск libmpv-2.dll или резервный WebView2"
                  />
                  <button
                    type="button"
                    className="secondary-button"
                    disabled={!native}
                    onClick={() => void browse('file', 'Выберите файл libmpv-2.dll', (p) => setForm((c) => ({ ...c, libmpv_path: p })))}
                  >
                    Обзор
                  </button>
                </div>
              </label>
            </div>

            <label className="settings-field" title={audioLevelingHelp}>
              <span>{audioLevelingTitle}</span>
              <select value={form.audio_leveling} onChange={(event) => setForm({ ...form, audio_leveling: event.currentTarget.value as AudioLeveling })}>
                {Object.entries(audioLevelingOptions).map(([value, label]) => <option key={value} value={value}>{label}</option>)}
              </select>
            </label>
            <label className="settings-toggle">
              <input
                type="checkbox"
                checked={form.auto_clean_cache_on_approve}
                onChange={(e) => setForm({ ...form, auto_clean_cache_on_approve: e.target.checked })}
              />
              <span>Автоматически очищать временные вокальные дорожки и промежуточные файлы при AutoApprove</span>
            </label>

            <label className="settings-toggle">
              <input
                type="checkbox"
                checked={form.generate_telegram_mp4}
                onChange={(e) => setForm({ ...form, generate_telegram_mp4: e.target.checked })}
              />
              <span>Также создавать копию telegram.mp4 без перекодирования рядом с final.mkv</span>
            </label>
          </section>

          <section className="settings-section">
            <header className="settings-section-head">
              <Cpu size={15} />
              <h3>Оборудование и диагностика</h3>
              <button
                type="button"
                className="secondary-button settings-probe-btn"
                disabled={probing}
                onClick={() => void runProbe(buildPayload())}
              >
                <Sparkles size={14} />
                {probing ? 'Проверка…' : 'Проверить и найти'}
              </button>
            </header>

            <div className="settings-grid settings-grid-3">
              <label className="settings-field">
                <span>Устройство инференса</span>
                <span className="select-wrap">
                  <select
                    value={form.inference_device}
                    onChange={(e) =>
                      setForm({
                        ...form,
                        inference_device: e.target.value as AppSettings['inference_device'],
                      })
                    }
                  >
                    <option value="auto">Авто (CUDA → DirectML → CPU)</option>
                    <option value="cuda">CUDA (видеокарта NVIDIA)</option>
                    <option value="directml">DirectML (GPU Windows)</option>
                    <option value="cpu">Только CPU</option>
                  </select>
                  <ChevronDown size={15} />
                </span>
              </label>

              <label className="settings-field">
                <span>Потоки рендера (0 = авто)</span>
                <input
                  type="number"
                  min={0}
                  max={64}
                  value={form.render_threads}
                  onChange={(e) => setForm({ ...form, render_threads: Math.max(0, Number(e.target.value) || 0) })}
                />
              </label>

              <label className="settings-field">
                <span>Лимит кэша PCM (МБ)</span>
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
                <StatusPill ok={diag.whisper_model.ok} label="Модель Whisper" detail={diag.whisper_model.detail} />
                <StatusPill
                  ok={!diag.inference_provider.resolved.includes('CPU') || form.inference_device === 'cpu'}
                  label={`Инференс: ${diag.inference_provider.resolved}`}
                  detail={`Выбрано: ${diag.inference_provider.selected} · Активно: ${diag.inference_provider.active}`}
                />
              </div>
            )}
          </section>

          <section className="settings-section">
            <header className="settings-section-head">
              <Volume2 size={15} />
              <h3>Аудио и автокоррекция</h3>
            </header>

            <div className="settings-grid">
              <label className="settings-field">
                <span>Приглушение JP по умолчанию ({form.default_ducking_db.toFixed(1)} дБ)</span>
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
                <span>Мин. оценка QA для AutoApprove ({Math.round(form.auto_approve_min_score)})</span>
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
                <span>Макс. авто-растяжение темпа ({form.max_auto_stretch.toFixed(2)}x)</span>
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
                <span>Макс. L-Cut хвост вокала (мс)</span>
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
              <span>Включить автоматическое исправление речевых склеек после QA-аудита</span>
            </label>
          </section>

          <section className="settings-section">
            <header className="settings-section-head">
              <h3>Настройки озвучки и доноров</h3>
            </header>
            <div className="settings-grid">
              <label className="settings-field">
                <span>URL каталога доноров (JSON или локальный путь)</span>
                <input
                  value={form.donor_catalog_url ?? ''}
                  onChange={(e) => setForm({ ...form, donor_catalog_url: e.target.value })}
                  placeholder="https://…/donor_catalog.json или путь к donor_catalog.json"
                />
              </label>
              <label className="settings-field">
                <span>Предпочитаемые студии (через запятую, первая по умолчанию)</span>
                <input
                  value={studiosText}
                  onChange={(e) => setStudiosText(e.target.value)}
                  placeholder="AniLibria, Опурус, Студийная Банда"
                />
              </label>
              <label className="settings-field">
                <span>User-Agent для сайтов (необяз.)</span>
                <input
                  value={form.donor_user_agent ?? ''}
                  onChange={(e) => setForm({ ...form, donor_user_agent: e.target.value })}
                  placeholder="По умолчанию используется браузерный Chrome User-Agent"
                />
              </label>
              <label className="settings-field">
                <span>Cookie для защищённых сайтов (необяз.)</span>
                <input
                  value={form.donor_cookie ?? ''}
                  onChange={(e) => setForm({ ...form, donor_cookie: e.target.value })}
                  placeholder="cf_clearance=…; session=…"
                />
              </label>
            </div>
            <label className="settings-field">
              <span>Шаблоны URL по умолчанию для студий (по строке: Студия=https://…/{'{ep:03d}'}.mp4)</span>
              <textarea
                rows={2}
                value={templatesText}
                onChange={(e) => setTemplatesText(e.target.value)}
                placeholder={'Shachiburi=https://cdn.example/shachiburi/ep_{ep:03d}.mkv\nAniDUB=https://cdn.example/anidub/{ep}.mp4'}
              />
            </label>
            <label className="settings-toggle">
              <input
                type="checkbox"
                checked={form.allow_studio_fallback}
                onChange={(e) => setForm({ ...form, allow_studio_fallback: e.target.checked })}
              />
              <span>Использовать резервную студию из списка выше, если у выбранной нет источника для серии</span>
            </label>
          </section>
        </div>

        {error && <p className="dialog-error" role="alert">{error}</p>}
        {notice && <p className="settings-notice">{notice}</p>}

        <div className="dialog-footer settings-footer">
          <button type="button" className="secondary-button" disabled={saving} onClick={handleReset}>
            <RotateCcw size={14} />
            Сбросить по умолчанию
          </button>
          <div className="settings-footer-right">
            <button type="button" className="secondary-button" disabled={saving} onClick={onClose}>
              Отмена
            </button>
            <button type="submit" className="primary-button" disabled={saving}>
              <Save size={15} />
              {saving ? 'Сохранение…' : 'Сохранить'}
            </button>
          </div>
        </div>
      </form>
    </dialog>
  )
}
