//! Audit log: append-only readable lines for actions that change state.
//!
//! The audit log is separate from the 14-day usage metrics log. It stores who,
//! what and when for starts, stops, unlocks, transfers, jobs, deletes and
//! policy changes. No secrets, passwords, tokens or file bodies.
//!
//! File: `<config_dir>/audit.jsonl` (Windows `%APPDATA%\fbx\audit.jsonl`,
//! Linux `~/.config/fbx/audit.jsonl`). Each line is an `AuditEvent` JSON object.
//! The log rotates to `audit.jsonl.1`, `.2`, `.3` when it grows too large.

use crate::store;
use serde::{Deserialize, Serialize};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Component, Path, PathBuf};

pub const SCHEMA: u32 = 1;
pub const ROTATE_BYTES: u64 = 1_000_000;
pub const KEEP_ARCHIVES: usize = 3;
const MAX_ACTOR: usize = 120;
const MAX_DETAIL: usize = 240;

/// Action kinds. The Tool Hub kinds come from `docs/TOOLHUB.md`; the local
/// kinds cover CLI and panel actions that change state or transfer files.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AuditKind {
    // Tool Hub contract kinds (T156 adds the hub calls).
    Pair,
    JobStart,
    JobStop,
    JobCancel,
    JobDone,
    JobFail,
    SnapshotSend,
    SnapshotRecv,
    Sync,
    Apply,
    Discard,
    QuotaRefuse,
    AuthFail,
    LeaseAcquire,
    LeaseRelease,
    CapsuleBuild,
    WrapperBypass,
    // Local actions.
    Start,
    Stop,
    StopAll,
    Restart,
    Unlock,
    Delete,
    PolicyChange,
    TransferSend,
    TransferRecv,
    Share,
    Revoke,
}

impl AuditKind {
    pub fn as_str(self) -> &'static str {
        match self {
            AuditKind::Pair => "pair",
            AuditKind::JobStart => "job_start",
            AuditKind::JobStop => "job_stop",
            AuditKind::JobCancel => "job_cancel",
            AuditKind::JobDone => "job_done",
            AuditKind::JobFail => "job_fail",
            AuditKind::SnapshotSend => "snapshot_send",
            AuditKind::SnapshotRecv => "snapshot_recv",
            AuditKind::Sync => "sync",
            AuditKind::Apply => "apply",
            AuditKind::Discard => "discard",
            AuditKind::QuotaRefuse => "quota_refuse",
            AuditKind::AuthFail => "auth_fail",
            AuditKind::LeaseAcquire => "lease_acquire",
            AuditKind::LeaseRelease => "lease_release",
            AuditKind::CapsuleBuild => "capsule_build",
            AuditKind::WrapperBypass => "wrapper_bypass",
            AuditKind::Start => "start",
            AuditKind::Stop => "stop",
            AuditKind::StopAll => "stop_all",
            AuditKind::Restart => "restart",
            AuditKind::Unlock => "unlock",
            AuditKind::Delete => "delete",
            AuditKind::PolicyChange => "policy_change",
            AuditKind::TransferSend => "transfer_send",
            AuditKind::TransferRecv => "transfer_recv",
            AuditKind::Share => "share",
            AuditKind::Revoke => "revoke",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AuditResult {
    Ok,
    Refused,
    Error,
}

impl AuditResult {
    pub fn as_str(self) -> &'static str {
        match self {
            AuditResult::Ok => "ok",
            AuditResult::Refused => "refused",
            AuditResult::Error => "error",
        }
    }
}

/// One audit line. Field names match the Tool Hub contract in `docs/TOOLHUB.md`.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct AuditEvent {
    pub schema: u32,
    pub ts: u64,
    pub kind: AuditKind,
    pub actor: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub person: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pc: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hub: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub capsule_id: Option<String>,
    #[serde(default = "default_result")]
    pub result: AuditResult,
    #[serde(default)]
    pub detail: String,
}

fn default_result() -> AuditResult {
    AuditResult::Ok
}

