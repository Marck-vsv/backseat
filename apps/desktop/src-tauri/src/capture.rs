//! The threads that take picture and sound from Windows and hand them to LiveKit.

use std::borrow::Cow;
use std::ops::ControlFlow;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, OnceLock, mpsc};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use backseat_capture::screen::encoder::{Encoded, Encoder, Settings};
use backseat_capture::screen::gpu::{Adapter, Converter, Gpu};
use backseat_capture::screen::source::ScreenCapture;
use backseat_capture::screen::{self, adapter_for, encoding_adapters, indicator};
use backseat_capture::sound::mixer::SAMPLE_RATE;
use backseat_capture::sound::recorder::{self, Event};
use backseat_capture::sound::selection::Rules;
use backseat_capture::sound::{init_com, mixer::Frame};
use futures_util::FutureExt;
use livekit::webrtc::audio_frame::AudioFrame;
use livekit::webrtc::audio_source::native::NativeAudioSource;
use livekit::webrtc::video_frame::{EncodedFrameType, EncodedVideoCodec, EncodedVideoFrame};
use livekit::webrtc::video_source::VideoResolution;
use livekit::webrtc::video_source::native::NativeVideoSource;

use crate::Failure;
use crate::publish::Tracks;
use crate::source::{Picture, Source};

/// WebRTC only asks for less than this when the network has almost stopped.
const MIN_BITRATE: u32 = 300_000;
/// The graphics driver can restart by itself. After this many tries it is not coming back.
const MAX_RESTARTS: u32 = 5;
const RESTART_DELAY: Duration = Duration::from_millis(500);
/// Without a new image for this long, the capture is started again. It doubles while the screen
/// is still, up to the second value.
const SILENCE: [Duration; 2] = [Duration::from_secs(3), Duration::from_secs(30)];
/// Windows gives sound in packets of 10 ms. Waiting more would make it late for the picture.
const SOUND_HOLD_BACK: Duration = Duration::from_millis(50);
/// LiveKit takes sound in blocks of 10 ms.
const SOUND_BLOCK: usize = SAMPLE_RATE as usize / 100;

/// What the threads tell while they run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Signal {
    Failed(Failure),
    /// The window is minimized or closed. Friends keep the last image.
    Away(bool),
}

/// Runs until dropped. Nothing is captured before or after.
pub struct Capture {
    stop: Arc<AtomicBool>,
    threads: Vec<JoinHandle<()>>,
}

impl Capture {
    /// Returns once the picture is on its way. What happens later goes to `tell`.
    pub fn start(
        source: &Source,
        tracks: &Tracks,
        tell: impl Fn(Signal) + Clone + Send + 'static,
    ) -> Result<Self, Failure> {
        let stop = Arc::new(AtomicBool::new(false));
        let mut capture = Self {
            stop: stop.clone(),
            threads: Vec::new(),
        };
        let rules = source.sound_rules()?;
        let (ready, started) = mpsc::channel();
        let (source, video) = (source.clone(), tracks.video.clone());
        capture.spawn("indicator", {
            let (picture, stop) = (source.picture.clone(), stop.clone());
            move || {
                // The transmission does not depend on it.
                if let Ok(found) = picture.find() {
                    let _ = indicator::run(found.target(), true, &stop);
                }
            }
        });
        capture.spawn("screen", {
            let (stop, tell) = (stop.clone(), tell.clone());
            move || {
                let mut running = false;
                let away = |away| tell(Signal::Away(away));
                let result = transmit_screen(&source, &video, &stop, away, || {
                    if !std::mem::replace(&mut running, true) {
                        let _ = ready.send(Ok(()));
                    }
                });
                match result {
                    Err(failure) if running => tell(Signal::Failed(failure)),
                    Err(failure) => drop(ready.send(Err(failure))),
                    Ok(()) => {}
                }
            }
        });
        started.recv().unwrap_or(Err(Failure::Internal))?;
        if let (Some(sound), Some(rules)) = (tracks.sound.clone(), rules) {
            capture.spawn("sound", move || {
                let failed = || tell(Signal::Failed(Failure::Sound));
                if transmit_sound(&sound, &rules, &stop, failed).is_err() {
                    failed();
                }
            });
        }
        Ok(capture)
    }

    fn spawn(&mut self, name: &str, run: impl FnOnce() + Send + 'static) {
        let thread = std::thread::Builder::new().name(name.into()).spawn(run);
        self.threads
            .push(thread.expect("Windows can start a thread"));
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        self.stop.store(true, Relaxed);
        for thread in self.threads.drain(..) {
            let _ = thread.join();
        }
    }
}

