//! Live copy guard: stop transfers, moves and second writers while a session
//! or editor holds the copy, and stop writes when the home PC is offline.
//!
//! The guard builds on the live copy record and writer lock (`live_copy.rs`).
//! Every refusal names the holder or the offline home PC and gives the same
//! three plain options: wait, move the live copy, or open another copy
//! read-only. A read-only open never writes and never makes a silent fork.

use crate::jobs::CoordState;
use crate::live_copy::{self, LiveCopyRecord, WriterLock};
use serde::{Deserialize, Serialize};

/// Short code for the guard result: `ok`, `locked`, `home_offline`,
/// `not_home`, `no_home` or `read_only`.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct GuardCheck {
    pub allowed: bool,
    /// True when the copy may be opened for reading but writes are refused.
    pub read_only: bool,
    pub code: String,
    #[serde(default)]
    pub holder: Option<String>,
    #[serde(default)]
    pub holder_kind: String,
    #[serde(default)]
    pub holder_pc: String,
    #[serde(default)]
    pub holder_until: u64,
    #[serde(default)]
    pub home_pc: String,
    pub message: String,
    #[serde(default)]
    pub options: Vec<String>,
}

impl GuardCheck {
    fn ok(rec: &LiveCopyRecord) -> Self {
        Self {
            allowed: true,
            read_only: false,
            code: "ok".into(),
            holder: None,
            holder_kind: String::new(),
            holder_pc: String::new(),
            holder_until: 0,
            home_pc: rec.home_pc.clone(),
            message: format!("{} is writable on its home copy.", label(rec)),
            options: Vec::new(),
        }
    }
}

fn label(rec: &LiveCopyRecord) -> String {
    if !rec.project.trim().is_empty() {
        rec.project.clone()
    } else if !rec.project_id.trim().is_empty() {
        rec.project_id.clone()
    } else {
        "this project".to_string()
    }
}

fn kind_text(w: &WriterLock) -> &str {
    if w.kind.trim().is_empty() {
        "writer"
    } else {
        w.kind.as_str()
    }
}

/// The three clear options when a writer lock blocks a second writer, move or
/// transfer. Each option is one plain sentence.
pub fn options_locked(rec: &LiveCopyRecord, w: &WriterLock, now: u64) -> Vec<String> {
    let name = label(rec);
    let until = if w.expires_at > now {
        format!(" (lock expires at {})", w.expires_at)
    } else {
        String::new()
    };
    vec![
        format!(
            "Wait for {} ({}) to release the lock{}; do not edit or transfer until then.",
            w.holder,
            kind_text(w),
            until
        ),
        format!(
            "Move the live copy after the lock is released: fbx live-copy {} home <PC> --path <folder>.",
            name
        ),
        "Open another copy read-only; writes and transfers stay refused until the lock is released."
            .to_string(),
    ]
}

/// The three clear options when the home PC is offline.
pub fn options_home_offline(rec: &LiveCopyRecord) -> Vec<String> {
    let name = label(rec);
    let home = if rec.home_pc.trim().is_empty() {
        "the home PC".to_string()
    } else {
        format!("home PC {}", rec.home_pc)
    };
    vec![
        format!("Wait for {} to come online, then edit the home copy.", home),
        format!(
            "Move the live copy to another PC: fbx live-copy {} home <PC> --path <folder>.",
            name
        ),
        "Open another copy read-only; this copy stays read-only and no fork is created."
            .to_string(),
    ]
}

/// True when `pc` is this PC or a paired PC whose agent heartbeat is fresh.
pub fn pc_is_online(
    pc: &str,
    state: &CoordState,
    local_name: &str,
    local_pc_id: &str,
    now: u64,
) -> bool {
    let name = pc.trim();
    if name.is_empty() {
        return false;
    }
    if live_copy::same_pc(name, local_name) || live_copy::same_pc(name, local_pc_id) {
        return true;
    }
    for p in &state.pcs {
        if live_copy::same_pc(&p.id, name) || live_copy::same_pc(&p.name, name) {
            if !p.remote || p.online(now) {
                return true;
            }
        }
    }
    false
}

