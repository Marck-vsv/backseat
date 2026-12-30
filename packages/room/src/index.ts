import type { JoinRoom, Joined } from "@backseat/api-types";
import { Device } from "@backseat/e2ee";

import { ApiError, joinRoom, toBase64 } from "./api.ts";
import { canDecrypt, LiveKitConnection } from "./media.ts";
import { RoomSession } from "./session.ts";

export type { Person } from "@backseat/api-types";
export { ApiError, type RoomError } from "./api.ts";
export { readCode } from "./code.ts";
export { canDecrypt, type Stream } from "./media.ts";
export type { RoomSession, RoomState } from "./session.ts";
export { loadVolume, saveVolume, type Volume } from "./volume.ts";

export interface EnterOptions {
  apiUrl: string;
  code: string;
  name: string;
  client: JoinRoom["client"];
  /** Creates LiveKit's `e2ee-worker`. Each bundler has its own way to do it. */
  createWorker(): Worker;
}

export interface Entered {
  session: RoomSession;
  code: string;
}

export async function enterRoom(options: EnterOptions): Promise<Entered> {
  const { apiUrl, code, name, client, createWorker } = options;
  if (!canDecrypt()) throw new ApiError("unsupported");
  const device = await Device.generate();
  const person = { name, client, public_key: toBase64(device.publicKey) };
  const joined: Joined = await joinRoom(apiUrl, { code, ...person });
  const session = new RoomSession({
    apiUrl,
    person,
    device,
    joined,
    createMedia: (events) => new LiveKitConnection(createWorker(), events),
  });
  return { session, code: joined.code };
}
