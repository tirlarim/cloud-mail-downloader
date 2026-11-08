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

export type TransferCounter = {
  time: number
  totalBytes: number
  available: boolean
  monitoring: boolean
}

type SpeedSeries = {
  samples: SpeedSample[]
  baseline: TransferCounter
  available: boolean
  nextSampleTime: number
}

export const liveSampleIntervalMs = speedPeriods.realtime.sampleIntervalMs
const periods = Object.keys(speedPeriods) as SpeedPeriod[]

export class SpeedHistory {
  private series: Record<SpeedPeriod, SpeedSeries>
  private previous: TransferCounter
  private listeners = new Set<() => void>()

  constructor(initial: TransferCounter) {
    function createSeries(period: SpeedPeriod): SpeedSeries {
      return {
        samples: [{ time: initial.time, bytesPerSecond: null, peak: 0 }],
        baseline: initial,
        available: true,
        nextSampleTime: initial.time + speedPeriods[period].sampleIntervalMs,
      }
    }

    this.series = {
      realtime: createSeries("realtime"),
      "1m": createSeries("1m"),
      "5m": createSeries("5m"),
      "30m": createSeries("30m"),
    }
    this.previous = initial
  }

  latest(period: SpeedPeriod) {
    return this.series[period].samples.at(-1)!
  }

  subscribe = (listener: () => void) => {
    this.listeners.add(listener)
    return () => {
      this.listeners.delete(listener)
    }
  }

  record(counter: TransferCounter) {
    const previous = this.previous
    const elapsed = counter.time - previous.time
    if (elapsed <= 0 || (!previous.monitoring && !counter.monitoring)) return

    const available =
      previous.monitoring &&
      counter.available &&
      counter.totalBytes >= previous.totalBytes &&
      elapsed <= liveSampleIntervalMs * 2.5
    const monitoringChanged = previous.monitoring !== counter.monitoring
    this.previous = counter
    let changed = false

    for (const period of periods) {
      const series = this.series[period]
      const { seconds, sampleIntervalMs } = speedPeriods[period]
      series.available &&= available
      if (
        !monitoringChanged &&
        counter.time < series.nextSampleTime - liveSampleIntervalMs / 2
      ) {
        continue
      }

      const { samples, baseline } = series
      const bytesPerSecond = series.available
        ? (1000 * (counter.totalBytes - baseline.totalBytes)) /
          (counter.time - baseline.time)
        : null
      samples.push({
        time: counter.time,
        bytesPerSecond,
        peak: Math.max(this.latest(period).peak, bytesPerSecond ?? 0),
      })

      const displayLag = period === "realtime" ? liveSampleIntervalMs : 0
      const start = counter.time - seconds * 1000 - displayLag
      // Keep the point at or immediately before the left edge for clipping.
      while (samples[1].time <= start) samples.shift()

      series.baseline = counter
      series.available = true
      if (
        monitoringChanged ||
        counter.time >= series.nextSampleTime + sampleIntervalMs
      ) {
        series.nextSampleTime = counter.time
      }
      series.nextSampleTime += sampleIntervalMs
      changed = true
    }

    if (changed) {
      for (const listener of this.listeners) listener()
    }
  }

  window(period: SpeedPeriod, end: number) {
    const { samples } = this.series[period]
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
