//! Publica o vídeo já codificado no LiveKit, com criptografia de ponta a ponta.

use livekit::e2ee::key_provider::{KeyDerivationAlgorithm, KeyProvider, KeyProviderOptions};
use livekit::e2ee::{E2eeOptions, EncryptionType};
use livekit::options::{TrackPublishOptions, VideoCodec, VideoEncoderBackend, VideoEncoding};
use livekit::prelude::*;
use livekit::webrtc::video_frame::{EncodedFrameType, EncodedVideoCodec, EncodedVideoFrame};
use livekit::webrtc::video_source::native::NativeVideoSource;
use livekit::webrtc::video_source::{RtcVideoSource, VideoResolution};

use crate::encoder::{Encoded, Settings};
use crate::server;

pub const IDENTITY: &str = "transmissor";

pub type MediaKey = [u8; 32];

pub fn random_key() -> MediaKey {
    let mut key = MediaKey::default();
    getrandom::fill(&mut key).expect("o Windows não forneceu números aleatórios");
    key
}

pub struct Publisher {
    room: Room,
    pub source: NativeVideoSource,
}

impl Publisher {
    pub async fn connect(settings: &Settings, key: &MediaKey) -> Result<Self, String> {
        let keys = KeyProvider::new(KeyProviderOptions {
            // A chave já é aleatória. O PBKDF2 existe para senhas digitadas.
            key_derivation_algorithm: KeyDerivationAlgorithm::HKDF,
            ..Default::default()
        });
        if !keys.set_key(&IDENTITY.to_string().into(), 0, key.to_vec()) {
            return Err("o LiveKit recusou a chave de mídia".into());
        }
        let mut options = RoomOptions::default();
        options.auto_subscribe = false;
        options.encryption = Some(E2eeOptions {
            encryption_type: EncryptionType::Gcm,
            key_provider: keys,
        });
        let token = server::token(IDENTITY, true)?;
        let (room, _events) = Room::connect(server::URL, &token, options)
            .await
            .map_err(|e| format!("ao entrar na sala: {e}"))?;

        let source = NativeVideoSource::new_encoded(resolution(settings));
        let track =
            LocalVideoTrack::create_video_track("tela", RtcVideoSource::Native(source.clone()));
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
        let publication = room
            .local_participant()
            .publish_track(LocalTrack::Video(track), options)
            .await
            .map_err(|e| format!("ao publicar o vídeo: {e}"))?;
        // Não existe modo sem criptografia: se ela não valeu, nada é transmitido.
        if publication.encryption_type() != EncryptionType::Gcm {
            return Err("o vídeo foi publicado sem criptografia".into());
        }
        Ok(Self { room, source })
    }

    pub async fn close(self) {
        let _ = self.room.close().await;
    }
}

fn resolution(settings: &Settings) -> VideoResolution {
    VideoResolution {
        width: settings.size.width,
        height: settings.size.height,
    }
}

/// Devolve `false` se o SDK descartou o quadro. `start_us` é o início da captura.
pub fn send(
    source: &NativeVideoSource,
    settings: &Settings,
    encoded: &Encoded,
    start_us: i64,
) -> bool {
    source.capture_encoded_frame(&EncodedVideoFrame {
        codec: EncodedVideoCodec::H264,
        payload: &encoded.data,
        timestamp_us: start_us + encoded.time / 10,
        frame_type: if encoded.key {
            EncodedFrameType::Key
        } else {
            EncodedFrameType::Delta
        },
        resolution: resolution(settings),
        frame_metadata: None,
    })
}
