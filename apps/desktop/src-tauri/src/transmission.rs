//! A transmission from start to end. One task owns everything, so nothing needs a lock.

use std::pin::Pin;
use std::time::Duration;

use backseat_api_types::{ClientMessage, Person};
use livekit::RoomEvent;
use serde::{Deserialize, Serialize};
use tokio::sync::{mpsc, oneshot};
use tokio::task::block_in_place;
use tokio::time::{Sleep, sleep};
use uuid::Uuid;

use crate::Failure;
use crate::capture::{Capture, Signal};
use crate::keys::Keys;
use crate::publish::{Publisher, Tracks};
use crate::source::{Sound, Source};

/// Time for the envelopes to arrive before the new key is used.
const ROTATION_DELAY: Duration = Duration::from_millis(500);
/// After a change, the old source stays this long, for friends to have the new one on the screen
/// before it goes away. On the same PC they need about 0.3 s.
const OVERLAP: Duration = Duration::from_secs(1);

/// Where to transmit, and as whom.
#[derive(Deserialize)]
pub struct Place {
    room_id: Uuid,
    person_id: Uuid,
    url: String,
    publish_token: String,
}

#[derive(Clone, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Event {
    /// For the API, through the connection that the window already has.
    Envelope {
        message: ClientMessage,
    },
    Paused {
        paused: bool,
    },
    /// The window is minimized or closed, or came back.
    Away {
        away: bool,
    },
    /// Part of the sound is missing. The transmission goes on.
    SoundFailed,
    /// Over, without being asked to.
    Ended {
        failure: Failure,
    },
}

enum Command {
    People { people: Vec<Person>, resend: bool },
    Change(Source, oneshot::Sender<Result<(), Failure>>),
    Pause(Option<bool>),
    Stop,
}

/// Stops when dropped.
pub struct Transmission {
    commands: mpsc::UnboundedSender<Command>,
}

/// What was on the air before the last change.
struct Leaving {
    tracks: Tracks,
    /// Dropped with the tracks. Absent if it was paused.
    _capture: Option<Capture>,
    end: Pin<Box<Sleep>>,
}

struct Live<E> {
    publisher: Publisher,
    keys: Keys,
    source: Source,
    tracks: Tracks,
    /// Absent while paused: nothing is captured then.
    capture: Option<Capture>,
    leaving: Option<Leaving>,
    /// Which capture it is. What an older one still tells is ignored.
    turn: u64,
    away: bool,
    signals: mpsc::UnboundedSender<(u64, Signal)>,
    emit: E,
}

impl Transmission {
    pub async fn start(
        place: Place,
        people: Vec<Person>,
        source: Source,
        paused: bool,
        emit: impl Fn(Event) + Send + 'static,
    ) -> Result<Self, Failure> {
        let mut keys = Keys::new(place.room_id, place.person_id);
        let identity = place.person_id.to_string();
        let connecting = Publisher::connect(&place.url, &place.publish_token, identity, &keys);
        let (publisher, events) = connecting.await?;
        for message in keys.update(people, false).envelopes {
            emit(Event::Envelope { message });
        }
        let tracks = match publisher.publish(&source, &keys).await {
            Ok(tracks) => tracks,
            Err(failure) => {
                publisher.close().await;
                return Err(failure);
            }
        };
        let (signals, told) = mpsc::unbounded_channel();
        let mut live = Live {
            publisher,
            keys,
            source,
            tracks,
            capture: None,
            leaving: None,
            turn: 0,
            away: false,
            signals,
            emit,
        };
        if paused {
            live.tracks.set_paused(true);
        } else if let Err(failure) = live.capture() {
            live.publisher.close().await;
            return Err(failure);
        }
        let (commands, inbox) = mpsc::unbounded_channel();
        tokio::spawn(async move {
            let failure = live.run(inbox, events, told).await;
            block_in_place(|| (live.capture, live.leaving) = (None, None));
            if let Some(failure) = failure {
                (live.emit)(Event::Ended { failure });
            }
            live.publisher.close().await;
        });
        Ok(Self { commands })
    }

    /// False once it ended by itself.
    pub fn is_live(&self) -> bool {
        !self.commands.is_closed()
    }

    /// `resend` is for when envelopes may have been lost.
    pub fn set_people(&self, people: Vec<Person>, resend: bool) {
        let _ = self.commands.send(Command::People { people, resend });
    }

    pub fn change(&self, source: Source) -> impl Future<Output = Result<(), Failure>> + use<> {
        let (answer, answered) = oneshot::channel();
        let _ = self.commands.send(Command::Change(source, answer));
        async { answered.await.unwrap_or(Err(Failure::Internal)) }
    }

    /// `None` switches between the two. Says if there was still something to pause.
    pub fn pause(&self, paused: Option<bool>) -> bool {
        self.commands.send(Command::Pause(paused)).is_ok()
    }
}

