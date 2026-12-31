import { detectLocale, type Locale } from "@backseat/i18n";

const [NAME, LOCALE, GLASS] = ["backseat.name", "backseat.locale", "backseat.glass"];
const THEME = "backseat.theme";

export const THEMES = ["system", "light", "dark"] as const;
export type Theme = (typeof THEMES)[number];

export interface Preferences {
  name: string;
  locale: Locale;
  /** Blurred backgrounds, which cost some of the graphics card. */
  glass: boolean;
  theme: Theme;
}

export function loadPreferences(): Preferences {
  const locale = localStorage.getItem(LOCALE);
  return {
    name: localStorage.getItem(NAME) ?? "",
    locale: detectLocale(locale ? [locale] : navigator.languages),
    glass: localStorage.getItem(GLASS) !== "off",
    theme: THEMES.find((theme) => theme === localStorage.getItem(THEME)) ?? "system",
  };
}

export function savePreferences({ name, locale, glass, theme }: Preferences): void {
  localStorage.setItem(NAME, name);
  localStorage.setItem(LOCALE, locale);
  localStorage.setItem(GLASS, glass ? "on" : "off");
  localStorage.setItem(THEME, theme);
}
