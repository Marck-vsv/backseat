//! Mede com tons se a seleção e a captura funcionam de verdade no Windows.
//!
//! Cada tom sai de um processo auxiliar, que é uma cópia deste executável.
//! Cada corrente vive num grupo que o Windows encerra junto com o autoteste.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::sync::mpsc;
use std::time::Duration;

use crate::analysis::tone_level_db;
use crate::recording;
use crate::win::job::Job;
use backseat_capture::sound::loopback::{Capture, Content};
use backseat_capture::sound::mixer::{Frame, Mixer, SAMPLE_RATE};
use backseat_capture::sound::process_tree::Pid;
use backseat_capture::sound::selection::Rules;
use backseat_capture::sound::{clock_100ns, init_com};

/// Diferença máxima entre dois tons que deviam sair iguais.
const MAX_DIFFERENCE_DB: f64 = 1.5;
/// Quanto um tom excluído precisa ficar abaixo dos outros.
const MIN_REJECTION_DB: f64 = 40.0;
/// Trava para nenhum auxiliar ficar tocando se algo der errado.
const HELPER_LIFETIME_MS: u64 = 30_000;

/// Processo auxiliar: toca um tom e, se pedido, abre o próximo da corrente como filho.
pub fn run_helper(
    frequency: f64,
    volume: f32,
    [delay_ms, silence_ms, lifetime_ms]: [u64; 3],
    next: &[OsString],
) -> Result<(), String> {
    let lifetime = Duration::from_millis(lifetime_ms);
    let next = next.to_vec();
    let spawner = std::thread::spawn(move || {
        if let Some((program, arguments)) = next.split_first() {
            std::thread::sleep(Duration::from_millis(delay_ms));
            Command::new(program).args(arguments).spawn().map(drop)
        } else {
            Ok(())
        }
    });
    if frequency > 0.0 {
        std::thread::sleep(Duration::from_millis(silence_ms));
        crate::win::tone::play(frequency, lifetime, volume).map_err(|e| e.to_string())?;
    } else {
        std::thread::sleep(lifetime);
    }
    match spawner.join() {
        Ok(result) => result.map_err(|e| e.to_string()),
        Err(_) => Err("falha ao abrir o próximo auxiliar".into()),
    }
}

/// Cópias do executável com os nomes que cada cenário precisa.
struct Stage {
    folder: PathBuf,
}

impl Stage {
    fn new() -> Result<Self, String> {
        let folder = std::env::temp_dir().join(format!("audio-probe-{}", std::process::id()));
        std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
        Ok(Self { folder })
    }

    fn program(&self, name: &str) -> Result<PathBuf, String> {
        let path = self.folder.join(name);
        if !path.exists() {
            let own = std::env::current_exe().map_err(|e| e.to_string())?;
            std::fs::copy(own, &path).map_err(|e| e.to_string())?;
        }
        Ok(path)
    }

    /// Abre uma corrente de auxiliares, cada um filho do anterior.
    fn chain(&self, links: &[Link]) -> Result<Helper, String> {
        let mut arguments: Vec<OsString> = Vec::new();
        for (index, link) in links.iter().enumerate() {
            if index > 0 {
                arguments.push("--".into());
            }
            arguments.push(self.program(link.name)?.into());
            arguments.push("tom".into());
            arguments.push(format!("--hz={}", link.frequency).into());
            arguments.push(format!("--espera-ms={}", link.child_delay_ms).into());
            arguments.push(format!("--vida-ms={}", link.lifetime_ms).into());
            arguments.push(format!("--silencio-ms={}", link.silence_ms).into());
        }
        let mut child = Command::new(&arguments[0])
            .args(&arguments[1..])
            .spawn()
            .map_err(|e| format!("ao abrir um auxiliar: {e}"))?;
        match Job::with(&child) {
            Ok(job) => Ok(Helper {
                child,
                job: Some(job),
            }),
            Err(error) => {
                let _ = child.kill();
                Err(format!("ao agrupar os auxiliares: {error}"))
            }
        }
    }
}

