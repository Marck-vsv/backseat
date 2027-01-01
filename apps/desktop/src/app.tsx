import { ApiError, type Entered, readCode, type RoomError } from "@backseat/room";
import { type RoomHost, RoomView, useI18n } from "@backseat/ui";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { useCallback, useEffect, useRef, useState, useSyncExternalStore } from "react";

import type { Translate } from "@backseat/i18n";
import { engine, failureText, type Source } from "./engine.ts";
import { enter } from "./enter.ts";
import { Home } from "./home.tsx";
import { Invite } from "./invite.tsx";
import { Picker, QUALITIES } from "./picker.tsx";
import type { Preferences } from "./preferences.ts";
import { ScreenPicture } from "./screen-picture.tsx";
import { roomLink } from "./server.ts";
import { Settings } from "./settings.tsx";
import { SHORTCUT } from "./shortcut.ts";
import { TitleBar } from "./title-bar.tsx";
import { Toast } from "./toast.tsx";
import { type Live, Transmission } from "./transmission.ts";
import { updateEngine, Updates } from "./updates.ts";

/** Each picture costs the processor some, so the small one comes less often. */
const PREVIEW = { large: { detail: 1280, every: 150 }, small: { detail: 480, every: 1000 } };
/** Time to say goodbye to the server when the window closes. */
const GOODBYE = 1000;
/** Some people leave the app open for days. */
const UPDATE_SEARCH_EVERY = 3 * 60 * 1000;

interface Stay extends Entered {
  transmission: Transmission;
}

interface AppProps {
  preferences: Preferences;
  onPreferences(change: Partial<Preferences>): void;
}

const nothing = () => () => {};

