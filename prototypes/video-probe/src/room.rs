//! Transmits to a real room of the API, to test who watches before the desktop app exists.

use std::borrow::Cow;
use std::f32::consts::TAU;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use backseat_api_types::{Client, ClientMessage, CreateRoom, JoinRoom, Joined, Media, Person, ServerMessage};
use backseat_e2ee::{Device, PublicKey, Sender};
use base64::Engine;
use base64::prelude::BASE64_STANDARD as BASE64;
use futures_util::{SinkExt, StreamExt};
use livekit::e2ee::EncryptionType;
use livekit::e2ee::key_provider::KeyProvider;
use livekit::options::TrackPublishOptions;
use livekit::prelude::*;
use livekit::webrtc::audio_frame::AudioFrame;
use livekit::webrtc::audio_source::native::NativeAudioSource;
use livekit::webrtc::audio_source::{AudioSourceOptions, RtcAudioSource};
use tokio::net::TcpStream;
use tokio::runtime::Runtime;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream, connect_async};

use crate::publish::{self, Access, Publisher};
use crate::transmit::{Input, MIN_BITRATE};
use backseat_capture::screen::encoder::{Encoder, Settings};
use backseat_capture::screen::gpu::{Adapter, Converter, Gpu};

const KEY_RING_SIZE: u32 = 16;
/// Time for the envelopes to arrive before the new key is used.
const ROTATION_DELAY: Duration = Duration::from_millis(500);
const SAMPLE_RATE: u32 = 48_000;
const CHANNELS: u32 = 2;

type Socket = WebSocketStream<MaybeTlsStream<TcpStream>>;

pub struct Entry<'a> {
    pub api: &'a str,
    pub web: &'a str,
    pub name: &'a str,
    /// Of a room that already exists. Without it, a new one is created.
    pub code: Option<String>,
}

pub fn run(
    entry: Entry,
    adapter: &Adapter,
    input: Input,
    settings: Settings,
    duration: Duration,
) -> Result<(), String> {
    let failed = |e: windows::core::Error| e.to_string();
    let runtime = Runtime::new().map_err(|e| e.to_string())?;
    let (joined, mut socket) = runtime.block_on(enter(&entry))?;
    let (people, media) = runtime.block_on(welcome(&mut socket))?;
    let me = joined.person_id.to_string();
    let sender = Sender::new(joined.room_id.to_string(), &me);
    let publisher = runtime.block_on(async {
        let access = Access {
            url: &media.url,
            token: &media.publish_token,
            identity: &me,
            key: sender.media_key().as_bytes(),
            key_index: key_index(&sender),
        };
        let publisher = Publisher::connect(&settings, &access).await?;
        let sound = publish_sound(&publisher.room).await?;
        publish::use_key(&publisher.room, access.key_index);
        tokio::spawn(beep(sound));
        Ok::<_, String>(publisher)
    })?;
    println!("VOCÊ ESTÁ TRANSMITINDO. Sala {}", joined.code);
    println!("Assista em {}/join/{}", entry.web, joined.code);
    let presence = Presence {
        socket,
        sender,
        people,
        identity: me.into(),
        keys: publisher.keys.clone(),
    };

    let gpu = Gpu::new(adapter).map_err(failed)?;
    let (mut source, size) = input.open(&gpu, settings.size).map_err(failed)?;
    let mut converter = Converter::new(&gpu, size, settings.size).map_err(failed)?;
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    let start_us = now.map_err(|e| e.to_string())?.as_micros() as i64;
    let settings = std::sync::Arc::new(settings);
    let mut encoder = Encoder::start(&gpu, adapter, &settings, {
        let (video, settings) = (publisher.source.clone(), settings.clone());
        move |encoded| {
            publish::send(&video, &settings, &encoded, start_us);
        }
    })?;

    let Publisher {
        room,
        source: video,
        ..
    } = publisher;
    let room = std::sync::Arc::new(room);
    let presence = runtime.spawn(presence.keep(room.clone()));
    let start = Instant::now();
    let frame = Duration::from_secs(1) / settings.frame_rate;
    let mut image = None;
    for tick in 0.. {
        let due = start + frame * tick;
        std::thread::sleep(due.saturating_duration_since(Instant::now()));
        if start.elapsed() >= duration || presence.is_finished() {
            break;
        }
        if let Some(new) = source
            .latest(|image, size| converter.convert(image, size))
            .map_err(failed)?
        {
            image = Some(new);
        }
        if video.take_keyframe_request() {
            encoder.request_key().map_err(failed)?;
        }
        if let Some(target) = video.take_rate_control_request() {
            let target = target.target_bitrate_bps.min(settings.bitrate as u64) as u32;
            encoder
                .set_bitrate(target.max(MIN_BITRATE))
                .map_err(failed)?;
        }
        if let Some(image) = &image {
            let time = start.elapsed().as_nanos() as i64 / 100;
            encoder.encode(image, time).map_err(failed)?;
        }
    }
    encoder.finish()?;
    let result = if presence.is_finished() {
        runtime.block_on(presence).map_err(|e| e.to_string())?
    } else {
        presence.abort();
        Ok(())
    };
    let _ = runtime.block_on(room.close());
    result
}

