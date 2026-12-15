//! Auto-discovery: read the machine, not the user.
//!
//! Reads the main Freebuff state, every profile state, project markers
//! (`.freebuff/project-id`, `.freebuff/fbx-policy.json`) and git remotes.
//! Writes a registry the panel can use. No tokens, no passwords.

use crate::lock;
use crate::needs;
use crate::policy;
use crate::proc;
use crate::store;
use crate::tools;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Serialize, Clone, Debug)]
pub struct Pc {
    pub name: String,
    pub os: String,
    pub arch: String,
    pub cpu: String,
    pub ram_gb: f64,
    pub user: String,
}

#[derive(Serialize, Clone, Debug)]
pub struct ProfileInfo {
    pub id: String,
    pub label: String,
    pub running: bool,
    pub pid: Option<u32>,
    pub port: Option<u16>,
    pub account_ids: Vec<String>,
}

#[derive(Serialize, Clone, Debug)]
pub struct AccountInfo {
    pub id: String,
    pub profiles: Vec<String>,
    pub projects: usize,
    pub exclusive: usize,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct ProjectInfo {
    pub path: String,
    pub name: String,
    pub id: Option<String>,
    pub account_id: Option<String>,
    pub api_host: Option<String>,
    pub policy: String,
    pub policy_file: bool,
    #[serde(default)]
    pub policy_error: String,
    pub allowed_accounts: Vec<String>,
    pub exists: bool,
    pub git_remote: Option<String>,
    pub copies: Vec<String>,
    /// PC that holds the live copy. Defaults to this PC for a local project.
    #[serde(default)]
    pub home_pc: String,
    /// Effective project needs from manifests and `.freebuff/fbx-needs.json`.
    #[serde(default)]
    pub needs: needs::NeedsInfo,
}

#[derive(Serialize, Clone, Debug)]
pub struct Discovery {
    pub version: u32,
    pub generated: u64,
    pub pc: Pc,
    /// Tool scan stored in the registry; refreshed when the machine or tools change.
    #[serde(default)]
    pub tools: tools::ToolScan,
    pub profiles: Vec<ProfileInfo>,
    pub accounts: Vec<AccountInfo>,
    pub projects: Vec<ProjectInfo>,
    pub warnings: Vec<String>,
}

pub fn run() -> Discovery {
    let mut warnings = Vec::new();
    let mut projects: BTreeMap<String, ProjectInfo> = BTreeMap::new();
    let pc_name = hostname();
    let old_home = load_home_pcs();
    let old_projects = load_registry_projects();

    match lock::main_state_path() {
        Ok(path) => {
            if path.exists() {
                read_state(&path, "main", &mut projects, &mut warnings);
            } else {
                warnings.push(format!("main state not found: {}", path.display()));
            }
        }
        Err(e) => warnings.push(format!("main state: {}", e)),
    }

    let mut profiles = Vec::new();
    for p in store::list().unwrap_or_default() {
        let state = store::state_file(&p.id);
        let account_ids = if state.exists() {
            read_state(&state, &p.id, &mut projects, &mut warnings)
        } else {
            Vec::new()
        };
        let rs = store::read_run(&p.id);
        let running = rs.as_ref().map(|r| proc::alive(r.pid)).unwrap_or(false);
        profiles.push(ProfileInfo {
            id: p.id.clone(),
            label: if p.label.is_empty() {
                p.id.clone()
            } else {
                p.label.clone()
            },
            running,
            pid: if running { rs.as_ref().map(|r| r.pid) } else { None },
            port: if running {
                rs.as_ref().and_then(|r| r.port)
            } else {
                None
            },
            account_ids,
        });
    }

    let mut project_list: Vec<ProjectInfo> = projects.into_values().collect();
    for p in &mut project_list {
        p.exists = Path::new(&p.path).exists();
        p.git_remote = git_remote(&p.path);

        let marker = Path::new(&p.path).join(".freebuff").join("project-id");
        if let Ok(text) = fs::read_to_string(&marker) {
            let text = text.trim();
            if !text.is_empty() {
                p.id = Some(text.to_string());
            }
        }

        p.home_pc = pick_home_pc(&old_home, p.id.as_deref(), &p.path, &pc_name);
    }
    merge_registry_projects(&mut project_list, &old_projects, &pc_name);

    // Scan common roots for project folders with `.freebuff/project-id` that
    // are not in any state yet, so a new folder is listed before any app opens it.
    let roots = common_roots();
    project_list.extend(scan_roots_for_projects(&roots, &project_list, &pc_name));

    // The policy file is the source of truth. Read it for every project after
    // the registry merge so a file always wins over the cached registry value.
    for p in &mut project_list {
        apply_policy_file(p, &mut warnings);
    }
    // Needs come from manifests plus the editable needs file for every project.
    for p in &mut project_list {
        apply_needs(p, &mut warnings);
    }
    project_list.sort_by(|a, b| {
        a.name
            .to_lowercase()
            .cmp(&b.name.to_lowercase())
            .then(a.path.cmp(&b.path))
    });

    let mut accounts: BTreeMap<String, AccountInfo> = BTreeMap::new();
    for p in &project_list {
        if let Some(id) = &p.account_id {
            let e = accounts.entry(id.clone()).or_insert_with(|| AccountInfo {
                id: id.clone(),
                profiles: Vec::new(),
                projects: 0,
                exclusive: 0,
            });
            e.projects += 1;
            if p.policy == "exclusive" {
                e.exclusive += 1;
            }
        }
    }
    for prof in &profiles {
        for id in &prof.account_ids {
            let e = accounts.entry(id.clone()).or_insert_with(|| AccountInfo {
                id: id.clone(),
                profiles: Vec::new(),
                projects: 0,
                exclusive: 0,
            });
            if !e.profiles.contains(&prof.id) {
                e.profiles.push(prof.id.clone());
            }
        }
    }

    let tool_scan = match tools::sync() {
        Ok((scan, _)) => scan,
        Err(e) => {
            warnings.push(format!("tool scan: {}", e));
            tools::load().unwrap_or_default()
        }
    };

    Discovery {
        version: 1,
        generated: store::now(),
        pc: Pc {
            name: pc_name,
            os: std::env::consts::OS.to_string(),
            arch: std::env::consts::ARCH.to_string(),
            cpu: cpu_name(),
            ram_gb: (ram_bytes() as f64 / (1024.0 * 1024.0 * 1024.0) * 10.0).round() / 10.0,
            user: username(),
        },
        tools: tool_scan,
        profiles,
        accounts: accounts.into_values().collect(),
        projects: project_list,
        warnings,
    }
}

#[derive(Serialize, Deserialize)]
struct AccountsFile {
    version: u32,
    accounts: Vec<AccountEntry>,
}

#[derive(Serialize, Deserialize, Clone)]
struct AccountEntry {
    id: String,
    #[serde(default)]
    email: String,
    #[serde(default)]
    label: String,
    #[serde(default)]
    profiles: Vec<String>,
    #[serde(default)]
    projects: usize,
}

/// Write the account map. Keeps an email or label that is already there.
pub fn save_accounts(d: &Discovery) -> Result<std::path::PathBuf, String> {
    let path = store::accounts_path();
    let mut old: BTreeMap<String, AccountEntry> = BTreeMap::new();
    if let Ok(text) = fs::read_to_string(&path) {
        if let Ok(file) = serde_json::from_str::<AccountsFile>(&text) {
            for a in file.accounts {
                old.insert(a.id.clone(), a);
            }
        }
    }
    let accounts = d
        .accounts
        .iter()
        .map(|a| {
            let prev = old.remove(&a.id);
            AccountEntry {
                id: a.id.clone(),
                email: prev.as_ref().map(|p| p.email.clone()).unwrap_or_default(),
                label: prev.as_ref().map(|p| p.label.clone()).unwrap_or_default(),
                profiles: a.profiles.clone(),
                projects: a.projects,
            }
        })
        .collect();
    let file = AccountsFile {
        version: 1,
        accounts,
    };
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let text = serde_json::to_string_pretty(&file).map_err(|e| e.to_string())?;
    fs::write(&path, text).map_err(|e| e.to_string())?;
    Ok(path)
}

pub fn save(d: &Discovery) -> Result<std::path::PathBuf, String> {
    let path = store::registry_path();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let text = serde_json::to_string_pretty(d).map_err(|e| e.to_string())?;
    fs::write(&path, text).map_err(|e| e.to_string())?;
    Ok(path)
}

fn read_state(
    path: &Path,
    source: &str,
    out: &mut BTreeMap<String, ProjectInfo>,
    warnings: &mut Vec<String>,
) -> Vec<String> {
    let mut ids = Vec::new();
    let text = match fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) => {
            warnings.push(format!("cannot read {}: {}", path.display(), e));
            return ids;
        }
    };
    let v: Value = match serde_json::from_str(&text) {
        Ok(v) => v,
        Err(e) => {
            warnings.push(format!("bad json in {}: {}", path.display(), e));
            return ids;
        }
    };
    let projects = match v.get("projects").and_then(|p| p.as_object()) {
        Some(p) => p,
        None => return ids,
    };
    for (key, rec) in projects {
        let name = rec
            .get("name")
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_string();
        let id = rec.get("id").and_then(|x| x.as_str()).map(String::from);
        let account = rec
            .get("accountId")
            .and_then(|x| x.as_str())
            .map(String::from);
        let api = rec.get("apiHost").and_then(|x| x.as_str()).map(String::from);
        let source_path = rec
            .get("sources")
            .and_then(|s| s.as_array())
            .and_then(|a| {
                a.iter()
                    .find_map(|x| x.get("localPath").and_then(|v| v.as_str()))
            })
            .map(String::from);
        if let Some(a) = &account {
            if !ids.contains(a) {
                ids.push(a.clone());
            }
        }
        let entry = out
            .entry(lock::norm(key))
            .or_insert_with(|| ProjectInfo {
                path: source_path.clone().unwrap_or_else(|| key.clone()),
                name: name.clone(),
                id: id.clone(),
                account_id: account.clone(),
                api_host: api.clone(),
                policy: "unknown".to_string(),
                policy_file: false,
                policy_error: String::new(),
                allowed_accounts: Vec::new(),
                exists: false,
                git_remote: None,
                copies: Vec::new(),
                home_pc: String::new(),
                needs: needs::NeedsInfo::default(),
            });
        if let Some(sp) = &source_path {
            if entry.path == *key {
                entry.path = sp.clone();
            }
        }
        if entry.name.is_empty() {
            entry.name = name;
        }
        if entry.id.is_none() {
            entry.id = id;
        }
        if entry.account_id.is_none() {
            entry.account_id = account;
        }
        if entry.api_host.is_none() {
            entry.api_host = api;
        }
        if !entry.copies.contains(&source.to_string()) {
            entry.copies.push(source.to_string());
        }
    }
    ids
}

