import { useEffect, useRef, useState } from "react"
import { FolderIcon, SettingsIcon } from "lucide-react"
import { useTheme } from "next-themes"

import { DestinationPicker } from "@/components/destination-picker"
import { ThemeToggle } from "@/components/theme-toggle"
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
  FieldContent,
  FieldDescription,
  FieldError,
  FieldGroup,
  FieldLabel,
  FieldLegend,
  FieldSet,
  FieldTitle,
} from "@/components/ui/field"
import { Input } from "@/components/ui/input"
import { Separator } from "@/components/ui/separator"
import type { AppSettings, SettingsUpdate, Theme } from "@/lib/settings"

type SettingsDraft = {
  defaultDirectory?: string | null
  maxActive?: string
  connectionsPerFile?: string
  theme?: Theme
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
  const { theme } = useTheme()
  const folderButton = useRef<HTMLButtonElement>(null)
  const restoreFolderFocus = useRef(false)
  const [open, setOpen] = useState(false)
  const [draft, setDraft] = useState<SettingsDraft>({})
  const [choosingFolder, setChoosingFolder] = useState(false)
  const [saving, setSaving] = useState(false)
  const [saveError, setSaveError] = useState<string | null>(null)
  const browserTheme = theme === "dark" || theme === "light" ? theme : "system"
  const directory =
    draft.defaultDirectory !== undefined
      ? draft.defaultDirectory
      : (settings?.defaultDirectory ?? null)

  function edit(changes: SettingsDraft) {
    setDraft((current) => ({ ...current, ...changes }))
    setSaveError(null)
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
    if (!settings || saving) return
    const update: SettingsUpdate = {}
    if (directory !== settings.defaultDirectory)
      update.defaultDirectory = directory
    if (!settings.maxActiveOverridden && draft.maxActive !== undefined) {
      const limit = Number(draft.maxActive)
      if (limit !== settings.maxActive) update.maxActive = limit
    }
    if (draft.connectionsPerFile !== undefined) {
      const connections = Number(draft.connectionsPerFile)
      if (connections !== settings.connectionsPerFile)
        update.connectionsPerFile = connections
    }
    const currentTheme = draft.theme ?? settings.theme ?? browserTheme
    if (currentTheme !== settings.theme) update.theme = currentTheme

    setSaving(true)
    setSaveError(null)
    try {
      if (Object.keys(update).length > 0) await onSave(update)
      setOpen(false)
    } catch (error) {
      setSaveError(
        error instanceof Error ? error.message : "Could not save settings."
      )
    } finally {
      setSaving(false)
    }
  }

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
          setSaveError(null)
        }
        setOpen(next)
      }}
    >
      <DialogTrigger
        render={<Button variant="ghost" size="icon" />}
        aria-label="Settings"
        title="Settings"
      >
        <SettingsIcon aria-hidden="true" />
      </DialogTrigger>
      <DialogContent
        className="max-h-[85dvh] overflow-y-auto sm:max-w-lg"
        showCloseButton={!choosingFolder && !saving}
      >
        {choosingFolder ? (
          <DestinationPicker
            initialFolderId={directory}
            onCancel={returnToSettings}
            onSelect={(folder) => {
              edit({ defaultDirectory: folder.path })
              returnToSettings()
            }}
          />
        ) : (
          <>
            <DialogHeader>
              <DialogTitle>Settings</DialogTitle>
            </DialogHeader>
            {settings ? (
              <form
                className="grid gap-4"
                onSubmit={(event) => {
                  event.preventDefault()
                  void save()
                }}
              >
                <FieldSet>
                  <FieldLegend>Downloads</FieldLegend>
                  <FieldGroup>
                    <Field>
                      <FieldTitle>Default download folder</FieldTitle>
                      {directory ? (
                        <p className="font-mono text-xs wrap-anywhere">
                          {directory}
                        </p>
                      ) : (
                        <FieldDescription>
                          Always ask where to save new files.
                        </FieldDescription>
                      )}
                      <div className="flex flex-wrap gap-2">
                        <Button
                          ref={folderButton}
                          type="button"
                          variant="outline"
                          size="sm"
                          disabled={saving}
                          onClick={() => setChoosingFolder(true)}
                        >
                          <FolderIcon
                            data-icon="inline-start"
                            aria-hidden="true"
                          />
                          {directory ? "Change folder" : "Choose folder"}
                        </Button>
                        {directory && (
                          <Button
                            type="button"
                            variant="ghost"
                            size="sm"
                            disabled={saving}
                            onClick={() => edit({ defaultDirectory: null })}
                          >
                            Always ask
                          </Button>
                        )}
                      </div>
                    </Field>
                    <Field
                      orientation="horizontal"
                      data-disabled={settings.maxActiveOverridden || saving}
                    >
                      <FieldContent>
                        <FieldLabel htmlFor="settings-max-active">
                          Maximum active tasks
                        </FieldLabel>
                        <FieldDescription id="settings-max-active-description">
                          {settings.maxActiveOverridden ? (
                            <>
                              Set by{" "}
                              <code className="wrap-anywhere">
                                CLOUDMAIL_CONCURRENT_DOWNLOADS
                              </code>
                              .
                            </>
                          ) : (
                            "Includes transferring, verifying, and repairing files."
                          )}
                        </FieldDescription>
                      </FieldContent>
                      <Input
                        id="settings-max-active"
                        aria-describedby="settings-max-active-description"
                        className="w-18 shrink-0"
                        type="number"
                        min={1}
                        max={16}
                        required
                        disabled={settings.maxActiveOverridden || saving}
                        value={draft.maxActive ?? settings.maxActive}
                        onChange={(event) =>
                          edit({ maxActive: event.target.value })
                        }
                      />
                    </Field>
                    <Field orientation="horizontal" data-disabled={saving}>
                      <FieldContent>
                        <FieldLabel htmlFor="settings-connections">
                          Connections per file
                        </FieldLabel>
                        <FieldDescription id="settings-connections-description">
                          Maximum for each new download.
                        </FieldDescription>
                      </FieldContent>
                      <Input
                        id="settings-connections"
                        aria-describedby="settings-connections-description"
                        className="w-18 shrink-0"
                        type="number"
                        min={1}
                        max={16}
                        required
                        disabled={saving}
                        value={
                          draft.connectionsPerFile ??
                          settings.connectionsPerFile
                        }
                        onChange={(event) =>
                          edit({ connectionsPerFile: event.target.value })
                        }
                      />
                    </Field>
                  </FieldGroup>
                </FieldSet>
                <Separator />
                <FieldSet>
                  <FieldLegend>Appearance</FieldLegend>
                  <ThemeToggle
                    theme={draft.theme ?? settings.theme ?? browserTheme}
                    disabled={saving}
                    onChange={(value) => edit({ theme: value })}
                  />
                </FieldSet>
                {saveError && <FieldError>{saveError}</FieldError>}
                <DialogFooter>
                  <DialogClose
                    render={
                      <Button
                        type="button"
                        variant="outline"
                        disabled={saving}
                      />
                    }
                  >
                    Cancel
                  </DialogClose>
                  <Button type="submit" disabled={saving}>
                    {saving ? "Saving…" : "Save settings"}
                  </Button>
                </DialogFooter>
              </form>
            ) : loadError ? (
              <>
                <FieldError>{loadError}</FieldError>
                <DialogFooter>
                  <Button type="button" onClick={onRetry}>
                    Retry
                  </Button>
                </DialogFooter>
              </>
            ) : (
              <p role="status" className="text-muted-foreground">
                Loading settings…
              </p>
            )}
          </>
        )}
      </DialogContent>
    </Dialog>
  )
}