fn transmit_screen(
    source: &Source,
    video: &NativeVideoSource,
    stop: &AtomicBool,
    away: impl Fn(bool),
    mut ready: impl FnMut(),
) -> Result<(), Failure> {
    screen::init()?;
    let settings = source.quality.settings();
    let mut restarts = 0;
    let mut ran = false;
    while !stop.load(Relaxed) {
        let started = Instant::now();
        let (error, is_final) = match open(source, video, &settings) {
            Ok(mut pipeline) => {
                ready();
                ran = true;
                match pipeline.run(stop, &away) {
                    Ok(()) => return pipeline.encoder.finish().map_err(|_| Failure::Internal),
                    Err(error) => (error, error != Failure::Internal),
                }
            }
            // While the driver restarts, Windows has no monitors and no encoders for a moment.
            Err(error) => (error, error != Failure::Internal && !ran),
        };
        if is_final {
            return Err(error);
        }
        restarts = if started.elapsed() > Duration::from_secs(10) {
            1
        } else {
            restarts + 1
        };
        if restarts > MAX_RESTARTS {
            return Err(error);
        }
        std::thread::sleep(RESTART_DELAY);
    }
    Ok(())
}

/// Windows can stop giving images without telling, and a still screen looks the same. Starting
/// the capture again always brings one image, so it settles the doubt.
struct Silence {
    since: Instant,
    patience: Duration,
    /// The next image comes from starting again, and does not mean that the screen moved.
    renewed: bool,
}

impl Silence {
    fn new(now: Instant) -> Self {
        Self {
            since: now,
            patience: SILENCE[0],
            renewed: false,
        }
    }

    fn end(&mut self, now: Instant) {
        self.since = now;
        if !std::mem::replace(&mut self.renewed, false) {
            self.patience = SILENCE[0];
        }
    }

    /// True when it is time to start the capture again.
    fn is_suspicious(&mut self, now: Instant) -> bool {
        if now - self.since < self.patience {
            return false;
        }
        self.since = now;
        self.patience = (self.patience * 2).min(SILENCE[1]);
        self.renewed = true;
        true
    }
}

struct Pipeline<'a> {
    source: &'a Source,
    gpu: Gpu,
    screen: ScreenCapture,
    converter: Converter,
    encoder: Encoder,
    video: &'a NativeVideoSource,
    settings: &'a Settings,
}

fn open<'a>(
    source: &'a Source,
    video: &'a NativeVideoSource,
    settings: &'a Settings,
) -> Result<Pipeline<'a>, Failure> {
    let found = source.picture.find()?;
    let adapters = encoding_adapters()?;
    let adapter: Adapter = adapter_for(&found.monitor()?, adapters).ok_or(Failure::NoEncoder)?;
    let gpu = Gpu::new(&adapter)?;
    let screen = ScreenCapture::start(&gpu, found.target())?;
    let converter = Converter::new(&gpu, screen.size(), settings.size)?;
    let encoder = Encoder::start(&gpu, &adapter, settings, {
        let video = video.clone();
        let resolution = VideoResolution {
            width: settings.size.width,
            height: settings.size.height,
        };
        move |encoded| send(&video, &resolution, &encoded)
    })
    .map_err(|_| Failure::Internal)?;
    Ok(Pipeline {
        source,
        gpu,
        screen,
        converter,
        encoder,
        video,
        settings,
    })
}

impl Pipeline<'_> {
    fn renew(&self) -> Result<ScreenCapture, Failure> {
        let found = self.source.picture.find()?;
        Ok(ScreenCapture::start(&self.gpu, found.target())?)
    }

    fn run(&mut self, stop: &AtomicBool, away: impl Fn(bool)) -> Result<(), Failure> {
        let frame = Duration::from_secs(1) / self.settings.frame_rate;
        let mut next = Instant::now();
        let mut image = None;
        let mut silence = Silence::new(next);
        let is_window = matches!(self.source.picture, Picture::Window { .. });
        let mut was_away = None;
        while !stop.load(Relaxed) {
            next += frame;
            let now = Instant::now();
            if next < now {
                // Late: catching up would only bring the images in a burst.
                next = now;
            } else {
                std::thread::sleep(next - now);
            }
            let is_closed = self.screen.is_closed();
            if is_closed && !is_window {
                return Err(Failure::ScreenLost);
            }
            self.gpu.check()?;
            // Whoever transmits still has to choose something else, so a closed window does not
            // end anything.
            let is_away = is_closed || self.screen.is_hidden();
            if was_away.replace(is_away) != Some(is_away) {
                away(is_away);
            }
            if is_away {
                silence.end(Instant::now());
            } else if silence.is_suspicious(Instant::now()) {
                match self.renew() {
                    Ok(screen) => self.screen = screen,
                    // It can close right now, which the next turn sees.
                    Err(_) if is_window => {}
                    Err(_) => return Err(Failure::Internal),
                }
            }
            let converter = &mut self.converter;
            let new = self
                .screen
                .latest(|image, size| converter.convert(image, size));
            match new {
                Ok(Some(new)) => {
                    image = Some(new);
                    silence.end(Instant::now());
                }
                Ok(None) => {}
                Err(_) if is_closed => {}
                Err(error) => return Err(error.into()),
            }
            if self.video.take_keyframe_request() {
                self.encoder.request_key()?;
            }
            if let Some(target) = self.video.take_rate_control_request() {
                let most = self.settings.bitrate;
                let target = target.target_bitrate_bps.min(most as u64) as u32;
                self.encoder.set_bitrate(target.max(MIN_BITRATE))?;
            }
            if let Some(image) = &image {
                // A still screen repeats the last image, which takes almost no bandwidth.
                self.encoder
                    .encode(image, clock().1.as_micros() as i64 * 10)?;
            }
        }
        Ok(())
    }
}

