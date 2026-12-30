import {
  BaseKeyProvider,
  Room,
  RoomEvent,
  createKeyMaterialFromBuffer,
} from "/livekit-client.mjs";

const video = document.querySelector("video");
const status = document.querySelector("p");
const errors = new Set();

/** Uma chave por participante, como no app. */
class ParticipantKeys extends BaseKeyProvider {
  constructor() {
    super({ sharedKey: false });
  }

  async setKey(identity, bytes) {
    const material = await createKeyMaterialFromBuffer(new Uint8Array(bytes).buffer);
    this.onSetEncryptionKey(material, identity, 0);
  }
}

/** Cor no centro de cada quadrante, para conferir a imagem do padrão de teste. */
function sampleColors() {
  const canvas = new OffscreenCanvas(4, 4);
  const context = canvas.getContext("2d");
  context.drawImage(video, 0, 0, 4, 4);
  return [[0, 0], [3, 0], [0, 3], [3, 3]].map(([x, y]) =>
    Array.from(context.getImageData(x, y, 1, 1).data.slice(0, 3)),
  );
}

async function report(track) {
  const stats = { time: performance.now(), errors: [...errors] };
  const all = track ? await track.getRTCStatsReport() : undefined;
  for (const item of all?.values() ?? []) {
    if (item.type === "inbound-rtp") {
      Object.assign(stats, {
        decoded: item.framesDecoded ?? 0,
        dropped: item.framesDropped ?? 0,
        freezes: item.freezeCount ?? 0,
        freezeSeconds: item.totalFreezesDuration ?? 0,
        bytes: item.bytesReceived ?? 0,
        keyFrames: item.keyFramesDecoded ?? 0,
        received: item.framesReceived ?? 0,
        packetsLost: item.packetsLost ?? 0,
        retransmitted: item.retransmittedPacketsReceived ?? 0,
        keyRequests: item.pliCount ?? 0,
        interval: item.totalInterFrameDelay ?? 0,
        intervalSquared: item.totalSquaredInterFrameDelay ?? 0,
        decodeSeconds: item.totalDecodeTime ?? 0,
        width: item.frameWidth ?? 0,
        height: item.frameHeight ?? 0,
        decoder: item.decoderImplementation ?? "",
      });
    }
  }
  if (stats.decoded) {
    stats.colors = sampleColors();
  }
  status.textContent = stats.decoded
    ? `${stats.width}x${stats.height}, ${stats.decoded} quadros, ${stats.freezes} travadas`
    : `Sem imagem. ${stats.errors.join(" ")}`;
  await fetch(`/stats${location.search}`, { method: "POST", body: JSON.stringify(stats) });
}

const config = await (await fetch(`/config${location.search}`)).json();
const keys = new ParticipantKeys();
const room = new Room({
  encryption: {
    keyProvider: keys,
    worker: new Worker("/e2ee-worker.mjs", { type: "module" }),
  },
});
let current;
room.on(RoomEvent.TrackSubscribed, (track) => {
  current = track;
  track.attach(video);
});
room.on(RoomEvent.EncryptionError, (error) => errors.add(error.message));
await keys.setKey(config.publisher, config.key);
await room.setE2EEEnabled(true);
await room.connect(config.url, config.token);
setInterval(() => report(current).catch((error) => errors.add(String(error))), 1000);
