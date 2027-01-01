import type { RoomSession, Stream } from "@backseat/room";
import { type ReactNode, useEffect, useRef, useState, useSyncExternalStore } from "react";

import { CodeBubble, Door, DoorMessage, ReceivingKeys, RoomClosed } from "./door.tsx";
import { Encryption } from "./encryption.tsx";
import { Glow } from "./glow.tsx";
import { useI18n } from "./i18n.tsx";
import {
  InviteIcon,
  LeaveIcon,
  LinkIcon,
  LockIcon,
  SettingsIcon,
  SizeIcon,
  StopIcon,
  TransmitIcon,
} from "./icons.tsx";
import { Tile } from "./tile.tsx";

const MY_COLOR = "var(--me)";
const COLORS = ["#A4506C", "#36739B", "#86672F", "#5C6788"];

/** What the person is transmitting. */
export interface OwnStream {
  /** A screen, or the program of a window. */
  source: string;
  height: number;
  frameRate: number;
  sound: "all" | "none" | { program: string };
  paused: boolean;
  /** The window that it shows is minimized or closed. */
  away: boolean;
  /** In milliseconds, without the time spent paused. */
  elapsed(): number;
}

/** What only the app does. A browser can't transmit. */
export interface RoomHost {
  own: OwnStream | undefined;
  /** What the own screen looks like now. */
  preview(large: boolean): ReactNode;
  shortcut: string;
  glass: boolean;
  onTransmit(): void;
  onPause(paused: boolean): void;
  onStop(): void;
  onInvite(): void;
  onCopyLink(): void;
  onSettings(): void;
}

interface RoomViewProps {
  session: RoomSession;
  code: string;
  name: string;
  onAgain(): void;
  host?: RoomHost;
}

