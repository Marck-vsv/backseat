import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";

import { Device, Receiver } from "./index.ts";

interface Vector {
  name: string;
  room: string;
  sender: string;
  recipient: string;
  generation: number;
  senderPublicKey: string;
  recipientPrivateKey: string;
  recipientPublicKey: string;
  mediaKey: string;
  envelope: string;
}

interface Vectors {
  valid: [Vector, ...Vector[]];
  invalid: { name: string; changes: Partial<Vector>; error: string }[];
}

const file = new URL("../../../shared/testdata/envelopes.json", import.meta.url);
const { valid, invalid }: Vectors = JSON.parse(readFileSync(file, "utf8"));

const bytes = (hex: string) => new Uint8Array(Buffer.from(hex, "hex"));

async function receiver(vector: Vector): Promise<Receiver> {
  const publicKey = bytes(vector.recipientPublicKey);
  const text = (part: Uint8Array) => Buffer.from(part).toString("base64url");
  const jwk = {
    kty: "EC",
    crv: "P-256",
    d: text(bytes(vector.recipientPrivateKey)),
    x: text(publicKey.slice(1, 33)),
    y: text(publicKey.slice(33)),
  };
  const curve = { name: "ECDH", namedCurve: "P-256" };
  const privateKey = await crypto.subtle.importKey("jwk", jwk, curve, false, ["deriveBits"]);
  return new Receiver(new Device(privateKey, publicKey), vector.room, vector.recipient);
}

const open = (to: Receiver, vector: Vector) =>
  to.open(vector.sender, bytes(vector.senderPublicKey), bytes(vector.envelope));

for (const vector of valid) {
  test(`abre: ${vector.name}`, async () => {
    const { generation, mediaKey } = await open(await receiver(vector), vector);
    assert.equal(generation, vector.generation);
    assert.deepEqual(mediaKey, bytes(vector.mediaKey));
  });
}

for (const { name, changes, error } of invalid) {
  test(`recusa: ${name}`, async () => {
    const vector = { ...valid[0], ...changes };
    await assert.rejects(open(await receiver(vector), vector), { code: error });
  });
}

test("recusa: envelope repetido, mesmo ao mesmo tempo", async () => {
  const [vector] = valid;
  const to = await receiver(vector);
  const results = await Promise.allSettled([open(to, vector), open(to, vector)]);
  assert.deepEqual(results.map((result) => result.status).sort(), ["fulfilled", "rejected"]);
  await assert.rejects(open(to, vector), { code: "envelope_stale" });
});

test("a mesma pessoa pode trocar de chave de envio, e a geração recomeça", async () => {
  const [first] = valid;
  const second = valid.find(({ name }) => name === "outra chave de envio");
  assert.ok(second);
  assert.equal(second.recipientPublicKey, first.recipientPublicKey);
  const to = await receiver(first);
  assert.deepEqual((await open(to, first)).mediaKey, bytes(first.mediaKey));
  assert.deepEqual((await open(to, second)).mediaKey, bytes(second.mediaKey));
  for (const vector of [first, second]) {
    await assert.rejects(open(to, vector), { code: "envelope_stale" });
  }
  const swapped = { ...first, senderPublicKey: second.senderPublicKey };
  await assert.rejects(open(to, swapped), { code: "envelope_rejected" });
});

test("um envelope falso não gasta a geração", async () => {
  const [vector] = valid;
  const to = await receiver(vector);
  const fake = bytes(vector.envelope);
  fake.set([0xff, 0xff, 0xff, 0xff], 1);
  const key = bytes(vector.senderPublicKey);
  await assert.rejects(to.open(vector.sender, key, fake), { code: "envelope_rejected" });
  assert.equal((await open(to, vector)).generation, vector.generation);
});

test("cada dispositivo cria um par próprio", async () => {
  const [first, second] = await Promise.all([Device.generate(), Device.generate()]);
  assert.equal(first.publicKey.length, 65);
  assert.notDeepEqual(first.publicKey, second.publicKey);
});
