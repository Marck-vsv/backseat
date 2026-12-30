//! Árvore de processos. Lógica pura: recebe um retrato pronto dos processos.

use std::collections::{HashMap, HashSet};

pub type Pid = u32;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Process {
    pub pid: Pid,
    pub parent_pid: Pid,
    pub name: String,
    /// Data de criação em unidades de 100 ns. `None` se o Windows negou a consulta.
    pub created: Option<u64>,
}

#[derive(Debug, Default)]
pub struct ProcessTree {
    processes: HashMap<Pid, Process>,
    children: HashMap<Pid, Vec<Pid>>,
    /// Já fecharam, mas ainda ligam os descendentes vivos aos ancestrais.
    closed: HashSet<Pid>,
}

impl ProcessTree {
    pub fn new(processes: impl IntoIterator<Item = Process>) -> Self {
        let mut tree = Self::default();
        for process in processes {
            // O PID 0 é o processo ocioso, que consta como pai dele mesmo.
            if process.pid != 0 {
                tree.children
                    .entry(process.parent_pid)
                    .or_default()
                    .push(process.pid);
                tree.processes.insert(process.pid, process);
            }
        }
        tree
    }

    /// Guarda da leitura anterior os processos que fecharam e deixaram filhos.
    /// Sem isso, o filho de um programa excluído voltaria a entrar no som quando
    /// o pai fechasse.
    pub fn remember_closed(&mut self, previous: &Self) {
        let mut pending: Vec<Pid> = self.processes.keys().copied().collect();
        while let Some(pid) = pending.pop() {
            let parent_pid = self.processes[&pid].parent_pid;
            if self.processes.contains_key(&parent_pid) {
                continue;
            }
            let Some(parent) = previous.parent(pid) else {
                continue;
            };
            // O PID do filho também pode ter sido reutilizado entre as leituras.
            if previous.get(pid) != self.get(pid) {
                continue;
            }
            self.children
                .entry(parent.parent_pid)
                .or_default()
                .push(parent.pid);
            self.closed.insert(parent.pid);
            self.processes.insert(parent.pid, parent.clone());
            pending.push(parent.pid);
        }
    }

    pub fn is_running(&self, pid: Pid) -> bool {
        self.processes.contains_key(&pid) && !self.closed.contains(&pid)
    }

    pub fn get(&self, pid: Pid) -> Option<&Process> {
        self.processes.get(&pid)
    }

    pub fn iter(&self) -> impl Iterator<Item = &Process> {
        self.processes.values()
    }

    /// O Windows reutiliza PIDs: um "pai" criado depois do filho é outro processo.
    /// Sem as duas datas não dá para desmentir a ligação, então ela vale.
    fn is_real_link(parent: &Process, child: &Process) -> bool {
        match (parent.created, child.created) {
            (Some(parent), Some(child)) => parent <= child,
            _ => true,
        }
    }

    pub fn parent(&self, pid: Pid) -> Option<&Process> {
        let child = self.get(pid)?;
        self.get(child.parent_pid)
            .filter(|parent| Self::is_real_link(parent, child))
    }

    /// Ancestrais confirmados, do mais próximo ao mais distante.
    pub fn ancestors(&self, pid: Pid) -> Vec<Pid> {
        let mut found = Vec::new();
        let mut current = pid;
        while let Some(parent) = self.parent(current) {
            // Sem as datas, PIDs reutilizados podem formar um ciclo.
            if parent.pid == pid || found.contains(&parent.pid) {
                break;
            }
            found.push(parent.pid);
            current = parent.pid;
        }
        found
    }

    /// Todos os que apontam para esta árvore pelo PID do pai, mesmo que a data
    /// desminta. A Microsoft não documenta se a captura confere a data, então
    /// esta visão serve para decidir se é seguro capturar a árvore inteira.
    pub fn possible_descendants(&self, root: Pid) -> HashSet<Pid> {
        let mut found = HashSet::new();
        let mut pending = vec![root];
        while let Some(current) = pending.pop() {
            for &pid in self.children.get(&current).into_iter().flatten() {
                if pid != root && found.insert(pid) {
                    pending.push(pid);
                }
            }
        }
        found
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn process(pid: Pid, parent_pid: Pid, created: impl Into<Option<u64>>) -> Process {
        Process {
            pid,
            parent_pid,
            name: format!("p{pid}.exe"),
            created: created.into(),
        }
    }

    #[test]
    fn follows_grandchildren() {
        let tree = ProcessTree::new([process(1, 0, 1), process(2, 1, 2), process(3, 2, 3)]);
        assert_eq!(tree.possible_descendants(1), HashSet::from([2, 3]));
        assert_eq!(tree.ancestors(3), vec![2, 1]);
    }

    #[test]
    fn reused_parent_pid_is_not_a_parent() {
        // O pai original do 2 morreu, e o PID 1 foi para um processo mais novo.
        let tree = ProcessTree::new([process(1, 0, 50), process(2, 1, 10), process(3, 2, 20)]);
        assert!(tree.parent(2).is_none());
        assert_eq!(tree.possible_descendants(1), HashSet::from([2, 3]));
    }

    #[test]
    fn unknown_creation_date_keeps_the_link() {
        let tree = ProcessTree::new([process(1, 0, None), process(2, 1, 10)]);
        assert_eq!(tree.ancestors(2), vec![1]);
    }

    #[test]
    fn closed_parents_keep_the_family_together() {
        let first = ProcessTree::new([process(1, 0, 1), process(2, 1, 2), process(3, 2, 3)]);
        // O 1 e o 2 fecham em momentos diferentes.
        let mut second = ProcessTree::new([process(1, 0, 1), process(3, 2, 3)]);
        second.remember_closed(&first);
        let mut third = ProcessTree::new([process(3, 2, 3)]);
        third.remember_closed(&second);
        assert_eq!(third.ancestors(3), vec![2, 1]);
        assert!(third.is_running(3) && !third.is_running(2) && !third.is_running(1));
        // Quem fechou sem deixar filhos é esquecido.
        let mut fourth = ProcessTree::new([process(9, 0, 9)]);
        fourth.remember_closed(&third);
        assert!(fourth.get(2).is_none());
    }

    #[test]
    fn cycles_terminate() {
        let tree = ProcessTree::new([process(1, 2, None), process(2, 1, None)]);
        assert_eq!(tree.ancestors(1), vec![2]);
        assert_eq!(tree.possible_descendants(1), HashSet::from([2]));
    }
}
