import {
  useEffect,
  useId,
  useRef,
  useState,
  useSyncExternalStore,
  type ReactNode,
} from "react"
import {
  DownloadIcon,
  FolderIcon,
  InfinityIcon,
  RotateCcwIcon,
  SettingsIcon,
  SlidersHorizontalIcon,
  SlidersVerticalIcon,
  SunMoonIcon,
} from "lucide-react"
import { useTheme } from "next-themes"
import { cn } from "cn"

import { DestinationPicker } from "@/components/destination-picker"
import { ThemeToggle } from "@/components/theme-toggle"
import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import {
  Dialog,
  DialogClose,
  DialogContent,
  DialogFooter,
  DialogHeader,
  DialogTitle,
  DialogTrigger,
} from "@/components/ui/dialog"
import {
  Field,
  FieldDescription,
  FieldError,
  FieldGroup,
  FieldLabel,
  FieldTitle,
} from "@/components/ui/field"
import { Separator } from "@/components/ui/separator"
import { Slider } from "@/components/ui/slider"
import { Switch } from "@/components/ui/switch"
import { Tabs, TabsContent, TabsList, TabsTrigger } from "@/components/ui/tabs"
import { Toggle } from "@/components/ui/toggle"
import { ToggleGroup, ToggleGroupItem } from "@/components/ui/toggle-group"
import { useLocalization } from "@/hooks/use-localization"
import {
  describeError,
  languages,
  localizeError,
  type Language,
  type MessageError,
  type MessageKey,
} from "@/lib/i18n"
import type { AppSettings, SettingsUpdate, Theme } from "@/lib/settings"

type EditableSettings = {
  defaultDirectory: string | null
  maxActive: number | null
  connectionsPerFile: number
  theme: Theme
  language: Language
  pauseChartWhenIdle: boolean
}

const defaults = {
  defaultDirectory: null,
  maxActive: 3,
  connectionsPerFile: 8,
  theme: "system",
  language: "system",
  pauseChartWhenIdle: true,
} satisfies EditableSettings
const languageLabels = {
  system: "settings.systemLanguage",
  en: "settings.english",
  ru: "settings.russian",
} satisfies Record<Language, MessageKey>
const desktopTabs = "(min-width: 640px)"
const sectionClass = "min-w-0 px-4 py-4 sm:min-h-[24rem] sm:px-5"
const tabClass =
  "h-9 min-w-0 flex-auto gap-2 px-1 text-xs sm:flex-none sm:px-2.5 sm:text-sm data-active:bg-accent data-active:text-accent-foreground group-data-[variant=default]/tabs-list:data-active:shadow-none"
const tabIconClass = "hidden sm:block"

function subscribeToTabLayout(notify: () => void) {
  const media = window.matchMedia(desktopTabs)
  media.addEventListener("change", notify)
  return () => media.removeEventListener("change", notify)
}

function useDesktopTabs() {
  return useSyncExternalStore(
    subscribeToTabLayout,
    () => window.matchMedia(desktopTabs).matches
  )
}

function changedSettings(
  previous: EditableSettings,
  next: EditableSettings,
  maxActiveOverridden: boolean
) {
  const update: SettingsUpdate = {}
  if (next.defaultDirectory !== previous.defaultDirectory)
    update.defaultDirectory = next.defaultDirectory
  if (!maxActiveOverridden && next.maxActive !== previous.maxActive)
    update.maxActive = next.maxActive
  if (next.connectionsPerFile !== previous.connectionsPerFile)
    update.connectionsPerFile = next.connectionsPerFile
  if (next.theme !== previous.theme) update.theme = next.theme
  if (next.language !== previous.language) update.language = next.language
  if (next.pauseChartWhenIdle !== previous.pauseChartWhenIdle)
    update.pauseChartWhenIdle = next.pauseChartWhenIdle
  return update
}

function ResetSetting({
  label,
  disabled,
  onReset,
}: {
  label: string
  disabled: boolean
  onReset: () => void
}) {
  const { t } = useLocalization()
  return (
    <Button
      type="button"
      variant="ghost"
      size="sm"
      aria-label={t("settings.resetSetting", { label })}
      disabled={disabled}
      onClick={onReset}
    >
      <RotateCcwIcon data-icon="inline-start" aria-hidden="true" />
      {t("settings.reset")}
    </Button>
  )
}

