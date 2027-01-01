import { type RefObject, useEffect, useRef, useState } from "react";

/** iPhones only let the video itself take the screen, through their own player. */
type AppleVideo = HTMLVideoElement & { webkitEnterFullscreen?(): void };
type Lockable = ScreenOrientation & { lock?(orientation: "landscape"): Promise<void> };

export const isTouch = () => matchMedia("(pointer: coarse)").matches;

export function useFullScreen(frame: RefObject<HTMLElement | null>, onLeave: () => void): boolean {
  const [full, setFull] = useState(false);
  const leave = useRef(onLeave);
  leave.current = onLeave;
  useEffect(() => {
    const update = () => {
      const now = !!frame.current && document.fullscreenElement === frame.current;
      setFull(now);
      if (!now) leave.current();
    };
    document.addEventListener("fullscreenchange", update);
    return () => document.removeEventListener("fullscreenchange", update);
  }, [frame]);
  return full;
}

export function leaveFullScreen() {
  if (document.fullscreenElement) document.exitFullscreen().catch(() => {});
}

/** Whether the mouse and the keyboard have been still for a while. */
export function useIdle(active: boolean): boolean {
  const [idle, setIdle] = useState(false);
  useEffect(() => {
    if (!active) return;
    let timer: ReturnType<typeof setTimeout>;
    const wake = (event?: Event) => {
      // Hiding the cursor can count as a move of zero pixels.
      if (event instanceof MouseEvent && event.type === "pointermove" && !event.movementX && !event.movementY) return;
      setIdle(false);
      clearTimeout(timer);
      timer = setTimeout(() => setIdle(true), 2500);
    };
    wake();
    const events = ["pointermove", "pointerdown", "keydown"];
    for (const name of events) addEventListener(name, wake);
    return () => {
      clearTimeout(timer);
      for (const name of events) removeEventListener(name, wake);
    };
  }, [active]);
  return active && idle;
}

/** What took the screen, or nothing when the browser has no way to do it. */
export async function enterFullScreen(
  frame: HTMLElement | null,
  video?: AppleVideo | null,
): Promise<"frame" | "video" | undefined> {
  try {
    if (frame?.requestFullscreen) await frame.requestFullscreen({ navigationUI: "hide" });
    else if (video?.webkitEnterFullscreen) {
      video.webkitEnterFullscreen();
      return "video";
    } else return undefined;
  } catch {
    return undefined;
  }
  // Optional: it only exists on phones, and not on all of them.
  (screen.orientation as Lockable | undefined)?.lock?.("landscape").catch(() => {});
  return "frame";
}
