import { readCode, type RoomError } from "@backseat/room";
import { useId, useState } from "react";

import { Door, DoorMessage, ReceivingKeys, RoomClosed } from "./door.tsx";
import { useI18n } from "./i18n.tsx";
import { OpenInApp } from "./open-in-app.tsx";

interface JoinFormProps {
  /** Absent when the page was not opened by a link. */
  code: string | undefined;
  name: string;
  busy: boolean;
  error: RoomError | undefined;
  onSubmit(code: string, name: string): void;
}

export function JoinForm({ code, name: initialName, busy, error, onSubmit }: JoinFormProps) {
  const { t } = useI18n();
  const [name, setName] = useState(initialName);
  const [link, setLink] = useState("");
  const [missing, setMissing] = useState<"name" | "link">();
  const id = useId();

  if (busy) return <ReceivingKeys code={code} />;
  if (error === "room_not_found") return <RoomClosed code={code} />;
  if (error === "unsupported") {
    return (
      <Door code={code}>
        <DoorMessage title={t("unsupported_title")} text={t("unsupported_text")} />
      </Door>
    );
  }

  const submit = () => {
    const target = code ?? readCode(link);
    if (!name.trim()) setMissing("name");
    else if (!target) setMissing("link");
    else onSubmit(target, name.trim());
  };
  return (
    <Door code={code}>
      <form
        className="join"
        noValidate
        onSubmit={(event) => {
          event.preventDefault();
          submit();
        }}
      >
        <h1>{t("join_title")}</h1>
        {!code && (
          <>
            <label htmlFor={`${id}-link`}>{t("join_link")}</label>
            <input
              id={`${id}-link`}
              type="text"
              value={link}
              placeholder={t("join_link_hint")}
              autoComplete="off"
              onChange={(event) => {
                setLink(event.target.value);
                setMissing(undefined);
              }}
            />
            {missing === "link" && <Problem text={t("join_link_missing")} />}
          </>
        )}
        <label htmlFor={`${id}-name`}>{t("join_name")}</label>
        <input
          id={`${id}-name`}
          type="text"
          value={name}
          maxLength={32}
          autoComplete="off"
          onChange={(event) => {
            setName(event.target.value);
            setMissing(undefined);
          }}
        />
        {missing === "name" && <Problem text={t("join_name_missing")} />}
        {!missing && error && <Problem text={t(`error_${error}`)} />}
        <button className="join-submit" type="submit">
          {t("join_submit")}
        </button>
        {code && <OpenInApp code={code} />}
        <p>{t("join_hint")}</p>
      </form>
    </Door>
  );
}

const Problem = ({ text }: { text: string }) => (
  <span className="problem" role="alert">
    {text}
  </span>
);
