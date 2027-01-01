import type { JoinRoom, Joined } from "@backseat/api-types";
import { Device } from "@backseat/e2ee";

import { ApiError, createRoom, joinRoom, toBase64 } from "./api.ts";
import { canDecrypt, LiveKitConnection } from "./media.ts";
import { RoomSession } from "./session.ts";

export type { Media, Person } from "@backseat/api-types";
export { ApiError, type RoomError } from "./api.ts";
export { readCode } from "./code.ts";
export { canDecrypt, type Stream } from "./media.ts";
export type { RemoteAudioTrack, RemoteVideoTrack } from "livekit-client";
export type { RoomSession, RoomState } from "./session.ts";
export { loadVolume, saveVolume, type Volume } from "./volume.ts";

export interface EnterOptions {
  apiUrl: string;
  /** Absent to create a room. */
  code?: string | undefined;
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
  const { public_key } = person;
  const joined: Joined = await (code
    ? joinRoom(apiUrl, { code, ...person })
    : createRoom(apiUrl, { name, public_key }));
  const session = new RoomSession({
    apiUrl,
    person,
    device,
    joined,
    createMedia: (events) => new LiveKitConnection(createWorker(), events),
  });
  return { session, code: joined.code };
}
