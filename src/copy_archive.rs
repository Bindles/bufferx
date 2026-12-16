//! Archived copies after verification and the open guard.
//!
//! A transfer that passes verification promotes the verified copy to home and
//! marks the old copy archived. A failed verification never changes the live
//! copy record. Archived copies are read-only: opening one for edit is refused
//! with a warning and clear options (open read-only, or move home here).
//!
//! This module only checks records and saves them. It never runs AI, never
//! opens or replaces an editor and never moves project files.

use crate::live_copy::{self, CopyEntry, LiveCopyRecord, WriterLock};
use crate::transfer_verify::VerifyReport;
use serde::{Deserialize, Serialize};
use std::path::Path;

/// Option shown when opening an archived copy.
pub const OPTION_OPEN_READ_ONLY: &str = "Open read-only";
/// Option shown when opening an archived copy.
pub const OPTION_MOVE_HOME_HERE: &str = "Move home here";
/// Option shown while another writer holds the lock.
pub const OPTION_WAIT_FOR_LOCK: &str = "Wait for the writer lock to be released or expire";
/// Option shown when an open is refused.
pub const OPTION_CANCEL: &str = "Cancel";

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct ArchiveOutcome {
    pub project: String,
    pub old_pc: String,
    pub old_path: String,
    pub archived_old: bool,
    pub home_pc: String,
    pub home_path: String,
    pub message: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct MoveHomeOutcome {
    pub project: String,
    pub from_pc: String,
    pub from_path: String,
    pub home_pc: String,
    pub home_path: String,
    pub archived_old: bool,
    pub message: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct OpenDecision {
    pub project: String,
    pub pc: String,
    pub path: String,
    /// `home` or `archived`.
    pub role: String,
    pub archived: bool,
    pub allowed: bool,
    pub read_only: bool,
    pub warning: String,
    pub options: Vec<String>,
    pub home_pc: String,
    pub home_path: String,
    pub locked_by: String,
    pub message: String,
}

fn strip_verbatim(s: &str) -> &str {
    if let Some(rest) = s.strip_prefix(r"\\?\") {
        rest
    } else if let Some(rest) = s.strip_prefix("//?/") {
        rest
    } else {
        s
    }
}

fn norm_path(s: &str) -> String {
    let replaced = s.replace('\\', "/");
    let trimmed = replaced.trim_end_matches('/');
    let plain = trimmed.strip_prefix("//?/").unwrap_or(trimmed);
    plain.trim_end_matches('/').to_ascii_lowercase()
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

fn lock_kind(w: &WriterLock) -> &str {
    if w.kind.trim().is_empty() {
        "writer"
    } else {
        w.kind.as_str()
    }
}

fn same_copy(a_pc: &str, a_path: &str, b_pc: &str, b_path: &str) -> bool {
    live_copy::same_pc(a_pc, b_pc) && norm_path(a_path) == norm_path(b_path)
}

/// After a passed verification, make the verified copy home and mark the old
/// copy archived. A failed verification changes nothing: the function returns
/// an error and leaves the record untouched.
pub fn archive_old_after_verify_at(
    dir: &Path,
    record: &mut LiveCopyRecord,
    report: &VerifyReport,
    old_pc: &str,
    old_path: &str,
    new_pc: &str,
    new_path: &str,
    now: u64,
) -> Result<ArchiveOutcome, String> {
    if !report.ok {
        let stage = if report.stage.trim().is_empty() {
            "verification"
        } else {
            report.stage.trim()
        };
        let detail = if !report.error.trim().is_empty() {
            report.error.trim()
        } else if !report.message.trim().is_empty() {
            report.message.trim()
        } else {
            "verification did not pass"
        };
        return Err(format!(
            "Old copy of {} was not archived: verification failed at {}: {}",
            project_label(record),
            stage,
            detail
        ));
    }
    let old_pc = strip_verbatim(old_pc.trim()).to_string();
    let old_path = strip_verbatim(old_path.trim())
        .trim_end_matches('/')
        .to_string();
    let new_pc = strip_verbatim(new_pc.trim()).to_string();
    let new_path = strip_verbatim(new_path.trim())
        .trim_end_matches('/')
        .to_string();
    if old_pc.is_empty() || old_path.is_empty() || new_pc.is_empty() || new_path.is_empty() {
        return Err(
            "Old copy and verified copy need both a PC and a path before archiving.".to_string(),
        );
    }
    if same_copy(&old_pc, &old_path, &new_pc, &new_path) {
        return Err(format!(
            "Old copy and verified copy of {} are the same folder; nothing to archive.",
            project_label(record)
        ));
    }

    let backup = record.clone();
    let old_known = record
        .copies
        .iter()
        .any(|c| same_copy(&c.pc, &c.path, &old_pc, &old_path));
    if !old_known {
        record.copies.push(CopyEntry {
            pc: old_pc.to_string(),
            path: old_path.to_string(),
            role: "archived".to_string(),
            last_synced: None,
        });
    }
    if let Err(e) = live_copy::set_home_at(dir, record, &new_pc, &new_path, now) {
        *record = backup;
        return Err(e);
    }
    let archived_old = !live_copy::is_home_copy(record, &old_pc, &old_path);
    let outcome = ArchiveOutcome {
        project: project_label(record),
        old_pc: old_pc.to_string(),
        old_path: old_path.to_string(),
        archived_old,
        home_pc: record.home_pc.clone(),
        home_path: record.home_path.clone(),
        message: format!(
            "Old copy of {} on {} ({}) is archived and read-only; verified copy on {} ({}) is now the home copy.",
            project_label(record),
            old_pc,
            old_path,
            record.home_pc,
            record.home_path
        ),
    };
    Ok(outcome)
}

/// Decide whether a copy may be opened for edit or read-only.
///
/// The home copy opens for edit unless another writer holds the lock. An
/// archived copy never opens for edit: the caller gets a warning with the home
/// copy location and the options to open read-only or move home here. Read-only
/// is always allowed and never edits.
pub fn open_copy(
    record: &LiveCopyRecord,
    pc: &str,
    path: &str,
    actor: &str,
    read_only: bool,
    now: u64,
) -> OpenDecision {
    let pc = pc.trim();
    let path = path.trim();
    let project = project_label(record);
    let active = live_copy::active_writer(record, now);
    let locked_by = active
        .map(|w| w.holder.clone())
        .unwrap_or_default();
    let mut options: Vec<String> = Vec::new();
    let mut warning: String;

    if path.is_empty() {
        options.push(OPTION_CANCEL.to_string());
        return OpenDecision {
            project: project.clone(),
            pc: pc.to_string(),
            path: String::new(),
            role: "unknown".to_string(),
            archived: false,
            allowed: false,
            read_only: false,
            warning: "A copy path is needed to open a copy.".to_string(),
            options,
            home_pc: record.home_pc.clone(),
            home_path: record.home_path.clone(),
            locked_by,
            message: "Opening refused: copy path is missing.".to_string(),
        };
    }

    let home = live_copy::is_home_copy(record, pc, path);
    let role = if home { "home" } else { "archived" }.to_string();

    if home {
        if read_only {
            return OpenDecision {
                project: project.clone(),
                pc: pc.to_string(),
                path: path.to_string(),
                role,
                archived: false,
                allowed: true,
                read_only: true,
                warning: String::new(),
                options,
                home_pc: record.home_pc.clone(),
                home_path: record.home_path.clone(),
                locked_by,
                message: format!(
                    "Opening the home copy of {} at {} on {} read-only.",
                    project, path, pc
                ),
            };
        }
        match live_copy::check_writable(record, pc, path, actor, now) {
            Ok(()) => OpenDecision {
                project: project.clone(),
                pc: pc.to_string(),
                path: path.to_string(),
                role,
                archived: false,
                allowed: true,
                read_only: false,
                warning: String::new(),
                options,
                home_pc: record.home_pc.clone(),
                home_path: record.home_path.clone(),
                locked_by,
                message: format!("Home copy of {} on {} ({}); opening for edit.", project, pc, path),
            },
            Err(e) => {
                options.push(OPTION_WAIT_FOR_LOCK.to_string());
                options.push(OPTION_OPEN_READ_ONLY.to_string());
                options.push(OPTION_CANCEL.to_string());
                OpenDecision {
                    project: project.clone(),
                    pc: pc.to_string(),
                    path: path.to_string(),
                    role,
                    archived: false,
                    allowed: false,
                    read_only: false,
                    warning: e.clone(),
                    options,
                    home_pc: record.home_pc.clone(),
                    home_path: record.home_path.clone(),
                    locked_by,
                    message: format!(
                        "Opening the home copy of {} for edit is refused: {}",
                        project, e
                    ),
                }
            }
        }
    } else {
        let home_at = if record.home_path.trim().is_empty() {
            format!("on {}", if record.home_pc.trim().is_empty() { "an unknown PC" } else { record.home_pc.as_str() })
        } else {
            format!(
                "on {} at {}",
                if record.home_pc.trim().is_empty() { "an unknown PC" } else { record.home_pc.as_str() },
                record.home_path
            )
        };
        warning = format!(
            "This copy of {} on {} ({}) is archived and read-only. The live (home) copy is {}. A stale copy cannot be edited by accident.",
            project, pc, path, home_at
        );
        if let Some(w) = active {
            warning.push_str(&format!(
                " The home copy is locked by {} ({}); Move home here waits until that lock is released or expires at {}.",
                w.holder,
                lock_kind(w),
                w.expires_at
            ));
        }
        options.push(OPTION_OPEN_READ_ONLY.to_string());
        options.push(OPTION_MOVE_HOME_HERE.to_string());
        if active.is_some() {
            options.push(OPTION_WAIT_FOR_LOCK.to_string());
        }
        options.push(OPTION_CANCEL.to_string());
        if read_only {
            OpenDecision {
                project: project.clone(),
                pc: pc.to_string(),
                path: path.to_string(),
                role,
                archived: true,
                allowed: true,
                read_only: true,
                warning,
                options,
                home_pc: record.home_pc.clone(),
                home_path: record.home_path.clone(),
                locked_by,
                message: format!(
                    "Opening archived copy of {} at {} on {} read-only. Edits are blocked; choose Move home here to make it the live copy.",
                    project, path, pc
                ),
            }
        } else {
            OpenDecision {
                project: project.clone(),
                pc: pc.to_string(),
                path: path.to_string(),
                role,
                archived: true,
                allowed: false,
                read_only: false,
                warning: warning.clone(),
                options,
                home_pc: record.home_pc.clone(),
                home_path: record.home_path.clone(),
                locked_by,
                message: format!(
                    "Opening archived copy of {} at {} on {} for edit is refused. Choose Open read-only or Move home here.",
                    project, path, pc
                ),
            }
        }
    }
}

/// Make the archived copy on `pc`/`path` the home copy. All other copies become
/// archived. Refused while another writer holds the lock; the old copy cannot
/// be edited by accident until the user makes this explicit choice.
pub fn move_home_here_at(
    dir: &Path,
    record: &mut LiveCopyRecord,
    pc: &str,
    path: &str,
    now: u64,
) -> Result<MoveHomeOutcome, String> {
    let pc = pc.trim();
    let path = path.trim();
    if pc.is_empty() || path.is_empty() {
        return Err("Move home here needs the copy PC and path.".to_string());
    }
    let project = project_label(record);
    let from_pc = record.home_pc.clone();
    let from_path = record.home_path.clone();
    if live_copy::is_home_copy(record, pc, path) {
        return Ok(MoveHomeOutcome {
            project: project.clone(),
            from_pc,
            from_path,
            home_pc: record.home_pc.clone(),
            home_path: record.home_path.clone(),
            archived_old: false,
            message: format!(
                "{} is already the home copy on {} ({}).",
                project, pc, path
            ),
        });
    }
    if let Some(w) = live_copy::active_writer(record, now) {
        return Err(format!(
            "Cannot move home here for {} while {} ({}) holds the writer lock on {}. Release it or wait until it expires at {}; then try Move home here again.",
            project,
            w.holder,
            lock_kind(w),
            record.home_pc,
            w.expires_at
        ));
    }
    let known = record
        .copies
        .iter()
        .any(|c| same_copy(&c.pc, &c.path, pc, path));
    if !known {
        return Err(format!(
            "No copy of {} is recorded at {} on {}. Add it first with `fbx live-copy {} add-copy {} {}`.",
            project, path, pc, project, pc, path
        ));
    }
    let backup = record.clone();
    if let Err(e) = live_copy::set_home_at(dir, record, pc, path, now) {
        *record = backup;
        return Err(e);
    }
    let archived_old = !from_pc.trim().is_empty() || !from_path.trim().is_empty();
    let outcome = MoveHomeOutcome {
        project: project.clone(),
        from_pc: from_pc.clone(),
        from_path: from_path.clone(),
        home_pc: record.home_pc.clone(),
        home_path: record.home_path.clone(),
        archived_old,
        message: format!(
            "Home copy of {} moved here to {} ({}); old copy on {} ({}) is archived and read-only.",
            project, record.home_pc, record.home_path, from_pc, from_path
        ),
    };
    Ok(outcome)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::live_copy;
    use crate::transfer_verify;
    use std::fs;
    use std::path::PathBuf;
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
                "fbx-copy-archive-{}-{}-{}-{}",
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

    fn copy_dir(from: &Path, to: &Path) {
        fs::create_dir_all(to).unwrap();
        for entry in fs::read_dir(from).unwrap() {
            let entry = entry.unwrap();
            let src = entry.path();
            let dst = to.join(entry.file_name());
            if src.is_dir() {
                copy_dir(&src, &dst);
            } else {
                fs::copy(&src, &dst).unwrap();
            }
        }
    }

    fn seed_repo(root: &TestDir) -> (PathBuf, PathBuf, String, String, String) {
        let records = root.path.join("records");
        fs::create_dir_all(&records).unwrap();
        let old = root.path.join("old-copy");
        let new = root.path.join("new-copy");
        fs::create_dir_all(&old).unwrap();
        write(&old, "main.txt", b"hello archive\n");
        write(&old, "nested/data.bin", &[1u8, 2, 3, 4]);
        copy_dir(&old, &new);
        let old_path = old.to_string_lossy().to_string();
        let new_path = new.to_string_lossy().to_string();
        let rec = live_copy::create_or_load_at(&records, "p1", "demo", "oldpc", &old_path, 100)
            .unwrap();
        live_copy::add_copy_at(&records, &mut rec.clone(), "laptop", &new_path, 110).unwrap();
        (records, new, old_path, new_path, "p1".to_string())
    }

    #[test]
    fn passed_verify_archives_old_copy_and_promotes_verified_copy() {
        let root = TestDir::new("verify-pass");
        let (records, new, old_path, new_path, _) = seed_repo(&root);
        let old = root.path.join("old-copy");
        let report = transfer_verify::verify(&old, &new, "demo");
        assert!(report.ok, "verify failed: {}", report.error);
        let mut rec = live_copy::load_all_at(&records).remove(0);
        let out = archive_old_after_verify_at(
            &records,
            &mut rec,
            &report,
            "oldpc",
            &old_path,
            "laptop",
            &new_path,
            500,
        )
        .unwrap();
        assert!(out.archived_old);
        assert_eq!(out.home_pc, "laptop");
        assert_eq!(out.home_path, new_path);
        assert_eq!(out.old_pc, "oldpc");
        assert_eq!(out.old_path, old_path);
        assert!(out.message.contains("archived"));
        assert_eq!(rec.home_pc, "laptop");
        assert_eq!(rec.home_path, new_path);
        assert!(live_copy::is_home_copy(&rec, "laptop", &new_path));
        assert!(!live_copy::is_home_copy(&rec, "oldpc", &old_path));
        let old_entry = rec.copies.iter().find(|c| c.pc == "oldpc").unwrap();
        assert_eq!(old_entry.role, "archived");
        let new_entry = rec.copies.iter().find(|c| c.pc == "laptop").unwrap();
        assert_eq!(new_entry.role, "home");
        assert!(live_copy::check_writable(&rec, "laptop", &new_path, "anyone", 510).is_ok());
        let err = live_copy::check_writable(&rec, "oldpc", &old_path, "anyone", 510).unwrap_err();
        assert!(err.contains("Only the home copy is writable"), "{}", err);
        let reloaded = live_copy::load_all_at(&records).remove(0);
        assert_eq!(reloaded.home_pc, "laptop");
        let old_reloaded = reloaded.copies.iter().find(|c| c.pc == "oldpc").unwrap();
        assert_eq!(old_reloaded.role, "archived");
    }

    #[test]
    fn failed_verify_never_archives_or_changes_the_record() {
        let root = TestDir::new("verify-fail");
        let (records, new, old_path, new_path, _) = seed_repo(&root);
        let old = root.path.join("old-copy");
        // Change the target after the copy so checksum verification fails.
        write(&new, "main.txt", b"changed after transfer\n");
        let report = transfer_verify::verify(&old, &new, "demo");
        assert!(!report.ok, "verify should fail");
        assert!(report.stopped);
        let mut rec = live_copy::load_all_at(&records).remove(0);
        let before = rec.clone();
        let err = archive_old_after_verify_at(
            &records,
            &mut rec,
            &report,
            "oldpc",
            &old_path,
            "laptop",
            &new_path,
            500,
        )
        .unwrap_err();
        assert!(err.contains("not archived"), "{}", err);
        assert!(err.contains("verification failed"), "{}", err);
        assert!(err.contains("checksums") || err.contains("checksum"), "{}", err);
        assert_eq!(rec, before);
        assert_eq!(rec.home_pc, "oldpc");
        assert_eq!(rec.home_path, old_path);
        let old_entry = rec.copies.iter().find(|c| c.pc == "oldpc").unwrap();
        assert_eq!(old_entry.role, "home");
        let reloaded = live_copy::load_all_at(&records).remove(0);
        assert_eq!(reloaded.home_pc, "oldpc");
        assert_eq!(reloaded.home_path, old_path);
    }

    #[test]
    fn passed_verify_does_not_archive_while_writer_lock_is_active() {
        let root = TestDir::new("verify-lock");
        let (records, new, old_path, new_path, _) = seed_repo(&root);
        let old = root.path.join("old-copy");
        let report = transfer_verify::verify(&old, &new, "demo");
        assert!(report.ok, "verify failed: {}", report.error);
        let mut rec = live_copy::load_all_at(&records).remove(0);
        live_copy::acquire_lock_at(&records, &mut rec, "work-profile", "session", "oldpc", 450, 600)
            .unwrap();
        let before = rec.clone();
        let err = archive_old_after_verify_at(
            &records,
            &mut rec,
            &report,
            "oldpc",
            &old_path,
            "laptop",
            &new_path,
            500,
        )
        .unwrap_err();
        assert!(err.contains("work-profile"), "{}", err);
        assert_eq!(rec.home_pc, "oldpc");
        assert_eq!(rec.copies, before.copies);
        let reloaded = live_copy::load_all_at(&records).remove(0);
        assert_eq!(reloaded.home_pc, "oldpc");
    }

    #[test]
    fn opening_archived_copy_warns_and_offers_read_only_or_move_home() {
        let root = TestDir::new("open");
        let (records, _new, old_path, new_path, _) = seed_repo(&root);
        let mut rec = live_copy::load_all_at(&records).remove(0);
        // Make the laptop copy home so the old copy is archived.
        live_copy::set_home_at(&records, &mut rec, "laptop", &new_path, 200).unwrap();

        let refused = open_copy(&rec, "oldpc", &old_path, "alice", false, 300);
        assert!(refused.archived);
        assert!(!refused.allowed);
        assert!(!refused.read_only);
        assert_eq!(refused.role, "archived");
        assert!(refused.warning.contains("archived"), "{}", refused.warning);
        assert!(refused.warning.contains("laptop"), "{}", refused.warning);
        assert!(refused.warning.contains(&new_path), "{}", refused.warning);
        assert!(refused.warning.contains("stale copy cannot be edited by accident"), "{}", refused.warning);
        assert!(refused.options.iter().any(|o| o == OPTION_OPEN_READ_ONLY), "{:?}", refused.options);
        assert!(refused.options.iter().any(|o| o == OPTION_MOVE_HOME_HERE), "{:?}", refused.options);
        assert!(refused.message.contains("Open read-only"), "{}", refused.message);
        assert!(refused.message.contains("Move home here"), "{}", refused.message);

        let ro = open_copy(&rec, "oldpc", &old_path, "alice", true, 300);
        assert!(ro.archived);
        assert!(ro.allowed);
        assert!(ro.read_only);
        assert!(ro.warning.contains("archived"), "{}", ro.warning);
        assert!(ro.options.iter().any(|o| o == OPTION_MOVE_HOME_HERE), "{:?}", ro.options);

        let home_edit = open_copy(&rec, "laptop", &new_path, "alice", false, 300);
        assert!(!home_edit.archived);
        assert!(home_edit.allowed);
        assert!(!home_edit.read_only);
        assert_eq!(home_edit.role, "home");
        assert!(home_edit.warning.is_empty());
    }

    #[test]
    fn opening_archived_or_locked_home_reports_holder_and_read_only_option() {
        let root = TestDir::new("open-lock");
        let (records, _new, old_path, new_path, _) = seed_repo(&root);
        let mut rec = live_copy::load_all_at(&records).remove(0);
        live_copy::set_home_at(&records, &mut rec, "laptop", &new_path, 200).unwrap();
        live_copy::acquire_lock_at(&records, &mut rec, "bob-session", "editor", "laptop", 250, 600)
            .unwrap();

        let archived = open_copy(&rec, "oldpc", &old_path, "alice", false, 300);
        assert!(!archived.allowed);
        assert_eq!(archived.locked_by, "bob-session");
        assert!(archived.warning.contains("bob-session"), "{}", archived.warning);
        assert!(archived.options.iter().any(|o| o == OPTION_MOVE_HOME_HERE), "{:?}", archived.options);
        assert!(archived.options.iter().any(|o| o == OPTION_OPEN_READ_ONLY), "{:?}", archived.options);
        assert!(archived.options.iter().any(|o| o == OPTION_WAIT_FOR_LOCK), "{:?}", archived.options);

        let home_locked = open_copy(&rec, "laptop", &new_path, "alice", false, 300);
        assert!(!home_locked.allowed);
        assert!(!home_locked.archived);
        assert!(home_locked.warning.contains("bob-session"), "{}", home_locked.warning);
        assert!(home_locked.options.iter().any(|o| o == OPTION_OPEN_READ_ONLY), "{:?}", home_locked.options);
        let home_ro = open_copy(&rec, "laptop", &new_path, "alice", true, 300);
        assert!(home_ro.allowed);
        assert!(home_ro.read_only);
    }

    #[test]
    fn move_home_here_rehomes_archived_copy_and_archives_old_home() {
        let root = TestDir::new("move-home");
        let (records, _new, old_path, new_path, _) = seed_repo(&root);
        let mut rec = live_copy::load_all_at(&records).remove(0);
        live_copy::set_home_at(&records, &mut rec, "laptop", &new_path, 200).unwrap();
        assert!(live_copy::is_home_copy(&rec, "laptop", &new_path));

        let out = move_home_here_at(&records, &mut rec, "oldpc", &old_path, 300).unwrap();
        assert!(out.archived_old);
        assert_eq!(out.from_pc, "laptop");
        assert_eq!(out.from_path, new_path);
        assert_eq!(out.home_pc, "oldpc");
        assert_eq!(out.home_path, old_path);
        assert!(out.message.contains("archived"), "{}", out.message);
        assert!(live_copy::is_home_copy(&rec, "oldpc", &old_path));
        assert!(!live_copy::is_home_copy(&rec, "laptop", &new_path));
        let old_home = rec.copies.iter().find(|c| c.pc == "laptop").unwrap();
        assert_eq!(old_home.role, "archived");
        let new_home = rec.copies.iter().find(|c| c.pc == "oldpc").unwrap();
        assert_eq!(new_home.role, "home");
        // Saved on disk.
        let reloaded = live_copy::load_all_at(&records).remove(0);
        assert_eq!(reloaded.home_pc, "oldpc");
        assert_eq!(reloaded.home_path, old_path);
        // The old copy is now refused for edit and offers Move home here.
        let old_open = open_copy(&reloaded, "laptop", &new_path, "alice", false, 310);
        assert!(!old_open.allowed);
        assert!(old_open.options.iter().any(|o| o == OPTION_MOVE_HOME_HERE));
    }

    #[test]
    fn move_home_here_refuses_while_writer_lock_is_active_or_copy_unknown() {
        let root = TestDir::new("move-lock");
        let (records, _new, old_path, new_path, _) = seed_repo(&root);
        let mut rec = live_copy::load_all_at(&records).remove(0);
        live_copy::set_home_at(&records, &mut rec, "laptop", &new_path, 200).unwrap();
        live_copy::acquire_lock_at(&records, &mut rec, "alice-session", "session", "laptop", 250, 600)
            .unwrap();
        let before = rec.clone();
        let err = move_home_here_at(&records, &mut rec, "oldpc", &old_path, 300).unwrap_err();
        assert!(err.contains("alice-session"), "{}", err);
        assert!(err.contains("Move home here"), "{}", err);
        assert!(err.contains("Cannot move home here"), "{}", err);
        assert_eq!(rec.home_pc, "laptop");
        assert_eq!(rec.copies, before.copies);
        live_copy::release_lock_at(&records, &mut rec, "alice-session", 300).unwrap();

        let err2 = move_home_here_at(&records, &mut rec, "oldpc", "C:/not/recorded/demo", 300).unwrap_err();
        assert!(err2.contains("No copy of demo is recorded"), "{}", err2);
        assert_eq!(rec.home_pc, "laptop");
    }

    #[test]
    fn verbatim_windows_prefix_is_stripped_and_matches_plain_paths() {
        assert!(same_copy(
            "pc",
            r"\\?\C:\Work\Demo",
            "pc",
            "C:/work/demo"
        ));
        let root = TestDir::new("verbatim");
        let records = root.path.join("records");
        fs::create_dir_all(&records).unwrap();
        let report = VerifyReport {
            ok: true,
            ..VerifyReport::default()
        };
        let mut rec = live_copy::new_record("p1", "demo", "oldpc", r"C:\work\old", 1);
        live_copy::save_record_at(&records, &rec).unwrap();
        let out = archive_old_after_verify_at(
            &records,
            &mut rec,
            &report,
            "oldpc",
            r"\\?\C:\work\old",
            "laptop",
            r"\\?\C:\work\new",
            2,
        )
        .unwrap();
        assert_eq!(out.home_path, r"C:\work\new");
        assert!(out.archived_old);
        let old_entry = rec.copies.iter().find(|c| c.pc == "oldpc").unwrap();
        assert_eq!(old_entry.role, "archived");
        let reloaded = live_copy::load_all_at(&records).remove(0);
        assert!(live_copy::is_home_copy(&reloaded, "laptop", "C:/work/new"));
        assert!(!live_copy::is_home_copy(&reloaded, "oldpc", "C:/work/old"));
    }

    #[test]
    fn opening_missing_path_is_refused_with_cancel_option() {
        let root = TestDir::new("empty");
        let (records, _new, _old_path, _new_path, _) = seed_repo(&root);
        let rec = live_copy::load_all_at(&records).remove(0);
        let d = open_copy(&rec, "oldpc", "", "alice", true, 300);
        assert!(!d.allowed);
        assert!(d.options.iter().any(|o| o == OPTION_CANCEL));
    }
}
