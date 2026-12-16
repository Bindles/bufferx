//! Local edit mode: explicit checkout, visible sync-back state and guarded sync.
//!
//! Editing on another PC without moving the home copy is a local edit. The
//! checkout is explicit: it takes the home writer lock and records who holds
//! the checkout on which PC and folder. While checked out, the home copy stays
//! locked, so two writers never overlap. The record always says whether sync
//! back is required, and a build or run is refused until the guarded sync
//! copies the changed files back, verifies the home copy and releases the lock.
//!
//! Records live under `<config_dir>/local-edit/<key>.json` (override
//! `FBX_LOCAL_EDIT_DIR`). This module never runs AI, never opens an editor and
//! never copies profiles, logins or secrets: only the transfer list's safe
//! project files move.

use crate::archive_transfer;
use crate::live_copy::{self, LiveCopyRecord};
use crate::store;
use crate::transfer_source::{self, TransferItem};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

pub const SCHEMA: u32 = 1;
pub const DIR_NAME: &str = "local-edit";
pub const STATE_CHECKED_OUT: &str = "checked_out";
pub const STATE_SYNCED: &str = "synced";
pub const STATE_CANCELLED: &str = "cancelled";
pub const SYNC_PENDING: &str = "pending_sync";
pub const SYNC_LABEL: &str = "Sync back before run";

