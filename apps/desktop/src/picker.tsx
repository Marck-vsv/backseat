import type { Locale } from "@backseat/i18n";
import { StopIcon, useI18n } from "@backseat/ui";
import { useEffect, useId, useState } from "react";

import {
  failureText,
  type Failure,
  listScreens,
  type Quality,
  type Screen,
  type Sound,
  type Source,
  toFailure,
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

interface PickerProps {
  locale: Locale;
  /** What was chosen last time, except for the sound, which is always a new choice. */
  last: Omit<Source, "sound"> | undefined;
  changing: boolean;
  /** Rejects with a `Failure`. */
  onStart(source: Source, screen: Screen): Promise<void>;
  onClose(): void;
}

export function Picker({ locale, last, changing, onStart, onClose }: PickerProps) {
  const { t } = useI18n();
  const id = useId();
  const [screens, setScreens] = useState<Screen[]>([]);

  const [chosen, setChosen] = useState(last?.screen);
  const [sound, setSound] = useState<Sound>();
  const [quality, setQuality] = useState<Quality>(last?.quality ?? "1080p30");
  const [starting, setStarting] = useState(false);
  const [failure, setFailure] = useState<Failure>();

  useEffect(() => {
    const refresh = () => {
      listScreens().then(setScreens, () => setFailure("internal"));

    };
    refresh();
    const timer = setInterval(refresh, 2 * REFRESH);
    return () => clearInterval(timer);
  }, []);

  const at = Math.max(0, screens.findIndex((screen) => screen.id === chosen));
  const current = screens[at];
  const nameOf = (index: number) => t("source_screen_number", { number: index + 1 });

  const start = async () => {
    if (!current || !isComplete(sound)) return;
    setStarting(true);
    setFailure(undefined);
    try {
      await onStart({ screen: current.id, number: at + 1, quality, sound }, current);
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
              {current && <ScreenPicture key={current.id} {...toPicture(current)} detail={960} />}
              <div className="picker-seeing" role="status">
                {t("picker_seeing")} <strong>{current && nameOf(at)}</strong>
              </div>
            </div>
            <div role="group" aria-label={t("picker_screens")}>
              <div className="picker-group" aria-hidden="true">
                {t("picker_screens")}
              </div>
              <div className="picker-screens">
                {screens.map((screen, index) => (
                  <button
                    key={screen.id}
                    type="button"
                    aria-label={nameOf(index)}
                    aria-pressed={index === at}
                    onClick={() => setChosen(screen.id)}
                  >
                    <ScreenPicture {...toPicture(screen)} detail={240} />
                    <span>{nameOf(index)}</span>
                  </button>
                ))}
              </div>
            </div>
          </section>
          <SoundPanel
            locale={locale}
            sound={sound}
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

const toPicture = ({ id, width, height }: Screen) => ({ screen: id, width, height, every: REFRESH });
