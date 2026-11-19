import { chartPlaybackDelayMs } from "./speed-history.ts"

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