/// Read the last registry's project records. Live state wins, but records that
/// exist only in the registry are kept so a missing state file cannot drop them.
fn load_registry_projects() -> Vec<ProjectInfo> {
    let text = match fs::read_to_string(store::registry_path()) {
        Ok(t) => t,
        Err(_) => return Vec::new(),
    };
    let v: Value = match serde_json::from_str(&text) {
        Ok(v) => v,
        Err(_) => return Vec::new(),
    };
    v.get("projects")
        .and_then(|x| x.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|p| serde_json::from_value::<ProjectInfo>(p.clone()).ok())
                .collect()
        })
        .unwrap_or_default()
}

fn same_project(a: &ProjectInfo, b: &ProjectInfo) -> bool {
    if let (Some(x), Some(y)) = (&a.id, &b.id) {
        if x == y {
            return true;
        }
    }
    lock::norm(&a.path) == lock::norm(&b.path)
}

/// Read one project's policy file over any cached registry value.
/// Without a file, the default D1 rule decides: locked = exclusive,
/// cleared = shared (see `policy::effective`).
/// Read detected needs and `.freebuff/fbx-needs.json` for a project.
fn apply_needs(p: &mut ProjectInfo, warnings: &mut Vec<String>) {
    let info = needs::inspect(&p.path);
    if !info.error.is_empty() {
        warnings.push(format!("needs file for {}: {}", p.name, info.error));
    }
    p.needs = info;
}

