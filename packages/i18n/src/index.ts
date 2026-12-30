import { en } from "./en.ts";
import { ptBR } from "./pt-BR.ts";

export type Messages = { readonly [Key in keyof typeof en]: string };
export type MessageKey = keyof Messages;
export type Translate = (key: MessageKey, values?: Record<string, string | number>) => string;

const messages = { "pt-BR": ptBR, en } satisfies Record<string, Messages>;

export type Locale = keyof typeof messages;
export const locales = Object.keys(messages) as Locale[];

export function isLocale(value: unknown): value is Locale {
  return locales.some((locale) => locale === value);
}

/** Any Portuguese gets pt-BR, and everything unknown gets English. */
export function detectLocale(languages: readonly string[]): Locale {
  for (const language of languages) {
    const base = language.toLowerCase().split("-")[0];
    if (base === "pt") return "pt-BR";
    if (base === "en") return "en";
  }
  return "en";
}

export function translator(locale: Locale): Translate {
  return (key, values = {}) =>
    messages[locale][key].replace(/\{(\w+)\}/g, (hole, name: string) =>
      String(values[name] ?? hole),
    );
}
