//! The LiveKit side: one connection that only publishes, always encrypted.

use std::collections::HashMap;

use livekit::e2ee::key_provider::{KeyDerivationAlgorithm, KeyProvider, KeyProviderOptions};
use livekit::e2ee::{E2eeOptions, EncryptionType};
use livekit::options::{
    AudioEncoding, TrackPublishOptions, VideoCodec, VideoEncoderBackend, VideoEncoding,
};
use livekit::prelude::*;
use livekit::webrtc::audio_source::native::NativeAudioSource;
use livekit::webrtc::audio_source::{AudioSourceOptions, RtcAudioSource};
use livekit::webrtc::video_source::native::NativeVideoSource;
use livekit::webrtc::video_source::{RtcVideoSource, VideoResolution};
use tokio::sync::mpsc::UnboundedReceiver;

use backseat_capture::sound::mixer::SAMPLE_RATE;

use crate::Failure;
use crate::keys::Keys;
use crate::source::{Picture, Sound, Source};

const CHANNELS: u32 = 2;
/// The other side is `packages/room/src/media.ts`.
const AWAY: &str = "away";
/// Some programs describe themselves in a whole sentence.
const MAX_NAME: usize = 40;
/// Games and music, in stereo.
const SOUND_BITRATE: u64 = 128_000;

pub struct Publisher {
    room: Room,
    provider: KeyProvider,
    identity: ParticipantIdentity,
}

/// What one source of picture and sound feeds.
pub struct Tracks {
    pub video: NativeVideoSource,
    pub sound: Option<NativeAudioSource>,
    published: Vec<(TrackSid, LocalTrack)>,
}

impl Tracks {
    /// Nothing else of this sound goes out, while the picture is still there.
    pub fn silence(&self) {
        for (_, track) in &self.published {
            if let LocalTrack::Audio(track) = track {
                track.mute();
            }
        }
    }

    pub fn set_paused(&self, paused: bool) {
        for (_, track) in &self.published {
            if paused {
                track.mute();
            } else {
                track.unmute();
            }
        }
    }
}

impl Publisher {
    pub async fn connect(
        url: &str,
        token: &str,
        identity: String,
        keys: &Keys,
    ) -> Result<(Self, UnboundedReceiver<RoomEvent>), Failure> {
        let provider = KeyProvider::new(KeyProviderOptions {
            // The key is already random. PBKDF2 exists for typed passwords.
            key_derivation_algorithm: KeyDerivationAlgorithm::HKDF,
            ..Default::default()
        });
        let mut options = RoomOptions::default();
        options.auto_subscribe = false;
        options.encryption = Some(E2eeOptions {
            encryption_type: EncryptionType::Gcm,
            key_provider: provider.clone(),
        });
        let identity: ParticipantIdentity = identity.into();
        if !provider.set_key(&identity, keys.index(), keys.media_key()) {
            return Err(Failure::Encryption);
        }
        let connected = Room::connect(url, token, options).await;
        let (room, events) = connected.map_err(|_| Failure::Unreachable)?;
        let publisher = Self {
            room,
            provider,
            identity,
        };
        Ok((publisher, events))
    }

    /// Makes the current key available, without using it yet.
    pub fn add_key(&self, keys: &Keys) {
        self.provider
            .set_key(&self.identity, keys.index(), keys.media_key());
    }

    /// Encrypts with the current key from now on. Tracks start with the first of the ring, so
    /// this is also needed for each one that is published.
    pub fn use_key(&self, keys: &Keys) {
        for cryptor in self.room.e2ee_manager().frame_cryptors().values() {
            cryptor.set_key_index(keys.index());
        }
    }

    pub async fn publish(&self, source: &Source, keys: &Keys) -> Result<Tracks, Failure> {
        let settings = source.quality.settings();
        let video = NativeVideoSource::new_encoded(VideoResolution {
            width: settings.size.width,
            height: settings.size.height,
        });
        let mut tracks = Tracks {
            video: video.clone(),
            sound: None,
            published: Vec::new(),
        };
        // Whoever watches shows it as "Tela 1, 1080p a 60 fps", or with the program of a window.
        // The server can read this, so it never has the title of anything.
        let rate = settings.frame_rate;
        let name = match &source.picture {
            Picture::Screen { number, .. } => format!("screen:{number}:{rate}"),
            Picture::Window { name, .. } => {
                let name: String = name.chars().take(MAX_NAME).collect();
                format!("screen:0:{rate}:{name}")
            }
        };
        let track = LocalVideoTrack::create_video_track(&name, RtcVideoSource::Native(video));
        let options = TrackPublishOptions {
            video_codec: VideoCodec::H264,
            video_encoder: VideoEncoderBackend::PreEncoded,
            simulcast: false,
            source: TrackSource::Screenshare,
            video_encoding: Some(VideoEncoding {
                max_bitrate: settings.bitrate as u64,
                max_framerate: settings.frame_rate as f64,
            }),
            ..Default::default()
        };
        let mut wanted = vec![(LocalTrack::Video(track), options)];
        if source.sound != Sound::None {
            let sound =
                NativeAudioSource::new(AudioSourceOptions::default(), SAMPLE_RATE, CHANNELS, 0);
            tracks.sound = Some(sound.clone());
            let track = LocalAudioTrack::create_audio_track("sound", RtcAudioSource::Native(sound));
            let options = TrackPublishOptions {
                source: TrackSource::ScreenshareAudio,
                audio_encoding: Some(AudioEncoding {
                    max_bitrate: SOUND_BITRATE,
                }),
                dtx: false,
                ..Default::default()
            };
            // Whoever watches decides if there is sound when the picture shows up.
            wanted.insert(0, (LocalTrack::Audio(track), options));
        }
        for (track, options) in wanted {
            let me = self.room.local_participant();
            let published = me.publish_track(track.clone(), options).await;
            let failure = match published {
                Ok(publication) => {
                    tracks.published.push((publication.sid(), track));
                    // There is no unencrypted mode.
                    match publication.encryption_type() {
                        EncryptionType::Gcm => continue,
                        _ => Failure::Encryption,
                    }
                }
                Err(_) => Failure::Unreachable,
            };
            self.unpublish(tracks).await;
            return Err(failure);
        }
        self.use_key(keys);
        Ok(tracks)
    }

    pub async fn unpublish(&self, tracks: Tracks) {
        for (_, track) in &tracks.published {
            // A reconnection gives tracks another id.
            let _ = self
                .room
                .local_participant()
                .unpublish_track(&track.sid())
                .await;
        }
    }

    /// Tells friends that the window is minimized or closed. Without this they only see it still,
    /// so a failure changes nothing else.
    pub async fn set_away(&self, away: bool) {
        // An empty value removes the attribute.
        let value = if away { "1" } else { "" };
        let attributes = HashMap::from([(AWAY.to_owned(), value.to_owned())]);
        let _ = self
            .room
            .local_participant()
            .set_attributes(attributes)
            .await;
    }

    pub async fn close(self) {
        let _ = self.room.close().await;
    }
}
