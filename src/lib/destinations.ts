import { GiB, TiB, type DemoFile } from "@/lib/downloads"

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
  check: (folderId: string, file: DemoFile) => Promise<DestinationCheck>
}

const volumes: DestinationVolume[] = [
  {
    id: "internal",
    name: "Macintosh HD",
    kind: "Internal",
    availableBytes: 180 * GiB,
    rootFolderId: "home",
  },
  {
    id: "studio",
    name: "Studio SSD",
    kind: "External",
    availableBytes: Math.floor(2.4 * TiB),
    rootFolderId: "studio-root",
  },
  {
    id: "backup",
    name: "Backup HDD",
    kind: "External",
    availableBytes: 740 * GiB,
    rootFolderId: "backup-root",
  },
]

const folders: DestinationFolder[] = [
  {
    id: "home",
    name: "Home",
    path: "/Users/demo",
    volumeId: "internal",
    parentId: null,
    writable: true,
  },
  {
    id: "downloads",
    name: "Downloads",
    path: "/Users/demo/Downloads",
    volumeId: "internal",
    parentId: "home",
    writable: true,
  },
  {
    id: "documents",
    name: "Documents",
    path: "/Users/demo/Documents",
    volumeId: "internal",
    parentId: "home",
    writable: true,
  },
  {
    id: "studio-root",
    name: "Studio SSD",
    path: "/Volumes/Studio SSD",
    volumeId: "studio",
    parentId: null,
    writable: true,
  },
  {
    id: "studio-archives",
    name: "Archives",
    path: "/Volumes/Studio SSD/Archives",
    volumeId: "studio",
    parentId: "studio-root",
    writable: true,
  },
  {
    id: "studio-media",
    name: "Media",
    path: "/Volumes/Studio SSD/Media",
    volumeId: "studio",
    parentId: "studio-root",
    writable: true,
  },
  {
    id: "studio-2026",
    name: "2026",
    path: "/Volumes/Studio SSD/Archives/2026",
    volumeId: "studio",
    parentId: "studio-archives",
    writable: true,
  },
  {
    id: "backup-root",
    name: "Backup HDD",
    path: "/Volumes/Backup HDD",
    volumeId: "backup",
    parentId: null,
    writable: true,
  },
  {
    id: "backup-archives",
    name: "Archives",
    path: "/Volumes/Backup HDD/Archives",
    volumeId: "backup",
    parentId: "backup-root",
    writable: true,
  },
]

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

// The demo adapter stands in for the download host. React only receives folder metadata.
export const destinationService: DestinationService = {
  async listVolumes() {
    return volumes
  },

  async browse(folderId) {
    const folder = folders.find(({ id }) => id === folderId)
    const volume = volumes.find(({ id }) => id === folder?.volumeId)
    if (!folder || !volume)
      throw new Error("This folder is no longer available.")

    return {
      folder,
      volume,
      children: folders.filter(({ parentId }) => parentId === folder.id),
    }
  },

  async check(folderId, file) {
    const folder = folders.find(({ id }) => id === folderId)
    const volume = volumes.find(({ id }) => id === folder?.volumeId)
    if (!folder || !volume)
      return { error: "This folder is no longer available." }

    const error = destinationIssue(folder, volume, file.totalBytes)
    if (error) return { error }

    return {
      destination: { folder, volume, savePath: folder.path + "/" + file.name },
    }
  },
}
