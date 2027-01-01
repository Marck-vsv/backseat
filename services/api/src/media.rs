use std::time::Duration;

use backseat_api_types::Media;
use livekit_token::{AccessToken, AccessTokenError, VideoGrants};
use uuid::Uuid;

/// Only needs to last until the connection: LiveKit refreshes the token of who is connected.
const TOKEN_TTL: Duration = Duration::from_secs(10 * 60);

#[derive(Clone)]
pub struct LiveKit {
    pub url: String,
    pub api_key: String,
    pub api_secret: String,
}

impl LiveKit {
    pub fn access(&self, room: Uuid, person: Uuid) -> Result<Media, AccessTokenError> {
        Ok(Media {
            url: self.url.clone(),
            watch_token: self.token(room, format!("{person}:watch"), false)?,
            publish_token: self.token(room, person.to_string(), true)?,
        })
    }

    fn token(
        &self,
        room: Uuid,
        identity: String,
        publish: bool,
    ) -> Result<String, AccessTokenError> {
        AccessToken::with_api_key(&self.api_key, &self.api_secret)
            .with_identity(&identity)
            .with_ttl(TOKEN_TTL)
            .with_grants(VideoGrants {
                room_join: true,
                room: room.to_string(),
                can_publish: Some(publish),
                can_subscribe: Some(!publish),
                can_publish_data: Some(false),
                // To say that the window being transmitted is minimized.
                can_update_own_metadata: Some(publish),
                ..Default::default()
            })
            .to_jwt()
    }
}
