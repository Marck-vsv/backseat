import type { Locale } from "@backseat/i18n";
import { StopIcon, useI18n } from "@backseat/ui";
import { type CSSProperties, type ReactNode, useEffect, useId, useRef, useState } from "react";

import {
  failureText,
  type Failure,
  listScreens,
  listWindows,
  type Picture,
  type Quality,
  restoreWindow,
  type Sound,
  type Source,
  toFailure,
  type Window,
} from "./engine.ts";
import { Overlay } from "./modal.tsx";
import { ScreenPicture } from "./screen-picture.tsx";
import { isComplete, SoundPanel } from "./sound-panel.tsx";

export const QUALITIES: Record<Quality, { height: number; frameRate: number; rate: number }> = {
  "720p60": { height: 720, frameRate: 60, rate: 3 },
  "1080p30": { height: 1080, frameRate: 30, rate: 4 },
  "1080p60": { height: 1080, frameRate: 60, rate: 6 },
};
const REFRESH = 1000;
/** There can be many of them, and each picture is a capture of its own. */
const REFRESH_WINDOWS = 3000;
const COLUMNS = 5;

const isSame = (one: Window, other: { handle: number; pid: number }) =>
  one.handle === other.handle && one.pid === other.pid;

interface PickerProps {
  locale: Locale;
  /** What was chosen last time, except for the sound, which is always a new choice. */
  last: Source | undefined;
  changing: boolean;
  /** Rejects with a `Failure`. */
  onStart(source: Source): Promise<void>;
  onClose(): void;
}

