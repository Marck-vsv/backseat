//! Decides which programs get into the sound. Pure logic, without calls to Windows.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use super::process_tree::{Pid, Process, ProcessTree};

/// Excluded by name, one process at a time: a game opened by Discord gets in.
const DISCORD: [&str; 4] = [
    "discord.exe",
    "discordptb.exe",
    "discordcanary.exe",
    "discorddevelopment.exe",
];

/// Parent of almost everything that people open. Capturing its tree would capture the
/// whole desktop, including a Discord opened later.
const SHELL: &str = "explorer.exe";

#[derive(Debug, Clone)]
pub struct Rules {
    pub own_pid: Pid,
    /// Only the self-test turns it off, because the tones are children of the probe itself.
    pub exclude_own_children: bool,
    /// Names that stay out with their whole tree.
    pub excluded: Vec<String>,
    /// Names that stay out one process at a time: a game opened by one of them still gets in.
    pub muted: Vec<String>,
    /// If not empty, only these programs and their children get in.
    pub only: Vec<String>,
    /// Only children of these processes. The self-test uses it to ignore the rest of the PC.
    pub only_under: Vec<Pid>,
}

impl Rules {
    pub fn new(own_pid: Pid) -> Self {
        Self {
            own_pid,
            exclude_own_children: true,
            excluded: Vec::new(),
            muted: Vec::new(),
            only: Vec::new(),
            only_under: Vec::new(),
        }
    }
}

/// Plays the sound of other programs, in a process of its own below them.
const EMBEDDED: &str = "msedgewebview2.exe";

/// The program that people see behind a process.
pub fn program_of(tree: &ProcessTree, pid: Pid) -> Option<&Process> {
    let is_embedded = |process: &Process| process.name.eq_ignore_ascii_case(EMBEDDED);
    let process = tree.get(pid)?;
    if !is_embedded(process) {
        return Some(process);
    }
    let ancestors = tree.ancestors(pid);
    let mut above = ancestors.iter().filter_map(|&pid| tree.get(pid));
    above.find(|above| !is_embedded(above)).or(Some(process))
}

