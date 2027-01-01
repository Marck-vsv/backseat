//! Who is in each room. Lives in memory, because there is a single server and people join
//! again if it restarts. The database only remembers which rooms are open. See
//! "Servidor" in the README.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use backseat_api_types::{
    Client, ErrorCode, Joined, Media, Person, ReceivedEnvelope, ServerMessage,
};
use tokio::sync::mpsc;
use uuid::Uuid;

use crate::monitoring;

/// 10 people watching, plus the one transmitting.
pub const MAX_PEOPLE: usize = 11;
/// Someone this far behind is disconnected, and gets the whole state when reconnecting.
pub const QUEUE_SIZE: usize = 64;

pub type Outbox = mpsc::Sender<ServerMessage>;

#[derive(Default)]
pub struct Rooms {
    rooms: HashMap<Uuid, Room>,
    codes: HashMap<String, Uuid>,
    sessions: HashMap<String, (Uuid, Uuid)>,
    connections: u64,
}

struct Room {
    code: String,
    /// In order of arrival.
    members: Vec<Member>,
    empty_since: Option<Instant>,
}

struct Member {
    person: Person,
    session_token: String,
    link: Link,
    /// Others only hear about someone after the first connection.
    announced: bool,
    /// Latest envelope from each sender, so that a reconnection does not lose the key.
    envelopes: HashMap<Uuid, ReceivedEnvelope>,
}

enum Link {
    Online { connection: u64, outbox: Outbox },
    Away { since: Instant },
}

#[derive(Clone, Copy)]
pub struct Connection {
    room: Uuid,
    person: Uuid,
    id: u64,
}

impl Rooms {
    pub fn open(&mut self, id: Uuid, code: String, now: Instant) {
        self.codes.insert(code.clone(), id);
        let room = Room {
            code,
            members: Vec::new(),
            empty_since: Some(now),
        };
        self.rooms.insert(id, room);
        monitoring::room_opened();
    }

    pub fn join(
        &mut self,
        code: &str,
        name: String,
        public_key: String,
        client: Client,
        now: Instant,
    ) -> Result<Joined, ErrorCode> {
        let room_id = *self.codes.get(code).ok_or(ErrorCode::RoomNotFound)?;
        let room = self.rooms.get_mut(&room_id).expect("codes match rooms");
        if room.members.len() >= MAX_PEOPLE {
            return Err(ErrorCode::RoomFull);
        }
        let person_id = Uuid::new_v4();
        let session_token = crate::encode(&rand::random::<[u8; 32]>());
        room.empty_since = None;
        room.members.push(Member {
            person: Person {
                id: person_id,
                name,
                public_key,
                client,
            },
            session_token: session_token.clone(),
            link: Link::Away { since: now },
            announced: false,
            envelopes: HashMap::new(),
        });
        self.sessions
            .insert(session_token.clone(), (room_id, person_id));
        monitoring::joined(client);
        Ok(Joined {
            room_id,
            person_id,
            code: room.code.clone(),
            session_token,
        })
    }

    /// Room and person that a session belongs to.
    pub fn place(&self, session_token: &str) -> Option<(Uuid, Uuid)> {
        self.sessions.get(session_token).copied()
    }

    /// Puts the `welcome` in the outbox before anything else can get there.
    pub fn connect(
        &mut self,
        session_token: &str,
        outbox: Outbox,
        media: impl FnOnce(Uuid, Uuid) -> Media,
        now: Instant,
    ) -> Option<Connection> {
        let (room_id, person_id) = self.place(session_token)?;
        self.connections += 1;
        let id = self.connections;
        let room = self.rooms.get_mut(&room_id)?;
        let member = room.member(person_id)?;
        let link = Link::Online {
            connection: id,
            outbox: outbox.clone(),
        };
        if let Link::Online { outbox: old, .. } = std::mem::replace(&mut member.link, link) {
            let code = ErrorCode::SessionReplaced;
            let _ = old.try_send(ServerMessage::Error { code });
        }
        let arrived =
            (!std::mem::replace(&mut member.announced, true)).then(|| member.person.clone());
        let envelopes = member.envelopes.values().cloned().collect();
        let people = room.members.iter().filter(|m| m.announced);
        let _ = outbox.try_send(ServerMessage::Welcome {
            people: people.map(|m| m.person.clone()).collect(),
            envelopes,
            media: media(room_id, person_id),
        });
        if let Some(person) = arrived {
            room.broadcast(person_id, ServerMessage::PersonJoined { person }, now);
        }
        Some(Connection {
            room: room_id,
            person: person_id,
            id,
        })
    }

