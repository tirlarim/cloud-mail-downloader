import { useRef, useState } from "react"
import { FolderIcon, LinkIcon, PlusIcon } from "lucide-react"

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
import {
  destinationService,
  type DownloadDestination,
} from "@/lib/destinations"
import {
  formatSize,
  inspectDemoLink,
  largeSampleLink,
  sampleLink,
  type DemoFile,
} from "@/lib/downloads"

export function AddLinkDialog({
  onAdd,
}: {
  onAdd: (file: DemoFile, destination: DownloadDestination) => void
}) {
  const input = useRef<HTMLInputElement>(null)
  const request = useRef(0)
  const folderButton = useRef<HTMLButtonElement>(null)
  const [open, setOpen] = useState(false)
  const [choosingFolder, setChoosingFolder] = useState(false)
  const [value, setValue] = useState("")
  const [error, setError] = useState<string | null>(null)
  const [file, setFile] = useState<DemoFile | null>(null)
  const [destination, setDestination] = useState<DownloadDestination | null>(
    null
  )
  const [destinationError, setDestinationError] = useState<string | null>(null)
  const [adding, setAdding] = useState(false)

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
      const result = inspectDemoLink(value)
      if ("error" in result) {
        setError(result.error)
        input.current?.focus()
      } else {
        setFile(result.file)
      }
      return
    }

    if (!destination) return
    const id = ++request.current
    setAdding(true)
    setDestinationError(null)
    try {
      const result = await destinationService.check(destination.folder.id, file)
      if (id !== request.current) return
      if ("error" in result) {
        setDestinationError(result.error)
        return
      }

      onAdd(file, result.destination)
      changeOpen(false)
    } catch {
      if (id === request.current)
        setDestinationError("Could not check this folder. Try again.")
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
        Add link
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
              <DialogTitle>Add link</DialogTitle>
              <DialogDescription>
                Public link to a single file
              </DialogDescription>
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
                    Mail.ru Cloud link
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
                    <FieldError id="cloud-link-error">{error}</FieldError>
                  )}
                  <div className="flex flex-wrap items-center gap-x-4 gap-y-1">
                    {[
                      { url: sampleLink, label: "Use sample link" },
                      { url: largeSampleLink, label: "Use large sample link" },
                    ].map(({ url, label }) => (
                      <Button
                        key={url}
                        type="button"
                        variant="link"
                        size="sm"
                        className="h-auto justify-start px-0"
                        disabled={adding}
                        onClick={() => {
                          changeValue(url)
                          input.current?.focus()
                        }}
                      >
                        <LinkIcon data-icon="inline-start" aria-hidden="true" />
                        {label}
                      </Button>
                    ))}
                  </div>
                </Field>
                {file && (
                  <>
                    <div
                      role="status"
                      className="flex items-center gap-2.5 rounded-md bg-muted p-2.5"
                    >
                      <FileIcon kind={file.kind} />
                      <div className="min-w-0">
                        <div className="font-medium wrap-anywhere">
                          {file.name}
                        </div>
                        <div className="text-xs text-muted-foreground">
                          {formatSize(file.totalBytes)}
                        </div>
                      </div>
                    </div>
                    <Field data-invalid={Boolean(destinationError)}>
                      <FieldTitle>Save to</FieldTitle>
                      <div className="flex flex-wrap items-center justify-between gap-2">
                        {destination ? (
                          <div className="min-w-0 flex-1">
                            <p className="font-mono text-xs wrap-anywhere">
                              {destination.folder.path}
                            </p>
                            <FieldDescription>
                              {destination.volume.name} ·{" "}
                              {formatSize(destination.volume.availableBytes)}{" "}
                              free
                            </FieldDescription>
                          </div>
                        ) : (
                          <FieldDescription>
                            Choose a folder before adding the download.
                          </FieldDescription>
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
                          {destination ? "Change folder" : "Choose folder"}
                        </Button>
                      </div>
                      {destinationError && (
                        <FieldError>{destinationError}</FieldError>
                      )}
                    </Field>
                  </>
                )}
              </FieldGroup>
              <DialogFooter>
                <DialogClose
                  render={<Button type="button" variant="outline" />}
                >
                  Cancel
                </DialogClose>
                <Button
                  type="submit"
                  disabled={adding || Boolean(file && !destination)}
                >
                  {adding
                    ? "Checking folder…"
                    : file
                      ? "Add to queue"
                      : "Check link"}
                </Button>
              </DialogFooter>
            </form>
          </>
        )}
      </DialogContent>
    </Dialog>
  )
}
