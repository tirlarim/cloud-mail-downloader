import { useSyncExternalStore } from "react"

const listeners = new Set<() => void>()
let state = ""
let motionQuery: MediaQueryList | undefined
function motion() {
  return (motionQuery ??= window.matchMedia("(prefers-reduced-motion: reduce)"))
}
function snapshot() {
  return `${!document.hidden}:${document.hasFocus()}:${motion().matches}`
}
function changed() {
  const next = snapshot()
  if (next === state) return
  state = next
  for (const listener of listeners) listener()
}
function subscribe(listener: () => void) {
  if (!listeners.size) {
    state = snapshot()
    document.addEventListener("visibilitychange", changed)
    window.addEventListener("focus", changed)
    window.addEventListener("blur", changed)
    motion().addEventListener("change", changed)
  }
  listeners.add(listener)
  return () => {
    listeners.delete(listener)
    if (!listeners.size) {
      document.removeEventListener("visibilitychange", changed)
      window.removeEventListener("focus", changed)
      window.removeEventListener("blur", changed)
      motion().removeEventListener("change", changed)
    }
  }
}
export function usePageActivity() {
  const value = useSyncExternalStore(subscribe, snapshot)
  const [visible, focused, reducedMotion] = value
    .split(":")
    .map((part) => part === "true")
  return { visible, focused, reducedMotion }
}
