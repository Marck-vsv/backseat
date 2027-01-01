import type { Locale } from "@backseat/i18n";
import { LockIcon, useI18n } from "@backseat/ui";
import { useEffect, useRef, useState } from "react";

import { listBrowsersWithDiscord, listPrograms, type Program, type Sound, type Window } from "./engine.ts";

/** Often enough to catch speech and the pauses in it. */
const LISTEN_EVERY = 500;
const TABS_EVERY = 3000;
/** Between two words or two notes it is still playing. */
const HOLD = 3000;

const ICONS: Record<Program["kind"], string> = {
  game: "M7 8 H17 Q21 8 21 13 Q21 18 18 18 Q16.500 18 15 15.500 H9 Q7.500 18 6 18 Q3 18 3 13 Q3 8 7 8 Z M8 10.500 V13.500 M6.500 12 H9.500 M15.500 12 H16.500",
  browser:
    "M12 3 A9 9 0 1 0 12 21 A9 9 0 1 0 12 3 Z M3 12 H21 M12 3 Q7 7.500 7 12 T12 21 M12 3 Q17 7.500 17 12 T12 21",
  music: "M9 18 V6 L20 4 V16 M9 18 A3 2.500 0 1 1 3 18 A3 2.500 0 1 1 9 18 Z M20 16 A3 2.500 0 1 1 14 16 A3 2.500 0 1 1 20 16 Z",
  editor: "M8 7 L3 12 L8 17 M16 7 L21 12 L16 17 M13.500 5 L10.500 19",
  other: "M4 9 V15 H8 L13 19 V5 L8 9 Z M16.500 9 Q18.500 12 16.500 15",
};
const LEVELS = [
  [12, 20, 15, 18, 9],
  [8, 14, 10, 6, 11],
  [10, 8, 16, 13, 17],
];

/** What plays on this PC, while this is open. */
export function usePrograms(without: string[]): Program[] {
  const [programs, setPrograms] = useState<Program[]>([]);
  const heardAt = useRef(new Map<string, number>());
  const key = without.join("|");
  useEffect(() => {
    let current = true;
    let timer: ReturnType<typeof setTimeout>;
    const refresh = async () => {
      const list = await listPrograms(key ? key.split("|") : []).catch(() => []);
      if (!current) return;
      const now = Date.now();
      for (const { id, playing } of list) if (playing) heardAt.current.set(id, now);
      const isPlaying = (id: string) => now - (heardAt.current.get(id) ?? 0) < HOLD;
      setPrograms(list.map((program) => ({ ...program, playing: isPlaying(program.id) })));
      timer = setTimeout(() => void refresh(), LISTEN_EVERY);
    };
    void refresh();
    return () => {
      current = false;
      clearTimeout(timer);
    };
  }, [key]);
  return programs;
}

function useBrowsersWithDiscord(): string[] {
  const [browsers, setBrowsers] = useState<string[]>([]);
  useEffect(() => {
    const refresh = () => void listBrowsersWithDiscord().then(setBrowsers, () => setBrowsers([]));
    refresh();
    const timer = setInterval(refresh, TABS_EVERY);
    return () => clearInterval(timer);
  }, []);
  return browsers;
}

interface SoundPanelProps {
  locale: Locale;
  sound: Sound | undefined;
  /** The one in the picture. Absent for a whole screen. */
  window: Window | undefined;
  failure: string | undefined;
  onChange(sound: Sound): void;
}