async fn enter(entry: &Entry<'_>) -> Result<(Joined, Socket), String> {
    let api = entry.api;
    let name = entry.name.to_string();
    // Nobody sends envelopes to who only transmits, but the API asks everyone for a key.
    let public_key = BASE64.encode(Device::generate().public_key().as_bytes());
    let http = reqwest::Client::new();
    let request = match entry.code.clone() {
        Some(code) => http.post(format!("{api}/rooms/join")).json(&JoinRoom {
            code,
            name,
            public_key,
            client: Client::App,
        }),
        None => http
            .post(format!("{api}/rooms"))
            .json(&CreateRoom { name, public_key }),
    };
    let response = request
        .send()
        .await
        .map_err(|e| format!("ao falar com a API: {e}"))?;
    if !response.status().is_success() {
        return Err(format!("a API recusou a sala: {}", response.status()));
    }
    let joined: Joined = response.json().await.map_err(|e| e.to_string())?;
    let address = format!("{}/session", api.replacen("http", "ws", 1));
    let (mut socket, _) = connect_async(address).await.map_err(|e| e.to_string())?;
    let session_token = joined.session_token.clone();
    send(&mut socket, &ClientMessage::Hello { session_token }).await?;
    Ok((joined, socket))
}

async fn welcome(socket: &mut Socket) -> Result<(Vec<Person>, Media), String> {
    match receive(socket).await? {
        ServerMessage::Welcome { people, media, .. } => Ok((people, media)),
        _ => Err("a API não aceitou a sessão".into()),
    }
}

async fn send(socket: &mut Socket, message: &ClientMessage) -> Result<(), String> {
    let text = serde_json::to_string(message).map_err(|e| e.to_string())?;
    let sent = socket.send(Message::text(text)).await;
    sent.map_err(|e| e.to_string())
}

async fn receive(socket: &mut Socket) -> Result<ServerMessage, String> {
    loop {
        match socket.next().await {
            Some(Ok(Message::Text(text))) => {
                return serde_json::from_str(&text).map_err(|e| e.to_string());
            }
            Some(Ok(Message::Ping(_) | Message::Pong(_))) => {}
            _ => return Err("a API fechou a conexão".into()),
        }
    }
}

fn key_index(sender: &Sender) -> i32 {
    (sender.generation() % KEY_RING_SIZE) as i32
}

struct Presence {
    socket: Socket,
    sender: Sender,
    people: Vec<Person>,
    identity: ParticipantIdentity,
    keys: KeyProvider,
}

impl Presence {
    /// Sends the key to whoever comes, and changes it when someone leaves.
    async fn keep(mut self, room: std::sync::Arc<Room>) -> Result<(), String> {
        for person in self.people.clone() {
            self.send_key(&person).await?;
        }
        loop {
            match receive(&mut self.socket).await? {
                ServerMessage::PersonJoined { person } => {
                    println!("  {} entrou", person.name);
                    self.send_key(&person).await?;
                    self.people.push(person);
                }
                ServerMessage::PersonLeft { person_id } => {
                    self.people.retain(|person| person.id != person_id);
                    self.sender.rotate();
                    let index = key_index(&self.sender);
                    let key = self.sender.media_key().as_bytes().to_vec();
                    self.keys.set_key(&self.identity, index, key);
                    for person in self.people.clone() {
                        self.send_key(&person).await?;
                    }
                    tokio::time::sleep(ROTATION_DELAY).await;
                    publish::use_key(&room, index);
                    let generation = self.sender.generation();
                    println!("  alguém saiu, e a chave mudou para a {generation}");
                }
                ServerMessage::Error { code } => return Err(format!("a API encerrou: {code:?}")),
                ServerMessage::Welcome { .. } | ServerMessage::Envelope(_) => {}
            }
        }
    }

    async fn send_key(&mut self, person: &Person) -> Result<(), String> {
        let id = person.id.to_string();
        if id == self.identity.as_str() {
            return Ok(());
        }
        let key = BASE64
            .decode(&person.public_key)
            .map_err(|e| e.to_string())?;
        let key = PublicKey::from_bytes(&key).map_err(|e| e.to_string())?;
        let message = ClientMessage::Envelope {
            to: person.id,
            sender_key: BASE64.encode(self.sender.public_key().as_bytes()),
            envelope: BASE64.encode(self.sender.seal_for(&id, &key)),
        };
        send(&mut self.socket, &message).await
    }
}

async fn publish_sound(room: &Room) -> Result<NativeAudioSource, String> {
    let source = NativeAudioSource::new(AudioSourceOptions::default(), SAMPLE_RATE, CHANNELS, 100);
    let track = LocalAudioTrack::create_audio_track("som", RtcAudioSource::Native(source.clone()));
    let options = TrackPublishOptions {
        source: TrackSource::ScreenshareAudio,
        ..Default::default()
    };
    let publication = room
        .local_participant()
        .publish_track(LocalTrack::Audio(track), options)
        .await
        .map_err(|e| format!("ao publicar o som: {e}"))?;
    if publication.encryption_type() != EncryptionType::Gcm {
        return Err("o som foi publicado sem criptografia".into());
    }
    Ok(source)
}

/// A soft beep at the start of every second.
async fn beep(source: NativeAudioSource) {
    const BLOCK: u32 = SAMPLE_RATE / 100;
    const LENGTH: f32 = 0.25;
    for block in 0u32.. {
        let samples = (0..BLOCK).flat_map(|at| {
            let time = ((block % 100) * BLOCK + at) as f32 / SAMPLE_RATE as f32;
            let loudness = 0.1 * (1.0 - time / LENGTH).max(0.0);
            let sample = (loudness * (TAU * 440.0 * time).sin() * i16::MAX as f32) as i16;
            [sample; CHANNELS as usize]
        });
        let frame = AudioFrame {
            data: Cow::Owned(samples.collect()),
            sample_rate: SAMPLE_RATE,
            num_channels: CHANNELS,
            samples_per_channel: BLOCK,
        };
        if source.capture_frame(&frame).await.is_err() {
            return;
        }
    }
}
