export interface Volume {
  /** From 0 to 100. */
  level: number;
  muted: boolean;
}

const KEY = "backseat.volume";
const DEFAULT: Volume = { level: 100, muted: false };

type Store = Pick<Storage, "getItem" | "setItem">;

/** Kept by name, because the person id changes every time someone enters a room. */
export function loadVolume(name: string, store: Store = localStorage): Volume {
  const saved = readAll(store)[name];
  const valid = saved && saved.level >= 0 && saved.level <= 100;
  return valid ? { level: saved.level, muted: saved.muted === true } : DEFAULT;
}

export function saveVolume(name: string, volume: Volume, store: Store = localStorage): void {
  try {
    store.setItem(KEY, JSON.stringify({ ...readAll(store), [name]: volume }));
  } catch {
    // Storage can be full or blocked. The volume still works, it is just not remembered.
  }
}

function readAll(store: Store): Partial<Record<string, Volume>> {
  try {
    const saved: unknown = JSON.parse(store.getItem(KEY) ?? "{}");
    return typeof saved === "object" && saved ? saved : {};
  } catch {
    return {};
  }
}
