use std::env;
use std::process::ExitCode;

use backseat_api::{Config, LiveKit, releases};
use sqlx::PgPool;
use tokio::net::TcpListener;
use uuid::Uuid;

#[tokio::main]
async fn main() -> ExitCode {
    let arguments: Vec<String> = env::args().skip(1).collect();
    let arguments: Vec<&str> = arguments.iter().map(String::as_str).collect();
    if arguments == ["openapi"] {
        println!("{}", backseat_api::openapi());
        return ExitCode::SUCCESS;
    }
    tracing_subscriber::fmt().init();
    let result = match arguments.as_slice() {
        ["release", arguments @ ..] => release(arguments).await,
        _ => tokio::select! {
            result = run() => result,
            () = stopped() => Ok(()),
        },
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            tracing::error!("{error}");
            ExitCode::FAILURE
        }
    }
}

fn required(name: &str) -> Result<String, String> {
    env::var(name).map_err(|_| format!("{name} is not set"))
}

async fn database() -> Result<PgPool, String> {
    PgPool::connect(&required("DATABASE_URL")?)
        .await
        .map_err(|e| format!("could not reach the database: {e}"))
}

async fn release(arguments: &[&str]) -> Result<(), String> {
    println!("{}", releases::manage(&database().await?, arguments).await?);
    Ok(())
}

async fn run() -> Result<(), String> {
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
    let pool = database().await?;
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
