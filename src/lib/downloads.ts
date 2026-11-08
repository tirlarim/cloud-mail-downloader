export type DownloadStatus =
  "queued" | "downloading" | "paused" | "verifying" | "completed" | "failed"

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
  verifyUntil: number | null
  checksum: string
  failure: "checksum" | null
  savePath: string
  saveDirectory: string
  comment: string
}

export type DownloadFilter = "all" | "active" | "completed" | "errors"
export type DownloadAction = "pause" | "resume" | "retry"

const KiB = 1024
const MiB = 1024 * KiB
export const GiB = 1024 * MiB
export const TiB = 1024 * GiB
const verificationDuration = 5_000
const demoSaveDirectory = "/Users/demo/Downloads"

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
  downloading: "Downloading",
  paused: "Paused",
  verifying: "Verifying",
  completed: "Completed",
  failed: "Failed",
}

export const downloadActions: Partial<Record<DownloadStatus, DownloadAction>> =
  {
    downloading: "pause",
    paused: "resume",
    failed: "retry",
  }

export type DemoFile = Pick<
  Download,
  "name" | "kind" | "totalBytes" | "bytesPerSecond" | "checksum"
>

export const sampleLink = "https://cloud.mail.ru/public/DEMO/Report01"
export const largeSampleLink = "https://cloud.mail.ru/public/DEMO/StudioArchive"
const demoFiles: Record<string, DemoFile> = {
  [sampleLink]: {
    name: "October project results and budget summary.pdf",
    kind: "document",
    totalBytes: 86 * MiB,
    bytesPerSecond: Math.round(8.6 * MiB),
    checksum:
      "332710b8056c3cf12a4939f09697856f721d0c6855c7d000d0144829d7ebc9ae",
  },
  [largeSampleLink]: {
    name: "Studio footage archive.tar",
    kind: "archive",
    totalBytes: 1.25 * TiB,
    bytesPerSecond: 96 * MiB,
    checksum:
      "b6d4f96f5acc9ade219d73b6505cf39c8da39b1d3b1eb3b4d1f4e1ba4f73e87d",
  },
}

function createDownload(
  file: Pick<
    Download,
    | "id"
    | "name"
    | "kind"
    | "totalBytes"
    | "bytesPerSecond"
    | "checksum"
    | "addedAt"
  >,
  details?: Partial<Download>
): Download {
  return {
    status: "queued",
    downloadedBytes: 0,
    sessionBytes: 0,
    activeSeconds: 0,
    pieceBytes: 16 * MiB,
    parallelConnections: 4,
    maxConnections: 8,
    downloadedAt: null,
    verifiedAt: null,
    verifyUntil: null,
    failure: null,
    savePath: demoSaveDirectory + "/" + file.name,
    saveDirectory: demoSaveDirectory,
    comment: "",
    ...file,
    ...details,
  }
}

export function createInitialDownloads(now: number): Download[] {
  const minutesAgo = (minutes: number) => now - minutes * 60_000
  return [
    createDownload(
      {
        id: "archive",
        name: "Project archive.zip",
        kind: "archive",
        totalBytes: 4 * GiB,
        bytesPerSecond: 24 * MiB,
        addedAt: minutesAgo(10),
        checksum:
          "0c00d3f6bb73669b330c99760a1bef278cac6eb13f33c9eb0bedfded514c0cf1",
      },
      {
        status: "downloading",
        downloadedBytes: 2560 * MiB,
        sessionBytes: 512 * MiB,
        activeSeconds: 256,
        comment: "Archive for the project handoff.",
      }
    ),
    createDownload(
      {
        id: "video",
        name: "Video.mp4",
        kind: "video",
        totalBytes: 750 * MiB,
        bytesPerSecond: 8 * MiB,
        addedAt: minutesAgo(8),
        checksum:
          "418912b4ea0acd50db6a5ced4f1b3940fc3bff5ad91a52b35f08bc961672bfe8",
      },
      {
        status: "downloading",
        downloadedBytes: 210 * MiB,
        sessionBytes: 210 * MiB,
        activeSeconds: 28,
      }
    ),
    createDownload({
      id: "photos",
      name: "Photos.zip",
      kind: "archive",
      totalBytes: 64 * MiB,
      bytesPerSecond: 8 * MiB,
      addedAt: minutesAgo(3),
      checksum:
        "7e06272514abc774b579b4eacdaefe16805a2111f3af1271793218832a84ee7d",
    }),
    createDownload(
      {
        id: "report",
        name: "Report.pdf",
        kind: "document",
        totalBytes: 24 * MiB,
        bytesPerSecond: 4 * MiB,
        addedAt: minutesAgo(16),
        checksum:
          "66e081906dae1040c5cf660fec314fdcc83bd63f64ba7afab6123a7c2fdd6992",
      },
      {
        status: "completed",
        downloadedBytes: 24 * MiB,
        activeSeconds: 6,
        downloadedAt: minutesAgo(15),
        verifiedAt: minutesAgo(14),
      }
    ),
    createDownload(
      {
        id: "materials",
        name: "Project materials.zip",
        kind: "archive",
        totalBytes: 480 * MiB,
        bytesPerSecond: 9 * MiB,
        addedAt: minutesAgo(21),
        checksum:
          "f5e7a3ca3f1c4d9d743b4a7f41a39c6052d9cbde2a17dda6d5b1e36a7e347080",
      },
      {
        status: "failed",
        downloadedBytes: 480 * MiB,
        activeSeconds: 60,
        downloadedAt: minutesAgo(20),
        failure: "checksum",
      }
    ),
  ]
}