function LimitSetting({
  label,
  description,
  value,
  unlimited = false,
  sliderDisabled,
  resetDisabled,
  onChange,
  onReset,
  children,
}: {
  label: string
  description: ReactNode
  value: number
  unlimited?: boolean
  sliderDisabled: boolean
  resetDisabled: boolean
  onChange: (value: number) => void
  onReset: () => void
  children?: ReactNode
}) {
  const id = useId()
  return (
    <Field className="gap-1.5">
      <div className="flex items-start justify-between gap-2">
        <div className="min-w-0">
          <FieldTitle id={`${id}-label`}>{label}</FieldTitle>
          <FieldDescription id={`${id}-description`} className="mt-1 text-xs">
            {description}
          </FieldDescription>
        </div>
        <ResetSetting
          label={label}
          disabled={resetDisabled}
          onReset={onReset}
        />
      </div>
      <div className="flex items-center gap-3">
        <span
          aria-hidden="true"
          className="text-xs text-muted-foreground tabular-nums"
        >
          1
        </span>
        <Slider
          aria-labelledby={`${id}-label`}
          aria-describedby={`${id}-description`}
          min={1}
          max={16}
          step={1}
          value={value}
          disabled={sliderDisabled || unlimited}
          onValueChange={onChange}
        />
        <span
          aria-hidden="true"
          className="text-xs text-muted-foreground tabular-nums"
        >
          16
        </span>
        <Badge
          aria-hidden="true"
          variant="secondary"
          className="min-w-9 justify-center text-sm tabular-nums"
        >
          {unlimited ? "∞" : value}
        </Badge>
      </div>
      {children}
    </Field>
  )
}

