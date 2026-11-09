import { useEffect } from "react"

// Recursive timers prevent overlapping requests; visibility changes resume immediately.
export function usePolling(
  poll: (signal: AbortSignal, initial: boolean) => Promise<void>,
  interval: number,
  enabled = true
) {
  useEffect(() => {
    if (!enabled) return
    const controller = new AbortController()
    let timer: ReturnType<typeof setTimeout> | undefined
    let running = false
    let first = true
    async function run() {
      if (running || document.hidden || controller.signal.aborted) return
      running = true
      try {
        await poll(controller.signal, first)
        first = false
      } finally {
        running = false
        if (!controller.signal.aborted && !document.hidden)
          timer = setTimeout(() => void run(), interval)
      }
    }
    function visibility() {
      clearTimeout(timer)
      if (!document.hidden) void run()
    }
    document.addEventListener("visibilitychange", visibility)
    void run()
    return () => {
      controller.abort()
      clearTimeout(timer)
      document.removeEventListener("visibilitychange", visibility)
    }
  }, [poll, interval, enabled])
}
