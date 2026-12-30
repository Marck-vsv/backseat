import { ApiError, type Entered, enterRoom, type RoomSession } from "@backseat/room";
import E2eeWorker from "livekit-client/e2ee-worker?worker";

import { API_URL } from "./server.ts";

const PATIENCE = 15_000;

/** Enters a room, or creates one without a `code`. Resolves once everything is connected. */
export async function enter(name: string, code: string | undefined): Promise<Entered> {
  const createWorker = () => new E2eeWorker();
  const entered = await enterRoom({ apiUrl: API_URL, code, name, client: "app", createWorker });
  await connected(entered.session);
  return entered;
}

function connected(session: RoomSession): Promise<void> {
  return new Promise((resolve, reject) => {
    const finish = (error?: ApiError) => {
      clearTimeout(timer);
      unsubscribe();
      if (error) reject(error);
      else resolve();
    };
    const check = () => {
      const { status, error } = session.getState();
      if (status === "connected") finish();
      if (status === "ended") finish(new ApiError(error ?? "unreachable"));
    };
    const unsubscribe = session.subscribe(check);
    const timer = setTimeout(() => {
      finish(new ApiError("unreachable"));
      void session.leave();
    }, PATIENCE);
    check();
  });
}
