const CORRECTION_INTERVAL = 0.100
const SEEK_THRESHOLD = 0.200
const MAX_RATE_CORRECTION = 0.012
const ATTACK_SECONDS = 0.005

export class TimelineAudio {
  private context: AudioContext | null = null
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

  async decode(bytes: ArrayBuffer) {
    if (!this.context) {
      this.context = new AudioContext({ latencyHint: 'interactive' })
      this.gain = this.context.createGain()
      this.gain.connect(this.context.destination)
    }
    return this.context.decodeAudioData(bytes)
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
    if (!context || !gain || context.state !== 'running' || offset < 0 || offset >= buffer.duration) {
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
    source.connect(gain)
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
    this.gain?.disconnect()
    void this.context?.close()
    this.context = null
    this.gain = null
    this.volume = -1
  }
}
