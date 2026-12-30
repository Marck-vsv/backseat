import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { afterEach, beforeEach, mock, test } from "node:test";

import type { ServerMessage } from "@backseat/api-types";
import { Device, Receiver } from "@backseat/e2ee";

import { toBase64 } from "./api.ts";
import type { MediaConnection, MediaEvents } from "./media.ts";
import { RoomSession } from "./session.ts";

const file = new URL("../../../shared/testdata/envelopes.json", import.meta.url);
const [vector] = JSON.parse(readFileSync(file, "utf8")).valid;
const bytes = (hex: string) => new Uint8Array(Buffer.from(hex, "hex"));
const ENVELOPE = {
  from: vector.sender,
  sender_key: toBase64(bytes(vector.senderPublicKey)),
  envelope: toBase64(bytes(vector.envelope)),
};
const SENDER = { id: vector.sender, name: "Ana", public_key: "", client: "app" } as const;

class FakeSocket {
  static readonly OPEN = 1;
  static all: FakeSocket[] = [];
  static get last(): FakeSocket {
    const last = FakeSocket.all.at(-1);
    assert.ok(last);
    return last;
  }
  readyState = FakeSocket.OPEN;
  sent: { type: string }[] = [];
  onopen?: () => void;
  onmessage?: (event: { data: string }) => void;
  onclose?: () => void;

  constructor() {
    FakeSocket.all.push(this);
    queueMicrotask(() => this.onopen?.());
  }

  send(text: string) {
    this.sent.push(JSON.parse(text));
  }

  close() {
    this.readyState = 3;
    queueMicrotask(() => this.onclose?.());
  }

  receive(message: ServerMessage) {
    this.onmessage?.({ data: JSON.stringify(message) });
  }

  refuse(code: Extract<ServerMessage, { type: "error" }>["code"]) {
    this.receive({ type: "error", code });
    this.close();
  }
}

class FakeMedia implements MediaConnection {
  static all: FakeMedia[] = [];
  readonly streams = [];
  readonly soundBlocked = false;
  readonly events: MediaEvents;
  keys: [string, number, string][] = [];
  connections = 0;
  closed = false;

  constructor(events: MediaEvents) {
    this.events = events;
    FakeMedia.all.push(this);
  }

  async connect() {
    this.connections += 1;
  }

  async setKey(personId: string, generation: number, key: Uint8Array) {
    this.keys.push([personId, generation, Buffer.from(key).toString("hex")]);
  }

  watch() {}
  async allowSound() {}

  close() {
    this.closed = true;
  }
}

/** Real timers and crypto, because WebCrypto does not run inside mocked ones. */
async function until(condition: () => boolean) {
  const limit = performance.now() + 3000;
  while (!condition()) {
    assert.ok(performance.now() < limit, `never happened: ${condition}`);
    await new Promise((resolve) => setTimeout(resolve, 5));
  }
}

const KEY = [vector.sender, vector.generation, vector.mediaKey];
const media = { url: "ws://media", watch_token: "watch", publish_token: "publish" };
const welcome = (envelopes = [ENVELOPE]): ServerMessage => ({
  type: "welcome",
  people: [SENDER],
  envelopes,
  media,
});

async function start() {
  const publicKey = bytes(vector.recipientPublicKey);
  const part = (at: number) => Buffer.from(publicKey.slice(at, at + 32)).toString("base64url");
  const d = Buffer.from(vector.recipientPrivateKey, "hex").toString("base64url");
  const jwk = { kty: "EC", crv: "P-256", d, x: part(1), y: part(33) };
  const curve = { name: "ECDH", namedCurve: "P-256" };
  const key = await crypto.subtle.importKey("jwk", jwk, curve, false, ["deriveBits"]);
  const session = new RoomSession({
    apiUrl: "http://api.test",
    person: { name: "Bia", public_key: toBase64(publicKey), client: "browser" },
    device: new Device(key, publicKey),
    joined: {
      room_id: vector.room,
      person_id: vector.recipient,
      code: "K7M2-QP9X",
      session_token: "token",
    },
    createMedia: (events) => new FakeMedia(events),
  });
  await until(() => FakeSocket.last.sent.length === 1);
  return session;
}

beforeEach(() => {
  FakeSocket.all = [];
  FakeMedia.all = [];
  mock.method(globalThis, "fetch", async () => new Response(null));
  globalThis.WebSocket = FakeSocket as never;
});
afterEach(() => mock.restoreAll());

test("opens the envelopes and hands the keys to the media", async () => {
  const request = mock.method(globalThis, "fetch", async () => new Response(null));
  const session = await start();
  assert.deepEqual(FakeSocket.last.sent, [{ type: "hello", session_token: "token" }]);
  FakeSocket.last.receive(welcome());
  await until(() => session.getState().keys.has(vector.sender));
  assert.deepEqual(FakeMedia.all[0]?.keys, [KEY]);
  assert.equal(session.getState().status, "connected");

  FakeSocket.last.receive({ type: "person_left", person_id: vector.sender });
  assert.deepEqual(session.getState().people, []);
  assert.equal(session.getState().keys.size, 0);
  session.leave();
  const [url, options] = request.mock.calls[0]?.arguments ?? [];
  assert.equal(url, "http://api.test/rooms/leave");
  assert.equal(options?.body, JSON.stringify({ session_token: "token" }));
  assert.ok(FakeMedia.all[0]?.closed);
});

