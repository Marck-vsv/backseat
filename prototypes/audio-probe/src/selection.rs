//! Decide quais programas entram no som. Lógica pura, sem chamadas ao Windows.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use crate::process_tree::{Pid, Process, ProcessTree};

/// Excluídos pelo nome, um processo de cada vez: um jogo aberto pelo Discord entra.
const DISCORD: [&str; 4] = [
    "discord.exe",
    "discordptb.exe",
    "discordcanary.exe",
    "discorddevelopment.exe",
];

/// Pai de quase tudo que a pessoa abre. Capturar a árvore dele seria capturar o
/// desktop inteiro, inclusive um Discord aberto depois.
const SHELL: &str = "explorer.exe";

#[derive(Debug, Clone)]
pub struct Rules {
    pub own_pid: Pid,
    /// Só o autoteste desliga, porque os tons são filhos do próprio probe.
    pub exclude_own_children: bool,
    /// Nomes que saem com toda a árvore (`--excluir`).
    pub excluded: Vec<String>,
    /// Se não for vazio, só estes programas e os filhos deles entram (`--somente`).
    pub only: Vec<String>,
    /// Limita aos filhos destes processos. O autoteste usa para ignorar o resto do PC.
    pub only_under: Vec<Pid>,
}

impl Rules {
    pub fn new(own_pid: Pid) -> Self {
        Self {
            own_pid,
            exclude_own_children: true,
            excluded: Vec::new(),
            only: Vec::new(),
            only_under: Vec::new(),
        }
    }
}

/// Aceita `jogo` e `Jogo.EXE` como `jogo.exe`.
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
    /// Já entra pela captura do pai direto.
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
    /// Capturar este programa traria junto o processo excluído indicado.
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
    let excluded = |name: &str| rules.excluded.iter().any(|n| n.eq_ignore_ascii_case(name));
    let by_ancestor = ancestors
        .iter()
        .filter_map(|&pid| tree.get(pid))
        .any(|ancestor| excluded(&ancestor.name));
    (excluded(&name) || by_ancestor).then_some(Reason::ExcludedByUser)
}

fn is_requested(tree: &ProcessTree, rules: &Rules, process: &Process) -> bool {
    let ancestors = tree.ancestors(process.pid);
    let in_scope =
        rules.only_under.is_empty() || ancestors.iter().any(|pid| rules.only_under.contains(pid));
    let named = |pid: Pid| {
        tree.get(pid)
            .is_some_and(|p| rules.only.iter().any(|n| n.eq_ignore_ascii_case(&p.name)))
    };
    let matches =
        rules.only.is_empty() || named(process.pid) || ancestors.iter().any(|&pid| named(pid));
    in_scope && matches
}

/// `sessions` são os PIDs com sessão de som. O PID 0 são os sons do sistema.
pub fn select(
    tree: &ProcessTree,
    sessions: &BTreeSet<Pid>,
    rules: &Rules,
) -> BTreeMap<Pid, Decision> {
    // Conta também quem está calado agora, porque pode tocar som a qualquer momento.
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

    // Medido no Windows 11 (build 26300): a captura traz o processo e os filhos
    // diretos, mas não os netos. Por isso só o pai direto cobre alguém, e a
    // decisão dele precisa sair antes.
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

/// Decisão sem olhar para as outras sessões.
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

    /// (pid, pai, nome). A ordem na lista é a ordem de criação.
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
        // O 2 não tem captura própria, então não cobre o 3.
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
        // O Discord ainda não tem sessão de som, mas já impede a captura do pai.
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
        // Pedir um programa não anula as exclusões fixas.
        assert_eq!(result[&4], Skip(Reason::Discord));
    }

    #[test]
    fn reused_pid_does_not_make_a_game_part_of_the_own_app() {
        // O probe nasceu depois do jogo e ganhou o PID do pai morto dele.
        let tree = tree(&[(2, OWN, "jogo.exe"), (OWN, 0, "probe.exe")]);
        assert_eq!(run(&tree, &[2], &rules())[&2], Capture);
    }

    #[test]
    fn reused_pid_with_discord_below_is_not_captured() {
        // A data desmente a ligação, mas não sabemos se a captura do Windows confere.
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
