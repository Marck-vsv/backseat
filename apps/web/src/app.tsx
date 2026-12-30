import { ApiError, type Entered, enterRoom, readCode, type RoomError } from "@backseat/room";
import { JoinForm, RoomView } from "@backseat/ui";
import { useEffect, useState } from "react";

import E2eeWorker from "livekit-client/e2ee-worker?worker";

const API_URL = "/api";
const NAME = "backseat.name";

const codeInAddress = () => readCode(location.pathname.slice(1));

export function App() {
  const [code, setCode] = useState(codeInAddress);
  const [name, setName] = useState(() => localStorage.getItem(NAME) ?? "");
  const [entered, setEntered] = useState<Entered>();
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<RoomError>();

  useEffect(() => {
    if (!entered) return;
    const { session } = entered;
    // Leaving right away keeps a reloaded page from showing up twice in the list.
    const leave = () => session.leave();
    addEventListener("pagehide", leave);
    return () => removeEventListener("pagehide", leave);
  }, [entered]);

  useEffect(() => {
    const navigate = () => {
      entered?.session.leave();
      setEntered(undefined);
      setCode(codeInAddress());
    };
    addEventListener("popstate", navigate);
    return () => removeEventListener("popstate", navigate);
  }, [entered]);

  const enter = async (code: string, name: string) => {
    setBusy(true);
    setError(undefined);
    try {
      const createWorker = () => new E2eeWorker();
      const entered = await enterRoom({ apiUrl: API_URL, code, name, createWorker });
      localStorage.setItem(NAME, name);
      setCode(entered.code);
      setName(name);
      if (codeInAddress() !== entered.code) history.pushState(null, "", `/${entered.code}`);
      setEntered(entered);
    } catch (error) {
      setError(error instanceof ApiError ? error.code : "internal");
    } finally {
      setBusy(false);
    }
  };

  if (entered) {
    return (
      <RoomView
        session={entered.session}
        code={entered.code}
        link={`${location.origin}/${entered.code}`}
        onAgain={() => {
          setEntered(undefined);
          void enter(entered.code, name);
        }}
        onOther={() => {
          history.pushState(null, "", "/");
          setCode("");
          setEntered(undefined);
        }}
      />
    );
  }
  return <JoinForm key={code} code={code} name={name} busy={busy} error={error} onSubmit={enter} />;
}
