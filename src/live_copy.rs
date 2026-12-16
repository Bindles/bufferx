//! Live copy records and the writer lock.
//!
//! Each project has one home PC and one live (writable) copy. Other copies are
//! archived and read-only. The record lives under the app config folder
//! (`<config_dir>/live-copy/<key>.json`, override `FBX_LIVE_COPY_DIR`), never
//! in a project or profile folder.
//!
//! The writer lock is a small JSON file in the project:
//! `<project>/.freebuff/fbx-writer-lock.json`. It names the holder (a profile,
//! session, editor or transfer), its PC, when it took the lock and when the
//! lock expires. A stale lock (at or after `expires_at`) no longer blocks work.
//! The record keeps the same lock fields so a panel or another PC can see who
//! holds the copy without opening the project folder.

use crate::store;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};

pub const DIR_NAME: &str = "live-copy";
pub const LOCK_DIR: &str = ".freebuff";
pub const LOCK_FILE: &str = "fbx-writer-lock.json";
/// A lock with no refresh expires after 4 hours. Callers may pass a shorter TTL.
pub const DEFAULT_TTL_SECS: u64 = 4 * 60 * 60; // 4 hours
/// Lock kinds accepted from the CLI and API.
pub const LOCK_KINDS: [&str; 6] = ["session", "editor", "transfer", "writer", "sync", "desk"];

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct CopyEntry {
    pub pc: String,
    pub path: String,
    /// `home` or `archived`.
    #[serde(default)]
    pub role: String,
    #[serde(default)]
    pub last_synced: Option<u64>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct WriterLock {
    pub holder: String,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub pc: String,
    #[serde(default)]
    pub acquired_at: u64,
    #[serde(default)]
    pub expires_at: u64,
}

impl WriterLock {
    pub fn is_expired(&self, now: u64) -> bool {
        self.holder.trim().is_empty() || self.expires_at <= now
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct LockFile {
    #[serde(default)]
    pub schema: u32,
    #[serde(default)]
    pub project: String,
    #[serde(default)]
    pub project_path: String,
    #[serde(default)]
    pub holder: String,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub pc: String,
    #[serde(default)]
    pub acquired_at: u64,
    #[serde(default)]
    pub expires_at: u64,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct LiveCopyRecord {
    #[serde(default)]
    pub project_id: String,
    #[serde(default)]
    pub project: String,
    #[serde(default)]
    pub home_pc: String,
    #[serde(default)]
    pub home_path: String,
    #[serde(default)]
    pub copies: Vec<CopyEntry>,
    #[serde(default)]
    pub writer: Option<WriterLock>,
    #[serde(default)]
    pub last_synced: Option<u64>,
    #[serde(default)]
    pub updated_at: u64,
}

fn norm(s: &str) -> String {
    let replaced = s.replace('\\', "/");
    let trimmed = replaced.trim_end_matches('/');
    let plain = trimmed.strip_prefix("//?/").unwrap_or(trimmed);
    plain.trim_end_matches('/').to_ascii_lowercase()
}

pub fn same_pc(a: &str, b: &str) -> bool {
    let a = a.trim();
    let b = b.trim();
    !a.is_empty() && !b.is_empty() && a.eq_ignore_ascii_case(b)
}

/// Folder for live copy records. Override with `FBX_LIVE_COPY_DIR`.
pub fn records_dir() -> PathBuf {
    if let Ok(p) = std::env::var("FBX_LIVE_COPY_DIR") {
        if !p.trim().is_empty() {
            return PathBuf::from(p);
        }
    }
    store::config_dir().join(DIR_NAME)
}

/// Writer lock file path inside one project folder.
pub fn lock_file_path(project_path: &str) -> PathBuf {
    Path::new(project_path).join(LOCK_DIR).join(LOCK_FILE)
}

/// Stable, safe file key for one project. Uses the project id when present,
/// then the project name. Only letters, digits, `-`, `_` and `.` survive.
pub fn record_key(project_id: &str, project: &str) -> String {
    let raw = if !project_id.trim().is_empty() {
        project_id.trim()
    } else {
        project.trim()
    };
    let mut out = String::new();
    for c in raw.chars() {
        if c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.' {
            out.push(c.to_ascii_lowercase());
        } else if c.is_whitespace() || c == '/' || c == '\\' {
            if !out.ends_with('-') {
                out.push('-');
            }
        }
    }
    let out = out.trim_matches('-').trim_matches('.').to_string();
    if out.is_empty() {
        "project".to_string()
    } else if out.chars().count() > 80 {
        out.chars().take(80).collect()
    } else {
        out
    }
}

pub fn key_for_record(record: &LiveCopyRecord) -> String {
    record_key(&record.project_id, &record.project)
}

pub fn record_path_in(dir: &Path, record: &LiveCopyRecord) -> PathBuf {
    dir.join(format!("{}.json", key_for_record(record)))
}

fn atomic_write(path: &Path, text: &str) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("cannot create {}: {}", parent.display(), e))?;
    }
    let tmp = path.with_extension(format!("tmp{}", std::process::id()));
    fs::write(&tmp, text).map_err(|e| format!("cannot write {}: {}", tmp.display(), e))?;
    if let Err(e) = fs::rename(&tmp, path) {
        let _ = fs::remove_file(&tmp);
        return Err(format!("cannot replace {}: {}", path.display(), e));
    }
    Ok(())
}

