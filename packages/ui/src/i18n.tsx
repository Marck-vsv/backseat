import { detectLocale, type Translate, translator } from "@backseat/i18n";
import { createContext, type ReactNode, useContext, useEffect, useMemo } from "react";

interface I18n {
  t: Translate;
}

const Context = createContext<I18n | undefined>(undefined);

export function I18nProvider({ children }: { children: ReactNode }) {
  const locale = detectLocale(navigator.languages);
  useEffect(() => {
    document.documentElement.lang = locale;
  }, [locale]);
  const value = useMemo(() => ({ t: translator(locale) }), [locale]);
  return <Context value={value}>{children}</Context>;
}

export function useI18n(): I18n {
  const value = useContext(Context);
  if (!value) throw new Error("useI18n needs an I18nProvider");
  return value;
}
