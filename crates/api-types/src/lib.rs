//! API contract, shared by the server and the desktop app. TypeScript types are generated
//! from it into `packages/api-types`.

use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct CreateRoom {
    pub name: String,
    /// Key that opens envelopes for this person: uncompressed P-256 point, in base64.
    pub public_key: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct JoinRoom {
    /// Room code. Case, hyphen and spaces do not matter.
    #[schema(example = "K7M2-QP9X")]
    pub code: String,
    pub name: String,
    /// Key that opens envelopes for this person: uncompressed P-256 point, in base64.
    pub public_key: String,
    pub client: Client,
}

/// What someone is using. Only the app creates rooms.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum Client {
    App,
    Browser,
}

/// Says who is asking, for requests made from inside a room.
#[derive(Clone, Serialize, Deserialize, ToSchema)]
pub struct Session {
    pub session_token: String,
}

#[derive(Clone, Serialize, Deserialize, ToSchema)]
pub struct Joined {
    /// Goes into the envelope context. Codes can be reused, this never is.
    pub room_id: Uuid,
    pub person_id: Uuid,
    pub code: String,
    /// Secret that authenticates the WebSocket.
    pub session_token: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct Person {
    pub id: Uuid,
    pub name: String,
    pub public_key: String,
    pub client: Client,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct ReceivedEnvelope {
    /// Filled by the server from the session, never by who sent it.
    pub from: Uuid,
    /// Key pair of one transmission. It is not the `public_key` of the person.
    pub sender_key: String,
    pub envelope: String,
}

/// LiveKit access. The tokens are short-lived: use them right away, and ask for others later.
#[derive(Clone, Serialize, Deserialize, ToSchema)]
pub struct Media {
    pub url: String,
    /// Can only subscribe. Its LiveKit identity is `<person_id>:watch`.
    pub watch_token: String,
    /// Can only publish. Its LiveKit identity is the `person_id`.
    pub publish_token: String,
}

/// The version that an app should install.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct Update {
    pub version: String,
    pub url: String,
    /// Content of the `.sig` file that comes with the installer.
    pub signature: String,
}

#[derive(Clone, Serialize, Deserialize, ToSchema)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ClientMessage {
    /// Must be the first message.
    Hello { session_token: String },
    Envelope {
        to: Uuid,
        sender_key: String,
        envelope: String,
    },
}

#[derive(Clone, Serialize, Deserialize, ToSchema)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ServerMessage {
    /// Current state, sent on every connection. Envelopes may repeat after a reconnection:
    /// ignore the ones refused as `envelope_stale`.
    Welcome {
        people: Vec<Person>,
        envelopes: Vec<ReceivedEnvelope>,
        media: Media,
    },
    PersonJoined {
        person: Person,
    },
    /// Whoever is transmitting must rotate the media key.
    PersonLeft {
        person_id: Uuid,
    },
    Envelope(ReceivedEnvelope),
    /// The server closes the connection after it.
    Error {
        code: ErrorCode,
    },
}

/// Codes that the interface translates.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    RequestInvalid,
    NameInvalid,
    PublicKeyInvalid,
    RoomNotFound,
    RoomFull,
    TooManyAttempts,
    SessionInvalid,
    /// The same person connected again somewhere else.
    SessionReplaced,
    Internal,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, ToSchema)]
pub struct ErrorBody {
    pub code: ErrorCode,
}