fn apply_policy_file(p: &mut ProjectInfo, warnings: &mut Vec<String>) {
    let policy_path = policy::file_path(&p.path);
    match policy::read_file(&policy_path) {
        Ok(file) => {
            let pol = policy::effective(
                file.as_ref(),
                p.account_id.as_deref(),
                p.api_host.as_deref(),
            );
            p.policy_file = file.is_some();
            p.policy = pol.policy.as_str().to_string();
            p.allowed_accounts = pol.allowed_accounts;
            p.policy_error.clear();
        }
        Err(e) => {
            p.policy_file = true;
            p.policy_error = e.clone();
            p.policy = "unknown".to_string();
            p.allowed_accounts.clear();
            warnings.push(format!("policy file for {}: {}", p.name, e));
        }
    }
}

const MAX_SCAN_DEPTH: usize = 3;
const MAX_SCAN_DIRS: usize = 5000;

/// Folders to scan for projects that are not in state yet. `FBX_SCAN_ROOTS`
/// overrides the defaults with a platform path list (one or more folders).
pub fn common_roots() -> Vec<PathBuf> {
    if let Ok(raw) = std::env::var("FBX_SCAN_ROOTS") {
        let roots: Vec<PathBuf> = std::env::split_paths(&raw)
            .filter(|p| !p.as_os_str().is_empty())
            .collect();
        if !roots.is_empty() {
            return roots;
        }
    }
    let home = std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from);
    let mut roots = Vec::new();
    if let Some(h) = home {
        roots.push(h.clone());
        for sub in [
            "Desktop",
            "Documents",
            "Downloads",
            "Projects",
            "projects",
            "Source",
            "source",
            "repos",
            "dev",
            "code",
            "work",
            "workspace",
        ] {
            let p = h.join(sub);
            if p.is_dir() {
                roots.push(p);
            }
        }
    }
    roots
}