impl Drop for Stage {
    fn drop(&mut self) {
        // O executável só pode ser apagado depois que o processo termina.
        for _ in 0..20 {
            if std::fs::remove_dir_all(&self.folder).is_ok() {
                return;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        eprintln!("aviso: não deu para apagar {}", display(&self.folder));
    }
}

fn display(path: &Path) -> String {
    path.display().to_string()
}

struct Link<'a> {
    name: &'a str,
    frequency: u32,
    /// Espera antes de abrir o próximo da corrente.
    child_delay_ms: u64,
    /// Espera antes de tocar.
    silence_ms: u64,
    lifetime_ms: u64,
}

fn link(name: &str, frequency: u32) -> Link<'_> {
    Link {
        name,
        frequency,
        child_delay_ms: 0,
        silence_ms: 0,
        lifetime_ms: HELPER_LIFETIME_MS,
    }
}

/// Ao sair de escopo, encerra a corrente inteira.
struct Helper {
    child: Child,
    job: Option<Job>,
}

impl Drop for Helper {
    fn drop(&mut self) {
        drop(self.job.take());
        let _ = self.child.wait();
    }
}

fn rules() -> Rules {
    let own = std::process::id();
    let mut rules = Rules::new(own);
    // A única regra desligada: os tons são filhos do probe.
    rules.exclude_own_children = false;
    // Os outros programas do PC não podem sujar a medida.
    rules.only_under = vec![own];
    rules
}

fn record(rules: &Rules, seconds: f64) -> Result<Vec<Frame>, String> {
    let mut recording = Vec::new();
    let mut log = |line: String| println!("    {line}");
    let duration = Duration::from_secs_f64(seconds);
    let summary = recording::record(rules, duration, &mut log, |frames| {
        recording.extend_from_slice(frames);
        Ok(())
    })?;
    if summary.errors > 0 {
        return Err(format!("{} erro(s) durante a gravação", summary.errors));
    }
    Ok(recording)
}

/// Grava um processo direto, sem as regras. Prova que o tom excluído tocou mesmo.
fn record_directly(pid: Pid, seconds: f64) -> Result<Vec<Frame>, String> {
    init_com().map_err(|e| e.to_string())?;
    let (sender, packets) = mpsc::channel();
    let origin = clock_100ns();
    let capture = Capture::start(pid, 0, sender)?;
    std::thread::sleep(Duration::from_secs_f64(seconds));
    drop(capture);
    let mut mixer = Mixer::default();
    mixer.add_source(0, 0);
    for packet in packets {
        match packet.content {
            Content::Audio { clock, frames } => {
                let at = clock.map(|c| (c.saturating_sub(origin) * 48 / 10_000) as i64);
                mixer.push(0, at, &frames);
            }
            Content::Failed(error) => return Err(error),
        }
    }
    Ok(mixer.drain_until((seconds * SAMPLE_RATE as f64) as i64))
}

fn slice(recording: &[Frame], from: f64, to: f64) -> &[Frame] {
    let at = |seconds: f64| ((seconds * SAMPLE_RATE as f64) as usize).min(recording.len());
    &recording[at(from)..at(to)]
}

/// Resultado de um cenário, com cada verificação mostrada na tela.
struct Checks {
    passed: bool,
}

impl Checks {
    fn check(&mut self, passed: bool, text: String) {
        println!("  {} {text}", if passed { "OK   " } else { "FALHA" });
        self.passed &= passed;
    }

    fn present(&mut self, audio: &[Frame], frequency: u32) -> f64 {
        // Longe do piso e perto do volume em que o auxiliar toca.
        let level = tone_level_db(audio, frequency as f64);
        self.check(
            level > -60.0,
            format!("{frequency} Hz aparece ({level:.1} dB)"),
        );
        level
    }

    fn absent(&mut self, audio: &[Frame], frequency: u32, reference: f64) {
        let below = reference - tone_level_db(audio, frequency as f64);
        self.check(
            below >= MIN_REJECTION_DB,
            format!("{frequency} Hz fica {below:.1} dB abaixo (mínimo {MIN_REJECTION_DB})"),
        );
    }

