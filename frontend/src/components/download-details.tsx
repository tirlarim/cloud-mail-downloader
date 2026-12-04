import { useState, type ReactNode } from "react"
import { XIcon } from "lucide-react"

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
  CardDescription,
  CardFooter,
  CardHeader,
  CardTitle,
} from "@/components/ui/card"
import { Field, FieldGroup, FieldLabel } from "@/components/ui/field"
import { Separator } from "@/components/ui/separator"
import { Textarea } from "@/components/ui/textarea"
import { useLocalization } from "@/hooks/use-localization"
import { api } from "@/lib/api"
import { describeError, localizeError, type MessageError } from "@/lib/i18n"
import type { PathTarget } from "@/lib/paths"
import {
  downloadEta,
  downloadPieces,
  downloadProgress,
  failureMessage,
  formatDuration,
  formatSize,
  formatSpeed,
  formatTimestamp,
  verificationStatus,
  type Download,
  type DownloadAction,
} from "@/lib/downloads"

function DetailField({
  label,
  children,
}: {
  label: string
  children: ReactNode
}) {
  return (
    <div className="min-w-0">
      <dt className="text-xs text-muted-foreground">{label}</dt>
      <dd className="mt-1 text-sm font-normal wrap-anywhere tabular-nums">
        {children}
      </dd>
    </div>
  )
}

function DownloadPath({
  path,
  downloadId,
  target,
  canReveal,
}: {
  path: string
  downloadId: string
  target: PathTarget
  canReveal: boolean
}) {
  const { t } = useLocalization()
  const [copied, setCopied] = useState(false)
  const [error, setError] = useState<MessageError | null>(null)
  const [pending, setPending] = useState(false)
  const label = canReveal
    ? target === "file"
      ? t("details.showFile")
      : t("details.openFolder")
    : target === "file"
      ? t("details.copyFile")
      : t("details.copyFolder")

  async function activate() {
    setCopied(false)
    setError(null)
    setPending(true)
    try {
      if (canReveal) {
        await api(`/downloads/${encodeURIComponent(downloadId)}/reveal`, {
          method: "POST",
          body: JSON.stringify({ target }),
        })
      } else {
        // Copy the path as shown, like Finder's Copy as Pathname, so it works in
        // Go to Folder and file dialogs. Shell users can quote it.
        await navigator.clipboard.writeText(path)
        setCopied(true)
      }
    } catch (error) {
      setError(
        canReveal
          ? describeError(error, "details.finderError")
          : { fallback: "details.copyError" }
      )
    } finally {
      setPending(false)
    }
  }

  return (
    <div className="flex flex-wrap items-baseline gap-x-2">
      <Button
        type="button"
        variant="link"
        className="h-auto max-w-full justify-start p-0 text-left whitespace-normal"
        aria-label={`${label}: ${path}`}
        title={label}
        disabled={pending}
        onClick={() => void activate()}
      >
        <code className="min-w-0 font-mono text-xs font-normal wrap-anywhere underline">
          {path}
        </code>
      </Button>
      <span role="status" className="text-xs text-muted-foreground">
        {copied && t("details.copied")}
      </span>
      {error && (
        <span role="alert" className="text-xs text-destructive">
          {localizeError(error, t)}
        </span>
      )}
    </div>
  )
}

type DownloadDetailsProps = {
  download: Download
  comment: string
  canRevealPaths: boolean
  onAction: (action: DownloadAction) => void
  onCommentFocus: () => void
  onCommentChange: (value: string) => void
  onCommentSave: () => Promise<void>
  onClearSelection: () => void
}

