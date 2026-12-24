//! Transfer source retention: keep the source, plain move vs copy words,
//! explicit one-click rollback, and never move profiles, logins or secrets.
//!
//! Every verified transfer gets a source record in
//! `<config_dir>/transfer-sources.json` (override `FBX_TRANSFER_SOURCE_FILE`).
//! The record holds the included file manifest with SHA-256 checksums so a
//! later delete or rollback is checked against the same list. Deleting files
//! from the source needs a verified target and an explicit human yes; it
//! removes only the transferred project files and leaves profiles, logins,
//! secrets, logs and caches untouched. Rollback sets the source copy as home
//! again with one action; if the transferred files were deleted, it restores
//! them from the verified target first.

use crate::archive_transfer::{self, sha256_hex};
use crate::store;
use crate::transfer_verify::VerifyReport;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};

pub const SCHEMA: u32 = 1;
pub const STATE_FILE: &str = "transfer-sources.json";

const LOGIN_DIRS: &[&str] = &[
    ".ssh",
    ".gnupg",
    ".aws",
    ".azure",
    ".kube",
    ".password-store",
    ".1password",
    "keychains",
];

const LOGIN_FILES: &[&str] = &[
    "login data",
    "login data for account",
    "cookies",
    "cookies.sqlite",
    "logins.json",
    "key3.db",
    "key4.db",
    "cert9.db",
    "web data",
    "local state",
    "auth.json",
    ".netrc",
    "netrc",
];

/// Exact names and patterns that must stay off every transfer list.
pub fn protected_excludes() -> Vec<String> {
    let mut out: Vec<String> = vec![
        "profiles".into(),
        ".ssh".into(),
        ".gnupg".into(),
        ".aws".into(),
        ".azure".into(),
        ".kube".into(),
        ".password-store".into(),
        ".1password".into(),
        "secrets".into(),
        "login data".into(),
        "cookies.sqlite".into(),
        "logins.json".into(),
        "key4.db".into(),
        "key3.db".into(),
        "cert9.db".into(),
        "*_token".into(),
        "token.json".into(),
    ];
    for s in LOGIN_DIRS {
        if !out.iter().any(|x| x == s) {
            out.push((*s).to_string());
        }
    }
    for s in LOGIN_FILES {
        if !out.iter().any(|x| x == s) {
            out.push((*s).to_string());
        }
    }
    out
}

pub fn is_login_dir(name: &str) -> bool {
    let lower = name.trim().to_ascii_lowercase();
    LOGIN_DIRS.iter().any(|d| *d == lower)
}

fn is_login_file(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    LOGIN_FILES.iter().any(|d| *d == lower)
}

