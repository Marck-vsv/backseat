import { loadVolume, type RemoteAudioTrack, saveVolume, type Volume } from "@backseat/room";
import { useEffect, useRef, useState } from "react";

import { useI18n } from "./i18n.tsx";
import { SoundIcon } from "./icons.tsx";

export interface SoundProps {
  name: string;
  volume: Volume;
  onChange(volume: Volume): void;
}

/** While someone is in front, the others are muted. Turning one on there is not remembered. */
export function useVolumes(front: string | undefined, nameOf: (id: string) => string) {
  const [saved, setSaved] = useState<Record<string, Volume>>({});
  const [behind, setBehind] = useState<Record<string, Volume>>({});
  const [lastFront, setLastFront] = useState(front);
  if (front !== lastFront) {
    setLastFront(front);
    const { [front ?? ""]: _, ...rest } = behind;
    setBehind(front ? rest : {});
  }
  const volumeOf = (id: string): Volume => {
    const usual = saved[id] ?? loadVolume(nameOf(id));
    return !front || id === front ? usual : (behind[id] ?? { ...usual, muted: true });
  };
  const setVolume = (id: string, volume: Volume) => {
    if (front && id !== front) return setBehind({ ...behind, [id]: volume });
    setSaved({ ...saved, [id]: volume });
    saveVolume(nameOf(id), volume);
  };
  return [volumeOf, setVolume] as const;
}

export const isMuted = ({ level, muted }: Volume) => muted || level === 0;

/** Apart from the picture, which comes and goes as the room changes shape. */
export function Sound({ track, volume }: { track: RemoteAudioTrack; volume: Volume }) {
  const element = useRef<HTMLAudioElement>(null);
  useEffect(() => {
    const audio = element.current;
    if (!audio) return;
    track.attach(audio);
    return () => void track.detach(audio);
  }, [track]);
  const level = isMuted(volume) ? 0 : volume.level / 100;
  useEffect(() => track.setVolume(level), [track, level]);
  return <audio ref={element} autoPlay />;
}

export function MuteButton({ name, volume, onChange }: SoundProps) {
  const { t } = useI18n();
  const muted = isMuted(volume);
  const label = t(muted ? "stream_unmute" : "stream_mute", { name });
  return (
    <button
      className="icon-button"
      type="button"
      aria-label={label}
      title={label}
      onClick={() => onChange({ level: volume.level || 50, muted: !muted })}
    >
      <SoundIcon off={muted} />
    </button>
  );
}