export function Picker({ locale, last, changing, onStart, onClose }: PickerProps) {
  const { t } = useI18n();
  const id = useId();
  const [screens, setScreens] = useState<string[]>([]);
  const [windows, setWindows] = useState<Window[]>([]);
  const [chosen, setChosen] = useState(last && "screen" in last ? last.screen : undefined);
  /** Instead of a screen. */
  const [window, setWindow] = useState<Window>();
  /** To look for once, because it may be gone. */
  const before = useRef(last && "handle" in last ? last : undefined);
  const [sound, setSound] = useState<Sound>();
  const [quality, setQuality] = useState<Quality>(last?.quality ?? "1080p30");
  const [starting, setStarting] = useState(false);
  const [failure, setFailure] = useState<Failure>();

  useEffect(() => {
    const refresh = () => {
      listScreens().then(setScreens, () => setFailure("internal"));
      listWindows().then((found) => {
        setWindows(found);
        setWindow((window) => window && (found.find((other) => isSame(other, window)) ?? window));
        const { current } = before;
        const again = current && found.find((window) => isSame(window, current));
        before.current = undefined;
        if (again) pickWindow(again);
      }, () => setWindows([]));
    };
    refresh();
    const timer = setInterval(refresh, 2 * REFRESH);
    return () => clearInterval(timer);
  }, []);

  const pickScreen = (screen: string) => {
    before.current = undefined;
    setChosen(screen);
    if (window) setSound(undefined);
    setWindow(undefined);
  };
  const pickWindow = (next: Window) => {
    before.current = undefined;
    if (window && isSame(window, next)) return;
    setWindow(next);
    setSound({ mode: "window" });
  };
  const at = Math.max(0, screens.indexOf(chosen ?? ""));
  const screen = screens[at];
  const nameOf = (index: number) => t("source_screen_number", { number: index + 1 });
  const current: Picture | undefined =
    window ?? (screen === undefined ? undefined : { screen, number: at + 1 });
  // It can close while this is open, and only says so when it is time to start.
  const isGone = !!window && !windows.some((other) => isSame(other, window));
  // From front to back they would change places all the time.
  const listed = [...windows, ...(isGone ? [window] : [])].sort(
    (one, other) => one.name.localeCompare(other.name, locale) || one.handle - other.handle,
  );
  const across = listed.length ? Math.min(screens.length, 3) || 1 : COLUMNS;

  const start = async () => {
    if (!current || !isComplete(sound)) return;
    setStarting(true);
    setFailure(undefined);
    try {
      if (window) await restoreWindow(window);
      await onStart({ ...toPicture(current), quality, sound });
    } catch (error) {
      setFailure(toFailure(error));
      setStarting(false);
    }
  };

  return (
    <Overlay className="picker" labelledBy={id} onClose={onClose}>
      <div className="picker-card">
        <div className="picker-title">
          <h2 id={id}>{t(changing ? "picker_title_change" : "picker_title")}</h2>
          <button type="button" aria-label={t("close")} title={t("close")} onClick={onClose}>
            <StopIcon size={21} />
          </button>
        </div>
        <div className="picker-choices">
          <section className="picker-see" aria-label={t("picker_see")}>
            <div className="picker-preview">
              {window?.minimized ? (
                <div className="picker-minimized">{t("picker_minimized_text")}</div>
              ) : (
                current && (
                  <ScreenPicture
                    key={window ? window.handle : screen}
                    picture={toPicture(current)}
                    detail={960}
                    every={REFRESH}
                    frozen={window?.flashes}
                  />
                )
              )}
              <div className="picker-seeing" role="status">
                {t("picker_seeing")} <strong>{window ? window.name : screen && nameOf(at)}</strong>
              </div>
            </div>
            <div className="picker-sources">
              <Group name={t("picker_screens")} columns={across}>
                {screens.map((screen, index) => (
                  <button
                    key={screen}
                    type="button"
                    aria-label={nameOf(index)}
                    aria-pressed={!window && index === at}
                    onClick={() => pickScreen(screen)}
                  >
                    <ScreenPicture
                      picture={{ screen, number: index + 1 }}
                      detail={240}
                      every={REFRESH}
                    />
                    <span>{nameOf(index)}</span>
                  </button>
                ))}
              </Group>
              {listed.length > 0 && (
                <Group name={t("picker_windows")} columns={COLUMNS - across}>
                  {listed.map((one) => (
                    <button
                      key={`${one.handle} ${one.pid}`}
                      type="button"
                      aria-label={one.name}
                      title={one.title}
                      aria-pressed={!!window && isSame(one, window)}
                      onClick={() => pickWindow(one)}
                    >
                      {one.minimized ? (
                        <div className="picker-minimized">{t("picker_minimized")}</div>
                      ) : (
                        <ScreenPicture
                          picture={toPicture(one)}
                          detail={240}
                          every={REFRESH_WINDOWS}
                          frozen={one.flashes}
                        />
                      )}
                      <span>{one.name}</span>
                    </button>
                  ))}
                </Group>
              )}
            </div>
          </section>
          <SoundPanel
            locale={locale}
            sound={sound}
            window={window}
            failure={failure && t(failureText(failure))}
            onChange={setSound}
          />
        </div>
        <div className="picker-end">
          <div className="segments picker-quality" role="group" aria-label={t("picker_quality")}>
            {Object.entries(QUALITIES).map(([key, { height, frameRate, rate }]) => (
              <button
                key={key}
                type="button"
                aria-pressed={quality === key}
                onClick={() => setQuality(key as Quality)}
              >
                <span className="quality-name">{t("quality", { height, frameRate })}</span>
                <span className="quality-rate">{t("picker_rate", { rate })}</span>
              </button>
            ))}
          </div>
          <button
            className="filled picker-start"
            type="button"
            disabled={!isComplete(sound) || !current || starting}
            onClick={() => void start()}
          >
            {t(changing ? "picker_change" : "picker_start")}
          </button>
        </div>
      </div>
    </Overlay>
  );
}

interface GroupProps {
  name: string;
  columns: number;
  children: ReactNode;
}

function Group({ name, columns, children }: GroupProps) {
  return (
    <div role="group" aria-label={name} style={{ "--columns": columns } as CSSProperties}>
      <div className="picker-group" aria-hidden="true">
        {name}
      </div>
      <div className="picker-tiles">{children}</div>
    </div>
  );
}

const toPicture = (source: Picture): Picture =>
  "screen" in source ? source : { handle: source.handle, pid: source.pid, name: source.name };
