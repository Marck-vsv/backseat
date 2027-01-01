//! Uma transmissão completa: captura, codifica, publica e recolhe as medidas.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use tokio::runtime::Runtime;
use windows::Win32::Foundation::FILETIME;
use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};

use crate::job::Job;
use crate::publish::{self, Access, MediaKey, Publisher};
use crate::source::{Source, TestPattern};
use crate::viewer::{self, Role, Stats};
use backseat_capture::screen::encoder::{Encoder, Settings};
use backseat_capture::screen::gpu::{Adapter, Converter, Gpu, Monitor, Size};
use backseat_capture::screen::source::{ScreenCapture, Target};
use backseat_capture::screen::window::Window;

const VIEWER_TIMEOUT: Duration = Duration::from_secs(30);
const PROGRESS_INTERVAL: Duration = Duration::from_secs(5);
/// O WebRTC pede menos que isto só com a rede quase parada.
pub const MIN_BITRATE: u32 = 300_000;

/// Servidor e página, abertos uma vez para todas as transmissões.
pub struct Session {
    runtime: Runtime,
    key: MediaKey,
    stats: Receiver<(Role, Stats)>,
    _server: Job,
}

impl Session {
    pub fn start(server: &std::path::Path) -> Result<Self, String> {
        let server = crate::server::start(server)?;
        let key = publish::random_key();
        let (sender, stats) = mpsc::channel();
        viewer::serve(key, sender)?;
        Ok(Self {
            runtime: Runtime::new().map_err(|e| e.to_string())?,
            key,
            stats,
            _server: server,
        })
    }
}

pub enum Input<'a> {
    Screen(&'a Monitor),
    Window(&'a Window),
    Pattern,
}

impl Input<'_> {
    /// Also gives the size of the first images.
    pub fn open(&self, gpu: &Gpu, size: Size) -> windows::core::Result<(Source, Size)> {
        let capture = |target| ScreenCapture::start(gpu, target).map(Source::Screen);
        Ok(match self {
            Self::Screen(monitor) => (capture(Target::Monitor(monitor))?, monitor.size),
            Self::Window(window) => (capture(Target::Window(window.id))?, window.size),
            Self::Pattern => (Source::Pattern(TestPattern::new(gpu, size, false)?), size),
        })
    }
}

#[derive(Default)]
struct Counters {
    sent: AtomicU64,
    refused: AtomicU64,
    bytes: AtomicU64,
    key_frames: AtomicU64,
    largest: AtomicU64,
}

/// Médias do trecho medido, que começa quando o espectador vê o primeiro quadro.
#[derive(Debug, Default)]
pub struct Report {
    pub encoder: String,
    /// Imagens diferentes entregues pela captura, por segundo.
    pub captured_fps: f64,
    pub encoded_fps: f64,
    /// Imagens puladas porque o codificador estava ocupado.
    pub skipped: u64,
    /// Quadros que o SDK não aceitou.
    pub refused: u64,
    pub megabits: f64,
    /// Tempo de cada volta do laço: capturar, converter e entregar ao codificador.
    pub steps: Vec<Duration>,
    pub key_frames: u64,
    /// Maior quadro desde a última medida do espectador, em bytes.
    pub largest: u64,
    /// Porcentagem do processador inteiro usada pelo probe.
    pub cpu: f64,
    /// Em ordem de chegada, um por segundo.
    pub viewer: Vec<Stats>,
    pub intruder: Vec<Stats>,
}

impl Report {
    pub fn viewer_fps(&self) -> f64 {
        match (self.viewer.first(), self.viewer.last()) {
            (Some(first), Some(last)) => rate(first, last),
            _ => 0.0,
        }
    }

    pub fn worst_viewer_fps(&self) -> f64 {
        self.viewer
            .windows(2)
            .map(|pair| rate(&pair[0], &pair[1]))
            .fold(f64::INFINITY, f64::min)
    }

    /// Quanto o intervalo entre quadros varia no navegador, em ms (desvio padrão), e
    /// quanto cada quadro leva para ser decodificado, em ms. A média de fps não mostra
    /// se o movimento é regular.
    pub fn viewer_timing(&self) -> (f64, f64) {
        let (Some(first), Some(last)) = (self.viewer.first(), self.viewer.last()) else {
            return (0.0, 0.0);
        };
        let frames = last.decoded.saturating_sub(first.decoded).max(1) as f64;
        let mean = (last.interval - first.interval) / frames;
        let mean_square = (last.interval_squared - first.interval_squared) / frames;
        let deviation = (mean_square - mean * mean).max(0.0).sqrt();
        let decode = (last.decode_seconds - first.decode_seconds) / frames;
        (deviation * 1000.0, decode * 1000.0)
    }

