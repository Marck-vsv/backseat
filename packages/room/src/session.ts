import type {
  ClientMessage,
  JoinRoom,
  Joined,
  Media,
  Person,
  ReceivedEnvelope,
  ServerMessage,
} from "@backseat/api-types";
import { type Device, type OpenedEnvelope, Receiver } from "@backseat/e2ee";

import { ApiError, fromBase64, joinRoom, leaveRoom, renewMedia, type RoomError } from "./api.ts";
import type { MediaConnection, MediaEvents, Stream } from "./media.ts";

const FIRST_DELAY = 500;
const MAX_DELAY = 5000;

export interface RoomState {
  status: "connecting" | "connected" | "reconnecting" | "ended";
  /** Why it ended. Absent when the person chose to leave. */
  error?: RoomError;
  personId: string;
  /** Goes up on every connection to the API. Envelopes sent while it was down were lost. */
  connections: number;
  people: Person[];
  streams: Stream[];
  /** People whose media this device can open. */
  keys: ReadonlySet<string>;
  soundBlocked: boolean;
}

export interface SessionOptions {
  apiUrl: string;
  person: Omit<JoinRoom, "code">;
  device: Device;
  joined: Joined;
  createMedia(events: MediaEvents): MediaConnection;
}

/** A place in a room: keeps the connections up, opens the keys and says what changed. */
export class RoomSession {
  readonly #options: SessionOptions;
  readonly #listeners = new Set<() => void>();
  #joined: Joined;
  #receiver: Receiver;
  /** Latest key of each person, for when only the media connection starts over. */
  #opened = new Map<string, OpenedEnvelope>();
  #state: RoomState;
  #socket: WebSocket | undefined;
  #media: MediaConnection | undefined;
  #delay = FIRST_DELAY;
  #wake: (() => void) | undefined;

