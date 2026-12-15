//! File transfers between Bufferx PCs.
//!
//! The coordinator keeps the queue and payloads under the fbx config folder.
//! A transfer can push from this PC, pull a file from another PC into the
//! inbox, or relay a file from one remote PC to another. Nothing is written
//! into a project folder; received files go to Downloads/Bufferx on the target
//! PC or to the panel inbox with a Download button.

use crate::store;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

pub const MAX_BYTES: u64 = 16 * 1024 * 1024;
const MAX_NAME_CHARS: usize = 120;
const MAX_ITEMS: usize = 40;

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Transfer {
    pub id: String,
    pub from: String,
    pub to: String,
    /// "push" (data goes to `to`) or "pull" (data comes from `from`).
    pub phase: String,
    pub name: String,
    /// Source path for a pull or relay request.
    #[serde(default)]
    pub path: String,
    #[serde(default)]
    pub bytes: u64,
    /// queued, sending, reading, done, failed
    pub status: String,
    pub created: u64,
    #[serde(default)]
    pub updated: u64,
    #[serde(default)]
    pub ended: Option<u64>,
    #[serde(default)]
    pub error: String,
    #[serde(default)]
    pub saved_path: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct TransferState {
    #[serde(default)]
    pub next: u64,
    #[serde(default)]
    pub items: Vec<Transfer>,
}

pub fn state_path() -> PathBuf {
    store::config_dir().join("transfers.json")
}

pub fn root_dir() -> PathBuf {
    store::config_dir().join("transfers")
}

pub fn data_dir() -> PathBuf {
    root_dir().join("data")
}

pub fn inbox_dir() -> PathBuf {
    root_dir().join("inbox")
}

pub fn data_path(id: &str) -> PathBuf {
    data_dir().join(format!("{}.bin", safe_id(id)))
}

fn safe_id(id: &str) -> String {
    let out: String = id
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .collect();
    if out.is_empty() {
        "file".into()
    } else {
        out
    }
}

pub fn load_state() -> TransferState {
    let mut st = fs::read_to_string(state_path())
        .ok()
        .and_then(|t| serde_json::from_str::<TransferState>(&t).ok())
        .unwrap_or_default();
    if st.next == 0 {
        st.next = 1;
    }
    // A previous server process may have stopped while an agent was sending.
    // Queue those items again so they are not lost.
    for it in st.items.iter_mut() {
        if it.status == "sending" || it.status == "reading" {
            it.status = "queued".into();
        }
    }
    st
}

pub fn save_state(state: &TransferState) {
    let path = state_path();
    if let Some(p) = path.parent() {
        let _ = fs::create_dir_all(p);
    }
    if let Ok(text) = serde_json::to_string_pretty(state) {
        let tmp = path.with_extension(format!("json.tmp{}", std::process::id()));
        if fs::write(&tmp, &text).is_ok() {
            if fs::rename(&tmp, &path).is_err() {
                let _ = fs::remove_file(&path);
                let _ = fs::rename(&tmp, &path);
            }
        }
    }
}

pub fn new_transfer(
    state: &mut TransferState,
    from: &str,
    to: &str,
    phase: &str,
    name: &str,
    path: &str,
    bytes: u64,
    now: u64,
) -> Transfer {
    let n = state.next.max(1);
    state.next = n + 1;
    let item = Transfer {
        id: format!("T{:03}", n),
        from: from.to_string(),
        to: to.to_string(),
        phase: phase.to_string(),
        name: safe_name(name),
        path: path.to_string(),
        bytes,
        status: "queued".into(),
        created: now,
        updated: now,
        ended: None,
        error: String::new(),
        saved_path: None,
    };
    state.items.push(item.clone());
    item
}

/// Keep the queue small. Old finished items lose their payload and inbox file.
pub fn prune(state: &mut TransferState) {
    let mut finished: Vec<(u64, String)> = state
        .items
        .iter()
        .filter(|t| t.status == "done" || t.status == "failed")
        .map(|t| (t.created, t.id.clone()))
        .collect();
    if state.items.len() <= MAX_ITEMS && finished.len() <= MAX_ITEMS {
        return;
    }
    finished.sort_by_key(|(at, _)| *at);
    let drop_count = state.items.len().saturating_sub(MAX_ITEMS).max(finished.len().saturating_sub(MAX_ITEMS));
    let drop_ids: Vec<String> = finished.into_iter().take(drop_count).map(|(_, id)| id).collect();
    for id in &drop_ids {
        if let Some(it) = state.items.iter().find(|t| &t.id == id) {
            remove_item_files(it);
        }
    }
    state.items.retain(|t| !drop_ids.contains(&t.id));
}

pub fn remove_payload(id: &str) {
    let _ = fs::remove_file(data_path(id));
}

fn remove_item_files(it: &Transfer) {
    remove_payload(&it.id);
    if let Some(p) = &it.saved_path {
        let pb = PathBuf::from(p);
        if pb.starts_with(inbox_dir()) {
            let _ = fs::remove_file(&pb);
        }
    }
}

pub fn clear_finished(state: &mut TransferState) -> usize {
    let mut n = 0;
    for it in state.items.iter() {
        if it.status == "done" || it.status == "failed" {
            remove_item_files(it);
            n += 1;
        }
    }
    state.items.retain(|t| t.status != "done" && t.status != "failed");
    n
}

/// Make a file name that is safe on Windows and Linux. Never returns a path.
pub fn safe_name(raw: &str) -> String {
    let base = raw.rsplit(['/', '\\']).next().unwrap_or(raw);
    let mut out = String::new();
    for (i, c) in base.chars().enumerate() {
        if i >= MAX_NAME_CHARS {
            break;
        }
        let bad = c.is_control() || matches!(c, '<' | '>' | ':' | '"' | '|' | '?' | '*');
        out.push(if bad { '_' } else { c });
    }
    let out = out.trim().trim_end_matches(['.', ' ']).to_string();
    if out.is_empty() {
        return "file".into();
    }
    let stem = out.split('.').next().unwrap_or("").to_uppercase();
    let reserved = matches!(
        stem.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "COM1" | "COM2" | "COM3" | "COM4" | "COM5"
            | "COM6" | "COM7" | "COM8" | "COM9" | "LPT1" | "LPT2" | "LPT3" | "LPT4"
            | "LPT5" | "LPT6" | "LPT7" | "LPT8" | "LPT9"
    );
    if reserved {
        format!("_{}", out)
    } else {
        out
    }
}

/// Pick a path in `dir` that does not overwrite an existing file.
pub fn unique_path(dir: &Path, name: &str) -> PathBuf {
    let name = safe_name(name);
    let mut cand = dir.join(&name);
    if !cand.exists() {
        return cand;
    }
    let path = Path::new(&name);
    let stem = path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| name.clone());
    let ext = path.extension().map(|s| s.to_string_lossy().to_string());
    for i in 2..10000 {
        let file = match &ext {
            Some(e) => format!("{} ({}).{}", stem, i, e),
            None => format!("{} ({})", stem, i),
        };
        cand = dir.join(file);
        if !cand.exists() {
            return cand;
        }
    }
    dir.join(format!("{}-{}", std::process::id(), name))
}

