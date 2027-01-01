import { loadVolume, type RemoteVideoTrack, saveVolume, type Stream, type Volume } from "@backseat/room";
import { useEffect, useRef, useState } from "react";

import { enterFullScreen, isTouch, useFullScreen } from "./full-screen.ts";
import { useI18n } from "./i18n.tsx";
import { KeyIcon, SizeIcon, SoundIcon, StopIcon } from "./icons.tsx";

interface TileProps {
  stream: Stream;
  name: string;
  source: string;
  hasKey: boolean;
  reconnecting: boolean;
  enlarged: boolean;
  onResize(): void;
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
  const { stream, name, source, hasKey, reconnecting, enlarged, onResize, onStop } = props;
  const { audio, hasSound, height, frameRate } = stream;
  const video = useWhenReady(stream.video);
  const { t } = useI18n();
  const frame = useRef<HTMLElement>(null);
  const full = useFullScreen(frame);
  const videoElement = useRef<HTMLVideoElement>(null);
  const audioElement = useRef<HTMLAudioElement>(null);
  const [volume, setVolume] = useState(() => loadVolume(name));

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

  useEffect(() => {
    const element = audioElement.current;
    if (!audio || !element) return;
    audio.attach(element);
    return () => void audio.detach(element);
  }, [audio]);

  useEffect(() => {
    audio?.setVolume(volume.muted ? 0 : volume.level / 100);
  }, [audio, volume]);

  const change = (next: Volume) => {
    setVolume(next);
    saveVolume(name, next);
  };
  const resize = async () => {
    if (full) return document.exitFullscreen();
    const [section, element] = [frame.current, videoElement.current];
    // A phone has no room to spare, so there it takes the whole screen.
    const done = !enlarged && isTouch() && section && element && (await enterFullScreen(section, element));
    if (!done) onResize();
  };
  const muted = volume.muted || volume.level === 0;
  const muteLabel = t(muted ? "stream_unmute" : "stream_mute", { name });
  const sizeLabel = t(enlarged || full ? "stream_reduce" : "stream_enlarge", { name });
  const stopLabel = t("stream_stop", { name });
  const details = height && frameRate ? `${source}, ${t("quality", { height, frameRate })}` : source;
  return (
    <section ref={frame} className="tile" aria-label={t("stream_of", { name })}>
      <video ref={videoElement} autoPlay playsInline muted />
      <audio ref={audioElement} autoPlay />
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
            <button
              className="icon-button"
              type="button"
              aria-label={muteLabel}
              title={muteLabel}
              onClick={() => change({ level: volume.level || 50, muted: !muted })}
            >
              <SoundIcon off={muted} />
            </button>
            <input
              type="range"
              min={0}
              max={100}
              value={volume.level}
              aria-label={t("stream_volume", { name })}
              onChange={(event) => change({ level: event.target.valueAsNumber, muted: false })}
            />
            <span className="tile-level">{muted ? t("stream_muted") : `${volume.level}%`}</span>
          </>
        )}
        {!hasSound && <span className="tile-silent">{t("stream_silent")}</span>}
        <button className="icon-button" type="button" aria-label={sizeLabel} title={sizeLabel} onClick={() => void resize()}>
          <SizeIcon enlarged={enlarged || full} />
        </button>
        <button className="icon-button" type="button" aria-label={stopLabel} title={stopLabel} onClick={onStop}>
          <StopIcon />
        </button>
      </div>
    </section>
  );
}
