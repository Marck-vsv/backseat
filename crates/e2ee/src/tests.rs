use serde::Deserialize;

use super::*;

#[derive(Deserialize)]
struct Vectors {
    valid: Vec<Vector>,
    invalid: Vec<Invalid>,
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Vector {
    name: String,
    room: String,
    sender: String,
    recipient: String,
    generation: u32,
    sender_private_key: String,
    sender_public_key: String,
    recipient_private_key: String,
    recipient_public_key: String,
    media_key: String,
    nonce: String,
    shared_secret: String,
    salt: String,
    info: String,
    aad: String,
    envelope: String,
}

#[derive(Deserialize)]
struct Invalid {
    name: String,
    changes: Changes,
    error: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Changes {
    room: Option<String>,
    sender: Option<String>,
    recipient: Option<String>,
    sender_public_key: Option<String>,
    envelope: Option<String>,
}

fn vectors() -> Vectors {
    let text = include_str!("../../../shared/testdata/envelopes.json");
    serde_json::from_str(text).unwrap()
}

fn bytes(hex: &str) -> Vec<u8> {
    (0..hex.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(&hex[at..at + 2], 16).unwrap())
        .collect()
}

fn secret(hex: &str) -> SecretKey {
    SecretKey::from_slice(&bytes(hex)).unwrap()
}

fn open(vector: &Vector) -> Result<(u32, MediaKey), Error> {
    let recipient_secret = secret(&vector.recipient_private_key);
    let mut receiver = Receiver::with_secret(&vector.room, &vector.recipient, recipient_secret);
    let sender_key = PublicKey::from_bytes(&bytes(&vector.sender_public_key))?;
    receiver.open(&vector.sender, &sender_key, &bytes(&vector.envelope))
}

#[test]
fn seals_exactly_like_the_vectors() {
    for vector in vectors().valid {
        let device = Device::new(secret(&vector.sender_private_key));
        let recipient = PublicKey::from_bytes(&bytes(&vector.recipient_public_key)).unwrap();
        let context = Context {
            room: &vector.room,
            sender: &vector.sender,
            recipient: &vector.recipient,
            generation: vector.generation,
        };
        let shared = device.secret.diffie_hellman(&recipient.point);
        let name = &vector.name;
        assert_eq!(
            device.public.bytes[..],
            bytes(&vector.sender_public_key),
            "{name}"
        );
        assert_eq!(
            shared.raw_secret_bytes()[..],
            bytes(&vector.shared_secret),
            "{name}"
        );
        assert_eq!(
            [device.public.bytes, recipient.bytes].concat(),
            bytes(&vector.salt),
            "{name}"
        );
        assert_eq!(context.encode(), bytes(&vector.info), "{name}");
        assert_eq!(context.encode(), bytes(&vector.aad), "{name}");

        let media_key = MediaKey(bytes(&vector.media_key).try_into().unwrap());
        let nonce = bytes(&vector.nonce).try_into().unwrap();
        let envelope = seal(&device, &recipient, &context, &media_key, nonce);
        assert_eq!(envelope[..], bytes(&vector.envelope), "{name}");
    }
}

#[test]
fn opens_the_vectors() {
    for vector in vectors().valid {
        let (generation, key) = open(&vector).unwrap();
        assert_eq!(generation, vector.generation, "{}", vector.name);
        assert_eq!(key.0[..], bytes(&vector.media_key), "{}", vector.name);
    }
}

#[test]
fn refuses_what_must_fail() {
    let Vectors { valid, invalid } = vectors();
    assert!(!invalid.is_empty());
    for case in invalid {
        let mut vector = valid[0].clone();
        let changes = case.changes;
        for (field, change) in [
            (&mut vector.room, changes.room),
            (&mut vector.sender, changes.sender),
            (&mut vector.recipient, changes.recipient),
            (&mut vector.sender_public_key, changes.sender_public_key),
            (&mut vector.envelope, changes.envelope),
        ] {
            if let Some(change) = change {
                *field = change;
            }
        }
        let error = open(&vector).expect_err(&case.name);
        assert_eq!(error.code(), case.error, "{}", case.name);
    }
}

#[test]
fn any_changed_byte_is_refused() {
    let sender = Sender::new("sala", "ana");
    let mut receiver = Receiver::new("sala", "bia");
    let envelope = sender.seal_for("bia", receiver.public_key());
    for at in 0..ENVELOPE_SIZE {
        let mut changed = envelope;
        changed[at] ^= 0x80;
        assert!(
            receiver.open("ana", sender.public_key(), &changed).is_err(),
            "byte {at}"
        );
    }
    // Nenhuma das tentativas falsas pode ter gastado a geração verdadeira.
    assert!(receiver.open("ana", sender.public_key(), &envelope).is_ok());
}

#[test]
fn who_left_cannot_open_the_next_generation() {
    let mut sender = Sender::new("sala", "ana");
    let mut stays = Receiver::new("sala", "bia");
    let mut leaves = Receiver::new("sala", "caio");
    let first = sender.seal_for("caio", leaves.public_key());
    let (_, old_key) = leaves.open("ana", sender.public_key(), &first).unwrap();

    sender.rotate();
    let next = sender.seal_for("bia", stays.public_key());
    let (generation, new_key) = stays.open("ana", sender.public_key(), &next).unwrap();
    assert_eq!((generation, &new_key), (2, sender.media_key()));
    assert_ne!(new_key, old_key);
    assert_eq!(
        leaves.open("ana", sender.public_key(), &next),
        Err(Error::EnvelopeRejected)
    );
}

#[test]
fn refuses_repeated_and_older_generations() {
    let mut sender = Sender::new("sala", "ana");
    let mut receiver = Receiver::new("sala", "bia");
    let old = sender.seal_for("bia", receiver.public_key());
    sender.rotate();
    let new = sender.seal_for("bia", receiver.public_key());
    assert!(receiver.open("ana", sender.public_key(), &new).is_ok());
    for envelope in [old, new] {
        let result = receiver.open("ana", sender.public_key(), &envelope);
        assert_eq!(result, Err(Error::EnvelopeStale));
    }
}

#[test]
fn who_comes_back_starts_over() {
    let mut receiver = Receiver::new("sala", "bia");
    let mut before = Sender::new("sala", "ana");
    before.rotate();
    let envelope = before.seal_for("bia", receiver.public_key());
    receiver
        .open("ana", before.public_key(), &envelope)
        .unwrap();

    let after = Sender::new("sala", "ana");
    let envelope = after.seal_for("bia", receiver.public_key());
    assert!(receiver.open("ana", after.public_key(), &envelope).is_ok());
}

#[test]
fn every_envelope_has_a_new_nonce() {
    let sender = Sender::new("sala", "ana");
    let receiver = Receiver::new("sala", "bia");
    let nonce = |envelope: Envelope| envelope[HEADER_SIZE..HEADER_SIZE + NONCE_SIZE].to_vec();
    let first = nonce(sender.seal_for("bia", receiver.public_key()));
    let second = nonce(sender.seal_for("bia", receiver.public_key()));
    assert_ne!(first, second);
}

#[test]
fn debug_hides_the_media_key() {
    let sender = Sender::new("sala", "ana");
    assert_eq!(format!("{:?}", sender.media_key()), "MediaKey(..)");
}