/// The same clock for every capture, so that time never goes back within a track.
/// Gives when it started, since 1970, and how long ago that was.
fn clock() -> (Duration, Duration) {
    static START: OnceLock<(Instant, Duration)> = OnceLock::new();
    let (start, epoch) = START.get_or_init(|| {
        let epoch = SystemTime::now().duration_since(UNIX_EPOCH);
        (Instant::now(), epoch.unwrap_or_default())
    });
    (*epoch, start.elapsed())
}

fn send(video: &NativeVideoSource, resolution: &VideoResolution, encoded: &Encoded) {
    video.capture_encoded_frame(&EncodedVideoFrame {
        codec: EncodedVideoCodec::H264,
        payload: &encoded.data,
        timestamp_us: clock().0.as_micros() as i64 + encoded.time / 10,
        frame_type: if encoded.key {
            EncodedFrameType::Key
        } else {
            EncodedFrameType::Delta
        },
        resolution: resolution.clone(),
        frame_metadata: None,
    });
}

/// `missing` is called when a program is left out. The rest of the sound goes on.
fn transmit_sound(
    sound: &NativeAudioSource,
    rules: &Rules,
    stop: &AtomicBool,
    missing: impl Fn(),
) -> Result<(), String> {
    init_com().map_err(|error| error.to_string())?;

    let mut observe = |event: Event| {
        if let Event::Failed(_) = event {
            missing();
        }
    };
    let mut block = Vec::with_capacity(SOUND_BLOCK * 2);
    recorder::record(rules, SOUND_HOLD_BACK, &mut observe, |frames| {
        for frame in frames {
            block.extend(to_pcm(*frame));
            if block.len() == SOUND_BLOCK * 2 {
                send_sound(sound, &block);
                block.clear();
            }
        }
        if stop.load(Relaxed) {
            ControlFlow::Break(())
        } else {
            ControlFlow::Continue(())
        }
    })?;
    Ok(())
}

fn to_pcm(frame: Frame) -> [i16; 2] {
    frame.map(|sample| (sample * i16::MAX as f32).round() as i16)
}

fn send_sound(sound: &NativeAudioSource, block: &[i16]) {
    let frame = AudioFrame {
        data: Cow::Borrowed(block),
        sample_rate: SAMPLE_RATE,
        num_channels: 2,
        samples_per_channel: SOUND_BLOCK as u32,
    };
    // Without a queue it never waits.
    let _ = sound.capture_frame(&frame).now_or_never();
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Seconds in which the capture is started again.
    fn restarts(images: &[u64], end: u64) -> Vec<u64> {
        let start = Instant::now();
        let mut silence = Silence::new(start);
        let mut renewed = false;
        let mut found = Vec::new();
        for second in 1..=end {
            let now = start + Duration::from_secs(second);
            if std::mem::take(&mut renewed) || images.contains(&second) {
                silence.end(now);
            }
            if silence.is_suspicious(now) {
                found.push(second);
                renewed = true;
            }
        }
        found
    }

    #[test]
    fn a_moving_screen_is_left_alone() {
        assert!(restarts(&(1..=60).collect::<Vec<_>>(), 60).is_empty());
    }

    #[test]
    fn a_still_screen_is_checked_less_and_less() {
        let found = restarts(&[], 200);
        assert_eq!(found[0], 3);
        let gaps: Vec<_> = found.windows(2).map(|pair| pair[1] - pair[0]).collect();
        assert!(gaps.is_sorted() && gaps.len() < 10, "{gaps:?}");
    }

    #[test]
    fn moving_again_brings_the_first_wait_back() {
        assert!(restarts(&[50, 51, 52], 60).contains(&55));
    }
}