/// One local edit checkout record. Only one active checkout exists per project.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct EditRecord {
    #[serde(default)]
    pub schema: u32,
    #[serde(default)]
    pub project_id: String,
    #[serde(default)]
    pub project: String,
    #[serde(default)]
    pub home_pc: String,
    #[serde(default)]
    pub home_path: String,
    #[serde(default)]
    pub checkout_pc: String,
    #[serde(default)]
    pub checkout_path: String,
    #[serde(default)]
    pub holder: String,
    /// `checked_out`, `synced` or `cancelled`.
    #[serde(default)]
    pub state: String,
    /// `pending_sync`, `synced` or `cancelled`.
    #[serde(default)]
    pub sync_state: String,
    /// True while the checkout must sync back before a build or run.
    #[serde(default)]
    pub sync_required: bool,
    /// Plain words shown in status: `Sync back before run`, `Synced` or `Cancelled`.
    #[serde(default)]
    pub sync_label: String,
    /// Safe project files on both sides when the checkout started.
    #[serde(default)]
    pub home_base: Vec<TransferItem>,
    #[serde(default)]
    pub checkout_base: Vec<TransferItem>,
    #[serde(default)]
    pub started_at: u64,
    #[serde(default)]
    pub updated_at: u64,
    #[serde(default)]
    pub synced_at: Option<u64>,
    #[serde(default)]
    pub cancelled_at: Option<u64>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct SyncOutcome {
    pub ok: bool,
    pub project: String,
    pub home_pc: String,
    pub home_path: String,
    pub checkout_pc: String,
    pub checkout_path: String,
    pub changed: usize,
    pub added: usize,
    pub deleted: usize,
    pub files_written: usize,
    pub bytes_written: u64,
    pub verified: bool,
    pub lock_released: bool,
    pub message: String,
    pub record: EditRecord,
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

fn norm_path(s: &str) -> String {
    let replaced = s.replace('\\', "/");
    let trimmed = replaced.trim_end_matches('/');
    let plain = trimmed.strip_prefix("//?/").unwrap_or(trimmed);
    plain.trim_end_matches('/').to_ascii_lowercase()
}

fn is_control_path(rel: &str) -> bool {
    let r = rel.replace('\\', "/");
    r == ".freebuff" || r.starts_with(".freebuff/")
}

/// Folder for local edit records. Override with `FBX_LOCAL_EDIT_DIR`.
pub fn edits_dir() -> PathBuf {
    if let Ok(p) = std::env::var("FBX_LOCAL_EDIT_DIR") {
        if !p.trim().is_empty() {
            return PathBuf::from(p);
        }
    }
    store::config_dir().join(DIR_NAME)
}

fn record_file(dir: &Path, project_id: &str, project: &str) -> PathBuf {
    dir.join(format!("{}.json", live_copy::record_key(project_id, project)))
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

fn normalize(rec: &mut EditRecord) {
    rec.schema = SCHEMA;
    rec.project_id = rec.project_id.trim().to_string();
    rec.project = rec.project.trim().to_string();
    rec.home_pc = rec.home_pc.trim().to_string();
    rec.home_path = rec.home_path.trim().to_string();
    rec.checkout_pc = rec.checkout_pc.trim().to_string();
    rec.checkout_path = rec.checkout_path.trim().to_string();
    rec.holder = rec.holder.trim().to_string();
    rec.state = rec.state.trim().to_ascii_lowercase();
    match rec.state.as_str() {
        STATE_CHECKED_OUT => {
            rec.sync_state = SYNC_PENDING.to_string();
            rec.sync_required = true;
            rec.sync_label = SYNC_LABEL.to_string();
        }
        STATE_SYNCED => {
            rec.sync_state = "synced".to_string();
            rec.sync_required = false;
            rec.sync_label = "Synced".to_string();
        }
        STATE_CANCELLED => {
            rec.sync_state = "cancelled".to_string();
            rec.sync_required = false;
            rec.sync_label = "Cancelled".to_string();
        }
        _ => {}
    }
}

/// Save one local edit record under `dir`.
pub fn save_at(dir: &Path, record: &EditRecord) -> Result<PathBuf, String> {
    if record.project.trim().is_empty() && record.project_id.trim().is_empty() {
        return Err("local edit record needs a project name or id".to_string());
    }
    let mut clean = record.clone();
    normalize(&mut clean);
    let path = record_file(dir, &clean.project_id, &clean.project);
    let text = serde_json::to_string_pretty(&clean).map_err(|e| e.to_string())?;
    atomic_write(&path, &text)?;
    Ok(path)
}

/// Load the latest local edit record for one project, if any.
pub fn load_at(
    dir: &Path,
    project_id: &str,
    project: &str,
) -> Result<Option<EditRecord>, String> {
    let path = record_file(dir, project_id, project);
    if !path.exists() {
        return Ok(None);
    }
    let text = fs::read_to_string(&path)
        .map_err(|e| format!("cannot read {}: {}", path.display(), e))?;
    let mut rec: EditRecord = serde_json::from_str(&text)
        .map_err(|e| format!("bad json in {}: {}", path.display(), e))?;
    normalize(&mut rec);
    Ok(Some(rec))
}

/// Visible status for one record, including the run guard and sync-back text.
pub fn record_json(rec: &EditRecord) -> Value {
    let run_allowed = !(rec.state == STATE_CHECKED_OUT && rec.sync_required);
    let message = if rec.state == STATE_CHECKED_OUT {
        format!(
            "{} is checked out by {} on {} ({}). Sync back before run: sync to the home copy on {} ({}), or cancel the checkout.",
            if rec.project.is_empty() { "this project" } else { rec.project.as_str() },
            rec.holder,
            rec.checkout_pc,
            rec.checkout_path,
            rec.home_pc,
            rec.home_path
        )
    } else if rec.state == STATE_SYNCED {
        format!(
            "Local edits for {} were synced back to {} ({}) and verified.",
            if rec.project.is_empty() { "this project" } else { rec.project.as_str() },
            rec.home_pc,
            rec.home_path
        )
    } else if rec.state == STATE_CANCELLED {
        format!(
            "The local edit checkout for {} was cancelled; the home copy is unchanged.",
            if rec.project.is_empty() { "this project" } else { rec.project.as_str() }
        )
    } else {
        "No local edit checkout is active.".to_string()
    };
    json!({
        "schema": rec.schema,
        "project_id": rec.project_id,
        "project": rec.project,
        "home_pc": rec.home_pc,
        "home_path": rec.home_path,
        "checkout_pc": rec.checkout_pc,
        "checkout_path": rec.checkout_path,
        "holder": rec.holder,
        "state": rec.state,
        "sync_state": rec.sync_state,
        "sync_required": rec.sync_required,
        "sync_label": rec.sync_label,
        "sync_back_before_run": rec.sync_required,
        "run_allowed": run_allowed,
        "started_at": rec.started_at,
        "updated_at": rec.updated_at,
        "synced_at": rec.synced_at,
        "cancelled_at": rec.cancelled_at,
        "message": message,
    })
}

fn project_manifest(root: &Path) -> Result<Vec<TransferItem>, String> {
    if !root.exists() {
        return Err(format!("folder not found: {}", root.display()));
    }
    if !root.is_dir() {
        return Err(format!("not a folder: {}", root.display()));
    }
    let list = transfer_source::list_transfer_files(root)?;
    Ok(list
        .included
        .into_iter()
        .filter(|f| !is_control_path(&f.path))
        .collect())
}

fn describe_diff(base: &[TransferItem], current: &[TransferItem]) -> String {
    let base_map: BTreeMap<&str, &TransferItem> =
        base.iter().map(|f| (f.path.as_str(), f)).collect();
    let cur_map: BTreeMap<&str, &TransferItem> =
        current.iter().map(|f| (f.path.as_str(), f)).collect();
    let mut parts: Vec<String> = Vec::new();
    for (path, item) in &cur_map {
        match base_map.get(path) {
            None => parts.push(format!("added {}", path)),
            Some(b) if b.sha256 != item.sha256 || b.size != item.size => {
                parts.push(format!("changed {}", path))
            }
            _ => {}
        }
    }
    for path in base_map.keys() {
        if !cur_map.contains_key(path) {
            parts.push(format!("removed {}", path));
        }
    }
    parts.join(", ")
}

/// Explicit checkout for local edit on another PC. Refuses while another
/// checkout is active, while any writer holds the live copy, while the home
/// PC is offline, or when the checkout folder does not start from the same
/// safe project files as the home copy. Takes the home writer lock as `editor`
/// so a home writer cannot overlap the checkout.
#[allow(clippy::too_many_arguments)]
pub fn checkout_at(
    edit_dir: &Path,
    live_dir: &Path,
    live_record: &mut LiveCopyRecord,
    holder: &str,
    checkout_pc: &str,
    checkout_path: &str,
    now: u64,
    ttl_secs: u64,
    home_online: bool,
) -> Result<EditRecord, String> {
    let project = project_label(live_record);
    let holder = holder.trim();
    let checkout_pc = checkout_pc.trim();
    let checkout_path = checkout_path.trim();
    if holder.is_empty() {
        return Err("local edit checkout needs a holder name (--holder)".to_string());
    }
    if checkout_pc.is_empty() || checkout_path.is_empty() {
        return Err(format!(
            "Local edit checkout of {} needs the checkout PC and folder.",
            project
        ));
    }
    if live_record.home_pc.trim().is_empty() || live_record.home_path.trim().is_empty() {
        return Err(format!(
            "No home copy is recorded for {}. Set a home PC and path before a local edit checkout.",
            project
        ));
    }
    if live_copy::same_pc(checkout_pc, &live_record.home_pc)
        && norm_path(checkout_path) == norm_path(&live_record.home_path)
    {
        return Err(format!(
            "Checkout of {} is refused: {} ({}) is the home copy itself. Use a separate local copy for local edit.",
            project, checkout_pc, checkout_path
        ));
    }
    if !Path::new(checkout_path).is_dir() {
        return Err(format!(
            "Checkout folder for {} not found or not a folder: {}",
            project, checkout_path
        ));
    }

    if let Some(existing) = load_at(edit_dir, &live_record.project_id, &live_record.project)? {
        if existing.state == STATE_CHECKED_OUT && existing.sync_required {
            return Err(format!(
                "{} is already checked out by {} on {} ({}); sync back is pending. Sync back before run or cancel that checkout before a new one.",
                project, existing.holder, existing.checkout_pc, existing.checkout_path
            ));
        }
    }

    if let Some(w) = live_copy::active_writer(live_record, now) {
        return Err(format!(
            "Checkout of {} is refused: the live copy is locked by {} ({}) until {}. Two writers never overlap: wait for the holder to release the lock, or open another copy read-only.",
            project,
            w.holder,
            if w.kind.is_empty() { "writer" } else { w.kind.as_str() },
            w.expires_at
        ));
    }

    let guard = crate::copy_guard::check_write(
        live_record,
        &live_record.home_pc,
        &live_record.home_path,
        holder,
        now,
        home_online,
    );
    if !guard.allowed {
        let mut msg = guard.message.clone();
        for o in &guard.options {
            msg.push_str(&format!(" Option: {}", o));
        }
        return Err(format!("Checkout of {} is refused: {}", project, msg));
    }

    let home_manifest = project_manifest(Path::new(&live_record.home_path))?;
    let checkout_manifest = project_manifest(Path::new(checkout_path))?;
    if home_manifest != checkout_manifest {
        let diff = describe_diff(&home_manifest, &checkout_manifest);
        return Err(format!(
            "Checkout folder for {} differs from the home copy ({}). Sync or copy the home copy first so both start from the same files: {}",
            project, checkout_path, diff
        ));
    }

    // Take the home writer lock so no home writer can overlap this checkout.
    let lock_pc = live_record.home_pc.clone();
    live_copy::acquire_lock_at(
        live_dir,
        live_record,
        holder,
        "editor",
        &lock_pc,
        now,
        ttl_secs,
    )?;

    let rec = EditRecord {
        schema: SCHEMA,
        project_id: live_record.project_id.clone(),
        project: live_record.project.clone(),
        home_pc: live_record.home_pc.clone(),
        home_path: live_record.home_path.clone(),
        checkout_pc: checkout_pc.to_string(),
        checkout_path: checkout_path.to_string(),
        holder: holder.to_string(),
        state: STATE_CHECKED_OUT.to_string(),
        sync_state: SYNC_PENDING.to_string(),
        sync_required: true,
        sync_label: SYNC_LABEL.to_string(),
        home_base: home_manifest,
        checkout_base: checkout_manifest,
        started_at: now,
        updated_at: now,
        synced_at: None,
        cancelled_at: None,
    };
    if let Err(e) = save_at(edit_dir, &rec) {
        let _ = live_copy::release_lock_at(live_dir, live_record, holder, now);
        return Err(e);
    }
    Ok(rec)
}

fn validate_sync_path(rel: &str) -> Result<(), String> {
    if rel.trim().is_empty() {
        return Err("sync refused: empty file path in checkout".to_string());
    }
    if is_control_path(rel) {
        return Err(format!(
            "sync refused: control path {} is never copied by local edit",
            rel
        ));
    }
    if let Some(reason) = transfer_source::excluded_reason(rel) {
        return Err(format!(
            "sync refused: protected path {} ({}) is never copied by local edit",
            rel, reason
        ));
    }
    if archive_transfer::safe_rel(rel).is_none() {
        return Err(format!("sync refused: unsafe file path {}", rel));
    }
    Ok(())
}

fn backup_home_file(
    home: &Path,
    rel: &str,
    backups: &mut BTreeMap<String, Option<Vec<u8>>>,
) -> Result<(), String> {
    if backups.contains_key(rel) {
        return Ok(());
    }
    let rel_path = archive_transfer::safe_rel(rel)
        .ok_or_else(|| format!("unsafe path in sync: {}", rel))?;
    let full = home.join(rel_path);
    let old = if full.exists() {
        Some(fs::read(&full).map_err(|e| format!("cannot read home file {}: {}", rel, e))?)
    } else {
        None
    };
    backups.insert(rel.to_string(), old);
    Ok(())
}

fn restore_home(home: &Path, backups: &BTreeMap<String, Option<Vec<u8>>>) {
    for (rel, old) in backups {
        let Some(rel_path) = archive_transfer::safe_rel(rel) else {
            continue;
        };
        let full = home.join(rel_path);
        match old {
            Some(bytes) => {
                if let Some(parent) = full.parent() {
                    let _ = fs::create_dir_all(parent);
                }
                let _ = fs::write(&full, bytes);
            }
            None => {
                let _ = fs::remove_file(&full);
            }
        }
    }
}

fn mirror_changes(
    home: &Path,
    checkout: &Path,
    base: &[TransferItem],
    current: &[TransferItem],
    backups: &mut BTreeMap<String, Option<Vec<u8>>>,
) -> Result<(usize, u64), String> {
    let base_map: BTreeMap<&str, &TransferItem> =
        base.iter().map(|f| (f.path.as_str(), f)).collect();
    let mut files_written = 0usize;
    let mut bytes_written = 0u64;
    for item in current {
        validate_sync_path(&item.path)?;
        let rel_path = archive_transfer::safe_rel(&item.path)
            .ok_or_else(|| format!("unsafe path in sync: {}", item.path))?;
        let src = checkout.join(&rel_path);
        let bytes = fs::read(&src)
            .map_err(|e| format!("checkout file {} cannot be read: {}", item.path, e))?;
        if bytes.len() as u64 != item.size
            || archive_transfer::sha256_hex(&bytes) != item.sha256
        {
            return Err(format!(
                "Checkout file {} changed while syncing; sync stopped before writing it.",
                item.path
            ));
        }
        let dst = home.join(&rel_path);
        let needs_write = match fs::read(&dst) {
            Ok(home_bytes) => home_bytes != bytes,
            Err(_) if !dst.exists() => true,
            Err(e) => return Err(format!("home file {} cannot be read: {}", item.path, e)),
        };
        if !needs_write {
            continue;
        }
        backup_home_file(home, &item.path, backups)?;
        if let Some(parent) = dst.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("cannot create folder for {}: {}", item.path, e))?;
        }
        fs::write(&dst, &bytes)
            .map_err(|e| format!("cannot write home file {}: {}", item.path, e))?;
        files_written += 1;
        bytes_written = bytes_written.saturating_add(item.size);
    }
    for rel in base_map.keys() {
        if current.iter().any(|f| f.path == *rel) {
            continue;
        }
        validate_sync_path(rel)?;
        let rel_path = archive_transfer::safe_rel(rel)
            .ok_or_else(|| format!("unsafe path in sync: {}", rel))?;
        let dst = home.join(&rel_path);
        if dst.exists() {
            backup_home_file(home, rel, backups)?;
            fs::remove_file(&dst)
                .map_err(|e| format!("cannot remove home file {}: {}", rel, e))?;
        }
    }
    Ok((files_written, bytes_written))
}

