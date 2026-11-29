import { MonitorIcon, MoonIcon, SunIcon } from "lucide-react"
import { cn } from "cn"

import { ToggleGroup, ToggleGroupItem } from "@/components/ui/toggle-group"
import { useLocalization } from "@/hooks/use-localization"
import type { Theme } from "@/lib/settings"

const themes = [
  { value: "system", label: "settings.systemTheme", icon: MonitorIcon },
  { value: "light", label: "settings.lightTheme", icon: SunIcon },
  { value: "dark", label: "settings.darkTheme", icon: MoonIcon },
] as const

function ThemePreview({ theme }: { theme: Theme }) {
  const modes = theme === "system" ? ["light", "dark"] : [theme]
  return (
    <span
      aria-hidden="true"
      className="flex h-14 w-full overflow-hidden rounded-md border"
    >
      {modes.map((mode) => (
        <span
          key={mode}
          className={cn(
            "flex min-w-0 flex-1 flex-col justify-center gap-1 p-2",
            mode === "dark"
              ? "bg-[#0d1422] text-[#7ca6ff]"
              : "bg-[#f3f6fb] text-[#2456d2]"
          )}
        >
          <span className="h-1 w-1/3 rounded-full bg-current" />
          <span
            className={cn(
              "flex flex-col gap-1 rounded-sm p-1",
              mode === "dark" ? "bg-[#202e45]" : "bg-white"
            )}
          >
            <span className="h-0.5 w-3/4 rounded-full bg-current opacity-25" />
            <span className="h-0.5 w-1/2 rounded-full bg-current opacity-25" />
          </span>
        </span>
      ))}
    </span>
  )
}

export function ThemeToggle({
  theme,
  disabled,
  onChange,
}: {
  theme: Theme
  disabled: boolean
  onChange: (theme: Theme) => void
}) {
  const { t } = useLocalization()
  return (
    <ToggleGroup
      aria-label={t("settings.colorTheme")}
      value={[theme]}
      onValueChange={([value]) => {
        const choice = themes.find((option) => option.value === value)
        if (choice) onChange(choice.value)
      }}
      disabled={disabled}
      variant="outline"
      className="grid w-full grid-cols-3 gap-2"
    >
      {themes.map(({ value, label, icon: Icon }) => (
        <ToggleGroupItem
          key={value}
          type="button"
          value={value}
          className="h-auto min-w-0 flex-col items-stretch gap-2 p-2 aria-pressed:border-primary/50 aria-pressed:bg-accent aria-pressed:text-accent-foreground"
        >
          <ThemePreview theme={value} />
          <span className="flex items-center justify-center gap-1 text-xs">
            <Icon aria-hidden="true" />
            {t(label)}
          </span>
        </ToggleGroupItem>
      ))}
    </ToggleGroup>
  )
}
