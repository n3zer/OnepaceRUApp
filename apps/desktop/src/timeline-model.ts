import type { EdlSegment } from './api'

export const MIN_TEMPO = 0.85
export const MAX_TEMPO = 1.25
export const WARN_SPEED = 1.1
export const DEFAULT_DUCKING_DB = -11

export type MatchSegment = Extract<EdlSegment, { kind: 'Match' }>

/** A segment plus a stable UI identity so React keeps pointer capture while gaps are added or removed. */
export interface Item {
  uid: number
  seg: EdlSegment
}

let counter = 1
export const newUid = () => counter++
export const toItems = (segments: EdlSegment[]): Item[] => segments.map((seg) => ({ uid: newUid(), seg }))
export const toSegments = (items: Item[]): EdlSegment[] => items.map((item) => item.seg)

export const clamp = (value: number, low: number, high: number) => Math.min(high, Math.max(low, value))
export const clampTempo = (value: number) => (Number.isFinite(value) ? clamp(value, MIN_TEMPO, MAX_TEMPO) : 1)

export const dstDuration = (seg: EdlSegment) => seg.dst_end_ms - seg.dst_start_ms
export const srcDuration = (seg: EdlSegment) => (seg.kind === 'Match' ? seg.src_end_ms - seg.src_start_ms : 0)

/**
 * Effective playback speed of a RU clip. The backend uses `tempo_factor` when it differs from 1.0 and
 * otherwise the natural source/target ratio of the matched range.
 */
export function speedOf(seg: EdlSegment): number {
  if (seg.kind !== 'Match') return 1
  const tempo = seg.tempo_factor ?? 1
  if (Math.abs(tempo - 1) > 1e-9) return tempo
  const dst = dstDuration(seg)
  return dst > 0 ? srcDuration(seg) / dst : 1
}

export function patchItem(items: Item[], uid: number, change: (seg: EdlSegment) => EdlSegment): Item[] {
  return items.map((item) => (item.uid === uid ? { ...item, seg: change(item.seg) } : item))
}

/** Free space around a clip: it may not overlap the neighbouring matches, but may consume Gap segments. */
export function limits(items: Item[], uid: number, durationMs: number) {
  const index = items.findIndex((item) => item.uid === uid)
  let minStart = 0
  for (let i = index - 1; i >= 0; i -= 1) {
    if (items[i].seg.kind === 'Match') {
      minStart = items[i].seg.dst_end_ms
      break
    }
  }
  let maxEnd = Math.max(durationMs, items.length ? items[items.length - 1].seg.dst_end_ms : 0)
  for (let i = index + 1; i < items.length; i += 1) {
    if (items[i].seg.kind === 'Match') {
      maxEnd = items[i].seg.dst_start_ms
      break
    }
  }
  return { minStart, maxEnd }
}

/** Closes or removes Gap segments so they always fill exactly the space between their neighbours. */
export function reflow(items: Item[]): Item[] {
  const out: Item[] = []
  items.forEach((item, index) => {
    if (item.seg.kind !== 'Gap') {
      out.push(item)
      return
    }
    const previous = out[out.length - 1]
    const next = items[index + 1]
    const start = previous ? previous.seg.dst_end_ms : item.seg.dst_start_ms
    const end = next && next.seg.kind === 'Match' ? next.seg.dst_start_ms : item.seg.dst_end_ms
    if (end <= start) return
    if (previous && previous.seg.kind === 'Gap') {
      out[out.length - 1] = { ...previous, seg: { ...previous.seg, dst_end_ms: end } }
      return
    }
    out.push({ ...item, seg: { ...item.seg, dst_start_ms: start, dst_end_ms: end } })
  })
  return out
}

export type DragMode = 'move' | 'start' | 'end'

/**
 * Edge drags never crop donor audio: the source range is untouched and the clip is sped up or slowed down
 * (`tempo_factor = source duration / target duration`, clamped to 0.85..1.25). Moving keeps the tempo.
 */
