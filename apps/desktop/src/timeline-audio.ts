import type { AudioLeveling } from './api'

const CORRECTION_INTERVAL = 0.100
const SEEK_THRESHOLD = 0.200
const MAX_RATE_CORRECTION = 0.012
const ATTACK_SECONDS = 0.005

interface LevelingCurve {
  highpassHz: number
  thresholdDb: number
  kneeDb: number
  ratio: number
  attackSec: number
  releaseSec: number
  makeupGain: number
}

function resolveFallbackCurve(desired: AudioLeveling, rendered: AudioLeveling): LevelingCurve | null {
  if (desired === rendered) return null
  if (desired === 'off') {
    return {
      highpassHz: 20,
      thresholdDb: 0,
      kneeDb: 0,
      ratio: 1,
      attackSec: 0.01,
      releaseSec: 0.1,
      makeupGain: rendered === 'strong' ? 0.58 : 0.72,
    }
  }
  if (desired === 'gentle') {
    return {
      highpassHz: 70,
      thresholdDb: -24,
      kneeDb: 18,
      ratio: 3.2,
      attackSec: 0.015,
      releaseSec: 0.18,
      makeupGain: rendered === 'strong' ? 0.82 : 1.45,
    }
  }
  if (rendered === 'gentle') {
    return {
      highpassHz: 80,
      thresholdDb: -20,
      kneeDb: 12,
      ratio: 2.5,
      attackSec: 0.008,
      releaseSec: 0.14,
      makeupGain: 1.28,
    }
  }
  return {
    highpassHz: 80,
    thresholdDb: -28,
    kneeDb: 14,
    ratio: 5.0,
    attackSec: 0.008,
    releaseSec: 0.14,
    makeupGain: 1.85,
  }
}

export class WebAudioLeveler {
  private readonly input: GainNode
  readonly output: GainNode
  private readonly highpass: BiquadFilterNode
  private readonly compressor: DynamicsCompressorNode
  private readonly makeup: GainNode
  private readonly limiter: DynamicsCompressorNode
  private active = false

  constructor(private readonly context: AudioContext) {
    this.input = context.createGain()
    this.output = context.createGain()
    this.highpass = context.createBiquadFilter()
    this.highpass.type = 'highpass'
    this.highpass.frequency.value = 70
    this.compressor = context.createDynamicsCompressor()
    this.makeup = context.createGain()
    this.limiter = context.createDynamicsCompressor()
    this.limiter.threshold.value = -1.6
    this.limiter.knee.value = 0
    this.limiter.ratio.value = 20
    this.limiter.attack.value = 0.003
    this.limiter.release.value = 0.05

    this.input.connect(this.output)
  }

  get entry(): AudioNode {
    return this.input
  }

  update(desired: AudioLeveling, rendered: AudioLeveling) {
    const curve = resolveFallbackCurve(desired, rendered)
    const now = this.context.currentTime
    if (!curve) {
      if (this.active) {
        this.input.disconnect()
        this.makeup.disconnect()
        this.limiter.disconnect()
        this.input.connect(this.output)
        this.active = false
      }
      return
    }
    this.highpass.frequency.setTargetAtTime(curve.highpassHz, now, 0.01)
    this.compressor.threshold.setTargetAtTime(curve.thresholdDb, now, 0.01)
    this.compressor.knee.setTargetAtTime(curve.kneeDb, now, 0.01)
    this.compressor.ratio.setTargetAtTime(curve.ratio, now, 0.01)
    this.compressor.attack.setTargetAtTime(curve.attackSec, now, 0.01)
    this.compressor.release.setTargetAtTime(curve.releaseSec, now, 0.01)
    this.makeup.gain.setTargetAtTime(curve.makeupGain, now, 0.015)

    if (!this.active) {
      this.input.disconnect()
      this.input.connect(this.highpass)
      this.highpass.connect(this.compressor)
      this.compressor.connect(this.makeup)
      this.makeup.connect(this.limiter)
      this.limiter.connect(this.output)
      this.active = true
    }
  }

  dispose() {
    this.input.disconnect()
    this.highpass.disconnect()
    this.compressor.disconnect()
    this.makeup.disconnect()
    this.limiter.disconnect()
    this.output.disconnect()
  }
}

