import { useEffect, useRef, useState } from "react"
import {
  ArrowUpIcon,
  ChevronRightIcon,
  FolderIcon,
  HardDriveIcon,
} from "lucide-react"

import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import {
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog"
import { FieldError } from "@/components/ui/field"
import { Separator } from "@/components/ui/separator"
import { useLocalization } from "@/hooks/use-localization"
import {
  destinationIssue,
  destinationService,
  destinationVolumeName,
  type DestinationFolder,
  type DestinationVolume,
  type DownloadDestination,
  type FolderListing,
} from "@/lib/destinations"
import { formatSize, type RemoteFile } from "@/lib/downloads"
import { describeError, localizeError, type MessageError } from "@/lib/i18n"

type Location =
  | { kind: "loading" }
  | { kind: "error" }
  | { kind: "volumes"; volumes: readonly DestinationVolume[] }
  | { kind: "folder"; listing: FolderListing }

type DestinationPickerProps = {
  initialFolderId: string | null
  onCancel: () => void
} & (
  | { file: RemoteFile; onSelect: (destination: DownloadDestination) => void }
  | { file?: undefined; onSelect: (folder: DestinationFolder) => void }
)

export function DestinationPicker(props: DestinationPickerProps) {
  const { locale, t } = useLocalization()
  const { file, initialFolderId, onCancel } = props
  const request = useRef(0)
  const heading = useRef<HTMLHeadingElement>(null)
  const [navigation, setNavigation] = useState({ folderId: initialFolderId })
  const [location, setLocation] = useState<Location>({ kind: "loading" })
  const [checking, setChecking] = useState(false)
  const [error, setError] = useState<MessageError | null>(null)

  const listing = location.kind === "folder" ? location.listing : null
  const issue =
    listing &&
    destinationIssue(listing.folder, listing.volume, file?.totalBytes ?? 0)

  useEffect(() => {
    const id = ++request.current
    const { folderId } = navigation
    heading.current?.focus()

    async function load() {
      try {
        const next: Location =
          folderId === null
            ? {
                kind: "volumes",
                volumes: await destinationService.listVolumes(),
              }
            : {
                kind: "folder",
                listing: await destinationService.browse(folderId),
              }
        if (id === request.current) setLocation(next)
      } catch {
        if (id === request.current) setLocation({ kind: "error" })
      }
    }

    void load()
    return () => {
      request.current += 1
    }
  }, [navigation])

  function navigate(folderId: string | null) {
    setLocation({ kind: "loading" })
    setError(null)
    setNavigation({ folderId })
  }

  async function selectFolder() {
    if (!listing || issue || checking) return
    if (!props.file) {
      props.onSelect(listing.folder)
      return
    }

    const id = ++request.current
    setChecking(true)
    setError(null)
    try {
      const result = await destinationService.check(
        listing.folder.id,
        props.file
      )
      if (id !== request.current) return
      if ("error" in result) {
        setError({ detail: result.error, fallback: "folder.checkError" })
        return
      }

      props.onSelect(result.destination)
    } catch (error) {
      if (id === request.current)
        setError(describeError(error, "folder.checkError"))
    } finally {
      if (id === request.current) setChecking(false)
    }
  }

  return (
    <>
      <DialogHeader>
        <DialogTitle ref={heading} tabIndex={-1}>
          {t(file ? "folder.downloadTitle" : "folder.defaultTitle")}
        </DialogTitle>
        <DialogDescription>
          {t("folder.onHost")}
          {file &&
            ` · ${t("folder.required", { size: formatSize(file.totalBytes, locale) })}`}
        </DialogDescription>
      </DialogHeader>

      {location.kind === "loading" && (
        <p role="status" className="text-muted-foreground">
          {t("folder.loading")}
        </p>
      )}
      {location.kind === "error" && (
        <div className="grid justify-items-start gap-2">
          <FieldError>{t("folder.openError")}</FieldError>
          <Button
            type="button"
            variant="outline"
            onClick={() => navigate(null)}
          >
            {t("folder.showVolumes")}
          </Button>
        </div>
      )}

      {location.kind === "volumes" && (
        <section aria-labelledby="destination-volumes" className="grid gap-2">
          <h3 id="destination-volumes" className="font-medium">
            {t("folder.volumes")}
          </h3>
          {location.volumes.length === 0 && (
            <p className="text-muted-foreground">{t("folder.noVolumes")}</p>
          )}
          {location.volumes.map((volume) => (
            <Button
              key={volume.id}
              type="button"
              variant="outline"
              className="h-auto min-w-0 justify-start gap-2 px-3 py-2 text-left whitespace-normal"
              onClick={() => navigate(volume.rootFolderId)}
            >
              <HardDriveIcon data-icon="inline-start" aria-hidden="true" />
              <span className="grid min-w-0 flex-1 gap-0.5">
                <span className="flex flex-wrap items-center gap-1.5">
                  <span>{destinationVolumeName(volume, t)}</span>
                  <Badge variant="secondary">
                    {t(
                      volume.kind === "Internal"
                        ? "folder.internal"
                        : "folder.external"
                    )}
                  </Badge>
                </span>
                <span className="text-xs text-muted-foreground">
                  {t("common.available", {
                    size: formatSize(volume.availableBytes, locale),
                  })}
                  {file &&
                    volume.availableBytes < file.totalBytes &&
                    ` · ${t("folder.notEnoughSpace")}`}
                </span>
              </span>
              <ChevronRightIcon data-icon="inline-end" aria-hidden="true" />
            </Button>
          ))}
        </section>
      )}

      {listing && (
        <section aria-label={t("folder.current")} className="grid gap-2">
          <div className="flex flex-wrap items-center justify-between gap-1">
            <Button
              type="button"
              variant="ghost"
              size="sm"
              disabled={checking}
              onClick={() => navigate(listing.folder.parentId)}
            >
              <ArrowUpIcon data-icon="inline-start" aria-hidden="true" />
              {t(listing.folder.parentId ? "folder.parent" : "folder.volumes")}
            </Button>
            <span className="text-xs text-muted-foreground">
              {t("common.available", {
                size: formatSize(listing.volume.availableBytes, locale),
              })}
            </span>
          </div>
          <p className="font-mono text-xs wrap-anywhere">
            {listing.folder.path}
          </p>
          {issue && <FieldError>{t(issue)}</FieldError>}
          {error && <FieldError>{localizeError(error, t)}</FieldError>}
          <Separator />
          {listing.children.length === 0 && (
            <p className="text-muted-foreground">{t("folder.noChildren")}</p>
          )}
          {listing.children.map((folder) => (
            <Button
              key={folder.id}
              type="button"
              variant="ghost"
              className="w-full justify-start"
              disabled={checking}
              onClick={() => navigate(folder.id)}
            >
              <FolderIcon data-icon="inline-start" aria-hidden="true" />
              <span className="flex-1 text-left">{folder.name}</span>
              <ChevronRightIcon data-icon="inline-end" aria-hidden="true" />
            </Button>
          ))}
        </section>
      )}

      <DialogFooter>
        <Button type="button" variant="outline" onClick={onCancel}>
          {t("common.cancel")}
        </Button>
        <Button
          type="button"
          disabled={!listing || Boolean(issue) || checking}
          onClick={() => void selectFolder()}
        >
          {t(checking ? "folder.checking" : "folder.select")}
        </Button>
      </DialogFooter>
    </>
  )
}