test("forgets the key of someone who leaves while it is being opened", async () => {
  const open = mock.method(Receiver.prototype, "open");
  const session = await start();
  FakeSocket.last.receive(welcome());
  FakeSocket.last.receive({ type: "person_left", person_id: vector.sender });
  await open.mock.calls[0]?.result;
  await new Promise((resolve) => setTimeout(resolve));
  assert.equal(session.getState().keys.size, 0);
  assert.deepEqual(FakeMedia.all[0]?.keys, []);
  session.leave();
});

test("forgets the key of someone who leaves while the connection is down", async () => {
  const session = await start();
  FakeSocket.last.receive(welcome());
  await until(() => session.getState().keys.size === 1);
  FakeMedia.all[0]?.events.onDisconnect();
  await until(() => FakeSocket.all.length === 2);
  FakeSocket.last.receive({ type: "welcome", people: [], envelopes: [], media });
  await until(() => session.getState().status === "connected");
  assert.equal(session.getState().keys.size, 0);
  assert.deepEqual(FakeMedia.all[1]?.keys, []);
  session.leave();
});

test("keeps the media up when only the API connection drops", async () => {
  const session = await start();
  FakeSocket.last.receive(welcome());
  await until(() => session.getState().keys.size === 1);
  FakeSocket.last.close();
  await until(() => FakeSocket.all.length === 2);
  assert.equal(session.getState().status, "reconnecting");
  FakeSocket.last.receive(welcome());
  await until(() => session.getState().status === "connected");
  assert.equal(FakeMedia.all.length, 1);
  assert.equal(FakeMedia.all[0]?.connections, 1);
  session.leave();
});

test("a new media connection gets the keys already opened", async () => {
  const session = await start();
  FakeSocket.last.receive(welcome());
  await until(() => session.getState().keys.size === 1);
  FakeMedia.all[0]?.events.onDisconnect();
  await until(() => FakeSocket.all.length === 2);
  FakeSocket.last.receive(welcome());
  await until(() => session.getState().status === "connected");
  assert.deepEqual(FakeMedia.all[1]?.keys, [KEY]);
  session.leave();
});

test("joins again with the code when the place is lost", async () => {
  const joined = { room_id: "room", person_id: "new", code: "K7M2-QP9X", session_token: "other" };
  const request = mock.method(globalThis, "fetch", async () => Response.json(joined));
  const session = await start();
  FakeSocket.last.refuse("session_invalid");
  await until(() => FakeSocket.all.length === 2 && FakeSocket.last.sent.length === 1);
  assert.equal(request.mock.callCount(), 1);
  assert.deepEqual(FakeSocket.last.sent, [{ type: "hello", session_token: "other" }]);
  assert.equal(session.getState().personId, "new");
  session.leave();
});

test("ends when the room no longer exists", async () => {
  const body = { code: "room_not_found" };
  mock.method(globalThis, "fetch", async () => Response.json(body, { status: 404 }));
  const session = await start();
  FakeSocket.last.refuse("session_invalid");
  await until(() => session.getState().status === "ended");
  assert.equal(session.getState().error, "room_not_found");
});

test("ends when another tab takes the place", async () => {
  const session = await start();
  FakeSocket.last.refuse("session_replaced");
  await until(() => session.getState().status === "ended");
  assert.equal(session.getState().error, "session_replaced");
  assert.equal(FakeSocket.all.length, 1);
});

test("ignores an invalid envelope, and still takes the next one", async () => {
  const open = mock.method(Receiver.prototype, "open");
  const session = await start();
  const envelope = bytes(vector.envelope);
  envelope.set([1], envelope.length - 1);
  FakeSocket.last.receive(welcome([{ ...ENVELOPE, envelope: toBase64(envelope) }]));
  await assert.rejects(open.mock.calls[0]?.result ?? Promise.resolve());
  await until(() => session.getState().status === "connected");
  assert.equal(session.getState().keys.size, 0);
  assert.deepEqual(FakeMedia.all[0]?.keys, []);

  FakeSocket.last.receive({ type: "envelope", ...ENVELOPE });
  await until(() => session.getState().keys.has(vector.sender));
  assert.deepEqual(FakeMedia.all[0]?.keys, [KEY]);
  session.leave();
});

test("counts the connections, so that lost envelopes can be sent again", async () => {
  const session = await start();
  FakeSocket.last.receive(welcome([]));
  assert.equal(session.getState().connections, 1);
  session.sendEnvelope("ana", "key", "envelope");
  assert.deepEqual(FakeSocket.last.sent.at(-1), {
    type: "envelope",
    to: "ana",
    sender_key: "key",
    envelope: "envelope",
  });
  FakeSocket.last.close();
  await until(() => FakeSocket.all.length === 2);
  FakeSocket.last.receive(welcome([]));
  assert.equal(session.getState().connections, 2);
  session.leave();
});

test("asks for new tokens with the session it has now", async () => {
  const joined = { room_id: "room", person_id: "new", code: "K7M2-QP9X", session_token: "other" };
  const request = mock.method(globalThis, "fetch", async () => Response.json(joined));
  const session = await start();
  FakeSocket.last.refuse("session_invalid");
  await until(() => FakeSocket.all.length === 2 && FakeSocket.last.sent.length === 1);
  request.mock.mockImplementation(async () => Response.json(media));
  assert.deepEqual(await session.renewMedia(), media);
  const [url, options] = request.mock.calls.at(-1)?.arguments ?? [];
  assert.equal(url, "http://api.test/rooms/media");
  assert.equal(options?.body, JSON.stringify({ session_token: "other" }));
  assert.equal(session.roomId, "room");
  session.leave();
});
