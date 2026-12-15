//! Process checks. Windows uses Win32 calls; Linux reads /proc.
//! No tasklist, no PowerShell, no external tools in the hot path.

#[cfg(windows)]
mod win;
#[cfg(unix)]
mod unix;

#[cfg(windows)]
use win as sys;
#[cfg(unix)]
use unix as sys;

pub fn alive(pid: u32) -> bool {
    sys::alive(pid)
}

pub fn memory(pid: u32) -> u64 {
    sys::memory(pid)
}

pub fn soft_stop(pid: u32) {
    sys::soft_stop(pid)
}

/// Bring the profile's real window to the front. False when no window is found
/// or the OS refuses the focus change.
pub fn focus(pid: u32) -> bool {
    let mut pids = descendants(pid);
    pids.push(pid);
    sys::focus(&pids)
}

pub fn terminate(pid: u32) -> bool {
    sys::terminate(pid)
}

pub fn process_count() -> usize {
    sys::table().len()
}

fn descendants_in(table: &[(u32, u32)], pid: u32) -> Vec<u32> {
    let mut out: Vec<u32> = Vec::new();
    let mut frontier = vec![pid];
    while let Some(cur) = frontier.pop() {
        for (p, pp) in table {
            if *pp == cur && *p != cur && *p != pid && !out.contains(p) {
                out.push(*p);
                frontier.push(*p);
            }
        }
    }
    out
}

/// All child and grandchild pids of a process.
pub fn descendants(pid: u32) -> Vec<u32> {
    descendants_in(&sys::table(), pid)
}

fn tree_memory_in(table: &[(u32, u32)], pid: u32) -> u64 {
    let mut total = memory(pid);
    for child in descendants_in(table, pid) {
        total += memory(child);
    }
    total
}

/// Memory of the process plus all its children.
pub fn tree_memory(pid: u32) -> u64 {
    tree_memory_in(&sys::table(), pid)
}

/// Memory for several process trees with one process table scan.
pub fn tree_memory_many(pids: &[u32]) -> Vec<u64> {
    if pids.is_empty() {
        return Vec::new();
    }
    let table = sys::table();
    pids.iter().map(|p| tree_memory_in(&table, *p)).collect()
}
