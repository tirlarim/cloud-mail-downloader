import assert from "node:assert/strict"
import test from "node:test"
import { chartTranslation, chartViewEnd } from "../src/lib/chart-motion.ts"

test("playback never reveals blank time after the last received sample", () => {
  let end = -Infinity
  for (let now = 10000; now < 14000; now += 33) {
    end = chartViewEnd(end, now, 10000)
    assert.ok(end <= 10000)
    assert.ok(chartTranslation(10000, end, 60000, 1000) >= 0)
  }
  assert.equal(end, 10000)
})

test("new snapshots keep existing points at the same screen position", () => {
  const end = chartViewEnd(8500, 10500, 10000)
  const point = 8000
  const position = (anchor: number) =>
    ((point - anchor) * 1000) / 60000 +
    chartTranslation(anchor, end, 60000, 1000)
  assert.ok(Math.abs(position(10000) - position(11000)) < 1e-9)
  assert.equal(chartViewEnd(end, 10500, 11000), end)
})

test("half-second snapshots produce continuous playback without periodic stops", () => {
  let previous = -Infinity
  for (let now = 10000; now < 20000; now += 20) {
    const latest = Math.floor(now / 500) * 500 - 500
    const end = chartViewEnd(previous, now, latest)
    if (Number.isFinite(previous)) assert.equal(end - previous, 20)
    previous = end
  }
})
