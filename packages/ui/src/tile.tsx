import type { RemoteVideoTrack, Stream } from "@backseat/room";
import { type CSSProperties, type ReactNode, useEffect, useRef, useState } from "react";

import { isTouch } from "./full-screen.ts";
import { useI18n } from "./i18n.tsx";
import { FullScreenIcon, KeyIcon, SizeIcon, StopIcon } from "./icons.tsx";
import { isMuted, MuteButton, type SoundProps } from "./volume.tsx";

interface TileProps {
  style: CSSProperties | undefined;
  stream: Stream;
  sound: SoundProps;
  source: string;
  hasKey: boolean;
  reconnecting: boolean;
  enlarged: boolean;
  /** More buttons for the bar, before and after the one that resizes. */
  focus: ReactNode;
  actions: ReactNode;
  onResize(video: HTMLVideoElement | null): void;
  onStop(): void;
}

/** Longer than any picture should take, for a phone that refuses to play out of sight. */
const PATIENCE = 2000;

/** The newest track that already has a picture, so that a change of source is not seen. */
function useWhenReady(newest: RemoteVideoTrack | undefined): RemoteVideoTrack | undefined {
  const [ready, setReady] = useState(newest);
  const waiting = !!ready && !!newest && ready !== newest;
  useEffect(() => {
    if (!newest) return;
    const accept = () => setReady(newest);
    if (!waiting) return accept();
    const trial = document.createElement("video");
    trial.addEventListener("loadeddata", accept);
    newest.attach(trial);
    const timer = setTimeout(accept, PATIENCE);
    return () => {
      clearTimeout(timer);
      trial.removeEventListener("loadeddata", accept);
      newest.detach(trial);
    };
  }, [newest, waiting]);
  return ready;
}

export function Tile(props: TileProps) {
  const { style, stream, sound, source, hasKey, reconnecting, enlarged, onResize, onStop } = props;
  const { name, volume } = sound;
  const { hasSound, height, frameRate } = stream;
  const video = useWhenReady(stream.video);
  const { t } = useI18n();
  const videoElement = useRef<HTMLVideoElement>(null);

  useEffect(() => {
    const element = videoElement.current;
    // Takes the place of the track from before in the same stream, without a blank moment.
    if (video && element) video.attach(element);
  }, [video]);
  const attached = useRef(video);
  attached.current = video;
  useEffect(() => {
    const element = videoElement.current;
    return () => {
      if (element) attached.current?.detach(element);
    };
  }, []);

  const sizeLabel = t(enlarged ? "stream_reduce" : "stream_enlarge", { name });
  const stopLabel = t("stream_stop", { name });
  const details = height && frameRate ? `${source}, ${t("quality", { height, frameRate })}` : source;
  return (
    <section className="tile" style={style} aria-label={t("stream_of", { name })}>
      <video ref={videoElement} autoPlay playsInline muted />
      {!hasKey && (
        <div className="tile-no-key" role="status">
          <KeyIcon />
          <strong>{t("stream_no_key", { name })}</strong>
          <span>{t("stream_no_key_text")}</span>
        </div>
      )}
      {(reconnecting || stream.paused || stream.away) && (
        <div className="reconnecting" role="status">
          {reconnecting
            ? t("room_reconnecting")
            : t(stream.paused ? "stream_paused" : "stream_away", { name })}
        </div>
      )}
      <div className="tile-bar">
        <div className="tile-text">
          <div className="tile-name">{name}</div>
          <div className="tile-details">{details}</div>
        </div>
        {hasSound && hasKey && (
          <>
            <MuteButton {...sound} />
            <input
              className="tile-range"
              type="range"
              min={0}
              max={100}
              value={volume.level}
              aria-label={t("stream_volume", { name })}
              onChange={(event) => sound.onChange({ level: event.target.valueAsNumber, muted: false })}
            />
            <span className="tile-level">{isMuted(volume) ? t("stream_muted") : `${volume.level}%`}</span>
          </>
        )}
        {!hasSound && <span className="tile-silent">{t("stream_silent")}</span>}
        {props.focus}
        <button
          className="icon-button tile-size"
          type="button"
          aria-label={sizeLabel}
          title={sizeLabel}
          onClick={() => onResize(videoElement.current)}
        >
          {isTouch() ? <FullScreenIcon full={enlarged} /> : <SizeIcon enlarged={enlarged} />}
        </button>
        {props.actions}
        <button className="icon-button" type="button" aria-label={stopLabel} title={stopLabel} onClick={onStop}>
          <StopIcon />
        </button>
      </div>
    </section>
  );
}