fn normalize_record(record: &mut LiveCopyRecord) {
    record.project_id = record.project_id.trim().to_string();
    record.project = record.project.trim().to_string();
    record.home_pc = record.home_pc.trim().to_string();
    record.home_path = record.home_path.trim().to_string();
    record.copies.retain(|c| !c.pc.trim().is_empty() || !c.path.trim().is_empty());
    for c in record.copies.iter_mut() {
        c.pc = c.pc.trim().to_string();
        c.path = c.path.trim().to_string();
        c.role = if c.role.eq_ignore_ascii_case("home") {
            "home".to_string()
        } else {
            "archived".to_string()
        };
    }
    if let Some(w) = record.writer.as_mut() {
        w.holder = w.holder.trim().to_string();
        w.kind = w.kind.trim().to_ascii_lowercase();
        w.pc = w.pc.trim().to_string();
        if w.holder.is_empty() {
            record.writer = None;
        }
    }
}

/// Create an empty record with one home copy. Pure; does not touch disk.
pub fn new_record(
    project_id: &str,
    project: &str,
    home_pc: &str,
    home_path: &str,
    now: u64,
) -> LiveCopyRecord {
    let mut record = LiveCopyRecord {
        project_id: project_id.trim().to_string(),
        project: project.trim().to_string(),
        home_pc: home_pc.trim().to_string(),
        home_path: home_path.trim().to_string(),
        copies: Vec::new(),
        writer: None,
        last_synced: None,
        updated_at: now,
    };
    if !record.home_pc.is_empty() || !record.home_path.is_empty() {
        record.copies.push(CopyEntry {
            pc: record.home_pc.clone(),
            path: record.home_path.clone(),
            role: "home".to_string(),
            last_synced: None,
        });
    }
    record
}

/// Save one record under `dir`. Returns the record file path.
pub fn save_record_at(dir: &Path, record: &LiveCopyRecord) -> Result<PathBuf, String> {
    if record.project.trim().is_empty() && record.project_id.trim().is_empty() {
        return Err("live copy record needs a project name or id".to_string());
    }
    let mut clean = record.clone();
    normalize_record(&mut clean);
    let path = record_path_in(dir, &clean);
    let text = serde_json::to_string_pretty(&clean).map_err(|e| e.to_string())?;
    atomic_write(&path, &text)?;
    Ok(path)
}

pub fn load_record_at(dir: &Path, record: &LiveCopyRecord) -> Result<Option<LiveCopyRecord>, String> {
    let path = record_path_in(dir, record);
    if !path.exists() {
        return Ok(None);
    }
    let text = fs::read_to_string(&path)
        .map_err(|e| format!("cannot read {}: {}", path.display(), e))?;
    let mut r: LiveCopyRecord = serde_json::from_str(&text)
        .map_err(|e| format!("bad json in {}: {}", path.display(), e))?;
    normalize_record(&mut r);
    Ok(Some(r))
}

