mod analysis;
mod recording;
mod report;
mod selftest;
mod win;

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Duration;

use backseat_capture::sound::selection::{self, Rules, normalize_name};
use backseat_capture::sound::{browser_tabs, init_com, mixer, processes, sessions};
use clap::{Args, Parser, Subcommand};

type Result<T> = std::result::Result<T, String>;

/// Protótipo que grava o som do PC sem o Discord e sem eco.
#[derive(Parser)]
#[command(version)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Mostra os programas com sessão de som e se cada um entra ou fica de fora
    Listar(Filter),
    /// Mistura os programas permitidos e grava um WAV
    Gravar {
        #[arg(long, default_value_t = 30, value_parser = clap::value_parser!(u64).range(1..))]
        segundos: u64,
        #[arg(long, default_value = "teste.wav")]
        saida: PathBuf,
        #[command(flatten)]
        filter: Filter,
    },
    /// Diz em quais navegadores o Discord está aberto, também numa aba em segundo plano
    Abas,
    /// Mede, com tons gerados pelo próprio probe, se a exclusão funciona
    Autoteste,
    /// Processo auxiliar do autoteste
    #[command(hide = true)]
    Tom {
        #[arg(long)]
        hz: f64,
        #[arg(long, default_value_t = win::tone::AMPLITUDE)]
        volume: f32,
        #[arg(long, default_value_t = 0)]
        espera_ms: u64,
        #[arg(long, default_value_t = 0)]
        silencio_ms: u64,
        #[arg(long, default_value_t = 30_000)]
        vida_ms: u64,
        #[arg(last = true)]
        proximo: Vec<OsString>,
    },
}

#[derive(Args)]
struct Filter {
    /// Tira um programa e os filhos dele (pode repetir)
    #[arg(long, value_name = "NOME.EXE")]
    excluir: Vec<String>,
    /// Só este programa e os filhos dele, como no som de uma janela (pode repetir)
    #[arg(long, value_name = "NOME.EXE")]
    somente: Vec<String>,
}

impl Filter {
    fn rules(&self) -> Rules {
        let mut rules = Rules::new(std::process::id());
        rules.excluded = self.excluir.iter().map(|n| normalize_name(n)).collect();
        rules.only = self.somente.iter().map(|n| normalize_name(n)).collect();
        rules
    }
}

fn main() -> ExitCode {
    let result = init_com()
        .map_err(|error| error.to_string())
        .and_then(|()| match Cli::parse().command {
            Command::Listar(filter) => list(&filter.rules()),
            Command::Gravar {
                segundos,
                saida,
                filter,
            } => record(&filter.rules(), Duration::from_secs(segundos), &saida),
            Command::Abas => {
                let start = std::time::Instant::now();
                let found = browser_tabs::with_discord().map_err(|e| e.to_string())?;
                println!("Discord aberto em: {found:?} ({:.0?})", start.elapsed());
                Ok(())
            }
            Command::Autoteste => match selftest::run()? {
                true => Ok(()),
                false => Err("o autoteste não passou".into()),
            },
            Command::Tom {
                hz,
                volume,
                espera_ms,
                silencio_ms,
                vida_ms,
                proximo,
            } => selftest::run_helper(hz, volume, [espera_ms, silencio_ms, vida_ms], &proximo),
        });
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("erro: {error}");
            ExitCode::FAILURE
        }
    }
}

fn list(rules: &Rules) -> Result<()> {
    let sessions = sessions::list().map_err(|e| format!("ao listar as sessões: {e}"))?;
    let tree = processes::snapshot().map_err(|e| format!("ao listar os processos: {e}"))?;
    let mut devices: BTreeMap<_, BTreeSet<String>> = BTreeMap::new();
    for session in &sessions.list {
        let state = if session.playing { "tocando" } else { "parado" };
        let text = format!("{}, {state}", session.device);
        devices.entry(session.pid).or_default().insert(text);
    }
    let decisions = selection::select(&tree, &devices.keys().copied().collect(), rules);
    for (pid, decision) in &decisions {
        println!("{}", report::program(&tree, *pid));
        println!("  {}", report::decision(&tree, decision));
        for device in &devices[pid] {
            println!("  {device}");
        }
    }
    if decisions.is_empty() {
        println!("Nenhum programa com sessão de som.");
    }
    if sessions.errors.is_empty() {
        Ok(())
    } else {
        Err(sessions.errors.join("; "))
    }
}

fn record(rules: &Rules, duration: Duration, path: &Path) -> Result<()> {
    let spec = hound::WavSpec {
        channels: 2,
        sample_rate: mixer::SAMPLE_RATE,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let failed = |error: hound::Error| format!("ao gravar {}: {error}", path.display());
    let mut wav = hound::WavWriter::create(path, spec).map_err(failed)?;
    let (mut peak, mut unsaved) = (0.0f32, 0);
    let mut log = |line: String| println!("{line}");
    let summary = recording::record(rules, duration, &mut log, |frames| {
        for sample in frames.iter().flatten() {
            peak = peak.max(sample.abs());
            wav.write_sample((sample * i16::MAX as f32).round() as i16)
                .map_err(failed)?;
        }
        // Atualiza o cabeçalho a cada segundo, para o Ctrl+C não perder a gravação.
        unsaved += frames.len();
        if unsaved >= mixer::SAMPLE_RATE as usize {
            unsaved = 0;
            wav.flush().map_err(failed)?;
        }
        Ok(())
    })?;
    wav.finalize().map_err(failed)?;

    let decibels = |value: f32| 20.0 * value.max(1e-7).log10();
    println!("Gravado em {}", path.display());
    println!("  pico: {:.1} dB", decibels(peak));
    println!(
        "  maior redução do limitador: {:.1} dB",
        -decibels(summary.lowest_gain)
    );
    println!("  capturas realinhadas: {}", summary.mixer.realignments);
    println!("  quadros atrasados: {}", summary.mixer.late_frames);
    match summary.errors {
        0 => Ok(()),
        count => Err(format!(
            "a gravação terminou, mas com {count} erro(s) acima"
        )),
    }
}
