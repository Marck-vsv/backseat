//! Joins selection, captures and mixer into a live stream of sound.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::ops::ControlFlow;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

use super::loopback::{Capture, Content, Packet};
use super::mixer::{Frame, Limiter, Mixer, MixerStats, SAMPLE_RATE, SourceId};
use super::process_tree::{Pid, ProcessTree};
use super::selection::{Decision, Reason, Rules, select};
use super::{clock_100ns, processes, sessions};

const SCAN_INTERVAL: Duration = Duration::from_millis(500);
const TICK: Duration = Duration::from_millis(10);
/// After this many failures, the program stays out until the end.
const MAX_FAILURES: u32 = 3;

pub enum Event<'a> {
    /// What happens to a program, whenever it changes.
    Decided {
        tree: &'a ProcessTree,
        pid: Pid,
        decision: &'a Decision,
    },
    /// A program or an output is missing from the sound. The rest goes on.
    Failed(String),
}

/// PID and creation time, because Windows reuses PIDs.
type ProcessKey = (Pid, Option<u64>);

struct Active {
    key: ProcessKey,
    name: String,
    _capture: Capture,
}

#[derive(Debug, Default)]
pub struct Summary {
    pub mixer: MixerStats,
    pub lowest_gain: f32,
}

struct Recorder<'a> {
    rules: &'a Rules,
    observe: &'a mut dyn FnMut(Event),
    origin: u64,
    mixer: Mixer,
    sender: Sender<Packet>,
    packets: Receiver<Packet>,
    next_source: SourceId,
    active: HashMap<SourceId, Active>,
    /// Whoever had a session stays captured until it closes, to not lose the start of each
    /// sound in programs that open and close sessions.
    known: BTreeSet<ProcessKey>,
    failures: HashMap<ProcessKey, u32>,
    decisions: BTreeMap<Pid, Decision>,
    tree: ProcessTree,
}

/// Gives `sink` the sound, already limited, until it breaks. `hold_back` is how long each
/// part waits for late packets: it is delay for whoever listens. Needs COM on the thread.
pub fn record(
    rules: &Rules,
    hold_back: Duration,
    observe: &mut dyn FnMut(Event),
    mut sink: impl FnMut(&[Frame]) -> ControlFlow<()>,
) -> Result<Summary, String> {
    let (sender, packets) = mpsc::channel();
    let mut recorder = Recorder {
        rules,
        observe,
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
    };
    let hold_back = (hold_back.as_secs_f64() * SAMPLE_RATE as f64) as i64;
    let mut limiter = Limiter::new();
    let mut next_scan = Instant::now();
    loop {
        if Instant::now() >= next_scan {
            next_scan = Instant::now() + SCAN_INTERVAL;
            recorder.scan()?;
        }
        recorder.receive();
        let mut frames = recorder.mixer.drain_until(recorder.now() - hold_back);
        limiter.process(&mut frames);
        if sink(&frames).is_break() {
            return Ok(Summary {
                mixer: recorder.mixer.stats(),
                lowest_gain: limiter.lowest_gain,
            });
        }
        std::thread::sleep(TICK);
    }
}

impl Recorder<'_> {
    fn frame_at(&self, clock: u64) -> i64 {
        let elapsed = clock as i128 - self.origin as i128;
        (elapsed * SAMPLE_RATE as i128 / 10_000_000) as i64
    }

    fn now(&self) -> i64 {
        self.frame_at(clock_100ns())
    }

    fn fail(&mut self, text: String) {
        (self.observe)(Event::Failed(text));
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
                        self.fail(format!("the capture of {} stopped: {error}", active.name));
                    }
                }
            }
        }
    }

    fn scan(&mut self) -> Result<(), String> {
        // Without the process list nothing guarantees the filter: better to stop.
        let mut tree = processes::snapshot().map_err(|e| format!("listing the processes: {e}"))?;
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
            Err(error) => self.fail(format!("listing the sound sessions: {error}")),
        }
        self.known.retain(|&(pid, created)| {
            pid == 0
                || (tree.is_running(pid) && tree.get(pid).is_some_and(|p| p.created == created))
        });
        let pids = self.known.iter().map(|&(pid, _)| pid).collect();
        let decisions = select(&tree, &pids, self.rules);
        self.report_changes(&tree, &decisions);
        self.apply(&tree, &decisions);
        self.decisions = decisions;
        self.tree = tree;
        Ok(())
    }

    fn report_changes(&mut self, tree: &ProcessTree, decisions: &BTreeMap<Pid, Decision>) {
        for (&pid, decision) in decisions {
            let quiet = *decision == Decision::Skip(Reason::NotRequested);
            if !quiet && self.decisions.get(&pid) != Some(decision) {
                (self.observe)(Event::Decided {
                    tree,
                    pid,
                    decision,
                });
            }
        }
    }

    fn apply(&mut self, tree: &ProcessTree, decisions: &BTreeMap<Pid, Decision>) {
        let key = |pid: Pid| (pid, tree.get(pid).and_then(|p| p.created));

        // Whoever became forbidden leaves first, along with the sound not yet given out.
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
            let name = tree.get(pid).map(|p| p.name.clone()).unwrap_or_default();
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
                    self.fail(format!("could not capture {name}: {error}"));
                }
            }
        }

        // Handover between parent and child: one ends on the same frame the other starts.
        let cut = self.now();
        let mut handed_over = Vec::new();
        let replaced = self.sources_where(|active| {
            let pid = active.key.0;
            match decisions.get(&pid) {
                _ if key(pid) != active.key => true,
                Some(Decision::Capture) => false,
                // If the capture of the parent failed, the child keeps its own.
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
