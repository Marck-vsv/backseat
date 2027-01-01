use std::time::Duration;

use backseat_api_types::Media;
use livekit_token::{AccessToken, AccessTokenError, VideoGrants};
use serde_json::{Value, json};
use uuid::Uuid;

/// Only needs to last until the connection: LiveKit refreshes the token of who is connected.
const TOKEN_TTL: Duration = Duration::from_secs(10 * 60);
const COUNT_TIMEOUT: Duration = Duration::from_secs(5);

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

    /// How many people are transmitting, in all rooms. Counting tracks would be wrong: there are
    /// two videos while someone changes the source.
    pub(crate) async fn count_streams(&self, address: &str) -> Result<u32, String> {
        let token = AccessToken::with_api_key(&self.api_key, &self.api_secret)
            .with_ttl(TOKEN_TTL)
            .with_grants(VideoGrants {
                room_list: true,
                ..Default::default()
            })
            .to_jwt()
            .map_err(|e| e.to_string())?;
        let request = async {
            let client = reqwest::Client::builder().timeout(COUNT_TIMEOUT).build()?;
            let url = format!("{address}/twirp/livekit.RoomService/ListRooms");
            let request = client.post(url).bearer_auth(token).json(&json!({}));
            let response = request.send().await?.error_for_status()?;
            response.json::<Value>().await
        };
        let answer = request.await.map_err(|e| e.to_string())?;
        let rooms = answer["rooms"].as_array().ok_or("unexpected answer")?;
        let publishers = rooms.iter().filter_map(|r| r["num_publishers"].as_u64());
        Ok(publishers.sum::<u64>() as u32)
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
