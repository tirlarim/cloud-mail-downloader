import { localizations, localizeDiagnostic, type Locale } from "./i18n.ts"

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

function numberFormats(locale: string) {
  return {
    whole: new Intl.NumberFormat(locale, { maximumFractionDigits: 0 }),
    compact: new Intl.NumberFormat(locale, { maximumFractionDigits: 1 }),
    one: new Intl.NumberFormat(locale, {
      minimumFractionDigits: 1,
      maximumFractionDigits: 1,
    }),
    two: new Intl.NumberFormat(locale, {
      minimumFractionDigits: 2,
      maximumFractionDigits: 2,
    }),
  }
}

export const downloadNumbers = {
  en: numberFormats("en-US"),
  ru: numberFormats("ru-RU"),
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

function sizeParts(
  bytes: number,
  locale: Locale,
  precision: "compact" | "one"
) {
  const { t } = localizations[locale]
  const formats = downloadNumbers[locale]
  const number = formats[precision]
  if (bytes >= TiB)
    return { value: formats.two.format(bytes / TiB), unit: t("unit.TiB") }
  if (bytes >= GiB)
    return { value: formats.two.format(bytes / GiB), unit: t("unit.GiB") }
  if (bytes >= MiB)
    return { value: number.format(bytes / MiB), unit: t("unit.MiB") }
  if (bytes >= KiB)
    return { value: number.format(bytes / KiB), unit: t("unit.KiB") }
  return { value: formats.whole.format(bytes), unit: t("unit.B") }
}

export function formatSize(
  bytes: number,
  locale: Locale,
  precision: "compact" | "one" = "compact"
) {
  const { value, unit } = sizeParts(bytes, locale, precision)
  return `${value}\u00a0${unit}`
}

export function speedParts(bytesPerSecond: number, locale: Locale) {
  const { value, unit } = sizeParts(bytesPerSecond, locale, "one")
  return { value, unit: localizations[locale].t("unit.perSecond", { unit }) }
}

export function formatSpeed(bytesPerSecond: number, locale: Locale) {
  const { value, unit } = speedParts(bytesPerSecond, locale)
  return `${value}\u00a0${unit}`
}

export function formatDuration(seconds: number, locale: Locale) {
  const { t } = localizations[locale]
  const parts: string[] = []
  for (const [unit, length] of [
    ["d", 86400],
    ["h", 3600],
    ["m", 60],
    ["s", 1],
  ] as const) {
    const value = Math.floor(seconds / length)
    if (value) parts.push(t(`unit.${unit}`, { value }))
    seconds %= length
  }
  return parts.slice(0, 2).join(" ") || t("unit.s", { value: 0 })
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

export function downloadEta(download: Download, locale: Locale) {
  if (download.status !== "downloading") return "—"
  if (download.bytesPerSecond === 0) return "∞"
  return formatDuration(
    Math.ceil(
      (download.totalBytes - download.downloadedBytes) / download.bytesPerSecond
    ),
    locale
  )
}

export function downloadPieces(download: Download) {
  const total = Math.ceil(download.totalBytes / download.pieceBytes)
  const complete = Math.min(total, download.completedPieces)

  return { total, complete }
}

export function verificationStatus(download: Download) {
  if (download.status === "repairing") return "status.repairing"
  if (download.failure === "checksum") return "details.mismatch"
  if (download.verifiedAt !== null) return "details.verified"
  if (download.status === "verifying") return "status.verifying"
  return "details.pending"
}

export function failureMessage(download: Download, locale: Locale = "en") {
  const { t } = localizations[locale]
  if (
    download.failure === "checksum" &&
    download.error?.includes("Automatic redownload is disabled")
  ) {
    return t("error.checksum")
  }
  if (download.error != null) return localizeDiagnostic(download.error, t)
  return download.failure === "checksum" ? t("error.checksum") : null
}
