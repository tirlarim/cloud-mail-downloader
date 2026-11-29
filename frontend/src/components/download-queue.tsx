import { ArrowDownIcon } from "lucide-react"
import { useRef, useState, type PointerEvent, type KeyboardEvent } from "react"
import { cn } from "cn"

import { DownloadSpeedSparkline } from "@/components/download-speed-sparkline"
import {
  DownloadStatusBadge,
  FileIcon,
  TransferAction,
  TransferProgress,
} from "@/components/transfer-controls"
import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import {
  Card,
  CardAction,
  CardContent,
  CardHeader,
  CardTitle,
} from "@/components/ui/card"
import { Empty, EmptyHeader, EmptyTitle } from "@/components/ui/empty"
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from "@/components/ui/table"
import { ToggleGroup, ToggleGroupItem } from "@/components/ui/toggle-group"
import {
  downloadEta,
  downloadGroup,
  downloadProgress,
  failureMessage,
  formatSize,
  formatSpeed,
  totalDownloadSpeed,
  type Download,
  type DownloadAction,
  type DownloadFilter,
} from "@/lib/downloads"
import type { SpeedHistory } from "@/lib/speed-history"
import { useLocalization } from "@/hooks/use-localization"

const emptyMessages = {
  all: "queue.emptyAll",
  active: "queue.emptyActive",
  completed: "queue.emptyCompleted",
  missing: "queue.emptyMissing",
  errors: "queue.emptyErrors",
} as const
const filters = Object.keys(emptyMessages) as DownloadFilter[]

const columns = [
  { id: "name", minWidth: 160, className: "ps-4" },
  {
    id: "progress",
    minWidth: 128,
    className: "hidden w-[28%] md:table-cell",
  },
  {
    id: "speed",
    minWidth: 172,
    className: "hidden w-[26%] md:table-cell lg:w-[20%]",
  },
  {
    id: "remaining",
    minWidth: 88,
    className: "hidden w-[11%] lg:table-cell",
  },
  {
    id: "action",
    minWidth: 136,
    className: "w-34 pe-4 md:w-36",
  },
] as const

type ColumnId = (typeof columns)[number]["id"]
type ColumnWidths = Partial<Record<ColumnId, number>>

function measureColumns(handle: HTMLElement, column: (typeof columns)[number]) {
  const cell = handle.closest("th")
  const table = cell?.closest("table")
  if (!cell || !table) return null

  const cells = Array.from(
    table.querySelectorAll<HTMLTableCellElement>("thead th")
  ).filter((header) => header.offsetWidth > 0)
  const next = cells[cells.indexOf(cell) + 1]
  const nextColumn = columns.find(({ id }) => id === next?.dataset.column)
  if (!nextColumn) return null

  const tableWidth = table.getBoundingClientRect().width
  const widths: ColumnWidths = {}
  for (const header of cells) {
    widths[header.dataset.column as ColumnId] =
      (header.getBoundingClientRect().width / tableWidth) * 100
  }
  const left = cell.getBoundingClientRect().width
  const right = next.getBoundingClientRect().width

  return {
    widths,
    tableWidth,
    left,
    right,
    column: column.id,
    nextColumn: nextColumn.id,
    minDelta: Math.min(column.minWidth, left) - left,
    maxDelta: right - Math.min(nextColumn.minWidth, right),
  }
}

