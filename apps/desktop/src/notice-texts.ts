import type { Translate } from "@backseat/i18n";

import type { Source } from "./engine.ts";
import { SHORTCUT } from "./shortcut.ts";

/** The notice has no translations of its own, to stay as light as possible over a game. */
export interface NoticeTexts {
  live: string;
  paused: string;
  source: string;
  shortcut: string;
  pause: string;
  resume: string;
  startsPaused: boolean;
}

export function noticeQuery(t: Translate, source: Source, startsPaused: boolean): string {
  const texts: NoticeTexts = {
    live: t("own_live"),
    paused: t("own_paused"),
    source: t("source_screen_number", { number: source.number }),
    shortcut: SHORTCUT,
    pause: t("notice_pause"),
    resume: t("notice_resume"),
    startsPaused,
  };
  return new URLSearchParams({ texts: JSON.stringify(texts) }).toString();
}