fn locked_check(
    rec: &LiveCopyRecord,
    w: &WriterLock,
    now: u64,
    read_only: bool,
    message: String,
) -> GuardCheck {
    GuardCheck {
        allowed: false,
        read_only,
        code: "locked".into(),
        holder: Some(w.holder.clone()),
        holder_kind: kind_text(w).to_string(),
        holder_pc: w.pc.clone(),
        holder_until: w.expires_at,
        home_pc: rec.home_pc.clone(),
        message,
        options: options_locked(rec, w, now),
    }
}

fn offline_check(rec: &LiveCopyRecord, read_only: bool, message: String) -> GuardCheck {
    GuardCheck {
        allowed: false,
        read_only,
        code: "home_offline".into(),
        holder: None,
        holder_kind: String::new(),
        holder_pc: String::new(),
        holder_until: 0,
        home_pc: rec.home_pc.clone(),
        message,
        options: options_home_offline(rec),
    }
}

/// Check whether `actor` may write the copy at `pc`/`path`.
///
/// Refuses when the home PC is offline, when the copy is not the home copy,
/// or when another holder has an active writer lock. The refusal names the
/// holder or home PC and carries the three options.
pub fn check_write(
    rec: &LiveCopyRecord,
    pc: &str,
    path: &str,
    actor: &str,
    now: u64,
    home_online: bool,
) -> GuardCheck {
    if rec.home_pc.trim().is_empty() {
        return GuardCheck {
            allowed: false,
            read_only: true,
            code: "no_home".into(),
            holder: None,
            holder_kind: String::new(),
            holder_pc: String::new(),
            holder_until: 0,
            home_pc: String::new(),
            message: format!(
                "No home copy is recorded for {}. Set a home PC before editing; this copy is read-only.",
                label(rec)
            ),
            options: vec![
                format!(
                    "Set the home copy: fbx live-copy {} home <PC> --path <folder>.",
                    label(rec)
                ),
                "Open another copy read-only; no fork is created.".to_string(),
            ],
        };
    }
    if !home_online {
        let msg = format!(
            "Home PC {} for {} is offline. No silent fork is allowed: this copy is read-only. Wait for it to come online, move the live copy, or open another copy read-only.",
            rec.home_pc,
            label(rec)
        );
        return offline_check(rec, true, msg);
    }
    if !live_copy::is_home_copy(rec, pc, path) {
        let home_path = if rec.home_path.trim().is_empty() {
            String::new()
        } else {
            format!(" at {}", rec.home_path)
        };
        let shown_pc = if pc.trim().is_empty() { "unknown PC" } else { pc };
        return GuardCheck {
            allowed: false,
            read_only: true,
            code: "not_home".into(),
            holder: None,
            holder_kind: String::new(),
            holder_pc: String::new(),
            holder_until: 0,
            home_pc: rec.home_pc.clone(),
            message: format!(
                "Only the home copy is writable: {} home is on {}{}, not {} ({}). This copy opens read-only; no fork is created.",
                label(rec),
                rec.home_pc,
                home_path,
                shown_pc,
                path
            ),
            options: vec![
                format!(
                    "Move the live copy here after the old home is free: fbx live-copy {} home {} --path {}.",
                    label(rec),
                    shown_pc,
                    path
                ),
                "Open this copy read-only; edits and sync remain off.".to_string(),
            ],
        };
    }
    if let Some(w) = live_copy::active_writer(rec, now) {
        let who = actor.trim();
        if who.is_empty() || !w.holder.eq_ignore_ascii_case(who) {
            let msg = format!(
                "Live copy of {} is locked by {} ({} on {}), so a second writer or move is refused. Wait for the holder, move the live copy later, or open another copy read-only.",
                label(rec),
                w.holder,
                kind_text(w),
                if w.pc.is_empty() { "this PC" } else { w.pc.as_str() }
            );
            return locked_check(rec, w, now, false, msg);
        }
    }
    GuardCheck::ok(rec)
}