fn skip_scan_dir(name: &str) -> bool {
    if name.starts_with('.') {
        return true;
    }
    matches!(
        name.to_ascii_lowercase().as_str(),
        "node_modules"
            | "target"
            | "profiles"
            | "appdata"
            | "$recycle.bin"
            | "windows"
            | "program files"
            | "program files (x86)"
            | "programdata"
            | "system volume information"
            | "dist"
            | "build"
            | "vendor"
    )
}

fn read_project_marker(dir: &Path) -> Option<String> {
    let marker = dir.join(".freebuff").join("project-id");
    let text = fs::read_to_string(marker).ok()?;
    let text = text.trim();
    if text.is_empty() {
        None
    } else {
        Some(text.to_string())
    }
}

struct ScanState<'a> {
    existing_paths: BTreeSet<String>,
    existing_ids: BTreeSet<String>,
    seen: BTreeSet<String>,
    found: Vec<ProjectInfo>,
    pc: &'a str,
    visited: usize,
}

/// Find project folders under `roots` that have `.freebuff/project-id` and
/// are not in `existing` (by project id or normalized path).
pub fn scan_roots_for_projects(
    roots: &[PathBuf],
    existing: &[ProjectInfo],
    pc: &str,
) -> Vec<ProjectInfo> {
    let mut state = ScanState {
        existing_paths: existing.iter().map(|p| lock::norm(&p.path)).collect(),
        existing_ids: existing.iter().filter_map(|p| p.id.clone()).collect(),
        seen: BTreeSet::new(),
        found: Vec::new(),
        pc,
        visited: 0,
    };
    for root in roots {
        if root.is_dir() {
            scan_dir(root, 0, &mut state);
        }
    }
    state.found
}

fn scan_dir(dir: &Path, depth: usize, state: &mut ScanState) {
    if state.visited >= MAX_SCAN_DIRS {
        return;
    }
    state.visited += 1;
    let path_key = lock::norm(&dir.to_string_lossy());

    if let Some(id) = read_project_marker(dir) {
        if !state.existing_paths.contains(&path_key)
            && !state.existing_ids.contains(&id)
            && !state.seen.contains(&path_key)
        {
            state.seen.insert(path_key.clone());
            let path = dir.to_string_lossy().to_string();
            let name = dir
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("project")
                .to_string();
            state.found.push(ProjectInfo {
                path: path.clone(),
                name,
                id: Some(id.clone()),
                account_id: None,
                api_host: None,
                policy: "unknown".to_string(),
                policy_file: false,
                policy_error: String::new(),
                allowed_accounts: Vec::new(),
                exists: true,
                git_remote: git_remote(&path),
                copies: Vec::new(),
                home_pc: state.pc.to_string(),
                needs: needs::NeedsInfo::default(),
            });
        }
        // A project folder is the end of this branch; do not walk its files.
        return;
    }
    if depth >= MAX_SCAN_DEPTH {
        return;
    }
    let mut entries: Vec<PathBuf> = match fs::read_dir(dir) {
        Ok(rd) => rd
            .filter_map(|e| e.ok())
            .filter_map(|e| {
                let ft = e.file_type().ok()?;
                if !ft.is_dir() || ft.is_symlink() {
                    return None;
                }
                let name = e.file_name();
                let name = name.to_string_lossy();
                if skip_scan_dir(&name) {
                    return None;
                }
                Some(e.path())
            })
            .collect(),
        Err(_) => return,
    };
    entries.sort();
    for entry in entries {
        if state.visited >= MAX_SCAN_DIRS {
            break;
        }
        scan_dir(&entry, depth + 1, state);
    }
}

