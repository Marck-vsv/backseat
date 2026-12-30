//! Chaves e envelopes: como a chave de mídia chega a cada pessoa sem o servidor vê-la.
//!
//! O envelope tem 65 bytes: versão (1), geração (4, big-endian), nonce (12) e a chave de
//! mídia em AES-256-GCM (32 e mais 16 da etiqueta). A chave que o cifra sai de ECDH P-256
//! e HKDF-SHA-256, com as chaves públicas do remetente e do destinatário no `salt`. O
//! contexto vai no `info` e no AAD.
//!
//! `packages/e2ee` faz o mesmo na web. `shared/testdata/envelopes.json` confere os dois.

use std::collections::HashMap;
use std::fmt;

use aes_gcm::aead::{Aead, Generate, KeyInit, Payload};
use aes_gcm::{Aes256Gcm, Nonce};
use hkdf::Hkdf;
use p256::SecretKey;
use sha2::Sha256;
use zeroize::{Zeroize, ZeroizeOnDrop, Zeroizing};

const VERSION: u8 = 1;
const PUBLIC_KEY_SIZE: usize = 65;
const NONCE_SIZE: usize = 12;
const HEADER_SIZE: usize = 1 + 4;
pub const ENVELOPE_SIZE: usize = HEADER_SIZE + NONCE_SIZE + 32 + 16;

pub type Envelope = [u8; ENVELOPE_SIZE];

/// O texto é um código, que a interface traduz.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    PublicKeyInvalid,
    EnvelopeMalformed,
    /// Feito por uma versão do protocolo que este app não conhece.
    EnvelopeUnsupported,
    /// Adulterado, ou feito para outra sala, pessoa ou geração.
    EnvelopeRejected,
    /// Autêntico, mas não é mais novo que o último aceito.
    EnvelopeStale,
}

impl Error {
    pub fn code(self) -> &'static str {
        match self {
            Self::PublicKeyInvalid => "public_key_invalid",
            Self::EnvelopeMalformed => "envelope_malformed",
            Self::EnvelopeUnsupported => "envelope_unsupported",
            Self::EnvelopeRejected => "envelope_rejected",
            Self::EnvelopeStale => "envelope_stale",
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(self.code())
    }
}

impl std::error::Error for Error {}

/// Chave pública de um dispositivo, já conferida.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct PublicKey {
    point: p256::PublicKey,
    bytes: [u8; PUBLIC_KEY_SIZE],
}

impl PublicKey {
    /// Aceita só o formato sem compressão, o único que todo navegador lê.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, Error> {
        let bytes: [u8; PUBLIC_KEY_SIZE] = bytes.try_into().map_err(|_| Error::PublicKeyInvalid)?;
        if bytes[0] != 4 {
            return Err(Error::PublicKeyInvalid);
        }
        let point =
            p256::PublicKey::from_sec1_bytes(&bytes).map_err(|_| Error::PublicKeyInvalid)?;
        Ok(Self { point, bytes })
    }

    pub fn as_bytes(&self) -> &[u8; PUBLIC_KEY_SIZE] {
        &self.bytes
    }
}

/// Par de chaves deste dispositivo, criado ao entrar na sala.
struct Device {
    secret: SecretKey,
    public: PublicKey,
}

impl Device {
    fn new(secret: SecretKey) -> Self {
        let point = secret.public_key();
        let bytes = (*point.to_sec1_bytes())
            .try_into()
            .expect("ponto P-256 sem compressão tem 65 bytes");
        Self {
            secret,
            public: PublicKey { point, bytes },
        }
    }
}

/// Chave que cifra tela, webcam e som. Não aparece em `Debug` e é apagada ao sair de uso.
#[derive(Clone, PartialEq, Eq, Zeroize, ZeroizeOnDrop)]
pub struct MediaKey([u8; 32]);

impl MediaKey {
    pub fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }
}

impl fmt::Debug for MediaKey {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("MediaKey(..)")
    }
}

struct Context<'a> {
    room: &'a str,
    sender: &'a str,
    recipient: &'a str,
    generation: u32,
}

impl Context<'_> {
    /// Cada campo leva o tamanho antes, para uma letra não poder mudar de campo.
    fn encode(&self) -> Vec<u8> {
        let mut bytes = Vec::new();
        for field in [
            &[VERSION][..],
            self.room.as_bytes(),
            self.sender.as_bytes(),
            self.recipient.as_bytes(),
            &self.generation.to_be_bytes(),
        ] {
            let size = u32::try_from(field.len()).expect("campo menor que 4 GB");
            bytes.extend(size.to_be_bytes());
            bytes.extend(field);
        }
        bytes
    }
}

fn cipher(
    own: &SecretKey,
    other: &PublicKey,
    [sender, recipient]: [&PublicKey; 2],
    context: &[u8],
) -> Aes256Gcm {
    let shared = own.diffie_hellman(&other.point);
    let salt = [sender.bytes, recipient.bytes].concat();
    let mut key = Zeroizing::new([0; 32]);
    Hkdf::<Sha256>::new(Some(&salt), shared.raw_secret_bytes())
        .expand(context, &mut *key)
        .expect("32 bytes cabem no HKDF");
    Aes256Gcm::new((&*key).into())
}

