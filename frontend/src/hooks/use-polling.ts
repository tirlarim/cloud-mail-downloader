import { useEffect } from "react"

// Recursive timers prevent overlapping requests without restarting on focus changes.
export function usePolling(
  poll: (signal: AbortSignal, initial: boolean) => Promise<void>,
  interval: number | null,
  enabled = true
) {
  useEffect(() => {
    if (!enabled) return
    const controller = new AbortController()
    let timer: ReturnType<typeof setTimeout> | undefined
    let running = false
    let first = true
    async function run() {
      if (running || controller.signal.aborted) return
      running = true
      try {
        await poll(controller.signal, first)
        first = false
      } finally {
        running = false
        if (!controller.signal.aborted && interval !== null)
          timer = setTimeout(() => void run(), interval)
      }
    }
    void run()
    return () => {
      controller.abort()
      clearTimeout(timer)
    }
  }, [poll, interval, enabled])
}