/// Check whether a transfer may start or serve bytes for this project.
///
/// A session, editor or other writer holding the copy blocks every transfer
/// except a transfer by the same holder. An offline home PC blocks the
/// transfer with the wait, move and read-only options.
pub fn check_transfer(
    rec: Option<&LiveCopyRecord>,
    actor: &str,
    now: u64,
    home_online: bool,
) -> GuardCheck {
    let Some(rec) = rec else {
        return GuardCheck {
            allowed: true,
            read_only: false,
            code: "ok".into(),
            holder: None,
            holder_kind: String::new(),
            holder_pc: String::new(),
            holder_until: 0,
            home_pc: String::new(),
            message: "No live copy record is known for this project; no lock blocks the transfer."
                .into(),
            options: Vec::new(),
        };
    };
    if let Some(w) = live_copy::active_writer(rec, now) {
        let who = actor.trim();
        let same_transfer = !who.is_empty()
            && w.holder.eq_ignore_ascii_case(who)
            && w.kind.eq_ignore_ascii_case("transfer");
        if !same_transfer {
            let msg = format!(
                "Transfer of {} is refused: the live copy is held by {} ({} on {}) until {}. Wait for the holder, move the live copy after release, or open another copy read-only.",
                label(rec),
                w.holder,
                kind_text(w),
                if w.pc.is_empty() { "this PC" } else { w.pc.as_str() },
                w.expires_at
            );
            return locked_check(rec, w, now, false, msg);
        }
    }
    if !home_online {
        let msg = format!(
            "Transfer of {} is refused: home PC {} is offline. No silent fork is allowed. Wait for the home PC to come online, move the live copy, or open another copy read-only.",
            label(rec),
            rec.home_pc
        );
        return offline_check(rec, false, msg);
    }
    GuardCheck::ok(rec)
}

/// Result of trying to open a copy. Read-only opens always succeed; writes and
/// edits stay refused and no fork is made.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct OpenCheck {
    pub can_open: bool,
    pub writable: bool,
    pub read_only: bool,
    pub guard: GuardCheck,
}

/// Open a copy on `pc` at `path`. A home copy with no active lock opens
/// writable. A locked, non-home or offline-home copy opens read-only only;
/// it is never turned into a second editable copy.
pub fn check_open(
    rec: &LiveCopyRecord,
    pc: &str,
    path: &str,
    actor: &str,
    now: u64,
    home_online: bool,
) -> OpenCheck {
    let write = check_write(rec, pc, path, actor, now, home_online);
    if write.allowed {
        return OpenCheck {
            can_open: true,
            writable: true,
            read_only: false,
            guard: write,
        };
    }
    if write.code == "no_home" {
        return OpenCheck {
            can_open: true,
            writable: false,
            read_only: true,
            guard: write,
        };
    }
    // A locked home copy can still be opened read-only with a clear warning.
    let mut guard = write;
    guard.read_only = true;
    guard.message = format!(
        "{} Open read-only; writes stay refused and no fork is created.",
        guard.message
    );
    OpenCheck {
        can_open: true,
        writable: false,
        read_only: true,
        guard,
    }
}

