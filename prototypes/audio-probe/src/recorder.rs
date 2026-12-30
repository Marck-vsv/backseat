//! Junta seleção, capturas e mixer durante uma gravação.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

use crate::mixer::{Frame, Limiter, Mixer, MixerStats, SAMPLE_RATE, SourceId};
use crate::process_tree::{Pid, ProcessTree};
use crate::report;
use crate::selection::{Decision, Reason, Rules, select};
use crate::win::loopback::{Capture, Content, Packet};
use crate::win::{clock_100ns, processes, sessions};

const SCAN_INTERVAL: Duration = Duration::from_millis(500);
const TICK: Duration = Duration::from_millis(20);
/// Espera antes de fechar cada trecho, para dar tempo de os pacotes chegarem.
const HOLD_BACK: i64 = SAMPLE_RATE as i64 / 5;
/// Depois de tantas falhas seguidas, o programa fica fora até o fim.
const MAX_FAILURES: u32 = 3;

/// PID e data de criação, porque o Windows reutiliza PIDs.
type ProcessKey = (Pid, Option<u64>);

struct Active {
    key: ProcessKey,
    name: String,
    _capture: Capture,
}

#[derive(Debug, Default)]
pub struct Summary {
    /// Erros mostrados durante a gravação. Vazio se tudo entrou como devia.
    pub errors: u32,
    pub mixer: MixerStats,
    pub lowest_gain: f32,
}

struct Recorder<'a> {
    rules: &'a Rules,
    log: &'a mut dyn FnMut(String),
    origin: u64,
    mixer: Mixer,
    sender: Sender<Packet>,
    packets: Receiver<Packet>,
    next_source: SourceId,
    active: HashMap<SourceId, Active>,
    /// Quem já teve sessão continua capturado até fechar, para não perder o
    /// começo de cada som em programas que abrem e fecham sessões.
    known: BTreeSet<ProcessKey>,
    failures: HashMap<ProcessKey, u32>,
    decisions: BTreeMap<Pid, Decision>,
    tree: ProcessTree,
    errors: u32,
}

/// Grava por `duration` e entrega o som já limitado para `sink`.
pub fn record(
    rules: &Rules,
    duration: Duration,
    log: &mut dyn FnMut(String),
    mut sink: impl FnMut(&[Frame]) -> Result<(), String>,
) -> Result<Summary, String> {
    let (sender, packets) = mpsc::channel();
    let mut recorder = Recorder {
        rules,
        log,
        origin: clock_100ns(),
        mixer: Mixer::default(),
        sender,
        packets,
        next_source: 0,
        active: HashMap::new(),
        known: BTreeSet::new(),
        failures: HashMap::new(),
        decisions: BTreeMap::new(),
        tree: ProcessTree::default(),
        errors: 0,
    };
    let mut limiter = Limiter::new();
    let total = (duration.as_secs_f64() * SAMPLE_RATE as f64) as i64;
    let mut next_scan = Instant::now();
    while recorder.mixer.position() < total {
        if Instant::now() >= next_scan {
            next_scan = Instant::now() + SCAN_INTERVAL;
            recorder.scan()?;
        }
        recorder.receive();
        let until = (recorder.now() - HOLD_BACK).min(total);
        let mut frames = recorder.mixer.drain_until(until);
        limiter.process(&mut frames);
        sink(&frames)?;
        std::thread::sleep(TICK);
    }
    Ok(Summary {
        errors: recorder.errors,
        mixer: recorder.mixer.stats(),
        lowest_gain: limiter.lowest_gain,
    })
}