export function SoundPanel({ locale, sound, window, failure, onChange }: SoundPanelProps) {
  const { t } = useI18n();
  // Kept while another option is tried.
  const [without, setWithout] = useState<string[]>([]);
  const programs = usePrograms(without);
  const withDiscord = useBrowsersWithDiscord();

  const isAll = sound?.mode === "all";
  const single =
    sound?.mode === "window" ? window?.program : sound?.mode === "program" ? sound.program : undefined;
  const isIn = ({ id, blocked }: Program) =>
    isAll ? !without.includes(id) && !blocked : single === id;
  const only = ({ id, name }: Program) => onChange({ mode: "program", program: id, name });
  const toggle = (program: Program) => {
    if (!isAll) return only(program);
    const { id } = program;
    const next = without.includes(id) ? without.filter((other) => other !== id) : [...without, id];
    setWithout(next);
    onChange({ mode: "all", without: next });
  };
  const chosen = sound?.mode === "program" ? sound.program : undefined;
  const first = programs.find(({ playing }) => playing) ?? programs[0];
  const modes = [
    {
      name: t("picker_sound_all"),
      on: isAll,
      take: () => onChange({ mode: "all", without }),
    },
    ...(window
      ? [
          {
            name: t("picker_sound_window"),
            on: sound?.mode === "window",
            take: () => onChange({ mode: "window" }),
          },
        ]
      : []),
    {
      name: t("picker_sound_program"),
      on: sound?.mode === "program",
      take: () => {
        if (chosen) return;
        if (first) only(first);
        else onChange({ mode: "program", program: "", name: "" });
      },
    },
    {
      name: t("picker_sound_none"),
      on: sound?.mode === "none",
      take: () => onChange({ mode: "none" }),
    },
  ];

  const inside = programs.filter(isIn);
  // A window that never played anything is not in the list.
  const own = sound?.mode === "window" && window && { id: window.program, name: window.name };
  const risky = [...inside, ...(own ? [own] : [])].find(({ id }) => withDiscord.includes(id));
  const others = programs.filter(({ id, kind }) => kind !== "browser" && !withDiscord.includes(id));
  const safe =
    others.find(({ kind, playing }) => kind === "game" && playing) ??
    others.find(({ kind }) => kind === "game") ??
    others.find(({ playing }) => playing);

  const message = () => {
    if (failure) return failure;
    if (!sound) return t("picker_choose");
    if (sound.mode === "none") return t("picker_none");
    if (risky) return t("picker_discord", { program: risky.name });
    if (sound.mode === "window") return t("picker_program", { program: window?.name ?? "" });
    if (sound.mode === "program") {
      if (!sound.program) return t("picker_program_missing");
      return t("picker_program", { program: sound.name });
    }
    if (!inside.length) return t("picker_all_nothing");
    const names = [...inside.map(({ name }) => name), t("picker_all_later")];
    return t("picker_all", { programs: new Intl.ListFormat(locale).format(names) });
  };
  const detail = ({ id, playing, blocked }: Program) => {
    if (isAll && blocked && !without.includes(id)) return t("picker_program_blocked");
    if (withDiscord.includes(id)) return t("picker_discord_tab");
    return t(playing ? "picker_program_playing" : "picker_program_silent");
  };
  return (
    <section className="picker-hear" aria-label={t("picker_hear")}>
      <h3>{t("picker_hear")}</h3>
      <div
        className="segments picker-sound"
        role="group"
        aria-label={t("picker_sound")}
        data-missing={!sound}
      >
        {modes.map(({ name, on, take }) => (
          <button key={name} type="button" aria-pressed={on} onClick={take}>
            {name}
          </button>
        ))}
      </div>
      <div>
        <div
          className="programs"
          role={isAll ? "group" : "radiogroup"}
          aria-label={t("picker_programs")}
        >
          {programs.map((program, index) => (
            <button
              key={program.id}
              className="program"
              type="button"
              role={isAll ? "switch" : "radio"}
              aria-checked={isIn(program)}
              data-playing={program.playing}
              onClick={() => toggle(program)}
            >
              <span className="program-icon" aria-hidden="true">
                <svg width="20" height="20" viewBox="0 0 24 24">
                  <path d={ICONS[program.kind]} />
                </svg>
              </span>
              <span className="program-text">
                <span className="program-name">{program.name}</span>
                <span className="program-detail" data-warning={withDiscord.includes(program.id)}>
                  {detail(program)}
                </span>
              </span>
              <span className="program-level" aria-hidden="true">
                {LEVELS[index % LEVELS.length]!.map((height, bar) => (
                  <span
                    key={bar}
                    style={{
                      height: program.playing ? height : 3,
                      animationDuration: `${0.7 + ((bar * 37 + height) % 50) / 100}s`,
                    }}
                  />
                ))}
              </span>
              <span className="program-mark" aria-hidden="true" />
            </button>
          ))}
        </div>
        <div className="picker-excluded">
          <span className="picker-lock">
            <LockIcon />
          </span>
          <span>
            <span className="picker-excluded-name">{t("picker_excluded")}</span>
            <span className="picker-excluded-text">{t("picker_excluded_text")}</span>
          </span>
        </div>
      </div>
      <div className="picker-message" role="status" data-warning={!!failure || !!risky}>
        <span>{message()}</span>
        {!failure && risky && safe && (
          <button type="button" onClick={() => only(safe)}>
            {t("picker_program_only", { program: safe.name })}
          </button>
        )}
      </div>
    </section>
  );
}

/** Whether it says enough to start. */
export const isComplete = (sound: Sound | undefined): sound is Sound =>
  !!sound && (sound.mode !== "program" || !!sound.program);