fn merge_registry_projects(live: &mut Vec<ProjectInfo>, old: &[ProjectInfo], pc: &str) {
    for rec in old {
        if let Some(cur) = live.iter_mut().find(|p| same_project(p, rec)) {
            if cur.home_pc.is_empty() && !rec.home_pc.is_empty() {
                cur.home_pc = rec.home_pc.clone();
            }
            for c in &rec.copies {
                if !cur.copies.contains(c) {
                    cur.copies.push(c.clone());
                }
            }
        } else {
            let mut added = rec.clone();
            added.exists = Path::new(&added.path).exists();
            if added.home_pc.is_empty() {
                added.home_pc = pc.to_string();
            }
            live.push(added);
        }
    }
}

/// Read `home_pc` values from the last registry so a later rerun does not
/// overwrite a home PC chosen for a project.
fn load_home_pcs() -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    let text = match fs::read_to_string(store::registry_path()) {
        Ok(t) => t,
        Err(_) => return out,
    };
    let v: Value = match serde_json::from_str(&text) {
        Ok(v) => v,
        Err(_) => return out,
    };
    if let Some(arr) = v.get("projects").and_then(|x| x.as_array()) {
        for p in arr {
            let home = p
                .get("home_pc")
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .trim();
            if home.is_empty() {
                continue;
            }
            if let Some(id) = p.get("id").and_then(|x| x.as_str()) {
                out.insert(format!("id:{}", id), home.to_string());
            }
            if let Some(path) = p.get("path").and_then(|x| x.as_str()) {
                out.insert(format!("path:{}", lock::norm(path)), home.to_string());
            }
        }
    }
    out
}

fn pick_home_pc(old: &BTreeMap<String, String>, id: Option<&str>, path: &str, pc: &str) -> String {
    if let Some(id) = id {
        if let Some(home) = old.get(&format!("id:{}", id)) {
            return home.clone();
        }
    }
    if let Some(home) = old.get(&format!("path:{}", lock::norm(path))) {
        return home.clone();
    }
    pc.to_string()
}

fn git_remote(path: &str) -> Option<String> {
    let cfg = Path::new(path).join(".git").join("config");
    let text = fs::read_to_string(cfg).ok()?;
    let mut in_origin = false;
    for line in text.lines() {
        let t = line.trim();
        if t.starts_with('[') {
            in_origin = t.eq_ignore_ascii_case("[remote \"origin\"]");
        } else if in_origin {
            if let Some(url) = t.strip_prefix("url =") {
                return Some(sanitize_remote(url.trim()));
            }
        }
    }
    None
}

/// Drop userinfo from a remote URL so a token can never reach the registry.
fn sanitize_remote(url: &str) -> String {
    if let Some((scheme, rest)) = url.split_once("://") {
        if let Some(at) = rest.find('@') {
            let slash = rest.find('/').unwrap_or(rest.len());
            if at < slash {
                return format!("{}://{}", scheme, &rest[at + 1..]);
            }
        }
    }
    url.to_string()
}

fn hostname() -> String {
    std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .unwrap_or_else(|_| {
            fs::read_to_string("/etc/hostname")
                .map(|s| s.trim().to_string())
                .unwrap_or_default()
        })
}

fn username() -> String {
    std::env::var("USERNAME")
        .or_else(|_| std::env::var("USER"))
        .unwrap_or_default()
}

#[cfg(windows)]
fn ram_bytes() -> u64 {
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    unsafe {
        let mut m: MEMORYSTATUSEX = std::mem::zeroed();
        m.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
        if GlobalMemoryStatusEx(&mut m) != 0 {
            m.ullTotalPhys
        } else {
            0
        }
    }
}

#[cfg(unix)]
fn ram_bytes() -> u64 {
    if let Ok(text) = fs::read_to_string("/proc/meminfo") {
        for line in text.lines() {
            if let Some(rest) = line.strip_prefix("MemTotal:") {
                let kb: u64 = rest
                    .split_whitespace()
                    .next()
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(0);
                return kb.saturating_mul(1024);
            }
        }
    }
    0
}