pub fn load_all_at(dir: &Path) -> Vec<LiveCopyRecord> {
    let mut out = Vec::new();
    let Ok(entries) = fs::read_dir(dir) else {
        return out;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
        let Ok(text) = fs::read_to_string(&path) else {
            continue;
        };
        if let Ok(mut r) = serde_json::from_str::<LiveCopyRecord>(&text) {
            normalize_record(&mut r);
            out.push(r);
        }
    }
    out.sort_by(|a, b| {
        a.project
            .to_ascii_lowercase()
            .cmp(&b.project.to_ascii_lowercase())
            .then(a.project_id.cmp(&b.project_id))
    });
    out
}

pub fn load_all() -> Vec<LiveCopyRecord> {
    load_all_at(&records_dir())
}

/// Load an existing record or create one with the given home copy.
pub fn create_or_load_at(
    dir: &Path,
    project_id: &str,
    project: &str,
    home_pc: &str,
    home_path: &str,
    now: u64,
) -> Result<LiveCopyRecord, String> {
    let seed = new_record(project_id, project, home_pc, home_path, now);
    if let Some(existing) = load_record_at(dir, &seed)? {
        return Ok(existing);
    }
    save_record_at(dir, &seed)?;
    Ok(seed)
}

/// Find a record by project id, name or path.
pub fn find_record<'a>(records: &'a [LiveCopyRecord], key: &str) -> Option<&'a LiveCopyRecord> {
    find_record_for(records, key, key, key)
}

/// Find a record by any of its project id, name or known path.
pub fn find_record_for<'a>(
    records: &'a [LiveCopyRecord],
    project_id: &str,
    project: &str,
    path: &str,
) -> Option<&'a LiveCopyRecord> {
    let id = project_id.trim();
    let name = project.trim();
    let p = norm(path);
    records.iter().find(|r| {
        (!id.is_empty() && r.project_id.eq_ignore_ascii_case(id))
            || (!name.is_empty() && r.project.eq_ignore_ascii_case(name))
            || (!p.is_empty()
                && (!r.home_path.is_empty() && norm(&r.home_path) == p
                    || r.copies.iter().any(|c| norm(&c.path) == p)))
    })
}

/// True when this PC and path are the recorded home copy.
pub fn is_home_copy(record: &LiveCopyRecord, pc: &str, path: &str) -> bool {
    if record.home_pc.trim().is_empty() || !same_pc(pc, &record.home_pc) {
        return false;
    }
    if record.home_path.trim().is_empty() {
        return true;
    }
    norm(path) == norm(&record.home_path)
}

/// The writer lock that still holds at `now`, if any. A stale lock is ignored.
pub fn active_writer<'a>(record: &'a LiveCopyRecord, now: u64) -> Option<&'a WriterLock> {
    record
        .writer
        .as_ref()
        .filter(|w| !w.holder.trim().is_empty() && w.expires_at > now)
}

/// Plain words for who holds the writer lock.
pub fn holder_text(record: &LiveCopyRecord, now: u64) -> String {
    match active_writer(record, now) {
        Some(w) => {
            let kind = if w.kind.is_empty() {
                "writer"
            } else {
                w.kind.as_str()
            };
            let pc = if w.pc.is_empty() {
                "this PC".to_string()
            } else {
                format!("PC {}", w.pc)
            };
            format!(
                "{} ({}) on {}, locked at {}, expires at {}",
                w.holder, kind, pc, w.acquired_at, w.expires_at
            )
        }
        None => match &record.writer {
            Some(w) if !w.holder.trim().is_empty() && w.expires_at <= now => {
                format!("unlocked (stale lock from {} expired)", w.holder)
            }
            _ => "unlocked".to_string(),
        },
    }
}

