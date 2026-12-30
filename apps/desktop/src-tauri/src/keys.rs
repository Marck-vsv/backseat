//! Who gets the media key of this transmission, and when it changes. Pure logic.

use std::collections::HashSet;

use backseat_api_types::{ClientMessage, Person};
use backseat_e2ee::{PublicKey, Sender};
use base64::Engine;
use base64::prelude::BASE64_STANDARD as BASE64;
use uuid::Uuid;

/// How many keys LiveKit keeps for each person.
const RING_SIZE: u32 = 16;

pub struct Keys {
    sender: Sender,
    me: Uuid,
    people: Vec<Person>,
}

#[derive(Default)]
pub struct Update {
    pub envelopes: Vec<ClientMessage>,
    /// Someone left, and the media has to use the new key once the envelopes arrive.
    pub rotated: bool,
}

impl Keys {
    pub fn new(room: Uuid, me: Uuid) -> Self {
        Self {
            sender: Sender::new(room.to_string(), me.to_string()),
            me,
            people: Vec::new(),
        }
    }

    pub fn media_key(&self) -> Vec<u8> {
        self.sender.media_key().as_bytes().to_vec()
    }

    pub fn index(&self) -> i32 {
        (self.sender.generation() % RING_SIZE) as i32
    }

    /// Takes who is in the room now. `resend` is for when envelopes may have been lost.
    pub fn update(&mut self, mut people: Vec<Person>, resend: bool) -> Update {
        people.retain(|person| person.id != self.me);
        let now: HashSet<Uuid> = people.iter().map(|person| person.id).collect();
        let before: HashSet<Uuid> = self.people.iter().map(|person| person.id).collect();
        let rotated = !before.is_subset(&now);
        if rotated {
            self.sender.rotate();
        }
        let envelopes = people
            .iter()
            .filter(|person| rotated || resend || !before.contains(&person.id))
            .filter_map(|person| self.seal(person))
            .collect();
        self.people = people;
        Update { envelopes, rotated }
    }

    /// The API checks the keys, so a bad one only leaves that person without a picture.
    fn seal(&self, person: &Person) -> Option<ClientMessage> {
        let key = BASE64.decode(&person.public_key).ok()?;
        let key = PublicKey::from_bytes(&key).ok()?;
        let envelope = self.sender.seal_for(&person.id.to_string(), &key);
        Some(ClientMessage::Envelope {
            to: person.id,
            sender_key: BASE64.encode(self.sender.public_key().as_bytes()),
            envelope: BASE64.encode(envelope),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use backseat_api_types::Client;
    use backseat_e2ee::{Device, Receiver};

    struct Friend {
        person: Person,
        receiver: Receiver,
    }

    struct Fixture {
        keys: Keys,
        room: Uuid,
        me: Uuid,
    }

    impl Fixture {
        fn new() -> Self {
            let (room, me) = (Uuid::new_v4(), Uuid::new_v4());
            let keys = Keys::new(room, me);
            Self { keys, room, me }
        }

        fn friend(&self) -> Friend {
            let (id, device) = (Uuid::new_v4(), Device::generate());
            let person = Person {
                id,
                name: "friend".into(),
                public_key: BASE64.encode(device.public_key().as_bytes()),
                client: Client::App,
            };
            let receiver = Receiver::new(device, self.room.to_string(), id.to_string());
            Friend { person, receiver }
        }

        fn update(&mut self, friends: &[&Friend], resend: bool) -> Update {
            let people = friends.iter().map(|friend| friend.person.clone()).collect();
            self.keys.update(people, resend)
        }

        /// Media key that a friend gets out of an update.
        fn opened(&self, friend: &mut Friend, update: &Update) -> Option<Vec<u8>> {
            let id = friend.person.id;
            let sent = update.envelopes.iter().find_map(|message| match message {
                ClientMessage::Envelope {
                    to,
                    sender_key,
                    envelope,
                } if *to == id => Some((sender_key, envelope)),
                _ => None,
            })?;
            let key = PublicKey::from_bytes(&BASE64.decode(sent.0).unwrap()).unwrap();
            let envelope = BASE64.decode(sent.1).unwrap();
            let opened = friend.receiver.open(&self.me.to_string(), &key, &envelope);
            Some(opened.ok()?.1.as_bytes().to_vec())
        }
    }

    #[test]
    fn whoever_arrives_gets_the_current_key_and_nobody_else_does() {
        let mut room = Fixture::new();
        let (mut ana, mut bia) = (room.friend(), room.friend());
        let first = room.update(&[&ana], false);
        assert_eq!(room.opened(&mut ana, &first), Some(room.keys.media_key()));
        let second = room.update(&[&ana, &bia], false);
        assert!(!second.rotated);
        assert_eq!(second.envelopes.len(), 1);
        assert_eq!(room.opened(&mut bia, &second), Some(room.keys.media_key()));
    }

    #[test]
    fn the_key_changes_for_who_stays_when_someone_leaves() {
        let mut room = Fixture::new();
        let (mut ana, bia) = (room.friend(), room.friend());
        room.update(&[&ana, &bia], false);
        let (key, index) = (room.keys.media_key(), room.keys.index());
        let update = room.update(&[&ana], false);
        assert!(update.rotated);
        assert_ne!((room.keys.media_key(), room.keys.index()), (key, index));
        assert_eq!(update.envelopes.len(), 1);
        assert_eq!(room.opened(&mut ana, &update), Some(room.keys.media_key()));
    }

    #[test]
    fn someone_who_swaps_places_with_another_does_not_keep_the_old_key() {
        let mut room = Fixture::new();
        let (ana, mut bia) = (room.friend(), room.friend());
        room.update(&[&ana], false);
        let old = room.keys.media_key();
        let update = room.update(&[&bia], false);
        assert!(update.rotated);
        assert_ne!(room.opened(&mut bia, &update), Some(old));
    }

    #[test]
    fn sends_again_only_when_asked_and_never_to_itself() {
        let mut room = Fixture::new();
        let ana = room.friend();
        let me = Friend {
            person: Person {
                id: room.me,
                ..room.friend().person
            },
            ..room.friend()
        };
        room.update(&[&me, &ana], false);
        assert!(room.update(&[&me, &ana], false).envelopes.is_empty());
        let again = room.update(&[&me, &ana], true);
        assert_eq!((again.envelopes.len(), again.rotated), (1, false));
    }
}