export function RoomView({ session, code, name, onAgain, host }: RoomViewProps) {
  const { t } = useI18n();
  const room = useSyncExternalStore(session.subscribe, session.getState);
  const [chosen, setChosen] = useState<string>();
  /** Until the first choice, the own screen is in the middle when nothing else is. */
  const [ownWatched, setOwnWatched] = useState<boolean>();
  const [explaining, setExplaining] = useState(false);
  const colorOf = useColors();
  useEffect(() => {
    if (!chosen) return;
    const reduce = (event: KeyboardEvent) => {
      // An open dialog is what Esc closes first.
      if (event.key === "Escape" && !document.querySelector("dialog[open]")) setChosen(undefined);
    };
    addEventListener("keydown", reduce);
    return () => removeEventListener("keydown", reduce);
  }, [chosen]);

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
  const sourceOf = ({ screen, program }: Stream) =>
    program ?? (screen ? t("source_screen_number", { number: screen }) : t("source_screen"));
  const nameOf = (id: string) => room.people.find((person) => person.id === id)?.name ?? "";
  const watched = room.streams.filter((stream) => stream.watching);
  const enlarged = watched.find((stream) => stream.personId === chosen);
  // The next transmission starts in the middle again.
  if (!host?.own && ownWatched !== undefined) setOwnWatched(undefined);
  const ownTile = !!host?.own && (ownWatched ?? !watched.length);
  const ownEnlarged = ownTile && chosen === room.personId;
  const tiles = enlarged ? [enlarged] : ownEnlarged ? [] : watched;
  const showOwnTile = ownTile && !enlarged;
  const shown = tiles.length + Number(showOwnTile);
  const focused = !!enlarged || ownEnlarged;
  const queue = focused ? [] : room.streams.filter((stream) => !stream.watching);
  const others = room.people.filter((person) => person.id !== room.personId);
  const own = host?.own;
  const alone = !!host && !others.length;
  const ownSource = own?.source;
  const idle = tiles.length ? "person_watching" : "person_connected";
  const here = own ? (own.paused ? "own_state_paused" : "own_state_live") : "person_here";
  return (
    <div className="room">
      {(host?.glass ?? true) && <Glow watching={tiles.length > 0 || !!own} />}
      <div className="room-layout">
        <main>
          {host && own && <OwnBar own={own} host={host} />}
          <div className="stage">
            {shown > 0 && (
              <div className="tiles" data-layout={focused ? "enlarged" : shown > 1 ? "many" : "one"}>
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
                {host && own && showOwnTile && (
                  <OwnTile
                    own={own}
                    enlarged={ownEnlarged}
                    onResize={() => setChosen(ownEnlarged ? undefined : room.personId)}
                    onStop={() => {
                      setChosen(undefined);
                      setOwnWatched(false);
                    }}
                  >
                    {host.preview(true)}
                  </OwnTile>
                )}
              </div>
            )}
            {alone && !own && (
              <section className="waiting">
                <CodeBubble code={code} size="medium" />
                <h2>{t("room_empty")}</h2>
                <p>{t("room_empty_text")}</p>
                <button type="button" onClick={host.onCopyLink}>
                  {t("room_empty_copy")}
                </button>
              </section>
            )}
            {!room.streams.length && !own && !alone && (
              <section className="waiting" role="status">
                <h2>{t("room_waiting")}</h2>
                <p>{t(reconnecting ? "room_reconnecting" : "room_waiting_hint")}</p>
              </section>
            )}
            {(queue.length > 0 || (own && !ownTile && !focused)) && (
              <div className="queue" data-alone={!shown}>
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
                {host && own && !ownTile && (
                  <div className="queued" data-paused={own.paused}>
                    {host.preview(false)}
                    <button
                      type="button"
                      aria-label={t("own_watch")}
                      onClick={() => setOwnWatched(true)}
                    >
                      {t("stream_watch")}
                    </button>
                    <div className="queued-text">{t(own.paused ? "own_screen_paused" : "own_screen")}</div>
                  </div>
                )}
              </div>
            )}
          </div>
          <div className="controls">
            {host && !own && (
              <button className="main-action" type="button" onClick={host.onTransmit}>
                <TransmitIcon />
                {t("room_transmit")}
              </button>
            )}
            {room.soundBlocked && watched.some((stream) => stream.hasSound) && (
              <button className="main-action" type="button" onClick={() => session.allowSound()}>
                {t("room_sound_blocked")}
              </button>
            )}
            {host && (
              <button type="button" onClick={host.onInvite}>
                <InviteIcon />
                {t("room_invite")}
              </button>
            )}
            <button className="leave" type="button" onClick={() => void session.leave()}>
              <LeaveIcon />
              {t("room_leave")}
            </button>
          </div>
        </main>
        {!focused && (
          <aside aria-label={t("people_label")}>
            <div className="room-code">
              <CodeBubble code={code} size="small" />
              {host && (
                <button
                  className="icon-button"
                  type="button"
                  aria-label={t("room_copy")}
                  title={t("room_copy")}
                  onClick={host.onCopyLink}
                >
                  <LinkIcon />
                </button>
              )}
            </div>
            <div className="people">
              <h2>{t("people_title", { total: others.length + 1 })}</h2>
              <ul>
                <Person
                  name={t("people_you", { name })}
                  color={MY_COLOR}
                  state={ownSource ?? t(idle)}
                  live={!!own}
                />
                {others.map((person) => {
                  const stream = room.streams.find(({ personId }) => personId === person.id);
                  const away = person.client === "browser" ? "person_browser" : "person_connected";
                  return (
                    <Person
                      key={person.id}
                      name={person.name}
                      color={colorOf(person.id)}
                      state={stream ? sourceOf(stream) : t(away)}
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
                  <div className="person-state">{t(here)}</div>
                </div>
                {host && (
                  <button
                    className="icon-button"
                    type="button"
                    aria-label={t("settings")}
                    title={t("settings")}
                    onClick={host.onSettings}
                  >
                    <SettingsIcon />
                  </button>
                )}
              </div>
            </div>
          </aside>
        )}
      </div>
      {explaining && <Encryption onClose={() => setExplaining(false)} />}
    </div>
  );
}

function OwnBar({ own, host }: { own: OwnStream; host: RoomHost }) {
  const { t } = useI18n();
  const { source, height, frameRate, sound, paused, away } = own;
  const summary = t("own_summary", {
    source,
    quality: t("quality", { height, frameRate }),
    sound:
      typeof sound === "object"
        ? t("own_sound_program", sound)
        : t(sound === "all" ? "own_sound_all" : "own_sound_none"),
  });
  return (
    <div className="own" role="status" data-paused={paused}>
      <strong>{t(paused ? "own_paused" : away ? "own_away" : "own_live")}</strong>
      <span className="own-summary">{summary}</span>
      <Clock elapsed={own.elapsed} />
      <div className="own-actions">
        <button
          type="button"
          title={t("own_shortcut", { shortcut: host.shortcut })}
          onClick={() => host.onPause(!paused)}
        >
          {t(paused ? "own_resume" : "own_pause")}
        </button>
        <button type="button" onClick={host.onTransmit}>
          {t("own_change")}
        </button>
        <button className="own-stop" type="button" onClick={host.onStop}>
          {t("own_stop")}
        </button>
      </div>
    </div>
  );
}

interface OwnTileProps {
  own: OwnStream;
  enlarged: boolean;
  onResize(): void;
  onStop(): void;
  children: ReactNode;
}

function OwnTile({ own, enlarged, onResize, onStop, children }: OwnTileProps) {
  const { t } = useI18n();
  const { source, height, frameRate, paused } = own;
  const sizeLabel = t(enlarged ? "own_reduce" : "own_enlarge");
  return (
    <section className="tile" aria-label={t("own_screen")} data-paused={paused}>
      {children}
      <div className="tile-bar">
        <div className="tile-text">
          <div className="tile-name">{t(paused ? "own_screen_paused" : "own_screen")}</div>
          <div className="tile-details">
            {source}, {t("quality", { height, frameRate })}
          </div>
        </div>
        <button
          className="icon-button"
          type="button"
          aria-label={sizeLabel}
          title={sizeLabel}
          onClick={onResize}
        >
          <SizeIcon enlarged={enlarged} />
        </button>
        <button
          className="icon-button"
          type="button"
          aria-label={t("own_unwatch")}
          title={t("own_unwatch")}
          onClick={onStop}
        >
          <StopIcon />
        </button>
      </div>
    </section>
  );
}

function Clock({ elapsed }: { elapsed(): number }) {
  const [, tick] = useState(0);
  useEffect(() => {
    const timer = setInterval(() => tick((count) => count + 1), 500);
    return () => clearInterval(timer);
  }, []);
  const seconds = Math.floor(elapsed() / 1000);
  const two = (value: number) => String(value).padStart(2, "0");
  // Read aloud every second, it would hide everything else.
  return (
    <span className="own-time" aria-live="off">
      {two(Math.floor(seconds / 60))}:{two(seconds % 60)}
    </span>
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
