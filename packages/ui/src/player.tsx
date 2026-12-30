import { loadVolume, saveVolume, type Stream, type Volume } from "@backseat/room";
import { useEffect, useRef, useState } from "react";

import { useI18n } from "./i18n.tsx";
import { ExpandIcon, SoundIcon, StopIcon } from "./icons.tsx";

interface PlayerProps {
  stream: Stream;
  name: string;
  hasKey: boolean;
  onStop(): void;
}

export function Player({ stream: { video, audio }, name, hasKey, onStop }: PlayerProps) {
  const { t } = useI18n();
  const frame = useRef<HTMLElement>(null);
  const videoElement = useRef<HTMLVideoElement>(null);
  const audioElement = useRef<HTMLAudioElement>(null);
  const [volume, setVolume] = useState(() => loadVolume(name));

  useEffect(() => {
    const element = videoElement.current;
    if (!video || !element) return;
    video.attach(element);
    return () => void video.detach(element);
  }, [video]);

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
  const silent = volume.muted || volume.level === 0;
  const muteLabel = t(silent ? "stream_unmute" : "stream_mute");
  return (
    <figure className="player" ref={frame}>
      <video ref={videoElement} autoPlay playsInline muted aria-label={t("stream_of", { name })} />
      <audio ref={audioElement} autoPlay />
      {!hasKey && <p className="notice">{t("room_no_key", { name })}</p>}
      <figcaption>
        <strong>{t("stream_of", { name })}</strong>
        <div className="volume">
          <button
            className="icon"
            type="button"
            aria-label={muteLabel}
            title={muteLabel}
            onClick={() => change({ level: volume.level || 100, muted: !silent })}
          >
            <SoundIcon off={silent} />
          </button>
          <input
            type="range"
            min={0}
            max={100}
            value={volume.muted ? 0 : volume.level}
            aria-label={t("stream_volume", { name })}
            onChange={(event) => change({ level: event.target.valueAsNumber, muted: false })}
          />
        </div>
        <button
          className="icon"
          type="button"
          aria-label={t("stream_stop")}
          title={t("stream_stop")}
          onClick={onStop}
        >
          <StopIcon />
        </button>
        <button
          className="icon"
          type="button"
          aria-label={t("stream_fullscreen")}
          title={t("stream_fullscreen")}
          onClick={() => {
            if (document.fullscreenElement) void document.exitFullscreen();
            else void frame.current?.requestFullscreen();
          }}
        >
          <ExpandIcon />
        </button>
      </figcaption>
    </figure>
  );
}
