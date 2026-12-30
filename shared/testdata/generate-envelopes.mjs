// Writes envelopes.json, with artificial keys. Uses node:crypto instead of the code under
// test, so that a mistake of ours does not confirm itself.
// Usage: node shared/testdata/generate-envelopes.mjs
import { createCipheriv, createECDH, createHash, hkdfSync } from "node:crypto";
import { writeFileSync } from "node:fs";

const VERSION = 1;
const fake = (label) => createHash("sha256").update(`backseat teste ${label}`).digest();

function keyPair(label) {
  const pair = createECDH("prime256v1");
  pair.setPrivateKey(fake(label));
  return pair;
}

function field(value) {
  const size = Buffer.alloc(4);
  size.writeUInt32BE(value.length);
  return Buffer.concat([size, value]);
}

function uint32(value) {
  const bytes = Buffer.alloc(4);
  bytes.writeUInt32BE(value);
  return bytes;
}

function vector(name, { room, sender, recipient, generation }, device = name) {
  const from = keyPair(`${name} remetente`);
  const to = keyPair(`${device} destinatário`);
  const sharedSecret = from.computeSecret(to.getPublicKey());
  const salt = Buffer.concat([from.getPublicKey(), to.getPublicKey()]);
  const context = Buffer.concat(
    [Buffer.of(VERSION), Buffer.from(room), Buffer.from(sender), Buffer.from(recipient), uint32(generation)].map(field),
  );
  const envelopeKey = Buffer.from(hkdfSync("sha256", sharedSecret, salt, context, 32));
  const nonce = fake(`${name} nonce`).subarray(0, 12);
  const mediaKey = fake(`${name} mídia`);
  const cipher = createCipheriv("aes-256-gcm", envelopeKey, nonce).setAAD(context);
  const ciphertext = Buffer.concat([cipher.update(mediaKey), cipher.final(), cipher.getAuthTag()]);
  const bytes = {
    senderPrivateKey: from.getPrivateKey(),
    senderPublicKey: from.getPublicKey(),
    recipientPrivateKey: to.getPrivateKey(),
    recipientPublicKey: to.getPublicKey(),
    mediaKey,
    nonce,
    sharedSecret,
    salt,
    info: context,
    aad: context,
    envelopeKey,
    envelope: Buffer.concat([Buffer.of(VERSION), uint32(generation), nonce, ciphertext]),
  };
  const hex = Object.fromEntries(Object.entries(bytes).map(([key, value]) => [key, value.toString("hex")]));
  return { name, room, sender, recipient, generation, ...hex };
}

const valid = [
  vector("simples", { room: "sala-1", sender: "ana", recipient: "bia", generation: 1 }),
  vector("acentos e geração máxima", { room: "sala-ç", sender: "joão", recipient: "zoë 🎮", generation: 0xffffffff }),
  vector("campos vazios", { room: "", sender: "", recipient: "", generation: 256 }),
  vector("outra chave de envio", { room: "sala-1", sender: "ana", recipient: "bia", generation: 1 }, "simples"),
];

const [base] = valid;
function altered(position) {
  const bytes = Buffer.from(base.envelope, "hex");
  bytes[position] ^= 1;
  return { envelope: bytes.toString("hex") };
}
const point = Buffer.from(base.senderPublicKey, "hex");
const offCurve = Buffer.from(point);
offCurve[64] ^= 1;
const hybrid = Buffer.from(point);
hybrid[0] = 6 + (point[64] & 1);
const compressed = Buffer.concat([Buffer.of(2 + (point[64] & 1)), point.subarray(1, 33)]);

// Each case changes fields of the first valid vector.
const invalid = [
  ["outra sala", { room: "sala-2" }, "envelope_rejected"],
  ["outro remetente", { sender: "caio" }, "envelope_rejected"],
  ["outro destinatário", { recipient: "caio" }, "envelope_rejected"],
  ["letra que muda de campo", { room: "sala-1a", sender: "na" }, "envelope_rejected"],
  ["chave pública de outro remetente", { senderPublicKey: valid[1].senderPublicKey }, "envelope_rejected"],
  ["geração alterada", altered(4), "envelope_rejected"],
  ["nonce alterado", altered(5), "envelope_rejected"],
  ["chave cifrada alterada", altered(17), "envelope_rejected"],
  ["etiqueta alterada", altered(64), "envelope_rejected"],
  ["versão desconhecida", { envelope: `02${base.envelope.slice(2)}` }, "envelope_unsupported"],
  ["envelope vazio", { envelope: "" }, "envelope_malformed"],
  ["envelope cortado", { envelope: base.envelope.slice(0, -2) }, "envelope_malformed"],
  ["envelope com byte a mais", { envelope: `${base.envelope}00` }, "envelope_malformed"],
  ["ponto fora da curva", { senderPublicKey: offCurve.toString("hex") }, "public_key_invalid"],
  ["ponto comprimido", { senderPublicKey: compressed.toString("hex") }, "public_key_invalid"],
  ["ponto híbrido", { senderPublicKey: hybrid.toString("hex") }, "public_key_invalid"],
  ["ponto no infinito", { senderPublicKey: "00" }, "public_key_invalid"],
].map(([name, changes, error]) => ({ name, changes, error }));

writeFileSync(new URL("envelopes.json", import.meta.url), `${JSON.stringify({ valid, invalid }, null, 2)}\n`);