    /// O tom não some nem dobra. Uma falha curta é aceita: duas capturas do mesmo som
    /// diferem em até uns 10 ms, e o Windows pula 10 ms quando um processo fecha.
    fn steady(&mut self, audio: &[Frame], frequency: u32) {
        const BLOCK_MS: usize = 50;
        const MAX_GLITCH_MS: usize = 100;
        let expected = tone_level_db(&audio[..SAMPLE_RATE as usize / 2], frequency as f64);
        let (mut longest, mut current) = (0, 0);
        for block in audio.chunks(SAMPLE_RATE as usize * BLOCK_MS / 1000) {
            let level = tone_level_db(block, frequency as f64);
            let wrong = (level - expected).abs() > MAX_DIFFERENCE_DB;
            current = if wrong { current + BLOCK_MS } else { 0 };
            longest = longest.max(current);
        }
        self.check(
            longest <= MAX_GLITCH_MS,
            format!("{frequency} Hz contínuo, maior falha {longest} ms (máximo {MAX_GLITCH_MS})"),
        );
    }

    fn equal(&mut self, first: (u32, f64), second: (u32, f64)) {
        let difference = (first.1 - second.1).abs();
        self.check(
            difference <= MAX_DIFFERENCE_DB,
            format!(
                "{} e {} Hz com {difference:.2} dB de diferença (máximo {MAX_DIFFERENCE_DB})",
                first.0, second.0
            ),
        );
    }
}

type Scenario = fn(&Stage, &mut Checks) -> Result<(), String>;

/// Devolve `true` se todos os cenários passaram.
pub fn run() -> Result<bool, String> {
    let scenarios: [(&str, Scenario); 9] = [
        ("Tons da especificação", specification),
        ("Discord entre um lançador e um jogo", discord_in_the_middle),
        ("Programas abertos no meio da gravação", opened_later),
        (
            "Discord aberto dentro de um programa já capturado",
            discord_opened_later,
        ),
        ("Netos, com o processo do meio fechando", grandchild),
        ("Pai que fecha e deixa o filho tocando", parent_closes),
        ("Pai que só toca depois do filho", parent_plays_later),
        (
            "Programa excluído que fecha e deixa o filho tocando",
            excluded_closes,
        ),
        (
            "Programas desligados no “Tudo”, e “Um programa”",
            chosen_programs,
        ),
    ];
    let stage = Stage::new()?;
    let mut all_passed = true;
    for (index, (name, scenario)) in scenarios.into_iter().enumerate() {
        println!("\n{}. {name}", index + 1);
        let mut checks = Checks { passed: true };
        if let Err(error) = scenario(&stage, &mut checks) {
            checks.check(false, error);
        }
        all_passed &= checks.passed;
    }
    println!("\n{}", if all_passed { "PASSOU" } else { "FALHOU" });
    Ok(all_passed)
}

fn specification(stage: &Stage, checks: &mut Checks) -> Result<(), String> {
    let _allowed = stage.chain(&[link("tom-pai.exe", 440), link("tom-filho.exe", 660)])?;
    let excluded = stage.chain(&[link("tom-excluido.exe", 1000)])?;
    std::thread::sleep(Duration::from_millis(700));
    let mut rules = rules();
    rules.excluded = vec!["tom-excluido.exe".into()];

    let pid = excluded.child.id();
    let control = std::thread::spawn(move || record_directly(pid, 4.0));
    let recording = record(&rules, 4.0)?;
    let control = control.join().map_err(|_| "o controle falhou")??;

    let audio = slice(&recording, 1.0, 4.0);
    let parent = checks.present(audio, 440);
    let child = checks.present(audio, 660);
    checks.equal((440, parent), (660, child));
    checks.absent(audio, 1000, parent.min(child));
    let level = tone_level_db(slice(&control, 1.0, 3.5), 1000.0);
    checks.check(
        (level - parent).abs() <= MAX_DIFFERENCE_DB,
        format!("controle: 1000 Hz estava tocando de verdade ({level:.1} dB)"),
    );
    Ok(())
}

