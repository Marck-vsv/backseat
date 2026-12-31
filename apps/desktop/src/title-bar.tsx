import { Logo, useI18n } from "@backseat/ui";
import { getCurrentWindow } from "@tauri-apps/api/window";

import type { UpdateState } from "./updates.ts";

interface TitleBarProps {
  /** Absent inside a room, which has its own button. */
  onSettings: (() => void) | undefined;
  update: UpdateState;
  /** Hides the update, which would have to wait. */
  transmitting: boolean;
  onInstall(): void;
}

export function TitleBar({ onSettings, update, transmitting, onInstall }: TitleBarProps) {
  const { t } = useI18n();
  const appWindow = getCurrentWindow();
  const { step, version = "" } = update;
  const downloading = step === "downloading";
  const controls = [
    { label: t("window_minimize"), path: "M18 22 H28", act: () => appWindow.minimize() },
    { label: t("window_maximize"), path: "M18 17 H28 V27 H18 Z", act: () => appWindow.toggleMaximize() },
    { label: t("close"), path: "M18 17 L28 27 M28 17 L18 27", act: () => appWindow.close() },
  ];
  return (
    <header className="title-bar" data-tauri-drag-region>
      <Logo size={22} />
      <span className="title-bar-name" data-tauri-drag-region>
        Backseat
      </span>
      {(downloading || (step === "found" && !transmitting)) && (
        <button
          className="filled title-bar-update"
          type="button"
          title={t(`update_${step}`, { version })}
          disabled={downloading}
          onClick={onInstall}
        >
          {t(downloading ? "update_bar_downloading" : "update_bar", { version })}
        </button>
      )}
      {onSettings && (
        <button className="title-bar-settings" type="button" onClick={onSettings}>
          {t("settings")}
        </button>
      )}
      <div className="window-controls">
        {controls.map(({ label, path, act }) => (
          <button key={path} type="button" aria-label={label} tabIndex={-1} onClick={() => void act()}>
            <svg width="46" height="44" viewBox="0 0 46 44" aria-hidden="true">
              <path d={path} />
            </svg>
          </button>
        ))}
      </div>
    </header>
  );
}
