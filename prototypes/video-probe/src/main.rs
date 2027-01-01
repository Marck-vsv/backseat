//! Protótipo 0.0, Parte B: 1080p a 60 fps codificado na GPU e publicado no LiveKit.

mod browser;
mod indicator_test;
mod job;
mod publish;
mod room;
mod server;
mod source;
mod stage;
mod transmit;
mod viewer;
mod windows_test;

use std::path::PathBuf;
use std::process::{Command, ExitCode};
use std::time::Duration;

use clap::{Parser, Subcommand, ValueEnum};
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext,
};

use backseat_capture::screen;
use backseat_capture::screen::encoder::Settings;
use backseat_capture::screen::gpu::{self, Adapter, Size};
use backseat_capture::screen::window::{self, Window};
use backseat_capture::sound::selection::Rules;
use browser::Browser;
use transmit::{Input, Report, Session};
use viewer::{Role, Stats};

/// Em notebooks com duas placas, o driver da NVIDIA só libera o codificador para
/// programas que exportam este símbolo. Sem ele, abrir o codificador dá 0x8000FFFF.
#[unsafe(no_mangle)]
#[used]
#[allow(non_upper_case_globals)]
pub static NvOptimusEnablement: u32 = 1;

const MIN_FPS: f64 = 55.0;
const INTRUDER_TIME: Duration = Duration::from_secs(5);

type Result<T> = std::result::Result<T, String>;

#[derive(Parser)]
#[command(
    version,
    about = "Protótipo que transmite a tela pelo LiveKit usando a GPU"
)]
struct Cli {
    #[command(subcommand)]
    command: Command_,
}

#[derive(Subcommand)]
enum Command_ {
    /// Mostra os monitores, as janelas e as placas que codificam H.264
    Listar,
    /// Mede a captura de uma janela de teste: coberta, mudando de tamanho, minimizada e fechada
    Janelas {
        /// Testa só a placa com este nome, como `intel`
        #[arg(long)]
        placa: Option<String>,
        /// Em vez disso, testa jogos em tela cheia. Ocupa a sua tela por uns 40 segundos
        #[arg(long)]
        tela_cheia: bool,
    },
    /// Confere a bolinha de transmissão. Cobre a tela principal por uns 20 segundos
    Bolinha,
    /// A janela de teste, aberta pelos outros comandos
    #[command(hide = true)]
    Palco(stage::Look),
    /// Transmite um monitor ou uma janela para uma página neste PC e mede o resultado
    Transmitir {
        #[arg(long, default_value_t = 300, value_parser = clap::value_parser!(u64).range(5..))]
        segundos: u64,
        /// Número mostrado por `listar`
        #[arg(long, default_value_t = 1)]
        monitor: usize,
        /// Transmite só esta janela, com o número mostrado por `listar`
        #[arg(long)]
        janela: Option<usize>,
        /// Parte do nome da placa que vai codificar, como `intel`. Sem isto, é a que
        /// alimenta o monitor, para a imagem não ser copiada entre placas
        #[arg(long)]
        placa: Option<String>,
        #[arg(long, value_enum, default_value = "1080p60")]
        qualidade: Quality,
        /// Não abre o navegador sozinho
        #[arg(long)]
        sem_navegador: bool,
        #[arg(long, default_value_os_t = server::default_path())]
        servidor: PathBuf,
    },
    /// Cria uma sala de verdade na API e transmite para ela, com um som de teste
    Sala {
        #[arg(long, default_value = "http://127.0.0.1:8080")]
        api: String,
        /// Endereço da página, usado só para mostrar o link
        #[arg(long, default_value = "http://127.0.0.1:5173")]
        web: String,
        #[arg(long, default_value = "Teste")]
        nome: String,
        /// Entra na sala com este código, em vez de criar uma
        #[arg(long)]
        codigo: Option<String>,
        #[arg(long, default_value_t = 3600)]
        segundos: u64,
        #[arg(long, default_value_t = 1)]
        monitor: usize,
        #[arg(long)]
        placa: Option<String>,
        /// Transmite uma imagem de teste em vez da tela
        #[arg(long)]
        padrao: bool,
    },
    /// Confere vídeo, cores e criptografia em cada placa, com uma imagem de teste
    Autoteste {
        /// Testa só a placa com este nome, como `intel`
        #[arg(long)]
        placa: Option<String>,
        #[arg(long, default_value_t = 15, value_parser = clap::value_parser!(u64).range(5..))]
        segundos: u64,
        /// Captura a imagem de teste de uma janela, em vez de desenhar direto
        #[arg(long)]
        janela: bool,
        #[arg(long, default_value_os_t = server::default_path())]
        servidor: PathBuf,
    },
}

#[derive(Clone, Copy, ValueEnum)]
enum Quality {
    #[value(name = "720p60")]
    Hd60,
    #[value(name = "1080p30")]
    FullHd30,
    #[value(name = "1080p60")]
    FullHd60,
}

