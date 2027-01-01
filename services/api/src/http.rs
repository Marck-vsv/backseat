use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::time::Instant;

use axum::Json;
use axum::extract::rejection::JsonRejection;
use axum::extract::{ConnectInfo, Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use backseat_api_types::{
    Client, CreateRoom, ErrorBody, ErrorCode, JoinRoom, Joined, Media, Session, Update,
};
use semver::Version;
use uuid::Uuid;

use crate::monitoring::{self, Refusal};
use crate::{App, code, db, is_public_key, releases};

const MAX_NAME_LENGTH: usize = 32;

pub struct Failure(ErrorCode);

impl From<ErrorCode> for Failure {
    fn from(code: ErrorCode) -> Self {
        Self(code)
    }
}

impl From<JsonRejection> for Failure {
    fn from(_: JsonRejection) -> Self {
        Self(ErrorCode::RequestInvalid)
    }
}

impl IntoResponse for Failure {
    fn into_response(self) -> Response {
        let status = match self.0 {
            ErrorCode::RoomNotFound => StatusCode::NOT_FOUND,
            ErrorCode::RoomFull | ErrorCode::SessionReplaced => StatusCode::CONFLICT,
            ErrorCode::TooManyAttempts => StatusCode::TOO_MANY_REQUESTS,
            ErrorCode::SessionInvalid => StatusCode::UNAUTHORIZED,
            ErrorCode::Internal => StatusCode::INTERNAL_SERVER_ERROR,
            ErrorCode::RequestInvalid | ErrorCode::NameInvalid | ErrorCode::PublicKeyInvalid => {
                StatusCode::BAD_REQUEST
            }
        };
        (status, Json(ErrorBody { code: self.0 })).into_response()
    }
}

#[utoipa::path(get, path = "/health", responses((status = OK)))]
pub async fn health(State(app): State<Arc<App>>) -> StatusCode {
    match sqlx::query("SELECT 1").execute(&app.pool).await {
        Ok(_) => StatusCode::OK,
        Err(_) => StatusCode::SERVICE_UNAVAILABLE,
    }
}

/// Creates a room and joins it.
#[utoipa::path(
    post,
    path = "/rooms",
    request_body = CreateRoom,
    responses((status = OK, body = Joined), (status = "4XX", body = ErrorBody))
)]
pub async fn create_room(
    State(app): State<Arc<App>>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    body: Result<Json<CreateRoom>, JsonRejection>,
) -> Result<Json<Joined>, Failure> {
    let Json(CreateRoom { name, public_key }) = body?;
    let name = check(&name, &public_key)?;
    let address = client_address(&app, peer, &headers);
    {
        let (now, mut state) = (Instant::now(), app.state());
        if state.new_rooms.is_blocked(address, now) {
            monitoring::refused(Refusal::RateLimited);
            return Err(ErrorCode::TooManyAttempts.into());
        }
        state.new_rooms.hit(address, now);
    }
    let id = Uuid::new_v4();
    let code = loop {
        let code = code::generate();
        match db::create_room(&app.pool, id, &code).await {
            Ok(true) => break code,
            Ok(false) => {}
            Err(error) => {
                tracing::error!(%error, "could not create a room");
                return Err(ErrorCode::Internal.into());
            }
        }
    };
    let now = Instant::now();
    let rooms = &mut app.state().rooms;
    rooms.open(id, code.clone(), now);
    Ok(Json(rooms.join(
        &code,
        name,
        public_key,
        Client::App,
        now,
    )?))
}

/// Joins a room. The code goes in the body to stay out of access logs.
#[utoipa::path(
    post,
    path = "/rooms/join",
    request_body = JoinRoom,
    responses((status = OK, body = Joined), (status = "4XX", body = ErrorBody))
)]
pub async fn join_room(
    State(app): State<Arc<App>>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    body: Result<Json<JoinRoom>, JsonRejection>,
) -> Result<Json<Joined>, Failure> {
    let Json(JoinRoom {
        code,
        name,
        public_key,
        client,
    }) = body?;
    let name = check(&name, &public_key)?;
    let address = client_address(&app, peer, &headers);
    let (now, mut state) = (Instant::now(), app.state());
    if state.wrong_codes.is_blocked(address, now) {
        monitoring::refused(Refusal::RateLimited);
        return Err(ErrorCode::TooManyAttempts.into());
    }
    let joined = code::normalize(&code)
        .ok_or(ErrorCode::RoomNotFound)
        .and_then(|code| state.rooms.join(&code, name, public_key, client, now));
    if matches!(joined, Err(ErrorCode::RoomNotFound)) {
        state.wrong_codes.hit(address, now);
        monitoring::refused(Refusal::WrongCode);
    }
    Ok(Json(joined?))
}

