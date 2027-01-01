use std::net::SocketAddr;
use std::time::Duration;

use backseat_api::{Config, LiveKit};
use backseat_api_types::{
    ClientMessage, ErrorBody, ErrorCode, Joined, Media, Person, ServerMessage,
};
use backseat_e2ee::{Device, PublicKey, Receiver, Sender};
use base64::Engine;
use base64::prelude::BASE64_STANDARD as BASE64;
use futures_util::{SinkExt, StreamExt};
use livekit_token::TokenVerifier;
use serde_json::{Value, json};
use sqlx::PgPool;
use tokio::net::{TcpListener, TcpStream};
use tokio::time::timeout;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream, connect_async};

const PATIENCE: Duration = Duration::from_secs(5);

struct Server {
    address: SocketAddr,
    http: reqwest::Client,
}

fn config() -> Config {
    let livekit = LiveKit {
        url: "ws://livekit.test".into(),
        api_key: "key".into(),
        api_secret: "secret".into(),
    };
    Config {
        grace: Duration::from_millis(300),
        sweep_interval: Duration::from_millis(20),
        ..Config::new(livekit)
    }
}

impl Server {
    async fn start(pool: PgPool, config: Config) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        tokio::spawn(backseat_api::serve(listener, pool, config));
        Self {
            address,
            http: reqwest::Client::new(),
        }
    }

    async fn post(&self, path: &str, body: Value) -> reqwest::Response {
        let url = format!("http://{}{path}", self.address);
        self.http.post(url).json(&body).send().await.unwrap()
    }

    async fn error(&self, path: &str, body: Value) -> (u16, ErrorCode) {
        let response = self.post(path, body).await;
        let status = response.status().as_u16();
        (status, response.json::<ErrorBody>().await.unwrap().code)
    }

    async fn create(&self, name: &str) -> Joined {
        let body = json!({ "name": name, "public_key": some_key() });
        self.post("/rooms", body).await.json().await.unwrap()
    }

    async fn join(&self, code: &str, name: &str) -> Joined {
        let body =
            json!({ "code": code, "name": name, "public_key": some_key(), "client": "browser" });
        self.post("/rooms/join", body).await.json().await.unwrap()
    }

    async fn socket(&self) -> Socket {
        let url = format!("ws://{}/session", self.address);
        Socket(connect_async(url).await.unwrap().0)
    }

    async fn connect(&self, joined: &Joined) -> (Socket, Welcome) {
        let mut socket = self.socket().await;
        let session_token = joined.session_token.clone();
        socket.send(&ClientMessage::Hello { session_token }).await;
        let Some(ServerMessage::Welcome {
            people,
            envelopes,
            media,
        }) = socket.next().await
        else {
            panic!("expected the welcome");
        };
        let welcome = Welcome {
            people,
            envelopes: envelopes.len(),
            media,
        };
        (socket, welcome)
    }
}

struct Welcome {
    people: Vec<Person>,
    envelopes: usize,
    media: Media,
}

struct Socket(WebSocketStream<MaybeTlsStream<TcpStream>>);

impl Socket {
    async fn send(&mut self, message: &ClientMessage) {
        self.send_text(&serde_json::to_string(message).unwrap())
            .await;
    }

    async fn send_text(&mut self, text: &str) {
        self.0.send(Message::text(text)).await.unwrap();
    }

    /// `None` when the server closes the connection.
    async fn next(&mut self) -> Option<ServerMessage> {
        loop {
            let message = timeout(PATIENCE, self.0.next()).await.expect("no message");
            match message {
                Some(Ok(Message::Text(text))) => return Some(serde_json::from_str(&text).unwrap()),
                Some(Ok(Message::Ping(_) | Message::Pong(_))) => {}
                _ => return None,
            }
        }
    }

    async fn expect_error(&mut self, expected: ErrorCode) {
        let Some(ServerMessage::Error { code }) = self.next().await else {
            panic!("expected an error");
        };
        assert_eq!(code, expected);
        assert!(self.next().await.is_none());
    }
}

fn text(key: &PublicKey) -> String {
    BASE64.encode(key.as_bytes())
}

