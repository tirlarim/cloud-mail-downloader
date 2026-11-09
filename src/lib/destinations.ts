import type { RemoteFile } from "@/lib/downloads"
import { api } from "@/lib/api"

export type DestinationFolder = {
  id: string
  name: string
  path: string
  volumeId: string
  parentId: string | null
  writable: boolean
}

export type DestinationVolume = {
  id: string
  name: string
  kind: "Internal" | "External"
  availableBytes: number
  rootFolderId: string
}

export type FolderListing = {
  folder: DestinationFolder
  volume: DestinationVolume
  children: DestinationFolder[]
}

export type DownloadDestination = {
  folder: DestinationFolder
  volume: DestinationVolume
  savePath: string
}

type DestinationCheck = { destination: DownloadDestination } | { error: string }

type DestinationService = {
  listVolumes: () => Promise<readonly DestinationVolume[]>
  browse: (folderId: string) => Promise<FolderListing>
  check: (folderId: string, file: RemoteFile) => Promise<DestinationCheck>
}

export function destinationIssue(
  folder: DestinationFolder,
  volume: DestinationVolume,
  requiredBytes: number
) {
  if (!folder.writable) return "This folder is read-only."
  if (volume.availableBytes < requiredBytes)
    return "Not enough space on this volume."
  return null
}

export const destinationService: DestinationService = {
  listVolumes: () => api("/destinations/volumes"),
  browse: (folderId) =>
    api(`/destinations/browse?id=${encodeURIComponent(folderId)}`),
  check: (folderId, file) =>
    api("/destinations/check", {
      method: "POST",
      body: JSON.stringify({ folderId, file }),
    }),
}
