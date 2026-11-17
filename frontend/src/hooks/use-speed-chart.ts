import {
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  type RefObject,
} from "react"
import { ChartScheduler, chartRenderInterval } from "@/lib/chart-scheduler"
import {
  type SpeedHistory,
  type SpeedPeriod,
  type SpeedView,
  speedPeriods,
  liveSampleIntervalMs,
} from "@/lib/speed-history"
import { usePageActivity } from "./use-page-activity"

const scheduler = new ChartScheduler({
  now: () => performance.now(),
  setTimer: (callback, delay) => window.setTimeout(callback, delay),
  clearTimer: (id) => window.clearTimeout(id),
  frame: (callback) => window.requestAnimationFrame(callback),
  cancelFrame: (id) => window.cancelAnimationFrame(id),
})

function fingerprint(
  view: SpeedView,
  anchor: number,
  duration: number,
  width: number,
  height: number,
  peak: number
) {
  let previous = ""
  const points: string[] = []
  for (const point of view.samples) {
    const x = Math.round((((point.time - anchor) * width) / duration) * 2)
    const y = (rate: number | null | undefined) =>
      rate == null ? "?" : Math.round((rate / Math.max(peak, 1)) * height * 2)
    const value = `${x},${y(point.bytesPerSecond)},${y(point.minBytesPerSecond ?? point.bytesPerSecond)},${y(point.maxBytesPerSecond ?? point.bytesPerSecond)}`
    if (value !== previous) points.push(value)
    previous = value
  }
  return points.join(";")
}

export function useSpeedChart(
  history: SpeedHistory,
  period: SpeedPeriod,
  width: number,
  height: number
) {
  const [view, setView] = useState(() => history.window(period))
  const drawn = useRef(view)
  const activity = usePageActivity()
  const duration = speedPeriods[period].seconds * 1000
  useEffect(() => {
    if (!activity.visible || width <= 0) return
    let force = true
    let pending: SpeedView | undefined
    const subscription = scheduler.subscribe(() => {
      if (!pending) return
      force = false
      drawn.current = pending
      setView(pending)
      pending = undefined
    })
    const request = () => {
      const next = history.window(period)
      const previous = drawn.current
      const peak = Math.max(previous.peak, next.peak, 1)
      const changed =
        fingerprint(previous, previous.end, duration, width, height, peak) !==
        fingerprint(next, previous.end, duration, width, height, peak)
      if (
        force ||
        previous.active !== next.active ||
        previous.origin !== next.origin ||
        changed ||
        (Math.abs(next.end - previous.end) * width) / duration >= 0.5
      ) {
        pending = next
        subscription.request(activity.focused ? 0 : 2000)
      } else {
        pending = undefined
      }
    }
    const unsubscribe = history.subscribe(request)
    request()
    return () => {
      unsubscribe()
      subscription.dispose()
    }
  }, [
    history,
    period,
    width,
    height,
    duration,
    activity.visible,
    activity.focused,
  ])
  return view
}

export function useChartMotion(
  trace: RefObject<SVGGElement | null>,
  end: number,
  duration: number,
  width: number,
  active: boolean
) {
  const { visible, focused, reducedMotion } = usePageActivity()
  useLayoutEffect(() => {
    const group = trace.current
    if (!group) return
    group.removeAttribute("transform")
    if (!visible || !active || reducedMotion || !width) return
    const draw = () => {
      const now = Math.max(end, performance.now() - liveSampleIntervalMs)
      group.setAttribute(
        "transform",
        `translate(${((end - now) * width) / duration} 0)`
      )
    }
    const subscription = scheduler.subscribe(
      draw,
      chartRenderInterval(duration, width, focused)
    )
    subscription.request()
    return () => subscription.dispose()
  }, [trace, end, duration, width, active, visible, focused, reducedMotion])
}
