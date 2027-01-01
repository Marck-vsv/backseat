import { useEffect, useRef } from "react";

import { type Picture, takeScreenshot } from "./engine.ts";

const WIDTH = 16;
const HEIGHT = 9;

interface ScreenPictureProps {
  picture: Picture;
  /** Pixels across. */
  detail: number;
  /** Milliseconds between pictures. */
  every: number;
  /** Takes only one picture. */
  frozen?: boolean | undefined;
}

/** What a screen or a window shows now, inside 16:9 like everyone will see it. */
export function ScreenPicture({ picture, detail, every, frozen }: ScreenPictureProps) {
  const canvas = useRef<HTMLCanvasElement>(null);
  const wanted = JSON.stringify(picture);
  useEffect(() => {
    let timer: ReturnType<typeof setTimeout> | undefined;
    let stopped = false;
    const source: Picture = JSON.parse(wanted);
    const take = async () => {
      // Nobody sees it behind the game, which needs the graphics card more.
      if (document.hasFocus()) {
        // A minimized window gives none, and keeps the last one.
        const image = await takeScreenshot(source, detail, (detail * HEIGHT) / WIDTH)
          .then(createImageBitmap)
          .catch(() => undefined);
        const target = canvas.current;
        if (stopped) return;
        if (image && target) draw(image, target);
      }
      if (!frozen) timer = setTimeout(take, every);
    };
    void take();
    return () => {
      stopped = true;
      clearTimeout(timer);
    };
  }, [wanted, detail, every, frozen]);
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

function draw(image: ImageBitmap, target: HTMLCanvasElement) {
  const scale = Math.min(target.width / image.width, target.height / image.height);
  const [across, down] = [Math.round(image.width * scale), Math.round(image.height * scale)];
  const context = target.getContext("2d");
  context?.clearRect(0, 0, target.width, target.height);
  context?.drawImage(image, (target.width - across) / 2, (target.height - down) / 2, across, down);
  image.close();
}
