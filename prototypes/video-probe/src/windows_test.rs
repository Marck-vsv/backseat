//! Measures the capture of a test window in what games and programs go through.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant};

use backseat_capture::screen;
use backseat_capture::screen::encoder::{Encoder, Settings};
use backseat_capture::screen::gpu::{Adapter, Converter, Gpu, Size, fit};
use backseat_capture::screen::snapshot;
use backseat_capture::screen::source::{ScreenCapture, Target};
use backseat_capture::screen::window::{self, WindowId};
use backseat_capture::sound::selection::Rules;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_NV12;

use crate::PATTERN_COLORS;
use crate::job::Job;
use crate::stage::{self, GAME, Kind, Look, Stage};

type Result<T> = std::result::Result<T, String>;

/// The card rounds the colors when it converts and resizes.
const TOLERANCE: i32 = 12;
const CHECK_EVERY: u32 = 6;
const GROWTHS: u32 = 38;

fn failed(error: windows::core::Error) -> String {
    error.to_string()
}

fn ms(time: Option<f64>) -> String {
    time.map_or("nunca".into(), |time| format!("{time:.0} ms"))
}

/// Y, U and V of a color, in BT.709 with limited range.
fn to_yuv([red, green, blue]: [u8; 3]) -> [i32; 3] {
    let [red, green, blue] = [red, green, blue].map(|value| value as f64 / 255.0);
    let light = 0.2126 * red + 0.7152 * green + 0.0722 * blue;
    [
        16.0 + 219.0 * light,
        128.0 + 224.0 * (blue - light) / 1.8556,
        128.0 + 224.0 * (red - light) / 1.5748,
    ]
    .map(|value| value.round() as i32)
}

/// Reads the four corners of the converted image, which is what friends get.
struct Checker {
    gpu: Gpu,
    staging: ID3D11Texture2D,
    target: Size,
}

impl Checker {
    fn new(gpu: &Gpu, target: Size) -> windows::core::Result<Self> {
        let model = gpu.texture(target, DXGI_FORMAT_NV12, D3D11_BIND_RENDER_TARGET)?;
        let mut description = D3D11_TEXTURE2D_DESC::default();
        let mut staging = None;
        unsafe {
            model.GetDesc(&mut description);
            description.Usage = D3D11_USAGE_STAGING;
            description.BindFlags = 0;
            description.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
            gpu.device
                .CreateTexture2D(&description, None, Some(&mut staging))?;
        }
        Ok(Self {
            gpu: gpu.clone(),
            staging: staging.expect("sem textura de leitura"),
            target,
        })
    }

    fn corners_match(&self, image: &ID3D11Texture2D, size: Size) -> windows::core::Result<bool> {
        let area = fit(size, self.target);
        let (width, height) = (area.right - area.left, area.bottom - area.top);
        let (near_x, near_y) = (width / 25, height / 25);
        let points = [
            (area.left + near_x, area.top + near_y),
            (area.right - near_x, area.top + near_y),
            (area.left + near_x, area.bottom - near_y),
            (area.right - near_x, area.bottom - near_y),
        ];
        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        unsafe {
            let context = &self.gpu.context;
            context.CopyResource(&self.staging, image);
            context.Map(&self.staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped))?;
            let (data, pitch) = (mapped.pData.cast::<u8>(), mapped.RowPitch as usize);
            let same = points.iter().zip(PATTERN_COLORS).all(|(&(x, y), color)| {
                let (x, y) = (x as usize, y as usize);
                let colors = self.target.height as usize + y / 2;
                let seen = [
                    *data.add(y * pitch + x),
                    *data.add(colors * pitch + x / 2 * 2),
                    *data.add(colors * pitch + x / 2 * 2 + 1),
                ];
                let close = |(seen, sent): (u8, i32)| (seen as i32 - sent).abs() <= TOLERANCE;
                seen.into_iter().zip(to_yuv(color)).all(close)
            });
            context.Unmap(&self.staging, 0);
            Ok(same)
        }
    }
}

struct Bench {
    window: WindowId,
    gpu: Gpu,
    capture: ScreenCapture,
    converter: Converter,
    encoder: Encoder,
    checker: Checker,
    sent: Arc<AtomicU64>,
    settings: Settings,
    start: Instant,
    image: Option<(ID3D11Texture2D, Size)>,
}

#[derive(Default)]
struct Sample {
    seconds: f64,
    new: u32,
    sent: u64,
    skipped: u32,
    /// Frames that the window itself drew, to not blame the capture for a slow game.
    drawn: usize,
    gap: Duration,
    steps: Vec<Duration>,
    checked: u32,
    wrong: u32,
}