/// Guarded sync back from the checked-out copy to the home copy.
///
/// Refuses unless the same holder still holds the active checkout writer lock,
/// the home copy is unchanged since checkout, and every checkout file still
/// matches its recorded checksum. It writes only safe project files to home,
/// verifies the home copy matches the checkout, rolls home back on any write
/// or verification failure, then marks the live copy synced and releases the
/// lock. The sync state is saved as `synced` so run is allowed again.
pub fn sync_at(
    edit_dir: &Path,
    live_dir: &Path,
    live_record: &mut LiveCopyRecord,
    holder: &str,
    now: u64,
) -> Result<SyncOutcome, String> {
    let project = project_label(live_record);
    let holder = holder.trim();
    if holder.is_empty() {
        return Err("sync needs the checkout holder name (--holder)".to_string());
    }
    let mut rec = load_at(edit_dir, &live_record.project_id, &live_record.project)?
        .ok_or_else(|| {
            format!(
                "No local edit checkout for {}; check out first with `fbx local-edit {} checkout --holder <name> --checkout-pc <pc> --checkout-path <folder>`.",
                project, project
            )
        })?;
    if rec.state != STATE_CHECKED_OUT || !rec.sync_required {
        return Err(format!(
            "{} is not checked out (state: {}); nothing to sync back.",
            project, rec.state
        ));
    }
    if !rec.holder.eq_ignore_ascii_case(holder) {
        return Err(format!(
            "Checkout of {} is held by {} on {}; only {} can sync it back.",
            project, rec.holder, rec.checkout_pc, rec.holder
        ));
    }
    if !live_copy::same_pc(&live_record.home_pc, &rec.home_pc)
        || norm_path(&live_record.home_path) != norm_path(&rec.home_path)
    {
        return Err(format!(
            "Home copy for {} changed since checkout (now {} at {}); sync refused. Cancel this checkout or move the changes by hand.",
            project, live_record.home_pc, live_record.home_path
        ));
    }
    match live_copy::active_writer(live_record, now) {
        Some(w)
            if w.holder.eq_ignore_ascii_case(&rec.holder)
                && w.kind.eq_ignore_ascii_case("editor") => {}
        Some(w) => {
            return Err(format!(
                "Sync of {} is refused: the home copy is locked by {} ({}), not by checkout holder {} ({}, editor).",
                project,
                w.holder,
                if w.kind.is_empty() { "writer" } else { w.kind.as_str() },
                rec.holder,
                rec.checkout_pc
            ))
        }
        None => {
            return Err(format!(
                "Sync of {} is refused: the checkout writer lock for {} is no longer active (expired or released). Check out again or cancel the stale checkout.",
                project, rec.holder
            ))
        }
    }

    let home_path = PathBuf::from(&rec.home_path);
    let checkout_path = PathBuf::from(&rec.checkout_path);
    let home_current = project_manifest(&home_path)?;
    let checkout_current = project_manifest(&checkout_path)?;

    let home_diff = describe_diff(&rec.home_base, &home_current);
    if !home_diff.is_empty() {
        return Err(format!(
            "Home copy changed since checkout ({}); sync refused so home edits are not overwritten. Cancel this checkout or merge the changes by hand.",
            home_diff
        ));
    }

    let base_map: BTreeMap<&str, &TransferItem> = rec
        .checkout_base
        .iter()
        .map(|f| (f.path.as_str(), f))
        .collect();
    let cur_map: BTreeMap<&str, &TransferItem> = checkout_current
        .iter()
        .map(|f| (f.path.as_str(), f))
        .collect();
    let added = cur_map
        .keys()
        .filter(|p| !base_map.contains_key(*p))
        .count();
    let changed = cur_map
        .iter()
        .filter(|(p, item)| {
            base_map
                .get(*p)
                .map(|b| b.sha256 != item.sha256 || b.size != item.size)
                .unwrap_or(false)
        })
        .count();
    let deleted = base_map
        .keys()
        .filter(|p| !cur_map.contains_key(*p))
        .count();

    let mut backups: BTreeMap<String, Option<Vec<u8>>> = BTreeMap::new();
    let (files_written, bytes_written) = match mirror_changes(
        &home_path,
        &checkout_path,
        &rec.checkout_base,
        &checkout_current,
        &mut backups,
    ) {
        Ok(v) => v,
        Err(e) => {
            restore_home(&home_path, &backups);
            return Err(format!("Guarded sync failed; home copy restored. {}", e));
        }
    };

    let home_after = match project_manifest(&home_path) {
        Ok(m) => m,
        Err(e) => {
            restore_home(&home_path, &backups);
            return Err(format!(
                "Guarded sync verification failed; home copy restored. {}",
                e
            ));
        }
    };
    if home_after != checkout_current {
        let diff = describe_diff(&checkout_current, &home_after);
        restore_home(&home_path, &backups);
        return Err(format!(
            "Guarded sync verification failed: home copy does not match checkout ({}); home copy restored.",
            diff
        ));
    }

    // Release the writer lock and mark the live copy synced, then save the
    // visible synced state. Any config save failure puts home back as it was.
    if let Err(e) = live_copy::mark_synced_at(live_dir, live_record, now, now) {
        restore_home(&home_path, &backups);
        return Err(format!("Guarded sync could not update the live copy record; home copy restored. {}", e));
    }
    let lock_released = match live_copy::release_lock_at(live_dir, live_record, holder, now) {
        Ok(v) => v,
        Err(e) => {
            restore_home(&home_path, &backups);
            return Err(format!("Guarded sync could not release the writer lock; home copy restored. {}", e));
        }
    };

    rec.state = STATE_SYNCED.to_string();
    rec.sync_state = "synced".to_string();
    rec.sync_required = false;
    rec.sync_label = "Synced".to_string();
    rec.synced_at = Some(now);
    rec.updated_at = now;
    rec.home_base = home_after;
    rec.checkout_base = checkout_current;
    if let Err(e) = save_at(edit_dir, &rec) {
        return Err(format!(
            "Home copy synced and verified, but the local edit record could not be saved: {}",
            e
        ));
    }

    let message = if files_written == 0 && added == 0 && changed == 0 && deleted == 0 {
        format!(
            "No file changes to sync back for {}. Home copy on {} ({}) still verified; checkout released and run is allowed.",
            project, rec.home_pc, rec.home_path
        )
    } else {
        format!(
            "Synced {} change(s) back to {} ({}): {} changed, {} added, {} deleted; verification passed and checkout released. Run is allowed.",
            files_written, rec.home_pc, rec.home_path, changed, added, deleted
        )
    };
    Ok(SyncOutcome {
        ok: true,
        project,
        home_pc: rec.home_pc.clone(),
        home_path: rec.home_path.clone(),
        checkout_pc: rec.checkout_pc.clone(),
        checkout_path: rec.checkout_path.clone(),
        changed,
        added,
        deleted,
        files_written,
        bytes_written,
        verified: true,
        lock_released,
        message,
        record: rec,
    })
}

