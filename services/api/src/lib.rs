mod code;
mod db;
mod http;
mod limit;
mod media;
pub mod monitoring;
pub mod releases;
mod rooms;
mod socket;

use std::net::SocketAddr;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use axum::Router;
use axum::extract::DefaultBodyLimit;
use axum::http::{HeaderValue, Method, header};
use axum::middleware;
use backseat_api_types::Media;
use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use sqlx::PgPool;
use tokio::net::TcpListener;
use tower_http::cors::CorsLayer;
use utoipa::OpenApi;
use utoipa_axum::{router::OpenApiRouter, routes};
use uuid::Uuid;

use limit::Limiter;
pub use media::LiveKit;
use rooms::Rooms;

pub static MIGRATIONS: sqlx::migrate::Migrator = sqlx::migrate!();

const MAX_MESSAGE_SIZE: usize = 4096;
/// Where the window of the Windows app lives. The web page has the same origin as the API.
const APP_ORIGIN: HeaderValue = HeaderValue::from_static("http://tauri.localhost");
const MINUTE: Duration = Duration::from_secs(60);

#[derive(Clone)]
pub struct Config {
    pub livekit: LiveKit,
    /// Where the administration of LiveKit answers, over HTTP. Only LiveKit knows who is
    /// transmitting, so without it the streams are not counted.
    pub livekit_api: Option<String>,
    /// Reads the client address from the last `X-Forwarded-For` entry. Only safe when a
    /// proxy that writes it is the only way in.
    pub behind_proxy: bool,
    /// How long someone can stay disconnected before leaving the room.
    pub grace: Duration,
    /// How long a room stays open with nobody inside.
    pub room_ttl: Duration,
    pub sweep_interval: Duration,
    pub count_interval: Duration,
}

impl Config {
    pub fn new(livekit: LiveKit) -> Self {
        Self {
            livekit,
            livekit_api: None,
            behind_proxy: false,
            grace: Duration::from_secs(20),
            room_ttl: 10 * MINUTE,
            sweep_interval: Duration::from_secs(1),
            count_interval: Duration::from_secs(10),
        }
    }
}

struct App {
    config: Config,
    pool: PgPool,
    state: Mutex<State>,
}

struct State {
    rooms: Rooms,
    wrong_codes: Limiter,
    new_rooms: Limiter,
}

impl App {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().expect("no panic while holding the lock")
    }

    fn media(&self, room: Uuid, person: Uuid) -> Media {
        let access = self.config.livekit.access(room, person);
        access.expect("the LiveKit key is checked on startup")
    }
}

#[derive(OpenApi)]
#[openapi(
    info(title = "Backseat API"),
    components(schemas(backseat_api_types::ClientMessage, backseat_api_types::ServerMessage))
)]
struct Documentation;

fn routes() -> OpenApiRouter<Arc<App>> {
    OpenApiRouter::with_openapi(Documentation::openapi())
        .routes(routes!(http::health))
        .routes(routes!(http::create_room))
        .routes(routes!(http::join_room))
        .routes(routes!(http::leave_room))
        .routes(routes!(http::renew_media))
        .routes(routes!(http::find_update))
        .routes(routes!(http::download))
        .routes(routes!(socket::connect))
}

pub fn openapi() -> String {
    let document = routes().to_openapi().to_pretty_json();
    document.expect("the document is always serializable")
}

pub async fn serve(listener: TcpListener, pool: PgPool, config: Config) -> Result<(), String> {
    MIGRATIONS.run(&pool).await.map_err(|e| e.to_string())?;
    let mut rooms = Rooms::default();
    for (id, code) in db::open_rooms(&pool).await.map_err(|e| e.to_string())? {
        rooms.open(id, code, Instant::now());
    }
    let app = Arc::new(App {
        config,
        pool,
        state: Mutex::new(State {
            rooms,
            wrong_codes: Limiter::new(10, MINUTE),
            new_rooms: Limiter::new(10, 10 * MINUTE),
        }),
    });
    let router: Router = routes()
        .layer(DefaultBodyLimit::max(MAX_MESSAGE_SIZE))
        .layer(
            CorsLayer::new()
                .allow_origin(APP_ORIGIN)
                .allow_methods([Method::POST])
                .allow_headers([header::CONTENT_TYPE]),
        )
        .layer(middleware::from_fn(monitoring::measure))
        .with_state(app.clone())
        .into();
    let service = router.into_make_service_with_connect_info::<SocketAddr>();
    tokio::select! {
        result = axum::serve(listener, service) => result.map_err(|e| e.to_string()),
        () = sweep(&app) => Ok(()),
        () = count_streams(&app.config) => Ok(()),
    }
}

async fn sweep(app: &App) {
    let mut interval = tokio::time::interval(app.config.sweep_interval);
    loop {
        interval.tick().await;
        let closed = {
            let now = Instant::now();
            let mut state = app.state();
            state.wrong_codes.sweep(now);
            state.new_rooms.sweep(now);
            let Config {
                grace, room_ttl, ..
            } = app.config;
            state.rooms.sweep(grace, room_ttl, now)
        };
        if !closed.is_empty()
            && let Err(error) = db::close_rooms(&app.pool, &closed).await
        {
            // The rooms close again after the next restart.
            tracing::error!(%error, "could not close rooms");
        }
    }
}

async fn count_streams(config: &Config) {
    let Some(address) = &config.livekit_api else {
        return std::future::pending().await;
    };
    let mut interval = tokio::time::interval(config.count_interval);
    let mut failing = false;
    loop {
        interval.tick().await;
        let count = config.livekit.count_streams(address).await;
        if let Err(error) = &count
            && !failing
        {
            tracing::warn!(%error, "could not count the streams");
        }
        failing = count.is_err();
        monitoring::streams(count.ok());
    }
}

fn encode(bytes: &[u8]) -> String {
    BASE64_STANDARD.encode(bytes)
}

fn decode(text: &str) -> Option<Vec<u8>> {
    BASE64_STANDARD.decode(text).ok()
}

fn is_public_key(text: &str) -> bool {
    decode(text).is_some_and(|bytes| backseat_e2ee::PublicKey::from_bytes(&bytes).is_ok())
}
