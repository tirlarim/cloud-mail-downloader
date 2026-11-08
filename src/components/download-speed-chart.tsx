import {
  memo,
  useCallback,
  useId,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  useSyncExternalStore,
  type KeyboardEvent,
  type PointerEvent,
} from "react"

import {
  CardAction,
  CardContent,
  CardHeader,
  CardTitle,
} from "@/components/ui/card"
import { ToggleGroup, ToggleGroupItem } from "@/components/ui/toggle-group"
import { formatDuration, formatSpeed } from "@/lib/downloads"
import {
  liveSampleIntervalMs,
  speedPeriods,
  type SpeedHistory,
  type SpeedPeriod,
  type SpeedSample,
} from "@/lib/speed-history"
import { speedPaths } from "@/lib/speed-plot"

const periodOptions = Object.entries(speedPeriods).map(
  ([value, { label }]) => ({ value: value as SpeedPeriod, label })
)
const axisIntervals = 3
const axisNumber = new Intl.NumberFormat("en-US", { maximumFractionDigits: 1 })
const clockFormat = new Intl.DateTimeFormat("en-GB", {
  hour: "2-digit",
  minute: "2-digit",
  second: "2-digit",
})
const height = 176
const top = 8
const bottom = height - 26

type DownloadSpeedChartProps = {
  history: SpeedHistory
  currentSpeed: number
  activeCount: number
  period: SpeedPeriod
  onPeriodChange: (period: SpeedPeriod) => void
}

export default memo(function DownloadSpeedChart({
  history,
  currentSpeed,
  activeCount,
  period,
  onPeriodChange,
}: DownloadSpeedChartProps) {
  const getLatest = useCallback(() => history.latest(period), [history, period])
  const latest = useSyncExternalStore(history.subscribe, getLatest)
  const { samples, average } = history.window(period, latest.time)
  const unit =
    [1024 ** 4, 1024 ** 3, 1024 ** 2, 1024].find(
      (size) => latest.peak >= size
    ) ?? 1
  const unitLabel = formatSpeed(unit).split(" ")[1]
  const targetStep = Math.max(latest.peak / (axisIntervals * unit), 1)
  const magnitude = 10 ** Math.floor(Math.log10(targetStep))
  const step =
    ([1, 2, 5, 10].find((value) => value >= targetStep / magnitude) ?? 10) *
    magnitude *
    unit
  const [speedValue, speedUnit] = formatSpeed(currentSpeed).split(" ")

  return (
    <section aria-label="Overall download speed" className="grid gap-3">
      <CardHeader className="flex flex-wrap items-start justify-between gap-3 px-0">
        <div className="grid gap-1">
          <CardTitle>
            <h2>Total download speed</h2>
          </CardTitle>
          <p className="flex items-baseline gap-1.5 text-3xl font-normal tracking-tight tabular-nums">
            {speedValue}
            <span className="text-sm tracking-normal text-muted-foreground">
              {speedUnit}
            </span>
          </p>
          <p className="text-xs text-muted-foreground">
            All downloads · {activeCount} downloading
          </p>
        </div>
        <CardAction>
          <div className="rounded-lg border bg-muted/30 p-0.5">
            <ToggleGroup
              aria-label="Chart period"
              variant="segmented"
              size="sm"
              spacing={1}
              value={[period]}
              onValueChange={(values) => {
                const option = periodOptions.find(
                  ({ value }) => value === values[0]
                )
                if (option) onPeriodChange(option.value)
              }}
            >
              {periodOptions.map(({ value, label }) => (
                <ToggleGroupItem key={value} value={value} aria-label={label}>
                  {value === "realtime" ? label : value}
                </ToggleGroupItem>
              ))}
            </ToggleGroup>
          </div>
        </CardAction>
      </CardHeader>
      <CardContent className="grid gap-1 px-0">
        <span className="ps-9 text-xs text-muted-foreground">{unitLabel}</span>
        <SpeedPlot
          key={period}
          period={period}
          samples={samples}
          latest={latest}
          step={step}
          unit={unit}
        />
        <footer className="flex flex-wrap justify-between gap-x-4 gap-y-1 text-xs text-muted-foreground tabular-nums">
          <span>Average {average === null ? "—" : formatSpeed(average)}</span>
          <span>
            {period === "1m" || period === "realtime"
              ? `Last ${speedPeriods[period].seconds} seconds`
              : "Last " + speedPeriods[period].label}
          </span>
        </footer>
      </CardContent>
    </section>
  )
})