impl Quality {
    fn settings(self) -> Settings {
        let (width, height, frame_rate, megabits) = match self {
            Self::Hd60 => (1280, 720, 60, 3),
            Self::FullHd30 => (1920, 1080, 30, 4),
            Self::FullHd60 => (1920, 1080, 60, 6),
        };
        Settings {
            size: Size { width, height },
            frame_rate,
            bitrate: megabits * 1_000_000,
        }
    }
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let result = start_windows().and_then(|()| match cli.command {
        Command_::Listar => list(),
        Command_::Janelas { placa, tela_cheia } => {
            let settings = || Quality::FullHd60.settings();
            if tela_cheia {
                windows_test::fullscreen(placa, settings)
            } else {
                windows_test::run(placa, settings)
            }
        }
        Command_::Bolinha => indicator_test::run(),
        Command_::Palco(look) => stage::run(look).map_err(|e| e.to_string()),
        Command_::Transmitir {
            segundos,
            monitor,
            janela,
            placa,
            qualidade,
            sem_navegador,
            servidor,
        } => {
            let session = Session::start(&servidor)?;
            let duration = Duration::from_secs(segundos);
            transmit_screen(
                &session,
                monitor,
                janela,
                placa,
                qualidade,
                !sem_navegador,
                duration,
            )
        }
        Command_::Sala {
            api,
            web,
            nome,
            codigo,
            segundos,
            monitor,
            placa,
            padrao,
        } => {
            let (monitor, adapter) = choose(monitor, placa)?;
            let input = if padrao {
                Input::Pattern
            } else {
                Input::Screen(&monitor)
            };
            room::run(
                room::Entry {
                    api: &api,
                    web: &web,
                    name: &nome,
                    code: codigo,
                },
                &adapter,
                input,
                Quality::FullHd60.settings(),
                Duration::from_secs(segundos),
            )
        }
        Command_::Autoteste {
            placa,
            segundos,
            janela,
            servidor,
        } => selftest(&servidor, placa, janela, Duration::from_secs(segundos)),
    });
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("erro: {error}");
            ExitCode::FAILURE
        }
    }
}

fn start_windows() -> Result<()> {
    unsafe {
        // Sem isto, o Windows informa o tamanho do monitor já dividido pela escala.
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)
            .and_then(|()| screen::init())
            .map_err(|e| e.to_string())
    }
}

fn encoding_adapters() -> Result<Vec<Adapter>> {
    screen::encoding_adapters().map_err(|e| e.to_string())
}

fn list() -> Result<()> {
    println!("Monitores:");
    for (index, monitor) in gpu::monitors()
        .map_err(|e| e.to_string())?
        .iter()
        .enumerate()
    {
        let Size { width, height } = monitor.size;
        println!("  {}. {} ({width}x{height})", index + 1, monitor.name);
    }
    println!("Janelas:");
    for (index, window) in windows()?.iter().enumerate() {
        let Size { width, height } = window.size;
        println!(
            "  {}. {}: {} ({width}x{height})",
            index + 1,
            window.program,
            window.title
        );
    }
    println!("Placas que codificam H.264:");
    for adapter in encoding_adapters()? {
        println!("  {}", adapter.name);
    }
    Ok(())
}

fn windows() -> Result<Vec<Window>> {
    window::list(&Rules::new(std::process::id())).map_err(|e| e.to_string())
}

fn choose(monitor: usize, adapter: Option<String>) -> Result<(gpu::Monitor, Adapter)> {
    let mut monitors = gpu::monitors().map_err(|e| e.to_string())?;
    if !(1..=monitors.len()).contains(&monitor) {
        return Err("esse monitor não existe, veja os números em `listar`".into());
    }
    let monitor = monitors.swap_remove(monitor - 1);
    let wanted = adapter.unwrap_or_default().to_lowercase();
    let mut adapters = encoding_adapters()?;
    adapters.retain(|adapter| adapter.name.to_lowercase().contains(&wanted));
    let adapter = screen::adapter_for(&monitor, adapters);
    let adapter = adapter.ok_or("nenhuma placa com esse nome codifica H.264")?;
    Ok((monitor, adapter))
}

fn transmit_screen(
    session: &Session,
    monitor: usize,
    window: Option<usize>,
    adapter: Option<String>,
    quality: Quality,
    open_browser: bool,
    duration: Duration,
) -> Result<()> {
    let (monitor, adapter) = choose(monitor, adapter)?;
    let window = match window {
        Some(number) => {
            let mut windows = windows()?;
            if !(1..=windows.len()).contains(&number) {
                return Err("essa janela não existe, veja os números em `listar`".into());
            }
            Some(windows.swap_remove(number - 1))
        }
        None => None,
    };
    let (name, input) = match &window {
        Some(window) => (&window.title, Input::Window(window)),
        None => (&monitor.name, Input::Screen(&monitor)),
    };

    println!("VOCÊ ESTÁ TRANSMITINDO {name} só para este PC.");
    println!("Assista em {}", Role::Viewer.url());
    if open_browser {
        let _ = Command::new("explorer").arg(Role::Viewer.url()).spawn();
    }
    let report = transmit::run(
        session,
        &adapter,
        input,
        quality.settings(),
        duration,
        |line| println!("  {line}"),
    )?;
    show(&report);
    Ok(())
}