pub fn downloads_dir() -> PathBuf {
    let home = if cfg!(windows) {
        std::env::var("USERPROFILE").ok()
    } else {
        std::env::var("HOME").ok()
    };
    match home {
        Some(h) if !h.trim().is_empty() => PathBuf::from(h).join("Downloads").join("Bufferx"),
        _ => store::config_dir().join("received"),
    }
}

pub fn save_data(id: &str, bytes: &[u8]) -> Result<PathBuf, String> {
    if bytes.len() as u64 > MAX_BYTES {
        return Err(format!(
            "File is too large ({} MB). Limit is {} MB.",
            bytes.len() / (1024 * 1024),
            MAX_BYTES / (1024 * 1024)
        ));
    }
    let dir = data_dir();
    fs::create_dir_all(&dir).map_err(|e| format!("cannot create transfer folder: {}", e))?;
    let path = data_path(id);
    fs::write(&path, bytes).map_err(|e| format!("cannot save transfer payload: {}", e))?;
    Ok(path)
}

pub fn read_data(id: &str) -> Result<Vec<u8>, String> {
    let path = data_path(id);
    let meta = fs::metadata(&path).map_err(|e| format!("transfer payload missing: {}", e))?;
    if meta.len() > MAX_BYTES {
        return Err("transfer payload is too large".into());
    }
    fs::read(&path).map_err(|e| format!("cannot read transfer payload: {}", e))
}

