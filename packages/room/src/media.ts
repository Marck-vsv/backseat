import type { Media } from "@backseat/api-types";
import {
  BaseKeyProvider,
  createKeyMaterialFromBuffer,
  isE2EESupported,
  type RemoteAudioTrack,
  type RemoteParticipant,
  type RemoteVideoTrack,
  Room,
  RoomEvent,
  Track,
} from "livekit-client";

export interface Stream {
  personId: string;
  watching: boolean;
  /** Whoever transmits stopped sending for a while. */
  paused: boolean;
  /** The window that it shows is minimized or closed, and the last image stays. */
  away: boolean;
  /** Which screen of the person it is, or the program of a window, and its quality. Known before
   * watching. */
  screen?: number | undefined;
  program?: string | undefined;
  frameRate?: number | undefined;
  height?: number | undefined;
  hasSound: boolean;
  video?: RemoteVideoTrack | undefined;
  audio?: RemoteAudioTrack | undefined;
}

export interface MediaEvents {
  onChange(): void;
  /** It does not come back on its own from here. */
  onDisconnect(): void;
}

/** What the session needs from the media server. */
export interface MediaConnection {
  readonly streams: Stream[];
  readonly soundBlocked: boolean;
  connect(media: Media): Promise<void>;
  setKey(personId: string, generation: number, key: Uint8Array<ArrayBuffer>): Promise<void>;
  /** Until the first choice, it watches whoever is transmitting. */
  watch(personId: string, watching: boolean): void;
  allowSound(): Promise<void>;
  close(): void;
}

class PersonKeys extends BaseKeyProvider {
  constructor() {
    super({ sharedKey: false });
  }

  async set(identity: string, generation: number, key: Uint8Array<ArrayBuffer>) {
    const material = await createKeyMaterialFromBuffer(key.slice().buffer);
    // Frames carry the index, so the previous key still opens the ones on their way.
    this.onSetEncryptionKey(material, identity, generation % this.getOptions().keyringSize);
  }
}

/** From the oldest to the newest. There is no unencrypted mode, so an open track is never played. */
const encrypted = (person: RemoteParticipant, source: Track.Source) =>
  [...person.trackPublications.values()].filter(
    (publication) => publication.source === source && publication.isEncrypted,
  );

export const canDecrypt = () => isE2EESupported();

export class LiveKitConnection implements MediaConnection {
  streams: Stream[] = [];
  readonly #room: Room;
  readonly #worker: Worker;
  readonly #keys = new PersonKeys();
  readonly #events: MediaEvents;
  #chosen: Set<string> | undefined;
  #closed = false;

  constructor(worker: Worker, events: MediaEvents) {
    this.#worker = worker;
    this.#events = events;
    this.#room = new Room({ encryption: { keyProvider: this.#keys, worker } });
    const update = () => this.#update();
    this.#room
      .on(RoomEvent.TrackPublished, update)
      .on(RoomEvent.TrackUnpublished, update)
      .on(RoomEvent.TrackSubscribed, update)
      .on(RoomEvent.TrackUnsubscribed, update)
      .on(RoomEvent.TrackMuted, update)
      .on(RoomEvent.TrackUnmuted, update)
      .on(RoomEvent.ParticipantAttributesChanged, update)
      .on(RoomEvent.ParticipantConnected, update)
      .on(RoomEvent.ParticipantDisconnected, update)
      .on(RoomEvent.AudioPlaybackStatusChanged, update)
      .on(RoomEvent.Disconnected, () => {
        if (!this.#closed) this.#events.onDisconnect();
      });
  }

  get soundBlocked(): boolean {
    return !this.#room.canPlaybackAudio;
  }

  async connect(media: Media): Promise<void> {
    await this.#room.setE2EEEnabled(true);
    await this.#room.connect(media.url, media.watch_token, { autoSubscribe: false });
    this.#update();
  }

  setKey(personId: string, generation: number, key: Uint8Array<ArrayBuffer>): Promise<void> {
    return this.#keys.set(personId, generation, key);
  }

  watch(personId: string, watching: boolean): void {
    const current = this.streams.filter((stream) => stream.watching);
    this.#chosen ??= new Set(current.map((stream) => stream.personId));
    if (watching) this.#chosen.add(personId);
    else this.#chosen.delete(personId);
    this.#update();
  }

  allowSound(): Promise<void> {
    return this.#room.startAudio();
  }

  close(): void {
    this.#closed = true;
    void this.#room.disconnect().finally(() => this.#worker.terminate());
  }

  #update(): void {
    // Who transmits is here twice, and would hear itself.
    const me = this.#room.localParticipant.identity.replace(/:watch$/, "");
    const transmitting = [...this.#room.remoteParticipants.values()].filter(
      (person) =>
        person.identity !== me && encrypted(person, Track.Source.ScreenShare).length,
    );
    const watched = this.#chosen ?? new Set([transmitting[0]?.identity]);
    this.streams = transmitting.map((person) => this.#stream(person, watched.has(person.identity)));
    this.#events.onChange();
  }

  #stream(person: RemoteParticipant, watching: boolean): Stream {
    const [video, audio] = [Track.Source.ScreenShare, Track.Source.ScreenShareAudio].map(
      (source) => {
        // While the source changes there are two, and the old one stays until the new one is here.
        const [newest, ...older] = encrypted(person, source).reverse();
        if (newest && newest.isDesired !== watching) newest.setSubscribed(watching);
        for (const old of older) if (old.isDesired && !watching) old.setSubscribed(false);
        return watching ? (newest?.track ?? older.find(({ track }) => track)?.track) : undefined;
      },
    );
    const screen = encrypted(person, Track.Source.ScreenShare).at(-1);
    const paused = !!screen?.isMuted;
    const [, number, frameRate, program] =
      /^screen:(\d+):(\d+)(?::(.+))?$/.exec(screen?.trackName ?? "") ?? [];
    return {
      personId: person.identity,
      watching,
      paused,
      // The other side is `apps/desktop/src-tauri/src/publish.rs`.
      away: !!person.attributes["away"],
      screen: number ? Number(number) : undefined,
      program,
      frameRate: frameRate ? Number(frameRate) : undefined,
      height: screen?.dimensions?.height,
      // Sound that is muted while the picture is not is from before a change, on its way out.
      hasSound: encrypted(person, Track.Source.ScreenShareAudio).some(({ isMuted }) => !isMuted || paused),
      video: video as RemoteVideoTrack | undefined,
      audio: audio as RemoteAudioTrack | undefined,
    };
  }
}