fn some_key() -> String {
    text(Device::generate().public_key())
}

fn key(text: &str) -> PublicKey {
    PublicKey::from_bytes(&BASE64.decode(text).unwrap()).unwrap()
}

#[sqlx::test]
async fn two_people_join_and_exchange_envelopes(pool: PgPool) {
    let server = Server::start(pool, config()).await;
    let ana = server.create("ana").await;
    let (mut ana_socket, welcome) = server.connect(&ana).await;
    assert_eq!(welcome.people.len(), 1);
    let room = ana.room_id.to_string();
    let mut sender = Sender::new(&room, ana.person_id.to_string());

    let typed = ana.code.to_lowercase().replace('-', "");
    let device = Device::generate();
    let body = json!({ "code": typed, "name": " bia ", "public_key": text(device.public_key()), "client": "browser" });
    let bia: Joined = server.post("/rooms/join", body).await.json().await.unwrap();
    assert_eq!((bia.room_id, &bia.code), (ana.room_id, &ana.code));
    let mut receiver = Receiver::new(device, &room, bia.person_id.to_string());
    let (mut bia_socket, welcome) = server.connect(&bia).await;
    let names: Vec<_> = welcome.people.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(names, ["ana", "bia"]);

    let Some(ServerMessage::PersonJoined { person }) = ana_socket.next().await else {
        panic!("ana did not hear about bia");
    };
    assert_eq!((person.id, person.name.as_str()), (bia.person_id, "bia"));
    for generation in 1..=2 {
        let envelope = sender.seal_for(&person.id.to_string(), &key(&person.public_key));
        let message = ClientMessage::Envelope {
            to: person.id,
            sender_key: text(sender.public_key()),
            envelope: BASE64.encode(envelope),
        };
        ana_socket.send(&message).await;
        let Some(ServerMessage::Envelope(received)) = bia_socket.next().await else {
            panic!("bia did not get the envelope");
        };
        assert_eq!(received.from, ana.person_id);
        let envelope = BASE64.decode(received.envelope).unwrap();
        let from = received.from.to_string();
        let opened = receiver.open(&from, &key(&received.sender_key), &envelope);
        assert_eq!(opened, Ok((generation, sender.media_key().clone())));
        sender.rotate();
    }

    let body = json!({ "session_token": bia.session_token });
    assert_eq!(server.post("/rooms/leave", body).await.status(), 204);
    let Some(ServerMessage::PersonLeft { person_id }) = ana_socket.next().await else {
        panic!("ana did not hear that bia left");
    };
    assert_eq!(person_id, bia.person_id);
    assert!(bia_socket.next().await.is_none());
}

#[sqlx::test]
async fn a_person_can_change_sender_keys_but_not_who_they_are(pool: PgPool) {
    let server = Server::start(pool, config()).await;
    let ana = server.create("ana").await;
    let (mut ana_socket, _) = server.connect(&ana).await;
    let device = Device::generate();
    let body = json!({ "code": ana.code, "name": "bia", "public_key": text(device.public_key()), "client": "app" });
    let bia: Joined = server.post("/rooms/join", body).await.json().await.unwrap();
    let (mut bia_socket, _) = server.connect(&bia).await;
    let caio = server.join(&ana.code, "caio").await;
    let (mut caio_socket, _) = server.connect(&caio).await;
    assert!(matches!(
        bia_socket.next().await,
        Some(ServerMessage::PersonJoined { .. })
    ));
    let [room, ana_id, bia_id] =
        [ana.room_id, ana.person_id, bia.person_id].map(|id| id.to_string());
    let bia_key = *device.public_key();
    let mut receiver = Receiver::new(device, &room, &bia_id);
    let message = |sender: &Sender| {
        json!({
            "type": "envelope",
            "to": bia.person_id,
            "from": ana.person_id,
            "sender_key": text(sender.public_key()),
            "envelope": BASE64.encode(sender.seal_for(&bia_id, &bia_key)),
        })
        .to_string()
    };
    let mut receive = async |socket: &mut Socket| {
        let Some(ServerMessage::Envelope(received)) = socket.next().await else {
            panic!("bia did not get the envelope");
        };
        let envelope = BASE64.decode(received.envelope).unwrap();
        let from = received.from.to_string();
        let opened = receiver.open(&from, &key(&received.sender_key), &envelope);
        (received.from, opened)
    };

    for _ in 0..2 {
        let sender = Sender::new(&room, &ana_id);
        ana_socket.send_text(&message(&sender)).await;
        let expected = Ok((1, sender.media_key().clone()));
        assert_eq!(receive(&mut bia_socket).await, (ana.person_id, expected));
    }

    // Caio seals as Ana, and even asks the server to say so.
    let fake = Sender::new(&room, &ana_id);
    caio_socket.send_text(&message(&fake)).await;
    let rejected = Err(backseat_e2ee::Error::EnvelopeRejected);
    assert_eq!(receive(&mut bia_socket).await, (caio.person_id, rejected));

    let (_, welcome) = server.connect(&bia).await;
    assert_eq!(welcome.envelopes, 2, "only the latest from each sender");
}

