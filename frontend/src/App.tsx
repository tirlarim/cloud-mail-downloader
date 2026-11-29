import {
  lazy,
  Suspense,
  useCallback,
  useEffect,
  useRef,
  useState,
  useSyncExternalStore,
} from "react"
import { CloudDownloadIcon } from "lucide-react"
import { useTheme } from "next-themes"
import { AddLinkDialog } from "@/components/add-link-dialog"
import { DownloadDetails } from "@/components/download-details"
import { DownloadQueue } from "@/components/download-queue"
import { SettingsDialog } from "@/components/settings-dialog"
import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import { Card } from "@/components/ui/card"
import { FieldError } from "@/components/ui/field"
import { LocaleContext } from "@/hooks/use-localization"
import { usePolling } from "@/hooks/use-polling"
import { api } from "@/lib/api"
import {
  describeError,
  localizations,
  localizeError,
  resolveLocale,
  type MessageError,
} from "@/lib/i18n"
import { canUseFinder } from "@/lib/paths"
import type { DownloadDestination } from "@/lib/destinations"
import {
  updateSettings,
  type AppSettings,
  type SettingsUpdate,
} from "@/lib/settings"
import {
  downloadGroup,
  totalDownloadSpeed,
  type Download,
  type RemoteFile,
  type DownloadAction,
  type DownloadFilter,
} from "@/lib/downloads"
import {
  SpeedHistory,
  liveSampleIntervalMs,
  speedPeriods,
  type SpeedSnapshot,
  type SpeedPeriod,
} from "@/lib/speed-history"

const DownloadSpeedChart = lazy(
  () => import("@/components/download-speed-chart")
)

function subscribeToSystemLanguage(notify: () => void) {
  window.addEventListener("languagechange", notify)
  return () => window.removeEventListener("languagechange", notify)
}

