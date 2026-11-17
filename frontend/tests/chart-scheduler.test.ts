import assert from "node:assert/strict"
import test from "node:test"
import {
  ChartScheduler,
  chartRenderInterval,
  type FrameClock,
} from "../src/lib/chart-scheduler.ts"

function fakeClock() {
  let now = 0
  let id = 0
  const pending = new Map<number, { time: number; callback: () => void }>()
  const clock: FrameClock = {
    now: () => now,
    setTimer: (callback, delay) => {
      pending.set(++id, { callback, time: now + delay })
      return id
    },
    clearTimer: (key) => {
      pending.delete(key)
    },
    frame: (callback) => {
      pending.set(++id, { callback, time: now + 1 })
      return id
    },
    cancelFrame: (key) => {
      pending.delete(key)
    },
  }
  return {
    clock,
    pending,
    advance: (elapsed: number) => {
      const end = now + elapsed
      for (;;) {
        const next = [...pending].sort((a, b) => a[1].time - b[1].time)[0]
        if (!next || next[1].time > end) break
        now = next[1].time
        pending.delete(next[0])
        next[1].callback()
      }
      now = end
    },
  }
}

test("cadence follows duration and plot width without a maximum interval", () => {
  assert.equal(chartRenderInterval(86400000, 1000), 43200)
  assert.equal(chartRenderInterval(86400000, 500), 86400)
  assert.equal(chartRenderInterval(60000, 1000), 1000 / 30)
  assert.equal(chartRenderInterval(300000, 1000), 150)
})

test("plots share a timer and disposing paused or hidden plots cancels all work", () => {
  const time = fakeClock()
  const scheduler = new ChartScheduler(time.clock)
  let draws = 0
  const first = scheduler.subscribe(() => draws++, 100)
  const second = scheduler.subscribe(() => draws++, 100)
  assert.equal(time.pending.size, 1)
  time.advance(102)
  assert.equal(draws, 2)
  first.dispose()
  second.dispose()
  assert.equal(time.pending.size, 0)
  time.advance(10000)
  assert.equal(draws, 2)
})

test("visible data changes get an extra frame and requests can be coalesced", () => {
  const time = fakeClock()
  const scheduler = new ChartScheduler(time.clock)
  let draws = 0
  const plot = scheduler.subscribe(() => draws++)
  assert.equal(time.pending.size, 0)
  plot.request()
  time.advance(2)
  assert.equal(draws, 1)
  plot.request()
  plot.request()
  time.advance(2)
  assert.equal(draws, 2)
  assert.equal(time.pending.size, 0)
  plot.request()
  time.advance(0)
  plot.dispose()
  assert.equal(time.pending.size, 0)
})

test("animation deadlines do not drift by an extra frame on every draw", () => {
  const time = fakeClock()
  const scheduler = new ChartScheduler(time.clock)
  let draws = 0
  const plot = scheduler.subscribe(() => draws++, 100)
  time.advance(1002)
  assert.equal(draws, 10)
  plot.dispose()
})