impl Sample {
    fn fps(&self) -> f64 {
        self.new as f64 / self.seconds
    }

    fn is_fluid(&self) -> bool {
        self.fps() > 55.0
    }

    fn show(&mut self, name: &str) {
        self.steps.sort();
        let p99 = self.steps.get(self.steps.len() * 99 / 100);
        println!(
            "  {name}: a janela desenhou {:.0}/s, {:.1} imagens novas/s, {:.1} codificadas/s, {} puladas, maior intervalo {:.0} ms, \
             captura e conversão 99% em {:.1} ms, cantos errados {} de {}",
            self.drawn as f64 / self.seconds,
            self.fps(),
            self.sent as f64 / self.seconds,
            self.skipped,
            self.gap.as_secs_f64() * 1000.0,
            p99.copied().unwrap_or_default().as_secs_f64() * 1000.0,
            self.wrong,
            self.checked,
        );
    }
}

impl Bench {
    fn new(adapter: &Adapter, window: WindowId, settings: Settings) -> Result<Self> {
        let gpu = Gpu::new(adapter).map_err(failed)?;
        let capture = ScreenCapture::start(&gpu, Target::Window(window)).map_err(failed)?;
        let sent = Arc::new(AtomicU64::new(0));
        let encoder = Encoder::start(&gpu, adapter, &settings, {
            let sent = sent.clone();
            move |_| {
                sent.fetch_add(1, Relaxed);
            }
        })?;
        Ok(Self {
            window,
            converter: Converter::new(&gpu, capture.size(), settings.size).map_err(failed)?,
            checker: Checker::new(&gpu, settings.size).map_err(failed)?,
            gpu,
            capture,
            encoder,
            sent,
            settings,
            start: Instant::now(),
            image: None,
        })
    }

    fn take(&mut self) -> Result<bool> {
        let converter = &mut self.converter;
        let new = self
            .capture
            .latest(|image, size| Ok((converter.convert(image, size)?, size)))
            .map_err(|error| format!("na captura: {error}"))?;
        let came = new.is_some();
        self.image = new.or(self.image.take());
        Ok(came)
    }

    fn measure(&mut self, duration: Duration) -> Result<Sample> {
        let mut sample = Sample::default();
        let start = Instant::now();
        let sent = self.sent.load(Relaxed);
        let drawn = stage::drawn(self.window);
        let frame = Duration::from_secs(1) / self.settings.frame_rate;
        let (mut tick, mut last_new) = (0u32, start);
        while start.elapsed() < duration {
            tick += 1;
            std::thread::sleep((start + frame * tick).saturating_duration_since(Instant::now()));
            let step = Instant::now();
            if self.take()? {
                sample.new += 1;
                sample.gap = sample.gap.max(last_new.elapsed());
                last_new = Instant::now();
            }
            if let Some((image, _)) = &self.image {
                let time = self.start.elapsed().as_nanos() as i64 / 100;
                let accepted = self.encoder.encode(image, time);
                let accepted = accepted.map_err(|error| format!("no codificador: {error}"))?;
                sample.skipped += !accepted as u32;
            }
            sample.steps.push(step.elapsed());
            if tick.is_multiple_of(CHECK_EVERY)
                && let Some((image, size)) = &self.image
            {
                sample.checked += 1;
                let same = self.checker.corners_match(image, *size);
                let same = same.map_err(|error| format!("na conferência: {error}"))?;
                sample.wrong += !same as u32;
            }
        }
        sample.gap = sample.gap.max(last_new.elapsed());
        sample.seconds = start.elapsed().as_secs_f64();
        sample.sent = self.sent.load(Relaxed) - sent;
        sample.drawn = stage::drawn(self.window).saturating_sub(drawn);
        Ok(sample)
    }

    /// Starts the capture again while the size changes. Each time the textures are small again,
    /// and have to grow with images already on their way.
    fn grow(&mut self, stage: &mut Stage) -> Result<u32> {
        stage.tell("redimensionar 12");
        let mut wrong = 0;
        for _ in 0..GROWTHS {
            let target = Target::Window(stage.window.id);
            self.capture = ScreenCapture::start(&self.gpu, target).map_err(failed)?;
            wrong += self.measure(Duration::from_millis(300))?.wrong;
        }
        Ok(wrong)
    }