/// Takes `game` and `Game.EXE` as `game.exe`.
pub fn normalize_name(name: &str) -> String {
    let name = name.trim().to_lowercase();
    if name.ends_with(".exe") {
        name
    } else {
        format!("{name}.exe")
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Decision {
    Capture,
    /// Already in, through the capture of its direct parent.
    CoveredBy(Pid),
    Skip(Reason),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reason {
    SystemSounds,
    ProcessGone,
    Discord,
    OwnApp,
    ExcludedByUser,
    NotRequested,
    Shell,
    /// Capturing this program would bring this excluded process along.
    ContainsExcluded(Pid),
}

fn exclusion(tree: &ProcessTree, rules: &Rules, process: &Process) -> Option<Reason> {
    let ancestors = tree.ancestors(process.pid);
    let name = process.name.to_lowercase();
    if process.pid == rules.own_pid
        || (rules.exclude_own_children && ancestors.contains(&rules.own_pid))
    {
        return Some(Reason::OwnApp);
    }
    if DISCORD.contains(&name.as_str()) {
        return Some(Reason::Discord);
    }
    let is_muted = |name: &str| rules.muted.iter().any(|n| n.eq_ignore_ascii_case(name));
    if !rules.muted.is_empty() && program_of(tree, process.pid).is_some_and(|p| is_muted(&p.name)) {
        return Some(Reason::ExcludedByUser);
    }
    let excluded = |name: &str| rules.excluded.iter().any(|n| n.eq_ignore_ascii_case(name));
    let by_ancestor = ancestors
        .iter()
        .filter_map(|&pid| tree.get(pid))
        .any(|ancestor| excluded(&ancestor.name));
    (excluded(&name) || by_ancestor).then_some(Reason::ExcludedByUser)
}

/// For the picture, where each window belongs to a single process. An unknown one stays out.
pub fn stays_out(tree: &ProcessTree, rules: &Rules, pid: Pid) -> bool {
    tree.get(pid)
        .is_none_or(|process| exclusion(tree, rules, process).is_some())
}

fn is_requested(tree: &ProcessTree, rules: &Rules, process: &Process) -> bool {
    let ancestors = tree.ancestors(process.pid);
    let in_scope =
        rules.only_under.is_empty() || ancestors.iter().any(|pid| rules.only_under.contains(pid));
    let named = |pid: Pid| {
        tree.get(pid)
            // Almost everything is below the shell.
            .filter(|p| !p.name.eq_ignore_ascii_case(SHELL))
            .is_some_and(|p| rules.only.iter().any(|n| n.eq_ignore_ascii_case(&p.name)))
    };
    let matches =
        rules.only.is_empty() || named(process.pid) || ancestors.iter().any(|&pid| named(pid));
    in_scope && matches
}

/// `sessions` are the PIDs with a sound session. PID 0 is the system sounds.
pub fn select(
    tree: &ProcessTree,
    sessions: &BTreeSet<Pid>,
    rules: &Rules,
) -> BTreeMap<Pid, Decision> {
    // Silent ones count too, because they can play something at any time.
    let excluded: HashSet<Pid> = tree
        .iter()
        .filter(|process| tree.is_running(process.pid))
        .filter(|process| exclusion(tree, rules, process).is_some())
        .map(|process| process.pid)
        .collect();

    let mut decisions = BTreeMap::new();
    for &pid in sessions {
        decisions.insert(pid, decide_alone(tree, rules, &excluded, pid));
    }

    // Measured on Windows 11 (build 26300): the capture brings the process and its direct
    // children, but not the grandchildren. So only the direct parent covers someone, and
    // its decision has to come first.
    let mut captured: Vec<Pid> = decisions
        .iter()
        .filter(|(_, decision)| **decision == Decision::Capture)
        .map(|(&pid, _)| pid)
        .collect();
    captured.sort_by_key(|&pid| tree.ancestors(pid).len());
    for pid in captured {
        if let Some(parent) = tree.parent(pid)
            && decisions.get(&parent.pid) == Some(&Decision::Capture)
        {
            decisions.insert(pid, Decision::CoveredBy(parent.pid));
        }
    }
    decisions
}

/// Decision without looking at the other sessions.
fn decide_alone(tree: &ProcessTree, rules: &Rules, excluded: &HashSet<Pid>, pid: Pid) -> Decision {
    if pid == 0 {
        return Decision::Skip(Reason::SystemSounds);
    }
    let Some(process) = tree.get(pid).filter(|_| tree.is_running(pid)) else {
        return Decision::Skip(Reason::ProcessGone);
    };
    if let Some(reason) = exclusion(tree, rules, process) {
        return Decision::Skip(reason);
    }
    if !is_requested(tree, rules, process) {
        return Decision::Skip(Reason::NotRequested);
    }
    if process.name.eq_ignore_ascii_case(SHELL) {
        return Decision::Skip(Reason::Shell);
    }
    let blocked_by = tree
        .possible_descendants(pid)
        .into_iter()
        .filter(|pid| excluded.contains(pid))
        .min();
    match blocked_by {
        Some(pid) => Decision::Skip(Reason::ContainsExcluded(pid)),
        None => Decision::Capture,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Decision::*;

    const OWN: Pid = 900;

    /// (pid, parent, name), in order of creation.
    fn tree(processes: &[(Pid, Pid, &str)]) -> ProcessTree {
        ProcessTree::new(
            processes
                .iter()
                .enumerate()
                .map(|(index, &(pid, parent_pid, name))| Process {
                    pid,
                    parent_pid,
                    name: name.into(),
                    created: Some(index as u64),
                }),
        )
    }

    fn run(tree: &ProcessTree, sessions: &[Pid], rules: &Rules) -> BTreeMap<Pid, Decision> {
        select(tree, &sessions.iter().copied().collect(), rules)
    }

    fn rules() -> Rules {
        Rules::new(OWN)
    }

    #[test]
    fn all_discord_builds_are_excluded_ignoring_case() {
        let tree = tree(&[
            (1, 0, "Discord.exe"),
            (2, 0, "DiscordPTB.exe"),
            (3, 0, "DiscordCanary.exe"),
            (4, 0, "DISCORDDEVELOPMENT.EXE"),
        ]);
        let result = run(&tree, &[1, 2, 3, 4], &rules());
        assert!(result.values().all(|d| *d == Skip(Reason::Discord)));
    }

    #[test]
    fn a_muted_program_does_not_take_what_it_opened() {
        let tree = tree(&[
            (1, 0, "steam.exe"),
            (2, 1, "jogo.exe"),
            (3, 0, "Teams.exe"),
            (4, 3, "msedgewebview2.exe"),
            (5, 4, "msedgewebview2.exe"),
        ]);
        let muted = |names: &[&str]| Rules {
            muted: names.iter().map(|name| name.to_string()).collect(),
            ..rules()
        };
        let result = run(&tree, &[1, 2, 5], &muted(&["Steam.exe", "teams.exe"]));
        assert_eq!(result[&1], Skip(Reason::ExcludedByUser));
        assert_eq!(result[&2], Capture);
        assert_eq!(result[&5], Skip(Reason::ExcludedByUser));
        let result = run(&tree, &[1, 2], &muted(&["jogo.exe"]));
        assert_eq!(result[&1], Skip(Reason::ContainsExcluded(2)));
    }

    #[test]
    fn only_the_shell_brings_nothing() {
        let tree = tree(&[(1, 0, "explorer.exe"), (2, 1, "musica.exe")]);
        let only = Rules {
            only: vec!["explorer.exe".into()],
            ..rules()
        };
        let result = run(&tree, &[1, 2], &only);
        assert!(result.values().all(|d| matches!(d, Skip(_))));
    }

    #[test]
    fn windows_follow_the_same_exclusions() {
        let tree = tree(&[
            (1, 0, "Discord.exe"),
            (2, 1, "jogo.exe"),
            (OWN, 0, "backseat.exe"),
            (3, OWN, "msedgewebview2.exe"),
        ]);
        let out = [1, 2, OWN, 3, 77].map(|pid| stays_out(&tree, &rules(), pid));
        assert_eq!(out, [true, false, true, true, true]);
    }

    #[test]
    fn game_opened_by_discord_is_allowed() {
        let tree = tree(&[
            (1, 0, "Discord.exe"),
            (2, 1, "Discord.exe"),
            (3, 1, "jogo.exe"),
        ]);
        let result = run(&tree, &[2, 3], &rules());
        assert_eq!(result[&2], Skip(Reason::Discord));
        assert_eq!(result[&3], Capture);
    }

    #[test]
    fn own_app_is_excluded_with_all_children() {
        let tree = tree(&[
            (OWN, 0, "probe.exe"),
            (2, OWN, "webview.exe"),
            (3, 2, "webview.exe"),
        ]);
        let result = run(&tree, &[OWN, 3], &rules());
        assert_eq!(result[&OWN], Skip(Reason::OwnApp));
        assert_eq!(result[&3], Skip(Reason::OwnApp));
    }

    #[test]
    fn selftest_mode_allows_children_but_not_the_probe() {
        let tree = tree(&[(OWN, 0, "probe.exe"), (2, OWN, "tom.exe")]);
        let mut rules = rules();
        rules.exclude_own_children = false;
        let result = run(&tree, &[OWN, 2], &rules);
        assert_eq!(result[&OWN], Skip(Reason::OwnApp));
        assert_eq!(result[&2], Capture);
    }

    #[test]
    fn a_capture_covers_direct_children_only() {
        let tree = tree(&[
            (1, 0, "a.exe"),
            (2, 1, "b.exe"),
            (3, 2, "c.exe"),
            (4, 3, "d.exe"),
        ]);
        let result = run(&tree, &[1, 2, 3, 4], &rules());
        assert_eq!(result[&1], Capture);
        assert_eq!(result[&2], CoveredBy(1));
        // 2 has no capture of its own, so it does not cover 3.
        assert_eq!(result[&3], Capture);
        assert_eq!(result[&4], CoveredBy(3));
    }

    #[test]
    fn grandchild_of_a_silent_parent_is_captured() {
        let tree = tree(&[(1, 0, "a.exe"), (2, 1, "b.exe"), (3, 2, "c.exe")]);
        let result = run(&tree, &[1, 3], &rules());
        assert_eq!(result[&1], Capture);
        assert_eq!(result[&3], Capture);
    }

    #[test]
    fn siblings_are_captured_separately() {
        let tree = tree(&[(1, 0, "lancador.exe"), (2, 1, "a.exe"), (3, 1, "b.exe")]);
        let result = run(&tree, &[2, 3], &rules());
        assert_eq!(result[&2], Capture);
        assert_eq!(result[&3], Capture);
    }

    #[test]
    fn tree_with_excluded_process_is_split() {
        let tree = tree(&[
            (1, 0, "lancador.exe"),
            (2, 1, "Discord.exe"),
            (3, 1, "jogo.exe"),
            (4, 3, "ajudante.exe"),
        ]);
        // Discord has no sound session yet, but already prevents capturing the parent.
        let result = run(&tree, &[1, 3, 4], &rules());
        assert_eq!(result[&1], Skip(Reason::ContainsExcluded(2)));
        assert_eq!(result[&3], Capture);
        assert_eq!(result[&4], CoveredBy(3));
    }

    #[test]
    fn terminal_that_opened_the_probe_is_not_captured() {
        let tree = tree(&[(1, 0, "terminal.exe"), (OWN, 1, "probe.exe")]);
        let result = run(&tree, &[1], &rules());
        assert_eq!(result[&1], Skip(Reason::ContainsExcluded(OWN)));
    }

    #[test]
    fn explorer_is_never_captured_but_its_children_are() {
        let tree = tree(&[(1, 0, "Explorer.EXE"), (2, 1, "jogo.exe")]);
        let result = run(&tree, &[1, 2], &rules());
        assert_eq!(result[&1], Skip(Reason::Shell));
        assert_eq!(result[&2], Capture);
    }

    #[test]
    fn user_exclusion_removes_the_whole_tree() {
        let tree = tree(&[
            (1, 0, "Musica.exe"),
            (2, 1, "filho.exe"),
            (3, 0, "jogo.exe"),
        ]);
        let mut rules = rules();
        rules.excluded = vec![normalize_name("MUSICA")];
        let result = run(&tree, &[1, 2, 3], &rules);
        assert_eq!(result[&1], Skip(Reason::ExcludedByUser));
        assert_eq!(result[&2], Skip(Reason::ExcludedByUser));
        assert_eq!(result[&3], Capture);
    }

    #[test]
    fn only_mode_keeps_one_program_and_its_children() {
        let tree = tree(&[
            (1, 0, "navegador.exe"),
            (2, 1, "audio.exe"),
            (3, 0, "jogo.exe"),
            (4, 1, "Discord.exe"),
        ]);
        let mut rules = rules();
        rules.only = vec![normalize_name("navegador")];
        let result = run(&tree, &[2, 3, 4], &rules);
        assert_eq!(result[&2], Capture);
        assert_eq!(result[&3], Skip(Reason::NotRequested));
        // Asking for a program does not lift the fixed exclusions.
        assert_eq!(result[&4], Skip(Reason::Discord));
    }

    #[test]
    fn reused_pid_does_not_make_a_game_part_of_the_own_app() {
        // The app was born after the game and got the PID of its dead parent.
        let tree = tree(&[(2, OWN, "jogo.exe"), (OWN, 0, "probe.exe")]);
        assert_eq!(run(&tree, &[2], &rules())[&2], Capture);
    }

    #[test]
    fn reused_pid_with_discord_below_is_not_captured() {
        // The date denies the link, but Windows may not check it when capturing.
        let tree = tree(&[(2, 1, "Discord.exe"), (1, 0, "jogo.exe")]);
        assert_eq!(
            run(&tree, &[1], &rules())[&1],
            Skip(Reason::ContainsExcluded(2))
        );
    }

    #[test]
    fn exclusion_survives_the_parent_closing() {
        let before = tree(&[(1, 0, "musica.exe"), (2, 1, "filho.exe")]);
        let mut after = ProcessTree::new(before.iter().filter(|p| p.pid == 2).cloned());
        let mut rules = rules();
        rules.excluded = vec!["musica.exe".into()];
        assert_eq!(run(&after, &[2], &rules)[&2], Capture);
        after.remember_closed(&before);
        assert_eq!(run(&after, &[2], &rules)[&2], Skip(Reason::ExcludedByUser));
    }

    #[test]
    fn system_sounds_and_dead_processes_stay_out() {
        let result = run(&tree(&[]), &[0, 77], &rules());
        assert_eq!(result[&0], Skip(Reason::SystemSounds));
        assert_eq!(result[&77], Skip(Reason::ProcessGone));
    }
}
