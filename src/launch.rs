//! Start and stop one isolated Freebuff copy.
//!
//! Recipe proven on this machine:
//!   Freebuff.exe --user-data-dir=<profile>/userdata
//!     FREEBUFF_DESKTOP_STATE_PATH=<profile>/state   (a file prefix, not a folder)
//!     TEMP/TMP=<profile>/tmp

use crate::audit::{self, AuditKind, AuditResult};
use crate::proc;
use crate::store::{self, Profile, RunState};
use std::fs::{self, OpenOptions};
use std::io::{Read, Seek, SeekFrom};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::thread::sleep;
use std::time::{Duration, Instant};

const READY_MARKER: &str = "orchestrator listening on http://127.0.0.1:";

pub fn exe() -> Result<PathBuf, String> {
    if let Ok(p) = std::env::var("FREEBUFF_EXE") {
        let pb = PathBuf::from(p);
        if pb.exists() {
            return Ok(pb);
        }
        return Err(format!("FREEBUFF_EXE points to a missing file: {}", pb.display()));
    }
    #[cfg(windows)]
    {
        let local =
            std::env::var("LOCALAPPDATA").map_err(|_| "LOCALAPPDATA is not set".to_string())?;
        let pb = PathBuf::from(local)
            .join("Programs")
            .join("@codebufffreebuff-desktop")
            .join("Freebuff.exe");
        if pb.exists() {
            return Ok(pb);
        }
        return Err(format!(
            "Freebuff.exe not found at {}. Set FREEBUFF_EXE to its full path.",
            pb.display()
        ));
    }
    #[cfg(unix)]
    {
        let home = std::env::var("HOME").unwrap_or_default();
        let candidates = [
            "/usr/bin/freebuff".to_string(),
            "/usr/bin/freebuff-desktop".to_string(),
            "/opt/freebuff/freebuff".to_string(),
            format!("{}/.local/bin/freebuff", home),
        ];
        for c in candidates {
            let pb = PathBuf::from(&c);
            if pb.exists() {
                return Ok(pb);
            }
        }
        Err("Freebuff app not found. Set FREEBUFF_EXE to the app binary.".to_string())
    }
}

/// Profiles whose recorded pid is still alive. Stale run files get cleared.
pub fn running() -> Vec<(String, RunState)> {
    let mut out = Vec::new();
    if let Ok(list) = store::list() {
        for p in list {
            if let Some(rs) = store::read_run(&p.id) {
                if proc::alive(rs.pid) {
                    out.push((p.id.clone(), rs));
                } else {
                    store::clear_run(&p.id);
                }
            }
        }
    }
    out
}

pub fn start(p: &Profile, timeout_secs: u64) -> Result<RunState, String> {
    start_with_options(p, timeout_secs, true, false)
}

/// Same as start, but quiet when verbose is false (used by `fbx up`).
pub fn start_with(p: &Profile, timeout_secs: u64, verbose: bool) -> Result<RunState, String> {
    start_with_options(p, timeout_secs, verbose, false)
}