/// Refuse writes for a read-only open with the guard's message.
pub fn require_writable(check: &OpenCheck, action: &str) -> Result<(), String> {
    if check.writable {
        Ok(())
    } else {
        Err(format!(
            "{} is read-only; {} refused. {}",
            if action.trim().is_empty() { "this copy" } else { action.trim() },
            action.trim(),
            check.guard.message
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::live_copy::{
        acquire_lock_at, add_copy_at, create_or_load_at, release_lock_at, save_record_at,
    };
    use std::fs;
    use std::path::{Path, PathBuf};

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "fbx-copy-guard-{}-{}-{}",
            tag,
            std::process::id(),
            live_copy::DEFAULT_TTL_SECS
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn seed(dir: &Path, project_path: &str) -> LiveCopyRecord {
        create_or_load_at(dir, "p1", "demo", "homepc", project_path, 100).unwrap()
    }

    #[test]
    fn held_lock_refuses_second_writer_with_holder_and_options() {
        let dir = temp_dir("held");
        let project = dir.join("demo");
        fs::create_dir_all(&project).unwrap();
        let path = project.to_string_lossy().to_string();
        let mut rec = seed(&dir, &path);
        acquire_lock_at(&dir, &mut rec, "editor-alice", "editor", "homepc", 1000, 600).unwrap();

        let check = check_write(&rec, "homepc", &path, "bob", 1100, true);
        assert!(!check.allowed);
        assert_eq!(check.code, "locked");
        assert_eq!(check.holder.as_deref(), Some("editor-alice"));
        assert_eq!(check.holder_kind, "editor");
        assert_eq!(check.holder_until, 1600);
        assert!(check.message.contains("editor-alice"), "{}", check.message);
        assert!(check.message.contains("second writer"), "{}", check.message);
        assert_eq!(check.options.len(), 3);
        assert!(check.options[0].contains("Wait for editor-alice"), "{:?}", check.options);
        assert!(check.options[1].contains("Move the live copy"), "{:?}", check.options);
        assert!(check.options[1].contains("fbx live-copy demo home"), "{:?}", check.options);
        assert!(check.options[2].contains("read-only"), "{:?}", check.options);
        assert!(check.options.iter().any(|o| o.contains("fbx live-copy demo home")), "{:?}", check.options);

        // The holder can keep writing.
        let own = check_write(&rec, "homepc", &path, "editor-alice", 1100, true);
        assert!(own.allowed, "{}", own.message);
        // After release the copy is writable again.
        release_lock_at(&dir, &mut rec, "editor-alice", 1200).unwrap();
        let free = check_write(&rec, "homepc", &path, "bob", 1300, true);
        assert!(free.allowed, "{}", free.message);
        assert!(free.options.is_empty());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn held_lock_refuses_transfer_and_move_but_not_own_transfer() {
        let dir = temp_dir("transfer");
        let project = dir.join("demo");
        fs::create_dir_all(&project).unwrap();
        let path = project.to_string_lossy().to_string();
        let mut rec = seed(&dir, &path);
        acquire_lock_at(&dir, &mut rec, "work-profile", "session", "homepc", 1000, 600).unwrap();

        let blocked = check_transfer(Some(&rec), "transfer", 1100, true);
        assert!(!blocked.allowed);
        assert_eq!(blocked.code, "locked");
        assert_eq!(blocked.holder.as_deref(), Some("work-profile"));
        assert!(blocked.message.contains("Transfer of demo is refused"));
        assert!(blocked.message.contains("work-profile"), "{}", blocked.message);
        assert_eq!(blocked.options.len(), 3);
        assert!(blocked.options.iter().any(|o| o.contains("read-only")));

        // A session move is refused by the existing live_copy rule too.
        let move_err = live_copy::set_home_at(&dir, &mut rec, "laptop", "C:/work/demo", 1100)
            .unwrap_err();
        assert!(move_err.contains("work-profile"), "{}", move_err);

        // A transfer holder with the same name may move bytes for its own transfer.
        release_lock_at(&dir, &mut rec, "work-profile", 1200).unwrap();
        acquire_lock_at(&dir, &mut rec, "bytes-1", "transfer", "homepc", 1300, 600).unwrap();
        let own = check_transfer(Some(&rec), "bytes-1", 1400, true);
        assert!(own.allowed, "{}", own.message);
        // Another actor is still refused.
        let other = check_transfer(Some(&rec), "transfer", 1400, true);
        assert!(!other.allowed);
        assert_eq!(other.holder.as_deref(), Some("bytes-1"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn offline_home_refuses_write_and_transfer_with_three_options() {
        let dir = temp_dir("offline");
        let project = dir.join("demo");
        fs::create_dir_all(&project).unwrap();
        let path = project.to_string_lossy().to_string();
        let rec = seed(&dir, &path);

        let check = check_write(&rec, "homepc", &path, "alice", 1000, false);
        assert!(!check.allowed);
        assert_eq!(check.code, "home_offline");
        assert!(check.read_only);
        assert!(check.message.contains("homepc"), "{}", check.message);
        assert!(check.message.contains("No silent fork"), "{}", check.message);
        assert_eq!(check.options.len(), 3);
        assert!(check.options[0].contains("Wait for home PC homepc"), "{:?}", check.options);
        assert!(check.options[1].contains("Move the live copy"), "{:?}", check.options);
        assert!(check.options[2].contains("read-only"), "{:?}", check.options);

        let transfer = check_transfer(Some(&rec), "transfer", 1000, false);
        assert!(!transfer.allowed);
        assert_eq!(transfer.code, "home_offline");
        assert!(transfer.message.contains("home PC homepc is offline"), "{}", transfer.message);
        assert!(transfer.message.contains("No silent fork"), "{}", transfer.message);
        assert_eq!(transfer.options.len(), 3);

        // No record means no lock blocks an old flow.
        let open = check_transfer(None, "transfer", 1000, false);
        assert!(open.allowed);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn read_only_open_refuses_writes_and_never_forks() {
        let dir = temp_dir("open");
        let project = dir.join("demo");
        fs::create_dir_all(&project).unwrap();
        let path = project.to_string_lossy().to_string();
        let mut rec = seed(&dir, &path);
        add_copy_at(&dir, &mut rec, "laptop", "C:/work/demo", 110).unwrap();

        // Free home copy opens writable.
        let home = check_open(&rec, "homepc", &path, "alice", 200, true);
        assert!(home.can_open && home.writable && !home.read_only);
        assert!(require_writable(&home, "edit").is_ok());

        // Archived copy opens read-only; the write check refuses it.
        let archived = check_open(&rec, "laptop", "C:/work/demo", "bob", 200, true);
        assert!(archived.can_open && !archived.writable && archived.read_only);
        assert_eq!(archived.guard.code, "not_home");
        assert!(archived.guard.message.contains("Only the home copy is writable"));
        assert!(archived.guard.options.iter().any(|o| o.contains("read-only")));
        let err = require_writable(&archived, "edit").unwrap_err();
        assert!(err.contains("read-only") && err.contains("refused"), "{}", err);
        assert!(!rec.copies.iter().any(|c| c.role == "home" && c.pc == "laptop"));

        // Offline home opens read-only with the offline options.
        let offline = check_open(&rec, "homepc", &path, "alice", 200, false);
        assert!(offline.can_open && !offline.writable && offline.read_only);
        assert_eq!(offline.guard.code, "home_offline");
        assert!(require_writable(&offline, "edit").is_err());

        // Locked home copy opens read-only for another writer, writable for the holder.
        acquire_lock_at(&dir, &mut rec, "alice", "session", "homepc", 300, 600).unwrap();
        let locked = check_open(&rec, "homepc", &path, "bob", 400, true);
        assert!(locked.can_open && !locked.writable && locked.read_only);
        assert_eq!(locked.guard.holder.as_deref(), Some("alice"));
        assert!(locked.guard.message.contains("Open read-only"));
        let own = check_open(&rec, "homepc", &path, "alice", 400, true);
        assert!(own.writable && require_writable(&own, "edit").is_ok());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn pc_online_follows_local_name_and_fresh_heartbeat() {
        let mut st = CoordState {
            version: 1,
            local_pc: "legion".into(),
            next_job: 1,
            jobs: Vec::new(),
            pcs: Vec::new(),
            updated: 1000,
        };
        let local: crate::jobs::PcInfo = serde_json::from_value(serde_json::json!({
            "id": "legion",
            "name": "LEGIONPC",
            "remote": false,
            "last_seen": 10
        }))
        .unwrap();
        let remote: crate::jobs::PcInfo = serde_json::from_value(serde_json::json!({
            "id": "rig",
            "name": "Rig PC",
            "remote": true,
            "last_seen": 1000
        }))
        .unwrap();
        st.pcs.push(local);
        st.pcs.push(remote);
        assert!(pc_is_online("LEGIONPC", &st, "LEGIONPC", "legion", 1001));
        assert!(pc_is_online("rig", &st, "LEGIONPC", "legion", 1005));
        assert!(!pc_is_online("rig", &st, "LEGIONPC", "legion", 1021));
        assert!(!pc_is_online("unknown", &st, "LEGIONPC", "legion", 1001));
        assert!(!pc_is_online("", &st, "LEGIONPC", "legion", 1001));
    }

    #[test]
    fn saved_record_round_trips_and_checks_again() {
        let dir = temp_dir("saved");
        let project = dir.join("demo");
        fs::create_dir_all(&project).unwrap();
        let path = project.to_string_lossy().to_string();
        let mut rec = seed(&dir, &path);
        acquire_lock_at(&dir, &mut rec, "editor-1", "editor", "homepc", 500, 100).unwrap();
        save_record_at(&dir, &rec).unwrap();
        let loaded = live_copy::load_all_at(&dir);
        let one = loaded.first().unwrap();
        assert_eq!(check_write(one, "homepc", &path, "other", 550, true).code, "locked");
        // Stale lock no longer blocks.
        assert!(check_write(one, "homepc", &path, "other", 600, true).allowed);
        // JSON shape for API and CLI includes holder and options.
        let denied = check_write(one, "homepc", &path, "other", 550, true);
        let v = serde_json::to_value(&denied).unwrap();
        assert_eq!(v["holder"], "editor-1");
        assert_eq!(v["options"].as_array().unwrap().len(), 3);
        let _ = fs::remove_dir_all(&dir);
    }
}
