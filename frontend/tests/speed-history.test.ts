import assert from "node:assert/strict"
import test from "node:test"
import { chartViewEnd } from "../src/lib/chart-motion.ts"
import {
  SpeedHistory,
  chartPlaybackDelayMs,
  liveSampleIntervalMs,
  speedPeriods,
  type SpeedSnapshot,
} from "../src/lib/speed-history.ts"

const origin = Math.floor(performance.timeOrigin)
function snapshot(overrides: Partial<SpeedSnapshot> = {}): SpeedSnapshot {
  return {
    origin,
    active: true,
    end: origin + 2000,
    cursor: origin + 1000,
    points: [
      {
        start: origin,
        time: origin + 1000,
        bytesPerSecond: 1000,
        maxBytesPerSecond: 3000,
      },
      { start: origin + 1000, time: origin + 2000, bytesPerSecond: 2000 },
    ],
    ...overrides,
  }
}

test("incremental snapshots replace the provisional bucket without double counting", () => {
  const history = new SpeedHistory()
  history.ingestSnapshot("24h", snapshot())
  history.ingestSnapshot(
    "24h",
    snapshot({
      end: origin + 3000,
      points: [
        {
          start: origin + 1000,
          time: origin + 3000,
          bytesPerSecond: 2500,
          maxBytesPerSecond: 6000,
        },
      ],
    })
  )
  const view = history.window("24h")
  assert.equal(view.samples.length, 2)
  assert.equal(view.peak, 6000)
  assert.equal(view.average, 2000)
  assert.equal(history.cursor("24h"), origin + 1000)
})

test("weighted averages clip both window edges and exclude missing measurements", () => {
  const history = new SpeedHistory()
  history.ingestSnapshot(
    "1m",
    snapshot({
      end: origin + 63000,
      points: [
        { start: origin, time: origin + 10000, bytesPerSecond: 1000 },
        { start: origin + 10000, time: origin + 60000, bytesPerSecond: null },
        { start: origin + 60000, time: origin + 65000, bytesPerSecond: 2000 },
      ],
    })
  )
  const view = history.window("1m")
  assert.equal(view.average, 1300)
})

test("incremental updates keep a sample behind the animated left edge", () => {
  const history = new SpeedHistory()
  const duration = speedPeriods["1m"].seconds * 1000
  const interval = liveSampleIntervalMs
  // The server returns history behind the window for the delayed left edge.
  const historyMs = chartPlaybackDelayMs + interval
  const firstTime = origin - historyMs
  const initialEnd = origin + duration
  const point = (time: number) => ({
    start: time - interval,
    time,
    bytesPerSecond: time === firstTime ? 3000 : 1000,
  })
  history.ingestSnapshot(
    "1m",
    snapshot({
      origin: firstTime - interval,
      end: initialEnd,
      cursor: initialEnd - interval,
      points: Array.from(
        { length: (duration + historyMs) / interval + 1 },
        (_, index) => point(firstTime + index * interval)
      ),
    })
  )

  let playbackEnd = -Infinity
  for (let update = 1; update <= 8; update++) {
    const end = initialEnd + update * interval
    history.ingestSnapshot(
      "1m",
      snapshot({
        origin: firstTime - interval,
        end,
        cursor: end - interval,
        points: [point(end - interval), point(end)],
      })
    )
    const view = history.window("1m")
    playbackEnd = chartViewEnd(playbackEnd, view.end + 100, view.end)
    const first = view.samples[0].time
    assert.ok(first < playbackEnd - duration)
    assert.ok(first >= view.end - duration - chartPlaybackDelayMs - interval)
    assert.equal(view.average, 1000)
    assert.equal(view.peak, 1000)
  }
})

test("server restart clears older history and idle snapshots do not notify repeatedly", () => {
  const history = new SpeedHistory()
  let changes = 0
  history.subscribe(() => changes++)
  history.ingestSnapshot("1m", snapshot())
  history.ingestSnapshot(
    "1m",
    snapshot({
      origin: origin + 10000,
      end: origin + 11000,
      active: false,
      points: [
        { start: origin + 10000, time: origin + 11000, bytesPerSecond: 0 },
      ],
    })
  )
  history.ingestSnapshot(
    "1m",
    snapshot({
      origin: origin + 10000,
      end: origin + 11000,
      active: false,
      points: [],
    })
  )
  assert.equal(history.window("1m").samples.length, 1)
  assert.equal(history.window("1m").average, 0)
  assert.equal(changes, 2)
})

test("a fresh page restores a frozen window older than its rolling duration", () => {
  const end = Date.now() - 10 * 60_000
  const history = new SpeedHistory()
  assert.equal(history.window("1m").origin, undefined)
  history.ingestSnapshot(
    "1m",
    snapshot({
      end,
      active: false,
      cursor: end - 1000,
      points: [
        { start: end - 2000, time: end - 1000, bytesPerSecond: 1000 },
        { start: end - 1000, time: end, bytesPerSecond: 2000 },
      ],
    })
  )
  const restored = history.window("1m")
  assert.equal(restored.samples.length, 2)
  assert.equal(restored.average, 1500)
  assert.equal(restored.active, false)
  assert.equal(restored.origin, origin)
  assert.equal(restored.end, end - performance.timeOrigin)
})