fn seal(
    device: &Device,
    recipient_key: &PublicKey,
    context: &Context,
    media_key: &MediaKey,
    nonce: [u8; NONCE_SIZE],
) -> Envelope {
    let encoded = context.encode();
    let keys = [&device.public, recipient_key];
    let payload = Payload {
        msg: &media_key.0,
        aad: &encoded,
    };
    let ciphertext = cipher(&device.secret, recipient_key, keys, &encoded)
        .encrypt(&Nonce::from(nonce), payload)
        .expect("32 bytes cabem no AES-GCM");
    [
        &[VERSION][..],
        &context.generation.to_be_bytes(),
        &nonce,
        &ciphertext,
    ]
    .concat()
    .try_into()
    .expect("todas as partes têm tamanho fixo")
}

/// Quem transmite: guarda a chave de mídia atual e a envia a cada pessoa.
pub struct Sender {
    room: String,
    id: String,
    device: Device,
    generation: u32,
    media_key: MediaKey,
}

impl Sender {
    pub fn new(room: impl Into<String>, id: impl Into<String>) -> Self {
        Self {
            room: room.into(),
            id: id.into(),
            device: Device::new(SecretKey::generate()),
            generation: 1,
            media_key: MediaKey(Generate::generate()),
        }
    }

    pub fn public_key(&self) -> &PublicKey {
        &self.device.public
    }

    pub fn generation(&self) -> u32 {
        self.generation
    }

    pub fn media_key(&self) -> &MediaKey {
        &self.media_key
    }

    /// Troca a chave de mídia. Chame quando alguém sair, e depois `seal_for` só para quem
    /// ficou.
    pub fn rotate(&mut self) {
        self.generation = self
            .generation
            .checked_add(1)
            .expect("ninguém sai de uma sala 4 bilhões de vezes");
        self.media_key = MediaKey(Generate::generate());
    }

    pub fn seal_for(&self, recipient: &str, recipient_key: &PublicKey) -> Envelope {
        let context = Context {
            room: &self.room,
            sender: &self.id,
            recipient,
            generation: self.generation,
        };
        let nonce = Generate::generate();
        seal(
            &self.device,
            recipient_key,
            &context,
            &self.media_key,
            nonce,
        )
    }
}

/// Quem assiste: abre os envelopes endereçados a este dispositivo.
pub struct Receiver {
    room: String,
    id: String,
    device: Device,
    /// Última geração aceita. É por chave pública, porque quem sai e volta cria outro par
    /// e recomeça a contagem.
    accepted: HashMap<[u8; PUBLIC_KEY_SIZE], u32>,
}

impl Receiver {
    pub fn new(room: impl Into<String>, id: impl Into<String>) -> Self {
        Self::with_secret(room, id, SecretKey::generate())
    }

    fn with_secret(room: impl Into<String>, id: impl Into<String>, secret: SecretKey) -> Self {
        Self {
            room: room.into(),
            id: id.into(),
            device: Device::new(secret),
            accepted: HashMap::new(),
        }
    }

    pub fn public_key(&self) -> &PublicKey {
        &self.device.public
    }

    /// Devolve a geração e a chave de mídia dela.
    pub fn open(
        &mut self,
        sender: &str,
        sender_key: &PublicKey,
        envelope: &[u8],
    ) -> Result<(u32, MediaKey), Error> {
        let envelope: &Envelope = envelope.try_into().map_err(|_| Error::EnvelopeMalformed)?;
        let (header, rest) = envelope.split_at(HEADER_SIZE);
        let (nonce, ciphertext) = rest.split_at(NONCE_SIZE);
        if header[0] != VERSION {
            return Err(Error::EnvelopeUnsupported);
        }
        let generation = u32::from_be_bytes(header[1..].try_into().expect("4 bytes"));
        let context = Context {
            room: &self.room,
            sender,
            recipient: &self.id,
            generation,
        }
        .encode();
        let nonce: [u8; NONCE_SIZE] = nonce.try_into().expect("12 bytes");
        let payload = Payload {
            msg: ciphertext,
            aad: &context,
        };
        let keys = [sender_key, &self.device.public];
        let opened = cipher(&self.device.secret, sender_key, keys, &context)
            .decrypt(&Nonce::from(nonce), payload)
            .map(Zeroizing::new)
            .map_err(|_| Error::EnvelopeRejected)?;

        // Só depois de autenticar: um envelope falso não pode bloquear os verdadeiros.
        let last = self.accepted.entry(sender_key.bytes).or_default();
        if generation <= *last {
            return Err(Error::EnvelopeStale);
        }
        *last = generation;
        let key = opened[..].try_into().expect("o tamanho do envelope é fixo");
        Ok((generation, MediaKey(key)))
    }
}

#[cfg(test)]
mod tests;