#[cfg(windows)]
fn cpu_name() -> String {
    use windows_sys::Win32::System::Registry::{RegGetValueW, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ};

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    let sub = wide("HARDWARE\\DESCRIPTION\\System\\CentralProcessor\\0");
    let val = wide("ProcessorNameString");
    let mut buf = [0u16; 256];
    let mut len = (buf.len() * 2) as u32;
    let rc = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            sub.as_ptr(),
            val.as_ptr(),
            RRF_RT_REG_SZ,
            std::ptr::null_mut(),
            buf.as_mut_ptr() as *mut _,
            &mut len,
        )
    };
    if rc == 0 {
        let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        String::from_utf16_lossy(&buf[..end])
    } else {
        std::env::var("PROCESSOR_IDENTIFIER").unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::{
        apply_needs, apply_policy_file, merge_registry_projects, pick_home_pc, sanitize_remote,
        scan_roots_for_projects, ProjectInfo,
    };
    use crate::policy::{self, Kind, Policy};
    use std::collections::BTreeMap;
    use std::fs;

    #[test]
    fn strips_userinfo() {
        assert_eq!(
            sanitize_remote("https://user:token@github.com/a/b.git"),
            "https://github.com/a/b.git"
        );
        assert_eq!(
            sanitize_remote("git@github.com:a/b.git"),
            "git@github.com:a/b.git"
        );
    }

    #[test]
    fn home_pc_is_kept_and_defaults_to_this_pc() {
        let mut old = BTreeMap::new();
        old.insert("id:p1".to_string(), "HUB".to_string());
        old.insert("path:c:/work/a".to_string(), "OLD".to_string());
        assert_eq!(pick_home_pc(&old, Some("p1"), "C:/work/b", "THIS"), "HUB");
        assert_eq!(pick_home_pc(&old, None, "c:/work/a", "THIS"), "OLD");
        assert_eq!(pick_home_pc(&old, Some("p2"), "C:/work/c", "THIS"), "THIS");
    }

    fn rec(id: &str, path: &str, home: &str, copies: &[&str]) -> ProjectInfo {
        ProjectInfo {
            path: path.into(),
            name: id.into(),
            id: Some(id.into()),
            account_id: None,
            api_host: None,
            policy: "exclusive".into(),
            policy_file: false,
            policy_error: String::new(),
            allowed_accounts: Vec::new(),
            exists: false,
            git_remote: None,
            copies: copies.iter().map(|s| s.to_string()).collect(),
            home_pc: home.into(),
            needs: Default::default(),
        }
    }

    #[test]
    fn apply_needs_reads_manifest_and_file_and_reports_error() {
        let dir = std::env::temp_dir().join(format!(
            "fbx-discover-needs-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join(".freebuff")).unwrap();
        fs::write(dir.join("package.json"), "{}").unwrap();
        fs::write(
            dir.join(".freebuff").join("fbx-needs.json"),
            r#"{"tools":["ffmpeg"],"gpu":true,"notes":"music"}"#,
        )
        .unwrap();
        let path = dir.to_string_lossy().to_string();
        let mut p = rec("p1", &path, "THIS", &[]);
        let mut warnings = Vec::new();
        apply_needs(&mut p, &mut warnings);
        assert_eq!(p.needs.tools, vec!["ffmpeg", "node"]);
        assert!(p.needs.gpu);
        assert_eq!(p.needs.notes, "music");
        assert!(warnings.is_empty());

        fs::write(dir.join(".freebuff").join("fbx-needs.json"), "{bad").unwrap();
        apply_needs(&mut p, &mut warnings);
        assert!(!p.needs.error.is_empty());
        assert_eq!(p.needs.tools, vec!["node"]);
        assert_eq!(warnings.len(), 1);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn merge_keeps_registry_only_projects_and_home_pc() {
        let mut live = vec![rec("p1", "C:/work/a", "", &["main"])];
        let old = vec![
            rec("p1", "C:/work/a", "HUB", &["main", "profile-x"]),
            rec("p2", "C:/work/missing", "HUB", &["archive"]),
        ];
        merge_registry_projects(&mut live, &old, "THIS");
        assert_eq!(live.len(), 2);
        assert_eq!(live[0].home_pc, "HUB");
        assert_eq!(live[0].copies, vec!["main", "profile-x"]);
        let p2 = live.iter().find(|p| p.id.as_deref() == Some("p2")).unwrap();
        assert_eq!(p2.home_pc, "HUB");
        assert!(!p2.exists);
        assert_eq!(p2.copies, vec!["archive"]);
    }

    #[test]
    fn scan_lists_new_project_folders_and_skips_known_ones() {
        let dir = std::env::temp_dir().join(format!("fbx-discover-scan-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let root = dir.join("root");
        let known = root.join("known");
        let new_proj = root.join("newproj");
        let nested = root.join("group").join("deep");
        let dup = root.join("group2").join("dup");
        let no_marker = root.join("plain");
        for p in [&known, &new_proj, &nested, &dup, &no_marker] {
            fs::create_dir_all(p.join(".freebuff")).unwrap();
        }
        fs::write(known.join(".freebuff").join("project-id"), "id-known").unwrap();
        fs::write(new_proj.join(".freebuff").join("project-id"), "id-new\n").unwrap();
        fs::write(nested.join(".freebuff").join("project-id"), "id-deep").unwrap();
        fs::write(dup.join(".freebuff").join("project-id"), "id-dup").unwrap();
        let existing = vec![
            rec("id-known", &known.to_string_lossy(), "THIS", &["main"]),
            rec("id-dup", "C:/somewhere/else", "THIS", &["main"]),
        ];
        let found = scan_roots_for_projects(&[root.clone()], &existing, "THIS");
        let ids: Vec<&str> = found.iter().filter_map(|p| p.id.as_deref()).collect();
        assert_eq!(ids, vec!["id-deep", "id-new"]);
        let first = found.iter().find(|p| p.id.as_deref() == Some("id-new")).unwrap();
        assert_eq!(first.name, "newproj");
        assert_eq!(first.home_pc, "THIS");
        assert!(first.exists);
        assert!(first.copies.is_empty());
        assert_eq!(first.policy, "unknown");
        assert!(!found.iter().any(|p| p.path.contains("plain")));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn policy_file_wins_over_cached_registry_value() {
        let dir = std::env::temp_dir().join(format!("fbx-discover-policy-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.to_string_lossy().to_string();
        policy::save(
            &path,
            &Policy {
                project_id: Some("p1".into()),
                policy: Kind::Shared,
                allowed_accounts: vec!["acct-a".into()],
                updated_at: 1,
                updated_by: "test".into(),
            },
        )
        .unwrap();
        let mut p = rec("p1", &path, "THIS", &[]);
        assert_eq!(p.policy, "exclusive");
        let mut warnings = Vec::new();
        apply_policy_file(&mut p, &mut warnings);
        assert_eq!(p.policy, "shared");
        assert_eq!(p.allowed_accounts, vec!["acct-a".to_string()]);
        assert!(p.policy_error.is_empty());
        assert!(warnings.is_empty());

        fs::write(dir.join(".freebuff").join("fbx-policy.json"), "{bad").unwrap();
        apply_policy_file(&mut p, &mut warnings);
        assert_eq!(p.policy, "unknown");
        assert!(!p.policy_error.is_empty());
        assert_eq!(warnings.len(), 1);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn default_policy_follows_lock_d1() {
        let mut warnings = Vec::new();

        // Locked project, no policy file: exclusive for the locked account.
        let mut locked = rec("p1", "C:/missing/locked", "THIS", &[]);
        locked.account_id = Some("acct-a".into());
        apply_policy_file(&mut locked, &mut warnings);
        assert_eq!(locked.policy, "exclusive");
        assert!(!locked.policy_file);
        assert_eq!(locked.allowed_accounts, vec!["acct-a".to_string()]);

        // Cleared project, no policy file: shared.
        let mut cleared = rec("p2", "C:/missing/cleared", "THIS", &[]);
        cleared.policy = "exclusive".into();
        apply_policy_file(&mut cleared, &mut warnings);
        assert_eq!(cleared.policy, "shared");
        assert!(!cleared.policy_file);
        assert!(cleared.allowed_accounts.is_empty());
        assert!(warnings.is_empty());
    }
}

#[cfg(unix)]
fn cpu_name() -> String {
    if let Ok(text) = fs::read_to_string("/proc/cpuinfo") {
        for line in text.lines() {
            if let Some(rest) = line.strip_prefix("model name") {
                if let Some((_, v)) = rest.split_once(':') {
                    return v.trim().to_string();
                }
            }
        }
    }
    std::env::var("PROCESSOR_IDENTIFIER").unwrap_or_default()
}