export default function App() {
  const { setTheme } = useTheme()
  const [downloads, setDownloads] = useState<Download[]>([])
  const [loading, setLoading] = useState(true)
  const [connectionError, setConnectionError] = useState(false)
  const [actionError, setActionError] = useState<MessageError | null>(null)
  const [finderAvailable, setFinderAvailable] = useState(false)
  const [speedHistory] = useState(() => new SpeedHistory())
  const [fileHistories] = useState(() => new Map<string, SpeedHistory>())
  const [settings, setSettings] = useState<AppSettings | null>(null)
  const [settingsError, setSettingsError] = useState<MessageError | null>(null)
  const [selectedPeriod, setSelectedPeriod] = useState<SpeedPeriod | null>(null)
  const [chartPeriodError, setChartPeriodError] = useState(false)
  const chartWrite = useRef(Promise.resolve())
  const speedPeriod = selectedPeriod ?? settings?.chartPeriod ?? "1m"
  const pauseChartWhenIdle = settings?.pauseChartWhenIdle ?? true
  const [chartWidth, setChartWidth] = useState(1000)
  const [filter, setFilter] = useState<DownloadFilter>("all")
  const [selectedId, setSelectedId] = useState<string | null>(null)
  const [drafts, setDrafts] = useState<Record<string, string>>({})
  const selected = downloads.find(({ id }) => id === selectedId)
  const activeCount = downloads.filter(
    ({ status }) => status === "downloading"
  ).length
  const comment = selected ? (drafts[selected.id] ?? selected.comment) : ""
  const systemLanguage = useSyncExternalStore(
    subscribeToSystemLanguage,
    () => navigator.language
  )
  const locale = resolveLocale(settings?.language ?? "system", systemLanguage)
  const localization = localizations[locale]
  const { t } = localization
  useEffect(() => {
    document.documentElement.lang = locale
  }, [locale])

  const loadSettings = useCallback(async (signal?: AbortSignal) => {
    setSettingsError(null)
    try {
      const result = await api<AppSettings>("/settings", { signal })
      if (!signal?.aborted) setSettings(result)
    } catch (error) {
      if (!signal?.aborted) {
        setSettingsError(describeError(error, "app.loadSettingsError"))
      }
    }
  }, [])
  usePolling(loadSettings, null)

  const savedTheme = settings?.theme
  useEffect(() => {
    if (savedTheme) setTheme(savedTheme)
  }, [savedTheme, setTheme])

  async function saveAppSettings(update: SettingsUpdate) {
    setSettings(await updateSettings(update))
  }

  function changeSpeedPeriod(period: SpeedPeriod) {
    setSelectedPeriod(period)
    setChartPeriodError(false)
    const save = chartWrite.current.then(async () => {
      try {
        await updateSettings({ chartPeriod: period })
      } catch {
        if (chartWrite.current === save) setChartPeriodError(true)
      }
    })
    chartWrite.current = save
  }

  const refresh = useCallback(
    async (signal?: AbortSignal) => {
      const result = await api<{
        downloads: Download[]
        finderAvailable?: boolean
      }>("/downloads", {
        signal,
      })
      if (signal?.aborted) return
      for (const download of result.downloads) {
        if (!fileHistories.has(download.id))
          fileHistories.set(download.id, new SpeedHistory())
      }
      const ids = new Set(result.downloads.map((d) => d.id))
      for (const id of fileHistories.keys())
        if (!ids.has(id)) fileHistories.delete(id)
      setDownloads(result.downloads)
      setFinderAvailable(
        canUseFinder(result.finderAvailable === true, window.location.hostname)
      )
      setLoading(false)
      setConnectionError(false)
    },
    [fileHistories]
  )
  const pollQueue = useCallback(
    async (signal: AbortSignal) => {
      try {
        await refresh(signal)
      } catch {
        if (!signal.aborted) {
          setConnectionError(true)
          setLoading(false)
        }
      }
    },
    [refresh]
  )
  usePolling(pollQueue, 500)

  const pollSpeed = useCallback(
    async (signal: AbortSignal, initial: boolean) => {
      try {
        const cursor = speedHistory.cursor(speedPeriod)
        const full =
          initial ||
          cursor === undefined ||
          Date.now() - cursor > speedPeriods[speedPeriod].seconds * 1000
        const query = new URLSearchParams({
          period: speedPeriod,
          maxPoints: String(chartWidth),
        })
        if (!pauseChartWhenIdle) query.set("includeIdle", "true")
        if (!full) query.set("since", String(cursor))
        const response = await api<SpeedSnapshot>(`/speed?${query}`, { signal })
        if (!signal.aborted) {
          speedHistory.ingestSnapshot(speedPeriod, response, full)
        }
      } catch {
        /* Queue polling reports connection errors. */
      }
    },
    [speedHistory, speedPeriod, chartWidth, pauseChartWhenIdle]
  )
  usePolling(
    pollSpeed,
    !connectionError && (activeCount > 0 || !pauseChartWhenIdle)
      ? liveSampleIntervalMs
      : null,
    !selected && !loading
  )

  const visibleIds = downloads
    .filter((d) => filter === "all" || downloadGroup(d) === filter)
    .map((d) => `${d.id}:${d.status}`)
    .join(",")
  const pollFiles = useCallback(
    async (signal: AbortSignal, initial: boolean) => {
      if (!visibleIds) return
      try {
        const allIds = visibleIds
          .split(",")
          .filter((entry) => initial || entry.endsWith(":downloading"))
          .map((entry) => entry.split(":")[0])
        const batches = Array.from(
          { length: Math.ceil(allIds.length / 200) },
          (_, index) => allIds.slice(index * 200, (index + 1) * 200)
        )
        await Promise.all(
          batches.map(async (ids) => {
            const cursors = ids.map((id) => fileHistories.get(id)?.cursor("1m"))
            const since =
              initial || cursors.some((c) => c === undefined)
                ? undefined
                : Math.min(...(cursors as number[]))
            const response = await api<{
              files: Record<string, SpeedSnapshot>
            }>("/speed/files", {
              method: "POST",
              signal,
              body: JSON.stringify({ ids, since }),
            })
            if (!signal.aborted)
              for (const [id, snapshot] of Object.entries(response.files))
                fileHistories.get(id)?.ingestSnapshot("1m", snapshot, initial)
          })
        )
      } catch {
        /* Queue polling reports connection errors. */
      }
    },
    [fileHistories, visibleIds]
  )
  usePolling(
    pollFiles,
    activeCount > 0 && !connectionError ? liveSampleIntervalMs : null,
    !loading
  )

  function selectDownload(id: string) {
    setSelectedId((current) => (current === id ? null : id))
  }
  function showDownload(id: string) {
    setFilter("all")
    setSelectedId(id)
  }
  function requestDownloadAction(
    id: string,
    action: Exclude<DownloadAction, "remove">
  ) {
    return api(`/downloads/${id}/actions`, {
      method: "POST",
      body: JSON.stringify({ action }),
    })
  }
  async function updateDownload(id: string, action: DownloadAction) {
    setActionError(null)
    try {
      if (action === "remove") {
        await api(`/downloads/${id}`, { method: "DELETE" })
        setSelectedId((current) => (current === id ? null : current))
        setDrafts((current) => {
          const next = { ...current }
          delete next[id]
          return next
        })
      } else {
        await requestDownloadAction(id, action)
      }
      await refresh()
    } catch (error) {
      setActionError(describeError(error, "app.updateDownloadError"))
    }
  }
  async function addDownload(
    file: RemoteFile,
    destination: DownloadDestination
  ) {
    await api("/downloads", {
      method: "POST",
      body: JSON.stringify({
        link: `https://cloud.mail.ru/public/${file.publicId}`,
        directory: destination.folder.path,
      }),
    })
    await refresh()
    setFilter("all")
  }
  async function redownloadFromAdd(id: string) {
    await requestDownloadAction(id, "redownload")
    showDownload(id)
    await refresh()
  }
  async function saveComment() {
    if (!selected) return
    setActionError(null)
    try {
      await api(`/downloads/${selected.id}/comment`, {
        method: "PUT",
        body: JSON.stringify({ comment }),
      })
      await refresh()
      setDrafts((current) => {
        const next = { ...current }
        delete next[selected.id]
        return next
      })
    } catch (error) {
      setActionError(describeError(error, "app.saveCommentError"))
      throw error
    }
  }

  return (
    <LocaleContext.Provider value={localization}>
      <header className="border-b bg-card">
        <div className="mx-auto flex w-full max-w-[112rem] flex-wrap items-center gap-3 px-4 py-3 sm:px-6">
          <div className="flex items-center gap-3">
            <div className="grid size-9 shrink-0 place-items-center rounded-lg bg-primary text-primary-foreground">
              <CloudDownloadIcon className="size-5" aria-hidden="true" />
            </div>
            <span className="text-sm font-semibold">Cloud Mail Downloader</span>
          </div>
          {connectionError && (
            <Badge variant="destructive">{t("common.disconnected")}</Badge>
          )}
          <div className="ml-auto flex items-center">
            <SettingsDialog
              settings={settings}
              loadError={settingsError && localizeError(settingsError, t)}
              onRetry={() => void loadSettings()}
              onSave={saveAppSettings}
            />
          </div>
        </div>
      </header>

      <main className="mx-auto grid w-full max-w-[112rem] gap-4 px-4 py-5 sm:px-6 sm:py-6">
        <div className="flex flex-wrap items-center justify-between gap-3">
          <h1 className="text-2xl font-semibold tracking-tight">
            {t("common.downloads")}
          </h1>
          <AddLinkDialog
            defaultDirectory={settings?.defaultDirectory ?? null}
            downloads={downloads}
            onAdd={addDownload}
            onRedownload={redownloadFromAdd}
            onShowDownload={showDownload}
          />
        </div>

        {actionError && (
          <p role="alert" className="text-sm text-destructive">
            {localizeError(actionError, t)}
          </p>
        )}
        {loading && (
          <p role="status" className="text-sm text-muted-foreground">
            {t("app.connecting")}
          </p>
        )}

        <DownloadQueue
          downloads={downloads}
          filter={filter}
          selectedId={selectedId}
          onFilter={setFilter}
          onSelect={selectDownload}
          onAction={(id, action) => void updateDownload(id, action)}
          histories={fileHistories}
          connected={!connectionError}
        />

        <div id="download-monitor" className="min-w-0">
          {selected ? (
            <DownloadDetails
              key={selected.id}
              download={selected}
              comment={comment}
              canRevealPaths={finderAvailable && !connectionError}
              onAction={(action) => void updateDownload(selected.id, action)}
              onCommentFocus={() => setSelectedId(selected.id)}
              onCommentChange={(value) =>
                setDrafts((current) => ({ ...current, [selected.id]: value }))
              }
              onCommentSave={saveComment}
              onClearSelection={() => setSelectedId(null)}
            />
          ) : (
            <Card className="px-4">
              <Suspense fallback={<p role="status">{t("app.loadingChart")}</p>}>
                <DownloadSpeedChart
                  history={speedHistory}
                  currentSpeed={totalDownloadSpeed(downloads)}
                  activeCount={activeCount}
                  pauseWhenIdle={pauseChartWhenIdle}
                  period={speedPeriod}
                  onPeriodChange={changeSpeedPeriod}
                  onWidthChange={setChartWidth}
                  connected={!connectionError}
                />
              </Suspense>
              {chartPeriodError && (
                <div className="flex flex-wrap items-center gap-2">
                  <FieldError>{t("app.saveChartPeriodError")}</FieldError>
                  <Button
                    size="sm"
                    variant="outline"
                    onClick={() => changeSpeedPeriod(speedPeriod)}
                  >
                    {t("common.retry")}
                  </Button>
                </div>
              )}
            </Card>
          )}
        </div>
      </main>
    </LocaleContext.Provider>
  )
}
