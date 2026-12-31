import type { Locale } from "@backseat/i18n";
import { useI18n } from "@backseat/ui";
import { useId } from "react";

import { version } from "../package.json";
import { Modal } from "./modal.tsx";
import { type Preferences, type Theme, THEMES } from "./preferences.ts";
import { SHORTCUT } from "./shortcut.ts";

const LANGUAGES: Record<Locale, string> = { "pt-BR": "Português (Brasil)", en: "English" };

interface SettingsProps {
  preferences: Preferences;
  onChange(change: Partial<Preferences>): void;
  onClose(): void;
}

export function Settings({ preferences, onChange, onClose }: SettingsProps) {
  const { t } = useI18n();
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
      <div className="setting">
        <span className="setting-name">{t("settings_version", { version })}</span>
      </div>
    </Modal>
  );
}
