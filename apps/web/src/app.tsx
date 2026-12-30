import {
  ApiError,
  canDecrypt,
  type Entered,
  enterRoom,
  readCode,
  type RoomError,
} from "@backseat/room";
import { JoinForm, RoomView } from "@backseat/ui";
import { useEffect, useState } from "react";

import E2eeWorker from "livekit-client/e2ee-worker?worker";

const API_URL = "/api";
const NAME = "backseat.name";

const codeInAddress = () => readCode(location.pathname);

export function App() {
  const [code, setCode] = useState(codeInAddress);
  const [name, setName] = useState(() => localStorage.getItem(NAME) ?? "");
  const [entered, setEntered] = useState<Entered>();
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<RoomError | undefined>(() => (canDecrypt() ? undefined : "unsupported"));

  useEffect(() => {
    if (!entered) return;
    const { session } = entered;
    // Leaving right away keeps a reloaded page from showing up twice in the list.
    const leave = () => void session.leave();
    addEventListener("pagehide", leave);
    return () => removeEventListener("pagehide", leave);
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
    if (codeInAddress() !== code) history.pushState(null, "", `/${code}`);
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
    }
  };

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
  return <JoinForm key={code} code={code} name={name} busy={busy} error={error} onSubmit={enter} />;
}
