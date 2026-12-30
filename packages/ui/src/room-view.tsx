import type { RoomSession } from "@backseat/room";
import { useEffect, useState, useSyncExternalStore } from "react";

import { useI18n } from "./i18n.tsx";
import { OpenInApp } from "./open-in-app.tsx";
import { Player } from "./player.tsx";

interface RoomViewProps {
  session: RoomSession;
  code: string;
  link: string;
  onAgain(): void;
  onOther(): void;
}

export function RoomView({ session, code, link, onAgain, onOther }: RoomViewProps) {
  const { t } = useI18n();
  const room = useSyncExternalStore(session.subscribe, session.getState);

  if (room.status === "ended") {
    return (
      <section className="ended">
        <h1>{t("ended_title")}</h1>
        {room.error && <p role="alert">{t(`error_${room.error}`)}</p>}
        <button className="button primary" type="button" onClick={onAgain}>
          {t("ended_again")}
        </button>
        <button className="button" type="button" onClick={onOther}>
          {t("ended_other")}
        </button>
      </section>
    );
  }

  const nameOf = (id: string) => room.people.find((person) => person.id === id)?.name ?? "?";
  const watched = room.streams.find((stream) => stream.watching);
  return (
    <div className="room">
      <header>
        <span className="plate small">{code}</span>
        <CopyLink link={link} />
        <p role="status">
          {room.status === "connecting" && t("room_connecting")}
          {room.status === "reconnecting" && t("room_reconnecting")}
        </p>
        <OpenInApp code={code} />
        <button className="button" type="button" onClick={() => session.leave()}>
          {t("room_leave")}
        </button>
      </header>
      <main>
        {watched ? (
          <Player
            key={watched.personId}
            stream={watched}
            name={nameOf(watched.personId)}
            hasKey={room.keys.has(watched.personId)}
            onStop={() => session.watch(null)}
          />
        ) : (
          <div className="empty">
            <h2>{t(room.streams.length ? "stream_stopped" : "room_waiting")}</h2>
            {!room.streams.length && <p>{t("room_waiting_hint")}</p>}
            {room.streams.map(({ personId }) => (
              <button
                key={personId}
                className="button primary"
                type="button"
                onClick={() => session.watch(personId)}
              >
                {t("stream_watch", { name: nameOf(personId) })}
              </button>
            ))}
          </div>
        )}
        {room.soundBlocked && watched?.audio && (
          <button className="button primary sound" type="button" onClick={() => session.allowSound()}>
            {t("room_sound_blocked")}
          </button>
        )}
      </main>
      <aside>
        <h2>
          {t("room_people")} <span>{room.people.length}</span>
        </h2>
        <ul>
          {room.people.map(({ id, name }) => (
            <li key={id}>
              <span>{name}</span>
              {id === room.personId && <small>{t("room_you")}</small>}
              {room.streams.some((stream) => stream.personId === id) && (
                <small className="live">{t("room_transmitting")}</small>
              )}
            </li>
          ))}
        </ul>
      </aside>
    </div>
  );
}

function CopyLink({ link }: { link: string }) {
  const { t } = useI18n();
  const [copied, setCopied] = useState(false);
  useEffect(() => {
    if (!copied) return;
    const timer = setTimeout(() => setCopied(false), 2000);
    return () => clearTimeout(timer);
  }, [copied]);
  const copy = () => navigator.clipboard.writeText(link).then(() => setCopied(true));
  return (
    <button className="button" type="button" onClick={() => void copy()} aria-live="polite">
      {t(copied ? "room_copied" : "room_copy")}
    </button>
  );
}