/// Check whether a writer may edit the copy at `pc`/`path`.
///
/// Only the home copy is writable. A second writer or a move gets a clear
/// message that names the current holder. A stale lock does not block.
pub fn check_writable(
    record: &LiveCopyRecord,
    pc: &str,
    path: &str,
    actor: &str,
    now: u64,
) -> Result<(), String> {
    if record.home_pc.trim().is_empty() {
        return Err(format!(
            "No home copy is recorded for {}. Set a home PC before editing.",
            project_label(record)
        ));
    }
    if !is_home_copy(record, pc, path) {
        let home_path = if record.home_path.trim().is_empty() {
            String::new()
        } else {
            format!(" at {}", record.home_path)
        };
        return Err(format!(
            "Only the home copy is writable: {} home is on {}{}, not {} ({}). Open this copy read-only; no fork is created.",
            project_label(record),
            record.home_pc,
            home_path,
            if pc.trim().is_empty() { "unknown PC" } else { pc },
            path
        ));
    }
    if let Some(w) = active_writer(record, now) {
        let who = actor.trim();
        if who.is_empty() || !w.holder.eq_ignore_ascii_case(who) {
            let kind = if w.kind.is_empty() { "writer" } else { w.kind.as_str() };
            let pc_text = if w.pc.trim().is_empty() { "this PC" } else { w.pc.as_str() };
            return Err(format!(
                "Live copy of {} is locked by {} ({} on {}). A second writer or move is refused. Options: wait for {} to release the lock or until {} at {}; move the live copy with `fbx live-copy {} home <PC>` after release; or open another copy read-only, which stays read-only with no fork.",
                project_label(record),
                w.holder,
                kind,
                pc_text,
                w.holder,
                kind,
                w.expires_at,
                project_label(record)
            ));
        }
    }
    Ok(())
}

fn project_label(record: &LiveCopyRecord) -> String {
    if !record.project.trim().is_empty() {
        record.project.clone()
    } else if !record.project_id.trim().is_empty() {
        record.project_id.clone()
    } else {
        "this project".to_string()
    }
}

pub fn parse_lock_kind(raw: &str) -> Result<String, String> {
    let k = raw.trim().to_ascii_lowercase();
    if k.is_empty() {
        return Ok("writer".to_string());
    }
    if LOCK_KINDS.iter().any(|x| *x == k) {
        Ok(k)
    } else {
        Err(format!(
            "unknown lock kind: {} (use one of: {})",
            k,
            LOCK_KINDS.join(", ")
        ))
    }
}

/// Write the project lock file. Refuses when the file names another active
/// holder. A stale lock file is replaced.
pub fn write_lock_file(
    project_path: &str,
    record: &LiveCopyRecord,
    lock: &WriterLock,
    now: u64,
) -> Result<(), String> {
    if project_path.trim().is_empty() {
        return Err("project path is required to write the writer lock file".to_string());
    }
    let path = lock_file_path(project_path);
    if let Ok(text) = fs::read_to_string(&path) {
        if let Ok(existing) = serde_json::from_str::<LockFile>(&text) {
            let old = WriterLock {
                holder: existing.holder,
                kind: existing.kind,
                pc: existing.pc,
                acquired_at: existing.acquired_at,
                expires_at: existing.expires_at,
            };
            if !old.is_expired(now) && !old.holder.eq_ignore_ascii_case(&lock.holder) {
                return Err(format!(
                    "Live copy of {} is locked by {} ({}); the lock file {} names that holder.",
                    project_label(record),
                    old.holder,
                    if old.kind.is_empty() { "writer" } else { old.kind.as_str() },
                    path.display()
                ));
            }
        }
    }
    let file = LockFile {
        schema: 1,
        project: project_label(record),
        project_path: project_path.to_string(),
        holder: lock.holder.clone(),
        kind: lock.kind.clone(),
        pc: lock.pc.clone(),
        acquired_at: lock.acquired_at,
        expires_at: lock.expires_at,
    };
    let text = serde_json::to_string_pretty(&file).map_err(|e| e.to_string())?;
    atomic_write(&path, &text)
}

pub fn read_lock_file(project_path: &str) -> Result<Option<LockFile>, String> {
    let path = lock_file_path(project_path);
    if !path.exists() {
        return Ok(None);
    }
    let text = fs::read_to_string(&path)
        .map_err(|e| format!("cannot read {}: {}", path.display(), e))?;
    let file: LockFile = serde_json::from_str(&text)
        .map_err(|e| format!("bad json in {}: {}", path.display(), e))?;
    Ok(Some(file))
}

