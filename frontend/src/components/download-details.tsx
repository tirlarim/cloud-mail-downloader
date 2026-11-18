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
import { api } from "@/lib/api"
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
  const [feedback, setFeedback] = useState<string | null>(null)
  const [error, setError] = useState<string | null>(null)
  const [pending, setPending] = useState(false)
  const label = canReveal
    ? target === "file"
      ? "Show in Finder"
      : "Open folder in Finder"
    : target === "file"
      ? "Copy file path"
      : "Copy directory path"

  async function activate() {
    setFeedback(null)
    setError(null)
    setPending(true)
    try {
      if (canReveal) {
        await api(`/downloads/${encodeURIComponent(downloadId)}/reveal`, {
          method: "POST",
          body: JSON.stringify({ target }),
        })
      } else {
        await navigator.clipboard.writeText(path.replaceAll(" ", "\\ "))
        setFeedback("Copied")
      }
    } catch (error) {
      setError(
        canReveal && error instanceof Error
          ? error.message
          : canReveal
            ? "Could not open Finder"
            : "Could not copy"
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
        {feedback}
      </span>
      {error && (
        <span role="alert" className="text-xs text-destructive">
          {error}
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
  const failure = failureMessage(download)
  const sourceUrl = `https://cloud.mail.ru/public/${download.publicId}`

  return (
    <section id="download-details" aria-labelledby="download-details-title">
      <Card>
        <CardHeader className="items-start gap-2">
          <h2
            id="download-details-title"
            className="col-start-1 row-start-1 scroll-mt-4 self-center text-xs font-semibold tracking-wide text-muted-foreground uppercase"
          >
            Download details
          </h2>
          <CardAction className="row-span-1 row-start-1 self-center">
            <Button
              variant="ghost"
              size="icon-sm"
              aria-label="Close download details"
              title="Close download details"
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
                    ? "Recovery progress"
                    : download.status === "verifying"
                      ? "Verification progress"
                      : "Progress"}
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
              Transfer
            </h4>
            <dl className="grid grid-cols-2 gap-3 md:grid-cols-3">
              <DetailField label="Time active">
                {formatDuration(download.activeSeconds)}
              </DetailField>
              <DetailField label="ETA">{downloadEta(download)}</DetailField>
              <DetailField label="Connections">
                {connections} ({download.maxConnections} max)
              </DetailField>
              <DetailField label="Downloaded">
                {formatSize(download.downloadedBytes)}
              </DetailField>
              <DetailField label="Download speed">
                {formatSpeed(speed)}
                {average !== null && (
                  <span className="text-muted-foreground">
                    {" "}
                    ({formatSpeed(average)} avg.)
                  </span>
                )}
              </DetailField>
            </dl>
          </section>

          <Separator />

          <section aria-labelledby="information-heading" className="grid gap-3">
            <h4 id="information-heading" className="text-sm font-semibold">
              Information
            </h4>
            <dl className="grid grid-cols-2 gap-3 md:grid-cols-3">
              <DetailField label="Total size">
                {formatSize(download.totalBytes)}
              </DetailField>
              <DetailField label="Pieces">
                {total} x {formatSize(download.pieceBytes, "one")} (have{" "}
                {complete})
              </DetailField>
              <DetailField label="Verification">
                <span aria-live="polite">
                  <Badge
                    variant={
                      verification === "Verified"
                        ? "success"
                        : verification === "Mismatch"
                          ? "destructive"
                          : verification === "Pending"
                            ? "outline"
                            : "secondary"
                    }
                  >
                    {verification}
                    {(download.status === "verifying" ||
                      download.status === "repairing") &&
                      ` ${downloadProgress(download)}%`}
                  </Badge>
                </span>
              </DetailField>
              <DetailField label="Added at">
                {formatTimestamp(download.addedAt)}
              </DetailField>
              <DetailField label="Downloaded at">
                {formatTimestamp(download.downloadedAt)}
              </DetailField>
              <DetailField label="Verified at">
                {formatTimestamp(download.verifiedAt)}
              </DetailField>
            </dl>
            <dl className="grid gap-3">
              <DetailField label="Mail.ru checksum">
                <code className="font-mono text-xs wrap-anywhere">
                  {download.checksum}
                </code>
              </DetailField>
              <DetailField label="Save path">
                <DownloadPath
                  path={download.savePath}
                  downloadId={download.id}
                  target="file"
                  canReveal={canRevealPaths}
                />
              </DetailField>
              <DetailField label="Save directory">
                <DownloadPath
                  path={download.saveDirectory}
                  downloadId={download.id}
                  target="directory"
                  canReveal={canRevealPaths}
                />
              </DetailField>
              <DetailField label="Mail.ru link">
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
                <FieldLabel htmlFor="download-comment">Comment</FieldLabel>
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
                {saved && "Saved"}
              </span>
              <Button
                type="submit"
                variant="outline"
                size="sm"
                disabled={comment === download.comment}
              >
                Save
              </Button>
            </div>
          </form>
        </CardFooter>
      </Card>
    </section>
  )
}
