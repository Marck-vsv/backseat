import assert from "node:assert/strict";
import { test } from "node:test";

import type { Person } from "@backseat/api-types";
import type { RoomSession, RoomState } from "@backseat/room";

import type { Engine, EngineEvent, Failure, Source, Start } from "./engine.ts";
import { Transmission } from "./transmission.ts";

const SOURCE: Source = { screen: "one", number: 1, quality: "1080p60", sound: { mode: "none" } };
const OTHER: Source = { ...SOURCE, screen: "two", number: 2 };
const person = (id: string) => ({ id, name: id, public_key: "", client: "app" }) as Person;

class FakeSession {
  state = {
    status: "connected",
    personId: "me",
    connections: 1,
    people: [person("ana")],
  } as unknown as RoomState;
  roomId = "room";
  sent: string[] = [];
  renewals = 0;
  reachable = true;
  #listeners = new Set<() => void>();

  getState = () => this.state;
  subscribe = (listener: () => void) => {
    this.#listeners.add(listener);
    return () => this.#listeners.delete(listener);
  };
  set(change: Partial<RoomState>) {
    this.state = { ...this.state, ...change };
    for (const listener of this.#listeners) listener();
  }
  async renewMedia() {
    this.renewals += 1;
    if (!this.reachable) throw "unreachable";
    return { url: "ws://media", watch_token: "", publish_token: `token ${this.renewals}` };
  }
  sendEnvelope(to: string) {
    this.sent.push(to);
  }
}

const nameOf = (source: Source) => ("screen" in source ? source.screen : source.name);

class FakeEngine implements Engine {
  orders: string[] = [];
  starts: Start[] = [];
  emit: (event: EngineEvent) => void = () => {};
  refuses: Failure | undefined;

