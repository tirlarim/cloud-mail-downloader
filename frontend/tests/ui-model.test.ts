import assert from "node:assert/strict"
import test from "node:test"
import {
  downloadActions,
  downloadGroup,
  downloadProgress,
  failureMessage,
  formatSize,
  queuedDestination,
  speedParts,
  verificationStatus,
  type Download,
} from "../src/lib/downloads.ts"
import {
  localizations,
  localizeDiagnostic,
  resolveLocale,
} from "../src/lib/i18n.ts"
import { SpeedHistory } from "../src/lib/speed-history.ts"

test("zero-byte files have finite progress and require verification", () => {
  const file = {
    totalBytes: 0,
    downloadedBytes: 0,
    status: "queued",
    verifiedAt: null,
    failure: null,
    error: null,
  } as Download
  assert.equal(downloadProgress(file), 0)
  assert.equal(verificationStatus(file), "details.pending")
  assert.equal(downloadProgress({ ...file, status: "completed" }), 100)
  assert.equal(
    failureMessage({
      ...file,
      failure: "network",
      error: "Connection interrupted",
    }),
    "Connection interrupted"
  )
})

test("missing files can be downloaded again or removed and keep their verification result", () => {
  const file = {
    status: "missing",
    totalBytes: 21,
    downloadedBytes: 21,
    verifiedAt: 123,
    failure: null,
    error: null,
  } as Download
  assert.equal(localizations.en.t(`status.${file.status}`), "File missing")
  assert.equal(downloadGroup(file), "missing")
  assert.deepEqual(downloadActions[file.status], ["remove", "redownload"])
  assert.deepEqual(downloadActions.downloading, ["pause"])
  assert.equal(downloadActions.completed, undefined)
  assert.equal(verificationStatus(file), "details.verified")
  assert.equal(
    verificationStatus({ ...file, verifiedAt: null }),
    "details.pending"
  )
  assert.equal(
    verificationStatus({ ...file, failure: "checksum" }),
    "details.mismatch"
  )
  assert.equal(failureMessage(file), null)
  assert.equal(downloadGroup({ ...file, status: "completed" }), "completed")
  assert.equal(downloadGroup({ ...file, status: "failed" }), "errors")
})

test("language follows the browser by default and accepts explicit overrides", () => {
  assert.equal(resolveLocale("system", "ru-RU"), "ru")
  assert.equal(resolveLocale("system", "ru"), "ru")
  assert.equal(resolveLocale("system", "en-GB"), "en")
  assert.equal(resolveLocale("system", "de-DE"), "en")
  assert.equal(resolveLocale("en", "ru-RU"), "en")
  assert.equal(resolveLocale("ru", "en-US"), "ru")
})

test("Russian formatting keeps the entire number separate from the speed unit", () => {
  const { t } = localizations.ru
  assert.equal(formatSize(1536, "ru"), `1,5\u00a0${t("unit.KiB")}`)
  assert.deepEqual(speedParts(1023.9, "ru"), {
    value: "1\u00a0024",
    unit: t("unit.perSecond", { unit: t("unit.B") }),
  })
  assert.equal(
    localizeDiagnostic("Checksum mismatch. Retrying download (2/3).", t),
    t("error.checksumRetry", { attempt: 2, max: 3 })
  )
})

test("adding an existing destination offers a redownload only for the same missing file", () => {
  const file = {
    name: "file.pkg",
    kind: "document",
    publicId: "example/file",
    totalBytes: 21,
    checksum: "ABCD",
  } as const
  const download = {
    ...file,
    id: "original",
    status: "missing",
    savePath: "/downloads/file.pkg",
  } as Download
  assert.equal(
    queuedDestination([download], download.savePath, file)?.canRedownload,
    true
  )
  assert.equal(queuedDestination([download], "/other/file.pkg", file), null)
  assert.equal(
    queuedDestination(
      [{ ...download, status: "paused" }],
      download.savePath,
      file
    )?.canRedownload,
    false
  )
  assert.equal(
    queuedDestination([download], download.savePath, {
      ...file,
      checksum: "1234",
    })?.canRedownload,
    false
  )
})

test("server histories recover missed samples and preserve missing intervals", () => {
  const history = new SpeedHistory()
  const start = Date.now()
  history.ingest("1m", [
    { time: start, bytesPerSecond: null },
    { time: start + 1000, bytesPerSecond: 1024 },
  ])
  history.ingest("1m", [
    { time: start + 1000, bytesPerSecond: 1024 },
    { time: start + 2000, bytesPerSecond: null },
    { time: start + 3000, bytesPerSecond: 2048 },
  ])
  const result = history.window("1m", start + 3000 - performance.timeOrigin)
  assert.equal(result.samples.length, 4)
  assert.equal(result.samples[2].bytesPerSecond, null)
  assert.equal(result.average, 1536)
  assert.equal(history.cursor("1m"), start + 3000)
  assert.equal(history.latest("1m").peak, 2048)
  history.ingest("1m", [{ time: start + 200_000, bytesPerSecond: 0 }], true)
  assert.equal(
    history.window("1m", start + 200_000 - performance.timeOrigin).samples
      .length,
    1
  )
})