    /// Tempo que 99% das voltas do laço respeitaram, e a pior, em ms.
    pub fn slowest_steps(&self) -> (f64, f64) {
        let mut steps: Vec<_> = self
            .steps
            .iter()
            .map(|s| s.as_secs_f64() * 1000.0)
            .collect();
        steps.sort_by(f64::total_cmp);
        let at = |part: f64| steps.get((steps.len() as f64 * part) as usize).copied();
        (
            at(0.99).unwrap_or_default(),
            steps.last().copied().unwrap_or_default(),
        )
    }

    /// Travadas durante o trecho medido, e quanto duraram em segundos.
    pub fn freezes(&self) -> (u64, f64) {
        match (self.viewer.first(), self.viewer.last()) {
            (Some(first), Some(last)) => (
                last.freezes.saturating_sub(first.freezes),
                last.freeze_seconds - first.freeze_seconds,
            ),
            _ => (0, 0.0),
        }
    }
}

fn rate(first: &Stats, last: &Stats) -> f64 {
    let seconds = (last.time - first.time) / 1000.0;
    if seconds > 0.0 {
        last.decoded.saturating_sub(first.decoded) as f64 / seconds
    } else {
        0.0
    }
}

/// O que mudou no segundo em que a imagem travou.
fn freeze_line(before: &Stats, now: &Stats, largest: u64) -> String {
    format!(
        "TRAVOU {:.2} s: {} quadros chegaram, {} decodificados, {} pacotes perdidos, \
         {} reenviados, {} pedidos de quadro-chave, maior quadro {} KB",
        now.freeze_seconds - before.freeze_seconds,
        now.received.saturating_sub(before.received),
        now.decoded.saturating_sub(before.decoded),
        now.packets_lost - before.packets_lost,
        now.retransmitted.saturating_sub(before.retransmitted),
        now.key_requests.saturating_sub(before.key_requests),
        largest / 1000,
    )
}

fn cpu_time() -> f64 {
    let mut times = [FILETIME::default(); 4];
    let [created, exited, kernel, user] = &mut times;
    unsafe {
        let _ = GetProcessTimes(GetCurrentProcess(), created, exited, kernel, user);
    }
    let seconds =
        |t: &FILETIME| ((t.dwHighDateTime as u64) << 32 | t.dwLowDateTime as u64) as f64 / 1e7;
    seconds(kernel) + seconds(user)
}

/// Estado no começo do trecho medido.
struct Baseline {
    at: Instant,
    cpu: f64,
    sent: u64,
    bytes: u64,
    captured: u64,
    skipped: u64,
    key_frames: u64,
}