fn remove_lock_file(project_path: &str) {
    if project_path.trim().is_empty() {
        return;
    }
    let _ = fs::remove_file(lock_file_path(project_path));
}

/// Acquire the writer lock for a copy. Refuses a non-home copy and a second
/// writer while another holder still holds the lock. Writes both the project
/// lock file and the record.
pub fn acquire_lock_at(
    dir: &Path,
    record: &mut LiveCopyRecord,
    holder: &str,
    kind: &str,
    pc: &str,
    now: u64,
    ttl_secs: u64,
) -> Result<WriterLock, String> {
    let holder = holder.trim();
    if holder.is_empty() {
        return Err("lock holder is required (profile, session, editor or transfer name)".to_string());
    }
    let kind = parse_lock_kind(kind)?;
    let check_pc = if pc.trim().is_empty() {
        record.home_pc.as_str()
    } else {
        pc.trim()
    };
    let path = if same_pc(check_pc, &record.home_pc) {
        record.home_path.clone()
    } else {
        record
            .copies
            .iter()
            .find(|c| same_pc(&c.pc, check_pc))
            .map(|c| c.path.clone())
            .unwrap_or_default()
    };
    check_writable(record, check_pc, &path, holder, now)?;
    let ttl = if ttl_secs == 0 { DEFAULT_TTL_SECS } else { ttl_secs };
    let lock = WriterLock {
        holder: holder.to_string(),
        kind,
        pc: check_pc.to_string(),
        acquired_at: now,
        expires_at: now.saturating_add(ttl),
    };
    write_lock_file(&record.home_path, record, &lock, now)?;
    record.writer = Some(lock.clone());
    record.updated_at = now;
    if let Err(e) = save_record_at(dir, record) {
        remove_lock_file(&record.home_path);
        return Err(e);
    }
    Ok(lock)
}

/// Release the writer lock. Only the holder can release it; a stale lock may
/// be cleared by any caller. Returns true when an active lock was released.
pub fn release_lock_at(
    dir: &Path,
    record: &mut LiveCopyRecord,
    holder: &str,
    now: u64,
) -> Result<bool, String> {
    let who = holder.trim();
    if who.is_empty() {
        return Err("lock holder is required to release the writer lock".to_string());
    }
    let mut released = false;
    if let Some(w) = active_writer(record, now) {
        if !w.holder.eq_ignore_ascii_case(who) {
            return Err(format!(
                "Live copy of {} is locked by {} ({}); only {} can release it.",
                project_label(record),
                w.holder,
                if w.kind.is_empty() { "writer" } else { w.kind.as_str() },
                w.holder
            ));
        }
        released = true;
    }
    record.writer = None;
    record.updated_at = now;
    save_record_at(dir, record)?;
    remove_lock_file(&record.home_path);
    Ok(released)
}

/// Change the home copy. Refused while an active writer lock is held.
/// Existing copies are re-marked: the matching copy becomes home, the rest
/// become archived.
pub fn set_home_at(
    dir: &Path,
    record: &mut LiveCopyRecord,
    pc: &str,
    path: &str,
    now: u64,
) -> Result<(), String> {
    let pc = pc.trim();
    let path = path.trim();
    if pc.is_empty() {
        return Err("home PC is required".to_string());
    }
    if path.is_empty() {
        return Err("home copy path is required".to_string());
    }
    if let Some(w) = active_writer(record, now) {
        return Err(format!(
            "Cannot move the live copy of {} while {} ({}) holds the writer lock. Release it or wait until it expires at {}.",
            project_label(record),
            w.holder,
            if w.kind.is_empty() { "writer" } else { w.kind.as_str() },
            w.expires_at
        ));
    }
    record.home_pc = pc.to_string();
    record.home_path = path.to_string();
    let mut found = false;
    for c in record.copies.iter_mut() {
        if same_pc(&c.pc, pc) && norm(&c.path) == norm(path) {
            c.role = "home".to_string();
            found = true;
        } else {
            c.role = "archived".to_string();
        }
    }
    if !found {
        record.copies.push(CopyEntry {
            pc: pc.to_string(),
            path: path.to_string(),
            role: "home".to_string(),
            last_synced: None,
        });
    }
    record.updated_at = now;
    save_record_at(dir, record)?;
    Ok(())
}