/// Make a short single-line text. No newlines, tabs or control characters.
fn clean_text(s: &str, n: usize) -> String {
    let one: String = s
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let trimmed = one.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut out: String = trimmed.chars().take(n).collect();
    if trimmed.chars().count() > n {
        out.push('…');
    }
    out
}

impl AuditEvent {
    pub fn new(kind: AuditKind, actor: &str, result: AuditResult, detail: &str) -> Self {
        AuditEvent {
            schema: SCHEMA,
            ts: store::now(),
            kind,
            actor: clean_text(actor, MAX_ACTOR),
            person: None,
            pc: None,
            hub: None,
            job_id: None,
            project_id: None,
            capsule_id: None,
            result,
            detail: clean_text(detail, MAX_DETAIL),
        }
    }
}

/// This PC id for local audit lines.
pub fn local_pc() -> String {
    let raw = std::env::var("FBX_PC_ID")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .or_else(|| std::env::var("COMPUTERNAME").ok().filter(|s| !s.trim().is_empty()))
        .or_else(|| std::env::var("HOSTNAME").ok().filter(|s| !s.trim().is_empty()))
        .unwrap_or_else(|| "local".to_string());
    raw.trim().to_lowercase()
}

/// Build a local audit event with this PC id filled in.
pub fn local(kind: AuditKind, actor: &str, result: AuditResult, detail: &str) -> AuditEvent {
    let mut ev = AuditEvent::new(kind, actor, result, detail);
    ev.pc = Some(local_pc());
    ev
}

/// Path of the audit log. Override with `FBX_AUDIT_FILE` (used by tests).
pub fn audit_file() -> PathBuf {
    if let Ok(p) = std::env::var("FBX_AUDIT_FILE") {
        if !p.trim().is_empty() {
            return PathBuf::from(p);
        }
    }
    store::config_dir().join("audit.jsonl")
}

fn archive_path(path: &Path, n: usize) -> PathBuf {
    let name = path
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "audit.jsonl".to_string());
    path.with_file_name(format!("{}.{}", name, n))
}

/// Rotate the log when it is larger than `max_bytes`. Keeps `keep` old files.
pub fn rotate_if_needed(path: &Path, max_bytes: u64, keep: usize) -> Result<bool, String> {
    let len = match fs::metadata(path) {
        Ok(m) => m.len(),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(format!("cannot read {}: {}", path.display(), e)),
    };
    if len <= max_bytes {
        return Ok(false);
    }
    if keep == 0 {
        fs::remove_file(path).map_err(|e| format!("cannot remove {}: {}", path.display(), e))?;
        return Ok(true);
    }
    let oldest = archive_path(path, keep);
    let _ = fs::remove_file(&oldest);
    for n in (2..=keep).rev() {
        let src = archive_path(path, n - 1);
        let dst = archive_path(path, n);
        if src.exists() {
            let _ = fs::remove_file(&dst);
            fs::rename(&src, &dst)
                .map_err(|e| format!("cannot rotate {}: {}", src.display(), e))?;
        }
    }
    let first = archive_path(path, 1);
    let _ = fs::remove_file(&first);
    fs::rename(path, &first).map_err(|e| format!("cannot rotate {}: {}", path.display(), e))?;
    Ok(true)
}

/// Append one event to a log file, rotating first when needed.
pub fn append_to(
    path: &Path,
    ev: &AuditEvent,
    max_bytes: u64,
    keep: usize,
) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("cannot create {}: {}", parent.display(), e))?;
        }
    }
    rotate_if_needed(path, max_bytes, keep)?;
    let line = serde_json::to_string(ev).map_err(|e| e.to_string())?;
    let mut f = OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .map_err(|e| format!("cannot write {}: {}", path.display(), e))?;
    writeln!(f, "{}", line).map_err(|e| format!("cannot write {}: {}", path.display(), e))
}

