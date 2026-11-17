import { memo, useId, useLayoutEffect, useRef, useState } from "react"

import { formatSpeed } from "@/lib/downloads"
import { type SpeedHistory, speedPeriods } from "@/lib/speed-history"
import { useSpeedChart, useChartMotion } from "@/hooks/use-speed-chart"
import { speedPaths } from "@/lib/speed-plot"

export const DownloadSpeedSparkline = memo(function DownloadSpeedSparkline({
  history,
  fileName,
  speed,
  connected,
}: {
  history: SpeedHistory
  fileName: string
  speed: number | null
  connected: boolean
}) {
  const id = useId()
  const plot = useRef<SVGSVGElement>(null)
  const [width, setWidth] = useState(160)
  const trace = useRef<SVGGElement>(null)
  const { samples, peak, end } = useSpeedChart(history, "1m", width - 6, 22)
  const duration = speedPeriods["1m"].seconds * 1000
  const xAt = (time: number) =>
    width - 3 + ((time - end) * (width - 6)) / duration
  const yAt = (rate: number) => 25 - (rate * 22) / Math.max(peak, 1)
  const paths = speedPaths(samples, xAt, yAt, 25)
  const hasHistory = peak > 0 && paths.line !== ""
  useChartMotion(
    trace,
    end,
    duration,
    width - 6,
    connected && speed !== null && hasHistory
  )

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
            <g ref={trace}>
              <path d={paths.range} fill="var(--primary)" fillOpacity={0.15} />
              <path d={paths.area} fill={`url(#${id}-fill)`} />
              <path
                d={paths.line}
                fill="none"
                stroke="var(--primary)"
                strokeWidth="1.5"
                vectorEffect="non-scaling-stroke"
              />
              {samples.at(-1)?.bytesPerSecond !== null && (
                <circle
                  cx={xAt(samples.at(-1)?.time ?? end)}
                  cy={yAt(samples.at(-1)?.bytesPerSecond ?? 0)}
                  r="2.5"
                  fill="var(--primary)"
                />
              )}
            </g>
          </g>
          {speed === null && (
            <text
              x={width / 2}
              y={15}
              textAnchor="middle"
              fill="currentColor"
              className="text-[10px] text-muted-foreground"
            >
              Paused
            </text>
          )}
        </svg>
      )}
    </div>
  )
})
