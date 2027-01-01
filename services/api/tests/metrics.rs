//! The numbers are global to the process, so this file has a single test.

use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use axum::http::{HeaderMap, StatusCode};
use axum::routing::post;
use axum::{Json, Router};
use backseat_api::{Config, LiveKit, monitoring};
use backseat_api_types::Joined;
use backseat_e2ee::Device;
use base64::Engine;
use base64::prelude::BASE64_STANDARD as BASE64;
use livekit_token::TokenVerifier;
use serde_json::{Value, json};
use sqlx::PgPool;
use tokio::net::TcpListener;
use tokio::time::timeout;

const PATIENCE: Duration = Duration::from_secs(5);

async fn listen() -> (TcpListener, SocketAddr) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    (listener, address)
}

/// Answers like LiveKit, with this many people transmitting, or fails with `u32::MAX`.
async fn fake_livekit(publishers: Arc<AtomicU32>) -> SocketAddr {
    let list = async move |headers: HeaderMap| {
        let token = headers["authorization"].to_str().unwrap();
        let token = token.strip_prefix("Bearer ").unwrap();
        let claims = TokenVerifier::with_api_key("key", "secret").verify(token);
        assert!(claims.unwrap().video.room_list);
        match publishers.load(Ordering::Relaxed) {
            u32::MAX => Err(StatusCode::INTERNAL_SERVER_ERROR),
            count => Ok(Json(json!({ "rooms": [
                { "name": "one", "num_participants": 3, "num_publishers": count },
                { "name": "two", "num_participants": 1, "num_publishers": 0 },
            ] }))),
        }
    };
    let (listener, address) = listen().await;
    let router = Router::new().route("/twirp/livekit.RoomService/ListRooms", post(list));
    tokio::spawn(async { axum::serve(listener, router).await });
    address
}

struct Server {
    api: SocketAddr,
    metrics: SocketAddr,
    http: reqwest::Client,
}

impl Server {
    async fn post(&self, path: &str, body: Value) -> reqwest::Response {
        let url = format!("http://{}{path}", self.api);
        self.http.post(url).json(&body).send().await.unwrap()
    }

    async fn join(&self, code: &str, client: &str) -> reqwest::Response {
        let body =
            json!({ "code": code, "name": "Secreta", "public_key": some_key(), "client": client });
        self.post("/rooms/join", body).await
    }

    async fn leave(&self, joined: &Joined) {
        let body = json!({ "session_token": joined.session_token });
        assert_eq!(self.post("/rooms/leave", body).await.status(), 204);
    }

    async fn text(&self) -> String {
        let url = format!("http://{}/metrics", self.metrics);
        let response = self.http.get(url).send().await.unwrap();
        assert_eq!(response.status(), 200);
        let kind = response.headers()["content-type"].to_str().unwrap();
        assert!(kind.starts_with("text/plain; version=0.0.4"));
        response.text().await.unwrap()
    }

    async fn numbers(&self) -> HashMap<String, String> {
        let text = self.text().await;
        let lines = text.lines().filter(|line| !line.starts_with('#'));
        lines
            .filter_map(|line| line.rsplit_once(' '))
            .map(|(series, value)| (series.into(), value.into()))
            .collect()
    }

    async fn expect(&self, expected: &[(&str, &str)]) {
        let numbers = self.numbers().await;
        for (series, value) in expected {
            let found = numbers.get(*series).map(String::as_str);
            assert_eq!(found, Some(*value), "{series}");
        }
    }