/// Record another copy. It is archived unless it is the recorded home copy.
pub fn add_copy_at(
    dir: &Path,
    record: &mut LiveCopyRecord,
    pc: &str,
    path: &str,
    now: u64,
) -> Result<(), String> {
    let pc = pc.trim();
    let path = path.trim();
    if pc.is_empty() || path.is_empty() {
        return Err("copy PC and path are required".to_string());
    }
    let role = if is_home_copy(record, pc, path) {
        "home"
    } else {
        "archived"
    };
    if let Some(c) = record
        .copies
        .iter_mut()
        .find(|c| same_pc(&c.pc, pc) && norm(&c.path) == norm(path))
    {
        c.role = role.to_string();
    } else {
        record.copies.push(CopyEntry {
            pc: pc.to_string(),
            path: path.to_string(),
            role: role.to_string(),
            last_synced: None,
        });
    }
    record.updated_at = now;
    save_record_at(dir, record)?;
    Ok(())
}

/// Record that the copy was synced at `at`.
pub fn mark_synced_at(
    dir: &Path,
    record: &mut LiveCopyRecord,
    at: u64,
    now: u64,
) -> Result<(), String> {
    record.last_synced = Some(at);
    for c in record.copies.iter_mut() {
        if c.role == "home" {
            c.last_synced = Some(at);
        }
    }
    record.updated_at = now;
    save_record_at(dir, record)?;
    Ok(())
}

