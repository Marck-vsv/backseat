import { detectLocale, type Locale } from "@backseat/i18n";

const [NAME, LOCALE, GLASS] = ["backseat.name", "backseat.locale", "backseat.glass"];

export interface Preferences {
  name: string;
  locale: Locale;
  /** Blurred backgrounds, which cost some of the graphics card. */
  glass: boolean;
}

export function loadPreferences(): Preferences {
  const locale = localStorage.getItem(LOCALE);
  return {
    name: localStorage.getItem(NAME) ?? "",
    locale: detectLocale(locale ? [locale] : navigator.languages),
    glass: localStorage.getItem(GLASS) !== "off",
  };
}

export function savePreferences({ name, locale, glass }: Preferences): void {
  localStorage.setItem(NAME, name);
  localStorage.setItem(LOCALE, locale);
  localStorage.setItem(GLASS, glass ? "on" : "off");
}
