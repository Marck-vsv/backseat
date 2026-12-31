import {
  ApiError,
  canDecrypt,
  type Entered,
  enterRoom,
  readCode,
  type RoomError,
} from "@backseat/room";
import { JoinForm, ReceivingKeys, RoomView } from "@backseat/ui";
import { useEffect, useRef, useState } from "react";

import E2eeWorker from "livekit-client/e2ee-worker?worker";

const API_URL = "/api";
const NAME = "backseat.name";
/** Code of the room that this tab is in. It outlives a reload, but not the tab. */
const INSIDE = "backseat.inside";

const pathOf = (code: string) => `/join/${code}`;

/** Rooms used to be at the root, and the first app still makes those links. */
const OLD_PATH = /^\/[0-9a-z]{4}-[0-9a-z]{4}\/?$/i;

function codeInAddress(): string | undefined {
  const { pathname } = location;
  return pathname.startsWith("/join/") || OLD_PATH.test(pathname) ? readCode(pathname) : undefined;
}

export function App() {
  const [code, setCode] = useState(codeInAddress);
  const [name, setName] = useState(() => localStorage.getItem(NAME) ?? "");
  const [entered, setEntered] = useState<Entered>();
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<RoomError | undefined>(() => (canDecrypt() ? undefined : "unsupported"));
  const [returning, setReturning] = useState(
    () => !error && !!name && !!code && sessionStorage.getItem(INSIDE) === code,
  );

  useEffect(() => {
    if (!entered) return;
    const { session, code } = entered;
    sessionStorage.setItem(INSIDE, code);
    const unsubscribe = session.subscribe(() => {
      if (session.getState().status === "ended") sessionStorage.removeItem(INSIDE);
    });
    // Leaving right away keeps a reloaded page from showing up twice in the list. It is not the
    // person who leaves, so the page still comes back.
    const leave = () => {
      unsubscribe();
      void session.leave();
    };
    addEventListener("pagehide", leave);
    return () => {
      unsubscribe();
      removeEventListener("pagehide", leave);
    };
  }, [entered]);

  useEffect(() => {
    const navigate = () => {
      void entered?.session.leave();
      setEntered(undefined);
      setError(undefined);
      setCode(codeInAddress());
    };
    addEventListener("popstate", navigate);
    return () => removeEventListener("popstate", navigate);
  }, [entered]);

  const enter = async (code: string, name: string) => {
    if (location.pathname !== pathOf(code)) {
      const same = codeInAddress() === code;
      history[same ? "replaceState" : "pushState"](null, "", pathOf(code));
    }
    setCode(code);
    setName(name);
    setBusy(true);
    setError(undefined);
    try {
      const createWorker = () => new E2eeWorker();
      const entered = await enterRoom({
        apiUrl: API_URL,
        code,
        name,
        client: "browser",
        createWorker,
      });
      localStorage.setItem(NAME, name);
      setEntered(entered);
    } catch (error) {
      setError(error instanceof ApiError ? error.code : "internal");
    } finally {
      setBusy(false);
      setReturning(false);
    }
  };

  const started = useRef(false);
  useEffect(() => {
    if (started.current || !returning || !code) return;
    started.current = true;
    void enter(code, name);
  });

  if (entered) {
    return (
      <RoomView
        session={entered.session}
        code={entered.code}
        name={name}
        onAgain={() => setEntered(undefined)}
      />
    );
  }
  if (returning) return <ReceivingKeys code={code} />;
  return <JoinForm key={code} code={code} name={name} busy={busy} error={error} onSubmit={enter} />;
}