fn discord_in_the_middle(stage: &Stage, checks: &mut Checks) -> Result<(), String> {
    let _chain = stage.chain(&[
        link("tom-lancador.exe", 550),
        link("Discord.exe", 1000),
        link("tom-jogo.exe", 770),
    ])?;
    std::thread::sleep(Duration::from_millis(700));
    let recording = record(&rules(), 4.0)?;
    let audio = slice(&recording, 1.0, 4.0);
    let game = checks.present(audio, 770);
    checks.absent(audio, 1000, game);
    // O som do lançador se perde: a API não separa o pai do filho excluído.
    checks.absent(audio, 550, game);
    Ok(())
}

fn opened_later(stage: &Stage, checks: &mut Checks) -> Result<(), String> {
    let _parent = stage.chain(&[
        Link {
            child_delay_ms: 2500,
            ..link("tom-pai.exe", 440)
        },
        link("tom-filho.exe", 660),
    ])?;
    std::thread::sleep(Duration::from_millis(700));
    std::thread::scope(|scope| {
        let late = scope.spawn(|| {
            std::thread::sleep(Duration::from_millis(1500));
            let helper = stage.chain(&[link("tom-novo.exe", 880)]);
            std::thread::sleep(Duration::from_millis(4500));
            helper.map(drop)
        });
        let recording = record(&rules(), 5.0)?;
        let before = slice(&recording, 0.5, 1.4);
        let reference = checks.present(before, 440);
        checks.absent(before, 660, reference);
        checks.absent(before, 880, reference);
        let after = slice(&recording, 3.5, 5.0);
        let parent = checks.present(after, 440);
        let child = checks.present(after, 660);
        let new = checks.present(after, 880);
        checks.equal((440, parent), (660, child));
        checks.equal((440, parent), (880, new));
        late.join().map_err(|_| "o auxiliar atrasado falhou")?
    })
}

fn discord_opened_later(stage: &Stage, checks: &mut Checks) -> Result<(), String> {
    let _chain = stage.chain(&[
        Link {
            child_delay_ms: 2300,
            ..link("tom-lancador.exe", 440)
        },
        link("Discord.exe", 1000),
    ])?;
    std::thread::sleep(Duration::from_millis(700));
    let recording = record(&rules(), 5.0)?;
    let reference = checks.present(slice(&recording, 0.5, 1.5), 440);
    checks.absent(slice(&recording, 3.0, 5.0), 1000, reference);

    // Quanto tempo o Discord ficou audível até a varredura seguinte.
    const WINDOW: usize = SAMPLE_RATE as usize / 100;
    let leaked = recording
        .chunks(WINDOW)
        .filter(|chunk| tone_level_db(chunk, 1000.0) > reference - 12.0)
        .count();
    println!(
        "  INFO  vazamento medido até a varredura seguinte: {} ms",
        leaked * 10
    );
    Ok(())
}

/// A captura do Windows não alcança os netos. Aqui eles não podem sumir, e se
/// outra versão do Windows alcançar, o volume dobrado reprova o teste.
fn grandchild(stage: &Stage, checks: &mut Checks) -> Result<(), String> {
    let _chain = stage.chain(&[
        link("tom-pai.exe", 440),
        Link {
            lifetime_ms: 2500,
            ..link("tom-filho.exe", 660)
        },
        link("tom-neto.exe", 880),
    ])?;
    std::thread::sleep(Duration::from_millis(700));
    let recording = record(&rules(), 5.0)?;
    let before = slice(&recording, 0.3, 1.3);
    let parent = checks.present(before, 440);
    for frequency in [660, 880] {
        let level = checks.present(before, frequency);
        checks.equal((440, parent), (frequency, level));
    }
    let after = slice(&recording, 3.0, 5.0);
    checks.absent(after, 660, parent);
    checks.steady(slice(&recording, 0.3, 5.0), 440);
    checks.steady(slice(&recording, 0.3, 5.0), 880);
    Ok(())
}

