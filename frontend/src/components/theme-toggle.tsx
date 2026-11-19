import { MonitorIcon, MoonIcon, SunIcon } from "lucide-react"

import { ToggleGroup, ToggleGroupItem } from "@/components/ui/toggle-group"
import type { Theme } from "@/lib/settings"

const themes = [
  { value: "system", label: "System", icon: MonitorIcon },
  { value: "light", label: "Light", icon: SunIcon },
  { value: "dark", label: "Dark", icon: MoonIcon },
] as const

export function ThemeToggle({
  theme,
  disabled,
  onChange,
}: {
  theme: Theme
  disabled: boolean
  onChange: (theme: Theme) => void
}) {
  return (
    <ToggleGroup
      aria-label="Color theme"
      value={[theme]}
      onValueChange={([value]) => {
        const choice = themes.find((option) => option.value === value)
        if (choice) onChange(choice.value)
      }}
      disabled={disabled}
      variant="segmented"
      size="sm"
      spacing={1}
      className="shrink-0 bg-muted p-1 text-muted-foreground"
    >
      {themes.map(({ value, label, icon: Icon }) => (
        <ToggleGroupItem key={value} value={value}>
          <Icon aria-hidden="true" />
          {label}
        </ToggleGroupItem>
      ))}
    </ToggleGroup>
  )
}