    /// The person stays in the room for a while, to be able to reconnect.
    pub fn disconnect(&mut self, connection: Connection, now: Instant) {
        if let Some(member) = self.online(connection) {
            member.link = Link::Away { since: now };
        }
    }

    pub fn leave(&mut self, session_token: &str, now: Instant) {
        if let Some((room, person)) = self.place(session_token) {
            self.remove(room, person, now);
        }
    }

    pub fn relay(
        &mut self,
        connection: Connection,
        to: Uuid,
        sender_key: String,
        envelope: String,
        now: Instant,
    ) {
        if self.online(connection).is_none() {
            return;
        }
        let from = connection.person;
        let room = self.rooms.get_mut(&connection.room);
        // The recipient may have just left, which the sender is about to hear.
        let Some(member) = room.and_then(|room| room.member(to)) else {
            return;
        };
        let envelope = ReceivedEnvelope {
            from,
            sender_key,
            envelope,
        };
        member.envelopes.insert(from, envelope.clone());
        member.send(ServerMessage::Envelope(envelope), now);
    }

    /// Removes who did not come back and closes rooms left empty. Returns the closed ones.
    pub fn sweep(&mut self, grace: Duration, room_ttl: Duration, now: Instant) -> Vec<Uuid> {
        let gone: Vec<_> = self
            .rooms
            .iter()
            .flat_map(|(room, state)| state.members.iter().map(move |member| (*room, member)))
            .filter(|(_, m)| matches!(m.link, Link::Away { since } if now - since >= grace))
            .map(|(room, member)| (room, member.person.id))
            .collect();
        for (room, person) in gone {
            self.remove(room, person, now);
        }
        let expired = |room: &Room| {
            room.empty_since
                .is_some_and(|since| now - since >= room_ttl)
        };
        let closed: Vec<_> = self.rooms.extract_if(|_, room| expired(room)).collect();
        for (_, room) in &closed {
            self.codes.remove(&room.code);
        }
        monitoring::rooms_closed(closed.len());
        closed.into_iter().map(|(id, _)| id).collect()
    }

    fn online(&mut self, connection: Connection) -> Option<&mut Member> {
        let member = self
            .rooms
            .get_mut(&connection.room)?
            .member(connection.person)?;
        matches!(member.link, Link::Online { connection: id, .. } if id == connection.id)
            .then_some(member)
    }

    fn remove(&mut self, room_id: Uuid, person_id: Uuid, now: Instant) {
        let Some(room) = self.rooms.get_mut(&room_id) else {
            return;
        };
        let Some(at) = room.members.iter().position(|m| m.person.id == person_id) else {
            return;
        };
        let member = room.members.remove(at);
        self.sessions.remove(&member.session_token);
        monitoring::left(member.person.client);
        for other in &mut room.members {
            other.envelopes.remove(&person_id);
        }
        if room.members.is_empty() {
            room.empty_since = Some(now);
        }
        if member.announced {
            room.broadcast(person_id, ServerMessage::PersonLeft { person_id }, now);
        }
    }
}

impl Room {
    fn member(&mut self, person: Uuid) -> Option<&mut Member> {
        self.members.iter_mut().find(|m| m.person.id == person)
    }

    fn broadcast(&mut self, except: Uuid, message: ServerMessage, now: Instant) {
        for member in self.members.iter_mut().filter(|m| m.person.id != except) {
            member.send(message.clone(), now);
        }
    }
}

