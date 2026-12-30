import { formatCode, isComplete, readCode, type RoomError } from "@backseat/room";
import { useId, useState } from "react";

import { useI18n } from "./i18n.tsx";
import { OpenInApp } from "./open-in-app.tsx";

interface JoinFormProps {
  code: string;
  name: string;
  busy: boolean;
  error: RoomError | undefined;
  onSubmit(code: string, name: string): void;
}

export function JoinForm({ code: initialCode, name: initialName, busy, error, onSubmit }: JoinFormProps) {
  const { t } = useI18n();
  const [code, setCode] = useState(() => readCode(initialCode));
  const [name, setName] = useState(initialName);
  const id = useId();
  const complete = isComplete(code);
  const wrongCode = error === "room_not_found";
  return (
    <form
      className="join"
      onSubmit={(event) => {
        event.preventDefault();
        if (!busy) onSubmit(code, name.trim());
      }}
    >
      <h1>{t("join_title")}</h1>
      <label className="plate" data-wrong={wrongCode || undefined}>
        <span>{t("join_code")}</span>
        <input
          value={code}
          onChange={(event) => setCode(formatCode(event.target.value))}
          onPaste={(event) => {
            event.preventDefault();
            setCode(readCode(event.clipboardData.getData("text")));
          }}
          placeholder="K7M2-QP9X"
          autoFocus={!complete}
          autoComplete="off"
          autoCapitalize="characters"
          spellCheck={false}
          required
          pattern=".{9}"
          aria-invalid={wrongCode}
          aria-describedby={`${id}-error`}
        />
      </label>
      <label className="field">
        <span>{t("join_name")}</span>
        <input
          value={name}
          onChange={(event) => setName(event.target.value)}
          autoFocus={complete}
          autoComplete="nickname"
          maxLength={32}
          required
          aria-describedby={`${id}-hint`}
        />
        <small className="hint" id={`${id}-hint`}>
          {t("join_name_hint")}
        </small>
      </label>
      <p className="error" id={`${id}-error`} role="alert">
        {error && t(`error_${error}`)}
      </p>
      <button className="button primary" type="submit" aria-disabled={busy}>
        {busy ? t("join_busy") : t("join_submit")}
      </button>
      {complete && <OpenInApp code={code} />}
      <details className="limits">
        <summary>{t("limits_title")}</summary>
        <p>{t("limits_intro")}</p>
        <ul>
          <li>{t("limits_link")}</li>
          <li>{t("limits_server")}</li>
          <li>{t("limits_metadata")}</li>
          <li>{t("limits_device")}</li>
        </ul>
      </details>
    </form>
  );
}
