export type PathTarget = "file" | "directory"

export function canUseFinder(available: boolean, hostname: string) {
  return (
    available && ["localhost", "127.0.0.1", "[::1]", "::1"].includes(hostname)
  )
}