impl Drop for Transmission {
    fn drop(&mut self) {
        let _ = self.commands.send(Command::Stop);
    }
}

impl<E: Fn(Event)> Live<E> {
    /// Returns why it ended, or nothing if it was asked to.
    async fn run(
        &mut self,
        mut commands: mpsc::UnboundedReceiver<Command>,
        mut events: mpsc::UnboundedReceiver<RoomEvent>,
        mut signals: mpsc::UnboundedReceiver<(u64, Signal)>,
    ) -> Option<Failure> {
        let mut rotation: Option<Pin<Box<Sleep>>> = None;
        loop {
            tokio::select! {
                command = commands.recv() => match command {
                    None | Some(Command::Stop) => return None,
                    Some(Command::People { people, resend }) => {
                        let update = self.keys.update(people, resend);
                        for message in update.envelopes {
                            (self.emit)(Event::Envelope { message });
                        }
                        if update.rotated {
                            self.publisher.add_key(&self.keys);
                            rotation = Some(Box::pin(sleep(ROTATION_DELAY)));
                        }
                    }
                    Some(Command::Change(source, answer)) => {
                        let _ = answer.send(self.change(source).await);
                    }
                    Some(Command::Pause(paused)) => {
                        let paused = paused.unwrap_or(self.capture.is_some());
                        if let Err(failure) = self.pause(paused).await {
                            return Some(failure);
                        }
                    }
                },
                () = async { rotation.as_mut().expect("checked below").await }, if rotation.is_some() => {
                    rotation = None;
                    self.publisher.use_key(&self.keys);
                }
                () = async { self.leaving.as_mut().expect("checked below").end.as_mut().await }, if self.leaving.is_some() => {
                    self.leave().await;
                }
                event = events.recv() => match event {
                    None | Some(RoomEvent::Disconnected { .. }) => return Some(Failure::Unreachable),
                    // These come with new encryptors, set to the first key of the ring.
                    Some(RoomEvent::LocalTrackRepublished { .. }) => {
                        self.publisher.use_key(&self.keys);
                    }
                    Some(RoomEvent::Reconnected) => {
                        self.publisher.use_key(&self.keys);
                        if self.away {
                            self.publisher.set_away(true).await;
                        }
                    }
                    Some(_) => {}
                },
                Some((turn, signal)) = signals.recv() => match signal {
                    _ if turn != self.turn => {}
                    Signal::Away(away) => {
                        if std::mem::replace(&mut self.away, away) != away {
                            (self.emit)(Event::Away { away });
                            self.publisher.set_away(away).await;
                        }
                    }
                    Signal::Failed(Failure::Sound) => (self.emit)(Event::SoundFailed),
                    Signal::Failed(failure) => return Some(failure),
                },
            }
        }
    }

    fn capture(&mut self) -> Result<(), Failure> {
        let (signals, turn) = (self.signals.clone(), self.turn + 1);
        let tell = move |signal| {
            let _ = signals.send((turn, signal));
        };
        let capture = block_in_place(|| Capture::start(&self.source, &self.tracks, tell))?;
        self.capture = Some(capture);
        self.turn = turn;
        Ok(())
    }

    /// Ends what is left of the source from before.
    async fn leave(&mut self) {
        if let Some(Leaving {
            tracks, _capture, ..
        }) = self.leaving.take()
        {
            block_in_place(|| drop(_capture));
            self.publisher.unpublish(tracks).await;
        }
    }

    async fn pause(&mut self, paused: bool) -> Result<(), Failure> {
        if paused == self.capture.is_none() {
            return Ok(());
        }
        if paused {
            self.leave().await;
            block_in_place(|| self.capture = None);
        } else {
            self.capture()?;
        }
        self.tracks.set_paused(paused);
        (self.emit)(Event::Paused { paused });
        Ok(())
    }

    /// The new source comes in before the old one leaves, so that nobody sees it end. If it
    /// does not work, the old one stays.
    async fn change(&mut self, source: Source) -> Result<(), Failure> {
        self.leave().await;
        let tracks = self.publisher.publish(&source, &self.keys).await?;
        let was_paused = self.capture.is_none();
        let old = (
            std::mem::replace(&mut self.source, source),
            std::mem::replace(&mut self.tracks, tracks),
            self.capture.take(),
        );
        if let Err(failure) = self.capture() {
            self.source = old.0;
            let failed = std::mem::replace(&mut self.tracks, old.1);
            self.capture = old.2;
            self.publisher.unpublish(failed).await;
            return Err(failure);
        }
        if self.source.sound == Sound::None {
            old.1.silence();
        }
        self.leaving = Some(Leaving {
            tracks: old.1,
            _capture: old.2,
            end: Box::pin(sleep(OVERLAP)),
        });
        if was_paused {
            (self.emit)(Event::Paused { paused: false });
        }
        Ok(())
    }
}