/// Append to the active audit log. Errors are returned for callers that care.
pub fn append(ev: &AuditEvent) -> Result<(), String> {
    append_to(&audit_file(), ev, ROTATE_BYTES, KEEP_ARCHIVES)
}

/// Append to the active audit log and never fail the action being logged.
pub fn record(ev: &AuditEvent) {
    let _ = append(ev);
}

/// Append a local event in one call.
pub fn log(kind: AuditKind, actor: &str, result: AuditResult, detail: &str) -> AuditEvent {
    let ev = local(kind, actor, result, detail);
    record(&ev);
    ev
}

/// Read every valid event from a log file. Bad lines are skipped.
pub fn load_from(path: &Path) -> Vec<AuditEvent> {
    let text = match fs::read_to_string(path) {
        Ok(t) => t,
        Err(_) => return Vec::new(),
    };
    text.lines()
        .filter_map(|line| {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                return None;
            }
            serde_json::from_str::<AuditEvent>(trimmed).ok()
        })
        .collect()
}

/// Read every valid event from the active audit log.
pub fn load() -> Vec<AuditEvent> {
    load_from(&audit_file())
}

/// Days from 1970-01-01 to a civil date (Howard Hinnant's algorithm).
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

/// Readable UTC time: `2026-12-15 14:03:22 UTC`.
pub fn format_time(ts: u64) -> String {
    let days = (ts / 86_400) as i64;
    let secs = ts % 86_400;
    let (y, m, d) = civil_from_days(days);
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02} UTC",
        y,
        m,
        d,
        secs / 3_600,
        (secs % 3_600) / 60,
        secs % 60
    )
}

/// One readable line: when, what, result, who and the short detail.
pub fn readable_line(ev: &AuditEvent) -> String {
    let mut s = format!(
        "{} | {} | {} | who={}",
        format_time(ev.ts),
        ev.kind.as_str().replace('_', " "),
        ev.result.as_str(),
        ev.actor
    );
    if let Some(p) = &ev.person {
        if !p.is_empty() {
            s.push_str(&format!(" | person={}", p));
        }
    }
    if let Some(p) = &ev.pc {
        if !p.is_empty() {
            s.push_str(&format!(" | pc={}", p));
        }
    }
    if let Some(h) = &ev.hub {
        if !h.is_empty() {
            s.push_str(&format!(" | hub={}", h));
        }
    }
    if let Some(j) = &ev.job_id {
        if !j.is_empty() {
            s.push_str(&format!(" | job={}", j));
        }
    }
    if let Some(p) = &ev.project_id {
        if !p.is_empty() {
            s.push_str(&format!(" | project={}", p));
        }
    }
    if let Some(c) = &ev.capsule_id {
        if !c.is_empty() {
            s.push_str(&format!(" | capsule={}", c));
        }
    }
    if !ev.detail.is_empty() {
        s.push_str(" | ");
        s.push_str(&ev.detail);
    }
    s
}

fn is_redact_delim(b: u8) -> bool {
    b.is_ascii_whitespace()
        || matches!(b, b'&' | b'|' | b'"' | b'\'' | b')' | b',' | b';' | b']' | b'}' | b'<')
}

