import type { ClientMessage, Person } from "@backseat/api-types";
import type { MessageKey } from "@backseat/i18n";
import { Channel, invoke } from "@tauri-apps/api/core";

/** What the Rust side answers. The other side is `src-tauri/src/main.rs`. */
export type Failure =
  | "screen_lost"
  | "window_lost"
  | "no_encoder"
  | "unreachable"
  | "encryption"
  | "sound"
  | "internal";

export type Quality = "720p60" | "1080p30" | "1080p60";

export interface ScreenChoice {
  /** Name that Windows gives to the monitor. */
  screen: string;
  /** The one that people see. */
  number: number;
}

/** Windows gives the same handle to another window later, so the process goes along. */
export interface WindowChoice {
  handle: number;
  pid: number;
  /** The program, by the name people know. */
  name: string;
}

export type Picture = ScreenChoice | WindowChoice;

export type Source = Picture & { quality: Quality; sound: Sound };

/** Programs go by the name of their executable. */
export type Sound =
  | { mode: "all"; without: string[] }
  /** Of the program that the window belongs to. */
  | { mode: "window" }
  | { mode: "program"; program: string; name: string }
  | { mode: "none" };

/** One whose sound can go along. */
export interface Program {
  id: string;
  name: string;
  kind: "game" | "browser" | "music" | "editor" | "other";
  playing: boolean;
  /** It stays out because something that was left out runs below it. */
  blocked: boolean;
}

/** One that can be transmitted now. */
export interface Window extends WindowChoice {
  title: string;
  /** Executable, as the sound takes it. */
  program: string;
  /** There is no picture of it until it opens again. */
  minimized: boolean;
  /** Each picture makes Windows draw a border around it for a moment. */
  flashes: boolean;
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
  | { type: "away"; away: boolean }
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

export const engine: Engine = {
  start: (options, onEvent) =>
    invoke("start_transmission", {
      ...options,
      events: new Channel(onEvent),
    }),
  change: (source) => invoke("change_source", { source }),
  setPeople: (people, resend) => invoke("set_people", { people, resend }),
  pause: (paused) => invoke("pause_transmission", { paused }),
  stop: () => invoke("stop_transmission"),
};

/** By the names that Windows gives them. */
export const listScreens = () => invoke<string[]>("screens");

export const listWindows = () => invoke<Window[]>("windows");

/** Opens it again if it is minimized. */
export const restoreWindow = ({ handle, pid }: Window) =>
  invoke<void>("restore_window", { handle, pid });

export const listPrograms = (without: string[]) => invoke<Program[]>("list_programs", { without });

export const listBrowsersWithDiscord = () => invoke<string[]>("browsers_with_discord");

/** It fits inside this size. */
export async function takeScreenshot(picture: Picture, width: number, height: number) {
  const answer = await invoke<ArrayBuffer>("screenshot", { picture, width, height });
  const [across = 0, down = 0] = new Uint32Array(answer, 0, 2);
  return new ImageData(new Uint8ClampedArray(answer, 8), across, down);
}

const FAILURES: readonly string[] = [
  "screen_lost",
  "window_lost",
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
