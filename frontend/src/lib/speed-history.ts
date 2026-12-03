export const speedPeriods = {
  "1m": { seconds: 60 },
  "5m": { seconds: 300 },
  "30m": { seconds: 1800 },
  "3h": { seconds: 10800 },
  "6h": { seconds: 21600 },
  "12h": { seconds: 43200 },
  "24h": { seconds: 86400 },
} as const

export type SpeedPeriod = keyof typeof speedPeriods
export type ServerSpeedPoint = {
  time: number
  start?: number
  bytesPerSecond: number | null
  minBytesPerSecond?: number | null
  maxBytesPerSecond?: number | null
}
export type SpeedSample = ServerSpeedPoint & { peak: number }
export type SpeedSnapshot = {
  points: ServerSpeedPoint[]
  cursor: number
  end: number
  active: boolean
  origin: number
}
export type SpeedView = {
  samples: SpeedSample[]
  average: number | null
  peak: number
  end: number
  active: boolean
  origin?: number
}
export const liveSampleIntervalMs = 500
// A sample can be one server tick old when fetched, and the next fetch starts one
// polling pause after the previous response. Keep another interval for request
// and render time so the live edge does not stall and then jump.
export const chartPlaybackDelayMs = liveSampleIntervalMs * 3
const periods = Object.keys(speedPeriods) as SpeedPeriod[]

export class SpeedHistory {
  private series = Object.fromEntries(
    periods.map((period) => [
      period,
      [{ time: performance.now(), bytesPerSecond: null, peak: 0 }],
    ])
  ) as Record<SpeedPeriod, SpeedSample[]>
  private cursors: Partial<Record<SpeedPeriod, number>> = {}
  private snapshots: Partial<Record<SpeedPeriod, SpeedSnapshot>> = {}
  private listeners = new Set<() => void>()

  latest(period: SpeedPeriod) {
    return this.series[period].at(-1)!
  }
  cursor(period: SpeedPeriod) {
    return this.cursors[period]
  }
  snapshot(period: SpeedPeriod) {
    return this.snapshots[period]
  }
  subscribe = (listener: () => void) => {
    this.listeners.add(listener)
    return () => {
      this.listeners.delete(listener)
    }
  }
  ingestSnapshot(period: SpeedPeriod, snapshot: SpeedSnapshot, reset = false) {
    const previous = this.snapshots[period]
    if (previous?.origin !== snapshot.origin) reset = true
    if (
      !reset &&
      previous?.end === snapshot.end &&
      previous.active === snapshot.active
    )
      return
    const cursor = this.cursors[period]
    if (!reset && cursor !== undefined) {
      this.series[period] = this.series[period].filter(
        (p) => p.time + performance.timeOrigin <= cursor
      )
    }
    this.snapshots[period] = snapshot
    this.ingest(period, snapshot.points, reset)
    this.cursors[period] = snapshot.cursor
    if (!snapshot.points.length)
      for (const listener of this.listeners) listener()
  }
  ingest(period: SpeedPeriod, points: ServerSpeedPoint[], reset = false) {
    if (!points.length && !reset) return
    const combined =
      reset || this.cursors[period] === undefined ? [] : this.series[period]
    const map = new Map(combined.map((p) => [p.time, p]))
    for (const point of points) {
      const time = point.time - performance.timeOrigin
      map.set(time, {
        ...point,
        start:
          point.start === undefined
            ? undefined
            : point.start - performance.timeOrigin,
        time,
        peak: 0,
      })
    }
    const ordered = [...map.values()].sort((a, b) => a.time - b.time)
    if (!ordered.length)
      ordered.push({ time: performance.now(), bytesPerSecond: null, peak: 0 })
    // Keep a sample before the left edge of the delayed viewport for the curve.
    const plotStart =
      ordered.at(-1)!.time -
      speedPeriods[period].seconds * 1000 -
      chartPlaybackDelayMs
    while (ordered.length > 2 && ordered[1].time < plotStart) ordered.shift()
    const peak = Math.max(
      0,
      ...ordered.map((p) => p.maxBytesPerSecond ?? p.bytesPerSecond ?? 0)
    )
    this.series[period] = ordered.map((p) => ({ ...p, peak }))
    this.cursors[period] = points.at(-1)?.time
    for (const listener of this.listeners) listener()
  }
  window(
    period: SpeedPeriod,
    end = (this.snapshots[period]?.end ??
      this.latest(period).time + performance.timeOrigin) -
      performance.timeOrigin
  ): SpeedView {
    const start = end - speedPeriods[period].seconds * 1000
    const samples = this.series[period]
    const first = Math.max(0, samples.findIndex((p) => p.time >= start) - 1)
    const plotStart = start - chartPlaybackDelayMs
    const plotFirst = Math.max(
      0,
      samples.findIndex((p) => p.time >= plotStart) - 1
    )
    const visible = samples
      .slice(first)
      .filter((p) => (p.start ?? p.time) <= end)
    let weightedTotal = 0
    let observedMs = 0
    for (let index = 0; index < visible.length; index++) {
      const sample = visible[index]
      if (sample.bytesPerSecond === null) continue
      const elapsed = Math.max(
        0,
        Math.min(end, sample.time) -
          Math.max(
            start,
            sample.start ?? visible[index - 1]?.time ?? sample.time
          )
      )
      weightedTotal += sample.bytesPerSecond * elapsed
      observedMs += elapsed
    }
    return {
      samples: samples.slice(plotFirst, first).concat(visible),
      average: observedMs > 0 ? weightedTotal / observedMs : null,
      peak: Math.max(
        0,
        ...visible.map((p) => p.maxBytesPerSecond ?? p.bytesPerSecond ?? 0)
      ),
      end,
      active: this.snapshots[period]?.active ?? false,
      origin: this.snapshots[period]?.origin,
    }
  }
}