fn show(report: &Report) {
    let (freezes, frozen) = report.freezes();
    let last = report.viewer.last().cloned().unwrap_or_default();
    println!("  codificador: {}", report.encoder);
    println!(
        "  imagens novas da captura: {:.1} por segundo",
        report.captured_fps
    );
    println!(
        "  enviados: {:.1} fps, {:.1} Mbps",
        report.encoded_fps, report.megabits
    );
    println!(
        "  no navegador: {:.1} fps em média, {:.1} no pior segundo, {}x{} ({})",
        report.viewer_fps(),
        report.worst_viewer_fps(),
        last.width,
        last.height,
        last.decoder
    );
    let (deviation, decode) = report.viewer_timing();
    println!("  regularidade no navegador: varia {deviation:.1} ms, decodifica em {decode:.1} ms");
    let (most, worst) = report.slowest_steps();
    println!("  captura e conversão: 99% em até {most:.1} ms, pior {worst:.1} ms");
    println!("  travadas: {freezes} ({frozen:.1} s)");
    println!(
        "  pacotes perdidos: {}, reenviados: {}, pedidos de quadro-chave: {}",
        last.packets_lost, last.retransmitted, last.key_requests
    );
    println!(
        "  quadros-chave: {}, maior quadro: {} KB",
        report.key_frames,
        report.largest / 1000
    );
    println!(
        "  pulados: {}, recusados pelo SDK: {}",
        report.skipped, report.refused
    );
    println!("  processador: {:.1}%", report.cpu);
}

fn selftest(
    server: &std::path::Path,
    only: Option<String>,
    from_window: bool,
    duration: Duration,
) -> Result<()> {
    let only = only.unwrap_or_default().to_lowercase();
    let session = Session::start(server)?;
    let stage = from_window
        .then(|| stage::Stage::open(stage::GAME))
        .transpose()?;
    let mut passed = true;
    for adapter in encoding_adapters()? {
        if !adapter.name.to_lowercase().contains(&only) {
            continue;
        }
        println!("\n{}", adapter.name);
        let run = |duration| {
            transmit::run(
                &session,
                &adapter,
                match &stage {
                    Some(stage) => Input::Window(&stage.window),
                    None => Input::Pattern,
                },
                Quality::FullHd60.settings(),
                duration,
                |line| println!("  {line}"),
            )
        };
        // Separado da medida: sem conseguir ver, o intruso pede quadros-chave sem parar,
        // e isso esconde travadas que o espectador teria sozinho.
        let encrypted = {
            let _viewer = Browser::open(Role::Viewer)?;
            let _intruder = Browser::open(Role::Intruder)?;
            run(INTRUDER_TIME)
        };
        let result = encrypted.and_then(|encrypted| {
            let _viewer = Browser::open(Role::Viewer)?;
            Ok((run(duration)?, encrypted.intruder))
        });
        match result {
            Ok((report, intruder)) => {
                show(&report);
                for (ok, text) in checks(&report, &intruder) {
                    println!("  {} {text}", if ok { "OK   " } else { "FALHA" });
                    passed &= ok;
                }
            }
            Err(error) => {
                println!("  FALHA {error}");
                passed = false;
            }
        }
    }
    println!("\n{}", if passed { "PASSOU" } else { "FALHOU" });
    passed.then_some(()).ok_or("o autoteste não passou".into())
}

/// Cores do padrão de teste, na ordem em que a página as mede.
const PATTERN_COLORS: [[u8; 3]; 4] = [[204, 0, 0], [0, 204, 0], [0, 0, 204], [128, 128, 128]];
const COLOR_TOLERANCE: u8 = 12;

fn checks(report: &Report, intruder: &[Stats]) -> Vec<(bool, String)> {
    let last = report.viewer.last().cloned().unwrap_or_default();
    let intruder = intruder.last().cloned().unwrap_or_default();
    let fps = report.viewer_fps();
    let colors_match = last.colors.len() == PATTERN_COLORS.len()
        && last
            .colors
            .iter()
            .flatten()
            .zip(PATTERN_COLORS.iter().flatten())
            .all(|(seen, sent)| seen.abs_diff(*sent) <= COLOR_TOLERANCE);
    vec![
        (
            fps >= MIN_FPS,
            format!("{fps:.1} fps no navegador (mínimo {MIN_FPS})"),
        ),
        (
            report.freezes().0 == 0,
            format!("{} travadas", report.freezes().0),
        ),
        (
            (last.width, last.height) == (1920, 1080),
            format!("imagem em {}x{}", last.width, last.height),
        ),
        (colors_match, format!("cores recebidas: {:?}", last.colors)),
        (
            intruder.bytes > 0 && intruder.decoded == 0,
            format!(
                "com a chave errada: {} bytes recebidos, {} quadros vistos",
                intruder.bytes, intruder.decoded
            ),
        ),
    ]
}