export function dragClip(items: Item[], uid: number, mode: DragMode, deltaMs: number, durationMs: number): Item[] {
  const seg = items.find((item) => item.uid === uid)?.seg
  if (!seg || seg.kind !== 'Match') return items
  const source = srcDuration(seg)
  if (source <= 0) return items
  const { minStart, maxEnd } = limits(items, uid, durationMs)
  let start = seg.dst_start_ms
  let end = seg.dst_end_ms
  let tempo = seg.tempo_factor ?? 1

  if (mode === 'move') {
    const length = end - start
    start = clamp(Math.round(start + deltaMs), minStart, Math.max(minStart, maxEnd - length))
    end = start + length
  } else if (mode === 'start') {
    const low = Math.max(minStart, Math.ceil(end - source / MIN_TEMPO))
    const high = Math.floor(end - source / MAX_TEMPO)
    if (low > high) return items
    start = clamp(Math.round(start + deltaMs), low, high)
    tempo = clampTempo(source / (end - start))
  } else {
    const low = Math.ceil(start + source / MAX_TEMPO)
    const high = Math.min(maxEnd, Math.floor(start + source / MIN_TEMPO))
    if (low > high) return items
    end = clamp(Math.round(end + deltaMs), low, high)
    tempo = clampTempo(source / (end - start))
  }
  return reflow(
    patchItem(items, uid, (current) => ({ ...current, dst_start_ms: start, dst_end_ms: end, tempo_factor: tempo })),
  )
}

/** Restores natural 1.00x speed (target duration equals the source duration) where the free space allows. */
export function resetSpeed(items: Item[], uid: number, durationMs: number): Item[] {
  const seg = items.find((item) => item.uid === uid)?.seg
  if (!seg || seg.kind !== 'Match') return items
  const source = srcDuration(seg)
  const { minStart, maxEnd } = limits(items, uid, durationMs)
  let start = seg.dst_start_ms
  let end = start + source
  if (end > maxEnd) {
    end = maxEnd
    start = Math.max(minStart, end - source)
  }
  const length = clamp(end - start, Math.ceil(source / MAX_TEMPO), Math.floor(source / MIN_TEMPO))
  end = start + length
  const tempo = length === source ? 1 : clampTempo(source / length)
  return reflow(
    patchItem(items, uid, (current) => ({ ...current, dst_start_ms: start, dst_end_ms: end, tempo_factor: tempo })),
  )
}

export function convertToGap(items: Item[], uid: number): Item[] {
  return reflow(
    patchItem(items, uid, (seg) => ({
      kind: 'Gap',
      dst_start_ms: seg.dst_start_ms,
      dst_end_ms: seg.dst_end_ms,
      tempo_factor: 1,
      text: seg.text ?? null,
      isolate_vocals: false,
      ducking_db: seg.ducking_db ?? DEFAULT_DUCKING_DB,
    })),
  )
}

/** Turns a Gap into a RU clip that continues the donor timeline of the closest matched neighbour. */
export function convertGapToRu(items: Item[], uid: number): Item[] | null {
  const index = items.findIndex((item) => item.uid === uid)
  const gap = items[index]?.seg
  if (!gap || gap.kind !== 'Gap') return null
  const length = dstDuration(gap)
  let donor: MatchSegment | null = null
  let srcStart = 0
  for (let i = index - 1; i >= 0 && !donor; i -= 1) {
    const seg = items[i].seg
    if (seg.kind === 'Match') {
      donor = seg
      srcStart = seg.src_end_ms
    }
  }
  if (!donor) {
    for (let i = index + 1; i < items.length && !donor; i += 1) {
      const seg = items[i].seg
      if (seg.kind === 'Match') {
        donor = seg
        srcStart = Math.max(0, seg.src_start_ms - length)
      }
    }
  }
  if (!donor) return null
  const source = donor
  const start = srcStart
  return patchItem(items, uid, () => ({
    kind: 'Match',
    donor_file: source.donor_file,
    src_start_ms: start,
    src_end_ms: start + length,
    confidence: 0.5,
    avg_hamming: 0,
    manual_offset_ms: source.manual_offset_ms,
    dst_start_ms: gap.dst_start_ms,
    dst_end_ms: gap.dst_end_ms,
    tempo_factor: 1,
    text: gap.text ?? null,
    isolate_vocals: false,
    ducking_db: gap.ducking_db ?? DEFAULT_DUCKING_DB,
  }))
}
