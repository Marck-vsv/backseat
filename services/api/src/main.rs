use std::env;
use std::process::ExitCode;

use backseat_api::{Config, LiveKit};
use sqlx::PgPool;
use tokio::net::TcpListener;
use uuid::Uuid;

#[tokio::main]
async fn main() -> ExitCode {
    if env::args().nth(1).as_deref() == Some("openapi") {
        println!("{}", backseat_api::openapi());
        return ExitCode::SUCCESS;
    }
    tracing_subscriber::fmt().init();
    let result = tokio::select! {
        result = run() => result,
        () = stopped() => Ok(()),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            tracing::error!("{error}");
            ExitCode::FAILURE
        }
    }
}

async fn run() -> Result<(), String> {
    let required = |name| env::var(name).map_err(|_| format!("{name} is not set"));
    let livekit = LiveKit {
        url: required("LIVEKIT_URL")?,
        api_key: required("LIVEKIT_API_KEY")?,
        api_secret: required("LIVEKIT_API_SECRET")?,
    };
    livekit
        .access(Uuid::nil(), Uuid::nil())
        .map_err(|e| format!("invalid LiveKit key: {e}"))?;
    let config = Config {
        behind_proxy: env::var("BEHIND_PROXY").is_ok_and(|value| value == "true"),
        ..Config::new(livekit)
    };
    let pool = PgPool::connect(&required("DATABASE_URL")?)
        .await
        .map_err(|e| format!("could not reach the database: {e}"))?;
    let address = env::var("LISTEN").unwrap_or("127.0.0.1:8080".into());
    let listener = TcpListener::bind(&address)
        .await
        .map_err(|e| format!("could not listen on {address}: {e}"))?;
    tracing::info!("listening on {address}");
    backseat_api::serve(listener, pool, config).await
}

#[cfg(unix)]
async fn stopped() {
    use tokio::signal::unix::{SignalKind, signal};
    let mut terminate = signal(SignalKind::terminate()).expect("SIGTERM can be handled");
    tokio::select! {
        _ = terminate.recv() => {}
        _ = tokio::signal::ctrl_c() => {}
    }
}

#[cfg(not(unix))]
async fn stopped() {
    let _ = tokio::signal::ctrl_c().await;
}
