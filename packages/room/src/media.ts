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
  /** `undefined` watches whoever is transmitting, and `null` watches nobody. */
  watch(personId: string | null | undefined): void;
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

export const canDecrypt = () => isE2EESupported();

export class LiveKitConnection implements MediaConnection {
  streams: Stream[] = [];
  readonly #room: Room;
  readonly #worker: Worker;
  readonly #keys = new PersonKeys();
  readonly #events: MediaEvents;
  #watched: string | null | undefined;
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

  watch(personId: string | null | undefined): void {
    this.#watched = personId;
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
    const transmitting = [...this.#room.remoteParticipants.values()].filter(
      (person) => person.getTrackPublication(Track.Source.ScreenShare)?.isEncrypted,
    );
    const watched = this.#watched === undefined ? transmitting[0]?.identity : this.#watched;
    this.streams = transmitting.map((person) => this.#stream(person, person.identity === watched));
    this.#events.onChange();
  }

  #stream(person: RemoteParticipant, watching: boolean): Stream {
    const [video, audio] = [Track.Source.ScreenShare, Track.Source.ScreenShareAudio].map(
      (source) => {
        const publication = person.getTrackPublication(source);
        // There is no unencrypted mode, so an open track is never played.
        if (!publication?.isEncrypted) return undefined;
        if (publication.isDesired !== watching) publication.setSubscribed(watching);
        return watching ? publication.track : undefined;
      },
    );
    return {
      personId: person.identity,
      watching,
      video: video as RemoteVideoTrack | undefined,
      audio: audio as RemoteAudioTrack | undefined,
    };
  }
}