function SpeedPlot({
  period,
  samples,
  latest,
  step,
  unit,
}: {
  period: SpeedPeriod
  samples: SpeedSample[]
  latest: SpeedSample
  step: number
  unit: number
}) {
  const id = useId()
  const container = useRef<HTMLDivElement>(null)
  const trace = useRef<SVGGElement>(null)
  const viewEnd = useRef(-Infinity)
  const [width, setWidth] = useState(0)
  const [hover, setHover] = useState<number | null>(null)
  const realtime = period === "realtime"
  const duration = speedPeriods[period].seconds * 1000
  const start = latest.time - duration
  const left = 36
  const right = Math.max(left, width - 8)
  const plotWidth = right - left
  const scale = plotWidth / duration
  const xAt = useCallback(
    (time: number) => right + (time - latest.time) * scale,
    [latest.time, right, scale]
  )
  const yAt = useCallback(
    (rate: number) =>
      bottom - (rate / (step * axisIntervals * 1.06)) * (bottom - top),
    [step]
  )
  const paths = useMemo(
    () => speedPaths(samples, xAt, yAt, bottom),
    [samples, xAt, yAt]
  )

  useLayoutEffect(() => {
    const element = container.current
    if (!element) return

    const observer = new ResizeObserver(([entry]) =>
      setWidth(entry.contentRect.width)
    )
    observer.observe(element)
    return () => observer.disconnect()
  }, [])

  useLayoutEffect(() => {
    if (!realtime || !trace.current || !plotWidth) return

    const group = trace.current

    let frame = 0
    const motion = window.matchMedia("(prefers-reduced-motion: reduce)")

    function draw(now: number) {
      const end = motion.matches
        ? latest.time
        : Math.min(
            Math.max(viewEnd.current, now - liveSampleIntervalMs),
            latest.time
          )
      viewEnd.current = end
      group.setAttribute(
        "transform",
        `translate(${(latest.time - end) * scale} 0)`
      )
      if (end < latest.time) frame = window.requestAnimationFrame(draw)
    }

    function restart() {
      window.cancelAnimationFrame(frame)
      draw(performance.now())
    }

    restart()
    motion.addEventListener("change", restart)
    return () => {
      window.cancelAnimationFrame(frame)
      motion.removeEventListener("change", restart)
    }
  }, [latest.time, plotWidth, realtime, scale])

  const hoverTime = hover === null ? null : start + hover * duration
  const nearest =
    hoverTime === null || hoverTime < samples[0].time
      ? undefined
      : samples.reduce<SpeedSample | undefined>((nearest, sample) => {
          if (sample.time < start) return nearest
          return !nearest ||
            Math.abs(sample.time - hoverTime) <
              Math.abs(nearest.time - hoverTime)
            ? sample
            : nearest
        }, undefined)
  const hovered =
    nearest?.bytesPerSecond == null
      ? null
      : {
          x: xAt(nearest.time),
          y: yAt(nearest.bytesPerSecond),
          time: nearest.time,
          speed: nearest.bytesPerSecond,
        }

  function handlePointerMove(event: PointerEvent<SVGSVGElement>) {
    const bounds = event.currentTarget.getBoundingClientRect()
    const x = event.clientX - bounds.left
    const y = event.clientY - bounds.top
    setHover(
      plotWidth && x >= left && x <= right && y >= top && y <= bottom
        ? (x - left) / plotWidth
        : null
    )
  }

  function handleKeyDown(event: KeyboardEvent<SVGSVGElement>) {
    if (!["ArrowLeft", "ArrowRight", "Home", "End"].includes(event.key)) return

    event.preventDefault()
    const available = samples.filter(
      ({ time, bytesPerSecond }) => time >= start && bytesPerSecond !== null
    )
    const index = nearest ? available.indexOf(nearest) : -1
    let next = available.at(-1)
    if (event.key === "Home") next = available[0]
    if (index >= 0 && event.key === "ArrowLeft")
      next = available[Math.max(0, index - 1)]
    if (index >= 0 && event.key === "ArrowRight")
      next = available[Math.min(available.length - 1, index + 1)]
    if (next) setHover((next.time - start) / duration)
  }

  return (
    <div ref={container} className="relative h-44 min-w-0">
      {width > 0 && (
        <svg
          className="block h-full w-full rounded-sm text-muted-foreground focus-visible:outline-ring"
          viewBox={`0 0 ${width} ${height}`}
          role={realtime ? "img" : "group"}
          aria-label="Total download speed history"
          aria-describedby={hovered ? `${id}-tooltip` : undefined}
          tabIndex={realtime ? undefined : 0}
          onPointerMove={realtime ? undefined : handlePointerMove}
          onPointerLeave={realtime ? undefined : () => setHover(null)}
          onKeyDown={realtime ? undefined : handleKeyDown}
          onBlur={realtime ? undefined : () => setHover(null)}
        >
          <defs>
            <clipPath id={`${id}-clip`}>
              <rect x={left} y={0} width={plotWidth} height={bottom + 2} />
            </clipPath>
            <linearGradient
              id={`${id}-fill`}
              x1="0"
              y1={top}
              x2="0"
              y2={bottom}
              gradientUnits="userSpaceOnUse"
            >
              <stop offset="0" stopColor="var(--primary)" stopOpacity={0.18} />
              <stop offset="1" stopColor="var(--primary)" stopOpacity={0.015} />
            </linearGradient>
          </defs>
          {Array.from({ length: axisIntervals + 1 }, (_, index) => {
            const value = step * index
            const y = yAt(value)
            return (
              <g key={index}>
                <line
                  x1={left}
                  x2={right}
                  y1={y}
                  y2={y}
                  stroke="var(--border)"
                  strokeOpacity={0.65}
                />
                <text
                  x={left - 7}
                  y={y}
                  dominantBaseline="middle"
                  textAnchor="end"
                  fill="currentColor"
                  className="text-[11px] tabular-nums"
                >
                  {axisNumber.format(value / unit)}
                </text>
              </g>
            )
          })}
          <g clipPath={`url(#${id}-clip)`}>
            <g ref={trace}>
              <path d={paths.area} fill={`url(#${id}-fill)`} />
              <path
                d={paths.line}
                fill="none"
                stroke="var(--primary)"
                strokeWidth={1.6}
              />
            </g>
          </g>
          {[
            {
              x: left,
              anchor: "start",
              text: "−" + formatDuration(duration / 1000),
            },
            {
              x: left + plotWidth / 2,
              anchor: "middle",
              text: "−" + formatDuration(duration / 2000),
            },
            { x: right, anchor: "end", text: "Now" },
          ].map(({ x, anchor, text }) => (
            <text
              key={anchor}
              x={x}
              y={height - 6}
              textAnchor={anchor as "start" | "middle" | "end"}
              fill="currentColor"
              className="text-[11px]"
            >
              {text}
            </text>
          ))}
          {hovered && (
            <g aria-hidden="true">
              <line
                x1={hovered.x}
                x2={hovered.x}
                y1={top}
                y2={bottom}
                stroke="var(--border)"
              />
              <circle
                cx={hovered.x}
                cy={hovered.y}
                r={3.5}
                fill="var(--primary)"
                stroke="var(--card)"
              />
            </g>
          )}
        </svg>
      )}
      {width > 0 && !paths.line && (
        <p className="pointer-events-none absolute inset-x-0 top-1/3 text-center text-xs text-muted-foreground">
          Waiting for speed samples…
        </p>
      )}
      {hovered && (
        <div
          id={`${id}-tooltip`}
          role="tooltip"
          className="pointer-events-none absolute top-2 rounded-md border bg-card px-2 py-1 text-xs text-card-foreground tabular-nums shadow-sm"
          style={{
            left: hovered.x,
            transform:
              hovered.x > width / 2
                ? "translateX(calc(-100% - 8px))"
                : "translateX(8px)",
          }}
        >
          <div className="text-muted-foreground">
            {clockFormat.format(performance.timeOrigin + hovered.time)}
          </div>
          <div>{formatSpeed(hovered.speed)}</div>
        </div>
      )}
    </div>
  )
}
