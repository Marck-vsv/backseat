import type { ClientMessage, Person } from "@backseat/api-types";
import type { MessageKey } from "@backseat/i18n";
import { Channel, invoke } from "@tauri-apps/api/core";

/** What the Rust side answers. The other side is `src-tauri/src/main.rs`. */
export type Failure =
  | "screen_lost"
  | "no_encoder"
  | "unreachable"
  | "encryption"
  | "sound"
  | "internal";

export type Quality = "720p60" | "1080p30" | "1080p60";

export interface Source {
  /** Name that Windows gives to the monitor. */
  screen: string;
  /** The one that people see. */
  number: number;
  quality: Quality;
  sound: boolean;
}

export interface Screen {
  id: string;
  width: number;
  height: number;
}

export interface Start {
  place: { room_id: string; person_id: string; url: string; publish_token: string };
  people: Person[];
  source: Source;
  paused: boolean;
}

export type EngineEvent =
  | { type: "envelope"; message: ClientMessage }
  | { type: "paused"; paused: boolean }
  | { type: "sound_failed" }
  | { type: "ended"; failure: Failure };

/** What captures, encodes, encrypts and sends. */
export interface Engine {
  /** Says if the pause shortcut is available. */
  start(options: Start, onEvent: (event: EngineEvent) => void): Promise<boolean>;
  change(source: Source): Promise<void>;
  /** `resend` is for when envelopes may have been lost. */
  setPeople(people: Person[], resend: boolean): Promise<void>;
  pause(paused: boolean): Promise<void>;
  stop(): Promise<void>;
}

/** `notice` writes the query of `notice.html`, in the language of the moment. */
export const createEngine = (notice: (source: Source, paused: boolean) => string): Engine => ({
  start: (options, onEvent) =>
    invoke("start_transmission", {
      ...options,
      notice: { query: notice(options.source, options.paused) },
      events: new Channel(onEvent),
    }),
  change: (source) => invoke("change_source", { source, notice: { query: notice(source, false) } }),
  setPeople: (people, resend) => invoke("set_people", { people, resend }),
  pause: (paused) => invoke("pause_transmission", { paused }),
  stop: () => invoke("stop_transmission"),
});

export const listScreens = () => invoke<Screen[]>("screens");

export const listHeardPrograms = () => invoke<string[]>("heard_programs");

export async function takeScreenshot(screen: string, width: number, height: number) {
  const pixels = await invoke<ArrayBuffer>("screenshot", { screen, width, height });
  return new ImageData(new Uint8ClampedArray(pixels), width, height);
}

const FAILURES: readonly string[] = [
  "screen_lost",
  "no_encoder",
  "unreachable",
  "encryption",
  "sound",
  "internal",
] satisfies Failure[];

/** What a rejected call was about. Anything unknown is a defect of ours. */
export const toFailure = (error: unknown): Failure =>
  FAILURES.includes(error as string) ? (error as Failure) : "internal";

export const failureText = (failure: Failure): MessageKey => `failure_${failure}`;
