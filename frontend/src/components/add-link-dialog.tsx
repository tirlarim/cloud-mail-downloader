import { useRef, useState } from "react"
import { api } from "@/lib/api"
import { FolderIcon, PlusIcon } from "lucide-react"

import { DestinationPicker } from "@/components/destination-picker"
import { FileIcon } from "@/components/transfer-controls"
import { Button } from "@/components/ui/button"
import {
  Dialog,
  DialogClose,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
  DialogTrigger,
} from "@/components/ui/dialog"
import {
  Field,
  FieldDescription,
  FieldError,
  FieldGroup,
  FieldLabel,
  FieldTitle,
} from "@/components/ui/field"
import { Input } from "@/components/ui/input"
import { useLocalization } from "@/hooks/use-localization"
import {
  destinationService,
  destinationVolumeName,
  type DownloadDestination,
} from "@/lib/destinations"
import {
  formatSize,
  queuedDestination,
  type Download,
  type RemoteFile,
} from "@/lib/downloads"
import { describeError, localizeError, type MessageError } from "@/lib/i18n"

export function AddLinkDialog({
  defaultDirectory,
  downloads,
  onAdd,
  onRedownload,
  onShowDownload,
}: {
  defaultDirectory: string | null
  downloads: readonly Download[]
  onAdd: (file: RemoteFile, destination: DownloadDestination) => Promise<void>
  onRedownload: (id: string) => Promise<void>
  onShowDownload: (id: string) => void
}) {
  const { locale, t } = useLocalization()
  const input = useRef<HTMLInputElement>(null)
  const request = useRef(0)
  const folderButton = useRef<HTMLButtonElement>(null)
  const [open, setOpen] = useState(false)
  const [choosingFolder, setChoosingFolder] = useState(false)
  const [value, setValue] = useState("")
  const [error, setError] = useState<MessageError | null>(null)
  const [file, setFile] = useState<RemoteFile | null>(null)
  const [destination, setDestination] = useState<DownloadDestination | null>(
    null
  )
  const [destinationError, setDestinationError] = useState<MessageError | null>(
    null
  )
  const [adding, setAdding] = useState(false)
  const existing =
    file && destination
      ? queuedDestination(downloads, destination.savePath, file)
      : null
  const submitLabel = !file
    ? t("add.checkLink")
    : !existing
      ? t("add.queue")
      : existing.canRedownload
        ? t("common.redownload")
        : t("add.viewExisting")

  function changeValue(next: string) {
    setValue(next)
    setError(null)
    setFile(null)
    setDestination(null)
    setDestinationError(null)
  }

  function changeOpen(next: boolean) {
    setOpen(next)
    if (next) {
      changeValue("")
    } else {
      setChoosingFolder(false)
      request.current += 1
      setAdding(false)
    }
  }

  function returnToLink() {
    setChoosingFolder(false)
    window.requestAnimationFrame(() => folderButton.current?.focus())
  }

  async function submit() {
    if (adding) return
    if (!file) {
      const id = ++request.current
      setAdding(true)
      setError(null)
      try {
        const result = await api<RemoteFile>("/links/inspect", {
          method: "POST",
          body: JSON.stringify({ link: value }),
        })
        if (id !== request.current) return
        if (defaultDirectory) {
          try {
            const checked = await destinationService.check(
              defaultDirectory,
              result
            )
            if (id !== request.current) return
            if ("error" in checked) {
              setDestinationError({
                detail: checked.error,
                fallback: "add.checkDefaultError",
              })
            } else {
              setDestination(checked.destination)
            }
          } catch (error) {
            if (id !== request.current) return
            setDestinationError(describeError(error, "add.checkDefaultError"))
          }
        }
        setFile(result)
      } catch (error) {
        if (id === request.current) {
          setError(describeError(error, "add.checkLinkError"))
          input.current?.focus()
        }
      } finally {
        if (id === request.current) setAdding(false)
      }
      return
    }

    if (!destination) return
    if (existing && !existing.canRedownload) {
      onShowDownload(existing.download.id)
      changeOpen(false)
      return
    }
    const id = ++request.current
    setAdding(true)
    setDestinationError(null)
    try {
      if (existing?.canRedownload) {
        await onRedownload(existing.download.id)
      } else {
        const result = await destinationService.check(
          destination.folder.id,
          file
        )
        if (id !== request.current) return
        if ("error" in result) {
          setDestinationError({
            detail: result.error,
            fallback: "folder.checkError",
          })
          return
        }
        await onAdd(file, result.destination)
      }
      if (id === request.current) changeOpen(false)
    } catch (error) {
      if (id === request.current)
        setDestinationError(describeError(error, "add.queueError"))
    } finally {
      if (id === request.current) setAdding(false)
    }
  }

  return (
    <Dialog
      open={open}
      onOpenChange={(next, details) => {
        if (!next && choosingFolder) {
          details.cancel()
          returnToLink()
          return
        }
        changeOpen(next)
      }}
    >
      <DialogTrigger render={<Button />}>
        <PlusIcon data-icon="inline-start" aria-hidden="true" />
        {t("add.title")}
      </DialogTrigger>
      <DialogContent
        initialFocus={input}
        showCloseButton={!choosingFolder}
        className="max-h-[85dvh] overflow-y-auto sm:max-w-lg"
      >
        {choosingFolder && file ? (
          <DestinationPicker
            file={file}
            initialFolderId={destination?.folder.id ?? null}
            onCancel={returnToLink}
            onSelect={(selection) => {
              setDestination(selection)
              setDestinationError(null)
              returnToLink()
            }}
          />
        ) : (
          <>
            <DialogHeader>
              <DialogTitle>{t("add.title")}</DialogTitle>
              <DialogDescription>{t("add.description")}</DialogDescription>
            </DialogHeader>
            <form
              noValidate
              className="grid gap-4"
              onSubmit={(event) => {
                event.preventDefault()
                void submit()
              }}
            >
              <FieldGroup>
                <Field data-invalid={Boolean(error)}>
                  <FieldLabel htmlFor="cloud-link">
                    {t("add.cloudLink")}
                  </FieldLabel>
                  <Input
                    id="cloud-link"
                    ref={input}
                    type="url"
                    value={value}
                    disabled={adding}
                    placeholder="https://cloud.mail.ru/public/…"
                    autoComplete="off"
                    spellCheck={false}
                    aria-invalid={Boolean(error)}
                    aria-describedby={error ? "cloud-link-error" : undefined}
                    onChange={(event) => changeValue(event.target.value)}
                  />
                  {error && (
                    <FieldError id="cloud-link-error">
                      {localizeError(error, t)}
                    </FieldError>
                  )}
                </Field>
                {file && (
                  <>
                    <div
                      role="status"
                      className="flex items-center gap-2.5 rounded-md bg-muted p-2.5"
                    >
                      <FileIcon name={file.name} kind={file.kind} />
                      <div className="min-w-0">
                        <div className="font-medium wrap-anywhere">
                          {file.name}
                        </div>
                        <div className="text-xs text-muted-foreground">
                          {formatSize(file.totalBytes, locale)}
                        </div>
                      </div>
                    </div>
                    <Field data-invalid={Boolean(destinationError)}>
                      <FieldTitle>{t("add.saveTo")}</FieldTitle>
                      <div className="flex flex-wrap items-center justify-between gap-2">
                        {destination ? (
                          <div className="min-w-0 flex-1">
                            <p className="font-mono text-xs wrap-anywhere">
                              {destination.folder.path}
                            </p>
                            <FieldDescription>
                              {destinationVolumeName(destination.volume, t)} ·{" "}
                              {t("common.available", {
                                size: formatSize(
                                  destination.volume.availableBytes,
                                  locale
                                ),
                              })}
                            </FieldDescription>
                          </div>
                        ) : (
                          !destinationError && (
                            <FieldDescription>
                              {t("add.chooseFirst")}
                            </FieldDescription>
                          )
                        )}
                        <Button
                          ref={folderButton}
                          type="button"
                          variant="outline"
                          disabled={adding}
                          onClick={() => setChoosingFolder(true)}
                        >
                          <FolderIcon
                            data-icon="inline-start"
                            aria-hidden="true"
                          />
                          {t(
                            destination
                              ? "common.changeFolder"
                              : "common.chooseFolder"
                          )}
                        </Button>
                      </div>
                      {destinationError && (
                        <FieldError>
                          {localizeError(destinationError, t)}
                        </FieldError>
                      )}
                      {existing && !destinationError && (
                        <FieldDescription>
                          {existing.canRedownload
                            ? t("add.fileMissing")
                            : existing.sameFile
                              ? t("add.alreadyQueued")
                              : t("add.pathTaken")}
                        </FieldDescription>
                      )}
                    </Field>
                  </>
                )}
              </FieldGroup>
              <DialogFooter>
                <DialogClose
                  render={<Button type="button" variant="outline" />}
                >
                  {t("common.cancel")}
                </DialogClose>
                <Button
                  type="submit"
                  disabled={adding || Boolean(file && !destination)}
                >
                  {adding
                    ? file
                      ? t("add.preparing")
                      : t("add.checking")
                    : submitLabel}
                </Button>
              </DialogFooter>
            </form>
          </>
        )}
      </DialogContent>
    </Dialog>
  )
}