export function createSampleDownload(
  id: string,
  now: number,
  file: DemoFile,
  paths: Pick<Download, "savePath" | "saveDirectory">
) {
  return createDownload({ ...file, id, addedAt: now }, paths)
}

export function inspectDemoLink(
  input: string
): { file: DemoFile } | { error: string } {
  const value = input.trim()
  if (!value) return { error: "Enter a file link." }

  const url = URL.canParse(value) ? new URL(value) : null
  if (
    !url ||
    url.origin !== "https://cloud.mail.ru" ||
    url.username ||
    url.password ||
    !/^\/public\/[^/]+\/[^/]+\/?$/.test(url.pathname)
  ) {
    return { error: "Enter a public Mail.ru Cloud link." }
  }

  const file = demoFiles[url.origin + url.pathname.replace(/\/$/, "")]
  return file ? { file } : { error: "Use a sample link in demo mode." }
}

export function applyDownloadAction(
  download: Download,
  action: DownloadAction
): Download {
  if (downloadActions[download.status] !== action) return download

  switch (action) {
    case "pause":
      return { ...download, status: "paused" }
    case "resume":
      return { ...download, status: "downloading" }
    case "retry":
      return {
        ...download,
        status: "queued",
        downloadedBytes: 0,
        sessionBytes: 0,
        activeSeconds: 0,
        downloadedAt: null,
        verifiedAt: null,
        verifyUntil: null,
        failure: null,
      }
  }
}

export function tickDownloads(
  downloads: Download[],
  now: number,
  elapsedSeconds = 1
): Download[] {
  const busy = downloads.some(
    ({ status }) => status === "downloading" || status === "verifying"
  )
  const next = busy
    ? undefined
    : downloads.find(({ status }) => status === "queued")

  return downloads.map((download) => {
    if (
      download.status === "verifying" &&
      download.verifyUntil !== null &&
      now >= download.verifyUntil
    ) {
      return {
        ...download,
        status: "completed",
        verifyUntil: null,
        verifiedAt: now,
      }
    }

    if (download.status !== "downloading" && download !== next) return download

    const elapsed = download === next ? 0 : elapsedSeconds
    const received = Math.min(
      Math.round(download.bytesPerSecond * elapsed),
      download.totalBytes - download.downloadedBytes
    )
    const downloadedBytes = download.downloadedBytes + received
    const activeSeconds =
      download.activeSeconds +
      (download.bytesPerSecond > 0
        ? received / download.bytesPerSecond
        : elapsed)
    const progress = {
      ...download,
      downloadedBytes,
      activeSeconds,
      sessionBytes: download.sessionBytes + received,
    }

    if (downloadedBytes === download.totalBytes) {
      return {
        ...progress,
        status: "verifying",
        downloadedAt: now,
        verifyUntil: now + verificationDuration,
      }
    }

    return { ...progress, status: "downloading" }
  })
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
  return Math.floor((download.downloadedBytes * 100) / download.totalBytes)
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
  const complete =
    download.downloadedBytes === download.totalBytes
      ? total
      : Math.floor(download.downloadedBytes / download.pieceBytes)

  return { total, complete }
}

export function verificationStatus(download: Download) {
  if (download.failure === "checksum") return "Mismatch"
  if (download.verifiedAt !== null) return "Verified"
  if (download.status === "verifying") return "Verifying"
  return "Pending"
}

export function failureMessage(download: Download) {
  if (download.failure === "checksum") return "Checksum did not match."
  return null
}
