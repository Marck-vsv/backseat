import { useEffect, useRef } from "react";

import { Game } from "./scene.tsx";

const INTERVAL = 500;

/** The light of what is on screen, spread behind the room. */
export function Glow({ watching }: { watching: boolean }) {
  return (
    <div className="glow" aria-hidden="true">
      {watching ? (
        <Picture />
      ) : (
        <svg viewBox="0 0 640 360">
          <Game />
        </svg>
      )}
    </div>
  );
}

/** Copies the first picture of the room, because playing it again would cost twice. */
function Picture() {
  const canvas = useRef<HTMLCanvasElement>(null);
  useEffect(() => {
    const context = canvas.current?.getContext("2d");
    const room = canvas.current?.closest(".room");
    // Blurred this much, a tiny picture twice a second is enough, and the game keeps the GPU.
    const timer = setInterval(() => {
      const picture = room?.querySelector<HTMLVideoElement | HTMLCanvasElement>("video, .queued canvas");
      const ready = picture instanceof HTMLVideoElement ? picture.videoWidth > 0 : !!picture;
      if (context && picture && ready) {
        context.drawImage(picture, 0, 0, context.canvas.width, context.canvas.height);
      }
    }, INTERVAL);
    return () => clearInterval(timer);
  }, []);
  return <canvas ref={canvas} width={64} height={36} />;
}