export function App({ preferences, onPreferences }: AppProps) {
  const { t } = useI18n();
  const [stay, setStay] = useState<Stay>();
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<RoomError>();
  const [link, setLink] = useState("");
  const [dialog, setDialog] = useState<"picker" | "invite" | "settings">();
  const [toast, setToast] = useState<{ text: string }>();
  const [last, setLast] = useState<Source>();
  const transmission = stay?.transmission;
  const live = useSyncExternalStore(
    transmission?.subscribe ?? nothing,
    () => transmission?.getState(),
  );

  const latest = useRef({ t, stay, busy, name: preferences.name });
  latest.current = { t, stay, busy, name: preferences.name };
  const notify = useCallback((text: string) => setToast({ text }), []);

  const goodbye = useCallback(async () => {
    const { stay } = latest.current;
    if (!stay) return;
    const left = Promise.all([stay.transmission.close(), stay.session.leave()]);
    await Promise.race([left, new Promise((resolve) => setTimeout(resolve, GOODBYE))]);
  }, []);
  const [updates] = useState(
    () =>
      new Updates(updateEngine, {
        isTransmitting: () => !!latest.current.stay?.transmission.getState(),
        beforeInstall: goodbye,
      }),
  );
  const update = useSyncExternalStore(updates.subscribe, updates.getState);

  const goIn = useCallback(
    async (name: string, code?: string) => {
      onPreferences({ name });
      setBusy(true);
      setError(undefined);
      try {
        const entered = await enter(name, code);
        const transmission = new Transmission(entered.session, engine, {
          onFailure: (failure) => notify(latest.current.t(failureText(failure))),
          onShortcutTaken: () => notify(latest.current.t("shortcut_taken", { shortcut: SHORTCUT })),
        });
        setStay({ ...entered, transmission });
      } catch (error) {
        setError(error instanceof ApiError ? error.code : "internal");
      } finally {
        setBusy(false);
      }
    },
    [notify, onPreferences],
  );

  useEffect(() => {
    if (!stay) return;
    const { session, transmission } = stay;
    const check = () => {
      const { status, error } = session.getState();
      if (status !== "ended") return;
      void transmission.close();
      setStay(undefined);
      setDialog(undefined);
      setLink("");
      setError(error);
    };
    check();
    return session.subscribe(check);
  }, [stay]);

  useEffect(() => {
    const pause = listen("pause", () => latest.current.stay?.transmission.togglePause());
    const close = getCurrentWindow().onCloseRequested(goodbye);
    return () => {
      void pause.then((stop) => stop());
      void close.then((stop) => stop());
    };
  }, [goodbye]);

  const openLinks = useCallback(
    async (links: string[] | null) => {
      const code = links?.map(readCode).find(Boolean);
      const { stay, busy, name } = latest.current;
      // Whoever is transmitting stays. The window is already in front to show why.
      if (!code || busy || code === stay?.code || stay?.transmission.getState()) return;
      await stay?.session.leave();
      setLink(roomLink(code));
      if (name) await goIn(name, code);
    },
    [goIn],
  );
  const started = useRef(false);
  useEffect(() => {
    if (!started.current) {
      started.current = true;
      void invoke<string[] | null>("plugin:deep-link|get_current").then(openLinks);
      void updates.searchQuietly();
    }
    const links = listen<string[]>("deep-link://new-url", ({ payload }) => void openLinks(payload));
    return () => void links.then((stop) => stop());
  }, [openLinks, updates]);

  useEffect(() => {
    const timer = setInterval(() => void updates.searchQuietly(), UPDATE_SEARCH_EVERY);
    return () => clearInterval(timer);
  }, [updates]);

  const copyLink = async () => {
    if (!stay) return;
    await navigator.clipboard.writeText(roomLink(stay.code));
    notify(t("room_copied"));
  };
  const host: RoomHost = {
    own: live && toOwn(live, t),
    preview: (large) =>
      last && (
        <ScreenPicture
          key={"screen" in last ? last.screen : last.handle}
          picture={last}
          frozen={!!live?.paused}
          {...(large ? PREVIEW.large : PREVIEW.small)}
        />
      ),
    shortcut: SHORTCUT,
    glass: preferences.glass,
    onTransmit: () => setDialog("picker"),
    onPause: (paused) => transmission?.pause(paused),
    onStop: () => {
      void transmission?.stop();
      notify(t("own_stopped"));
    },
    onInvite: () => setDialog("invite"),
    onCopyLink: () => void copyLink(),
    onSettings: () => setDialog("settings"),
  };
  /** Settings shows how it went, but the bar has no room for that. */
  const installFromBar = async () => {
    await updates.install();
    const { step } = updates.getState();
    if (step !== "found") notify(t(`update_${step}`));
  };
  const closeDialog = () => setDialog(undefined);
  return (
    <div className="window">
      <TitleBar
        onSettings={stay ? undefined : () => setDialog("settings")}
        update={update}
        transmitting={!!live}
        onInstall={() => void installFromBar()}
      />
      <div className="content">
        {stay ? (
          <RoomView
            session={stay.session}
            code={stay.code}
            name={preferences.name}
            onAgain={() => setStay(undefined)}
            host={host}
          />
        ) : (
          <Home
            key={link}
            name={preferences.name}
            link={link}
            busy={busy}
            error={error}
            onEnter={(name, code) => void goIn(name, code)}
          />
        )}
      </div>
      {dialog === "picker" && transmission && (
        <Picker
          locale={preferences.locale}
          last={last}
          changing={!!live}
          onClose={closeDialog}
          onStart={async (source) => {
            await transmission.start(source);
            setLast(source);
            closeDialog();
          }}
        />
      )}
      {dialog === "invite" && stay && (
        <Invite
          code={stay.code}
          link={roomLink(stay.code)}
          onCopy={() => void copyLink()}
          onClose={closeDialog}
        />
      )}
      {dialog === "settings" && (
        <Settings
          preferences={preferences}
          onChange={onPreferences}
          update={update}
          transmitting={!!live}
          onSearch={() => void updates.search()}
          onInstall={() => void updates.install()}
          onClose={closeDialog}
        />
      )}
      {toast && <Toast toast={toast} onDone={() => setToast(undefined)} />}
    </div>
  );
}

function toOwn({ source, paused, away, before, since }: Live, t: Translate): RoomHost["own"] {
  const { height, frameRate } = QUALITIES[source.quality];
  const elapsed = () => (paused ? before : before + Date.now() - since);
  const name = "screen" in source ? t("source_screen_number", { number: source.number }) : source.name;
  const { sound: chosen } = source;
  const sound =
    chosen.mode === "window"
      ? { program: name }
      : chosen.mode === "program"
        ? { program: chosen.name }
        : chosen.mode;
  return { source: name, height, frameRate, sound, paused, away, elapsed };
}
