import { lazy, Suspense, useEffect, useRef, useState } from "react"
import { CloudDownloadIcon } from "lucide-react"

import { AddLinkDialog } from "@/components/add-link-dialog"
import { DownloadDetails } from "@/components/download-details"
import { DownloadQueue } from "@/components/download-queue"
import { Badge } from "@/components/ui/badge"
import { Card } from "@/components/ui/card"
import type { DownloadDestination } from "@/lib/destinations"
import {
  applyDownloadAction,
  createInitialDownloads,
  createSampleDownload,
  tickDownloads,
  totalDownloadSpeed,
  type Download,
  type DemoFile,
  type DownloadAction,
  type DownloadFilter,
} from "@/lib/downloads"

import {
  SpeedHistory,
  liveSampleIntervalMs,
  type TransferCounter,
  type SpeedPeriod,
} from "@/lib/speed-history"

const DownloadSpeedChart = lazy(
  () => import("@/components/download-speed-chart")
)

function createDemoFileHistory(download: Download, counter: TransferCounter) {
  const seconds =
    download.status === "downloading" && download.bytesPerSecond > 0
      ? Math.min(
          60,
          Math.floor(download.activeSeconds),
          Math.floor(download.downloadedBytes / download.bytesPerSecond)
        )
      : 0
  const intervalSeconds = liveSampleIntervalMs / 1000
  const steps = seconds / intervalSeconds
  const rates = Array.from({ length: steps }, (_, index) =>
    index === steps - 1
      ? download.bytesPerSecond
      : download.bytesPerSecond *
        (0.72 + 0.18 * Math.sin(index * 0.31) + 0.1 * Math.cos(index * 0.73))
  )
  let bytes =
    download.downloadedBytes -
    rates.reduce((sum, rate) => sum + rate * intervalSeconds, 0)
  const monitoring =
    download.status !== "completed" && download.status !== "failed"
  const history = new SpeedHistory({
    ...counter,
    time: counter.time - seconds * 1000,
    totalBytes: bytes,
    monitoring,
  })
  for (const [index, rate] of rates.entries()) {
    bytes += rate * intervalSeconds
    history.record({
      ...counter,
      time: counter.time - seconds * 1000 + (index + 1) * liveSampleIntervalMs,
      totalBytes: bytes,
      monitoring,
    })
  }
  return history
}

