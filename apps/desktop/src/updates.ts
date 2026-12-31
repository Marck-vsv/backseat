import { invoke } from "@tauri-apps/api/core";

/** What the Rust side answers. The other side is `src-tauri/src/update.rs`. */
export type Problem = "unreachable" | "transmitting" | "refused";

export interface UpdateState {
  step: "idle" | "searching" | "newest" | "found" | "downloading" | "unreachable" | "refused";
  /** The one to install, once found. */
  version?: string;
}

export interface UpdateEngine {
  find(): Promise<string | null>;
  /** Says if there was still something to download. */
  download(): Promise<boolean>;
  /** Closes the app when it works. */
  install(): Promise<void>;
}

export const updateEngine: UpdateEngine = {
  find: () => invoke("find_update"),
  download: () => invoke("download_update"),
  install: () => invoke("install_update"),
};

interface UpdatesOptions {
  isTransmitting(): boolean;
  /** Leaves the room, because the installer closes the app. */
  beforeInstall(): Promise<void>;
}

export class Updates {
  readonly #engine: UpdateEngine;
  readonly #options: UpdatesOptions;
  readonly #listeners = new Set<() => void>();
  #state: UpdateState = { step: "idle" };

  constructor(engine: UpdateEngine, options: UpdatesOptions) {
    this.#engine = engine;
    this.#options = options;
  }

  readonly getState = (): UpdateState => this.#state;

  readonly subscribe = (listener: () => void): (() => void) => {
    this.#listeners.add(listener);
    return () => this.#listeners.delete(listener);
  };

  async search(): Promise<void> {
    if (this.#isBusy()) return;
    this.#set({ step: "searching" });
    try {
      const version = await this.#engine.find();
      this.#set(version ? { step: "found", version } : { step: "newest" });
    } catch (error) {
      this.#fail(error);
    }
  }

  /** For when nobody asked: only what changes what can be installed matters. */
  async searchQuietly(): Promise<void> {
    if (this.#isBusy()) return;
    const version = await this.#engine.find().catch(() => undefined);
    if (version === undefined || this.#isBusy()) return;
    if (version) this.#set({ step: "found", version });
    // Held after it was found.
    else if (this.#state.step === "found") this.#set({ step: "idle" });
  }

  async install(): Promise<void> {
    const { step, version } = this.#state;
    if (step !== "found" || !version || this.#options.isTransmitting()) return;
    this.#set({ step: "downloading", version });
    try {
      if (!(await this.#engine.download())) return this.#set({ step: "newest" });
      // Started meanwhile. It can be installed later.
      if (this.#options.isTransmitting()) return this.#set({ step: "found", version });
      await this.#options.beforeInstall();
      await this.#engine.install();
    } catch (error) {
      if (error === ("transmitting" satisfies Problem)) this.#set({ step: "found", version });
      else this.#fail(error);
    }
  }

  #isBusy(): boolean {
    return this.#state.step === "searching" || this.#state.step === "downloading";
  }

  #fail(error: unknown): void {
    const unreachable = error === ("unreachable" satisfies Problem);
    this.#set({ step: unreachable ? "unreachable" : "refused" });
  }

  #set(state: UpdateState): void {
    this.#state = state;
    for (const listener of this.#listeners) listener();
  }
}