impl Recorder<'_> {
    fn frame_at(&self, clock: u64) -> i64 {
        let elapsed = clock as i128 - self.origin as i128;
        (elapsed * SAMPLE_RATE as i128 / 10_000_000) as i64
    }

    fn now(&self) -> i64 {
        self.frame_at(clock_100ns())
    }

    fn say(&mut self, text: String) {
        let seconds = self.now() as f64 / SAMPLE_RATE as f64;
        (self.log)(format!("[{seconds:6.1}s] {text}"));
    }

    fn fail(&mut self, text: String) {
        self.errors += 1;
        self.say(format!("ERRO: {text}"));
    }

    fn receive(&mut self) {
        while let Ok(Packet { source, content }) = self.packets.try_recv() {
            match content {
                Content::Audio { clock, frames } => {
                    let at = clock.map(|clock| self.frame_at(clock));
                    self.mixer.push(source, at, &frames);
                }
                Content::Failed(error) => {
                    if let Some(active) = self.active.remove(&source) {
                        self.mixer.end_source(source, self.now());
                        *self.failures.entry(active.key).or_default() += 1;
                        self.fail(format!("a captura de {} parou: {error}", active.name));
                    }
                }
            }
        }
    }

    fn scan(&mut self) -> Result<(), String> {
        // Sem a lista de processos não dá para garantir o filtro: melhor parar.
        let mut tree = processes::snapshot().map_err(|e| format!("ao listar os processos: {e}"))?;
        tree.remember_closed(&self.tree);
        match sessions::list() {
            Ok(sessions) => {
                for error in sessions.errors {
                    self.fail(error);
                }
                for session in sessions.list {
                    let created = tree.get(session.pid).and_then(|p| p.created);
                    self.known.insert((session.pid, created));
                }
            }
            Err(error) => self.fail(format!("ao listar as sessões: {error}")),
        }
        self.known.retain(|&(pid, created)| {
            pid == 0
                || (tree.is_running(pid) && tree.get(pid).is_some_and(|p| p.created == created))
        });
        let pids = self.known.iter().map(|&(pid, _)| pid).collect();
        let decisions = select(&tree, &pids, self.rules);
        self.log_changes(&tree, &decisions);
        self.apply(&tree, &decisions);
        self.decisions = decisions;
        self.tree = tree;
        Ok(())
    }

    fn log_changes(&mut self, tree: &ProcessTree, decisions: &BTreeMap<Pid, Decision>) {
        for (pid, decision) in decisions {
            // Quem não foi pedido só polui a tela.
            let quiet = *decision == Decision::Skip(Reason::NotRequested);
            if !quiet && self.decisions.get(pid) != Some(decision) {
                let program = report::program(tree, *pid);
                self.say(format!("{program}: {}", report::decision(tree, decision)));
            }
        }
    }

    fn apply(&mut self, tree: &ProcessTree, decisions: &BTreeMap<Pid, Decision>) {
        let key = |pid: Pid| (pid, tree.get(pid).and_then(|p| p.created));

        // Quem passou a ser proibido sai antes de tudo, junto com o som ainda não entregue.
        let forbidden = self.sources_where(|active| {
            key(active.key.0) == active.key
                && matches!(decisions.get(&active.key.0), Some(Decision::Skip(_)))
        });
        for source in forbidden {
            self.mixer.end_source(source, self.mixer.position());
            self.active.remove(&source);
        }

        let mut started = Vec::new();
        for (&pid, _) in decisions.iter().filter(|(_, d)| **d == Decision::Capture) {
            let key = key(pid);
            let failures = self.failures.get(&key).copied().unwrap_or(0);
            if failures >= MAX_FAILURES || self.active.values().any(|a| a.key == key) {
                continue;
            }
            let source = self.next_source;
            self.next_source += 1;
            let name = report::program(tree, pid);
            match Capture::start(pid, source, self.sender.clone()) {
                Ok(capture) => {
                    let active = Active {
                        key,
                        name,
                        _capture: capture,
                    };
                    self.active.insert(source, active);
                    started.push((source, pid));
                }
                Err(error) => {
                    *self.failures.entry(key).or_default() += 1;
                    self.fail(format!("não deu para capturar {name}: {error}"));
                }
            }
        }

        // Troca entre pai e filho: um termina no mesmo quadro em que o outro começa.
        let cut = self.now();
        let mut handed_over = Vec::new();
        let replaced = self.sources_where(|active| {
            let pid = active.key.0;
            match decisions.get(&pid) {
                _ if key(pid) != active.key => true,
                Some(Decision::Capture) => false,
                // Se a captura do pai falhou, o filho continua com a dele.
                Some(Decision::CoveredBy(top)) => started.iter().any(|(_, started)| started == top),
                _ => true,
            }
        });
        for source in replaced {
            if let Some(active) = self.active.remove(&source) {
                handed_over.push(active.key.0);
            }
            self.mixer.end_source(source, cut);
        }
        for (source, pid) in started {
            let was_covered = matches!(self.decisions.get(&pid),
                Some(Decision::CoveredBy(top)) if handed_over.contains(top));
            let covers = handed_over
                .iter()
                .any(|old| decisions.get(old) == Some(&Decision::CoveredBy(pid)));
            let from = if was_covered || covers {
                cut
            } else {
                self.mixer.position()
            };
            self.mixer.add_source(source, from);
        }
    }

    fn sources_where(&self, matches: impl Fn(&Active) -> bool) -> Vec<SourceId> {
        self.active
            .iter()
            .filter(|(_, active)| matches(active))
            .map(|(&source, _)| source)
            .collect()
    }
}