/// Start with an explicit force flag for the disk floor soft block.
pub fn start_with_options(
    p: &Profile,
    timeout_secs: u64,
    verbose: bool,
    force: bool,
) -> Result<RunState, String> {
    let actor = if p.person.trim().is_empty() {
        "local".to_string()
    } else {
        p.person.trim().to_string()
    };
    if store::read_run(&p.id).is_some() {
        if let Some(rs) = store::read_run(&p.id) {
            if proc::alive(rs.pid) {
                return Err(format!("{} is already running (pid {})", p.id, rs.pid));
            }
        }
        store::clear_run(&p.id);
    }
    // Policy files fail closed: an unreadable or invalid policy file blocks
    // start before any folder lock is cleared or Freebuff is launched.
    if let Err(e) = crate::policy::check_profile_start(p) {
        audit::log(
            AuditKind::Start,
            &actor,
            AuditResult::Error,
            &format!("profile {}: {}", p.id, e),
        );
        return Err(e);
    }
    // Limits before start: a full disk is a soft block that shows the real
    // numbers, and low memory or the cap boundary shows free RAM.
    match crate::limits::preflight(force) {
        Ok(warnings) => {
            if verbose {
                for w in &warnings {
                    eprintln!("{}: {}", p.id, w);
                }
            }
        }
        Err(e) => {
            audit::log(
                AuditKind::Start,
                &actor,
                AuditResult::Error,
                &format!("profile {}: {}", p.id, e),
            );
            return Err(e);
        }
    }
    // The run record is only a cache. A Chromium lock file means a copy may
    // still be alive, so only then pay for the slow scan. This keeps the
    // normal start path free of PowerShell.
    let userdata = store::userdata(&p.id);
    if userdata.join("lockfile").exists() || userdata.join("SingletonLock").exists() {
        if let Some(pid) = scan_pids(&p.id).first() {
            return Err(format!(
                "{} already has a live copy (pid {}) with no run record. run: fbx stop {}",
                p.id, pid, p.id
            ));
        }
    }

    crate::metrics::record("launch", Some(&p.id), None, None);
    fs::create_dir_all(store::userdata(&p.id)).map_err(|e| e.to_string())?;
    fs::create_dir_all(store::tmp_dir(&p.id)).map_err(|e| e.to_string())?;
    if let Some(parent) = store::state_prefix(&p.id).parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }

    // Clear folder locks left by an earlier login, but only for folders this
    // profile's policy allows. A blocked project keeps its lock.
    let state_file = store::state_file(&p.id);
    let allowed_paths = crate::policy::allowed_unlock_paths(&state_file);
    if !allowed_paths.is_empty() {
        match crate::lock::unlock_state_file(&state_file, Some(&allowed_paths)) {
            Ok(rep) if rep.wrote && verbose => println!(
                "{}: cleared {} folder lock(s) for allowed project(s)",
                p.id, rep.entries_cleared
            ),
            Ok(_) => {}
            Err(e) => {
                if verbose {
                    eprintln!("warning: could not check folder locks: {}", e)
                }
            }
        }
    }

    let exe = match exe() {
        Ok(e) => e,
        Err(e) => {
            crate::metrics::record("launch_failed", Some(&p.id), None, Some(&e));
            audit::log(
                AuditKind::Start,
                &actor,
                AuditResult::Error,
                &format!("profile {}: {}", p.id, e),
            );
            return Err(e);
        }
    };
    let log_path = store::log_path(&p.id);
    let start_offset = fs::metadata(&log_path).map(|m| m.len()).unwrap_or(0);
    let log = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&log_path)
        .map_err(|e| format!("cannot open {}: {}", log_path.display(), e))?;
    let log_err = log.try_clone().map_err(|e| e.to_string())?;

    let mut cmd = Command::new(&exe);
    cmd.arg(format!(
        "--user-data-dir={}",
        store::userdata(&p.id).display()
    ))
    .env("FREEBUFF_DESKTOP_STATE_PATH", store::state_prefix(&p.id).as_os_str())
    .env("TEMP", store::tmp_dir(&p.id).as_os_str())
    .env("TMP", store::tmp_dir(&p.id).as_os_str())
    .env("TMPDIR", store::tmp_dir(&p.id).as_os_str())
    .stdin(Stdio::null())
    .stdout(Stdio::from(log))
    .stderr(Stdio::from(log_err));
    if !p.args.is_empty() {
        cmd.args(&p.args);
    }

    let child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => {
            let msg = format!("cannot start {}: {}", exe.display(), e);
            crate::metrics::record("launch_failed", Some(&p.id), None, Some(&msg));
            audit::log(
                AuditKind::Start,
                &actor,
                AuditResult::Error,
                &format!("profile {}: {}", p.id, msg),
            );
            return Err(msg);
        }
    };
    let pid = child.id();

    let mut rs = RunState {
        pid,
        port: None,
        started: store::now(),
    };
    store::write_run(&p.id, &rs);

    let deadline = Instant::now() + Duration::from_secs(timeout_secs);
    let mut offset = start_offset;
    loop {
        sleep(Duration::from_millis(100));
        let text = read_from(&log_path, &mut offset);
        if let Some(port) = find_ready(&text) {
            rs.port = Some(port);
            store::write_run(&p.id, &rs);
            let ready_secs = store::now().saturating_sub(rs.started) as f64;
            crate::metrics::record("ready", Some(&p.id), Some(ready_secs), rs.port.map(|x| format!("port {}", x)).as_deref());
            audit::log(
                AuditKind::Start,
                &actor,
                AuditResult::Ok,
                &format!(
                    "profile {} ready (pid {}, port {})",
                    p.id,
                    rs.pid,
                    rs.port.map(|x| x.to_string()).unwrap_or_else(|| "?".into())
                ),
            );
            break;
        }
        if !proc::alive(pid) {
            store::clear_run(&p.id);
            let msg = format!(
                "{} exited during startup. Last lines:\n{}",
                p.id,
                tail(&p.id, 12)
            );
            crate::metrics::record("launch_failed", Some(&p.id), None, Some(&msg));
            audit::log(
                AuditKind::Start,
                &actor,
                AuditResult::Error,
                &format!("profile {}: {}", p.id, msg),
            );
            return Err(msg);
        }
        if Instant::now() > deadline {
            let msg = format!(
                "{} started (pid {}) but did not report ready in {}s. Last lines:\n{}",
                p.id,
                pid,
                timeout_secs,
                tail(&p.id, 12)
            );
            crate::metrics::record("launch_failed", Some(&p.id), None, Some(&msg));
            audit::log(
                AuditKind::Start,
                &actor,
                AuditResult::Error,
                &format!("profile {}: {}", p.id, msg),
            );
            return Err(msg);
        }
    }

    let mut prof = p.clone();
    prof.last_started = store::now();
    let _ = store::save(&prof);
    let _ = child; // the copy keeps running after this process exits
    Ok(rs)
}

