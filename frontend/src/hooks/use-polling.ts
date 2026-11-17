import { useEffect } from "react"
import { usePageActivity } from "./use-page-activity"

// Recursive timers prevent overlapping requests; visibility changes resume immediately.
export function usePolling(
  poll: (signal: AbortSignal, initial: boolean) => Promise<void>,
  interval: number | null,
  enabled = true
) {
  const { visible, focused } = usePageActivity()
  useEffect(() => {
    if (!enabled || !visible) return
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
        if (!controller.signal.aborted && !document.hidden && interval !== null)
          timer = setTimeout(
            () => void run(),
            focused ? interval : Math.max(interval, 2000)
          )
      }
    }
    void run()
    return () => {
      controller.abort()
      clearTimeout(timer)
    }
  }, [poll, interval, enabled, visible, focused])
}