  async start(options: Start, onEvent: (event: EngineEvent) => void) {
    this.orders.push(`start ${nameOf(options.source)}${options.paused ? " paused" : ""}`);
    if (this.refuses) throw this.refuses;
    this.starts.push(options);
    this.emit = onEvent;
    return true;
  }
  async change(source: Source) {
    this.orders.push(`change ${nameOf(source)}`);
    if (this.refuses) throw this.refuses;
  }
  async setPeople(people: Person[], resend: boolean) {
    this.orders.push(`people ${people.map(({ id }) => id)}${resend ? " again" : ""}`);
  }
  async pause(paused: boolean) {
    this.orders.push(paused ? "pause" : "resume");
  }
  async stop() {
    this.orders.push("stop");
  }
}

function setUp() {
  const [session, engine, failures] = [new FakeSession(), new FakeEngine(), [] as Failure[]];
  const transmission = new Transmission(session as unknown as RoomSession, engine, {
    onFailure: (failure) => failures.push(failure),
    onShortcutTaken: () => {},
  });
  return { session, engine, failures, transmission };
}

const settle = (time = 0) => new Promise((resolve) => setTimeout(resolve, time));

test("starts as the person of the session, with who is in the room", async () => {
  const { engine, transmission } = setUp();
  await transmission.start(SOURCE);
  const [start] = engine.starts;
  assert.deepEqual(start?.place, {
    room_id: "room",
    person_id: "me",
    url: "ws://media",
    publish_token: "token 1",
  });
  assert.deepEqual(start?.people, [person("ana")]);
  assert.equal(transmission.getState()?.paused, false);
});

test("follows who comes and goes, and sends again after a new connection", async () => {
  const { session, engine, transmission } = setUp();
  session.set({ people: [] });
  await transmission.start(SOURCE);
  session.set({ people: [person("bia")] });
  await settle();
  session.set({ status: "reconnecting" });
  session.set({ connections: 2, status: "connected" });
  await settle();
  assert.deepEqual(engine.orders, ["start one", "people bia", "people bia again"]);
});

test("whoever enters while it starts is not forgotten", async () => {
  const { session, engine, transmission } = setUp();
  const renew = session.renewMedia.bind(session);
  session.renewMedia = () => {
    session.set({ people: [person("ana"), person("bia")] });
    return renew();
  };
  await transmission.start(SOURCE);
  assert.deepEqual(engine.starts[0]?.people, [person("ana")]);
  await settle();
  assert.equal(engine.orders.at(-1), "people ana,bia");
});

test("knows when the window is away, also before the start is answered", async () => {
  const { engine, transmission } = setUp();
  const start = engine.start.bind(engine);
  engine.start = async (options, onEvent) => {
    onEvent({ type: "away", away: true });
    return start(options, onEvent);
  };
  await transmission.start(SOURCE);
  assert.equal(transmission.getState()?.away, true);
  engine.emit({ type: "away", away: false });
  assert.equal(transmission.getState()?.away, false);
});

test("passes the envelopes on through the session", async () => {
  const { session, engine, transmission } = setUp();
  await transmission.start(SOURCE);
  engine.emit({
    type: "envelope",
    message: { type: "envelope", to: "ana", sender_key: "key", envelope: "sealed" },
  });
  assert.deepEqual(session.sent, ["ana"]);
});

test("starts again as the new person when the place in the room is lost", async () => {
  const { session, engine, transmission } = setUp();
  await transmission.start(SOURCE);
  session.set({ personId: "me again" });
  await settle();
  assert.equal(engine.starts.length, 1, "the list of people is still the old one");
  session.set({ connections: 2, people: [person("ana again")] });
  await settle();
  assert.equal(engine.starts[1]?.place.person_id, "me again");
  assert.deepEqual(engine.starts[1]?.people, [person("ana again")]);
});

test("comes back by itself when the media server is lost", async () => {
  const { session, engine, failures, transmission } = setUp();
  await transmission.start(SOURCE);
  session.reachable = false;
  engine.emit({ type: "ended", failure: "unreachable" });
  await settle(600);
  assert.deepEqual([session.renewals, engine.starts.length], [2, 1]);
  session.reachable = true;
  await settle(1100);
  assert.equal(engine.starts[1]?.place.publish_token, "token 3");
  assert.deepEqual(failures, []);
});

test("what was paused never comes back showing the screen", async () => {
  const { engine, transmission } = setUp();
  await transmission.start(SOURCE);
  engine.emit({ type: "ended", failure: "unreachable" });
  await settle();
  transmission.togglePause();
  await settle(600);
  assert.deepEqual(engine.orders, ["start one", "start one paused"]);
  assert.equal(transmission.getState()?.paused, true);
});

test("ends for good when the screen is gone, and says why", async () => {
  const { engine, failures, transmission } = setUp();
  await transmission.start(SOURCE);
  engine.emit({ type: "ended", failure: "screen_lost" });
  await settle();
  assert.equal(transmission.getState(), undefined);
  assert.deepEqual([engine.orders.at(-1), failures], ["stop", ["screen_lost"]]);
});

test("a refused start leaves nothing behind, and a refused change keeps the old source", async () => {
  const { engine, transmission } = setUp();
  engine.refuses = "no_encoder";
  await assert.rejects(transmission.start(SOURCE), (failure) => failure === "no_encoder");
  assert.equal(transmission.getState(), undefined);
  engine.refuses = undefined;
  await transmission.start(SOURCE);
  engine.refuses = "screen_lost";
  await assert.rejects(transmission.start(OTHER), (failure) => failure === "screen_lost");
  assert.equal(transmission.getState()?.source, SOURCE);
});

test("changing the source resumes, and time stops while paused", async () => {
  const { engine, transmission } = setUp();
  await transmission.start(SOURCE);
  engine.emit({ type: "paused", paused: true });
  const paused = transmission.getState();
  assert.equal(paused?.paused, true);
  await settle(30);
  await transmission.start(OTHER);
  const live = transmission.getState();
  assert.deepEqual([live?.source, live?.paused, live?.before], [OTHER, false, paused?.before]);
  assert.ok(live && paused && live.since >= paused.since + 25);
  assert.equal(engine.orders.at(-1), "change two");
});

test("stops with the session, and a late event of an old one does nothing", async () => {
  const { session, engine, failures, transmission } = setUp();
  await transmission.start(SOURCE);
  const late = engine.emit;
  session.set({ status: "ended" });
  await settle();
  assert.equal(transmission.getState(), undefined);
  assert.equal(engine.orders.at(-1), "stop");
  late({ type: "ended", failure: "screen_lost" });
  await settle();
  assert.deepEqual(failures, []);
});
