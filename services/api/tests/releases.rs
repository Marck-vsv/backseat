use std::net::SocketAddr;

use backseat_api::{Config, LiveKit, releases};
use backseat_api_types::Update;
use base64::Engine;
use base64::prelude::BASE64_STANDARD as BASE64;
use sqlx::PgPool;
use tokio::net::TcpListener;

async fn start(pool: PgPool) -> SocketAddr {
    let livekit = LiveKit {
        url: "ws://livekit.test".into(),
        api_key: "key".into(),
        api_secret: "secret".into(),
    };
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(backseat_api::serve(listener, pool, Config::new(livekit)));
    address
}

async fn ask(address: SocketAddr, version: &str) -> reqwest::Response {
    let url = format!("http://{address}/updates/{version}");
    reqwest::get(url).await.unwrap()
}

/// The version that whoever has `version` should install.
async fn offered(address: SocketAddr, version: &str) -> Option<String> {
    let response = ask(address, version).await;
    match response.status().as_u16() {
        204 => None,
        200 => Some(response.json::<Update>().await.unwrap().version),
        status => panic!("unexpected status {status}"),
    }
}

fn signature(version: &str) -> String {
    BASE64.encode(format!(
        "untrusted comment: signature\nabc\ntrusted comment: timestamp:1\tfile:a.exe\tversion:{version}\nabc\n"
    ))
}

async fn add(pool: &PgPool, version: &str) {
    let url = format!("https://example.com/{version}.exe");
    let arguments = ["add", version, &url, &signature(version)];
    releases::manage(pool, &arguments).await.unwrap();
}

#[sqlx::test(migrator = "backseat_api::MIGRATIONS")]
async fn offers_the_newest_version_to_whoever_is_behind(pool: PgPool) {
    let address = start(pool.clone()).await;
    assert_eq!(offered(address, "0.1.0").await, None);
    for version in ["0.1.9", "0.1.10", "0.1.2"] {
        add(&pool, version).await;
    }
    assert_eq!(offered(address, "0.1.0").await.as_deref(), Some("0.1.10"));
    assert_eq!(offered(address, "0.1.10").await, None);
    assert_eq!(offered(address, "0.2.0").await, None);
    let update: Update = ask(address, "0.1.0").await.json().await.unwrap();
    assert_eq!(update.url, "https://example.com/0.1.10.exe");
    assert_eq!(update.signature, signature("0.1.10"));
    assert_eq!(ask(address, "latest").await.status(), 400);
}

#[sqlx::test(migrator = "backseat_api::MIGRATIONS")]
async fn holds_a_bad_version_while_running(pool: PgPool) {
    let address = start(pool.clone()).await;
    add(&pool, "0.1.1").await;
    add(&pool, "0.1.2").await;
    let list = releases::manage(&pool, &["hold", "0.1.2"]).await.unwrap();
    assert!(list.contains("0.1.2\theld"), "{list}");
    assert_eq!(offered(address, "0.1.0").await.as_deref(), Some("0.1.1"));
    assert_eq!(offered(address, "0.1.1").await, None);
    // Correcting the address of a held version does not put it back.
    add(&pool, "0.1.2").await;
    assert_eq!(offered(address, "0.1.1").await, None);
    releases::manage(&pool, &["resume", "0.1.2"]).await.unwrap();
    assert_eq!(offered(address, "0.1.1").await.as_deref(), Some("0.1.2"));
}

#[sqlx::test(migrator = "backseat_api::MIGRATIONS")]
async fn a_version_added_on_hold_waits_for_resume(pool: PgPool) {
    let address = start(pool.clone()).await;
    add(&pool, "0.1.1").await;
    let signature = signature("0.1.2");
    let on_hold = ["add", "--hold", "0.1.2", "https://example.com", &signature];
    let list = releases::manage(&pool, &on_hold).await.unwrap();
    assert!(list.contains("0.1.2\theld"), "{list}");
    assert_eq!(offered(address, "0.1.0").await.as_deref(), Some("0.1.1"));
    releases::manage(&pool, &["resume", "0.1.2"]).await.unwrap();
    assert_eq!(offered(address, "0.1.0").await.as_deref(), Some("0.1.2"));
    // Whoever can only add on hold cannot change a version that is being offered.
    releases::manage(&pool, &on_hold).await.unwrap();
    assert_eq!(offered(address, "0.1.0").await.as_deref(), Some("0.1.1"));
}

#[sqlx::test(migrator = "backseat_api::MIGRATIONS")]
async fn downloads_the_newest_version_that_is_not_held(pool: PgPool) {
    let address = start(pool.clone()).await;
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .unwrap();
    let download = async || {
        let url = format!("http://{address}/download");
        let response = client.get(url).send().await.unwrap();
        let location = response.headers().get("location");
        location.map(|url| url.to_str().unwrap().to_owned())
    };
    assert_eq!(download().await, None);
    add(&pool, "0.1.1").await;
    add(&pool, "0.1.2").await;
    assert_eq!(
        download().await.as_deref(),
        Some("https://example.com/0.1.2.exe")
    );
    releases::manage(&pool, &["hold", "0.1.2"]).await.unwrap();
    assert_eq!(
        download().await.as_deref(),
        Some("https://example.com/0.1.1.exe")
    );
}

#[sqlx::test(migrator = "backseat_api::MIGRATIONS")]
async fn refuses_what_the_app_would_refuse(pool: PgPool) {
    let wrong = signature("0.1.1");
    for arguments in [
        &["add", "0.1.2", "https://example.com", &wrong][..],
        &["add", "0.1.2", "https://example.com", "abc"],
        &["add", "new", "https://example.com", &wrong],
        &["hold", "0.1.2"],
        &["remove", "0.1.2"],
    ] {
        assert!(
            releases::manage(&pool, arguments).await.is_err(),
            "{arguments:?}"
        );
    }
    assert_eq!(releases::manage(&pool, &[]).await.unwrap(), "");
}
