//! Process tree. Pure logic: it takes a snapshot of the processes.

use std::collections::{HashMap, HashSet};

pub type Pid = u32;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Process {
    pub pid: Pid,
    pub parent_pid: Pid,
    pub name: String,
    /// Creation time in 100 ns. `None` if Windows refused to tell.
    pub created: Option<u64>,
}

#[derive(Debug, Default)]
pub struct ProcessTree {
    processes: HashMap<Pid, Process>,
    children: HashMap<Pid, Vec<Pid>>,
    /// Already closed, but still link living descendants to their ancestors.
    closed: HashSet<Pid>,
}

impl ProcessTree {
    pub fn new(processes: impl IntoIterator<Item = Process>) -> Self {
        let mut tree = Self::default();
        for process in processes {
            // PID 0 is the idle process, which is its own parent.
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

    /// Keeps, from the previous snapshot, the processes that closed and left children.
    /// Without it, the child of an excluded program would get back into the sound when
    /// the parent closed.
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
            // The PID of the child may also have been reused between snapshots.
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

    /// Windows reuses PIDs: a "parent" created after the child is another process.
    /// Without both dates the link cannot be denied, so it counts.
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

    /// Confirmed ancestors, from the closest to the farthest.
    pub fn ancestors(&self, pid: Pid) -> Vec<Pid> {
        let mut found = Vec::new();
        let mut current = pid;
        while let Some(parent) = self.parent(current) {
            // Without the dates, reused PIDs can form a cycle.
            if parent.pid == pid || found.contains(&parent.pid) {
                break;
            }
            found.push(parent.pid);
            current = parent.pid;
        }
        found
    }

    /// Everyone that points to this tree by the parent PID, even if the date denies it.
    /// Microsoft does not document if the capture checks the date, so this view decides if
    /// it is safe to capture the whole tree.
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
        // The original parent of 2 died, and PID 1 went to a newer process.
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
        // 1 and 2 close at different times.
        let mut second = ProcessTree::new([process(1, 0, 1), process(3, 2, 3)]);
        second.remember_closed(&first);
        let mut third = ProcessTree::new([process(3, 2, 3)]);
        third.remember_closed(&second);
        assert_eq!(third.ancestors(3), vec![2, 1]);
        assert!(third.is_running(3) && !third.is_running(2) && !third.is_running(1));
        // Whoever closed without leaving children is forgotten.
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
