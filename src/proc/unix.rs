//! Linux process calls through /proc and signals. No external tools.

use std::fs;

/// True when the pid exists. EPERM means it exists but belongs to another user.
pub fn alive(pid: u32) -> bool {
    if pid == 0 {
        return false;
    }
    let r = unsafe { libc::kill(pid as libc::pid_t, 0) };
    if r == 0 {
        return true;
    }
    std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
}

/// Resident set size of one process in bytes.
pub fn memory(pid: u32) -> u64 {
    let text = match fs::read_to_string(format!("/proc/{}/status", pid)) {
        Ok(t) => t,
        Err(_) => return 0,
    };
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("VmRSS:") {
            let kb: u64 = rest
                .split_whitespace()
                .next()
                .and_then(|v| v.parse().ok())
                .unwrap_or(0);
            return kb.saturating_mul(1024);
        }
    }
    0
}

/// pid and parent pid for every process.
pub fn table() -> Vec<(u32, u32)> {
    let mut out = Vec::new();
    let dir = match fs::read_dir("/proc") {
        Ok(d) => d,
        Err(_) => return out,
    };
    for entry in dir.flatten() {
        let pid: u32 = match entry.file_name().to_string_lossy().parse() {
            Ok(p) => p,
            Err(_) => continue,
        };
        let status = match fs::read_to_string(format!("/proc/{}/status", pid)) {
            Ok(t) => t,
            Err(_) => continue,
        };
        let mut ppid = 0u32;
        for line in status.lines() {
            if let Some(rest) = line.strip_prefix("PPid:") {
                ppid = rest
                    .split_whitespace()
                    .next()
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(0);
                break;
            }
        }
        out.push((pid, ppid));
    }
    out
}

/// Soft stop: ask the process to end. Electron handles SIGTERM as a quit.
pub fn soft_stop(pid: u32) {
    unsafe {
        libc::kill(pid as libc::pid_t, libc::SIGTERM);
    }
}

/// Focus is not wired on Linux yet; the panel reports a clear message.
pub fn focus(_pids: &[u32]) -> bool {
    false
}

/// Hard kill of one process.
pub fn terminate(pid: u32) -> bool {
    unsafe { libc::kill(pid as libc::pid_t, libc::SIGKILL) == 0 }
}