/// Pids of live Freebuff copies that carry this profile's user-data folder.
/// Slow fallback, used only when the run record is lost.
#[cfg(windows)]
pub fn scan_pids(id: &str) -> Vec<u32> {
    let needle = format!("--user-data-dir={}", store::userdata(id).display());
    let script = format!(
        "Get-CimInstance Win32_Process | Where-Object {{ $_.Name -eq 'Freebuff.exe' -and $_.CommandLine -like '*{}*' }} | ForEach-Object {{ $_.ProcessId }}",
        needle.replace('\'', "''")
    );
    let mut child = match Command::new("powershell")
        .args(["-NoProfile", "-Command", &script])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
    {
        Ok(c) => c,
        Err(_) => return Vec::new(),
    };
    let deadline = Instant::now() + Duration::from_secs(25);
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) => {
                if Instant::now() > deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Vec::new();
                }
                sleep(Duration::from_millis(150));
            }
            Err(_) => break,
        }
    }
    let mut text = String::new();
    if let Some(mut out) = child.stdout.take() {
        let _ = out.read_to_string(&mut text);
    }
    text.split_whitespace()
        .filter_map(|s| s.parse::<u32>().ok())
        .collect()
}

/// Same scan on Linux: read /proc/<pid>/cmdline. No external tools.
#[cfg(unix)]
pub fn scan_pids(id: &str) -> Vec<u32> {
    let needle = format!("--user-data-dir={}", store::userdata(id).display());
    let mut out = Vec::new();
    if let Ok(dir) = std::fs::read_dir("/proc") {
        for entry in dir.flatten() {
            let pid: u32 = match entry.file_name().to_string_lossy().parse() {
                Ok(p) => p,
                Err(_) => continue,
            };
            if let Ok(raw) = std::fs::read(format!("/proc/{}/cmdline", pid)) {
                let text = String::from_utf8_lossy(&raw).replace('\0', " ");
                if text.contains(&needle) {
                    out.push(pid);
                }
            }
        }
    }
    out
}

pub fn stop(id: &str) -> Result<String, String> {
    let mut pids: Vec<u32> = Vec::new();
    let mut started: Option<u64> = None;
    if let Some(rs) = store::read_run(id) {
        if proc::alive(rs.pid) {
            pids.push(rs.pid);
            started = Some(rs.started);
        }
    }
    if pids.is_empty() {
        // Only pay for the slow scan when a Chromium lock file says a copy
        // may still be alive. A stopped profile returns at once.
        let userdata = store::userdata(id);
        if userdata.join("lockfile").exists() || userdata.join("SingletonLock").exists() {
            pids = scan_pids(id);
        }
    }
    if pids.is_empty() {
        store::clear_run(id);
        return Ok("was not running".into());
    }

    // Soft stop: ask each top-level window to close (same as clicking X).
    for pid in &pids {
        proc::soft_stop(*pid);
    }
    for _ in 0..60 {
        sleep(Duration::from_millis(100));
        if pids.iter().all(|p| !proc::alive(*p)) {
            store::clear_run(id);
            if let Some(s) = started {
                crate::metrics::record("stop", Some(id), Some(store::now().saturating_sub(s) as f64), Some("stopped"));
            }
            audit::log(
                AuditKind::Stop,
                "local",
                AuditResult::Ok,
                &format!("profile {} stopped ({} pid(s))", id, pids.len()),
            );
            return Ok("stopped".into());
        }
    }

    // Hard stop: children first, then the roots.
    for pid in &pids {
        for child in proc::descendants(*pid) {
            proc::terminate(child);
        }
    }
    for pid in &pids {
        proc::terminate(*pid);
    }
    sleep(Duration::from_millis(400));
    store::clear_run(id);
    if let Some(s) = started {
        crate::metrics::record("stop", Some(id), Some(store::now().saturating_sub(s) as f64), Some("force stopped"));
    }
    audit::log(
        AuditKind::Stop,
        "local",
        AuditResult::Ok,
        &format!("profile {} force stopped ({} pid(s))", id, pids.len()),
    );
    Ok("force stopped".into())
}

