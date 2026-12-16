import assert from 'node:assert/strict'
import { afterEach, test } from 'node:test'
import { TimelineAudio } from '../src/timeline-audio.ts'

const buffer = { duration: 8 }

class TestAudioContext {
  static latest
  currentTime = 0
  baseLatency = 0.010
  outputLatency = 0.020
  state = 'running'
  starts = []
  stops = 0
  rateChanges = []
  ramps = []

  constructor() {
    TestAudioContext.latest = this
  }

  createGain() {
    return {
      connect() {},
      gain: {
        cancelScheduledValues() {},
        setValueAtTime() {},
        setTargetAtTime() {},
        linearRampToValueAtTime: (value, time) => this.ramps.push({ value, time }),
      },
    }
  }

  createBufferSource() {
    return {
      connect() {},
      disconnect() {},
      start: (time, offset) => this.starts.push({ time, offset }),
      stop: () => this.stops += 1,
      playbackRate: { setValueAtTime: (value) => this.rateChanges.push(value) },
    }
  }

  async decodeAudioData() {
    return buffer
  }
}

async function init() {
  globalThis.AudioContext = TestAudioContext
  const audio = new TimelineAudio()
  await audio.decode(new ArrayBuffer(0))
  return { audio, context: TestAudioContext.latest }
}

afterEach(() => {
  delete globalThis.AudioContext
})

test('video clock jitter makes bounded rate corrections without restarting the audio', async () => {
  const { audio, context } = await init()
  audio.play(buffer, 1, 1, 0.5)
  for (let frame = 1; frame <= 120; frame += 1) {
    context.currentTime = frame / 60
    audio.play(buffer, 1 + context.currentTime + (frame % 2 ? 0.022 : -0.022), 1, 0.5)
  }
  assert.deepEqual(context.starts, [{ time: 0, offset: 1.03 }])
  assert.ok(context.rateChanges.length > 0)
  assert.ok(context.rateChanges.every((rate) => Math.abs(rate - 1) <= 0.012))
  assert.equal(context.stops, 0)
})

test('explicit seeks and sustained clock jumps restart at the requested position with an attack ramp', async () => {
  const { audio, context } = await init()
  audio.play(buffer, 1, 1, 0.5)
  audio.stop()
  audio.play(buffer, 3, 1, 0.5)
  assert.equal(context.starts.at(-1).offset, 3.03)
  context.currentTime = 0.11
  audio.play(buffer, 5.11, 1, 0.5)
  assert.equal(context.starts.length, 2)
  context.currentTime = 0.22
  audio.play(buffer, 5.22, 1, 0.5)
  assert.equal(context.starts.length, 3)
  assert.equal(context.starts.at(-1).offset, 5.25)
  assert.deepEqual(context.ramps.at(-1), { time: 0.225, value: 0.5 })
})
