import { readCode, type RoomError } from "@backseat/room";
import { LivingRoom, useI18n } from "@backseat/ui";
import { useId, useState } from "react";

interface HomeProps {
  name: string;
  /** From a link opened in the browser. */
  link: string;
  busy: boolean;
  error: RoomError | undefined;
  onEnter(name: string, code?: string): void;
}

export function Home({ name: initialName, link: initialLink, busy, error, onEnter }: HomeProps) {
  const { t } = useI18n();
  const [name, setName] = useState(initialName);
  const [link, setLink] = useState(initialLink);
  const [missing, setMissing] = useState<"name" | "link">();
  /** Which of the two buttons the error is about. */
  const [joining, setJoining] = useState(!!initialLink);
  const id = useId();

  const enter = (joining: boolean) => {
    const code = joining ? readCode(link) : undefined;
    setJoining(joining);
    if (!name.trim()) return setMissing("name");
    if (joining && !code) return setMissing("link");
    setMissing(undefined);
    onEnter(name.trim(), code);
  };
  const failed = !missing && !busy && error;
  const problem =
    failed &&
    (failed === "room_not_found"
      ? `${t("closed_title")}. ${t("closed_text")}`
      : failed === "unsupported"
        ? t("unsupported_title")
        : t(`error_${failed}`));
  return (
    <main className="home">
      <LivingRoom />
      <div className="home-card">
        <div>
          <h1>{t("home_title")}</h1>
          <p>{t("home_text")}</p>
        </div>
        <form
          className="field"
          noValidate
          onSubmit={(event) => {
            event.preventDefault();
            enter(false);
          }}
        >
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
          {!joining && problem && <Problem text={problem} />}
          <button className="filled home-create" type="submit" disabled={busy}>
            {t("home_create")}
          </button>
        </form>
        <form
          className="field home-link"
          noValidate
          onSubmit={(event) => {
            event.preventDefault();
            enter(true);
          }}
        >
          <label htmlFor={`${id}-link`}>{t("join_link")}</label>
          <div className="home-link-row">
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
            <button className="outlined" type="submit" disabled={busy}>
              {t("home_enter")}
            </button>
          </div>
          {missing === "link" && <Problem text={t("join_link_missing")} />}
          {joining && problem && <Problem text={problem} />}
        </form>
      </div>
    </main>
  );
}

const Problem = ({ text }: { text: string }) => (
  <span className="problem" role="alert">
    {text}
  </span>
);
