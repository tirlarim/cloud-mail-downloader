import { createContext, useContext } from "react"

import { localizations } from "@/lib/i18n"

export const LocaleContext = createContext(localizations.en)

export function useLocalization() {
  return useContext(LocaleContext)
}
