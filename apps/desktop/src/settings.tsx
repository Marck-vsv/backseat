import type { Locale } from "@backseat/i18n";
import { useI18n } from "@backseat/ui";
import { getVersion } from "@tauri-apps/api/app";
import { useEffect, useId, useState } from "react";

import { Modal } from "./modal.tsx";
import { type Preferences, type Theme, THEMES } from "./preferences.ts";
import { SHORTCUT } from "./shortcut.ts";
import type { UpdateState } from "./updates.ts";

const LANGUAGES: Record<Locale, string> = { "pt-BR": "Português (Brasil)", en: "English" };

interface SettingsProps {
  preferences: Preferences;
  onChange(change: Partial<Preferences>): void;
  update: UpdateState;
  /** Whoever is transmitting is never interrupted. */
  transmitting: boolean;
  onSearch(): void;
  onInstall(): void;
  onClose(): void;
}

export function Settings({
  preferences,
  onChange,
  update,
  transmitting,
  onSearch,
  onInstall,
  onClose,
}: SettingsProps) {
  const { t } = useI18n();
  const [version, setVersion] = useState("");
  useEffect(() => void getVersion().then(setVersion), []);
  const { step, version: newer = "" } = update;
  const waiting = step === "found" && transmitting;
  const installs = step === "found" || step === "downloading";
  const id = useId();
  return (
    <Modal title={t("settings")} onClose={onClose}>
      <div className="field">
        <label htmlFor={id}>{t("settings_language")}</label>
        <select
          id={id}
          value={preferences.locale}
          onChange={(event) => onChange({ locale: event.target.value as Locale })}
        >
          {Object.entries(LANGUAGES).map(([locale, name]) => (
            <option key={locale} value={locale}>
              {name}
            </option>
          ))}
        </select>
      </div>
      <div className="field">
        <label htmlFor={`${id}-theme`}>{t("settings_theme")}</label>
        <select
          id={`${id}-theme`}
          value={preferences.theme}
          onChange={(event) => onChange({ theme: event.target.value as Theme })}
        >
          {THEMES.map((theme) => (
            <option key={theme} value={theme}>
              {t(`theme_${theme}`)}
            </option>
          ))}
        </select>
      </div>
      <label className="setting">
        <span className="setting-text">
          <span className="setting-name">{t("settings_glass")}</span>
          {t("settings_glass_text")}
        </span>
        <input
          type="checkbox"
          checked={preferences.glass}
          onChange={(event) => onChange({ glass: event.target.checked })}
        />
      </label>
      <div className="setting">
        <div className="setting-text">
          <span className="setting-name">{t("settings_pause")}</span>
          {t("settings_pause_text")}
        </div>
        <kbd>{SHORTCUT}</kbd>
      </div>
      <div className="setting">
        <div className="setting-text">
          <span className="setting-name">{t("settings_sound")}</span>
          {t("settings_sound_text")}
        </div>
      </div>
      <div className="setting setting-update">
        <div className="setting-text">
          <span className="setting-name">{t("settings_version", { version })}</span>
          <div role="status">{t(`update_${waiting ? "waiting" : step}`, { version: newer })}</div>
        </div>
        <button
          className="outlined"
          type="button"
          disabled={waiting || step === "searching" || step === "downloading"}
          onClick={installs ? onInstall : onSearch}
        >
          {t(installs ? "update_install" : "update_search")}
        </button>
      </div>
    </Modal>
  );
}