fn parent_closes(stage: &Stage, checks: &mut Checks) -> Result<(), String> {
    let _chain = stage.chain(&[
        Link {
            lifetime_ms: 2500,
            ..link("tom-pai.exe", 440)
        },
        link("tom-filho.exe", 660),
    ])?;
    std::thread::sleep(Duration::from_millis(700));
    let recording = record(&rules(), 5.0)?;
    let reference = checks.present(slice(&recording, 0.3, 1.3), 440);
    checks.absent(slice(&recording, 3.0, 5.0), 440, reference);
    checks.steady(slice(&recording, 0.3, 5.0), 660);
    Ok(())
}

fn parent_plays_later(stage: &Stage, checks: &mut Checks) -> Result<(), String> {
    let _chain = stage.chain(&[
        Link {
            silence_ms: 2500,
            ..link("tom-pai.exe", 440)
        },
        link("tom-filho.exe", 660),
    ])?;
    std::thread::sleep(Duration::from_millis(700));
    let recording = record(&rules(), 5.0)?;
    let reference = checks.present(slice(&recording, 3.0, 5.0), 440);
    checks.absent(slice(&recording, 0.3, 1.3), 440, reference);
    checks.steady(slice(&recording, 0.3, 5.0), 660);
    Ok(())
}

fn excluded_closes(stage: &Stage, checks: &mut Checks) -> Result<(), String> {
    let _allowed = stage.chain(&[link("tom-pai.exe", 440)])?;
    let _excluded = stage.chain(&[
        Link {
            lifetime_ms: 2500,
            ..link("tom-excluido.exe", 1000)
        },
        link("tom-orfao.exe", 880),
    ])?;
    std::thread::sleep(Duration::from_millis(700));
    let mut rules = rules();
    rules.excluded = vec!["tom-excluido.exe".into()];
    let recording = record(&rules, 5.0)?;
    let reference = checks.present(slice(&recording, 0.3, 5.0), 440);
    for (from, to) in [(0.3, 1.3), (3.0, 5.0)] {
        checks.absent(slice(&recording, from, to), 880, reference);
    }
    checks.absent(slice(&recording, 0.3, 1.3), 1000, reference);
    Ok(())
}

/// Os dois modos da tela de escolha em que a pessoa aponta programas, ao mesmo tempo.
fn chosen_programs(stage: &Stage, checks: &mut Checks) -> Result<(), String> {
    let _chain = stage.chain(&[link("tom-lancador.exe", 550), link("tom-jogo.exe", 770)])?;
    let _music = stage.chain(&[link("tom-musica.exe", 880)])?;
    let _other = stage.chain(&[link("tom-outro.exe", 660)])?;
    std::thread::sleep(Duration::from_millis(700));
    let without = Rules {
        muted: vec!["tom-lancador.exe".into(), "tom-musica.exe".into()],
        ..rules()
    };
    let only = Rules {
        only: vec!["tom-jogo.exe".into()],
        ..rules()
    };
    let (without, only) = std::thread::scope(|scope| {
        let only = scope.spawn(move || {
            init_com().map_err(|e| e.to_string())?;
            record(&only, 4.0)
        });
        let without = record(&without, 4.0);
        let only = only.join().map_err(|_| "a segunda gravação falhou")?;
        Ok::<_, String>((without?, only?))
    })?;
    println!("  “Tudo”, sem o lançador e sem a música:");
    let audio = slice(&without, 1.0, 4.0);
    let game = checks.present(audio, 770);
    let other = checks.present(audio, 660);
    checks.equal((770, game), (660, other));
    checks.absent(audio, 550, game);
    checks.absent(audio, 880, game);
    println!("  “Um programa”, o jogo:");
    let audio = slice(&only, 1.0, 4.0);
    let alone = checks.present(audio, 770);
    checks.equal((770, game), (770, alone));
    for frequency in [550, 660, 880] {
        checks.absent(audio, frequency, alone);
    }
    Ok(())
}
