import {
  memo,
  useCallback,
  useId,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type KeyboardEvent,
  type PointerEvent,
} from "react"
import { PauseIcon } from "lucide-react"
import { cn } from "cn"

import { Badge } from "@/components/ui/badge"
import {
  CardAction,
  CardContent,
  CardHeader,
  CardTitle,
} from "@/components/ui/card"
import {
  Empty,
  EmptyDescription,
  EmptyHeader,
  EmptyTitle,
} from "@/components/ui/empty"
import {
  Select,
  SelectContent,
  SelectGroup,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select"
import { useSpeedChart, useChartMotion } from "@/hooks/use-speed-chart"
import { useLocalization } from "@/hooks/use-localization"
import {
  downloadNumbers,
  formatDuration,
  formatSpeed,
  speedParts,
} from "@/lib/downloads"
import {
  speedPeriods,
  type SpeedHistory,
  type SpeedPeriod,
  type SpeedSample,
} from "@/lib/speed-history"
import { speedPaths } from "@/lib/speed-plot"

const periods = Object.keys(speedPeriods) as SpeedPeriod[]
const axisIntervals = 3
const clockOptions = {
  hour: "2-digit",
  minute: "2-digit",
  second: "2-digit",
} as const
const clocks = {
  en: new Intl.DateTimeFormat("en-GB", clockOptions),
  ru: new Intl.DateTimeFormat("ru-RU", clockOptions),
}
const height = 176
const top = 8
const bottom = height - 26

type DownloadSpeedChartProps = {
  history: SpeedHistory
  currentSpeed: number
  activeCount: number
  pauseWhenIdle: boolean
  period: SpeedPeriod
  onPeriodChange: (period: SpeedPeriod) => void
  onWidthChange: (width: number) => void
  connected: boolean
}

export default memo(function DownloadSpeedChart({
  history,
  currentSpeed,
  activeCount,
  pauseWhenIdle,
  period,
  onPeriodChange,
  onWidthChange,
  connected,
}: DownloadSpeedChartProps) {
  const { locale, t } = useLocalization()
  const periodOptions = useMemo(
    () => periods.map((value) => ({ value, label: t(`period.${value}`) })),
    [t]
  )
  const container = useRef<HTMLElement>(null)
  const [width, setWidth] = useState(0)
  useLayoutEffect(() => {
    const element = container.current
    if (!element) return
    const observer = new ResizeObserver(([entry]) => {
      setWidth(entry.contentRect.width)
      onWidthChange(Math.max(64, Math.ceil(entry.contentRect.width - 44)))
    })
    observer.observe(element)
    return () => observer.disconnect()
  }, [onWidthChange])
  const { samples, average, peak, end, origin } = useSpeedChart(
    history,
    period,
    width - 44,
    bottom - top
  )
  const latest = useMemo(
    () => ({
      time: end,
      bytesPerSecond: samples.at(-1)?.bytesPerSecond ?? null,
      peak,
    }),
    [end, samples, peak]
  )
  const idle = activeCount === 0
  const paused = pauseWhenIdle && idle
  const empty =
    connected &&
    paused &&
    !samples.some(({ bytesPerSecond }) => bytesPerSecond !== null)
  const unit =
    [1024 ** 4, 1024 ** 3, 1024 ** 2, 1024].find(
      (size) => latest.peak >= size
    ) ?? 1
  const unitLabel = speedParts(unit, locale).unit
  const targetStep = Math.max(latest.peak / (axisIntervals * unit), 1)
  const magnitude = 10 ** Math.floor(Math.log10(targetStep))
  const step =
    ([1, 2, 5, 10].find((value) => value >= targetStep / magnitude) ?? 10) *
    magnitude *
    unit
  const { value: speedValue, unit: speedUnit } = speedParts(
    currentSpeed,
    locale
  )

  return (
    <section
      ref={container}
      aria-label={t("chart.overview")}
      className="grid gap-3"
    >
      <CardHeader className="flex flex-wrap items-start justify-between gap-3 px-0">
        <div className="grid gap-1">
          <div className="flex flex-wrap items-center gap-2">
            <CardTitle>
              <h2>{t("chart.title")}</h2>
            </CardTitle>
            {connected && paused && (
              <Badge variant="secondary" role="status">
                <PauseIcon data-icon="inline-start" aria-hidden="true" />
                {t("common.paused")}
              </Badge>
            )}
          </div>
          <p className="flex items-baseline gap-1.5 text-3xl font-normal tracking-tight tabular-nums">
            {speedValue}
            <span className="text-sm tracking-normal text-muted-foreground">
              {speedUnit}
            </span>
          </p>
          <p className="text-xs text-muted-foreground">
            {connected && idle
              ? t("chart.noActive")
              : t("chart.active", { count: activeCount })}
          </p>
        </div>
        <CardAction>
          <Select
            items={periodOptions}
            value={period}
            onValueChange={(value) => {
              if (value && value in speedPeriods)
                onPeriodChange(value as SpeedPeriod)
            }}
          >
            <SelectTrigger aria-label={t("chart.period")} size="sm">
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              <SelectGroup>
                {periodOptions.map(({ value, label }) => (
                  <SelectItem key={value} value={value}>
                    {label}
                  </SelectItem>
                ))}
              </SelectGroup>
            </SelectContent>
          </Select>
        </CardAction>
      </CardHeader>
      <CardContent className="grid gap-1 px-0">
        <span
          className={cn(
            "ps-9 text-xs text-muted-foreground",
            empty && "invisible"
          )}
        >
          {unitLabel}
        </span>
        <SpeedPlot
          key={period}
          period={period}
          samples={samples}
          latest={latest}
          step={step}
          unit={unit}
          width={width}
          paused={paused}
          connected={connected}
          empty={empty}
          historyLoaded={origin !== undefined}
        />
        <footer className="flex flex-wrap justify-between gap-x-4 gap-y-1 text-xs text-muted-foreground tabular-nums">
          <span>
            {t("chart.average", {
              speed: average === null ? "—" : formatSpeed(average, locale),
            })}
          </span>
          <span>{t("chart.last", { period: t(`period.${period}`) })}</span>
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
  width,
  paused,
  connected,
  empty,
  historyLoaded,
}: {
  period: SpeedPeriod
  samples: SpeedSample[]
  latest: SpeedSample
  step: number
  unit: number
  width: number
  paused: boolean
  connected: boolean
  empty: boolean
  historyLoaded: boolean
}) {
  const { locale, t } = useLocalization()
  const axisNumber = downloadNumbers[locale].compact
  const clockFormat = clocks[locale]
  const id = useId()
  const trace = useRef<SVGGElement>(null)
  const [hover, setHover] = useState<{ time: number; x: number } | null>(null)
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

  useChartMotion(trace, latest.time, duration, plotWidth, !paused && connected)

  const hoverTime = hover?.time ?? null
  const nearest =
    hoverTime === null || hoverTime < (samples[0]?.time ?? Infinity)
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
    const offset = trace.current?.transform.baseVal.consolidate()?.matrix.e ?? 0
    setHover(
      plotWidth && x >= left && x <= right && y >= top && y <= bottom
        ? { time: latest.time + (x - right - offset) / scale, x }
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
    if (next)
      setHover({
        time: next.time,
        x: Math.max(left, Math.min(right, xAt(next.time))),
      })
  }

  return (
    <div
      className="relative h-44 min-w-0"
      data-chart-state={
        !connected ? "disconnected" : paused ? "paused" : "live"
      }
    >
      {width > 0 && !empty && (
        <svg
          className="block h-full w-full rounded-sm text-muted-foreground focus-visible:outline-ring"
          viewBox={`0 0 ${width} ${height}`}
          role="group"
          aria-label={t("chart.history")}
          aria-describedby={hovered ? `${id}-tooltip` : undefined}
          tabIndex={0}
          onPointerMove={handlePointerMove}
          onPointerLeave={() => setHover(null)}
          onKeyDown={handleKeyDown}
          onBlur={() => setHover(null)}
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
            <g ref={trace} opacity={paused && connected ? 0.75 : 1}>
              <path d={paths.area} fill={`url(#${id}-fill)`} />
              <path
                d={paths.line}
                fill="none"
                stroke="var(--primary)"
                strokeWidth={1.6}
              />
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
            </g>
          </g>
          {[
            {
              x: left,
              anchor: "start",
              text: "−" + formatDuration(duration / 1000, locale),
            },
            {
              x: left + plotWidth / 2,
              anchor: "middle",
              text: "−" + formatDuration(duration / 2000, locale),
            },
            {
              x: right,
              anchor: "end",
              text:
                paused || !connected
                  ? clockFormat.format(performance.timeOrigin + latest.time)
                  : t("chart.now"),
            },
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
        </svg>
      )}
      {empty && (
        <Empty className="h-full p-0">
          <EmptyHeader>
            <EmptyTitle>
              {t(historyLoaded ? "chart.noHistory" : "chart.loadingHistory")}
            </EmptyTitle>
            {historyLoaded && (
              <EmptyDescription>
                {t("chart.historyDescription")}
              </EmptyDescription>
            )}
          </EmptyHeader>
        </Empty>
      )}
      {width > 0 && !connected && (
        <p
          role="status"
          className="pointer-events-none absolute inset-0 grid place-items-center text-3xl text-muted-foreground"
        >
          {t("common.disconnected")}
        </p>
      )}
      {width > 0 && !paused && connected && !paths.line && (
        <p className="pointer-events-none absolute inset-x-0 top-1/3 text-center text-xs text-muted-foreground">
          {t("chart.waiting")}
        </p>
      )}
      {hovered && (
        <div
          id={`${id}-tooltip`}
          role="tooltip"
          className="pointer-events-none absolute top-2 rounded-md border bg-card px-2 py-1 text-xs text-card-foreground tabular-nums shadow-sm"
          style={{
            left: hover?.x ?? hovered.x,
            transform:
              (hover?.x ?? hovered.x) > width / 2
                ? "translateX(calc(-100% - 8px))"
                : "translateX(8px)",
          }}
        >
          <div className="text-muted-foreground">
            {clockFormat.format(performance.timeOrigin + hovered.time)}
          </div>
          <div>{formatSpeed(hovered.speed, locale)}</div>
        </div>
      )}
    </div>
  )
}