#[sqlx::test]
async fn media_tokens_grant_only_what_each_connection_needs(pool: PgPool) {
    let server = Server::start(pool, config()).await;
    let ana = server.create("ana").await;
    let (_socket, Welcome { media, .. }) = server.connect(&ana).await;
    let verifier = TokenVerifier::with_api_key("key", "secret");
    let watch = verifier.verify(&media.watch_token).unwrap();
    let publish = verifier.verify(&media.publish_token).unwrap();
    assert_eq!(watch.sub, format!("{}:watch", ana.person_id));
    assert_eq!(publish.sub, ana.person_id.to_string());
    for (claims, publishes) in [(watch, false), (publish, true)] {
        assert_eq!(claims.video.room, ana.room_id.to_string());
        assert!(claims.video.room_join && !claims.video.room_admin);
        assert_eq!(claims.video.can_publish, Some(publishes));
        assert_eq!(claims.video.can_update_own_metadata, Some(publishes));
        assert_eq!(claims.video.can_subscribe, Some(!publishes));
        assert!(claims.name.is_empty());
    }
}

#[sqlx::test]
async fn whoever_is_in_the_room_gets_new_media_tokens(pool: PgPool) {
    let server = Server::start(pool, config()).await;
    let ana = server.create("ana").await;
    let body = json!({ "session_token": ana.session_token });
    let media: Media = server
        .post("/rooms/media", body.clone())
        .await
        .json()
        .await
        .unwrap();
    let verifier = TokenVerifier::with_api_key("key", "secret");
    let publish = verifier.verify(&media.publish_token).unwrap();
    assert_eq!(publish.sub, ana.person_id.to_string());
    assert_eq!(publish.video.room, ana.room_id.to_string());

    server.post("/rooms/leave", body.clone()).await;
    let refused = (401, ErrorCode::SessionInvalid);
    assert_eq!(server.error("/rooms/media", body).await, refused);
}

#[sqlx::test]
async fn only_the_app_can_call_from_another_origin(pool: PgPool) {
    let server = Server::start(pool, config()).await;
    let allowed = async |origin: &str| {
        let url = format!("http://{}/rooms", server.address);
        let request = server.http.request(reqwest::Method::OPTIONS, url);
        let response = request
            .header("Origin", origin)
            .header("Access-Control-Request-Method", "POST")
            .header("Access-Control-Request-Headers", "content-type")
            .send()
            .await
            .unwrap();
        let allowed = response.headers().get("access-control-allow-origin");
        allowed.is_some_and(|value| value == origin)
    };
    assert!(allowed("http://tauri.localhost").await);
    assert!(!allowed("https://example.com").await);
}