/// Cancel an active checkout without touching the home copy. Only the holder
/// can cancel; the writer lock is released and the record shows `cancelled`.
pub fn cancel_at(
    edit_dir: &Path,
    live_dir: &Path,
    live_record: &mut LiveCopyRecord,
    holder: &str,
    now: u64,
) -> Result<EditRecord, String> {
    let project = project_label(live_record);
    let holder = holder.trim();
    if holder.is_empty() {
        return Err("cancel needs the checkout holder name (--holder)".to_string());
    }
    let mut rec = load_at(edit_dir, &live_record.project_id, &live_record.project)?
        .ok_or_else(|| format!("No local edit checkout for {}.", project))?;
    if rec.state != STATE_CHECKED_OUT || !rec.sync_required {
        return Err(format!(
            "{} is not checked out (state: {}); nothing to cancel.",
            project, rec.state
        ));
    }
    if !rec.holder.eq_ignore_ascii_case(holder) {
        return Err(format!(
            "Checkout of {} is held by {} on {}; only {} can cancel it.",
            project, rec.holder, rec.checkout_pc, rec.holder
        ));
    }
    live_copy::release_lock_at(live_dir, live_record, holder, now)?;
    rec.state = STATE_CANCELLED.to_string();
    rec.sync_state = "cancelled".to_string();
    rec.sync_required = false;
    rec.sync_label = "Cancelled".to_string();
    rec.cancelled_at = Some(now);
    rec.updated_at = now;
    save_at(edit_dir, &rec)?;
    Ok(rec)
}