function ColumnResizeHandle({
  column,
  onResize,
}: {
  column: (typeof columns)[number]
  onResize: (widths: ColumnWidths) => void
}) {
  const { t } = useLocalization()
  const drag = useRef<{
    pointerId: number
    startX: number
    measured: NonNullable<ReturnType<typeof measureColumns>>
  } | null>(null)

  function resize(
    measured: NonNullable<ReturnType<typeof measureColumns>>,
    change: number
  ) {
    const delta = Math.max(
      measured.minDelta,
      Math.min(measured.maxDelta, change)
    )
    onResize({
      ...measured.widths,
      [measured.column]: ((measured.left + delta) / measured.tableWidth) * 100,
      [measured.nextColumn]:
        ((measured.right - delta) / measured.tableWidth) * 100,
    })
  }

  function startDrag(event: PointerEvent<HTMLButtonElement>) {
    if (event.button !== 0 || !event.isPrimary) return
    const measured = measureColumns(event.currentTarget, column)
    if (!measured) return

    event.preventDefault()
    event.currentTarget.setPointerCapture(event.pointerId)
    drag.current = {
      pointerId: event.pointerId,
      startX: event.clientX,
      measured,
    }
  }

  function moveDrag(event: PointerEvent<HTMLButtonElement>) {
    if (drag.current?.pointerId !== event.pointerId) return
    resize(drag.current.measured, event.clientX - drag.current.startX)
  }

  function endDrag(event: PointerEvent<HTMLButtonElement>) {
    if (drag.current?.pointerId !== event.pointerId) return
    drag.current = null
    if (event.currentTarget.hasPointerCapture(event.pointerId)) {
      event.currentTarget.releasePointerCapture(event.pointerId)
    }
  }

  function resizeWithKeyboard(event: KeyboardEvent<HTMLButtonElement>) {
    if (event.key !== "ArrowLeft" && event.key !== "ArrowRight") return
    event.preventDefault()
    const measured = measureColumns(event.currentTarget, column)
    if (measured) resize(measured, event.key === "ArrowRight" ? 10 : -10)
  }

  return (
    <Button
      variant="ghost"
      size="icon-xs"
      className="absolute inset-y-0 right-0 h-full w-3 cursor-col-resize touch-none rounded-none p-0 active:translate-y-0"
      aria-label={t("queue.resizeColumn", { label: t(`queue.${column.id}`) })}
      title={t("queue.resizeHelp")}
      onPointerDown={startDrag}
      onPointerMove={moveDrag}
      onPointerUp={endDrag}
      onPointerCancel={endDrag}
      onLostPointerCapture={() => {
        drag.current = null
      }}
      onKeyDown={resizeWithKeyboard}
    >
      <span aria-hidden="true" className="h-5 w-px bg-border" />
    </Button>
  )
}

type DownloadQueueProps = {
  downloads: Download[]
  filter: DownloadFilter
  selectedId: string | null
  onFilter: (filter: DownloadFilter) => void
  onSelect: (id: string) => void
  onAction: (id: string, action: DownloadAction) => void
  histories: ReadonlyMap<string, SpeedHistory>
  connected: boolean
}

function RowProgress({ download }: { download: Download }) {
  const { locale, t } = useLocalization()
  const running = download.status === "downloading"
  const showProgress =
    running ||
    download.status === "paused" ||
    download.status === "verifying" ||
    download.status === "repairing"
  const error = failureMessage(download, locale)

  return (
    <div className="flex flex-col gap-1.5">
      <div className="flex flex-wrap items-center justify-between gap-1">
        <DownloadStatusBadge status={download.status} />
        {showProgress && (
          <span className="text-xs tabular-nums">
            {downloadProgress(download)}%
          </span>
        )}
      </div>
      {showProgress && <TransferProgress download={download} />}
      {error && <span className="text-xs text-destructive">{error}</span>}
      {running && (
        <span className="text-xs text-muted-foreground tabular-nums lg:hidden">
          {t("queue.timeLeft", { time: downloadEta(download, locale) })}
        </span>
      )}
    </div>
  )
}