/// Classify a relative path that must never be part of a transfer list.
/// Returns a short reason (`profile`, `login`, `secret`, `token`, `log`,
/// `state` or `cache`) or `None` for a normal project file.
pub fn excluded_reason(rel: &str) -> Option<&'static str> {
    let normalized = rel.replace('\\', "/");
    let ends_slash = normalized.ends_with('/');
    let parts: Vec<&str> = normalized.split('/').filter(|s| !s.is_empty()).collect();
    if parts.is_empty() {
        return None;
    }
    for (idx, part) in parts.iter().enumerate() {
        let lower = part.to_ascii_lowercase();
        let is_dir = idx + 1 < parts.len() || ends_slash;
        if is_dir {
            if lower == "profiles" {
                return Some("profile");
            }
            if is_login_dir(&lower) || lower == "secrets" || lower == ".secrets" {
                return Some(if is_login_dir(&lower) { "login" } else { "secret" });
            }
            if lower == ".git" || part.starts_with(".fbx-") || crate::files::is_skipped_dir(part) {
                return Some("cache");
            }
        }
    }
    let raw_name = *parts.last().unwrap();
    let lower = raw_name.to_ascii_lowercase();
    if lower == "profiles" {
        return Some("profile");
    }
    if is_login_dir(&lower) || is_login_file(raw_name) || lower == "login data" {
        return Some("login");
    }
    if crate::jobs::is_secret_file(raw_name)
        || lower.starts_with(".env")
        || lower == "secrets"
        || lower.starts_with("secrets.")
        || lower.ends_with(".token")
    {
        return Some("secret");
    }
    if lower == "panel_token" || lower.ends_with("_token") || lower == "token.json" {
        return Some("token");
    }
    if lower.ends_with(".log")
        || matches!(
            lower.as_str(),
            "panel-link.txt" | "join-link.txt" | "join-long-link.txt"
        )
    {
        return Some("log");
    }
    if raw_name.starts_with(".fbx-") {
        return Some("state");
    }
    if crate::files::is_skipped_dir(raw_name) {
        return Some("cache");
    }
    None
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct TransferItem {
    /// POSIX relative path inside the project.
    pub path: String,
    pub size: u64,
    pub sha256: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct ExcludedItem {
    pub path: String,
    pub reason: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct TransferList {
    pub source: String,
    pub included: Vec<TransferItem>,
    pub included_bytes: u64,
    pub excluded: Vec<ExcludedItem>,
    pub excluded_count: usize,
    pub protected_excludes: Vec<String>,
}

struct ListedScan {
    included: Vec<TransferItem>,
    excluded: Vec<ExcludedItem>,
    excluded_count: usize,
}

fn walk_list(
    root: &Path,
    rel_prefix: &str,
    depth: usize,
    out: &mut ListedScan,
) -> Result<(), String> {
    if depth > 32 {
        return Ok(());
    }
    let dir = if rel_prefix.is_empty() {
        root.to_path_buf()
    } else {
        let rel = archive_transfer::safe_rel(rel_prefix)
            .ok_or_else(|| format!("unsafe path: {}", rel_prefix))?;
        root.join(rel)
    };
    let rd = fs::read_dir(&dir)
        .map_err(|e| format!("cannot read folder {}: {}", dir.display(), e))?;
    let mut entries: Vec<_> = Vec::new();
    for item in rd {
        entries.push(item.map_err(|e| format!("cannot read folder {}: {}", dir.display(), e))?);
    }
    entries.sort_by_key(|e| {
        let name = e.file_name().to_string_lossy().to_string();
        (name.to_ascii_lowercase(), name)
    });
    for entry in entries {
        let name = entry.file_name().to_string_lossy().to_string();
        let rel = if rel_prefix.is_empty() {
            name.clone()
        } else {
            format!("{}/{}", rel_prefix, name)
        };
        let meta = match fs::symlink_metadata(entry.path()) {
            Ok(m) => m,
            Err(_) => continue,
        };
        if meta.file_type().is_symlink() {
            out.excluded_count += 1;
            out.excluded.push(ExcludedItem {
                path: rel,
                reason: "symlink".into(),
            });
            continue;
        }
        if meta.is_dir() {
            if let Some(reason) = excluded_reason(&rel) {
                out.excluded_count += 1;
                out.excluded.push(ExcludedItem { path: rel, reason: reason.into() });
            } else {
                walk_list(root, &rel, depth + 1, out)?;
            }
            continue;
        }
        if !meta.is_file() {
            out.excluded_count += 1;
            out.excluded.push(ExcludedItem { path: rel, reason: "special".into() });
            continue;
        }
        if let Some(reason) = excluded_reason(&rel) {
            out.excluded_count += 1;
            out.excluded.push(ExcludedItem { path: rel, reason: reason.into() });
            continue;
        }
        let bytes = fs::read(entry.path())
            .map_err(|e| format!("cannot read source file {}: {}", rel, e))?;
        out.included.push(TransferItem {
            path: rel,
            size: bytes.len() as u64,
            sha256: sha256_hex(&bytes),
        });
    }
    Ok(())
}

/// Build the transfer list: included files with size and SHA-256, plus the
/// excluded paths and why each is left out. Profiles, logins and secrets are
/// always excluded and can never appear in `included`.
pub fn list_transfer_files(source: &Path) -> Result<TransferList, String> {
    if !source.exists() {
        return Err(format!("source folder not found: {}", source.display()));
    }
    if !source.is_dir() {
        return Err(format!("source is not a folder: {}", source.display()));
    }
    let root = archive_transfer::canonical_or_absolute(source);
    let mut out = ListedScan {
        included: Vec::new(),
        excluded: Vec::new(),
        excluded_count: 0,
    };
    walk_list(&root, "", 0, &mut out)?;
    out.included.sort_by(|a, b| a.path.cmp(&b.path));
    out.excluded.sort_by(|a, b| a.path.cmp(&b.path));
    // Defensive guard: drop any included path that somehow matches a
    // protected rule. This should never happen because walk_list checks first.
    let mut dropped = 0usize;
    out.included.retain(|f| {
        if let Some(reason) = excluded_reason(&f.path) {
            out.excluded_count += 1;
            out.excluded.push(ExcludedItem {
                path: f.path.clone(),
                reason: reason.into(),
            });
            dropped += 1;
            false
        } else {
            true
        }
    });
    if dropped > 0 {
        out.excluded.sort_by(|a, b| a.path.cmp(&b.path));
    }
    let included_bytes: u64 = out.included.iter().map(|f| f.size).sum();
    Ok(TransferList {
        source: crate::files::clean_path(&root),
        included: out.included,
        included_bytes,
        excluded: out.excluded,
        excluded_count: out.excluded_count,
        protected_excludes: protected_excludes(),
    })
}

/// Plain words for one transfer mode. Each mode says what happens to the
/// source, the target and deletion, without jargon.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct ModeExplanation {
    pub mode: String,
    pub title: String,
    pub source_effect: String,
    pub target_effect: String,
    pub delete_rule: String,
    pub plain: String,
}

pub fn normalize_mode(mode: &str) -> &'static str {
    match mode.trim().to_ascii_lowercase().as_str() {
        "move" => "move",
        _ => "copy",
    }
}

pub fn explain_mode(mode: &str) -> ModeExplanation {
    match normalize_mode(mode) {
        "move" => ModeExplanation {
            mode: "move".into(),
            title: "Move".into(),
            source_effect: "The source stays on this PC and becomes archived after the target verifies. It is deleted only after you say so.".into(),
            target_effect: "The target gets the project copy and becomes the home copy. Bufferx checks every file on the target before anything changes.".into(),
            delete_rule: "Bufferx removes only the transferred project files from the source, and only after the target verifies and you give an explicit yes. Profiles, logins and secrets never move and stay on the source.".into(),
            plain: "Move: Bufferx copies the project to the target and checks each file. The source stays where it is; the source becomes archived after the target verifies and stays until you say it can be deleted. Profiles, logins and secrets never move; they stay on the source.".into(),
        },
        _ => ModeExplanation {
            mode: "copy".into(),
            title: "Copy".into(),
            source_effect: "The source stays exactly as it is. Bufferx never deletes or changes it in copy mode.".into(),
            target_effect: "The target gets a second copy of the project. The source stays the home copy.".into(),
            delete_rule: "Nothing is deleted from the source in copy mode. Profiles, logins and secrets never move.".into(),
            plain: "Copy: Bufferx copies the project to the target. The source stays exactly as it is and is never deleted. Profiles, logins and secrets never move.".into(),
        },
    }
}