export default function App() {
  const [{ downloads, counter }, setSimulation] = useState<{
    downloads: Download[]
    counter: TransferCounter
  }>(() => ({
    downloads: createInitialDownloads(Date.now()),
    counter: {
      time: performance.now(),
      totalBytes: 0,
      available: !document.hidden,
      monitoring: true,
    },
  }))
  const [speedHistory] = useState(() => new SpeedHistory(counter))
  const [fileHistories] = useState(
    () =>
      new Map(
        downloads.map((download) => [
          download.id,
          createDemoFileHistory(download, counter),
        ])
      )
  )
  const [speedPeriod, setSpeedPeriod] = useState<SpeedPeriod>("1m")
  const [filter, setFilter] = useState<DownloadFilter>("all")
  const [selectedId, setSelectedId] = useState<string | null>(null)
  const [drafts, setDrafts] = useState<Record<string, string>>({})
  const nextSample = useRef(1)

  useEffect(() => {
    function tick(available: boolean) {
      const time = performance.now()
      const now = Date.now()
      setSimulation(({ downloads, counter }) => {
        if (time <= counter.time) return { downloads, counter }
        const updated = tickDownloads(
          downloads,
          now,
          (time - counter.time) / 1000
        )
        let totalBytes = counter.totalBytes
        for (const [index, download] of updated.entries()) {
          totalBytes += download.sessionBytes - downloads[index].sessionBytes
        }
        const monitoring = updated.some(
          ({ status }) => status !== "completed" && status !== "failed"
        )
        return {
          downloads: updated,
          counter: { time, totalBytes, available, monitoring },
        }
      })
    }

    const timer = window.setInterval(
      () => tick(!document.hidden),
      liveSampleIntervalMs
    )
    const handleVisibility = () => tick(false)
    document.addEventListener("visibilitychange", handleVisibility)
    return () => {
      window.clearInterval(timer)
      document.removeEventListener("visibilitychange", handleVisibility)
    }
  }, [])

  useEffect(() => {
    speedHistory.record(counter)
    for (const download of downloads) {
      const history = fileHistories.get(download.id)
      const sample = {
        ...counter,
        totalBytes: download.downloadedBytes,
        monitoring:
          download.status !== "completed" && download.status !== "failed",
      }
      if (history) history.record(sample)
      else fileHistories.set(download.id, new SpeedHistory(sample))
    }
  }, [counter, downloads, fileHistories, speedHistory])

  function setDownloads(update: (downloads: Download[]) => Download[]) {
    setSimulation((simulation) => ({
      ...simulation,
      downloads: update(simulation.downloads),
    }))
  }

  const selected = downloads.find(({ id }) => id === selectedId)
  const comment = selected ? (drafts[selected.id] ?? selected.comment) : ""

  function selectDownload(id: string) {
    setSelectedId((current) => (current === id ? null : id))
  }

  function updateDownload(id: string, action: DownloadAction) {
    setDownloads((current) =>
      current.map((download) =>
        download.id === id ? applyDownloadAction(download, action) : download
      )
    )
  }

  function addDownload(file: DemoFile, destination: DownloadDestination) {
    const download = createSampleDownload(
      `sample-${nextSample.current++}`,
      Date.now(),
      file,
      { savePath: destination.savePath, saveDirectory: destination.folder.path }
    )
    setDownloads((current) => [...current, download])
    setFilter("all")
  }

  function saveComment() {
    if (!selected) return

    setDownloads((current) =>
      current.map((download) =>
        download.id === selected.id ? { ...download, comment } : download
      )
    )
  }

  return (
    <>
      <header className="border-b bg-card">
        <div className="mx-auto flex w-full max-w-[112rem] flex-wrap items-center gap-3 px-4 py-3 sm:px-6">
          <div className="grid size-9 shrink-0 place-items-center rounded-lg bg-primary text-primary-foreground">
            <CloudDownloadIcon className="size-5" aria-hidden="true" />
          </div>
          <span className="text-sm font-semibold">Cloud Mail Downloader</span>
          <Badge variant="secondary">Demo mode</Badge>
        </div>
      </header>

      <main className="mx-auto grid w-full max-w-[112rem] gap-4 px-4 py-5 sm:px-6 sm:py-6">
        <div className="flex flex-wrap items-center justify-between gap-3">
          <h1 className="text-2xl font-semibold tracking-tight">Downloads</h1>
          <AddLinkDialog onAdd={addDownload} />
        </div>

        <DownloadQueue
          downloads={downloads}
          filter={filter}
          selectedId={selectedId}
          onFilter={setFilter}
          onSelect={selectDownload}
          onAction={updateDownload}
          histories={fileHistories}
        />

        <div id="download-monitor" className="min-w-0">
          {selected ? (
            <DownloadDetails
              key={selected.id}
              download={selected}
              comment={comment}
              onAction={(action) => updateDownload(selected.id, action)}
              onCommentFocus={() => setSelectedId(selected.id)}
              onCommentChange={(value) =>
                setDrafts((current) => ({ ...current, [selected.id]: value }))
              }
              onCommentSave={saveComment}
              onClearSelection={() => setSelectedId(null)}
            />
          ) : (
            <Card className="px-4">
              <Suspense fallback={<p role="status">Loading speed chart…</p>}>
                <DownloadSpeedChart
                  history={speedHistory}
                  currentSpeed={totalDownloadSpeed(downloads)}
                  activeCount={
                    downloads.filter(({ status }) => status === "downloading")
                      .length
                  }
                  period={speedPeriod}
                  onPeriodChange={setSpeedPeriod}
                />
              </Suspense>
            </Card>
          )}
        </div>
      </main>
    </>
  )
}