/// Remove token-like strings from export text. Audit lines should never hold
/// secrets, but this is a second guard: long hex strings and values after
/// token/password/secret keys become `[redacted]`.
pub fn redact_secrets(text: &str) -> String {
    const KEYS: [&str; 6] = [
        "token=",
        "--token ",
        "password=",
        "passwd=",
        "secret=",
        "api_key=",
    ];
    let lower = text.to_ascii_lowercase();
    let bytes = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < bytes.len() {
        if let Some(key) = KEYS.iter().find(|k| lower[i..].starts_with(**k)) {
            let key_end = i + key.len();
            out.push_str(&text[i..key_end]);
            let mut j = key_end;
            while j < bytes.len() && !is_redact_delim(bytes[j]) {
                j += 1;
            }
            if j > key_end {
                out.push_str("[redacted]");
            }
            i = j;
            continue;
        }
        let ch = text[i..].chars().next().unwrap();
        if ch.is_ascii_hexdigit() {
            let mut j = i;
            while j < bytes.len() && (bytes[j] as char).is_ascii_hexdigit() {
                j += 1;
            }
            let run = &text[i..j];
            if run.len() >= 32 {
                out.push_str("[redacted]");
            } else {
                out.push_str(run);
            }
            i = j;
            continue;
        }
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

/// Readable export text, one line per event. Secrets are redacted.
pub fn export_text(events: &[AuditEvent]) -> String {
    let mut out = String::new();
    for ev in events {
        out.push_str(&redact_secrets(&readable_line(ev)));
        out.push('\n');
    }
    out
}

/// Write readable export text to a file.
pub fn export_to(path: &Path, events: &[AuditEvent]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("cannot create {}: {}", parent.display(), e))?;
        }
    }
    fs::write(path, export_text(events)).map_err(|e| format!("cannot write {}: {}", path.display(), e))
}

/// JSON export text (pretty array). Secrets are redacted.
pub fn export_json(events: &[AuditEvent]) -> Result<String, String> {
    let raw = serde_json::to_string_pretty(events).map_err(|e| e.to_string())?;
    Ok(redact_secrets(&raw))
}

fn path_key(p: &Path) -> String {
    let full = if p.is_absolute() {
        p.to_path_buf()
    } else {
        std::env::current_dir()
            .unwrap_or_else(|_| PathBuf::from("."))
            .join(p)
    };
    // Canonicalize the nearest existing parent so a new file under a real
    // folder compares equal to the same path after the folder is made.
    let mut suffix: Vec<std::ffi::OsString> = Vec::new();
    let mut cur = full.clone();
    let canon = loop {
        if let Ok(c) = fs::canonicalize(&cur) {
            let mut out = c;
            for part in suffix.iter().rev() {
                out.push(part);
            }
            break out;
        }
        match cur.file_name() {
            Some(name) => {
                suffix.push(name.to_os_string());
                if !cur.pop() {
                    break full.clone();
                }
            }
            None => break full.clone(),
        }
    };
    let mut s = canon.to_string_lossy().replace('\\', "/").to_ascii_lowercase();
    while s.len() > 3 && s.ends_with('/') {
        s.pop();
    }
    s
}

fn token_file_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    crate::jobs::is_secret_file(name)
        || matches!(
            lower.as_str(),
            "panel_token" | "panel-link.txt" | "join-link.txt" | "join-long-link.txt"
        )
}

/// Check a user-given audit export path. Refuses `..`, secret and token file
/// names, symlinks, folders, paths inside `profiles_root`, the live audit log
/// itself and an existing file unless `force` is true.
pub fn validate_export_path_in(
    dest: &Path,
    force: bool,
    profiles_root: &Path,
    audit_path: &Path,
) -> Result<(), String> {
    if dest.as_os_str().is_empty() {
        return Err("export path is empty; give a file path or -".to_string());
    }
    if dest.components().any(|c| matches!(c, Component::ParentDir)) {
        return Err("export path must not contain '..'".to_string());
    }
    let name = match dest.file_name().and_then(|n| n.to_str()) {
        Some(n) if !n.trim().is_empty() => n,
        _ => return Err("export path needs a file name".to_string()),
    };
    if token_file_name(name) {
        return Err(format!(
            "refusing to export to a secret or token file name: {}",
            name
        ));
    }
    if dest.is_dir() {
        return Err(format!(
            "{} is a folder; choose a file path",
            dest.display()
        ));
    }
    if let Ok(meta) = fs::symlink_metadata(dest) {
        if meta.file_type().is_symlink() {
            return Err(format!(
                "refusing to write through the link {}",
                dest.display()
            ));
        }
    }
    let key = path_key(dest);
    let profiles = path_key(profiles_root);
    if key == profiles || key.starts_with(&format!("{}/", profiles)) {
        return Err("refusing to export inside the profiles folder (it holds logins)".to_string());
    }
    let live = path_key(audit_path);
    if key == live
        || key == format!("{}.1", live)
        || key == format!("{}.2", live)
        || key == format!("{}.3", live)
    {
        return Err(format!(
            "refusing to overwrite the audit log itself: {}",
            dest.display()
        ));
    }
    if dest.exists() && !force {
        return Err(format!(
            "{} already exists; use --force to overwrite or choose another path",
            dest.display()
        ));
    }
    Ok(())
}

