import { api } from "@/lib/api"
import type { Language } from "@/lib/i18n"
import type { SpeedPeriod } from "@/lib/speed-history"

export type Theme = "system" | "light" | "dark"

export type AppSettings = {
  defaultDirectory: string | null
  maxActive: number | null
  maxActiveOverridden: boolean
  connectionsPerFile: number
  theme: Theme | null
  language: Language
  chartPeriod: SpeedPeriod
  pauseChartWhenIdle: boolean
}

export type SettingsUpdate = Partial<Omit<AppSettings, "maxActiveOverridden">>

export function updateSettings(update: SettingsUpdate) {
  return api<AppSettings>("/settings", {
    method: "PATCH",
    body: JSON.stringify(update),
  })
}