/// One kept-source record for a verified transfer.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct SourceRecord {
    #[serde(default)]
    pub schema: u32,
    pub id: String,
    pub project: String,
    pub mode: String,
    pub method: String,
    pub source_path: String,
    pub target_path: String,
    #[serde(default)]
    pub from_pc: String,
    #[serde(default)]
    pub to_pc: String,
    pub verified: bool,
    pub verified_at: u64,
    pub files_checked: usize,
    pub bytes_checked: u64,
    /// True while the source copy is still there for the user.
    #[serde(default)]
    pub source_kept: bool,
    #[serde(default)]
    pub kept_note: String,
    #[serde(default)]
    pub delete_rule: String,
    #[serde(default)]
    pub mode_plain: String,
    /// Included files and SHA-256 checksums from the verified transfer.
    #[serde(default)]
    pub files: Vec<TransferItem>,
    #[serde(default)]
    pub excluded_count: usize,
    #[serde(default)]
    pub excluded_protected: Vec<String>,
    /// Set only after a verified target and an explicit human yes.
    #[serde(default)]
    pub deleted_at: Option<u64>,
    #[serde(default)]
    pub deleted_files: usize,
    #[serde(default)]
    pub rolled_back: bool,
    #[serde(default)]
    pub rolled_back_at: Option<u64>,
    #[serde(default)]
    pub restored_files: usize,
    pub created_at: u64,
    pub updated_at: u64,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct DeleteReport {
    pub ok: bool,
    pub id: String,
    pub deleted_files: usize,
    pub kept_protected: usize,
    pub target_verified: bool,
    pub message: String,
    pub deleted_at: u64,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct RollbackReport {
    pub ok: bool,
    pub id: String,
    pub restored_files: usize,
    pub intact_files: usize,
    pub target_kept: bool,
    pub source_home: bool,
    pub message: String,
    pub rolled_back_at: u64,
}

pub fn state_path() -> PathBuf {
    if let Ok(p) = std::env::var("FBX_TRANSFER_SOURCE_FILE") {
        let t = p.trim();
        if !t.is_empty() {
            return PathBuf::from(t);
        }
    }
    store::config_dir().join(STATE_FILE)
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

pub fn load_at(file: &Path) -> Result<Vec<SourceRecord>, String> {
    if !file.exists() {
        return Ok(Vec::new());
    }
    let text = fs::read_to_string(file)
        .map_err(|e| format!("cannot read {}: {}", file.display(), e))?;
    if text.trim().is_empty() {
        return Ok(Vec::new());
    }
    serde_json::from_str::<Vec<SourceRecord>>(&text)
        .map_err(|e| format!("bad json in {}: {}", file.display(), e))
}

pub fn save_at(file: &Path, records: &[SourceRecord]) -> Result<(), String> {
    let text = serde_json::to_string_pretty(records).map_err(|e| e.to_string())?;
    atomic_write(file, &text)
}

pub fn load_all() -> Result<Vec<SourceRecord>, String> {
    load_at(&state_path())
}

fn next_id(records: &[SourceRecord]) -> String {
    let mut max = 0u64;
    for r in records {
        if let Some(n) = r.id.strip_prefix("SRC").and_then(|s| s.parse::<u64>().ok()) {
            if n > max {
                max = n;
            }
        }
    }
    format!("SRC{:03}", max + 1)
}

/// JSON view with derived flags used by the CLI and panel.
pub fn record_json(rec: &SourceRecord) -> Value {
    let mut v = serde_json::to_value(rec).unwrap_or_else(|_| json!({}));
    if let Some(obj) = v.as_object_mut() {
        let can_delete = rec.verified
            && !rec.rolled_back
            && rec.deleted_at.is_none()
            && rec.source_kept;
        obj.insert("can_delete_source".into(), json!(can_delete));
        obj.insert("delete_needs_confirm".into(), json!(true));
        let state = if rec.rolled_back {
            "rolled_back"
        } else if rec.deleted_at.is_some() {
            "deleted"
        } else {
            "kept"
        };
        obj.insert("source_state".into(), json!(state));
        obj.insert(
            "state_text".into(),
            json!(match state {
                "rolled_back" => "Rolled back: the source copy is home again",
                "deleted" => "Transferred files removed after your yes; profile, login and secret files stayed",
                _ => "Source kept until you say it can be deleted",
            }),
        );
    }
    v
}

/// Record a verified transfer and keep the source. Refuses when verification
/// did not pass, because deletion must never be enabled without proof.
#[allow(clippy::too_many_arguments)]
pub fn record_verified_at(
    file: &Path,
    project: &str,
    from_pc: &str,
    to_pc: &str,
    source: &Path,
    target: &Path,
    mode: &str,
    method: &str,
    report: &VerifyReport,
    now: u64,
) -> Result<SourceRecord, String> {
    if !report.ok {
        return Err(format!(
            "source record not saved: transfer verification failed ({})",
            if report.message.trim().is_empty() {
                "no verified report"
            } else {
                report.message.trim()
            }
        ));
    }
    let mode = normalize_mode(mode);
    let explain = explain_mode(mode);
    let project_label = if project.trim().is_empty() {
        source
            .file_name()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| "project".to_string())
    } else {
        project.trim().to_string()
    };
    let src = archive_transfer::canonical_or_absolute(source);
    let dst = archive_transfer::canonical_or_absolute(target);
    let list = list_transfer_files(source).unwrap_or_default();
    let excluded_protected: Vec<String> = list
        .excluded
        .iter()
        .filter(|e| matches!(e.reason.as_str(), "profile" | "login" | "secret" | "token"))
        .map(|e| e.path.clone())
        .collect();
    let mut records = load_at(file)?;
    let id = next_id(&records);
    let rec = SourceRecord {
        schema: SCHEMA,
        id,
        project: project_label,
        mode: mode.to_string(),
        method: if method.trim().is_empty() {
            "local-transfer".to_string()
        } else {
            method.trim().to_string()
        },
        source_path: crate::files::clean_path(&src),
        target_path: crate::files::clean_path(&dst),
        from_pc: from_pc.trim().to_string(),
        to_pc: to_pc.trim().to_string(),
        verified: true,
        verified_at: if report.verified_at == 0 {
            now
        } else {
            report.verified_at
        },
        files_checked: report.files_checked,
        bytes_checked: report.bytes_checked,
        source_kept: true,
        kept_note: "The source stays until you say it can be deleted. A verified target and your explicit yes are required."
            .to_string(),
        delete_rule: explain.delete_rule.clone(),
        mode_plain: explain.plain.clone(),
        files: list.included,
        excluded_count: list.excluded_count,
        excluded_protected,
        deleted_at: None,
        deleted_files: 0,
        rolled_back: false,
        rolled_back_at: None,
        restored_files: 0,
        created_at: now,
        updated_at: now,
    };
    records.push(rec.clone());
    save_at(file, &records)?;
    Ok(rec)
}

#[allow(clippy::too_many_arguments)]
pub fn record_verified(
    project: &str,
    from_pc: &str,
    to_pc: &str,
    source: &Path,
    target: &Path,
    mode: &str,
    method: &str,
    report: &VerifyReport,
    now: u64,
) -> Result<SourceRecord, String> {
    record_verified_at(
        &state_path(),
        project,
        from_pc,
        to_pc,
        source,
        target,
        mode,
        method,
        report,
        now,
    )
}

fn safe_rel(rel: &str) -> Result<PathBuf, String> {
    archive_transfer::safe_rel(rel).ok_or_else(|| format!("unsafe path in transfer record: {}", rel))
}

/// Check that each recorded included file is on the target with the same
/// SHA-256 and size. Returns a refusal message on the first mismatch.
fn verify_target_manifest(rec: &SourceRecord) -> Result<(), String> {
    let target = Path::new(&rec.target_path);
    if !target.is_dir() {
        return Err(format!("target folder is missing: {}", rec.target_path));
    }
    for item in &rec.files {
        let rel = safe_rel(&item.path)?;
        let full = target.join(&rel);
        let bytes = fs::read(&full)
            .map_err(|e| format!("target file {} cannot be read: {}", item.path, e))?;
        if bytes.len() as u64 != item.size || sha256_hex(&bytes) != item.sha256 {
            return Err(format!(
                "target file {} does not match the verified checksum",
                item.path
            ));
        }
    }
    Ok(())
}

/// Delete only the transferred project files from the source, after a fresh
/// target check and an explicit human yes. Profiles, logins, secrets, logs
/// and caches stay on the source. Never deletes the source folder itself.
pub fn delete_source_after_approval_at(
    file: &Path,
    id: &str,
    human_confirmed: bool,
    now: u64,
) -> Result<DeleteReport, String> {
    let key = id.trim();
    if key.is_empty() {
        return Err("transfer source record id is required".into());
    }
    let mut records = load_at(file)?;
    let rec = records
        .iter_mut()
        .find(|r| r.id.eq_ignore_ascii_case(key))
        .ok_or_else(|| format!("transfer source record not found: {}", key))?;
    if !human_confirmed {
        return Err(
            "source not deleted: deletion needs your explicit yes (use --confirm-source-delete after the transfer verifies)."
                .into(),
        );
    }
    if !rec.verified {
        return Err("source not deleted: this transfer is not verified.".into());
    }
    if rec.rolled_back {
        return Err(format!(
            "source not deleted: transfer {} was rolled back and the source copy is home again.",
            rec.id
        ));
    }
    if let Some(at) = rec.deleted_at {
        return Err(format!(
            "source not deleted: transferred files were already removed at {}.",
            at
        ));
    }
    let source = Path::new(&rec.source_path);
    if !source.is_dir() {
        return Err(format!("source folder is missing: {}", rec.source_path));
    }
    verify_target_manifest(rec).map_err(|e| format!("source not deleted: {}", e))?;
    if rec.files.is_empty() {
        return Err(
            "source not deleted: there are no transferred project files in the record (only protected files)."
                .into(),
        );
    }
    // All checks passed. Delete only recorded included files.
    let mut deleted = 0usize;
    for item in &rec.files {
        let rel = safe_rel(&item.path)?;
        let full = source.join(&rel);
        if !full.exists() {
            continue;
        }
        if full.is_dir() {
            return Err(format!(
                "source file {} is now a folder; stop and check the source by hand.",
                item.path
            ));
        }
        fs::remove_file(&full)
            .map_err(|e| format!("cannot remove source file {}: {}", item.path, e))?;
        deleted += 1;
        // Remove empty parent folders, but never the source root.
        let mut parent = full.parent().map(|p| p.to_path_buf());
        while let Some(p) = parent {
            if p == source || !p.starts_with(source) {
                break;
            }
            if fs::remove_dir(&p).is_err() {
                break;
            }
            parent = p.parent().map(|x| x.to_path_buf());
        }
    }
    let list = list_transfer_files(source).unwrap_or_default();
    let kept_protected = list
        .excluded
        .iter()
        .filter(|e| matches!(e.reason.as_str(), "profile" | "login" | "secret" | "token"))
        .count();
    let rec_id = rec.id.clone();
    let source_path = rec.source_path.clone();
    let target_path = rec.target_path.clone();
    rec.deleted_at = Some(now);
    rec.deleted_files = deleted;
    rec.source_kept = false;
    rec.updated_at = now;
    save_at(file, &records)?;
    let report = DeleteReport {
        ok: true,
        id: rec_id,
        deleted_files: deleted,
        kept_protected,
        target_verified: true,
        message: format!(
            "Deleted {} transferred project file(s) from {}. Profiles, logins and secrets stayed on the source. The target copy at {} is kept.",
            deleted, source_path, target_path
        ),
        deleted_at: now,
    };
    Ok(report)
}

pub fn delete_source_after_approval(
    id: &str,
    human_confirmed: bool,
    now: u64,
) -> Result<DeleteReport, String> {
    delete_source_after_approval_at(&state_path(), id, human_confirmed, now)
}

fn try_restore_live_copy_home(rec: &SourceRecord, dir: &Path, now: u64) -> Result<bool, String> {
    let records = crate::live_copy::load_all_at(dir);
    let Some(lc) = crate::live_copy::find_record_for(
        &records,
        "",
        &rec.project,
        &rec.source_path,
    ) else {
        return Ok(false);
    };
    if let Some(w) = crate::live_copy::active_writer(lc, now) {
        return Err(format!(
            "rollback refused: live copy of {} is locked by {} ({}); release the lock or wait until it expires.",
            lc.project,
            w.holder,
            if w.kind.is_empty() { "writer" } else { w.kind.as_str() }
        ));
    }
    let source_pc = if !rec.from_pc.trim().is_empty() {
        rec.from_pc.trim().to_string()
    } else if !lc.home_pc.trim().is_empty() {
        lc.home_pc.clone()
    } else {
        "local".to_string()
    };
    let target_pc = if !rec.to_pc.trim().is_empty() {
        rec.to_pc.trim().to_string()
    } else {
        "target".to_string()
    };
    let mut lc_mut = lc.clone();
    // Keep the target copy as an archived copy, then make the source home.
    if !same_pc_opt(&source_pc, &target_pc) || !norm_path(&rec.target_path).eq(&norm_path(&lc_mut.home_path)) {
        let _ = crate::live_copy::add_copy_at(
            dir,
            &mut lc_mut,
            &target_pc,
            &rec.target_path,
            now,
        );
    }
    crate::live_copy::set_home_at(dir, &mut lc_mut, &source_pc, &rec.source_path, now)?;
    Ok(true)
}

fn same_pc_opt(a: &str, b: &str) -> bool {
    !a.trim().is_empty() && !b.trim().is_empty() && a.trim().eq_ignore_ascii_case(b.trim())
}

fn norm_path(p: &str) -> String {
    p.replace('\\', "/").trim_end_matches('/').to_ascii_lowercase()
}

/// One-click rollback: the source copy becomes home again and the target copy
/// stays as an archived copy. If the transferred files were deleted from the
/// source, restore them first from the verified target. Never touches
/// profiles, logins, secrets or files changed on the source since the transfer.
pub fn rollback_at(file: &Path, id: &str, now: u64) -> Result<RollbackReport, String> {
    rollback_in(file, &crate::live_copy::records_dir(), id, now)
}

fn rollback_in(
    file: &Path,
    live_dir: &Path,
    id: &str,
    now: u64,
) -> Result<RollbackReport, String> {
    let key = id.trim();
    if key.is_empty() {
        return Err("transfer source record id is required".into());
    }
    let mut records = load_at(file)?;
    let rec = records
        .iter_mut()
        .find(|r| r.id.eq_ignore_ascii_case(key))
        .ok_or_else(|| format!("transfer source record not found: {}", key))?;
    if rec.rolled_back {
        return Err(format!(
            "transfer {} was already rolled back at {}.",
            rec.id,
            rec.rolled_back_at.unwrap_or(0)
        ));
    }
    let source = Path::new(&rec.source_path);
    let target = Path::new(&rec.target_path);
    // Check live-copy lock before writing any restored file.
    let live_check = {
        let lc = crate::live_copy::load_all_at(live_dir);
        crate::live_copy::find_record_for(&lc, "", &rec.project, &rec.source_path).and_then(|r| {
            crate::live_copy::active_writer(r, now).map(|w| {
                format!(
                    "rollback refused: live copy of {} is locked by {} ({}); release the lock or wait until it expires.",
                    r.project,
                    w.holder,
                    if w.kind.is_empty() { "writer" } else { w.kind.as_str() }
                )
            })
        })
    };
    if let Some(err) = live_check {
        return Err(err);
    }

    // Check every recorded file before changing anything.
    let mut to_restore: Vec<TransferItem> = Vec::new();
    let mut intact = 0usize;
    for item in &rec.files {
        let rel = safe_rel(&item.path)?;
        let src_file = source.join(&rel);
        if src_file.exists() {
            let bytes = fs::read(&src_file)
                .map_err(|e| format!("cannot read source file {}: {}", item.path, e))?;
            if bytes.len() as u64 == item.size && sha256_hex(&bytes) == item.sha256 {
                intact += 1;
                continue;
            }
            return Err(format!(
                "rollback refused: source file {} changed since the transfer; keep it or move it aside first.",
                item.path
            ));
        }
        let tgt_file = target.join(&rel);
        let bytes = fs::read(&tgt_file).map_err(|e| {
            format!(
                "rollback refused: target file {} cannot be read: {}",
                item.path, e
            )
        })?;
        if bytes.len() as u64 != item.size || sha256_hex(&bytes) != item.sha256 {
            return Err(format!(
                "rollback refused: target file {} does not match the verified checksum.",
                item.path
            ));
        }
        to_restore.push(item.clone());
    }

    fs::create_dir_all(source)
        .map_err(|e| format!("cannot create source folder {}: {}", source.display(), e))?;
    for item in &to_restore {
        let rel = safe_rel(&item.path)?;
        let tgt_file = target.join(&rel);
        let dest = source.join(&rel);
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("cannot create folder {}: {}", parent.display(), e))?;
        }
        let bytes = fs::read(&tgt_file)
            .map_err(|e| format!("cannot read target file {}: {}", item.path, e))?;
        if bytes.len() as u64 != item.size || sha256_hex(&bytes) != item.sha256 {
            return Err(format!(
                "rollback stopped: target file {} changed during rollback.",
                item.path
            ));
        }
        fs::write(&dest, &bytes)
            .map_err(|e| format!("cannot restore source file {}: {}", item.path, e))?;
    }
    let restored = to_restore.len();
    let source_home = try_restore_live_copy_home(rec, live_dir, now)?;
    let rec_id = rec.id.clone();
    let source_path = rec.source_path.clone();
    rec.source_kept = true;
    rec.rolled_back = true;
    rec.rolled_back_at = Some(now);
    rec.restored_files = restored;
    rec.updated_at = now;
    save_at(file, &records)?;
    let report = RollbackReport {
        ok: true,
        id: rec_id,
        restored_files: restored,
        intact_files: intact,
        target_kept: true,
        source_home,
        message: if restored > 0 {
            format!(
                "Rolled back: restored {} file(s) from the verified target to {}. The source is kept and the target copy stays archived.",
                restored, source_path
            )
        } else {
            format!(
                "Rolled back: the source at {} is intact and is the kept copy again. The target copy stays archived.",
                source_path
            )
        },
        rolled_back_at: now,
    };
    Ok(report)
}