/// Leaves right away. A dropped connection only counts as leaving after a while. It is not
/// a WebSocket message because browsers lose those while a page closes.
#[utoipa::path(
    post,
    path = "/rooms/leave",
    request_body = Session,
    responses((status = NO_CONTENT), (status = "4XX", body = ErrorBody))
)]
pub async fn leave_room(
    State(app): State<Arc<App>>,
    body: Result<Json<Session>, JsonRejection>,
) -> Result<StatusCode, Failure> {
    let Json(Session { session_token }) = body?;
    app.state().rooms.leave(&session_token, Instant::now());
    Ok(StatusCode::NO_CONTENT)
}

/// New LiveKit tokens for who is already in the room. The ones from `welcome` expire long
/// before most people decide to transmit.
#[utoipa::path(
    post,
    path = "/rooms/media",
    request_body = Session,
    responses((status = OK, body = Media), (status = "4XX", body = ErrorBody))
)]
pub async fn renew_media(
    State(app): State<Arc<App>>,
    body: Result<Json<Session>, JsonRejection>,
) -> Result<Json<Media>, Failure> {
    let Json(Session { session_token }) = body?;
    let place = app.state().rooms.place(&session_token);
    let (room, person) = place.ok_or(ErrorCode::SessionInvalid)?;
    Ok(Json(app.media(room, person)))
}

/// What the Windows app should install, given the version it has. Nothing most of the time.
#[utoipa::path(
    get,
    path = "/updates/{version}",
    params(("version" = String, Path, example = "0.1.0")),
    responses(
        (status = OK, body = Update),
        (status = NO_CONTENT),
        (status = "4XX", body = ErrorBody)
    )
)]
pub async fn find_update(
    State(app): State<Arc<App>>,
    Path(version): Path<String>,
) -> Result<Response, Failure> {
    let version = Version::parse(&version).map_err(|_| ErrorCode::RequestInvalid)?;
    match releases::newer_than(&app.pool, &version).await {
        Ok(Some(update)) => Ok(Json(update).into_response()),
        Ok(None) => Ok(StatusCode::NO_CONTENT.into_response()),
        Err(error) => {
            tracing::error!(%error, "could not look for updates");
            Err(ErrorCode::Internal.into())
        }
    }
}

/// The installer of the newest version, for whoever does not have the app.
#[utoipa::path(
    get,
    path = "/download",
    responses((status = TEMPORARY_REDIRECT), (status = NOT_FOUND))
)]
pub async fn download(State(app): State<Arc<App>>) -> Result<Response, Failure> {
    match releases::newer_than(&app.pool, &Version::new(0, 0, 0)).await {
        Ok(Some(update)) => Ok(Redirect::temporary(&update.url).into_response()),
        Ok(None) => Ok(StatusCode::NOT_FOUND.into_response()),
        Err(error) => {
            tracing::error!(%error, "could not look for the installer");
            Err(ErrorCode::Internal.into())
        }
    }
}

fn check(name: &str, public_key: &str) -> Result<String, ErrorCode> {
    let name = name.trim();
    let length = name.chars().count();
    if !(1..=MAX_NAME_LENGTH).contains(&length) || name.contains(char::is_control) {
        return Err(ErrorCode::NameInvalid);
    }
    if !is_public_key(public_key) {
        return Err(ErrorCode::PublicKeyInvalid);
    }
    Ok(name.into())
}

fn client_address(app: &App, peer: SocketAddr, headers: &HeaderMap) -> IpAddr {
    let forwarded = || {
        let header = headers.get_all("x-forwarded-for").iter().next_back()?;
        header
            .to_str()
            .ok()?
            .rsplit(',')
            .next()?
            .trim()
            .parse()
            .ok()
    };
    app.config
        .behind_proxy
        .then(forwarded)
        .flatten()
        .unwrap_or(peer.ip())
}