export function DownloadDetails({
  download,
  comment,
  canRevealPaths,
  onAction,
  onCommentFocus,
  onCommentChange,
  onCommentSave,
  onClearSelection,
}: DownloadDetailsProps) {
  const { locale, t } = useLocalization()
  const [saved, setSaved] = useState(false)
  const { total, complete } = downloadPieces(download)
  const running = download.status === "downloading"
  const connections = running ? download.parallelConnections : 0
  const speed = running ? download.bytesPerSecond : 0
  const average =
    download.activeSeconds > 0
      ? download.downloadedBytes / download.activeSeconds
      : null
  const verification = verificationStatus(download)
  const failure = failureMessage(download, locale)
  const sourceUrl = `https://cloud.mail.ru/public/${download.publicId}`

  return (
    <section id="download-details" aria-labelledby="download-details-title">
      <Card>
        <CardHeader className="items-start gap-2">
          <h2
            id="download-details-title"
            className="col-start-1 row-start-1 scroll-mt-4 self-center text-xs font-semibold tracking-wide text-muted-foreground uppercase"
          >
            {t("details.title")}
          </h2>
          <CardAction className="row-span-1 row-start-1 self-center">
            <Button
              variant="ghost"
              size="icon-sm"
              aria-label={t("details.close")}
              title={t("details.close")}
              onClick={onClearSelection}
            >
              <XIcon aria-hidden="true" />
            </Button>
          </CardAction>
          <div className="col-span-full row-start-2 flex min-w-0 items-center gap-3 sm:col-span-1">
            <FileIcon name={download.name} kind={download.kind} />
            <div className="min-w-0">
              <CardTitle className="wrap-anywhere">
                <h3>{download.name}</h3>
              </CardTitle>
              <CardDescription className="mt-1 flex flex-wrap items-center gap-2">
                <DownloadStatusBadge status={download.status} />
                {failure && <span className="text-destructive">{failure}</span>}
              </CardDescription>
            </div>
          </div>
          {download.status !== "missing" && (
            <div className="col-span-full col-start-1 row-start-3 flex items-center justify-end self-center sm:col-span-1 sm:col-start-2 sm:row-start-2">
              <TransferAction download={download} onAction={onAction} />
            </div>
          )}
        </CardHeader>

        <CardContent className="flex flex-col gap-4">
          {download.status !== "missing" && (
            <div className="grid gap-2">
              <div className="flex justify-between gap-3 text-xs text-muted-foreground">
                <span>
                  {download.status === "repairing"
                    ? t("details.recoveryProgress")
                    : download.status === "verifying"
                      ? t("details.verificationProgress")
                      : t("common.progress")}
                </span>
                <span className="text-foreground tabular-nums">
                  {downloadProgress(download)}%
                </span>
              </div>
              <TransferProgress download={download} />
            </div>
          )}

          <Separator />

          <section aria-labelledby="transfer-heading" className="grid gap-3">
            <h4 id="transfer-heading" className="text-sm font-semibold">
              {t("details.transfer")}
            </h4>
            <dl className="grid grid-cols-2 gap-3 md:grid-cols-3">
              <DetailField label={t("details.timeActive")}>
                {formatDuration(download.activeSeconds, locale)}
              </DetailField>
              <DetailField label={t("details.eta")}>
                {downloadEta(download, locale)}
              </DetailField>
              <DetailField label={t("details.connections")}>
                {t("details.connectionLimit", {
                  count: connections,
                  max: download.maxConnections,
                })}
              </DetailField>
              <DetailField label={t("details.downloaded")}>
                {formatSize(download.downloadedBytes, locale)}
              </DetailField>
              <DetailField label={t("details.speed")}>
                {formatSpeed(speed, locale)}
                {average !== null && (
                  <span className="text-muted-foreground">
                    {" "}
                    {t("details.average", {
                      speed: formatSpeed(average, locale),
                    })}
                  </span>
                )}
              </DetailField>
            </dl>
          </section>

          <Separator />

          <section aria-labelledby="information-heading" className="grid gap-3">
            <h4 id="information-heading" className="text-sm font-semibold">
              {t("details.information")}
            </h4>
            <dl className="grid grid-cols-2 gap-3 md:grid-cols-3">
              <DetailField label={t("details.size")}>
                {formatSize(download.totalBytes, locale)}
              </DetailField>
              <DetailField label={t("details.pieces")}>
                {t("details.piecesCount", {
                  total,
                  size: formatSize(download.pieceBytes, locale, "one"),
                  complete,
                })}
              </DetailField>
              <DetailField label={t("details.verification")}>
                <span aria-live="polite">
                  <Badge
                    variant={
                      verification === "details.verified"
                        ? "success"
                        : verification === "details.mismatch"
                          ? "destructive"
                          : verification === "details.pending"
                            ? "outline"
                            : "secondary"
                    }
                  >
                    {t(verification)}
                    {(download.status === "verifying" ||
                      download.status === "repairing") &&
                      ` ${downloadProgress(download)}%`}
                  </Badge>
                </span>
              </DetailField>
              <DetailField label={t("details.addedAt")}>
                {formatTimestamp(download.addedAt)}
              </DetailField>
              <DetailField label={t("details.downloadedAt")}>
                {formatTimestamp(download.downloadedAt)}
              </DetailField>
              <DetailField label={t("details.verifiedAt")}>
                {formatTimestamp(download.verifiedAt)}
              </DetailField>
            </dl>
            <dl className="grid gap-3">
              <DetailField label={t("details.checksum")}>
                <code className="font-mono text-xs wrap-anywhere">
                  {download.checksum}
                </code>
              </DetailField>
              <DetailField label={t("details.savePath")}>
                <DownloadPath
                  path={download.savePath}
                  downloadId={download.id}
                  target="file"
                  canReveal={canRevealPaths}
                />
              </DetailField>
              <DetailField label={t("details.saveDirectory")}>
                <DownloadPath
                  path={download.saveDirectory}
                  downloadId={download.id}
                  target="directory"
                  canReveal={canRevealPaths}
                />
              </DetailField>
              <DetailField label={t("details.sourceLink")}>
                <Button
                  variant="link"
                  nativeButton={false}
                  render={
                    <a href={sourceUrl} target="_blank" rel="noreferrer" />
                  }
                  className="h-auto max-w-full justify-start p-0 text-left whitespace-normal"
                >
                  <code className="min-w-0 font-mono text-xs font-normal wrap-anywhere underline">
                    {sourceUrl}
                  </code>
                </Button>
              </DetailField>
            </dl>
          </section>
        </CardContent>

        <CardFooter>
          <form
            className="grid w-full gap-2"
            onSubmit={(event) => {
              event.preventDefault()
              void onCommentSave()
                .then(() => setSaved(true))
                .catch(() => setSaved(false))
            }}
          >
            <FieldGroup>
              <Field>
                <FieldLabel htmlFor="download-comment">
                  {t("details.comment")}
                </FieldLabel>
                <Textarea
                  id="download-comment"
                  value={comment}
                  rows={2}
                  onFocus={onCommentFocus}
                  onChange={(event) => {
                    setSaved(false)
                    onCommentChange(event.target.value)
                  }}
                />
              </Field>
            </FieldGroup>
            <div className="flex items-center justify-end gap-2">
              <span role="status" className="text-xs text-muted-foreground">
                {saved && t("common.saved")}
              </span>
              <Button
                type="submit"
                variant="outline"
                size="sm"
                disabled={comment === download.comment}
              >
                {t("common.save")}
              </Button>
            </div>
          </form>
        </CardFooter>
      </Card>
    </section>
  )
}
