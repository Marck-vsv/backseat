import { useEffect, useRef } from "react";

import { takeScreenshot } from "./engine.ts";

const WIDTH = 16;
const HEIGHT = 9;

interface ScreenPictureProps {
  screen: string;
  width: number;
  height: number;
  /** Pixels across. */
  detail: number;
  /** Milliseconds between pictures. */
  every: number;
  /** Takes only one picture. */
  frozen?: boolean;
}

/** What a monitor shows now, inside 16:9 like everyone will see it. */
export function ScreenPicture({ screen, width, height, detail, every, frozen }: ScreenPictureProps) {
  const canvas = useRef<HTMLCanvasElement>(null);
  useEffect(() => {
    let timer: ReturnType<typeof setTimeout> | undefined;
    let stopped = false;
    const scale = Math.min(detail / width, (detail * HEIGHT) / WIDTH / height);
    const [across, down] = [Math.round(width * scale), Math.round(height * scale)];
    const take = async () => {
      // Nobody sees it behind the game, which needs the graphics card more.
      if (document.hasFocus()) {
        const picture = await takeScreenshot(screen, across, down).catch(() => undefined);
        const target = canvas.current;
        if (stopped) return;
        if (picture && target) {
          const [left, top] = [(target.width - across) / 2, (target.height - down) / 2];
          target.getContext("2d")?.putImageData(picture, left, top);
        }
      }
      if (!frozen) timer = setTimeout(take, every);
    };
    void take();
    return () => {
      stopped = true;
      clearTimeout(timer);
    };
  }, [screen, width, height, detail, every, frozen]);
  return (
    <canvas
      ref={canvas}
      className="screen-picture"
      width={detail}
      height={(detail * HEIGHT) / WIDTH}
      aria-hidden="true"
    />
  );
}
