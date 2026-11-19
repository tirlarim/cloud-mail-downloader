import {
  DownloadIcon,
  FileArchiveIcon,
  FileTextIcon,
  FileVideoIcon,
  PauseIcon,
  PlayIcon,
  RotateCwIcon,
  Trash2Icon,
} from "lucide-react"
import { cn } from "cn"

import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import { Progress } from "@/components/ui/progress"
import {
  downloadActions,
  downloadProgress,
  statusLabels,
  type Download,
  type DownloadAction,
} from "@/lib/downloads"
import { liveSampleIntervalMs } from "@/lib/speed-history"

const fileIcons = {
  archive: FileArchiveIcon,
  video: FileVideoIcon,
  document: FileTextIcon,
}

const actions = {
  pause: { label: "Pause", Icon: PauseIcon },
  resume: { label: "Resume", Icon: PlayIcon },
  retry: { label: "Retry", Icon: RotateCwIcon },
  redownload: { label: "Download again", Icon: DownloadIcon },
  remove: { label: "Remove from history", Icon: Trash2Icon },
}

export function FileIcon({ name, kind }: Pick<Download, "name" | "kind">) {
  const Icon = /\.zip\.\d{3,}$/i.test(name) ? FileArchiveIcon : fileIcons[kind]
  return (
    <span className="grid size-9 shrink-0 place-items-center rounded-lg bg-accent text-accent-foreground">
      <Icon className="size-4" aria-hidden="true" />
    </span>
  )
}

export function DownloadStatusBadge({
  status,
}: {
  status: Download["status"]
}) {
  const variant =
    status === "failed" || status === "missing"
      ? "destructive"
      : status === "downloading" ||
          status === "verifying" ||
          status === "repairing"
        ? "default"
        : "secondary"

  return <Badge variant={variant}>{statusLabels[status]}</Badge>
}

export function TransferProgress({ download }: { download: Download }) {
  const verifying =
    download.status === "verifying" || download.status === "repairing"
  const fraction = verifying
    ? Math.max(0, Math.min(1, download.verificationProgress))
    : download.totalBytes === 0
      ? download.status === "completed"
        ? 1
        : 0
      : Math.min(1, download.downloadedBytes / download.totalBytes)

  return (
    <Progress
      value={fraction * 100}
      aria-label={`${download.status === "repairing" ? "Recovery" : verifying ? "Verification" : "Download"} progress for ${download.name}`}
      aria-valuetext={`${downloadProgress(download)}%`}
      indicatorProps={{
        className: cn(
          "origin-left transition-none rtl:origin-right",
          (download.status === "downloading" || verifying) &&
            "ease-linear motion-safe:transition-transform"
        ),
        style: {
          width: "100%",
          transform: `scaleX(${fraction})`,
          transitionDuration: `${liveSampleIntervalMs}ms`,
        },
      }}
    />
  )
}

export function TransferAction({
  download,
  onAction,
}: {
  download: Download
  onAction: (action: DownloadAction) => void
}) {
  const availableActions = downloadActions[download.status]
  if (!availableActions) return null

  return (
    <div className="flex items-center gap-1">
      {availableActions.map((action) => {
        const { label, Icon } = actions[action]
        const iconOnly = action === "redownload" || action === "remove"
        return (
          <Button
            key={action}
            variant="outline"
            size={iconOnly ? "icon-sm" : "sm"}
            aria-label={`${label} — ${download.name}`}
            title={label}
            onClick={(event) => {
              event.stopPropagation()
              onAction(action)
            }}
          >
            <Icon
              data-icon={iconOnly ? undefined : "inline-start"}
              aria-hidden="true"
            />
            {!iconOnly && label}
          </Button>
        )
      })}
    </div>
  )
}
