//! Clears the "This folder belongs to a different account or environment" lock.
//!
//! Freebuff keeps one record per project folder in its state file. For a
//! profile that file is `<profile>/state`; for the main app it is
//! `~/.config/freebuff-desktop/state.json`. The record sits under
//! `projects[<folder path>]`. Opening the folder fails when the record holds
//! `accountId` or `apiHost` from an earlier login, because the app compares
//! both with the signed-in account.
//!
//! Removing only those two fields unlocks the folder for any account. All
//! other fields (`deviceCloud`, `creationPending`, id, name, sources) stay.
//! The app writes the account fields again on the next open, under the
//! account that opens the folder.

use serde_json::Value;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};

/// Fields the app compares with the signed-in account (orchestrator.js,
/// `prepareHostedLocalProject` and `createHostedLocalProject`).
const LOCK_FIELDS: [&str; 2] = ["accountId", "apiHost"];

#[derive(Default, Debug)]
pub struct UnlockReport {
    pub entries_cleared: usize,
    pub fields_removed: usize,
    pub removed_cleared: usize,
    pub backup: Option<PathBuf>,
    pub wrote: bool,
}

/// Forward slashes, no trailing slash: safe to compare paths.
/// Windows also folds case; Linux paths are case-sensitive.
pub fn norm(p: &str) -> String {
    #[cfg(windows)]
    {
        p.replace('\\', "/").trim_end_matches('/').to_lowercase()
    }
    #[cfg(unix)]
    {
        p.trim_end_matches('/').to_string()
    }
}

/// State file of the installed Freebuff app.
pub fn main_state_path() -> Result<PathBuf, String> {
    if let Ok(p) = std::env::var("FBX_MAIN_STATE") {
        if !p.trim().is_empty() {
            return Ok(PathBuf::from(p));
        }
    }
    #[cfg(windows)]
    let home = std::env::var("USERPROFILE").map_err(|_| "USERPROFILE is not set".to_string())?;
    #[cfg(unix)]
    let home = std::env::var("HOME").map_err(|_| "HOME is not set".to_string())?;
    Ok(PathBuf::from(home)
        .join(".config")
        .join("freebuff-desktop")
        .join("state.json"))
}

fn suffixed(path: &Path, suffix: &str) -> PathBuf {
    let mut s: OsString = path.as_os_str().to_os_string();
    s.push(suffix);
    PathBuf::from(s)
}

fn source_mentions(entry: &Value, wanted: &[String]) -> bool {
    entry
        .get("sources")
        .and_then(|s| s.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.get("localPath"))
                .filter_map(|v| v.as_str())
                .any(|p| wanted.iter().any(|w| *w == norm(p)))
        })
        .unwrap_or(false)
}

fn same_file_state(a: &fs::Metadata, b: &fs::Metadata) -> bool {
    a.len() == b.len() && a.modified().ok() == b.modified().ok()
}

/// Remove the account lock from project records in one state file.
/// `only` = `None` clears every folder; `Some(paths)` clears just those folders.
/// Leaves all other keys untouched. Writes a `.fbx-backup` copy before a change.
/// Refuses to replace the file if something else wrote it during the edit.
pub fn unlock_state_file(path: &Path, only: Option<&[String]>) -> Result<UnlockReport, String> {
    let mut rep = UnlockReport::default();
    let before = fs::metadata(path).ok();
    let text = match fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(rep),
        Err(e) => return Err(format!("cannot read {}: {}", path.display(), e)),
    };
    let mut root: Value = serde_json::from_str(&text)
        .map_err(|e| format!("{} is not valid JSON: {}", path.display(), e))?;
    let obj = root
        .as_object_mut()
        .ok_or_else(|| format!("{} is not a JSON object", path.display()))?;
    let wanted: Option<Vec<String>> = only.map(|v| v.iter().map(|s| norm(s)).collect());

    if let Some(Value::Object(projects)) = obj.get_mut("projects") {
        let keys: Vec<String> = projects.keys().cloned().collect();
        for key in keys {
            let matched = match &wanted {
                None => true,
                Some(list) => {
                    list.iter().any(|w| *w == norm(&key))
                        || projects
                            .get(&key)
                            .map(|v| source_mentions(v, list))
                            .unwrap_or(false)
                }
            };
            if !matched {
                continue;
            }
            if let Some(Value::Object(entry)) = projects.get_mut(&key) {
                let mut touched = false;
                for field in LOCK_FIELDS {
                    if entry.remove(field).is_some() {
                        rep.fields_removed += 1;
                        touched = true;
                    }
                }
                if touched {
                    rep.entries_cleared += 1;
                }
            }
        }
    }

    if let Some(Value::Object(removed)) = obj.get_mut("removedProjects") {
        let keys: Vec<String> = removed.keys().cloned().collect();
        for key in keys {
            let matched = match &wanted {
                None => true,
                Some(list) => list.iter().any(|w| *w == norm(&key)),
            };
            if matched {
                removed.remove(&key);
                rep.removed_cleared += 1;
            }
        }
    }

    if rep.fields_removed == 0 && rep.removed_cleared == 0 {
        return Ok(rep);
    }

    let backup = suffixed(path, ".fbx-backup");
    fs::copy(path, &backup).map_err(|e| format!("cannot write backup {}: {}", backup.display(), e))?;

    let out = serde_json::to_string_pretty(&root).map_err(|e| e.to_string())?;
    let tmp = suffixed(path, ".fbx-tmp");
    fs::write(&tmp, out).map_err(|e| format!("cannot write {}: {}", tmp.display(), e))?;

    // Do not overwrite a newer write from the running app.
    let after = fs::metadata(path).ok();
    let unchanged = match (&before, &after) {
        (Some(a), Some(b)) => same_file_state(a, b),
        _ => false,
    };
    if !unchanged {
        let _ = fs::remove_file(&tmp);
        return Err(format!(
            "{} changed while unlocking (another program wrote it). Nothing was changed. Close Freebuff and run this again.",
            path.display()
        ));
    }

    if let Err(e) = fs::rename(&tmp, path) {
        let _ = fs::remove_file(&tmp);
        return Err(format!("cannot replace {}: {}", path.display(), e));
    }

    rep.backup = Some(backup);
    rep.wrote = true;
    Ok(rep)
}
