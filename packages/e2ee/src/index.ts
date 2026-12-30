/**
 * Opens the envelopes that carry the media key. `crates/e2ee` describes the format, and
 * `shared/testdata/envelopes.json` checks both sides.
 */

const VERSION = 1;
const PUBLIC_KEY_SIZE = 65;
const HEADER_SIZE = 1 + 4;
const NONCE_SIZE = 12;
const ENVELOPE_SIZE = HEADER_SIZE + NONCE_SIZE + 32 + 16;
const CURVE = { name: "ECDH", namedCurve: "P-256" };

type Bytes = Uint8Array<ArrayBuffer>;

/** Same codes as in Rust. The interface translates them. */
export type EnvelopeErrorCode =
  | "public_key_invalid"
  | "envelope_malformed"
  | "envelope_unsupported"
  | "envelope_rejected"
  | "envelope_stale";

export class EnvelopeError extends Error {
  readonly code: EnvelopeErrorCode;

  constructor(code: EnvelopeErrorCode) {
    super(code);
    this.name = "EnvelopeError";
    this.code = code;
  }
}

export interface OpenedEnvelope {
  generation: number;
  mediaKey: Bytes;
}

/** The size before each field keeps a letter from moving to the next one. */
function encodeContext(room: string, sender: string, recipient: string, generation: Bytes): Bytes {
  const text = new TextEncoder();
  const fields = [
    Uint8Array.of(VERSION),
    text.encode(room),
    text.encode(sender),
    text.encode(recipient),
    generation,
  ];
  const context = new Uint8Array(fields.reduce((size, field) => size + 4 + field.length, 0));
  const view = new DataView(context.buffer);
  let at = 0;
  for (const field of fields) {
    view.setUint32(at, field.length);
    context.set(field, at + 4);
    at += 4 + field.length;
  }
  return context;
}

async function importPublicKey(bytes: Bytes): Promise<CryptoKey> {
  if (bytes.length !== PUBLIC_KEY_SIZE || bytes[0] !== 4) {
    throw new EnvelopeError("public_key_invalid");
  }
  try {
    return await crypto.subtle.importKey("raw", bytes, CURVE, false, []);
  } catch {
    throw new EnvelopeError("public_key_invalid");
  }
}

/** Key pair of this device, created before joining a room. */
export class Device {
  readonly privateKey: CryptoKey;
  readonly publicKey: Bytes;

  constructor(privateKey: CryptoKey, publicKey: Bytes) {
    this.privateKey = privateKey;
    this.publicKey = publicKey;
  }

  static async generate(): Promise<Device> {
    const extractable = false;
    const pair = await crypto.subtle.generateKey(CURVE, extractable, ["deriveBits"]);
    const publicKey = await crypto.subtle.exportKey("raw", pair.publicKey);
    return new Device(pair.privateKey, new Uint8Array(publicKey));
  }
}

/** The watching side. */
export class Receiver {
  readonly #device: Device;
  readonly #room: string;
  readonly #id: string;
  /**
   * Last generation accepted. Kept by public key, because who leaves and comes back has a
   * new key pair and counts from the start.
   */
  readonly #accepted = new Map<string, number>();

  constructor(device: Device, room: string, id: string) {
    this.#device = device;
    this.#room = room;
    this.#id = id;
  }

  async open(sender: string, senderKey: Bytes, envelope: Bytes): Promise<OpenedEnvelope> {
    const publicKey = await importPublicKey(senderKey);
    if (envelope.length !== ENVELOPE_SIZE) {
      throw new EnvelopeError("envelope_malformed");
    }
    if (envelope[0] !== VERSION) {
      throw new EnvelopeError("envelope_unsupported");
    }
    const generationBytes = envelope.slice(1, HEADER_SIZE);
    const context = encodeContext(this.#room, sender, this.#id, generationBytes);
    const key = await this.#envelopeKey(publicKey, senderKey, context);
    const nonce = envelope.slice(HEADER_SIZE, HEADER_SIZE + NONCE_SIZE);
    let opened: ArrayBuffer;
    try {
      opened = await crypto.subtle.decrypt(
        { name: "AES-GCM", iv: nonce, additionalData: context },
        key,
        envelope.slice(HEADER_SIZE + NONCE_SIZE),
      );
    } catch {
      throw new EnvelopeError("envelope_rejected");
    }

    // Only after authenticating, so that a forged envelope cannot block the real ones. No
    // `await` from here on, or two envelopes at the same time could both pass.
    const generation = new DataView(generationBytes.buffer).getUint32(0);
    const from = senderKey.join();
    if (generation <= (this.#accepted.get(from) ?? 0)) {
      throw new EnvelopeError("envelope_stale");
    }
    this.#accepted.set(from, generation);
    return { generation, mediaKey: new Uint8Array(opened) };
  }

  async #envelopeKey(publicKey: CryptoKey, senderKey: Bytes, info: Bytes): Promise<CryptoKey> {
    const shared = await crypto.subtle.deriveBits(
      { name: "ECDH", public: publicKey },
      this.#device.privateKey,
      256,
    );
    const material = await crypto.subtle.importKey("raw", shared, "HKDF", false, ["deriveKey"]);
    const salt = new Uint8Array(2 * PUBLIC_KEY_SIZE);
    salt.set(senderKey);
    salt.set(this.#device.publicKey, PUBLIC_KEY_SIZE);
    return crypto.subtle.deriveKey(
      { name: "HKDF", hash: "SHA-256", salt, info },
      material,
      { name: "AES-GCM", length: 256 },
      false,
      ["decrypt"],
    );
  }
}
