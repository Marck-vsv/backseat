import { ApiError, type RoomSession, type RoomState } from "@backseat/room";

import { type Engine, type EngineEvent, type Failure, type Source, toFailure } from "./engine.ts";

const FIRST_DELAY = 500;
const MAX_DELAY = 5000;

export interface Live {
  source: Source;
  paused: boolean;
  /** The window that it shows is minimized or closed. */
  away: boolean;
  /** Milliseconds transmitted until the last pause. */
  before: number;
  /** When it was last resumed. */
  since: number;
}

export interface TransmissionEvents {
  onFailure(failure: Failure): void;
  onShortcutTaken(): void;
}

type Place = Pick<RoomState, "personId" | "connections" | "people">;

/** The transmission of one stay in a room: follows who comes and goes, and starts again by
 * itself when a connection is lost. */
export class Transmission {
  readonly #session: RoomSession;
  readonly #engine: Engine;
  readonly #events: TransmissionEvents;
  readonly #listeners = new Set<() => void>();
  readonly #unfollow: () => void;
  /** The engine takes one order at a time. */
  #queue: Promise<unknown> = Promise.resolve();
  #live: Live | undefined;
  /** What the engine knows. Absent when it is not running. */
  #known: Place | undefined;
  /** It can come before `start` is answered. */
  #away = false;
  #delay = FIRST_DELAY;
  #retry: ReturnType<typeof setTimeout> | undefined;

  constructor(session: RoomSession, engine: Engine, events: TransmissionEvents) {
    this.#session = session;
    this.#engine = engine;
    this.#events = events;
    this.#unfollow = session.subscribe(() => this.#follow());
  }

  readonly getState = (): Live | undefined => this.#live;

  readonly subscribe = (listener: () => void): (() => void) => {
    this.#listeners.add(listener);
    return () => this.#listeners.delete(listener);
  };

  /** Starts, or changes the source of what is already going on. Rejects with a `Failure`. */
  async start(source: Source): Promise<void> {
    await this.#run(async () => {
      if (this.#known) await this.#engine.change(source);
      else await this.#open(source, false);
      if (this.#ended()) return this.#halt();
      const live = this.#live;
      const since = live && !live.paused ? live.since : Date.now();
      const away = this.#away;
      this.#set({ source, paused: false, away, before: live?.before ?? 0, since });
      this.#follow();
    });
  }

  pause(paused: boolean): void {
    this.#paused(paused);
    void this.#run(async () => {
      if (this.#known) await this.#engine.pause(paused);
    });
  }

  /** For the shortcut, while there is no engine to take it. */
  togglePause(): void {
    if (this.#live) this.pause(!this.#live.paused);
  }

  async stop(): Promise<void> {
    this.#set(undefined);
    clearTimeout(this.#retry);
    await this.#run(() => this.#halt());
  }

  /** Stops following the session. */
  close(): Promise<void> {
    this.#unfollow();
    return this.stop();
  }

  #run<T>(order: () => Promise<T>): Promise<T> {
    const result = this.#queue.then(order);
    this.#queue = result.catch(() => {});
    return result;
  }

  #ended(): boolean {
    return this.#session.getState().status === "ended";
  }

  #set(live: Live | undefined): void {
    this.#live = live;
    for (const listener of this.#listeners) listener();
  }

  #paused(paused: boolean): void {
    const live = this.#live;
    if (!live || live.paused === paused) return;
    const now = Date.now();
    const before = paused ? live.before + now - live.since : live.before;
    this.#set({ ...live, paused, before, since: now });
  }

  async #halt(): Promise<void> {
    this.#known = undefined;
    await this.#engine.stop();
  }

  async #open(source: Source, paused: boolean): Promise<void> {
    const { personId, connections, people } = this.#session.getState();
    const known = { personId, connections, people };
    const media = await this.#session.renewMedia().catch((error) => {
      throw error instanceof ApiError ? "unreachable" : error;
    });
    // The place was lost meanwhile, and these tokens belong to one of the two.
    if (this.#session.getState().personId !== personId) throw "unreachable" satisfies Failure;
    const { url, publish_token } = media;
    const place = { room_id: this.#session.roomId, person_id: personId, url, publish_token };
    this.#away = false;
    if (this.#live?.away) this.#set({ ...this.#live, away: false });
    const shortcut = await this.#engine.start({ place, people, source, paused }, (event) => {
      this.#receive(event, known);
    });
    this.#known = known;
    this.#delay = FIRST_DELAY;
    if (!shortcut && !this.#live) this.#events.onShortcutTaken();
  }

  #receive(event: EngineEvent, from: Place): void {
    switch (event.type) {
      case "envelope": {
        const { message } = event;
        if (message.type !== "envelope") break;
        this.#session.sendEnvelope(message.to, message.sender_key, message.envelope);
        break;
      }
      case "paused":
        this.#paused(event.paused);
        break;
      case "away":
        this.#away = event.away;
        if (this.#live) this.#set({ ...this.#live, away: event.away });
        break;
      case "sound_failed":
        this.#events.onFailure("sound");
        break;
      case "ended":
        // In line with the orders, because it can come before `start` is answered.
        void this.#run(async () => {
          if (this.#known === from) this.#lost(event.failure);
        });
        break;
    }
  }

  #lost(failure: Failure): void {
    this.#known = undefined;
    if (!this.#live) return;
    if (failure === "unreachable") {
      this.#retry = setTimeout(() => void this.#run(() => this.#reopen()), this.#delay);
      this.#delay = Math.min(this.#delay * 2, MAX_DELAY);
    } else {
      this.#events.onFailure(failure);
      void this.stop();
    }
  }

  async #reopen(): Promise<void> {
    if (!this.#live || this.#known) return;
    const { source, paused } = this.#live;
    try {
      await this.#open(source, paused);
    } catch (error) {
      this.#lost(toFailure(error));
      return;
    }
    // Paused or resumed while it was coming back.
    if (this.#live && this.#live.paused !== paused) await this.#engine.pause(this.#live.paused);
    this.#follow();
  }

  /** Tells the engine who is in the room. */
  #follow(): void {
    if (this.#ended()) {
      if (this.#live) void this.stop();
      return;
    }
    void this.#run(async () => {
      const known = this.#known;
      if (!known || this.#ended()) return;
      const { personId, connections, people } = this.#session.getState();
      const connected = connections !== known.connections;
      if (personId !== known.personId) {
        // The new list of people comes with the connection.
        if (!connected || !this.#live) return;
        this.#known = undefined;
        await this.#reopen();
      } else if (connected || people !== known.people) {
        Object.assign(known, { connections, people });
        await this.#engine.setPeople(people, connected);
      }
    });
  }
}
