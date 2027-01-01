import type { RoomSession, Stream, Volume } from "@backseat/room";
import { type CSSProperties, type ReactNode, useEffect, useRef, useState, useSyncExternalStore } from "react";

import { arrange } from "./arrange.ts";
import { CodeBubble, Door, DoorMessage, ReceivingKeys, RoomClosed } from "./door.tsx";
import { Encryption } from "./encryption.tsx";
import { enterFullScreen, isTouch, leaveFullScreen, useFullScreen, useIdle } from "./full-screen.ts";
import { Glow } from "./glow.tsx";
import { useI18n } from "./i18n.tsx";
import {
  FocusIcon,
  FullScreenIcon,
  InviteIcon,
  LeaveIcon,
  LinkIcon,
  LockIcon,
  SettingsIcon,
  SizeIcon,
  StopIcon,
  StreamsIcon,
  TransmitIcon,
} from "./icons.tsx";
import { Tile } from "./tile.tsx";
import { useSize } from "./use-size.ts";
import { MuteButton, Sound, useVolumes } from "./volume.tsx";

const MY_COLOR = "var(--me)";
const COLORS = ["#A4506C", "#36739B", "#86672F", "#5C6788"];
/** The widest that one stream gets on its own, and one that nobody opened yet. */
const ALONE = 790;
const CARD = 360;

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
  preview(): ReactNode;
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
  /** Whose stream takes the window, or the whole screen. */
  const [chosen, setChosen] = useState<string>();
  const [menu, setMenu] = useState(false);
  const frame = useRef<HTMLDivElement>(null);
  /** Where leaving the full screen goes back to. */
  const wasEnlarged = useRef(false);
  /** Who is large while the others wait below, without sound. */
  const [spotlight, setSpotlight] = useState<string>();
  const [ownWatched, setOwnWatched] = useState(false);
  const [explaining, setExplaining] = useState(false);
  const [space, size] = useSize();
  const colorOf = useColors();
  const nameOf = (id: string) => room.people.find((person) => person.id === id)?.name ?? "";
  const own = host?.own;
  const isOpen = (id: string | undefined) =>
    !!id &&
    (id === room.personId
      ? !!own && ownWatched
      : room.streams.some(({ personId, watching }) => personId === id && watching));
  const full = useFullScreen(frame, () => {
    setMenu(false);
    if (!wasEnlarged.current) setChosen(undefined);
  });
  /** One of them takes the whole window. */
  const filled = isOpen(chosen);
  const focused = !filled && isOpen(spotlight);
  const [volumeOf, setVolume] = useVolumes(filled ? chosen : focused ? spotlight : undefined, nameOf);
  const idle = useIdle(filled);
  useEffect(() => {
    if (full && !filled) leaveFullScreen();
  }, [full, filled]);
  useEffect(() => {
    if (!chosen) return;
    const back = (event: KeyboardEvent) => {
      // An open dialog is what Esc closes first.
      if (event.key !== "Escape" || document.querySelector("dialog[open]")) return;
      if (document.fullscreenElement) leaveFullScreen();
      else if (menu) setMenu(false);
      else setChosen(undefined);
    };
    addEventListener("keydown", back);
    return () => removeEventListener("keydown", back);
  }, [chosen, menu]);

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
  const watched = room.streams.filter((stream) => stream.watching);
  // The next transmission starts hidden again.
  if (!own && ownWatched) setOwnWatched(false);
  const ownOpen = !!own && ownWatched;
  const isShown = (id: string) => !filled || id === chosen;
  const first = (a: string, b: string) => Number(b === spotlight) - Number(a === spotlight);
  const shown = [...watched.map(({ personId }) => personId), ...(ownOpen ? [room.personId] : [])]
    .filter(isShown)
    .sort(focused ? first : () => 0);
  const waiting = room.streams.filter((stream) =>
    filled ? stream.personId !== chosen : !stream.watching,
  );
  const others = room.people.filter((person) => person.id !== room.personId);
  const alone = !!host && !others.length;
  const ownSource = own?.source;
  const mine = watched.length ? "person_watching" : "person_connected";
  const state = own ? (own.paused ? "own_state_paused" : "own_state_live") : "person_here";
  const reduce = () => {
    wasEnlarged.current = false;
    setChosen(undefined);
    setMenu(false);
    leaveFullScreen();
  };
  const fillScreen = async (id: string, video?: HTMLVideoElement | null) => {
    wasEnlarged.current = filled;
    setChosen(id);
    // The player of the iPhone goes over the page, which stays as it was.
    if ((await enterFullScreen(frame.current, video)) === "video") setChosen(undefined);
  };
  const resize = (id: string, video?: HTMLVideoElement | null) => {
    if (filled) reduce();
    // A phone has no room to spare, so there it takes the whole screen.
    else if (isTouch()) void fillScreen(id, video);
    else setChosen(id);
  };
  const open = (id: string) => {
    if (id === room.personId) setOwnWatched(true);
    else session.watch(id, true);
    if (filled) setChosen(id);
    setMenu(false);
  };
  const close = (id: string) => {
    if (id === chosen) reduce();
    if (id === spotlight) setSpotlight(undefined);
    if (id === room.personId) setOwnWatched(false);
    else session.watch(id, false);
  };
  const soundOf = (stream: Stream) => ({
    name: nameOf(stream.personId),
    volume: volumeOf(stream.personId),
    onChange: (volume: Volume) => setVolume(stream.personId, volume),
  });
  const ownCard = !!own && (filled ? chosen !== room.personId : !ownOpen);
  const cardCount = waiting.length + Number(ownCard);
  const isFocused = focused && shown.length > 1;
  const [big, limit] = !shown.length
    ? [cardCount, CARD]
    : isFocused
      ? [1, Infinity]
      : [shown.length, shown.length > 1 ? Infinity : ALONE];
  const { minHeight, boxes } = arrange(size, big, shown.length + cardCount - big, limit);
  const styleOf = (at: number) => (filled ? { inset: 0 } : boxes[at]);
  const tileStyle = (id: string) => styleOf(shown.indexOf(id));
  const cardStyle = (at: number) => (filled ? undefined : boxes[shown.length + at]);
  const cards = (
    <>
      {waiting.map((stream, at) => {
        const person = nameOf(stream.personId);
        return (
          <Card
            key={stream.personId}
            style={cardStyle(at)}
            label={t("stream_watch_person", { name: person })}
            text={`${person}, ${sourceOf(stream)}`}
            onWatch={() => open(stream.personId)}
          >
            {stream.video && <SmallVideo track={stream.video} />}
            {stream.watching && stream.hasSound && <MuteButton {...soundOf(stream)} />}
          </Card>
        );
      })}
      {own && ownCard && (
        <Card
          style={cardStyle(waiting.length)}
          label={t("own_watch")}
          text={t(own.paused ? "own_screen_paused" : "own_screen")}
          onWatch={() => open(room.personId)}
        />
      )}
    </>
  );
  const fullLabel = t(full ? "stream_full_leave" : "stream_full");
  const focusOf = (id: string) => {
    const isOn = isFocused && id === spotlight;
    const label =
      id === room.personId
        ? t(isOn ? "own_unfocus" : "own_focus")
        : t(isOn ? "stream_unfocus" : "stream_focus", { name: nameOf(id) });
    return (
      !filled &&
      shown.length > 1 && (
        <button
          className="icon-button"
          type="button"
          aria-label={label}
          title={label}
          data-on={isOn}
          onClick={() => setSpotlight(isOn ? undefined : id)}
        >
          <FocusIcon />
        </button>
      )
    );
  };
  const actionsOf = (id: string) => (
    <>
      {!isTouch() && (
        <button
          className="icon-button tile-size"
          type="button"
          aria-label={fullLabel}
          title={fullLabel}
          onClick={() => (full ? leaveFullScreen() : void fillScreen(id))}
        >
          <FullScreenIcon full={full} />
        </button>
      )}
      {filled && cardCount > 0 && (
        <button
          className="icon-button"
          type="button"
          aria-label={t("stream_others")}
          title={t("stream_others")}
          aria-expanded={menu}
          onClick={() => setMenu(!menu)}
        >
          <StreamsIcon />
        </button>
      )}
    </>
  );
  const soundBlocked = room.soundBlocked && watched.some((stream) => stream.hasSound);
  return (
    <div ref={frame} className="room" data-filled={filled} data-idle={idle}>
      {!filled && (host?.glass ?? true) && <Glow watching={shown.length > 0} />}
      {watched.map(
        ({ personId, audio }) =>
          audio && <Sound key={personId} track={audio} volume={volumeOf(personId)} />,
      )}
      <div className="room-layout">
        <main>
          {host && own && <OwnBar own={own} host={host} />}
          <div className="stage">
            {shown.length + cardCount > 0 && (
              <div ref={space} className="tiles" style={{ minHeight: filled ? 0 : minHeight }}>
                {watched
                  .filter(({ personId }) => isShown(personId))
                  .map((stream) => {
                    const { personId } = stream;
                    return (
                      <Tile
                        key={personId}
                        style={tileStyle(personId)}
                        stream={stream}
                        sound={soundOf(stream)}
                        source={sourceOf(stream)}
                        hasKey={room.keys.has(personId)}
                        reconnecting={reconnecting}
                        enlarged={filled}
                        focus={focusOf(personId)}
                        actions={actionsOf(personId)}
                        onResize={(video) => resize(personId, video)}
                        onStop={() => close(personId)}
                      />
                    );
                  })}
                {host && own && ownOpen && isShown(room.personId) && (
                  <OwnTile
                    style={tileStyle(room.personId)}
                    own={own}
                    enlarged={filled}
                    focus={focusOf(room.personId)}
                    actions={actionsOf(room.personId)}
                    onResize={() => resize(room.personId)}
                    onStop={() => close(room.personId)}
                  >
                    {host.preview()}
                  </OwnTile>
                )}
                {!filled && cards}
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
            {filled && menu && cardCount > 0 && (
              <div className="stream-menu" role="group" aria-label={t("stream_others")}>
                {cards}
              </div>
            )}
          </div>
          {(!filled || soundBlocked) && (
            <div className="controls">
              {host && !own && !filled && (
                <button className="main-action" type="button" onClick={host.onTransmit}>
                  <TransmitIcon />
                  {t("room_transmit")}
                </button>
              )}
              {soundBlocked && (
                <button className="main-action" type="button" onClick={() => session.allowSound()}>
                  {t("room_sound_blocked")}
                </button>
              )}
              {host && !filled && (
                <button type="button" onClick={host.onInvite}>
                  <InviteIcon />
                  {t("room_invite")}
                </button>
              )}
              {!filled && (
                <button className="leave" type="button" onClick={() => void session.leave()}>
                  <LeaveIcon />
                  {t("room_leave")}
                </button>
              )}
            </div>
          )}
        </main>
        {!filled && (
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
                  state={ownSource ?? t(mine)}
                  live={!!own}
                  watching={ownOpen}
                  onSelect={own && (() => (ownOpen ? close : open)(room.personId))}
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
                      onSelect={stream && (() => (stream.watching ? close : open)(person.id))}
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
                  <div className="person-state">{t(state)}</div>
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

interface CardProps {
  style: CSSProperties | undefined;
  label: string;
  text: string;
  onWatch(): void;
  children?: ReactNode;
}

/** A stream that is not in the middle, to open. */
function Card({ style, label, text, onWatch, children }: CardProps) {
  const { t } = useI18n();
  return (
    <div className="queued" style={style}>
      {children}
      <button className="queued-watch" type="button" aria-label={label} onClick={onWatch}>
        {t("stream_watch")}
      </button>
      <div className="queued-text">{text}</div>
    </div>
  );
}

function SmallVideo({ track }: { track: NonNullable<Stream["video"]> }) {
  const video = useRef<HTMLVideoElement>(null);
  useEffect(() => {
    const element = video.current;
    if (!element) return;
    track.attach(element);
    return () => void track.detach(element);
  }, [track]);
  return <video ref={video} autoPlay playsInline muted />;
}

interface OwnTileProps {
  style: CSSProperties | undefined;
  own: OwnStream;
  enlarged: boolean;
  focus: ReactNode;
  actions: ReactNode;
  onResize(): void;
  onStop(): void;
  children: ReactNode;
}

function OwnTile(props: OwnTileProps) {
  const { style, own, enlarged, focus, actions, onResize, onStop, children } = props;
  const { t } = useI18n();
  const { source, height, frameRate, paused } = own;
  const sizeLabel = t(enlarged ? "own_reduce" : "own_enlarge");
  return (
    <section className="tile" style={style} aria-label={t("own_screen")} data-paused={paused}>
      {children}
      <div className="tile-bar">
        <div className="tile-text">
          <div className="tile-name">{t(paused ? "own_screen_paused" : "own_screen")}</div>
          <div className="tile-details">
            {source}, {t("quality", { height, frameRate })}
          </div>
        </div>
        {focus}
        <button
          className="icon-button tile-size"
          type="button"
          aria-label={sizeLabel}
          title={sizeLabel}
          onClick={onResize}
        >
          {isTouch() ? <FullScreenIcon full={enlarged} /> : <SizeIcon enlarged={enlarged} />}
        </button>
        {actions}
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
  /** Opens or closes the stream. Absent without one. */
  onSelect?: (() => void) | undefined;
}

function Person({ name, color, state, live = false, watching = false, onSelect }: PersonProps) {
  const { t } = useI18n();
  const content = (
    <>
      <Avatar name={name} color={color} />
      <div className="person-text">
        <div className="person-name">{name}</div>
        <div className="person-state">{state}</div>
      </div>
      {live && <span className="live">{t("people_live")}</span>}
    </>
  );
  return (
    <li data-watching={watching}>
      {onSelect ? (
        <button type="button" aria-pressed={watching} onClick={onSelect}>
          {content}
        </button>
      ) : (
        content
      )}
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