pub fn run(
    session: &Session,
    adapter: &Adapter,
    input: Input,
    settings: Settings,
    duration: Duration,
    mut progress: impl FnMut(String),
) -> Result<Report, String> {
    let failed = |e: windows::core::Error| e.to_string();
    let gpu = Gpu::new(adapter).map_err(failed)?;
    let (mut source, source_size) = input.open(&gpu, settings.size).map_err(failed)?;
    let mut converter = Converter::new(&gpu, source_size, settings.size).map_err(failed)?;

    let token = crate::server::token(publish::IDENTITY, true)?;
    let access = Access {
        url: crate::server::URL,
        token: &token,
        identity: publish::IDENTITY,
        key: &session.key,
        key_index: 0,
    };
    let publisher = session
        .runtime
        .block_on(Publisher::connect(&settings, &access))?;
    let settings = Arc::new(settings);
    let counters = Arc::new(Counters::default());
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    let start_us = now.map_err(|e| e.to_string())?.as_micros() as i64;
    let mut encoder = Encoder::start(&gpu, adapter, &settings, {
        let (video, settings, counters) =
            (publisher.source.clone(), settings.clone(), counters.clone());
        move |encoded| {
            if publish::send(&video, &settings, &encoded, start_us) {
                counters.sent.fetch_add(1, Relaxed);
                let size = encoded.data.len() as u64;
                counters.bytes.fetch_add(size, Relaxed);
                counters.key_frames.fetch_add(encoded.key as u64, Relaxed);
                counters.largest.fetch_max(size, Relaxed);
            } else {
                counters.refused.fetch_add(1, Relaxed);
            }
        }
    })?;

    let mut report = Report {
        encoder: encoder.name.clone(),
        ..Default::default()
    };
    // Medidas de uma transmissão anterior não contam.
    while session.stats.try_recv().is_ok() {}

    let start = Instant::now();
    let frame = Duration::from_secs(1) / settings.frame_rate;
    let (mut captured, mut skipped, mut tick) = (0u64, 0u64, 0u32);
    let mut image = None;
    let mut baseline: Option<Baseline> = None;
    let mut last_empty = Stats::default();
    let mut next_progress = start + PROGRESS_INTERVAL;
    loop {
        // Conta a partir do início, para o erro de cada espera não se acumular.
        let due = start + frame * tick;
        std::thread::sleep(due.saturating_duration_since(Instant::now()));
        tick += 1;
        let step = Instant::now();

        let converted = source.latest(|image, size| converter.convert(image, size));
        if let Some(new) = converted.map_err(|e| format!("na captura: {e}"))? {
            image = Some(new);
            captured += 1;
        }
        if publisher.source.take_keyframe_request() {
            encoder.request_key().map_err(failed)?;
        }
        if let Some(target) = publisher.source.take_rate_control_request() {
            let target = target.target_bitrate_bps.min(settings.bitrate as u64) as u32;
            encoder
                .set_bitrate(target.max(MIN_BITRATE))
                .map_err(failed)?;
        }
        if let Some(image) = &image {
            // Tela parada: repete a última imagem, que quase não gasta banda.
            let time = start.elapsed().as_nanos() as i64 / 100;
            if !encoder.encode(image, time).map_err(failed)? {
                skipped += 1;
            }
        }
        if baseline.is_some() {
            report.steps.push(step.elapsed());
        }

        while let Ok((role, stats)) = session.stats.try_recv() {
            match role {
                Role::Intruder => report.intruder.push(stats),
                Role::Viewer if stats.decoded == 0 => {
                    last_empty = stats;
                }
                Role::Viewer => {
                    baseline.get_or_insert_with(|| Baseline {
                        at: Instant::now(),
                        cpu: cpu_time(),
                        sent: counters.sent.load(Relaxed),
                        bytes: counters.bytes.load(Relaxed),
                        captured,
                        skipped,
                        key_frames: counters.key_frames.load(Relaxed),
                    });
                    let largest = counters.largest.swap(0, Relaxed);
                    report.largest = report.largest.max(largest);
                    if let Some(before) = report.viewer.last()
                        && stats.freezes > before.freezes
                    {
                        progress(freeze_line(before, &stats, largest));
                    }
                    report.viewer.push(stats);
                }
            }
        }
        match &baseline {
            Some(base) if base.at.elapsed() >= duration => break,
            None if start.elapsed() > VIEWER_TIMEOUT => {
                return Err(format!(
                    "nenhum espectador recebeu a imagem em {} segundos (última medida: {last_empty:?})",
                    VIEWER_TIMEOUT.as_secs()
                ));
            }
            _ => {}
        }
        if Instant::now() >= next_progress {
            next_progress += PROGRESS_INTERVAL;
            progress(match (&baseline, report.viewer.last()) {
                (Some(base), Some(last)) => format!(
                    "{:3.0}s: {} quadros enviados, {} vistos, {} travadas",
                    base.at.elapsed().as_secs_f64(),
                    counters.sent.load(Relaxed),
                    last.decoded,
                    report.freezes().0,
                ),
                _ => "esperando alguém assistir".into(),
            });
        }
    }

    let base = baseline.expect("o laço só termina depois do primeiro espectador");
    let seconds = base.at.elapsed().as_secs_f64();
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get()) as f64;
    report.cpu = (cpu_time() - base.cpu) / seconds / cores * 100.0;
    report.captured_fps = (captured - base.captured) as f64 / seconds;
    report.encoded_fps = (counters.sent.load(Relaxed) - base.sent) as f64 / seconds;
    report.megabits = (counters.bytes.load(Relaxed) - base.bytes) as f64 * 8.0 / seconds / 1e6;
    report.key_frames = counters.key_frames.load(Relaxed) - base.key_frames;
    report.skipped = skipped - base.skipped;
    report.refused = counters.refused.load(Relaxed);
    encoder.finish()?;
    session.runtime.block_on(publisher.close());
    Ok(report)
}
