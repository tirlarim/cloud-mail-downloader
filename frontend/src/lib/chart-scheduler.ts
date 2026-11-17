export function chartRenderInterval(
  duration: number,
  width: number,
  focused = true
) {
  return Math.max(
    1000 / 30,
    (duration * 0.5) / Math.max(width, 1),
    focused ? 0 : 2000
  )
}

export type FrameClock = {
  now: () => number
  setTimer: (callback: () => void, delay: number) => number
  clearTimer: (id: number) => void
  frame: (callback: () => void) => number
  cancelFrame: (id: number) => void
}

type Entry = { draw: () => void; interval: number; next: number; last: number }

// All plots share one timer and request only frames that can change the image.
export class ChartScheduler {
  private entries = new Set<Entry>()
  private timer: number | undefined
  private frame: number | undefined
  private clock: FrameClock
  constructor(clock: FrameClock) {
    this.clock = clock
  }

  subscribe(draw: () => void, interval = Infinity) {
    const entry: Entry = {
      draw,
      interval,
      next: this.clock.now() + interval,
      last: -Infinity,
    }
    this.entries.add(entry)
    this.schedule()
    return {
      request: (minimumInterval = 0) => {
        entry.next = Math.min(
          entry.next,
          Math.max(this.clock.now(), entry.last + minimumInterval)
        )
        this.schedule()
      },
      dispose: () => {
        this.entries.delete(entry)
        this.schedule()
      },
    }
  }
  private schedule() {
    if (this.timer !== undefined) this.clock.clearTimer(this.timer)
    this.timer = undefined
    if (!this.entries.size && this.frame !== undefined) {
      this.clock.cancelFrame(this.frame)
      this.frame = undefined
    }
    if (this.frame !== undefined) return
    const next = Math.min(...[...this.entries].map((entry) => entry.next))
    if (!Number.isFinite(next)) return
    this.timer = this.clock.setTimer(
      () => {
        this.timer = undefined
        this.frame = this.clock.frame(() => {
          this.frame = undefined
          const now = this.clock.now()
          for (const entry of [...this.entries]) {
            if (!this.entries.has(entry) || entry.next > now) continue
            entry.last = now
            entry.next = now + entry.interval
            entry.draw()
          }
          this.schedule()
        })
      },
      Math.max(0, next - this.clock.now())
    )
  }
}