/// Guard for build and run: refused while local edit checkout has not synced
/// back. Synced, cancelled and absent records allow the run.
pub fn check_run_at(
    edit_dir: &Path,
    project_id: &str,
    project: &str,
) -> Result<(), String> {
    if let Some(rec) = load_at(edit_dir, project_id, project)? {
        if rec.state == STATE_CHECKED_OUT && rec.sync_required {
            let label = if rec.project.trim().is_empty() {
                "this project"
            } else {
                rec.project.as_str()
            };
            return Err(format!(
                "Sync back before run: {} is checked out by {} on {} ({}). Local edits must sync back to the home copy on {} ({}) first: `fbx local-edit {} sync --holder {}`. Build and run stay refused until then.",
                label,
                rec.holder,
                rec.checkout_pc,
                rec.checkout_path,
                rec.home_pc,
                rec.home_path,
                label,
                rec.holder
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::live_copy::{
        self, acquire_lock_at, create_or_load_at, lock_file_path, new_record, save_record_at,
    };
    use std::path::{Path, PathBuf};

    struct TestDir {
        path: PathBuf,
    }

    impl TestDir {
        fn new(tag: &str) -> Self {
            let path = std::env::temp_dir().join(format!(
                "fbx-local-edit-{}-{}-{}",
                tag,
                std::process::id(),
                store::now()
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

    fn setup(tag: &str) -> (TestDir, PathBuf, PathBuf, PathBuf, PathBuf, LiveCopyRecord) {
        let dir = TestDir::new(tag);
        let edit_dir = dir.path.join("edits");
        let live_dir = dir.path.join("live");
        let home = dir.path.join("home");
        let checkout = dir.path.join("checkout");
        fs::create_dir_all(&home).unwrap();
        fs::create_dir_all(&checkout).unwrap();
        write(&home, "a.txt", b"alpha");
        write(&home, "sub/b.txt", b"beta");
        write(&checkout, "a.txt", b"alpha");
        write(&checkout, "sub/b.txt", b"beta");
        let mut live = new_record("p1", "demo", "homepc", &home.to_string_lossy(), 10);
        save_record_at(&live_dir, &live).unwrap();
        // keep live mutable used by caller
        live.updated_at = 10;
        (dir, edit_dir, live_dir, home, checkout, live)
    }

    #[test]
    fn checkout_blocks_overlapping_writers_and_shows_pending_sync() {
        let (_dir, edit_dir, live_dir, home, checkout, mut live) =
            setup("checkout-overlap");
        let rec = checkout_at(
            &edit_dir,
            &live_dir,
            &mut live,
            "alice",
            "laptop",
            &checkout.to_string_lossy(),
            100,
            3600,
            true,
        )
        .unwrap();
        assert_eq!(rec.state, STATE_CHECKED_OUT);
        assert_eq!(rec.sync_state, SYNC_PENDING);
        assert!(rec.sync_required);
        assert_eq!(rec.sync_label, SYNC_LABEL);
        assert!(rec.sync_label.to_lowercase().contains("sync back before run"));
        assert_eq!(live_copy::active_writer(&live, 101).unwrap().holder, "alice");
        assert_eq!(live_copy::active_writer(&live, 101).unwrap().kind, "editor");
        assert!(lock_file_path(&home.to_string_lossy()).exists());

        // Second checkout is refused and names the holder.
        let other = std::env::temp_dir().join(format!(
            "fbx-local-edit-other-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&other);
        fs::create_dir_all(&other).unwrap();
        write(&other, "a.txt", b"alpha");
        write(&other, "sub/b.txt", b"beta");
        let err = checkout_at(
            &edit_dir,
            &live_dir,
            &mut live,
            "bob",
            "tablet",
            &other.to_string_lossy(),
            102,
            3600,
            true,
        )
        .unwrap_err();
        assert!(err.contains("already checked out"), "{}", err);
        assert!(err.contains("alice"), "{}", err);
        assert!(err.contains("sync back"), "{}", err);

        // A home writer is refused while the checkout holds the copy.
        let home_path = home.to_string_lossy().to_string();
        let guard = crate::copy_guard::check_write(&live, "homepc", &home_path, "bob", 103, true);
        assert!(!guard.allowed);
        assert!(guard.message.contains("alice"), "{}", guard.message);

        let run = check_run_at(&edit_dir, "p1", "demo").unwrap_err();
        assert!(run.contains("Sync back before run"), "{}", run);
        assert!(run.contains("alice"), "{}", run);
        let j = record_json(&rec);
        assert_eq!(j["sync_required"], true);
        assert_eq!(j["run_allowed"], false);
        let _ = fs::remove_dir_all(&other);
    }

    #[test]
    fn guarded_sync_verifies_changes_and_releases_lock() {
        let (_dir, edit_dir, live_dir, home, checkout, mut live) =
            setup("sync-ok");
        checkout_at(
            &edit_dir,
            &live_dir,
            &mut live,
            "alice",
            "laptop",
            &checkout.to_string_lossy(),
            100,
            3600,
            true,
        )
        .unwrap();
        // Local edit changes: modify, add, delete; excluded files stay local.
        write(&checkout, "a.txt", b"alpha2");
        write(&checkout, "new.txt", b"new file");
        fs::remove_file(checkout.join("sub/b.txt")).unwrap();
        write(&checkout, "profiles/acct1/state.json", b"not copied");
        write(&checkout, ".env", b"TOKEN=secret");
        let out = sync_at(&edit_dir, &live_dir, &mut live, "alice", 200).unwrap();
        assert!(out.ok);
        assert!(out.verified);
        assert_eq!(out.changed, 1);
        assert_eq!(out.added, 1);
        assert_eq!(out.deleted, 1);
        assert!(out.lock_released);
        assert_eq!(fs::read(home.join("a.txt")).unwrap(), b"alpha2");
        assert_eq!(fs::read(home.join("new.txt")).unwrap(), b"new file");
        assert!(!home.join("sub/b.txt").exists());
        assert!(!home.join("profiles").exists());
        assert!(!home.join(".env").exists());
        assert!(live_copy::active_writer(&live, 201).is_none());
        assert!(!lock_file_path(&home.to_string_lossy()).exists());
        let rec = load_at(&edit_dir, "p1", "demo").unwrap().unwrap();
        assert_eq!(rec.state, STATE_SYNCED);
        assert_eq!(rec.sync_state, "synced");
        assert!(!rec.sync_required);
        assert_eq!(rec.sync_label, "Synced");
        assert!(rec.synced_at.is_some());
        check_run_at(&edit_dir, "p1", "demo").unwrap();
        let j = record_json(&rec);
        assert_eq!(j["run_allowed"], true);
        assert_eq!(j["sync_required"], false);
    }

    #[test]
    fn sync_refuses_home_change_and_wrong_holder_then_cancel_releases() {
        let (_dir, edit_dir, live_dir, home, checkout, mut live) =
            setup("sync-refuse");
        checkout_at(
            &edit_dir,
            &live_dir,
            &mut live,
            "alice",
            "laptop",
            &checkout.to_string_lossy(),
            100,
            3600,
            true,
        )
        .unwrap();
        // Wrong holder cannot sync or cancel.
        let wrong = sync_at(&edit_dir, &live_dir, &mut live, "bob", 110).unwrap_err();
        assert!(wrong.contains("held by alice"), "{}", wrong);
        let wrong_cancel = cancel_at(&edit_dir, &live_dir, &mut live, "bob", 111).unwrap_err();
        assert!(wrong_cancel.contains("alice"), "{}", wrong_cancel);

        // A home edit blocks sync and is never overwritten.
        write(&home, "a.txt", b"home-edit");
        let err = sync_at(&edit_dir, &live_dir, &mut live, "alice", 120).unwrap_err();
        assert!(err.contains("Home copy changed"), "{}", err);
        assert!(err.contains("a.txt"), "{}", err);
        assert_eq!(fs::read(home.join("a.txt")).unwrap(), b"home-edit");
        assert_eq!(live_copy::active_writer(&live, 121).unwrap().holder, "alice");
        assert!(check_run_at(&edit_dir, "p1", "demo").is_err());

        // Cancel releases the lock and keeps home unchanged.
        let rec = cancel_at(&edit_dir, &live_dir, &mut live, "alice", 130).unwrap();
        assert_eq!(rec.state, STATE_CANCELLED);
        assert!(!rec.sync_required);
        assert_eq!(rec.sync_label, "Cancelled");
        assert!(live_copy::active_writer(&live, 131).is_none());
        assert!(!lock_file_path(&home.to_string_lossy()).exists());
        assert_eq!(fs::read(home.join("a.txt")).unwrap(), b"home-edit");
        check_run_at(&edit_dir, "p1", "demo").unwrap();
    }

    #[test]
    fn checkout_refuses_offline_home_writer_lock_missing_or_different_base() {
        let (_dir, edit_dir, live_dir, home, checkout, mut live) =
            setup("checkout-refuse");

        // Offline home PC.
        let err = checkout_at(
            &edit_dir,
            &live_dir,
            &mut live,
            "alice",
            "laptop",
            &checkout.to_string_lossy(),
            100,
            3600,
            false,
        )
        .unwrap_err();
        assert!(err.to_lowercase().contains("offline"), "{}", err);
        assert!(live_copy::active_writer(&live, 101).is_none());

        // A checkout folder with different files is refused.
        write(&checkout, "a.txt", b"different");
        let err = checkout_at(
            &edit_dir,
            &live_dir,
            &mut live,
            "alice",
            "laptop",
            &checkout.to_string_lossy(),
            102,
            3600,
            true,
        )
        .unwrap_err();
        assert!(err.contains("differs from the home copy"), "{}", err);
        assert!(err.contains("a.txt"), "{}", err);
        assert!(live_copy::active_writer(&live, 103).is_none());
        write(&checkout, "a.txt", b"alpha");

        // Missing checkout folder.
        let err = checkout_at(
            &edit_dir,
            &live_dir,
            &mut live,
            "alice",
            "laptop",
            "Z:/no/such/folder/fbx-local-edit",
            104,
            3600,
            true,
        )
        .unwrap_err();
        assert!(err.contains("not found"), "{}", err);

        // Existing live writer lock blocks checkout and names the writer.
        acquire_lock_at(&live_dir, &mut live, "session-1", "session", "homepc", 105, 3600)
            .unwrap();
        let err = checkout_at(
            &edit_dir,
            &live_dir,
            &mut live,
            "alice",
            "laptop",
            &checkout.to_string_lossy(),
            106,
            3600,
            true,
        )
        .unwrap_err();
        assert!(err.contains("session-1"), "{}", err);
        assert!(err.contains("locked by"), "{}", err);
        let _ = home;
    }

    #[test]
    fn sync_without_changes_releases_checkout_and_run_allowed() {
        let (_dir, edit_dir, live_dir, home, checkout, mut live) =
            setup("sync-empty");
        checkout_at(
            &edit_dir,
            &live_dir,
            &mut live,
            "alice",
            "laptop",
            &checkout.to_string_lossy(),
            100,
            3600,
            true,
        )
        .unwrap();
        let out = sync_at(&edit_dir, &live_dir, &mut live, "alice", 200).unwrap();
        assert!(out.ok);
        assert!(out.verified);
        assert_eq!(out.files_written, 0);
        assert_eq!(out.changed, 0);
        assert_eq!(out.added, 0);
        assert_eq!(out.deleted, 0);
        assert!(out.lock_released);
        assert!(out.message.contains("No file changes"), "{}", out.message);
        assert!(live_copy::active_writer(&live, 201).is_none());
        assert!(!lock_file_path(&home.to_string_lossy()).exists());
        check_run_at(&edit_dir, "p1", "demo").unwrap();
    }

    #[test]
    fn expired_lock_or_new_checkout_after_sync_behaves() {
        let (_dir, edit_dir, live_dir, _home, checkout, mut live) =
            setup("expired-lock");
        checkout_at(
            &edit_dir,
            &live_dir,
            &mut live,
            "alice",
            "laptop",
            &checkout.to_string_lossy(),
            100,
            3600,
            true,
        )
        .unwrap();
        let err = sync_at(&edit_dir, &live_dir, &mut live, "alice", 100 + 3601)
            .unwrap_err();
        assert!(err.contains("no longer active"), "{}", err);
        assert_eq!(load_at(&edit_dir, "p1", "demo").unwrap().unwrap().state, STATE_CHECKED_OUT);
        let _ = create_or_load_at;
    }
}