    async fn wait_for(&self, series: &str, value: &str) {
        let wait = async {
            while self.numbers().await.get(series).is_none_or(|v| v != value) {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        };
        let result = timeout(PATIENCE, wait).await;
        result.unwrap_or_else(|_| panic!("{series} never became {value}"));
    }
}

fn some_key() -> String {
    BASE64.encode(Device::generate().public_key().as_bytes())
}

#[sqlx::test]
async fn the_metrics_port_tells_what_happens_in_the_rooms(pool: PgPool) {
    let publishers = Arc::new(AtomicU32::new(0));
    let config = Config {
        livekit_api: Some(format!("http://{}", fake_livekit(publishers.clone()).await)),
        room_ttl: Duration::from_millis(300),
        sweep_interval: Duration::from_millis(20),
        count_interval: Duration::from_millis(20),
        ..Config::new(LiveKit {
            url: "ws://livekit.test".into(),
            api_key: "key".into(),
            api_secret: "secret".into(),
        })
    };
    let (listener, api) = listen().await;
    let (metrics_listener, metrics) = listen().await;
    let handle = monitoring::install().unwrap();
    tokio::spawn(monitoring::serve(metrics_listener, handle));
    tokio::spawn(backseat_api::serve(listener, pool, config));
    let http = reqwest::Client::new();
    let server = Server { api, metrics, http };

    let body = json!({ "name": "Secreta", "public_key": some_key() });
    let ana: Joined = server.post("/rooms", body).await.json().await.unwrap();
    let bia: Joined = server
        .join(&ana.code, "browser")
        .await
        .json()
        .await
        .unwrap();
    server
        .expect(&[
            ("backseat_rooms_open", "1"),
            (r#"backseat_participants{client="app"}"#, "1"),
            (r#"backseat_participants{client="web"}"#, "1"),
            (r#"backseat_joins_total{client="app"}"#, "1"),
            (r#"backseat_joins_total{client="web"}"#, "1"),
        ])
        .await;

    let streams = "backseat_streams_active";
    for (count, value) in [(2, "2"), (0, "0"), (u32::MAX, "NaN"), (1, "1")] {
        publishers.store(count, Ordering::Relaxed);
        server.wait_for(streams, value).await;
    }

    server.leave(&bia).await;
    server
        .expect(&[
            (r#"backseat_participants{client="app"}"#, "1"),
            (r#"backseat_participants{client="web"}"#, "0"),
        ])
        .await;
    server.leave(&ana).await;
    server
        .expect(&[(r#"backseat_participants{client="app"}"#, "0")])
        .await;
    server.wait_for("backseat_rooms_open", "0").await;

    for _ in 0..10 {
        assert_eq!(server.join("0000-0000", "browser").await.status(), 404);
    }
    assert_eq!(server.join("0000-0000", "browser").await.status(), 429);
    for path in ["/updates/9.8.7", "/updates/not-a-version", "/nothing/here"] {
        let url = format!("http://{api}{path}");
        server.http.get(url).send().await.unwrap();
    }
    server
        .expect(&[
            (r#"backseat_join_failures_total{reason="wrong_code"}"#, "10"),
            (
                r#"backseat_join_failures_total{reason="rate_limited"}"#,
                "1",
            ),
            (
                r#"backseat_http_requests_total{route="/rooms",status="200"}"#,
                "1",
            ),
            (
                r#"backseat_http_requests_total{route="/rooms/join",status="404"}"#,
                "10",
            ),
            (
                r#"backseat_http_requests_total{route="/rooms/join",status="429"}"#,
                "1",
            ),
            (
                r#"backseat_http_requests_total{route="/updates/{version}",status="204"}"#,
                "1",
            ),
            (
                r#"backseat_http_requests_total{route="/updates/{version}",status="400"}"#,
                "1",
            ),
            (
                r#"backseat_http_requests_total{route="unmatched",status="404"}"#,
                "1",
            ),
            (
                r#"backseat_http_request_duration_seconds_count{route="/rooms/join"}"#,
                "12",
            ),
            (
                r#"backseat_http_request_duration_seconds_bucket{route="/rooms/join",le="+Inf"}"#,
                "12",
            ),
        ])
        .await;

    let text = server.text().await;
    let (room, person) = (ana.room_id.to_string(), ana.person_id.to_string());
    for private in [
        "127.0.0.1",
        "Secreta",
        "0000-0000",
        "9.8.7",
        "not-a-version",
        "nothing",
        &ana.code,
        &room,
        &person,
    ] {
        assert!(!text.contains(private), "found {private}");
    }
    // The public port does not have them.
    let url = format!("http://{api}/metrics");
    assert_eq!(server.http.get(url).send().await.unwrap().status(), 404);
}
