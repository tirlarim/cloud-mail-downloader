import { liveSampleIntervalMs } from "./speed-history.ts"

// Allow one history request and one server sample to arrive before revealing it.
export const chartPlaybackDelayMs = liveSampleIntervalMs * 2

export function chartViewEnd(previous: number, now: number, latest: number) {
  return Math.min(latest, Math.max(previous, now - chartPlaybackDelayMs))
}

export function chartTranslation(
  anchor: number,
  viewEnd: number,
  duration: number,
  width: number
) {
  return ((anchor - viewEnd) * width) / duration
}