const TAIL_WINDOW_BYTES: u64 = 512 * 1024;

/// Parse log bytes that start at a known offset. Drop the first line only when
/// the offset is in the middle of a line.
fn tail_lines_from(bytes: &[u8], cut_midline: bool) -> Vec<String> {
    let text = String::from_utf8_lossy(bytes);
    let mut lines = text.lines();
    if cut_midline {
        lines.next();
    }
    lines.map(|s| s.to_string()).collect()
}

fn tail_from_reader<R: Read + Seek>(f: &mut R, len: u64, n: usize) -> String {
    if n == 0 {
        return String::new();
    }
    let mut window = TAIL_WINDOW_BYTES;
    loop {
        let start = len.saturating_sub(window);
        // Read one byte before the window so we know if start is a line start.
        let read_start = if start > 0 { start - 1 } else { 0 };
        if f.seek(SeekFrom::Start(read_start)).is_err() {
            return String::new();
        }
        let mut buf = Vec::new();
        if f.read_to_end(&mut buf).is_err() {
            return String::new();
        }
        let (bytes, cut_midline) = if start > 0 {
            if buf.is_empty() {
                return String::new();
            }
            let prev = buf[0];
            (&buf[1..], prev != b'\n')
        } else {
            (&buf[..], false)
        };
        let lines = tail_lines_from(bytes, cut_midline);
        if lines.len() >= n || start == 0 {
            let skip = lines.len().saturating_sub(n);
            return lines[skip..].join("\n");
        }
        // Not enough lines in the window: read a larger one. This keeps the
        // "last n lines" promise for long lines and small logs alike.
        window = window.saturating_mul(2);
    }
}

/// Last n lines of one profile log.
pub fn tail(id: &str, n: usize) -> String {
    if n == 0 {
        return String::new();
    }
    let path = store::log_path(id);
    let mut f = match fs::File::open(&path) {
        Ok(f) => f,
        Err(_) => return String::new(),
    };
    let len = f.metadata().map(|m| m.len()).unwrap_or(0);
    tail_from_reader(&mut f, len, n)
}

fn read_from(path: &PathBuf, offset: &mut u64) -> String {
    let mut out = String::new();
    if let Ok(mut f) = fs::File::open(path) {
        if f.seek(SeekFrom::Start(*offset)).is_ok() {
            let mut buf = Vec::new();
            if f.read_to_end(&mut buf).is_ok() {
                *offset += buf.len() as u64;
                out = String::from_utf8_lossy(&buf).to_string();
            }
        }
    }
    out
}

fn find_ready(text: &str) -> Option<u16> {
    let idx = text.rfind(READY_MARKER)?;
    let rest = &text[idx + READY_MARKER.len()..];
    let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
    digits.parse::<u16>().ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn tail_handles_window_boundary_and_long_lines() {
        // 100-byte first line then a 512 KiB second line: the read window starts
        // exactly at the start of the second line.
        let mut log = vec![b'A'; 99];
        log.push(b'\n');
        log.extend(std::iter::repeat(b'B').take(512 * 1024));
        let len = log.len() as u64;
        let mut cur = Cursor::new(log);
        let two = tail_from_reader(&mut cur, len, 2);
        assert!(two.starts_with(&"A".repeat(99)));
        assert!(two.ends_with(&"B".repeat(512 * 1024)));
        assert_eq!(two.lines().count(), 2);
        let one = tail_from_reader(&mut cur, len, 1);
        assert_eq!(one, "B".repeat(512 * 1024));
    }

    #[test]
    fn tail_drops_cut_line_and_handles_small_or_empty_logs() {
        let mut cur = Cursor::new(b"one\ntwo\nthree\n".to_vec());
        let len = cur.get_ref().len() as u64;
        assert_eq!(tail_from_reader(&mut cur, len, 2), "two\nthree");
        assert_eq!(tail_from_reader(&mut cur, len, 0), "");
        let cut = tail_lines_from(&b"tail\nmiddle\nlast\n"[2..], true);
        assert_eq!(cut, vec!["middle", "last"]);
        let mut empty = Cursor::new(Vec::<u8>::new());
        assert_eq!(tail_from_reader(&mut empty, 0, 3), "");
    }
}