pub fn rollback(id: &str, now: u64) -> Result<RollbackReport, String> {
    rollback_at(&state_path(), id, now)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::live_copy;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{SystemTime, UNIX_EPOCH};

    static SEQ: AtomicU64 = AtomicU64::new(0);

    struct TestDir {
        path: PathBuf,
    }

    impl TestDir {
        fn new(tag: &str) -> Self {
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0);
            let seq = SEQ.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "fbx-transfer-source-{}-{}-{}-{}",
                tag,
                std::process::id(),
                nanos,
                seq
            ));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(&path).unwrap();
            Self { path }
        }
    }

    impl Drop for TestDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.path);
        }
    }

    fn write(root: &Path, rel: &str, bytes: &[u8]) {
        let full = root.join(rel);
        if let Some(parent) = full.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(full, bytes).unwrap();
    }

    fn copied_ok_report(files: usize, bytes: u64) -> VerifyReport {
        VerifyReport {
            ok: true,
            stage: "done".into(),
            files_checked: files,
            bytes_checked: bytes,
            verified_at: 50,
            message: format!("Verified {} file(s) ({} bytes)", files, bytes),
            ..VerifyReport::default()
        }
    }

    #[test]
    fn move_and_copy_explain_what_happens_to_the_source() {
        let mv = explain_mode("move");
        assert_eq!(mv.mode, "move");
        assert!(mv.plain.starts_with("Move:"));
        assert!(mv.plain.contains("source stays"));
        assert!(mv.plain.contains("until you say it can be deleted"));
        assert!(mv.plain.contains("Profiles, logins and secrets never move"));
        assert!(mv.delete_rule.contains("explicit yes"));
        let cp = explain_mode("copy");
        assert_eq!(cp.mode, "copy");
        assert!(cp.plain.starts_with("Copy:"));
        assert!(cp.plain.contains("source stays exactly as it is"));
        assert!(cp.plain.contains("never deleted"));
        assert!(cp.delete_rule.contains("Nothing is deleted"));
        assert_ne!(mv.plain, cp.plain);
    }

    #[test]
    fn transfer_list_excludes_profiles_logins_secrets_and_logs() {
        let dir = TestDir::new("list");
        let src = dir.path.join("demo");
        write(&src, "src/main.rs", b"fn main() {}\n");
        write(&src, "docs/read me.md", b"hello\n");
        write(&src, "empty.bin", b"");
        write(&src, "profiles/acct1/state.json", b"{\"login\":true}");
        write(&src, "profiles/acct1/userdata/Cookies", b"cookie");
        write(&src, ".ssh/id_ed25519", b"PRIVATE KEY");
        write(&src, ".ssh/config", b"Host x");
        write(&src, ".gnupg/secring.gpg", b"key");
        write(&src, ".aws/credentials", b"aws");
        write(&src, "secrets/api.txt", b"api key");
        write(&src, ".env", b"TOKEN=abc");
        write(&src, ".env.local", b"TOKEN=def");
        write(&src, "id_rsa", b"key");
        write(&src, "Login Data", b"logins");
        write(&src, "Cookies.sqlite", b"cookies");
        write(&src, "logins.json", b"{}");
        write(&src, "auth.json", b"{}");
        write(&src, "panel_token", b"0123456789abcdef");
        write(&src, "join-link.txt", b"http://x");
        write(&src, "debug.log", b"log line");
        write(&src, "node_modules/pkg/index.js", b"cache");
        write(&src, "target/debug/app.exe", b"cache");
        write(&src, ".fbx-temp/state.json", b"state");

        let list = list_transfer_files(&src).unwrap();
        let included: Vec<&str> = list.included.iter().map(|f| f.path.as_str()).collect();
        assert_eq!(included, vec!["docs/read me.md", "empty.bin", "src/main.rs"]);
        let total: u64 = list.included.iter().map(|f| f.size).sum();
        assert_eq!(list.included_bytes, total);
        assert_eq!(total, 13 + 6);
        let main = list.included.iter().find(|f| f.path == "src/main.rs").unwrap();
        assert_eq!(
            main.sha256,
            sha256_hex(b"fn main() {}\n")
        );
        for bad in [
            "profiles/acct1/state.json",
            "profiles/acct1/userdata/Cookies",
            ".ssh/id_ed25519",
            ".gnupg/secring.gpg",
            ".aws/credentials",
            "secrets/api.txt",
            ".env",
            "id_rsa",
            "Login Data",
            "Cookies.sqlite",
            "logins.json",
            "auth.json",
            "panel_token",
            "join-link.txt",
            "debug.log",
            "node_modules/pkg/index.js",
            "target/debug/app.exe",
        ] {
            assert!(
                !included.contains(&bad),
                "protected or cache file leaked into transfer list: {}",
                bad
            );
        }
        let reason = |path: &str| {
            list.excluded
                .iter()
                .find(|e| e.path == path)
                .map(|e| e.reason.as_str())
        };
        assert_eq!(reason("profiles"), Some("profile"));
        assert_eq!(reason(".ssh"), Some("login"));
        assert_eq!(reason(".gnupg"), Some("login"));
        assert_eq!(reason("secrets"), Some("secret"));
        assert_eq!(reason(".env"), Some("secret"));
        assert_eq!(reason("Login Data"), Some("login"));
        assert_eq!(reason("panel_token"), Some("token"));
        assert_eq!(reason("debug.log"), Some("log"));
        assert_eq!(reason("node_modules"), Some("cache"));
        assert!(list.excluded_count >= 14);
        assert!(list
            .protected_excludes
            .iter()
            .any(|e| e == "profiles"));
        assert!(list
            .protected_excludes
            .iter()
            .any(|e| e == ".ssh"));
    }

    #[test]
    fn unverified_transfer_cannot_create_a_delete_ready_record() {
        let dir = TestDir::new("unverified");
        let file = dir.path.join("sources.json");
        let src = dir.path.join("src");
        let dst = dir.path.join("dst");
        write(&src, "a.txt", b"a");
        write(&dst, "a.txt", b"a");
        let mut report = copied_ok_report(1, 1);
        report.ok = false;
        report.message = "Verification stopped at checksums: mismatch".into();
        let err = record_verified_at(
            &file,
            "demo",
            "homepc",
            "laptop",
            &src,
            &dst,
            "move",
            "archive-zip",
            &report,
            100,
        )
        .unwrap_err();
        assert!(err.contains("verification failed"), "{}", err);
        assert!(load_at(&file).unwrap().is_empty());
    }

    #[test]
    fn verified_record_keeps_source_and_exposes_plain_mode() {
        let dir = TestDir::new("record");
        let file = dir.path.join("sources.json");
        let src = dir.path.join("src");
        let dst = dir.path.join("dst");
        write(&src, "a.txt", b"alpha");
        write(&src, "profiles/acct1/state.json", b"secret");
        write(&src, ".env", b"TOKEN=x");
        write(&dst, "a.txt", b"alpha");
        let report = copied_ok_report(1, 5);
        let rec = record_verified_at(
            &file,
            "demo",
            "homepc",
            "laptop",
            &src,
            &dst,
            "move",
            "archive-zip",
            &report,
            200,
        )
        .unwrap();
        assert_eq!(rec.id, "SRC001");
        assert!(rec.verified);
        assert!(rec.source_kept);
        assert_eq!(rec.mode, "move");
        assert!(rec.mode_plain.contains("source stays"));
        assert!(rec.delete_rule.contains("explicit yes"));
        assert_eq!(rec.files.len(), 1);
        assert_eq!(rec.files[0].path, "a.txt");
        assert!(rec.excluded_protected.iter().any(|p| p == ".env"));
        assert!(src.join("a.txt").exists(), "the source is kept");
        let v = record_json(&rec);
        assert_eq!(v["can_delete_source"], true);
        assert_eq!(v["delete_needs_confirm"], true);
        assert_eq!(v["source_state"], "kept");
        assert!(v["state_text"].as_str().unwrap().contains("Source kept"));

        let second = record_verified_at(
            &file,
            "demo",
            "homepc",
            "laptop",
            &src,
            &dst,
            "copy",
            "archive-zip",
            &report,
            201,
        )
        .unwrap();
        assert_eq!(second.id, "SRC002");
        assert_eq!(second.mode, "copy");
        assert!(second.mode_plain.contains("never deleted"));
    }

    #[test]
    fn delete_refuses_without_human_yes_or_verified_target_and_never_removes_protected() {
        let dir = TestDir::new("delete");
        let file = dir.path.join("sources.json");
        let src = dir.path.join("src");
        let dst = dir.path.join("dst");
        write(&src, "a.txt", b"alpha");
        write(&src, "docs/b.txt", b"beta");
        write(&src, "profiles/acct1/state.json", b"secret");
        write(&src, ".env", b"TOKEN=x");
        write(&src, "id_rsa", b"key");
        write(&src, ".ssh/id_ed25519", b"key");
        write(&src, "debug.log", b"log");
        write(&dst, "a.txt", b"alpha");
        write(&dst, "docs/b.txt", b"beta");
        let report = copied_ok_report(2, 9);
        let rec = record_verified_at(
            &file,
            "demo",
            "homepc",
            "laptop",
            &src,
            &dst,
            "move",
            "archive-zip",
            &report,
            300,
        )
        .unwrap();

        // No explicit yes: nothing is deleted.
        let err = delete_source_after_approval_at(&file, &rec.id, false, 301).unwrap_err();
        assert!(err.contains("explicit yes"), "{}", err);
        assert!(src.join("a.txt").exists());
        assert!(src.join("docs/b.txt").exists());

        // A changed target stops deletion and leaves the source intact.
        write(&dst, "docs/b.txt", b"BETA");
        let err = delete_source_after_approval_at(&file, &rec.id, true, 302).unwrap_err();
        assert!(err.contains("does not match the verified checksum"), "{}", err);
        assert!(src.join("docs/b.txt").exists());
        write(&dst, "docs/b.txt", b"beta");

        // With the manifest target check and explicit yes, only included files go.
        let out = delete_source_after_approval_at(&file, &rec.id, true, 303).unwrap();
        assert!(out.ok);
        assert_eq!(out.deleted_files, 2);
        assert!(out.message.contains("Profiles, logins and secrets stayed"));
        assert!(!src.join("a.txt").exists());
        assert!(!src.join("docs/b.txt").exists());
        assert!(!src.join("docs").exists(), "empty transferred folder cleaned up");
        assert!(src.join("profiles/acct1/state.json").exists());
        assert!(src.join(".env").exists());
        assert!(src.join("id_rsa").exists());
        assert!(src.join(".ssh/id_ed25519").exists());
        assert!(src.join("debug.log").exists());
        assert!(dst.join("a.txt").exists() && dst.join("docs/b.txt").exists());
        let recs = load_at(&file).unwrap();
        assert_eq!(recs[0].deleted_files, 2);
        assert_eq!(recs[0].deleted_at, Some(303));
        assert!(!recs[0].source_kept);
        let again = delete_source_after_approval_at(&file, &rec.id, true, 304).unwrap_err();
        assert!(again.contains("already removed"), "{}", again);
    }

    #[test]
    fn rollback_restores_source_home_and_archives_target_one_click() {
        let dir = TestDir::new("rollback");
        let file = dir.path.join("sources.json");
        let src = dir.path.join("src");
        let dst = dir.path.join("dst");
        write(&src, "a.txt", b"alpha");
        write(&src, ".env", b"TOKEN=x");
        write(&dst, "a.txt", b"alpha");
        let report = copied_ok_report(1, 5);
        let rec = record_verified_at(
            &file,
            "demo",
            "homepc",
            "laptop",
            &src,
            &dst,
            "move",
            "archive-zip",
            &report,
            400,
        )
        .unwrap();

        // Seed a live copy where the target is home and the source is archived.
        let lc_dir = dir.path.join("livecopy");
        let mut lr = live_copy::create_or_load_at(
            &lc_dir,
            "p1",
            "demo",
            "laptop",
            &crate::files::clean_path(&archive_transfer::canonical_or_absolute(&dst)),
            400,
        )
        .unwrap();
        live_copy::add_copy_at(
            &lc_dir,
            &mut lr,
            "homepc",
            &crate::files::clean_path(&archive_transfer::canonical_or_absolute(&src)),
            401,
        )
        .unwrap();
        assert_eq!(lr.home_pc, "laptop");
        assert_eq!(lr.copies.iter().find(|c| c.role == "archived").unwrap().pc, "homepc");

        let out = rollback_in(&file, &lc_dir, &rec.id, 410).unwrap();
        assert!(out.ok);
        assert!(out.source_home);
        assert_eq!(out.restored_files, 0);
        assert_eq!(out.intact_files, 1);
        assert!(out.target_kept);
        assert!(out.message.contains("source"));
        assert!(src.join("a.txt").exists());
        let after = live_copy::load_all_at(&lc_dir);
        assert_eq!(after.len(), 1);
        assert_eq!(after[0].home_pc, "homepc");
        assert_eq!(
            after[0].home_path,
            crate::files::clean_path(&archive_transfer::canonical_or_absolute(&src))
        );
        assert_eq!(
            after[0].copies.iter().find(|c| c.pc == "laptop").unwrap().role,
            "archived"
        );
        assert_eq!(
            after[0].copies.iter().find(|c| c.pc == "homepc").unwrap().role,
            "home"
        );
        let recs = load_at(&file).unwrap();
        assert!(recs[0].rolled_back);
        assert!(recs[0].source_kept);
        assert_eq!(record_json(&recs[0])["source_state"], "rolled_back");
        let again = rollback_in(&file, &lc_dir, &rec.id, 411).unwrap_err();
        assert!(again.contains("already rolled back"), "{}", again);
    }

    #[test]
    fn rollback_after_delete_restores_only_transferred_files_from_target() {
        let dir = TestDir::new("rollback-deleted");
        let file = dir.path.join("sources.json");
        let src = dir.path.join("src");
        let dst = dir.path.join("dst");
        write(&src, "a.txt", b"alpha");
        write(&src, "nested/b.bin", &[0u8, 1, 2, 3]);
        write(&src, "profiles/acct1/state.json", b"secret");
        write(&src, ".env", b"TOKEN=x");
        write(&dst, "a.txt", b"alpha");
        write(&dst, "nested/b.bin", &[0u8, 1, 2, 3]);
        let report = copied_ok_report(2, 9);
        let rec = record_verified_at(
            &file,
            "demo",
            "homepc",
            "laptop",
            &src,
            &dst,
            "move",
            "archive-zip",
            &report,
            500,
        )
        .unwrap();
        let out = delete_source_after_approval_at(&file, &rec.id, true, 501).unwrap();
        assert_eq!(out.deleted_files, 2);
        assert!(!src.join("a.txt").exists());
        assert!(src.join(".env").exists());
        assert!(src.join("profiles/acct1/state.json").exists());

        let lc_dir = dir.path.join("livecopy");
        // A changed target blocks rollback before any write.
        write(&dst, "a.txt", b"ALPHA");
        let err = rollback_in(&file, &lc_dir, &rec.id, 502).unwrap_err();
        assert!(err.contains("rollback refused"), "{}", err);
        assert!(!src.join("a.txt").exists());
        write(&dst, "a.txt", b"alpha");

        let out = rollback_in(&file, &lc_dir, &rec.id, 503).unwrap();
        assert!(out.ok);
        assert_eq!(out.restored_files, 2);
        assert_eq!(out.intact_files, 0);
        assert!(out.message.contains("restored 2 file(s)"));
        assert_eq!(fs::read(src.join("a.txt")).unwrap(), b"alpha");
        assert_eq!(fs::read(src.join("nested/b.bin")).unwrap(), vec![0u8, 1, 2, 3]);
        assert!(src.join(".env").exists());
        assert!(src.join("profiles/acct1/state.json").exists());
        let recs = load_at(&file).unwrap();
        assert!(recs[0].rolled_back);
        assert!(recs[0].source_kept);
        assert_eq!(recs[0].restored_files, 2);
        let out2 = delete_source_after_approval_at(&file, &rec.id, true, 504).unwrap_err();
        assert!(out2.contains("rolled back"), "{}", out2);
    }
}
