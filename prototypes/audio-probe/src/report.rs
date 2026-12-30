//! Textos mostrados na tela.

use backseat_capture::sound::process_tree::{Pid, ProcessTree};
use backseat_capture::sound::selection::{Decision, Reason};

pub fn program(tree: &ProcessTree, pid: Pid) -> String {
    match tree.get(pid) {
        Some(process) => format!("{} ({pid})", process.name),
        None if pid == 0 => "sons do sistema".into(),
        None => format!("processo {pid}"),
    }
}

pub fn decision(tree: &ProcessTree, decision: &Decision) -> String {
    match decision {
        Decision::Capture => "entra".into(),
        Decision::CoveredBy(pid) => format!("entra junto com {}", program(tree, *pid)),
        Decision::Skip(reason) => format!("fora: {}", self::reason(tree, reason)),
    }
}

fn reason(tree: &ProcessTree, reason: &Reason) -> String {
    match reason {
        Reason::SystemSounds => "sons do sistema, sem um programa dono".into(),
        Reason::ProcessGone => "o processo já fechou".into(),
        Reason::Discord => "é o Discord".into(),
        Reason::OwnApp => "é o próprio probe ou um filho dele".into(),
        Reason::ExcludedByUser => "excluído com --excluir".into(),
        Reason::NotRequested => "não foi pedido".into(),
        Reason::Shell => {
            "é o Windows Explorer, pai de quase todos os programas (os filhos entram)".into()
        }
        Reason::ContainsExcluded(pid) => format!(
            "a captura traria junto {}, que está excluído",
            program(tree, *pid)
        ),
    }
}
