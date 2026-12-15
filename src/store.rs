//! Profile storage: one folder per account under ./profiles.

use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Profile {
    pub id: String,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub note: String,
    #[serde(default)]
    pub created: u64,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub last_started: u64,
    #[serde(default)]
    pub email: String,
    #[serde(default)]
    pub person: String,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct RunState {
    pub pid: u32,
    #[serde(default)]
    pub port: Option<u16>,
    #[serde(default)]
    pub started: u64,
}

pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Folder that holds every profile. Override with FBX_PROFILES.
pub fn root() -> PathBuf {
    if let Ok(p) = std::env::var("FBX_PROFILES") {
        if !p.trim().is_empty() {
            return PathBuf::from(p);
        }
    }
    std::env::current_dir()
        .unwrap_or_else(|_| PathBuf::from("."))
        .join("profiles")
}

/// A profile name is one folder under the profiles root. No path parts.
pub fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id != "."
        && id != ".."
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.')
}

/// Per-user config folder: `%APPDATA%\fbx` or `~/.config/fbx`.
pub fn config_dir() -> PathBuf {
    #[cfg(windows)]
    {
        if let Ok(a) = std::env::var("APPDATA") {
            if !a.trim().is_empty() {
                return PathBuf::from(a).join("fbx");
            }
        }
    }
    #[cfg(unix)]
    {
        if let Ok(x) = std::env::var("XDG_CONFIG_HOME") {
            if !x.trim().is_empty() {
                return PathBuf::from(x).join("fbx");
            }
        }
        if let Ok(h) = std::env::var("HOME") {
            if !h.trim().is_empty() {
                return PathBuf::from(h).join(".config").join("fbx");
            }
        }
    }
    root().join(".fbx")
}

pub fn registry_path() -> PathBuf {
    config_dir().join("registry.json")
}

pub fn accounts_path() -> PathBuf {
    config_dir().join("accounts.json")
}

pub fn dir(id: &str) -> PathBuf {
    if !valid_id(id) {
        return root().join("__invalid__");
    }
    root().join(id)
}

/// Prefix, not a folder: the app turns it into state.json, state.<x>.json.
pub fn state_prefix(id: &str) -> PathBuf {
    dir(id).join("state")
}

/// The state file itself is the prefix. The app appends .bak and other suffixes.
pub fn state_file(id: &str) -> PathBuf {
    state_prefix(id)
}

pub fn userdata(id: &str) -> PathBuf {
    dir(id).join("userdata")
}

pub fn tmp_dir(id: &str) -> PathBuf {
    dir(id).join("tmp")
}

pub fn log_path(id: &str) -> PathBuf {
    dir(id).join("log.txt")
}

fn profile_path(id: &str) -> PathBuf {
    dir(id).join("profile.json")
}

fn run_path(id: &str) -> PathBuf {
    dir(id).join("run.json")
}

pub fn exists(id: &str) -> bool {
    valid_id(id) && profile_path(id).exists()
}

pub fn load(id: &str) -> Result<Profile, String> {
    if !valid_id(id) {
        return Err(format!("bad profile name: {}", id));
    }
    let p = profile_path(id);
    let text = fs::read_to_string(&p).map_err(|e| format!("cannot read {}: {}", p.display(), e))?;
    serde_json::from_str(&text).map_err(|e| format!("bad json in {}: {}", p.display(), e))
}

pub fn save(p: &Profile) -> Result<(), String> {
    if !valid_id(&p.id) {
        return Err(format!("bad profile name: {}", p.id));
    }
    fs::create_dir_all(dir(&p.id)).map_err(|e| e.to_string())?;
    let text = serde_json::to_string_pretty(p).map_err(|e| e.to_string())?;
    fs::write(profile_path(&p.id), text).map_err(|e| e.to_string())
}

pub fn list() -> Result<Vec<Profile>, String> {
    let mut out = Vec::new();
    let entries = match fs::read_dir(root()) {
        Ok(d) => d,
        Err(_) => return Ok(out),
    };
    for entry in entries.flatten() {
        if !entry.path().is_dir() {
            continue;
        }
        let id = entry.file_name().to_string_lossy().to_string();
        if let Ok(p) = load(&id) {
            out.push(p);
        }
    }
    out.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(out)
}

pub fn read_run(id: &str) -> Option<RunState> {
    if !valid_id(id) {
        return None;
    }
    let text = fs::read_to_string(run_path(id)).ok()?;
    serde_json::from_str(&text).ok()
}

pub fn write_run(id: &str, s: &RunState) {
    if !valid_id(id) {
        return;
    }
    if let Ok(text) = serde_json::to_string_pretty(s) {
        let _ = fs::write(run_path(id), text);
    }
}

pub fn clear_run(id: &str) {
    if !valid_id(id) {
        return;
    }
    let _ = fs::remove_file(run_path(id));
}
