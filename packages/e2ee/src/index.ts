/**
 * Abre os envelopes com a chave de mídia. O formato está em `crates/e2ee`, e
 * `shared/testdata/envelopes.json` confere os dois lados.
 */

const VERSION = 1;
const PUBLIC_KEY_SIZE = 65;
const HEADER_SIZE = 1 + 4;
const NONCE_SIZE = 12;
const ENVELOPE_SIZE = HEADER_SIZE + NONCE_SIZE + 32 + 16;
const CURVE = { name: "ECDH", namedCurve: "P-256" };

type Bytes = Uint8Array<ArrayBuffer>;

/** Os mesmos códigos do Rust, que a interface traduz. */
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

/** Cada campo leva o tamanho antes, para uma letra não poder mudar de campo. */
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
  // Só o formato sem compressão, o único que todo navegador lê.
  if (bytes.length !== PUBLIC_KEY_SIZE || bytes[0] !== 4) {
    throw new EnvelopeError("public_key_invalid");
  }
  try {
    return await crypto.subtle.importKey("raw", bytes, CURVE, false, []);
  } catch {
    throw new EnvelopeError("public_key_invalid");
  }
}

/** Quem assiste: abre os envelopes endereçados a este dispositivo. */
export class Receiver {
  readonly publicKey: Bytes;
  readonly #room: string;
  readonly #id: string;
  readonly #privateKey: CryptoKey;
  /**
   * Última geração aceita. É por chave pública, porque quem sai e volta cria outro par e
   * recomeça a contagem.
   */
  readonly #accepted = new Map<string, number>();

  /** Use `create`. Os testes passam um par conhecido. */
  constructor(room: string, id: string, privateKey: CryptoKey, publicKey: Bytes) {
    this.#room = room;
    this.#id = id;
    this.#privateKey = privateKey;
    this.publicKey = publicKey;
  }

  /** Cria o par deste dispositivo. O navegador não deixa exportar a chave privada. */
  static async create(room: string, id: string): Promise<Receiver> {
    const pair = await crypto.subtle.generateKey(CURVE, false, ["deriveBits"]);
    const publicKey = await crypto.subtle.exportKey("raw", pair.publicKey);
    return new Receiver(room, id, pair.privateKey, new Uint8Array(publicKey));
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

    // Só depois de autenticar: um envelope falso não pode bloquear os verdadeiros. Daqui
    // em diante não há `await`, para dois envelopes ao mesmo tempo não passarem juntos.
    const generation = new DataView(generationBytes.buffer).getUint32(0);
    const device = senderKey.join();
    if (generation <= (this.#accepted.get(device) ?? 0)) {
      throw new EnvelopeError("envelope_stale");
    }
    this.#accepted.set(device, generation);
    return { generation, mediaKey: new Uint8Array(opened) };
  }

  async #envelopeKey(publicKey: CryptoKey, senderKey: Bytes, info: Bytes): Promise<CryptoKey> {
    const shared = await crypto.subtle.deriveBits(
      { name: "ECDH", public: publicKey },
      this.#privateKey,
      256,
    );
    const material = await crypto.subtle.importKey("raw", shared, "HKDF", false, ["deriveKey"]);
    const salt = new Uint8Array(2 * PUBLIC_KEY_SIZE);
    salt.set(senderKey);
    salt.set(this.publicKey, PUBLIC_KEY_SIZE);
    return crypto.subtle.deriveKey(
      { name: "HKDF", hash: "SHA-256", salt, info },
      material,
      { name: "AES-GCM", length: 256 },
      false,
      ["decrypt"],
    );
  }
}