    /// How long until `done`, in ms.
    fn wait(&mut self, mut done: impl FnMut(&mut Self) -> Result<bool>) -> Result<Option<f64>> {
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(3) {
            if done(self)? {
                return Ok(Some(start.elapsed().as_secs_f64() * 1000.0));
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        Ok(None)
    }
}

const SETTLE: Duration = Duration::from_millis(400);

pub struct Verdict(pub bool);

impl Verdict {
    pub fn check(&mut self, ok: bool, text: &str) {
        println!("    {} {text}", if ok { "OK   " } else { "FALHA" });
        self.0 &= ok;
    }
}

pub fn run(only: Option<String>, settings: fn() -> Settings) -> Result<()> {
    let mut verdict = Verdict(true);
    println!("Lista de janelas");
    listing(&mut verdict)?;
    let only = only.unwrap_or_default().to_lowercase();
    for adapter in screen::encoding_adapters().map_err(failed)? {
        if adapter.name.to_lowercase().contains(&only) {
            println!("\n{}", adapter.name);
            on_adapter(&adapter, settings, &mut verdict)?;
        }
    }
    println!("\n{}", if verdict.0 { "PASSOU" } else { "FALHOU" });
    verdict.0.then_some(()).ok_or("o teste não passou".into())
}

fn listing(verdict: &mut Verdict) -> Result<()> {
    let own = Rules::new(std::process::id());
    let stage = Stage::open(GAME)?;
    let start = Instant::now();
    let windows = window::list(&own).map_err(failed)?;
    println!(
        "  {} janelas em {:.0} ms",
        windows.len(),
        start.elapsed().as_secs_f64() * 1000.0
    );
    let id = stage.window.id;
    verdict.check(
        windows.iter().all(|window| window.id != id),
        "a janela do próprio programa fica de fora",
    );
    let folder = std::env::temp_dir().join("backseat-palco");
    std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
    let discord = folder.join("Discord.exe");
    let program = std::env::current_exe().map_err(|e| e.to_string())?;
    std::fs::copy(program, &discord).map_err(|e| e.to_string())?;
    drop(stage);
    let (child, pid) = stage::spawn(&discord, GAME)?;
    let child = Job::new(child).map_err(failed)?;
    let start = Instant::now();
    while stage::shown_by() != Some(pid) && start.elapsed() < Duration::from_secs(5) {
        std::thread::sleep(Duration::from_millis(50));
    }
    let opened = stage::shown_by() == Some(pid);
    let windows = window::list(&stage::children_allowed()).map_err(failed)?;
    verdict.check(
        opened && windows.iter().all(|window| window.id.pid != pid),
        "uma janela de um programa chamado Discord.exe fica de fora",
    );
    drop(child);
    let _ = std::fs::remove_file(&discord);
    let _ = std::fs::remove_dir(&folder);
    Ok(())
}

fn on_adapter(adapter: &Adapter, settings: fn() -> Settings, verdict: &mut Verdict) -> Result<()> {
    let mut stage = Stage::open(GAME)?;
    let id = stage.window.id;
    let mut bench = Bench::new(adapter, id, settings())?;
    std::thread::sleep(SETTLE);

    let mut alone = bench.measure(Duration::from_secs(5))?;
    alone.show("parada no lugar");
    verdict.check(alone.is_fluid() && alone.wrong == 0, "fluida e inteira");

    let mut cover = Stage::open(Look::plain())?;
    cover.tell("mover 80 80 1400 800");
    cover.tell("topo");
    std::thread::sleep(SETTLE);
    let mut covered = bench.measure(Duration::from_secs(3))?;
    covered.show("coberta por outra");
    verdict.check(
        covered.is_fluid() && covered.wrong == 0,
        "a janela de cima não aparece",
    );
    drop(cover);

    stage.tell("redimensionar 5");
    let mut resized = bench.measure(Duration::from_secs(5))?;
    resized.show("mudando de tamanho");
    verdict.check(
        resized.gap < Duration::from_millis(100) && resized.wrong == 0,
        "não trava nem corta",
    );
    let wrong = bench.grow(&mut stage)?;
    verdict.check(
        wrong == 0,
        &format!("{GROWTHS} recomeços durante a mudança de tamanho"),
    );
    std::thread::sleep(Duration::from_secs(1));
    stage.tell("mover 100 100 1280 720");
    bench.measure(SETTLE)?;

    stage.tell("esconder 1");
    std::thread::sleep(SETTLE);
    let mut cloaked = bench.measure(Duration::from_secs(2))?;
    cloaked.show("em outra área de trabalho (simulada)");
    verdict.check(
        cloaked.is_fluid() && cloaked.wrong == 0 && !bench.capture.is_hidden(),
        "continua igual",
    );
    stage.tell("esconder 0");
    bench.measure(SETTLE)?;

    stage.tell("minimizar");
    let hidden = bench.wait(|bench| {
        bench.take()?;
        Ok(bench.capture.is_hidden())
    })?;
    let mut still = bench.measure(Duration::from_secs(2))?;
    still.show("minimizada");
    verdict.check(
        hidden.is_some() && still.wrong == 0 && !bench.capture.is_closed(),
        &format!("percebida em {}, e fica a última imagem", ms(hidden)),
    );
    stage.tell("restaurar");
    let back = bench.wait(|bench| Ok(bench.take()? && !bench.capture.is_hidden()))?;
    let after = bench.measure(Duration::from_secs(1))?;
    verdict.check(
        back.is_some() && after.fps() > 50.0 && after.wrong == 0,
        &format!("volta em {}, a {:.0} imagens/s", ms(back), after.fps()),
    );

    let limit = Size {
        width: 240,
        height: 135,
    };
    let start = Instant::now();
    let picture = snapshot::take_window(&bench.gpu, id, limit).map_err(failed)?;
    let took = start.elapsed().as_secs_f64() * 1000.0;
    let right = picture.as_ref().is_some_and(|(size, pixels)| {
        let at = |x: u32, y: u32| (y * size.width + x) as usize * 4;
        let (right, bottom) = (size.width - 8, size.height - 8);
        let corners = [at(8, 8), at(right, 8), at(8, bottom), at(right, bottom)];
        corners.iter().zip(PATTERN_COLORS).all(|(&at, color)| {
            let close = |(seen, sent): (&u8, u8)| seen.abs_diff(sent) <= TOLERANCE as u8;
            pixels[at..at + 3].iter().zip(color).all(close)
        })
    });
    verdict.check(right, &format!("miniatura certa, em {took:.0} ms"));

    stage.tell("fechar");
    let closed = bench.wait(|bench| {
        bench.take()?;
        Ok(bench.capture.is_closed())
    })?;
    verdict.check(
        closed.is_some(),
        &format!("fechada: percebida em {}", ms(closed)),
    );
    bench.encoder.finish()?;
    Ok(())
}

/// Takes the whole screen of the user for a while, so it is apart.
pub fn fullscreen(only: Option<String>, settings: fn() -> Settings) -> Result<()> {
    let mut verdict = Verdict(true);
    let only = only.unwrap_or_default().to_lowercase();
    for adapter in screen::encoding_adapters().map_err(failed)? {
        if !adapter.name.to_lowercase().contains(&only) {
            continue;
        }
        println!("\n{}", adapter.name);
        for (name, kind, command) in [
            ("sem borda, do tamanho da tela", Kind::Current, None),
            ("exclusiva, jogo atual", Kind::Current, Some("exclusiva 1")),
            ("exclusiva, jogo antigo", Kind::Old, Some("exclusiva 1")),
            (
                "exclusiva, jogo antigo sem a otimização do Windows",
                Kind::Unoptimized,
                Some("exclusiva 1"),
            ),
        ] {
            let plain = Stage::open(GAME)?;
            let monitor = plain.window.id.monitor().map_err(failed)?;
            let monitor = monitor.ok_or("sem monitor")?;
            drop(plain);
            let mut stage = Stage::open(Look::of_size(monitor.size, kind))?;
            let id = stage.window.id;
            let mut bench = Bench::new(&adapter, id, settings())?;
            bench.measure(SETTLE)?;
            let (x, y) = monitor.position;
            let Size { width, height } = monitor.size;
            let cover = format!("mover {x} {y} {width} {height}");
            stage.tell(command.unwrap_or(&cover));
            bench.measure(Duration::from_secs(1))?;
            let mut sample = bench.measure(Duration::from_secs(4))?;
            sample.show(name);
            let seen = bench.capture.size();
            let whole = sample.is_fluid() && sample.wrong == 0 && seen == monitor.size;
            if kind == Kind::Unoptimized {
                // Capturing the whole screen does not see this one either (measured).
                println!("    LIMITE do Windows, imagem certa: {whole}");
            } else {
                let size = format!("{}x{}", seen.width, seen.height);
                verdict.check(whole, &format!("imagem inteira, em {size}"));
            }
            if command.is_some() {
                stage.tell("exclusiva 0");
                let mut back = bench.measure(Duration::from_millis(1500))?;
                back.show("de volta à janela");
            }
            stage.tell("fechar");
            bench.encoder.finish()?;
        }
    }
    println!("\n{}", if verdict.0 { "PASSOU" } else { "FALHOU" });
    verdict.0.then_some(()).ok_or("o teste não passou".into())
}
