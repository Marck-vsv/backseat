import { type RefObject, useEffect, useState } from "react";

/** iPhones only let the video itself take the screen, through their own player. */
type AppleVideo = HTMLVideoElement & { webkitEnterFullscreen?(): void };
type Lockable = ScreenOrientation & { lock?(orientation: "landscape"): Promise<void> };

export const isTouch = () => matchMedia("(pointer: coarse)").matches;

export function useFullScreen(frame: RefObject<HTMLElement | null>): boolean {
  const [full, setFull] = useState(false);
  useEffect(() => {
    const update = () => setFull(!!frame.current && document.fullscreenElement === frame.current);
    document.addEventListener("fullscreenchange", update);
    return () => document.removeEventListener("fullscreenchange", update);
  }, [frame]);
  return full;
}

/** Returns `false` when the browser has no way to do it. */
export async function enterFullScreen(frame: HTMLElement, video: AppleVideo): Promise<boolean> {
  try {
    if (frame.requestFullscreen) await frame.requestFullscreen({ navigationUI: "hide" });
    else if (video.webkitEnterFullscreen) video.webkitEnterFullscreen();
    else return false;
  } catch {
    return false;
  }
  // Optional: it only exists on phones, and not on all of them.
  (screen.orientation as Lockable | undefined)?.lock?.("landscape").catch(() => {});
  return true;
}
