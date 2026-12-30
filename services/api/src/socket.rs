use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::extract::State;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::response::Response;
use backseat_api_types::{ClientMessage, ErrorCode, ServerMessage};
use tokio::sync::mpsc;
use tokio::time::timeout;

use crate::rooms::{Connection, QUEUE_SIZE};
use crate::{App, MAX_MESSAGE_SIZE, decode, is_public_key};

const HELLO_TIMEOUT: Duration = Duration::from_secs(10);
const SEND_TIMEOUT: Duration = Duration::from_secs(10);
const PING_INTERVAL: Duration = Duration::from_secs(10);
/// Browsers answer pings by themselves, so silence means a dead connection.
const MAX_SILENCE: Duration = Duration::from_secs(25);

/// Presence and envelopes. Send `ClientMessage`, receive `ServerMessage`, both as JSON text.
#[utoipa::path(get, path = "/session", responses((status = SWITCHING_PROTOCOLS)))]
pub async fn connect(State(app): State<Arc<App>>, upgrade: WebSocketUpgrade) -> Response {
    upgrade
        .max_message_size(MAX_MESSAGE_SIZE)
        .on_upgrade(async move |mut socket| {
            if let Err(code) = session(&app, &mut socket).await {
                send(&mut socket, &ServerMessage::Error { code }).await;
            }
            let _ = timeout(SEND_TIMEOUT, socket.send(Message::Close(None))).await;
        })
}

async fn session(app: &App, socket: &mut WebSocket) -> Result<(), ErrorCode> {
    // The token comes in a message because browsers cannot set headers on a WebSocket, and
    // the address would end up in access logs.
    let hello = timeout(HELLO_TIMEOUT, socket.recv()).await;
    let Ok(Some(Ok(Message::Text(text)))) = hello else {
        return Err(ErrorCode::SessionInvalid);
    };
    let Ok(ClientMessage::Hello { session_token }) = serde_json::from_str(&text) else {
        return Err(ErrorCode::SessionInvalid);
    };
    let (outbox, inbox) = mpsc::channel(QUEUE_SIZE);
    let connection = {
        let media = |room, person| {
            let access = app.config.livekit.access(room, person);
            access.expect("the LiveKit key is checked on startup")
        };
        let rooms = &mut app.state().rooms;
        rooms.connect(&session_token, outbox, media, Instant::now())
    }
    .ok_or(ErrorCode::SessionInvalid)?;
    let result = relay(app, socket, connection, inbox).await;
    app.state().rooms.disconnect(connection, Instant::now());
    result
}

async fn relay(
    app: &App,
    socket: &mut WebSocket,
    connection: Connection,
    mut inbox: mpsc::Receiver<ServerMessage>,
) -> Result<(), ErrorCode> {
    let mut ping = tokio::time::interval(PING_INTERVAL);
    let mut last_seen = Instant::now();
    loop {
        tokio::select! {
            message = inbox.recv() => {
                let Some(message) = message else { return Ok(()) };
                if !send(socket, &message).await {
                    return Ok(());
                }
            }
            message = socket.recv() => {
                let Some(Ok(message)) = message else { return Ok(()) };
                last_seen = Instant::now();
                match message {
                    Message::Text(text) => {
                        if !receive(app, connection, &text)? {
                            return Ok(());
                        }
                    }
                    Message::Binary(_) => return Err(ErrorCode::RequestInvalid),
                    Message::Ping(_) | Message::Pong(_) => {}
                    Message::Close(_) => return Ok(()),
                }
            }
            _ = ping.tick() => {
                let ping = socket.send(Message::Ping(Default::default()));
                if last_seen.elapsed() > MAX_SILENCE || !matches!(timeout(SEND_TIMEOUT, ping).await, Ok(Ok(()))) {
                    return Ok(());
                }
            }
        }
    }
}

/// Returns false when the person left.
fn receive(app: &App, connection: Connection, text: &str) -> Result<bool, ErrorCode> {
    let now = Instant::now();
    match serde_json::from_str(text).map_err(|_| ErrorCode::RequestInvalid)? {
        ClientMessage::Hello { .. } => Err(ErrorCode::RequestInvalid),
        ClientMessage::Envelope {
            to,
            sender_key,
            envelope,
        } => {
            let size = decode(&envelope).map(|bytes| bytes.len());
            if size != Some(backseat_e2ee::ENVELOPE_SIZE) || !is_public_key(&sender_key) {
                return Err(ErrorCode::RequestInvalid);
            }
            let rooms = &mut app.state().rooms;
            rooms.relay(connection, to, sender_key, envelope, now);
            Ok(true)
        }
        ClientMessage::Leave => {
            app.state().rooms.leave(connection, now);
            Ok(false)
        }
    }
}

async fn send(socket: &mut WebSocket, message: &ServerMessage) -> bool {
    let text = serde_json::to_string(message).expect("messages are always serializable");
    let sending = socket.send(Message::Text(text.into()));
    matches!(timeout(SEND_TIMEOUT, sending).await, Ok(Ok(())))
}