/// JSON view for the CLI and API. Adds the live holder and stale marker so a
/// reader never has to compare timestamps itself.
pub fn record_json(record: &LiveCopyRecord, now: u64) -> Value {
    let active = active_writer(record, now);
    let stale = record
        .writer
        .as_ref()
        .map(|w| w.expires_at <= now)
        .unwrap_or(false);
    let mut v = serde_json::to_value(record).unwrap_or_else(|_| json!({}));
    if let Some(obj) = v.as_object_mut() {
        obj.insert("key".into(), json!(key_for_record(record)));
        obj.insert("locked_by".into(), json!(active.map(|w| w.holder.clone())));
        obj.insert("holder_text".into(), json!(holder_text(record, now)));
        obj.insert("stale_lock".into(), json!(stale));
        obj.insert(
            "lock_file".into(),
            json!(if record.home_path.is_empty() {
                String::new()
            } else {
                lock_file_path(&record.home_path).display().to_string()
            }),
        );
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "fbx-live-copy-{}-{}-{}",
            tag,
            std::process::id(),
            store::now()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn seed(dir: &Path, project_path: &str) -> LiveCopyRecord {
        create_or_load_at(dir, "p1", "demo", "homepc", project_path, 100).unwrap()
    }

    #[test]
    fn record_saves_loads_and_tracks_home_archived_and_synced() {
        let dir = temp_dir("record");
        let project = dir.join("demo");
        fs::create_dir_all(&project).unwrap();
        let project_path = project.to_string_lossy().to_string();
        let mut rec = seed(&dir, &project_path);
        assert_eq!(rec.home_pc, "homepc");
        assert_eq!(rec.copies.len(), 1);
        assert_eq!(rec.copies[0].role, "home");

        add_copy_at(&dir, &mut rec, "laptop", "C:/work/demo", 110).unwrap();
        assert_eq!(rec.copies.len(), 2);
        assert!(rec.copies.iter().any(|c| c.pc == "laptop" && c.role == "archived"));
        mark_synced_at(&dir, &mut rec, 500, 510).unwrap();
        assert_eq!(rec.last_synced, Some(500));

        let loaded = load_all_at(&dir);
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].last_synced, Some(500));
        assert!(find_record(&loaded, "p1").is_some());
        assert!(find_record(&loaded, "demo").is_some());
        assert!(find_record(&loaded, &project_path).is_some());
        assert!(find_record(&loaded, "missing").is_none());
        assert_eq!(loaded[0].copies.iter().filter(|c| c.role == "home").count(), 1);

        let json = record_json(&loaded[0], 520);
        assert_eq!(json["key"], "p1");
        assert_eq!(json["locked_by"], Value::Null);
        assert_eq!(json["holder_text"], "unlocked");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn only_home_copy_is_writable() {
        let dir = temp_dir("home");
        let project = dir.join("demo");
        fs::create_dir_all(&project).unwrap();
        let project_path = project.to_string_lossy().to_string();
        let rec = seed(&dir, &project_path);

        assert!(check_writable(&rec, "homepc", &project_path, "alice", 200).is_ok());
        let err = check_writable(&rec, "laptop", "C:/work/demo", "bob", 200).unwrap_err();
        assert!(err.contains("Only the home copy is writable"), "{}", err);
        assert!(err.contains("homepc"), "{}", err);
        assert!(err.contains("not laptop"), "{}", err);
        // Same PC but another path is also refused.
        let err2 = check_writable(&rec, "homepc", "D:/other/demo", "alice", 200).unwrap_err();
        assert!(err2.contains("Only the home copy is writable"), "{}", err2);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn lock_file_names_holder_and_second_writer_is_refused() {
        let dir = temp_dir("lock");
        let project = dir.join("demo");
        fs::create_dir_all(&project).unwrap();
        let project_path = project.to_string_lossy().to_string();
        let mut rec = seed(&dir, &project_path);

        let lock = acquire_lock_at(&dir, &mut rec, "work-profile", "session", "homepc", 1000, 600).unwrap();
        assert_eq!(lock.holder, "work-profile");
        assert_eq!(lock.expires_at, 1600);
        assert_eq!(rec.writer.as_ref().unwrap().holder, "work-profile");
        assert_eq!(active_writer(&rec, 1000).unwrap().holder, "work-profile");

        let path = lock_file_path(&project_path);
        assert!(path.starts_with(project.join(".freebuff")));
        let file = read_lock_file(&project_path).unwrap().unwrap();
        assert_eq!(file.holder, "work-profile");
        assert_eq!(file.kind, "session");
        assert_eq!(file.pc, "homepc");
        assert_eq!(file.expires_at, 1600);

        // Same holder may continue.
        assert!(check_writable(&rec, "homepc", &project_path, "work-profile", 1100).is_ok());
        // A second writer gets the holder's name in the message.
        let err = check_writable(&rec, "homepc", &project_path, "other-profile", 1100).unwrap_err();
        assert!(err.contains("work-profile"), "{}", err);
        assert!(err.contains("session"), "{}", err);
        let err2 = acquire_lock_at(&dir, &mut rec, "other-profile", "editor", "homepc", 1100, 600).unwrap_err();
        assert!(err2.contains("work-profile"), "{}", err2);
        // A non-home copy cannot take the lock even with the holder name.
        let err3 = acquire_lock_at(&dir, &mut rec, "remote", "editor", "laptop", 1100, 600).unwrap_err();
        assert!(err3.contains("Only the home copy is writable") || err3.contains("locked by work-profile"), "{}", err3);

        let json = record_json(&rec, 1100);
        assert_eq!(json["locked_by"], "work-profile");
        assert!(json["holder_text"].as_str().unwrap().contains("work-profile"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn only_holder_releases_and_release_unlocks() {
        let dir = temp_dir("release");
        let project = dir.join("demo");
        fs::create_dir_all(&project).unwrap();
        let project_path = project.to_string_lossy().to_string();
        let mut rec = seed(&dir, &project_path);
        acquire_lock_at(&dir, &mut rec, "alice-session", "editor", "homepc", 100, 500).unwrap();

        let err = release_lock_at(&dir, &mut rec, "bob", 120).unwrap_err();
        assert!(err.contains("alice-session"), "{}", err);
        assert!(active_writer(&rec, 120).is_some());

        assert!(release_lock_at(&dir, &mut rec, "alice-session", 130).unwrap());
        assert!(active_writer(&rec, 130).is_none());
        assert!(!lock_file_path(&project_path).exists());
        assert!(check_writable(&rec, "homepc", &project_path, "bob", 140).is_ok());
        // Releasing again is harmless and reports no active lock.
        assert!(!release_lock_at(&dir, &mut rec, "alice-session", 150).unwrap());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn stale_lock_expires_and_allows_new_holder() {
        let dir = temp_dir("stale");
        let project = dir.join("demo");
        fs::create_dir_all(&project).unwrap();
        let project_path = project.to_string_lossy().to_string();
        let mut rec = seed(&dir, &project_path);
        acquire_lock_at(&dir, &mut rec, "old-profile", "session", "homepc", 100, 50).unwrap();
        assert!(check_writable(&rec, "homepc", &project_path, "old-profile", 149).is_ok());
        assert!(check_writable(&rec, "homepc", &project_path, "new-profile", 149).is_err());
        // At expires_at the lock is stale: check passes and a new holder can lock.
        assert!(active_writer(&rec, 150).is_none());
        assert!(check_writable(&rec, "homepc", &project_path, "new-profile", 150).is_ok());
        let lock = acquire_lock_at(&dir, &mut rec, "new-profile", "transfer", "homepc", 150, 100).unwrap();
        assert_eq!(lock.holder, "new-profile");
        assert_eq!(read_lock_file(&project_path).unwrap().unwrap().holder, "new-profile");
        let txt = holder_text(&rec, 160);
        assert!(txt.contains("new-profile"), "{}", txt);
        let txt_expired = holder_text(&rec, 999);
        assert!(txt_expired.contains("stale lock from new-profile expired"), "{}", txt_expired);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn cannot_move_home_while_locked_and_new_home_archives_old() {
        let dir = temp_dir("move");
        let old = dir.join("demo-old");
        let new = dir.join("demo-new");
        fs::create_dir_all(&old).unwrap();
        fs::create_dir_all(&new).unwrap();
        let old_path = old.to_string_lossy().to_string();
        let new_path = new.to_string_lossy().to_string();
        let mut rec = seed(&dir, &old_path);
        add_copy_at(&dir, &mut rec, "laptop", &new_path, 110).unwrap();

        acquire_lock_at(&dir, &mut rec, "home-session", "session", "homepc", 120, 300).unwrap();
        let err = set_home_at(&dir, &mut rec, "laptop", &new_path, 130).unwrap_err();
        assert!(err.contains("home-session"), "{}", err);
        assert_eq!(rec.home_pc, "homepc");

        release_lock_at(&dir, &mut rec, "home-session", 140).unwrap();
        set_home_at(&dir, &mut rec, "laptop", &new_path, 150).unwrap();
        assert_eq!(rec.home_pc, "laptop");
        assert_eq!(rec.home_path, new_path);
        assert!(is_home_copy(&rec, "laptop", &new_path));
        assert!(!is_home_copy(&rec, "homepc", &old_path));
        let old_copy = rec.copies.iter().find(|c| c.pc == "homepc").unwrap();
        assert_eq!(old_copy.role, "archived");
        let new_copy = rec.copies.iter().find(|c| c.pc == "laptop").unwrap();
        assert_eq!(new_copy.role, "home");
        assert!(check_writable(&rec, "laptop", &new_path, "anyone", 160).is_ok());
        let err_old = check_writable(&rec, "homepc", &old_path, "anyone", 160).unwrap_err();
        assert!(err_old.contains("Only the home copy is writable"), "{}", err_old);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn bad_lock_kind_and_empty_holder_are_refused() {
        let dir = temp_dir("bad");
        let project = dir.join("demo");
        fs::create_dir_all(&project).unwrap();
        let project_path = project.to_string_lossy().to_string();
        let mut rec = seed(&dir, &project_path);
        let err = acquire_lock_at(&dir, &mut rec, "alice", "nonsense", "homepc", 100, 60).unwrap_err();
        assert!(err.contains("unknown lock kind"), "{}", err);
        let err2 = acquire_lock_at(&dir, &mut rec, "  ", "session", "homepc", 100, 60).unwrap_err();
        assert!(err2.contains("holder is required"), "{}", err2);
        assert_eq!(parse_lock_kind("").unwrap(), "writer");
        assert_eq!(parse_lock_kind("SESSION").unwrap(), "session");
        let _ = fs::remove_dir_all(&dir);
    }
}
