export type DownloadStatus =
  | "queued"
  | "resolving"
  | "retry_waiting"
  | "downloading"
  | "paused"
  | "verifying"
  | "repairing"
  | "completed"
  | "missing"
  | "failed"

export type Download = {
  id: string
  name: string
  kind: "archive" | "video" | "document"
  status: DownloadStatus
  totalBytes: number
  downloadedBytes: number
  sessionBytes: number
  bytesPerSecond: number
  activeSeconds: number
  pieceBytes: number
  parallelConnections: number
  maxConnections: number
  addedAt: number
  downloadedAt: number | null
  verifiedAt: number | null
  verificationProgress: number
  completedPieces: number
  error: string | null
  publicId: string
  checksum: string
  failure: string | null
  savePath: string
  saveDirectory: string
  comment: string
}

export type DownloadFilter =
  "all" | "active" | "completed" | "missing" | "errors"
export type DownloadAction =
  "pause" | "resume" | "retry" | "redownload" | "remove"

const KiB = 1024
const MiB = 1024 * KiB
export const GiB = 1024 * MiB
export const TiB = 1024 * GiB

const whole = new Intl.NumberFormat("en-US", { maximumFractionDigits: 0 })
const upToOne = new Intl.NumberFormat("en-US", { maximumFractionDigits: 1 })
const one = new Intl.NumberFormat("en-US", {
  minimumFractionDigits: 1,
  maximumFractionDigits: 1,
})
const two = new Intl.NumberFormat("en-US", {
  minimumFractionDigits: 2,
  maximumFractionDigits: 2,
})

export const statusLabels: Record<DownloadStatus, string> = {
  queued: "Queued",
  resolving: "Resolving",
  retry_waiting: "Retrying",
  downloading: "Downloading",
  paused: "Paused",
  verifying: "Verifying",
  repairing: "Repairing",
  completed: "Completed",
  missing: "File missing",
  failed: "Failed",
}

export const downloadActions: Partial<
  Record<DownloadStatus, readonly DownloadAction[]>
> = {
  queued: ["pause"],
  resolving: ["pause"],
  retry_waiting: ["pause"],
  verifying: ["pause"],
  repairing: ["pause"],
  downloading: ["pause"],
  paused: ["resume"],
  failed: ["retry"],
  missing: ["remove", "redownload"],
}

export type RemoteFile = Pick<
  Download,
  "name" | "kind" | "totalBytes" | "checksum"
> & { publicId: string }

export function queuedDestination(
  downloads: readonly Download[],
  savePath: string,
  file: RemoteFile
) {
  const download = downloads.find((entry) => entry.savePath === savePath)
  if (!download) return null
  const sameFile =
    download.publicId === file.publicId &&
    download.name === file.name &&
    download.kind === file.kind &&
    download.totalBytes === file.totalBytes &&
    download.checksum === file.checksum
  return {
    download,
    sameFile,
    canRedownload: sameFile && download.status === "missing",
  }
}

export function totalDownloadSpeed(downloads: Download[]) {
  return downloads.reduce(
    (total, download) =>
      download.status === "downloading"
        ? total + download.bytesPerSecond
        : total,
    0
  )
}

export function downloadGroup(
  download: Download
): Exclude<DownloadFilter, "all"> {
  if (download.status === "completed") return "completed"
  if (download.status === "missing") return "missing"
  if (download.status === "failed") return "errors"
  return "active"
}

export function formatSize(
  bytes: number,
  precision: "compact" | "one" = "compact"
) {
  const number = precision === "one" ? one : upToOne
  if (bytes >= TiB) return two.format(bytes / TiB) + " TiB"
  if (bytes >= GiB) return two.format(bytes / GiB) + " GiB"
  if (bytes >= MiB) return number.format(bytes / MiB) + " MiB"
  if (bytes >= KiB) return number.format(bytes / KiB) + " KiB"
  return whole.format(bytes) + " B"
}

export function formatSpeed(bytesPerSecond: number) {
  return formatSize(bytesPerSecond, "one") + "/s"
}

export function formatDuration(seconds: number) {
  const parts: string[] = []
  for (const [unit, length] of [
    ["d", 86400],
    ["h", 3600],
    ["m", 60],
    ["s", 1],
  ] as const) {
    const value = Math.floor(seconds / length)
    if (value) parts.push(value + unit)
    seconds %= length
  }
  return parts.slice(0, 2).join(" ") || "0s"
}

export function formatTimestamp(timestamp: number | null) {
  if (timestamp === null) return "—"
  const date = new Date(timestamp)
  const pad = (value: number) => String(value).padStart(2, "0")
  return (
    pad(date.getDate()) +
    "." +
    pad(date.getMonth() + 1) +
    "." +
    date.getFullYear() +
    " " +
    pad(date.getHours()) +
    ":" +
    pad(date.getMinutes())
  )
}

export function downloadProgress(download: Download) {
  if (download.status === "verifying" || download.status === "repairing") {
    return Math.floor(
      Math.max(0, Math.min(1, download.verificationProgress)) * 100
    )
  }
  return download.totalBytes === 0
    ? download.status === "completed"
      ? 100
      : 0
    : Math.min(
        100,
        Math.floor((download.downloadedBytes * 100) / download.totalBytes)
      )
}

export function downloadEta(download: Download) {
  if (download.status !== "downloading") return "—"
  if (download.bytesPerSecond === 0) return "∞"
  return formatDuration(
    Math.ceil(
      (download.totalBytes - download.downloadedBytes) / download.bytesPerSecond
    )
  )
}

export function downloadPieces(download: Download) {
  const total = Math.ceil(download.totalBytes / download.pieceBytes)
  const complete = Math.min(total, download.completedPieces)

  return { total, complete }
}

export function verificationStatus(download: Download) {
  if (download.status === "repairing") return "Repairing"
  if (download.failure === "checksum") return "Mismatch"
  if (download.verifiedAt !== null) return "Verified"
  if (download.status === "verifying") return "Verifying"
  return "Pending"
}

export function failureMessage(download: Download) {
  if (
    download.failure === "checksum" &&
    download.error?.includes("Automatic redownload is disabled")
  ) {
    return "Checksum did not match."
  }
  return (
    download.error ??
    (download.failure === "checksum" ? "Checksum did not match." : null)
  )
}
