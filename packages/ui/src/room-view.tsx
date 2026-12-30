import type { RoomSession, Stream } from "@backseat/room";
import { useRef, useState, useSyncExternalStore } from "react";

import { CodeBubble, Door, DoorMessage, ReceivingKeys, RoomClosed } from "./door.tsx";
import { Encryption } from "./encryption.tsx";
import { Glow } from "./glow.tsx";
import { useI18n } from "./i18n.tsx";
import { LeaveIcon, LockIcon } from "./icons.tsx";
import { Tile } from "./tile.tsx";

const MY_COLOR = "#0A7D4D";
const COLORS = ["#A4506C", "#36739B", "#86672F", "#5C6788"];

interface RoomViewProps {
  session: RoomSession;
  code: string;
  name: string;
  onAgain(): void;
}

export function RoomView({ session, code, name, onAgain }: RoomViewProps) {
  const { t } = useI18n();
  const room = useSyncExternalStore(session.subscribe, session.getState);
  const [chosen, setChosen] = useState<string>();
  const [explaining, setExplaining] = useState(false);
  const colorOf = useColors();

  if (room.status === "connecting") return <ReceivingKeys code={code} />;
  if (room.status === "ended") {
    const { error } = room;
    if (error === "room_not_found") return <RoomClosed code={code} />;
    const reason = error && error !== "unsupported" ? t(`error_${error}`) : undefined;
    return (
      <Door code={code}>
        <DoorMessage title={t("left_title")} text={reason}>
          <button type="button" onClick={onAgain}>
            {t("left_again")}
          </button>
        </DoorMessage>
      </Door>
    );
  }

  const reconnecting = room.status === "reconnecting";
  const sourceOf = ({ screen }: Stream) =>
    screen ? t("source_screen_number", { number: screen }) : t("source_screen");
  const nameOf = (id: string) => room.people.find((person) => person.id === id)?.name ?? "";
  const watched = room.streams.filter((stream) => stream.watching);
  const enlarged = watched.find((stream) => stream.personId === chosen);
  const tiles = enlarged ? [enlarged] : watched;
  const queue = enlarged ? [] : room.streams.filter((stream) => !stream.watching);
  const others = room.people.filter((person) => person.id !== room.personId);
  return (
    <div className="room">
      <Glow watching={tiles.length > 0} />
      <div className="room-layout">
        <main>
          <div className="stage">
            {tiles.length > 0 && (
              <div className="tiles" data-layout={enlarged ? "enlarged" : tiles.length > 1 ? "many" : "one"}>
                {tiles.map((stream) => {
                  const { personId } = stream;
                  return (
                    <Tile
                      key={personId}
                      stream={stream}
                      name={nameOf(personId)}
                      source={sourceOf(stream)}
                      hasKey={room.keys.has(personId)}
                      reconnecting={reconnecting}
                      enlarged={!!enlarged}
                      onResize={() => setChosen(enlarged ? undefined : personId)}
                      onStop={() => {
                        setChosen(undefined);
                        session.watch(personId, false);
                      }}
                    />
                  );
                })}
              </div>
            )}
            {!room.streams.length && (
              <section className="waiting" role="status">
                <h2>{t("room_waiting")}</h2>
                <p>{t(reconnecting ? "room_reconnecting" : "room_waiting_hint")}</p>
              </section>
            )}
            {queue.length > 0 && (
              <div className="queue" data-alone={!tiles.length}>
                {queue.map((stream) => {
                  const person = nameOf(stream.personId);
                  return (
                    <div key={stream.personId} className="queued">
                      <button
                        type="button"
                        aria-label={t("stream_watch_person", { name: person })}
                        onClick={() => session.watch(stream.personId, true)}
                      >
                        {t("stream_watch")}
                      </button>
                      <div className="queued-text">
                        {person}, {sourceOf(stream)}
                      </div>
                    </div>
                  );
                })}
              </div>
            )}
          </div>
          <div className="controls">
            {room.soundBlocked && watched.some((stream) => stream.hasSound) && (
              <button className="sound" type="button" onClick={() => session.allowSound()}>
                {t("room_sound_blocked")}
              </button>
            )}
            <button className="leave" type="button" onClick={() => session.leave()}>
              <LeaveIcon />
              {t("room_leave")}
            </button>
          </div>
        </main>
        {!enlarged && (
          <aside aria-label={t("people_label")}>
            <div className="room-code">
              <CodeBubble code={code} small />
            </div>
            <div className="people">
              <h2>{t("people_title", { total: others.length + 1 })}</h2>
              <ul>
                <Person
                  name={t("people_you", { name })}
                  color={MY_COLOR}
                  state={t(tiles.length ? "person_watching" : "person_connected")}
                />
                {others.map((person) => {
                  const stream = room.streams.find(({ personId }) => personId === person.id);
                  const idle = person.client === "browser" ? "person_browser" : "person_connected";
                  return (
                    <Person
                      key={person.id}
                      name={person.name}
                      color={colorOf(person.id)}
                      state={stream ? sourceOf(stream) : t(idle)}
                      live={!!stream}
                      watching={stream?.watching}
                    />
                  );
                })}
              </ul>
              {room.streams.length > 0 && <p>{t("people_hint")}</p>}
            </div>
            <div className="me">
              <button type="button" onClick={() => setExplaining(true)}>
                <LockIcon />
                {t("encryption")}
              </button>
              <div className="me-text">
                <Avatar name={name} color={MY_COLOR} />
                <div className="person-text">
                  <div className="me-name">{name}</div>
                  <div className="person-state">{t("person_here")}</div>
                </div>
              </div>
            </div>
          </aside>
        )}
      </div>
      {explaining && <Encryption onClose={() => setExplaining(false)} />}
    </div>
  );
}

interface PersonProps {
  name: string;
  color: string;
  state: string;
  live?: boolean;
  watching?: boolean | undefined;
}

function Person({ name, color, state, live = false, watching = false }: PersonProps) {
  const { t } = useI18n();
  return (
    <li data-watching={watching}>
      <Avatar name={name} color={color} />
      <div className="person-text">
        <div className="person-name">{name}</div>
        <div className="person-state">{state}</div>
      </div>
      {live && <span className="live">{t("people_live")}</span>}
    </li>
  );
}

const Avatar = ({ name, color }: { name: string; color: string }) => (
  <span className="avatar" style={{ background: color }} aria-hidden="true">
    {[...name][0]?.toUpperCase()}
  </span>
);

/** Colors go by order of arrival, and nobody changes color when someone leaves. */
function useColors() {
  const known = useRef(new Map<string, string>());
  return (id: string) => {
    const color = known.current.get(id) ?? COLORS[known.current.size % COLORS.length] ?? MY_COLOR;
    known.current.set(id, color);
    return color;
  };
}