export class TimelineAudio {
  private context: AudioContext | null = null
  private leveler: WebAudioLeveler | null = null
  private gain: GainNode | null = null
  private source: AudioBufferSourceNode | null = null
  private buffer: AudioBuffer | null = null
  private position = 0
  private positionTime = 0
  private rate = 1
  private transportSpeed = 1
  private phaseError = 0
  private missedClockSamples = 0
  private volume = -1
  private desiredLeveling: AudioLeveling = 'off'
  private renderedLeveling: AudioLeveling = 'off'

  async decode(bytes: ArrayBuffer) {
    if (!this.context) {
      this.context = new AudioContext({ latencyHint: 'interactive' })
      this.leveler = new WebAudioLeveler(this.context)
      this.gain = this.context.createGain()
      this.leveler.output.connect(this.gain)
      this.gain.connect(this.context.destination)
      this.leveler.update(this.desiredLeveling, this.renderedLeveling)
    }
    return this.context.decodeAudioData(bytes)
  }

  setFallbackLeveling(desired: AudioLeveling, rendered: AudioLeveling) {
    this.desiredLeveling = desired
    this.renderedLeveling = rendered
    this.leveler?.update(desired, rendered)
  }

  resume() {
    if (this.context?.state === 'suspended') void this.context.resume().catch(() => {})
  }

  get running() {
    return this.context?.state === 'running'
  }

  play(buffer: AudioBuffer, offset: number, speed: number, volume: number) {
    const context = this.context
    const gain = this.gain
    const leveler = this.leveler
    if (!context || !gain || !leveler || context.state !== 'running' || offset < 0 || offset >= buffer.duration) {
      this.stop()
      return false
    }
    const now = context.currentTime
    // The output timestamp advances at a different cadence from rAF and the
    // render quantum. Using its per-frame delta to seek makes audible gaps.
    const outputLatency = context.baseLatency + (context.outputLatency || 0)
    const target = offset + outputLatency * speed
    if (this.source && this.buffer === buffer) {
      if (volume !== this.volume) {
        gain.gain.cancelScheduledValues(now)
        gain.gain.setTargetAtTime(volume, now, ATTACK_SECONDS)
        this.volume = volume
      }
      const elapsed = now - this.positionTime
      if (elapsed < CORRECTION_INTERVAL && speed === this.transportSpeed) return true
      this.position += elapsed * this.rate
      this.positionTime = now
      const error = target - this.position
      this.missedClockSamples = Math.abs(error) > SEEK_THRESHOLD ? this.missedClockSamples + 1 : 0
      if (this.missedClockSamples < 2) {
        this.phaseError += 0.25 * (error - this.phaseError)
        this.transportSpeed = speed
        const correction = Math.max(-MAX_RATE_CORRECTION, Math.min(MAX_RATE_CORRECTION, this.phaseError * 0.5))
        this.rate = speed * (1 + correction)
        this.source.playbackRate.setValueAtTime(this.rate, now)
        return true
      }
    }
    if (target >= buffer.duration) return false
    this.stop()
    const source = context.createBufferSource()
    source.buffer = buffer
    source.playbackRate.value = speed
    source.connect(leveler.entry)
    source.onended = () => {
      if (this.source === source) this.stop()
    }
    gain.gain.cancelScheduledValues(now)
    gain.gain.setValueAtTime(0, now)
    gain.gain.linearRampToValueAtTime(volume, now + ATTACK_SECONDS)
    source.start(now, target)
    this.position = target
    this.positionTime = now
    this.rate = speed
    this.transportSpeed = speed
    this.phaseError = 0
    this.missedClockSamples = 0
    this.volume = volume
    this.source = source
    this.buffer = buffer
    return true
  }

  stop() {
    if (!this.source) return
    this.source.onended = null
    this.source.stop()
    this.source.disconnect()
    this.source = null
    this.buffer = null
  }

  dispose() {
    this.stop()
    this.leveler?.dispose()
    this.gain?.disconnect()
    void this.context?.close()
    this.context = null
    this.leveler = null
    this.gain = null
    this.volume = -1
  }
}