  constructor(options: SessionOptions) {
    this.#options = options;
    this.#joined = options.joined;
    this.#receiver = this.#newReceiver();
    this.#state = {
      status: "connecting",
      personId: this.#joined.person_id,
      connections: 0,
      people: [],
      streams: [],
      keys: new Set(),
      soundBlocked: false,
    };
    void this.#run();
  }

  readonly getState = (): RoomState => this.#state;

  readonly subscribe = (listener: () => void): (() => void) => {
    this.#listeners.add(listener);
    return () => this.#listeners.delete(listener);
  };

  get roomId(): string {
    return this.#joined.room_id;
  }

  /** Tokens to transmit with. They only last long enough to connect. */
  renewMedia(): Promise<Media> {
    return renewMedia(this.#options.apiUrl, this.#joined.session_token);
  }

  sendEnvelope(to: string, sender_key: string, envelope: string): void {
    this.#send({ type: "envelope", to, sender_key, envelope });
  }

  watch(personId: string, watching: boolean): void {
    this.#media?.watch(personId, watching);
  }

  allowSound(): void {
    void this.#media?.allowSound();
  }

  /** Resolves when the API knows, for whoever is about to close the program. */
  leave(): Promise<void> {
    if (this.#ended()) return Promise.resolve();
    const told = leaveRoom(this.#options.apiUrl, this.#joined.session_token);
    this.#end();
    return told;
  }

  #newReceiver(): Receiver {
    return new Receiver(this.#options.device, this.#joined.room_id, this.#joined.person_id);
  }

  #ended(): boolean {
    return this.#state.status === "ended";
  }

  #isHere(personId: string): boolean {
    return this.#state.people.some(({ id }) => id === personId);
  }

  #set(change: Partial<RoomState>): void {
    if (this.#ended()) return;
    this.#state = { ...this.#state, ...change };
    for (const listener of this.#listeners) listener();
  }

  #end(error?: RoomError): void {
    this.#set({ status: "ended", people: [], streams: [], ...(error && { error }) });
    this.#socket?.close();
    this.#closeMedia();
    this.#wake?.();
  }

  #closeMedia(): void {
    this.#media?.close();
    this.#media = undefined;
  }

  async #run(): Promise<void> {
    while (!this.#ended()) {
      const error = await this.#connect();
      if (this.#ended()) return;
      this.#set({ status: "reconnecting" });
      if (error === "session_invalid") {
        await this.#rejoin();
      } else if (error) {
        this.#end(error);
      }
      if (this.#ended()) return;
      await new Promise<void>((resolve) => {
        this.#wake = resolve;
        setTimeout(resolve, this.#delay);
      });
      this.#delay = Math.min(this.#delay * 2, MAX_DELAY);
    }
  }

  /** Away for too long, or the API restarted: the place is lost, but the code still works. */
  async #rejoin(): Promise<void> {
    const { apiUrl, person } = this.#options;
    try {
      this.#joined = await joinRoom(apiUrl, { code: this.#joined.code, ...person });
    } catch (error) {
      const code = error instanceof ApiError ? error.code : "internal";
      if (code !== "unreachable" && code !== "internal") this.#end(code);
      return;
    }
    if (this.#ended()) return;
    this.#closeMedia();
    this.#receiver = this.#newReceiver();
    this.#opened.clear();
    this.#set({ personId: this.#joined.person_id, streams: [], keys: new Set() });
  }

  /** Resolves when the connection closes, with the reason given by the server. */
  #connect(): Promise<RoomError | undefined> {
    return new Promise((resolve) => {
      const url = new URL(`${this.#options.apiUrl}/session`, globalThis.location?.href);
      url.protocol = url.protocol.replace("http", "ws");
      const socket = new WebSocket(url);
      this.#socket = socket;
      let reason: RoomError | undefined;
      socket.onopen = () =>
        this.#send({ type: "hello", session_token: this.#joined.session_token });
      socket.onmessage = ({ data }) => {
        const message: ServerMessage = JSON.parse(data);
        if (message.type === "error") {
          reason = message.code;
        } else if (socket === this.#socket && !this.#ended()) {
          this.#receive(message);
        }
      };
      socket.onclose = () => resolve(reason);
    });
  }

  #send(message: ClientMessage): void {
    // Every new connection sends everything again, so nothing is kept for later.
    if (this.#socket?.readyState === WebSocket.OPEN) this.#socket.send(JSON.stringify(message));
  }

  #receive(message: Exclude<ServerMessage, { type: "error" }>): void {
    const { people } = this.#state;
    switch (message.type) {
      case "welcome": {
        this.#set({ people: message.people, connections: this.#state.connections + 1 });
        // Whoever left while the connection was down is only missing from the list.
        for (const id of this.#opened.keys()) if (!this.#isHere(id)) this.#opened.delete(id);
        this.#keysChanged();
        this.#media ??= this.#newMedia();
        for (const envelope of message.envelopes) void this.#open(envelope);
        void this.#connectMedia(this.#media, message.media);
        break;
      }
      case "person_joined":
        this.#set({ people: [...people, message.person] });
        break;
      case "person_left":
        this.#opened.delete(message.person_id);
        this.#keysChanged();
        this.#set({ people: people.filter(({ id }) => id !== message.person_id) });
        break;
      case "envelope":
        void this.#open(message);
        break;
    }
  }

  readonly #connectedMedia = new WeakSet<MediaConnection>();

  async #connectMedia(media: MediaConnection, access: Parameters<MediaConnection["connect"]>[0]) {
    // The media server can stay up while only the API connection drops.
    if (!this.#connectedMedia.has(media)) {
      this.#connectedMedia.add(media);
      try {
        await media.connect(access);
      } catch {
        if (media === this.#media) this.#reconnectMedia();
        return;
      }
    }
    if (media !== this.#media) return;
    this.#delay = FIRST_DELAY;
    this.#set({ status: "connected" });
  }

  /** Media tokens are short-lived, and a new API connection is what brings new ones. */
  #reconnectMedia(): void {
    this.#closeMedia();
    this.#set({ streams: [] });
    this.#socket?.close();
  }

  #newMedia(): MediaConnection {
    const media = this.#options.createMedia({
      onChange: () => this.#mediaChanged(),
      onDisconnect: () => this.#reconnectMedia(),
    });
    for (const [from, { generation, mediaKey }] of this.#opened) {
      void media.setKey(from, generation, mediaKey);
    }
    return media;
  }

  #keysChanged(): void {
    this.#set({ keys: new Set(this.#opened.keys()) });
  }

  #mediaChanged(): void {
    if (!this.#media) return;
    const { streams, soundBlocked } = this.#media;
    this.#set({ streams, soundBlocked });
  }

  async #open({ from, sender_key, envelope }: ReceivedEnvelope): Promise<void> {
    const receiver = this.#receiver;
    let opened: OpenedEnvelope;
    try {
      opened = await receiver.open(from, fromBase64(sender_key), fromBase64(envelope));
    } catch {
      // Repeated after a reconnection, or invalid. Leaving because of an invalid one would let
      // anyone in the room throw the others out.
      return;
    }
    // The person can leave while the envelope is being opened.
    if (receiver !== this.#receiver || !this.#isHere(from)) return;
    this.#opened.set(from, opened);
    await this.#media?.setKey(from, opened.generation, opened.mediaKey);
    this.#keysChanged();
  }
}