pub fn save_inbox(id: &str, name: &str, bytes: &[u8]) -> Result<PathBuf, String> {
    let dir = inbox_dir();
    fs::create_dir_all(&dir).map_err(|e| format!("cannot create inbox: {}", e))?;
    let fname = format!("{}-{}", safe_id(id), safe_name(name));
    let path = unique_path(&dir, &fname);
    fs::write(&path, bytes).map_err(|e| format!("cannot save inbox file: {}", e))?;
    Ok(path)
}

/// Save a received file on the agent PC. Returns the full path.
pub fn save_download(name: &str, bytes: &[u8]) -> Result<PathBuf, String> {
    if bytes.len() as u64 > MAX_BYTES {
        return Err(format!(
            "File is too large ({} MB). Limit is {} MB.",
            bytes.len() / (1024 * 1024),
            MAX_BYTES / (1024 * 1024)
        ));
    }
    let dir = downloads_dir();
    fs::create_dir_all(&dir).map_err(|e| format!("cannot create {}: {}", dir.display(), e))?;
    let path = unique_path(&dir, name);
    fs::write(&path, bytes).map_err(|e| format!("cannot write {}: {}", path.display(), e))?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_stripped_and_safe() {
        assert_eq!(safe_name("C:\\Users\\me\\report.pdf"), "report.pdf");
        assert_eq!(safe_name("../../etc/passwd"), "passwd");
        assert_eq!(safe_name("a<b>c:d?e*.txt"), "a_b_c_d_e_.txt");
        assert_eq!(safe_name(""), "file");
        assert_eq!(safe_name(".."), "file");
        assert_eq!(safe_name("CON.txt"), "_CON.txt");
        assert_eq!(safe_name("notes. "), "notes");
    }

    #[test]
    fn unique_path_does_not_overwrite() {
        let dir = std::env::temp_dir().join(format!("fbx-transfer-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let a = unique_path(&dir, "report.pdf");
        assert_eq!(a.file_name().unwrap(), "report.pdf");
        fs::write(&a, b"one").unwrap();
        let b = unique_path(&dir, "report.pdf");
        assert_eq!(b.file_name().unwrap(), "report (2).pdf");
        fs::write(&b, b"two").unwrap();
        let c = unique_path(&dir, "report.pdf");
        assert_eq!(c.file_name().unwrap(), "report (3).pdf");
        let noext = dir.join("notes");
        fs::write(&noext, b"x").unwrap();
        assert_eq!(unique_path(&dir, "notes").file_name().unwrap(), "notes (2)");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn state_queue_and_clear_finished() {
        let mut st = TransferState::default();
        let t = new_transfer(&mut st, "a", "b", "push", "x.txt", "", 3, 10);
        assert_eq!(t.id, "T001");
        assert_eq!(st.next, 2);
        assert_eq!(t.name, "x.txt");
        assert_eq!(t.status, "queued");
        st.items[0].status = "done".into();
        st.items[0].saved_path = Some("C:\\not-inbox\\x.txt".into());
        assert_eq!(clear_finished(&mut st), 1);
        assert!(st.items.is_empty());
    }
}
