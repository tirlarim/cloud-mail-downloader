import {
  memo,
  useCallback,
  useId,
  useLayoutEffect,
  useRef,
  useState,
  useSyncExternalStore,
} from "react"

import { formatSpeed } from "@/lib/downloads"
import { type SpeedHistory, speedPeriods } from "@/lib/speed-history"
import { speedPaths } from "@/lib/speed-plot"

export const DownloadSpeedSparkline = memo(function DownloadSpeedSparkline({
  history,
  fileName,
  speed,
}: {
  history: SpeedHistory
  fileName: string
  speed: number | null
}) {
  const id = useId()
  const plot = useRef<SVGSVGElement>(null)
  const [width, setWidth] = useState(160)
  const getLatest = useCallback(() => history.latest("1m"), [history])
  const latest = useSyncExternalStore(history.subscribe, getLatest)
  const { samples } = history.window("1m", latest.time)
  const duration = speedPeriods["1m"].seconds * 1000
  const xAt = (time: number) =>
    width - 3 + ((time - latest.time) * (width - 6)) / duration
  const yAt = (rate: number) => 25 - (rate * 22) / Math.max(latest.peak, 1)
  const paths = speedPaths(samples, xAt, yAt, 25)
  const hasHistory = latest.peak > 0 && paths.line !== ""

  useLayoutEffect(() => {
    const element = plot.current
    if (!element) return

    const observer = new ResizeObserver(([entry]) => {
      if (entry.contentRect.width > 0) setWidth(entry.contentRect.width)
    })
    observer.observe(element)
    return () => observer.disconnect()
  }, [hasHistory])

  return (
    <div className="flex w-full min-w-0 items-center gap-2 tabular-nums">
      <span className="min-w-20 shrink-0 text-sm font-normal">
        {speed === null ? "—" : formatSpeed(speed)}
      </span>
      {hasHistory && (
        <svg
          ref={plot}
          role="img"
          aria-label={`Download speed history for ${fileName}, last 60 seconds`}
          viewBox={`0 0 ${width} 28`}
          preserveAspectRatio="none"
          className="h-7 min-w-0 flex-1"
        >
          <defs>
            <clipPath id={`${id}-clip`}>
              <rect width={width} height="28" />
            </clipPath>
            <linearGradient id={`${id}-fill`} x1="0" y1="0" x2="0" y2="1">
              <stop offset="0" stopColor="var(--primary)" stopOpacity="0.15" />
              <stop offset="1" stopColor="var(--primary)" stopOpacity="0.015" />
            </linearGradient>
          </defs>
          <g clipPath={`url(#${id}-clip)`}>
            <path d={paths.area} fill={`url(#${id}-fill)`} />
            <path
              d={paths.line}
              fill="none"
              stroke="var(--primary)"
              strokeWidth="1.5"
              vectorEffect="non-scaling-stroke"
            />
            {latest.bytesPerSecond !== null && (
              <circle
                cx={xAt(latest.time)}
                cy={yAt(latest.bytesPerSecond)}
                r="2.5"
                fill="var(--primary)"
              />
            )}
          </g>
        </svg>
      )}
    </div>
  )
})