export function SettingsDialog({
  settings,
  loadError,
  onRetry,
  onSave,
}: {
  settings: AppSettings | null
  loadError: string | null
  onRetry: () => void
  onSave: (update: SettingsUpdate) => Promise<void>
}) {
  const { t } = useLocalization()
  const { theme } = useTheme()
  const pauseChartId = useId()
  const languageId = useId()
  const vertical = useDesktopTabs()
  const folderButton = useRef<HTMLButtonElement>(null)
  const restoreFolderFocus = useRef(false)
  const [open, setOpen] = useState(false)
  const [tab, setTab] = useState<"downloads" | "appearance" | "advanced">(
    "downloads"
  )
  const [draft, setDraft] = useState<Partial<EditableSettings>>({})
  const [previousLimit, setPreviousLimit] = useState<number>(defaults.maxActive)
  const [choosingFolder, setChoosingFolder] = useState(false)
  const [saving, setSaving] = useState(false)
  const [saveResult, setSaveResult] = useState<
    { kind: "saved" } | { kind: "error"; error: MessageError } | null
  >(null)
  const browserTheme = theme === "dark" || theme === "light" ? theme : "system"
  const saved = {
    ...(settings ?? defaults),
    theme: settings?.theme ?? browserTheme,
    language: settings?.language ?? defaults.language,
    pauseChartWhenIdle:
      settings?.pauseChartWhenIdle ?? defaults.pauseChartWhenIdle,
  }
  const values = { ...saved, ...draft }
  const limitOverridden = Boolean(settings?.maxActiveOverridden)
  const update = changedSettings(saved, values, limitOverridden)
  const dirty = Object.keys(update).length > 0
  const canResetAll =
    Object.keys(changedSettings(values, defaults, limitOverridden)).length > 0

  function edit(changes: Partial<EditableSettings>) {
    setDraft((current) => ({ ...current, ...changes }))
    setSaveResult(null)
  }

  function resetAll() {
    const { maxActive, ...otherDefaults } = defaults
    setPreviousLimit(maxActive)
    edit(limitOverridden ? otherDefaults : defaults)
  }

  function toggleUnlimited(unlimited: boolean) {
    if (unlimited) {
      if (values.maxActive !== null) setPreviousLimit(values.maxActive)
      edit({ maxActive: null })
    } else {
      edit({ maxActive: previousLimit })
    }
  }

  function returnToSettings() {
    restoreFolderFocus.current = true
    setChoosingFolder(false)
  }

  useEffect(() => {
    if (!choosingFolder && restoreFolderFocus.current) {
      restoreFolderFocus.current = false
      folderButton.current?.focus()
    }
  }, [choosingFolder])

  async function save() {
    if (!settings || !dirty || saving) return
    setSaving(true)
    setSaveResult(null)
    try {
      await onSave(update)
      setDraft({})
      setSaveResult({ kind: "saved" })
    } catch (error) {
      setSaveResult({
        kind: "error",
        error: describeError(error, "settings.saveError"),
      })
    } finally {
      setSaving(false)
    }
  }

  const showEditor = settings && !choosingFolder
  return (
    <Dialog
      open={open}
      onOpenChange={(next, details) => {
        if (!next && (saving || choosingFolder)) {
          details.cancel()
          if (choosingFolder) returnToSettings()
          return
        }
        if (next) {
          setDraft({})
          setTab("downloads")
          setPreviousLimit(defaults.maxActive)
          setSaveResult(null)
        }
        setOpen(next)
      }}
    >
      <DialogTrigger
        render={<Button variant="ghost" size="icon" />}
        aria-label={t("common.settings")}
        title={t("common.settings")}
      >
        <SettingsIcon aria-hidden="true" />
      </DialogTrigger>
      <DialogContent
        className={cn(
          "max-h-[85dvh] overflow-y-auto sm:max-w-lg",
          showEditor &&
            "gap-0 p-0 sm:max-w-[44rem] [&>[data-slot=dialog-close]]:top-4"
        )}
        showCloseButton={!choosingFolder && !saving}
      >
        {choosingFolder ? (
          <DestinationPicker
            initialFolderId={values.defaultDirectory}
            onCancel={returnToSettings}
            onSelect={(folder) => {
              edit({ defaultDirectory: folder.path })
              returnToSettings()
            }}
          />
        ) : (
          <>
            <DialogHeader
              className={cn(showEditor && "border-b px-4 py-3 sm:px-5")}
            >
              <div className="flex items-center gap-2.5">
                {showEditor && (
                  <span className="grid size-9 place-items-center rounded-lg bg-accent text-accent-foreground">
                    <SlidersHorizontalIcon
                      className="size-4"
                      aria-hidden="true"
                    />
                  </span>
                )}
                <DialogTitle className="text-lg">
                  {t("common.settings")}
                </DialogTitle>
              </div>
            </DialogHeader>
            {settings ? (
              <div className="min-w-0">
                <Tabs
                  value={tab}
                  onValueChange={(next) => {
                    if (
                      next === "downloads" ||
                      next === "appearance" ||
                      next === "advanced"
                    )
                      setTab(next)
                  }}
                  orientation={vertical ? "vertical" : "horizontal"}
                  className="gap-0"
                >
                  <TabsList
                    aria-label={t("settings.sections")}
                    activateOnFocus
                    className="w-full rounded-none border-b bg-muted/45 p-2 group-data-horizontal/tabs:h-auto group-data-vertical/tabs:h-auto sm:w-44 sm:shrink-0 sm:justify-start sm:border-r sm:border-b-0 sm:p-2.5"
                  >
                    <TabsTrigger value="downloads" className={tabClass}>
                      <DownloadIcon
                        className={tabIconClass}
                        aria-hidden="true"
                      />
                      {t("common.downloads")}
                    </TabsTrigger>
                    <TabsTrigger value="appearance" className={tabClass}>
                      <SunMoonIcon
                        className={tabIconClass}
                        aria-hidden="true"
                      />
                      {t("settings.appearance")}
                    </TabsTrigger>
                    <TabsTrigger value="advanced" className={tabClass}>
                      <SlidersVerticalIcon
                        className={tabIconClass}
                        aria-hidden="true"
                      />
                      {t("settings.advanced")}
                    </TabsTrigger>
                  </TabsList>
                  <TabsContent value="downloads" className={sectionClass}>
                    <FieldGroup className="gap-3.5">
                      <Field>
                        <div className="flex items-start justify-between gap-2">
                          <FieldTitle>{t("settings.defaultFolder")}</FieldTitle>
                          <ResetSetting
                            label={t("settings.defaultFolder")}
                            disabled={
                              saving || values.defaultDirectory === null
                            }
                            onReset={() =>
                              edit({
                                defaultDirectory: defaults.defaultDirectory,
                              })
                            }
                          />
                        </div>
                        <div className="flex flex-wrap items-center justify-between gap-2 rounded-lg border bg-muted/40 p-2.5">
                          <div className="flex min-w-0 flex-1 items-center gap-2">
                            <FolderIcon
                              className="size-4 shrink-0 text-accent-foreground"
                              aria-hidden="true"
                            />
                            <p className="text-xs wrap-anywhere">
                              {values.defaultDirectory ??
                                t("settings.askFolder")}
                            </p>
                          </div>
                          <Button
                            ref={folderButton}
                            type="button"
                            variant="outline"
                            size="sm"
                            disabled={saving}
                            onClick={() => setChoosingFolder(true)}
                          >
                            {values.defaultDirectory
                              ? t("common.changeFolder")
                              : t("common.chooseFolder")}
                          </Button>
                        </div>
                      </Field>
                      <Separator />
                      <LimitSetting
                        label={t("settings.maximumTasks")}
                        description={
                          limitOverridden ? (
                            <span className="wrap-anywhere">
                              {t("settings.setBy", {
                                name: "CLOUDMAIL_CONCURRENT_DOWNLOADS",
                              })}
                            </span>
                          ) : (
                            t("settings.tasksDescription")
                          )
                        }
                        value={values.maxActive ?? previousLimit}
                        unlimited={values.maxActive === null}
                        sliderDisabled={saving || limitOverridden}
                        resetDisabled={
                          saving ||
                          limitOverridden ||
                          values.maxActive === defaults.maxActive
                        }
                        onChange={(value) => edit({ maxActive: value })}
                        onReset={() => edit({ maxActive: defaults.maxActive })}
                      >
                        <div className="flex flex-wrap items-center gap-2">
                          <Toggle
                            type="button"
                            variant="outline"
                            size="sm"
                            className="aria-pressed:border-primary/35 aria-pressed:bg-accent aria-pressed:text-accent-foreground"
                            pressed={values.maxActive === null}
                            disabled={saving || limitOverridden}
                            onPressedChange={toggleUnlimited}
                          >
                            <InfinityIcon
                              data-icon="inline-start"
                              aria-hidden="true"
                            />
                            {t("settings.unlimited")}
                          </Toggle>
                          {values.maxActive === null && (
                            <span className="text-xs text-muted-foreground">
                              {t("settings.noTaskLimit")}
                            </span>
                          )}
                        </div>
                      </LimitSetting>
                      <Separator />
                      <LimitSetting
                        label={t("settings.connections")}
                        description={t("settings.connectionsDescription")}
                        value={values.connectionsPerFile}
                        sliderDisabled={saving}
                        resetDisabled={
                          saving ||
                          values.connectionsPerFile ===
                            defaults.connectionsPerFile
                        }
                        onChange={(value) =>
                          edit({ connectionsPerFile: value })
                        }
                        onReset={() =>
                          edit({
                            connectionsPerFile: defaults.connectionsPerFile,
                          })
                        }
                      />
                    </FieldGroup>
                  </TabsContent>
                  <TabsContent value="appearance" className={sectionClass}>
                    <FieldGroup className="gap-3.5">
                      <Field>
                        <div className="flex items-start justify-between gap-2">
                          <FieldTitle>{t("settings.colorTheme")}</FieldTitle>
                          <ResetSetting
                            label={t("settings.colorTheme")}
                            disabled={saving || values.theme === defaults.theme}
                            onReset={() => edit({ theme: defaults.theme })}
                          />
                        </div>
                        <ThemeToggle
                          theme={values.theme}
                          disabled={saving}
                          onChange={(value) => edit({ theme: value })}
                        />
                      </Field>
                      <Separator />
                      <Field>
                        <FieldTitle id={languageId}>
                          {t("settings.language")}
                        </FieldTitle>
                        <ToggleGroup
                          aria-labelledby={languageId}
                          value={[values.language]}
                          onValueChange={([value]) => {
                            const language = languages.find(
                              (option) => option === value
                            )
                            if (language) edit({ language })
                          }}
                          disabled={saving}
                          variant="outline"
                          className="max-w-full flex-wrap"
                        >
                          {languages.map((language) => (
                            <ToggleGroupItem
                              key={language}
                              type="button"
                              value={language}
                              lang={
                                language === "system" ? undefined : language
                              }
                            >
                              {t(languageLabels[language])}
                            </ToggleGroupItem>
                          ))}
                        </ToggleGroup>
                      </Field>
                    </FieldGroup>
                  </TabsContent>
                  <TabsContent value="advanced" className={sectionClass}>
                    <Field>
                      <div className="flex items-center justify-between gap-2">
                        <FieldLabel
                          id={`${pauseChartId}-label`}
                          htmlFor={pauseChartId}
                        >
                          {t("settings.pauseChart")}
                        </FieldLabel>
                        <ResetSetting
                          label={t("settings.pauseChart")}
                          disabled={
                            saving ||
                            values.pauseChartWhenIdle ===
                              defaults.pauseChartWhenIdle
                          }
                          onReset={() =>
                            edit({
                              pauseChartWhenIdle: defaults.pauseChartWhenIdle,
                            })
                          }
                        />
                      </div>
                      <div className="flex items-center justify-between gap-3">
                        <FieldDescription
                          id={`${pauseChartId}-description`}
                          className="text-xs"
                        >
                          {t("settings.pauseChartDescription")}
                        </FieldDescription>
                        <Switch
                          id={pauseChartId}
                          aria-labelledby={`${pauseChartId}-label`}
                          aria-describedby={`${pauseChartId}-description`}
                          checked={values.pauseChartWhenIdle}
                          disabled={saving}
                          onCheckedChange={(checked) =>
                            edit({ pauseChartWhenIdle: checked })
                          }
                        />
                      </div>
                    </Field>
                  </TabsContent>
                </Tabs>
                {saveResult?.kind === "error" && (
                  <FieldError className="border-t px-4 py-2">
                    {localizeError(saveResult.error, t)}
                  </FieldError>
                )}
                <DialogFooter className="mx-0 mb-0 flex-col items-stretch gap-2 px-4 py-3 sm:flex-row sm:items-center sm:justify-between sm:px-5">
                  <div className="flex flex-wrap items-center gap-2">
                    <Button
                      type="button"
                      variant="ghost"
                      size="sm"
                      disabled={saving || !canResetAll}
                      onClick={resetAll}
                    >
                      <RotateCcwIcon
                        data-icon="inline-start"
                        aria-hidden="true"
                      />
                      {t("settings.resetAll")}
                    </Button>
                    <span
                      role="status"
                      className="text-xs text-muted-foreground"
                    >
                      {dirty
                        ? t("settings.unsaved")
                        : saveResult?.kind === "saved" && t("settings.saved")}
                    </span>
                  </div>
                  <div className="flex justify-end gap-2">
                    <DialogClose
                      render={
                        <Button
                          type="button"
                          variant="outline"
                          disabled={saving}
                        />
                      }
                    >
                      {dirty ? t("common.cancel") : t("common.close")}
                    </DialogClose>
                    <Button
                      type="button"
                      disabled={saving || !dirty}
                      onClick={() => void save()}
                    >
                      {saving ? t("settings.saving") : t("settings.save")}
                    </Button>
                  </div>
                </DialogFooter>
              </div>
            ) : loadError ? (
              <>
                <FieldError>{loadError}</FieldError>
                <DialogFooter>
                  <Button type="button" onClick={onRetry}>
                    {t("common.retry")}
                  </Button>
                </DialogFooter>
              </>
            ) : (
              <p role="status" className="text-muted-foreground">
                {t("settings.loading")}
              </p>
            )}
          </>
        )}
      </DialogContent>
    </Dialog>
  )
}
