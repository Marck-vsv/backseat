import type { Stream } from "@backseat/room";
import { useEffect, useRef } from "react";

import { Game } from "./scene.tsx";

const INTERVAL = 500;

/** The light of what is on screen, spread behind the room. */
export function Glow({ video }: { video: Stream["video"] }) {
  return (
    <div className="glow" aria-hidden="true">
      {video ? (
        <Picture video={video} />
      ) : (
        <svg viewBox="0 0 640 360">
          <Game />
        </svg>
      )}
    </div>
  );
}

function Picture({ video }: { video: NonNullable<Stream["video"]> }) {
  const canvas = useRef<HTMLCanvasElement>(null);
  useEffect(() => {
    const context = canvas.current?.getContext("2d");
    if (!context) return;
    const player = document.createElement("video");
    player.muted = true;
    video.attach(player);
    const draw = () => {
      if (player.videoWidth) context.drawImage(player, 0, 0, context.canvas.width, context.canvas.height);
    };
    player.addEventListener("loadeddata", draw);
    // Blurred this much, a tiny picture twice a second is enough, and the game keeps the GPU.
    const timer = setInterval(draw, INTERVAL);
    return () => {
      clearInterval(timer);
      video.detach(player);
    };
  }, [video]);
  return <canvas ref={canvas} width={64} height={36} />;
}