export function DownloadQueue({
  downloads,
  filter,
  selectedId,
  onFilter,
  onSelect,
  onAction,
  histories,
  connected,
}: DownloadQueueProps) {
  const { locale, t } = useLocalization()
  const [widths, setWidths] = useState<ColumnWidths>({})
  const counts = {
    all: downloads.length,
    active: 0,
    completed: 0,
    missing: 0,
    errors: 0,
  }
  for (const download of downloads) {
    counts[downloadGroup(download)] += 1
  }

  const visible = downloads.filter(
    (download) => filter === "all" || downloadGroup(download) === filter
  )

  return (
    <Card size="sm" className="gap-2 pb-0">
      <CardHeader className="gap-2">
        <CardTitle className="sr-only">{t("queue.title")}</CardTitle>
        <div className="col-span-full flex flex-wrap items-center justify-between gap-2">
          <ToggleGroup
            aria-label={t("queue.filters")}
            size="sm"
            spacing={1}
            value={[filter]}
            className="max-w-full flex-wrap"
            onValueChange={(values) => {
              const next = filters.find((id) => id === values[0])
              if (next) onFilter(next)
            }}
          >
            {filters.map((id) => (
              <ToggleGroupItem key={id} value={id}>
                {t(`queue.${id}`)}
                <Badge variant="secondary" className="tabular-nums">
                  {counts[id]}
                </Badge>
              </ToggleGroupItem>
            ))}
          </ToggleGroup>
          <CardAction className="m-0 flex items-center gap-1 self-center text-sm font-medium text-primary tabular-nums">
            <ArrowDownIcon className="size-4" aria-hidden="true" />
            <span className="text-xs text-muted-foreground">
              {t("queue.total")}
            </span>
            {formatSpeed(totalDownloadSpeed(downloads), locale)}
          </CardAction>
        </div>
      </CardHeader>

      <CardContent className="p-0">
        {visible.length === 0 ? (
          <Empty>
            <EmptyHeader>
              <EmptyTitle>{t(emptyMessages[filter])}</EmptyTitle>
            </EmptyHeader>
          </Empty>
        ) : (
          <Table aria-label={t("queue.title")} className="table-fixed">
            <TableHeader>
              <TableRow>
                {columns.map((column, index) => (
                  <TableHead
                    key={column.id}
                    scope="col"
                    data-column={column.id}
                    className={cn("relative", column.className)}
                    style={{
                      width:
                        widths[column.id] === undefined
                          ? undefined
                          : `${widths[column.id]}%`,
                    }}
                  >
                    <span className="pe-3">{t(`queue.${column.id}`)}</span>
                    {index < columns.length - 1 && (
                      <ColumnResizeHandle
                        column={column}
                        onResize={setWidths}
                      />
                    )}
                  </TableHead>
                ))}
              </TableRow>
            </TableHeader>
            <TableBody>
              {visible.map((download) => {
                const history =
                  download.status === "downloading" ||
                  download.status === "paused"
                    ? histories.get(download.id)
                    : undefined
                const speed =
                  download.status === "downloading"
                    ? download.bytesPerSecond
                    : null
                return (
                  <TableRow
                    key={download.id}
                    data-state={
                      download.id === selectedId ? "selected" : undefined
                    }
                    className="cursor-pointer"
                    onClick={() => onSelect(download.id)}
                  >
                    <TableCell className="ps-4 whitespace-normal">
                      <div className="flex min-w-0 items-center gap-2.5">
                        <FileIcon name={download.name} kind={download.kind} />
                        <div className="min-w-0">
                          <Button
                            variant="link"
                            className="h-auto max-w-full justify-start p-0 text-left whitespace-normal"
                            aria-pressed={download.id === selectedId}
                            aria-controls="download-monitor"
                          >
                            <span className="wrap-anywhere">
                              {download.name}
                            </span>
                          </Button>
                          <div className="text-xs text-muted-foreground tabular-nums">
                            {t("queue.downloadedOf", {
                              downloaded: formatSize(
                                download.downloadedBytes,
                                locale
                              ),
                              total: formatSize(download.totalBytes, locale),
                            })}
                          </div>
                        </div>
                      </div>
                      <div className="mt-2 md:hidden">
                        <RowProgress download={download} />
                        {history && (
                          <div className="mt-2 flex">
                            <DownloadSpeedSparkline
                              history={history}
                              fileName={download.name}
                              speed={speed}
                              connected={connected}
                            />
                          </div>
                        )}
                      </div>
                    </TableCell>
                    <TableCell className="hidden whitespace-normal md:table-cell">
                      <RowProgress download={download} />
                    </TableCell>
                    <TableCell className="hidden text-muted-foreground tabular-nums md:table-cell">
                      {history ? (
                        <DownloadSpeedSparkline
                          history={history}
                          fileName={download.name}
                          speed={speed}
                          connected={connected}
                        />
                      ) : speed === null ? (
                        "—"
                      ) : (
                        formatSpeed(speed, locale)
                      )}
                    </TableCell>
                    <TableCell className="hidden text-muted-foreground tabular-nums lg:table-cell">
                      {downloadEta(download, locale)}
                    </TableCell>
                    <TableCell className="pe-4">
                      <TransferAction
                        download={download}
                        onAction={(action) => onAction(download.id, action)}
                      />
                    </TableCell>
                  </TableRow>
                )
              })}
            </TableBody>
          </Table>
        )}
      </CardContent>
    </Card>
  )
}
