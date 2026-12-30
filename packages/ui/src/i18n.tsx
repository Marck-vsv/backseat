import {
  detectLocale,
  isLocale,
  type Locale,
  locales,
  type Translate,
  translator,
} from "@backseat/i18n";
import { createContext, type ReactNode, useContext, useEffect, useMemo, useState } from "react";

interface I18n {
  locale: Locale;
  setLocale(locale: Locale): void;
  t: Translate;
}

const KEY = "backseat.locale";
const Context = createContext<I18n | undefined>(undefined);

function initialLocale(): Locale {
  const saved = localStorage.getItem(KEY);
  return isLocale(saved) ? saved : detectLocale(navigator.languages);
}

export function I18nProvider({ children }: { children: ReactNode }) {
  const [locale, choose] = useState(initialLocale);
  useEffect(() => {
    document.documentElement.lang = locale;
  }, [locale]);
  const value = useMemo(() => {
    const setLocale = (next: Locale) => {
      localStorage.setItem(KEY, next);
      choose(next);
    };
    return { locale, setLocale, t: translator(locale) };
  }, [locale]);
  return <Context value={value}>{children}</Context>;
}

export function useI18n(): I18n {
  const value = useContext(Context);
  if (!value) throw new Error("useI18n needs an I18nProvider");
  return value;
}

const names: Record<Locale, string> = { "pt-BR": "Português", en: "English" };

export function LanguageSwitch() {
  const { locale, setLocale, t } = useI18n();
  return (
    <select
      className="language"
      aria-label={t("language")}
      value={locale}
      onChange={(event) => setLocale(event.target.value as Locale)}
    >
      {locales.map((option) => (
        <option key={option} value={option} lang={option}>
          {names[option]}
        </option>
      ))}
    </select>
  );
}
