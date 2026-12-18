import { useEffect, useRef, useState } from 'react'
import { ChevronDown } from 'lucide-react'
import type { QueueState, Stage, Status } from './api'

/** Популярные русскоязычные студии озвучки One Piece для выпадающего списка. */
export const POPULAR_DUB_STUDIOS = [
  'AniLibria',
  'Опурус',
  'Студийная Банда',
  '2x2',
  'AniMedia',
  'Shachiburi',
  'AniDUB',
  'Persona99',
  'JAM',
] as const

const CATALOG_ONLY_STUDIOS = new Set(['anidub', 'jam'])

/** Возвращает режим резолвера для студии: авто-загрузка с сайтов/API или каталог/локальный файл. */
export function studioSupportLabel(studio: string): 'авто' | 'каталог/файл' {
  return CATALOG_ONLY_STUDIOS.has(studio.trim().toLowerCase()) ? 'каталог/файл' : 'авто'
}

const CUSTOM_STUDIO_OPTION = '__custom__'

const STAGE_LABELS: Record<string, string> = {
  download: 'Загрузка',
  ingest: 'Импорт',
  match: 'Сверка',
  calibrate: 'Калибровка',
  'build-audio': 'Аудио',
  audio: 'Аудио',
  audit: 'QA',
  qa: 'QA',
  upload: 'TG / Мукс',
}

/** Возвращает правильную форму русского существительного для числа `count`. */
export function pluralRu(count: number, one: string, few: string, many: string): string {
  const abs = Math.abs(Math.trunc(count))
  const mod100 = abs % 100
  const mod10 = abs % 10
  if (mod100 >= 11 && mod100 <= 19) return many
  if (mod10 === 1) return one
  if (mod10 >= 2 && mod10 <= 4) return few
  return many
}

/** Возвращает локализованный статус задачи и цветовой тон бейджа. */
export function statusDisposition(status: Status, queueState: QueueState): { label: string; tone: string } {
  if (queueState === 'Cancelled') return { label: 'Отменено', tone: 'muted' }
  if (status === 'WaitUserTrack') return { label: 'Выбор дорожки', tone: 'warning' }
  if (queueState === 'Paused') return { label: 'На паузе', tone: 'warning' }
  switch (status) {
    case 'Running':
      return { label: 'Выполняется', tone: 'working' }
    case 'AutoApprove':
      return { label: 'Одобрено', tone: 'success' }
    case 'NeedsReview':
      return { label: 'На проверке', tone: 'warning' }
    case 'Failed':
      return { label: 'Ошибка', tone: 'danger' }
    default:
      return { label: 'В очереди', tone: 'muted' }
  }
}

/** Возвращает локализованное название этапа пайплайна без изменения внутреннего ключа. */
export function stageDisplayName(stage: Stage | string): string {
  const normalized = stage.toLowerCase().replaceAll('_', '-')
  return STAGE_LABELS[normalized] ?? stage
}

/** Объединяет предустановленные студии с пользовательскими предпочтениями без дубликатов. */
export function mergeStudioChoices(preferredStudios?: string[]): string[] {
  const seen = new Set<string>(POPULAR_DUB_STUDIOS)
  const extra = (preferredStudios ?? [])
    .map((item) => item.trim())
    .filter((item) => {
      if (!item || seen.has(item)) return false
      seen.add(item)
      return true
    })
  return [...POPULAR_DUB_STUDIOS, ...extra]
}

/** Тёмный выпадающий список студии озвучки с поддержкой произвольного ввода через «Другая...». */
export function StudioSelect({
  label,
  value,
  onChange,
  preferredStudios,
  className = '',
  required = false,
}: {
  label: string
  value: string
  onChange: (next: string) => void
  preferredStudios?: string[]
  className?: string
  required?: boolean
}) {
  const choices = mergeStudioChoices(preferredStudios)
  const matchesPreset = choices.includes(value)
  const [customSelected, setCustomSelected] = useState(() => value.trim() !== '' && !matchesPreset)
  const customInputRef = useRef<HTMLInputElement>(null)
  const showCustomInput = customSelected || (value.trim() !== '' && !matchesPreset)

  useEffect(() => {
    if (customSelected && customInputRef.current) {
      customInputRef.current.focus()
    }
  }, [customSelected])

  return (
    <div className={`studio-select-field ${className}`.trim()}>
      <label>
        {label}
        <span className="select-wrap">
          <select
            value={showCustomInput ? CUSTOM_STUDIO_OPTION : value}
            onChange={(event) => {
              const selected = event.target.value
              if (selected === CUSTOM_STUDIO_OPTION) {
                setCustomSelected(true)
                if (matchesPreset) onChange('')
              } else {
                setCustomSelected(false)
                onChange(selected)
              }
            }}
          >
            {choices.map((name) => (
              <option key={name} value={name}>
                {name} ({studioSupportLabel(name)})
              </option>
            ))}
            <option value={CUSTOM_STUDIO_OPTION}>Другая... (каталог/файл)</option>
          </select>
          <ChevronDown size={15} />
        </span>
      </label>
      {showCustomInput && (
        <input
          ref={customInputRef}
          type="text"
          className="studio-custom-input"
          required={required}
          value={value}
          placeholder="Название студии..."
          aria-label="Своя студия озвучки"
          onChange={(event) => onChange(event.target.value)}
        />
      )}
    </div>
  )
}