impl Member {
    fn send(&mut self, message: ServerMessage, now: Instant) {
        if let Link::Online { outbox, .. } = &self.link
            && outbox.try_send(message).is_err()
        {
            // Dropping the outbox makes the connection task close the socket.
            self.link = Link::Away { since: now };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GRACE: Duration = Duration::from_secs(20);
    const TTL: Duration = Duration::from_secs(600);

    struct Fixture {
        rooms: Rooms,
        now: Instant,
    }

    impl Fixture {
        fn new() -> Self {
            let mut rooms = Rooms::default();
            let now = Instant::now();
            rooms.open(Uuid::new_v4(), "CODE".into(), now);
            Self { rooms, now }
        }

        fn join(&mut self, name: &str) -> Joined {
            let (name, key) = (name.into(), format!("key of {name}"));
            self.rooms
                .join("CODE", name, key, Client::App, self.now)
                .ok()
                .unwrap()
        }

        fn connect(&mut self, joined: &Joined) -> (Connection, mpsc::Receiver<ServerMessage>) {
            let (outbox, inbox) = mpsc::channel(QUEUE_SIZE);
            let media = |_, _| Media {
                url: String::new(),
                watch_token: String::new(),
                publish_token: String::new(),
            };
            let token = &joined.session_token;
            let connection = self.rooms.connect(token, outbox, media, self.now).unwrap();
            (connection, inbox)
        }

        fn sweep_after(&mut self, time: Duration) -> Vec<Uuid> {
            self.now += time;
            self.rooms.sweep(GRACE, TTL, self.now)
        }
    }

    fn next(inbox: &mut mpsc::Receiver<ServerMessage>) -> serde_json::Value {
        inbox.try_recv().map_or(serde_json::Value::Null, |message| {
            serde_json::to_value(message).unwrap()
        })
    }

    #[test]
    fn a_short_drop_is_invisible_to_the_others() {
        let mut room = Fixture::new();
        let (ana, bia) = (room.join("ana"), room.join("bia"));
        let (_, mut ana_inbox) = room.connect(&ana);
        let (connection, _) = room.connect(&bia);
        assert_eq!(next(&mut ana_inbox)["people"].as_array().unwrap().len(), 1);
        assert_eq!(next(&mut ana_inbox)["person"]["name"], "bia");

        room.rooms.disconnect(connection, room.now);
        room.sweep_after(GRACE / 2);
        room.connect(&bia);
        room.sweep_after(GRACE);
        assert!(next(&mut ana_inbox).is_null());
    }

    #[test]
    fn who_does_not_come_back_leaves() {
        let mut room = Fixture::new();
        let (ana, bia) = (room.join("ana"), room.join("bia"));
        let (_, mut ana_inbox) = room.connect(&ana);
        let (connection, _) = room.connect(&bia);
        next(&mut ana_inbox);
        next(&mut ana_inbox);
        room.rooms.disconnect(connection, room.now);
        room.sweep_after(GRACE);
        assert_eq!(next(&mut ana_inbox)["person_id"], bia.person_id.to_string());
        assert_eq!(room.rooms.sessions.len(), 1);
    }

    #[test]
    fn who_never_connected_is_never_announced() {
        let mut room = Fixture::new();
        let ana = room.join("ana");
        let (_, mut inbox) = room.connect(&ana);
        next(&mut inbox);
        room.join("ghost");
        room.sweep_after(GRACE);
        assert!(next(&mut inbox).is_null());
        assert_eq!(room.rooms.sessions.len(), 1);
    }

    #[test]
    fn reconnecting_brings_the_envelope_sent_meanwhile() {
        let mut room = Fixture::new();
        let (ana, bia) = (room.join("ana"), room.join("bia"));
        let (sender, _ana_inbox) = room.connect(&ana);
        let (connection, _) = room.connect(&bia);
        room.rooms.disconnect(connection, room.now);
        for envelope in ["old", "new"] {
            let key = "key".into();
            room.rooms
                .relay(sender, bia.person_id, key, envelope.into(), room.now);
        }
        let (_, mut inbox) = room.connect(&bia);
        let envelopes = next(&mut inbox)["envelopes"].clone();
        assert_eq!(envelopes.as_array().unwrap().len(), 1);
        assert_eq!(envelopes[0]["envelope"], "new");
    }

    #[test]
    fn a_second_connection_replaces_the_first() {
        let mut room = Fixture::new();
        let ana = room.join("ana");
        let (old, mut old_inbox) = room.connect(&ana);
        let (_, mut new_inbox) = room.connect(&ana);
        next(&mut old_inbox);
        assert_eq!(next(&mut old_inbox)["code"], "session_replaced");
        assert!(old_inbox.is_closed());

        room.rooms.disconnect(old, room.now);
        room.sweep_after(GRACE);
        next(&mut new_inbox);
        assert!(!new_inbox.is_closed());
    }

    #[test]
    fn someone_too_slow_is_disconnected() {
        let mut room = Fixture::new();
        let (ana, bia) = (room.join("ana"), room.join("bia"));
        let (sender, _ana_inbox) = room.connect(&ana);
        let (_, inbox) = room.connect(&bia);
        for _ in 0..QUEUE_SIZE {
            let (key, envelope) = ("key".into(), "envelope".into());
            room.rooms
                .relay(sender, bia.person_id, key, envelope, room.now);
        }
        assert!(inbox.is_closed());
    }

    #[test]
    fn an_empty_room_closes_and_its_code_stops_working() {
        let mut room = Fixture::new();
        let ana = room.join("ana");
        let (_, _inbox) = room.connect(&ana);
        assert!(room.sweep_after(TTL * 2).is_empty());
        room.rooms.leave(&ana.session_token, room.now);
        assert!(room.sweep_after(TTL - GRACE).is_empty());
        assert_eq!(room.sweep_after(GRACE), [ana.room_id]);
        let result = room.rooms.join(
            "CODE",
            "bia".into(),
            String::new(),
            Client::Browser,
            room.now,
        );
        assert_eq!(result.err(), Some(ErrorCode::RoomNotFound));
    }

    #[test]
    fn the_numbers_follow_who_comes_and_goes() {
        monitoring::tests::with_metrics(|value| {
            let numbers = || {
                [
                    "backseat_rooms_open",
                    r#"backseat_participants{client="app"}"#,
                    r#"backseat_participants{client="web"}"#,
                ]
                .map(|series| value(series).parse::<i32>().unwrap())
            };
            let mut room = Fixture::new();
            assert_eq!(numbers(), [1, 0, 0]);
            let ana = room.join("ana");
            assert_eq!(numbers(), [1, 1, 0]);
            let (name, key) = ("bia".into(), String::new());
            let bia = room
                .rooms
                .join("CODE", name, key, Client::Browser, room.now);
            let bia = bia.ok().unwrap();
            assert_eq!(numbers(), [1, 1, 1]);

            // A reconnection is the same person, and leaving twice is leaving once.
            let (connection, _inbox) = room.connect(&ana);
            room.rooms.disconnect(connection, room.now);
            let (connection, _inbox) = room.connect(&ana);
            assert_eq!(numbers(), [1, 1, 1]);
            room.rooms.leave(&bia.session_token, room.now);
            room.rooms.leave(&bia.session_token, room.now);
            assert_eq!(numbers(), [1, 1, 0]);

            room.rooms.disconnect(connection, room.now);
            room.sweep_after(GRACE);
            assert_eq!(numbers(), [1, 0, 0]);
            room.sweep_after(TTL);
            assert_eq!(numbers(), [0, 0, 0]);
            assert_eq!(value(r#"backseat_joins_total{client="app"}"#), "1");
            assert_eq!(value(r#"backseat_joins_total{client="web"}"#), "1");
        });
    }

    #[test]
    fn a_full_room_refuses_one_more() {
        let mut room = Fixture::new();
        (0..MAX_PEOPLE).for_each(|_| drop(room.join("someone")));
        let result = room.rooms.join(
            "CODE",
            "extra".into(),
            String::new(),
            Client::Browser,
            room.now,
        );
        assert_eq!(result.err(), Some(ErrorCode::RoomFull));
    }
}