#[sqlx::test]
async fn reconnecting_keeps_the_place_and_dropping_loses_it(pool: PgPool) {
    let server = Server::start(pool, config()).await;
    let ana = server.create("ana").await;
    let bia = server.join(&ana.code, "bia").await;
    let (mut ana_socket, _) = server.connect(&ana).await;
    let (bia_socket, _) = server.connect(&bia).await;
    assert!(matches!(
        ana_socket.next().await,
        Some(ServerMessage::PersonJoined { .. })
    ));

    drop(bia_socket);
    let (bia_socket, welcome) = server.connect(&bia).await;
    assert_eq!((welcome.people.len(), welcome.envelopes), (2, 0));
    drop(bia_socket);
    // If the reconnection had been announced, it would come before this.
    let left = ana_socket.next().await;
    assert!(
        matches!(left, Some(ServerMessage::PersonLeft { person_id }) if person_id == bia.person_id)
    );

    let mut late = server.socket().await;
    let session_token = bia.session_token;
    late.send(&ClientMessage::Hello { session_token }).await;
    late.expect_error(ErrorCode::SessionInvalid).await;
}

#[sqlx::test]
async fn refuses_bad_requests(pool: PgPool) {
    let server = Server::start(pool, config()).await;
    let good = some_key();
    let long = "a".repeat(33);
    for (name, public_key, expected) in [
        ("", good.as_str(), ErrorCode::NameInvalid),
        ("  ", &good, ErrorCode::NameInvalid),
        ("a\nb", &good, ErrorCode::NameInvalid),
        (&long, &good, ErrorCode::NameInvalid),
        ("ana", "AAAA", ErrorCode::PublicKeyInvalid),
        ("ana", "???", ErrorCode::PublicKeyInvalid),
    ] {
        let body = json!({ "name": name, "public_key": public_key });
        assert_eq!(
            server.error("/rooms", body).await,
            (400, expected),
            "{name:?}"
        );
    }
    let huge = json!({ "name": "a".repeat(5000), "public_key": good });
    for body in [json!({}), huge] {
        assert_eq!(
            server.error("/rooms", body).await,
            (400, ErrorCode::RequestInvalid)
        );
    }
}

#[sqlx::test]
async fn guessing_codes_gets_blocked(pool: PgPool) {
    let server = Server::start(pool, config()).await;
    let ana = server.create("ana").await;
    let body = |code: &str| json!({ "code": code, "name": "eva", "public_key": some_key(), "client": "browser" });
    for _ in 0..10 {
        let error = server.error("/rooms/join", body("0000-0000")).await;
        assert_eq!(error, (404, ErrorCode::RoomNotFound));
    }
    let error = server.error("/rooms/join", body(&ana.code)).await;
    assert_eq!(error, (429, ErrorCode::TooManyAttempts));
}

#[sqlx::test]
async fn the_socket_refuses_what_is_out_of_place(pool: PgPool) {
    let server = Server::start(pool, config()).await;
    for first in [
        "",
        "{}",
        r#"{"type":"envelope"}"#,
        r#"{"type":"hello","session_token":"x"}"#,
    ] {
        let mut socket = server.socket().await;
        socket.send_text(first).await;
        socket.expect_error(ErrorCode::SessionInvalid).await;
    }
    let ana = server.create("ana").await;
    let envelope = json!({ "type": "envelope", "to": ana.person_id, "sender_key": some_key(), "envelope": "AAAA" });
    for next in ["?", &envelope.to_string()] {
        let (mut socket, _) = server.connect(&ana).await;
        socket.send_text(next).await;
        socket.expect_error(ErrorCode::RequestInvalid).await;
    }
}

#[sqlx::test]
async fn rooms_survive_a_restart_and_close_when_empty(pool: PgPool) {
    let open = async |pool: &PgPool| -> i64 {
        let query = "SELECT count(*) FROM rooms WHERE closed_at IS NULL";
        sqlx::query_scalar(query).fetch_one(pool).await.unwrap()
    };
    let first = Server::start(pool.clone(), config()).await;
    let ana = first.create("ana").await;

    let restarted = Server::start(pool.clone(), config()).await;
    let back = restarted.join(&ana.code, "ana").await;
    assert_eq!(back.room_id, ana.room_id);
    assert_eq!(open(&pool).await, 1);

    let short = Config {
        room_ttl: Duration::from_millis(50),
        ..config()
    };
    Server::start(pool.clone(), short).await;
    let closed = async {
        while open(&pool).await != 0 {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    };
    timeout(PATIENCE, closed)
        .await
        .expect("the room did not close");
}