/// Check an audit export path against this PC's profiles folder and audit log.
pub fn validate_export_path(dest: &Path, force: bool) -> Result<(), String> {
    validate_export_path_in(dest, force, &crate::store::root(), &audit_file())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_path(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "fbx-audit-test-{}-{}",
            std::process::id(),
            name
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir.join("audit.jsonl")
    }

    #[test]
    fn append_and_read_back() {
        let path = temp_path("append");
        let mut ev = AuditEvent::new(
            AuditKind::PolicyChange,
            "local-1",
            AuditResult::Ok,
            "exclusive policy for demo",
        );
        ev.project_id = Some("demo".into());
        append_to(&path, &ev, 1_000_000, 3).unwrap();
        let events = load_from(&path);
        assert_eq!(events, vec![ev.clone()]);
        let line = readable_line(&ev);
        assert!(line.contains("policy change"));
        assert!(line.contains("who=local-1"));
        assert!(line.contains("project=demo"));
        assert!(line.contains("exclusive policy for demo"));
        assert!(line.contains("UTC"));
        let _ = fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn rotation_keeps_newest_archives() {
        let path = temp_path("rotate");
        for (i, kind) in [
            AuditKind::Start,
            AuditKind::Stop,
            AuditKind::Delete,
            AuditKind::Unlock,
        ]
        .iter()
        .enumerate()
        {
            let ev = AuditEvent::new(*kind, "local", AuditResult::Ok, &format!("step {}", i + 1));
            append_to(&path, &ev, 1, 2).unwrap();
        }
        let current = load_from(&path);
        assert_eq!(current.len(), 1);
        assert_eq!(current[0].kind, AuditKind::Unlock);
        let first = load_from(&archive_path(&path, 1));
        assert_eq!(first[0].kind, AuditKind::Delete);
        let second = load_from(&archive_path(&path, 2));
        assert_eq!(second[0].kind, AuditKind::Stop);
        assert!(!archive_path(&path, 3).exists());
        // The oldest event fell off the kept archives.
        let all: Vec<String> = [&path, &archive_path(&path, 1), &archive_path(&path, 2)]
            .iter()
            .flat_map(|p| load_from(p))
            .map(|e| e.kind.as_str().to_string())
            .collect();
        assert!(!all.iter().any(|k| k == "start"));
        let _ = fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn load_skips_bad_lines_and_export_is_readable() {
        let path = temp_path("bad");
        let ev = AuditEvent::new(
            AuditKind::StopAll,
            "panel",
            AuditResult::Ok,
            "stopped 2 profile(s): alpha, beta",
        );
        let mut text = serde_json::to_string(&ev).unwrap();
        text.push_str("\nnot json\n\n");
        let second = AuditEvent::new(
            AuditKind::TransferSend,
            "panel",
            AuditResult::Refused,
            "file too large",
        );
        text.push_str(&serde_json::to_string(&second).unwrap());
        text.push('\n');
        fs::write(&path, text).unwrap();
        let events = load_from(&path);
        assert_eq!(events.len(), 2);
        assert_eq!(events[0].kind, AuditKind::StopAll);
        assert_eq!(events[1].result, AuditResult::Refused);
        let out = export_text(&events);
        assert_eq!(out.lines().count(), 2);
        assert!(out.contains("stop all"));
        assert!(out.contains("transfer send"));
        assert!(out.contains("refused"));
        assert!(out.contains("stopped 2 profile(s): alpha, beta"));
        let out_path = path.with_file_name("export.txt");
        export_to(&out_path, &events).unwrap();
        assert_eq!(fs::read_to_string(&out_path).unwrap(), out);
        let json = export_json(&events).unwrap();
        assert!(json.contains("\"kind\": \"stop_all\""));
        let _ = fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn clean_text_keeps_one_short_line() {
        let ev = AuditEvent::new(
            AuditKind::Delete,
            "local\npc",
            AuditResult::Ok,
            "line one\nline two\tthree",
        );
        assert_eq!(ev.actor, "local pc");
        assert_eq!(ev.detail, "line one line two three");
        let long = "x".repeat(400);
        let clipped = AuditEvent::new(AuditKind::Delete, "local", AuditResult::Ok, &long);
        assert!(clipped.detail.ends_with('…'));
        assert!(clipped.detail.chars().count() <= MAX_DETAIL + 1);
    }

    #[test]
    fn time_format_is_readable_utc() {
        assert_eq!(format_time(0), "1970-01-01 00:00:00 UTC");
        assert_eq!(format_time(86_400), "1970-01-02 00:00:00 UTC");
        assert_eq!(format_time(86_399), "1970-01-01 23:59:59 UTC");
    }

    #[test]
    fn exports_redact_token_like_values() {
        let token = "a1b2c3d4e5f60718293a4b5c6d7e8f90a1b2c3d4e5f60718";
        let ev = AuditEvent::new(
            AuditKind::Start,
            "local",
            AuditResult::Ok,
            &format!("connect --token {token} password=hunter2 token={token}"),
        );
        let text = export_text(&[ev.clone()]);
        assert!(!text.contains(token));
        assert!(!text.contains("hunter2"));
        assert!(text.contains("--token [redacted]"));
        assert!(text.contains("password=[redacted]"));
        assert!(text.contains("token=[redacted]"));
        assert!(text.contains("who=local"));
        assert!(text.contains("UTC"));
        let json = export_json(&[ev]).unwrap();
        assert!(!json.contains(token));
        assert!(!json.contains("hunter2"));
        let parsed: Vec<AuditEvent> = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed.len(), 1);
        // Short ordinary words with hex letters stay readable.
        assert_eq!(redact_secrets("added cafe deadbeef"), "added cafe deadbeef");
    }

    #[test]
    fn export_path_checks_refuse_unsafe_paths() {
        let dir = std::env::temp_dir().join(format!("fbx-audit-path-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let profiles = dir.join("profiles");
        fs::create_dir_all(&profiles).unwrap();
        let live = dir.join("audit.jsonl");
        fs::write(&live, b"{}\n").unwrap();
        let safe = dir.join("exports").join("audit.txt");
        assert!(validate_export_path_in(&safe, false, &profiles, &live).is_ok());
        assert!(validate_export_path_in(&profiles.join("audit.txt"), false, &profiles, &live)
            .unwrap_err()
            .contains("profiles folder"));
        let dotdot = PathBuf::from(format!("{}/a/../audit.txt", dir.display()));
        assert!(validate_export_path_in(&dotdot, false, &profiles, &live)
            .unwrap_err()
            .contains(".."));
        assert!(validate_export_path_in(&dir.join("panel_token"), false, &profiles, &live)
            .unwrap_err()
            .contains("secret"));
        assert!(validate_export_path_in(&dir.join(".env"), false, &profiles, &live)
            .unwrap_err()
            .contains("secret"));
        assert!(validate_export_path_in(&live, true, &profiles, &live)
            .unwrap_err()
            .contains("audit log"));
        assert!(validate_export_path_in(&dir, false, &profiles, &live)
            .unwrap_err()
            .contains("folder"));
        fs::write(&dir.join("exists.txt"), b"old").unwrap();
        assert!(validate_export_path_in(&dir.join("exists.txt"), false, &profiles, &live)
            .unwrap_err()
            .contains("--force"));
        assert!(validate_export_path_in(&dir.join("exists.txt"), true, &profiles, &live).is_ok());
        let _ = fs::remove_dir_all(&dir);
    }
}
