import en from "../locales/en.json" with { type: "json" }
import ru from "../locales/ru.json" with { type: "json" }

export const languages = ["system", "en", "ru"] as const
export type Language = (typeof languages)[number]
export type Locale = Exclude<Language, "system">
export type MessageKey = keyof typeof en
type MessageValues = Record<string, string | number>
export type Translate = (key: MessageKey, values?: MessageValues) => string

const catalogs: Record<Locale, Record<MessageKey, string>> = { en, ru }

export function resolveLocale(
  language: Language,
  systemLanguage: string
): Locale {
  if (language !== "system") return language
  return systemLanguage.toLowerCase().split("-")[0] === "ru" ? "ru" : "en"
}

function localize(locale: Locale) {
  const t: Translate = (key, values) => {
    const message = catalogs[locale][key]
    if (!values) return message
    return message.replace(/\{(\w+)\}/g, (placeholder, name: string) => {
      const value = values[name]
      return value === undefined ? placeholder : String(value)
    })
  }
  return { locale, t }
}

export const localizations = { en: localize("en"), ru: localize("ru") }

const errorKeys = new Map<string, MessageKey>()
for (const key of Object.keys(en) as MessageKey[]) {
  if (key.startsWith("error.")) errorKeys.set(en[key], key)
}

export type MessageError = { fallback: MessageKey; detail?: string }

export function describeError(
  error: unknown,
  fallback: MessageKey
): MessageError {
  return {
    fallback,
    detail: error instanceof Error ? error.message : undefined,
  }
}

export function localizeError(error: MessageError, t: Translate) {
  if (
    !error.detail ||
    [
      "Failed to fetch",
      "Load failed",
      "NetworkError when attempting to fetch resource.",
    ].includes(error.detail)
  )
    return t(error.fallback)
  return localizeDiagnostic(error.detail, t)
}

export function localizeDiagnostic(detail: string, t: Translate) {
  const key = errorKeys.get(detail)
  if (key) return t(key)

  const request = /^Request failed \((\d+)\)$/.exec(detail)
  if (request) return t("error.request", { status: request[1] })

  const mailStatus = /^Mail\.ru API returned status (\d+)$/.exec(detail)
  if (mailStatus) return t("error.mailStatus", { status: mailStatus[1] })

  const checksumRetry =
    /^Checksum mismatch\. Retrying download \((\d+)\/(\d+)\)\.$/.exec(detail)
  if (checksumRetry)
    return t("error.checksumRetry", {
      attempt: checksumRetry[1],
      max: checksumRetry[2],
    })

  return detail
}
