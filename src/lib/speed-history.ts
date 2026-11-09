export const speedPeriods = {
  realtime: { label: "Realtime", seconds: 30, sampleIntervalMs: 500 },
  "1m": { label: "1 minute", seconds: 60, sampleIntervalMs: 1000 },
  "5m": { label: "5 minutes", seconds: 300, sampleIntervalMs: 2000 },
  "30m": { label: "30 minutes", seconds: 1800, sampleIntervalMs: 10000 },
} as const

export type SpeedPeriod = keyof typeof speedPeriods

export type SpeedSample = {
  time: number
  bytesPerSecond: number | null
  peak: number
}

export type ServerSpeedPoint = { time: number; bytesPerSecond: number | null }
export const liveSampleIntervalMs = speedPeriods.realtime.sampleIntervalMs
const periods = Object.keys(speedPeriods) as SpeedPeriod[]

export class SpeedHistory {
  private series = Object.fromEntries(
    periods.map((period) => [
      period,
      [{ time: performance.now(), bytesPerSecond: null, peak: 0 }],
    ])
  ) as Record<SpeedPeriod, SpeedSample[]>
  private cursors: Partial<Record<SpeedPeriod, number>> = {}
  private listeners = new Set<() => void>()

  latest(period: SpeedPeriod) {
    return this.series[period].at(-1)!
  }
  cursor(period: SpeedPeriod) {
    return this.cursors[period]
  }
  subscribe = (listener: () => void) => {
    this.listeners.add(listener)
    return () => {
      this.listeners.delete(listener)
    }
  }
  ingest(period: SpeedPeriod, points: ServerSpeedPoint[], reset = false) {
    if (!points.length) return
    const combined =
      reset || this.cursors[period] === undefined ? [] : this.series[period]
    const map = new Map(combined.map((p) => [p.time, p]))
    for (const point of points) {
      const time = point.time - performance.timeOrigin
      map.set(time, { ...point, time, peak: 0 })
    }
    const ordered = [...map.values()].sort((a, b) => a.time - b.time)
    const end = ordered.at(-1)!.time
    const start =
      end -
      speedPeriods[period].seconds * 1000 -
      speedPeriods[period].sampleIntervalMs
    while (ordered.length > 2 && ordered[1].time < start) ordered.shift()
    const peak = Math.max(0, ...ordered.map((p) => p.bytesPerSecond ?? 0))
    this.series[period] = ordered.map((p) => ({ ...p, peak }))
    this.cursors[period] = points.at(-1)!.time
    for (const listener of this.listeners) listener()
  }

  window(period: SpeedPeriod, end: number) {
    const samples = this.series[period]
    const start = end - speedPeriods[period].seconds * 1000
    let weightedTotal = 0
    let observedMs = 0

    for (let index = 1; index < samples.length; index++) {
      const sample = samples[index]
      if (sample.bytesPerSecond === null) continue

      const elapsed = Math.max(
        0,
        sample.time - Math.max(start, samples[index - 1].time)
      )
      weightedTotal += sample.bytesPerSecond * elapsed
      observedMs += elapsed
    }

    return {
      samples: samples.slice(),
      average: observedMs > 0 ? weightedTotal / observedMs : null,
    }
  }
}
