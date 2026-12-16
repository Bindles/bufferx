//! File map: scan project folders, store relative paths, sizes and owners (PCs).
//!
//! Local map: `<config>/filemap.json`. Maps reported by agents:
//! `<config>/filemaps/<pc-id>.json`. No file contents are stored here.

use crate::discover;
use crate::store;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::UNIX_EPOCH;

pub const MAX_FILES_PER_ROOT: usize = 2500;
pub const MAX_TOTAL_FILES: usize = 10_000;
const MAX_DEPTH: usize = 10;

pub const SKIP_DIRS: &[&str] = &[
    ".git",
    "node_modules",
    "target",
    "dist",
    "build",
    ".next",
    ".nuxt",
    ".venv",
    "venv",
    "__pycache__",
    ".cache",
    ".turbo",
    ".parcel-cache",
    ".fbx",
    "profiles",
];

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct GitState {
    #[serde(default)]
    pub repo: bool,
    #[serde(default)]
    pub branch: String,
    #[serde(default)]
    pub commit: String,
    #[serde(default)]
    pub dirty: bool,
    #[serde(default)]
    pub state: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct RootInfo {
    pub pc: String,
    pub project: String,
    pub root: String,
    pub files: u64,
    pub bytes: u64,
    pub scanned: u64,
    pub truncated: bool,
    pub exists: bool,
    /// Project id from `.freebuff/project-id` when the scan saw one.
    #[serde(default)]
    pub project_id: String,
    /// Git branch, commit and dirty state for this copy, when it is a git repo.
    #[serde(default)]
    pub git: GitState,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct FileEntry {
    pub pc: String,
    pub project: String,
    pub root: String,
    pub rel: String,
    pub size: u64,
    pub modified: u64,
    #[serde(default)]
    pub ext: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct FileMap {
    pub version: u32,
    pub generated: u64,
    pub pc: String,
    pub roots: Vec<RootInfo>,
    pub files: Vec<FileEntry>,
}

#[derive(Serialize, Clone, Debug)]
pub struct SearchHit {
    pub pc: String,
    pub project: String,
    pub root: String,
    pub rel: String,
    pub size: u64,
    pub modified: u64,
    pub ext: String,
}

pub fn host_name() -> String {
    std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .unwrap_or_else(|_| {
            fs::read_to_string("/etc/hostname")
                .map(|s| s.trim().to_string())
                .unwrap_or_else(|_| "pc".to_string())
        })
}

/// Short stable id for this PC: host name, lower case, letters/digits/dash.
pub fn local_pc_id() -> String {
    let raw = host_name().to_lowercase();
    let mut out = String::new();
    let mut dash = false;
    for c in raw.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c);
            dash = false;
        } else if !dash && !out.is_empty() {
            out.push('-');
            dash = true;
        }
    }
    while out.ends_with('-') {
        out.pop();
    }
    if out.is_empty() {
        "pc".to_string()
    } else {
        out
    }
}

pub fn is_skipped_dir(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    SKIP_DIRS.iter().any(|s| *s == lower) || lower.starts_with(".fbx-")
}

fn norm_root(p: &str) -> String {
    #[cfg(windows)]
    {
        p.replace('\\', "/").trim_end_matches('/').to_lowercase()
    }
    #[cfg(unix)]
    {
        p.trim_end_matches('/').to_string()
    }
}

fn abs_root(raw: &str) -> Option<PathBuf> {
    let pb = PathBuf::from(raw);
    if pb.is_dir() {
        return Some(fs::canonicalize(&pb).unwrap_or(pb));
    }
    None
}

/// Canonical Windows paths start with `\\?\`; hide that from people and JSON.
pub fn clean_path(p: &Path) -> String {
    let s = p.display().to_string();
    if let Some(rest) = s.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{}", rest)
    } else if let Some(rest) = s.strip_prefix(r"\\?\") {
        rest.to_string()
    } else {
        s
    }
}

pub fn map_path() -> PathBuf {
    store::config_dir().join("filemap.json")
}

pub fn remote_dir() -> PathBuf {
    store::config_dir().join("filemaps")
}

pub fn load_local() -> FileMap {
    fs::read_to_string(map_path())
        .ok()
        .and_then(|t| serde_json::from_str::<FileMap>(&t).ok())
        .unwrap_or_default()
}

pub fn save_local(map: &FileMap) -> Result<(), String> {
    let path = map_path();
    if let Some(p) = path.parent() {
        fs::create_dir_all(p).map_err(|e| e.to_string())?;
    }
    let text = serde_json::to_string_pretty(map).map_err(|e| e.to_string())?;
    fs::write(&path, text).map_err(|e| e.to_string())
}

fn safe_pc_file(pc: &str) -> String {
    let mut out = String::new();
    for c in pc.chars() {
        if c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.' {
            out.push(c);
        } else {
            out.push('-');
        }
    }
    if out.is_empty() {
        "pc".to_string()
    } else {
        out
    }
}

/// Store a map from another PC (or this one). Uses filemap.json for the local PC.
pub fn save_pc_map(pc: &str, map: &FileMap) -> Result<(), String> {
    let local = local_pc_id();
    if pc == local {
        let mut copy = map.clone();
        copy.pc = local;
        return save_local(&copy);
    }
    let dir = remote_dir();
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let path = dir.join(format!("{}.json", safe_pc_file(pc)));
    let text = serde_json::to_string_pretty(map).map_err(|e| e.to_string())?;
    fs::write(path, text).map_err(|e| e.to_string())
}

/// Remove the saved file map of a remote PC (for example after revoke).
pub fn remove_remote_map(pc: &str) -> Result<(), String> {
    let path = remote_dir().join(format!("{}.json", safe_pc_file(pc)));
    if path.exists() {
        fs::remove_file(&path).map_err(|e| format!("cannot remove {}: {}", path.display(), e))?;
    }
    Ok(())
}

/// Local map plus every agent-reported map. Local wins on duplicate PC id.
/// PCs whose last file scan includes this project root.
pub fn pcs_with_root(root: &str) -> Vec<String> {
    let key = norm_root(root);
    let mut out: Vec<String> = Vec::new();
    for map in load_all() {
        if map.roots.iter().any(|r| norm_root(&r.root) == key) && !out.contains(&map.pc) {
            out.push(map.pc);
        }
    }
    out
}

pub fn load_all() -> Vec<FileMap> {
    let mut maps: Vec<FileMap> = Vec::new();
    let local = load_local();
    let local_id = if local.pc.is_empty() {
        local_pc_id()
    } else {
        local.pc.clone()
    };
    if !local.files.is_empty() || !local.roots.is_empty() {
        maps.push(local);
    }
    let mut extra: Vec<FileMap> = Vec::new();
    if let Ok(rd) = fs::read_dir(remote_dir()) {
        for e in rd.flatten() {
            if e.path().extension().and_then(|x| x.to_str()) != Some("json") {
                continue;
            }
            if let Ok(text) = fs::read_to_string(e.path()) {
                if let Ok(m) = serde_json::from_str::<FileMap>(&text) {
                    if m.pc != local_id {
                        extra.push(m);
                    }
                }
            }
        }
    }
    extra.sort_by(|a, b| a.pc.cmp(&b.pc));
    maps.extend(extra);
    maps
}

pub fn search(limit: usize, query: &str, pc: Option<&str>, project: Option<&str>) -> Vec<SearchHit> {
    let q = query.trim().to_lowercase();
    let pc = pc.map(str::to_string);
    let project = project.map(str::to_string);
    let mut hits: Vec<(u8, SearchHit)> = Vec::new();
    for map in load_all() {
        for f in map.files {
            if let Some(p) = &pc {
                if &f.pc != p {
                    continue;
                }
            }
            if let Some(p) = &project {
                if &f.project != p {
                    continue;
                }
            }
            if !q.is_empty() {
                let rel = f.rel.to_lowercase();
                let base = rel.rsplit('/').next().unwrap_or(&rel).to_string();
                let rank = if base == q {
                    0
                } else if base.starts_with(&q) {
                    1
                } else if base.contains(&q) {
                    2
                } else if rel.contains(&q) {
                    3
                } else if f.project.to_lowercase().contains(&q) {
                    4
                } else {
                    continue;
                };
                hits.push((
                    rank,
                    SearchHit {
                        pc: f.pc,
                        project: f.project,
                        root: f.root,
                        rel: f.rel,
                        size: f.size,
                        modified: f.modified,
                        ext: f.ext,
                    },
                ));
            } else {
                hits.push((
                    5,
                    SearchHit {
                        pc: f.pc,
                        project: f.project,
                        root: f.root,
                        rel: f.rel,
                        size: f.size,
                        modified: f.modified,
                        ext: f.ext,
                    },
                ));
            }
        }
    }
    hits.sort_by(|a, b| {
        a.0.cmp(&b.0)
            .then(a.1.project.to_lowercase().cmp(&b.1.project.to_lowercase()))
            .then(a.1.rel.cmp(&b.1.rel))
            .then(a.1.pc.cmp(&b.1.pc))
    });
    hits.truncate(limit);
    hits.into_iter().map(|(_, h)| h).collect()
}

/// Git state for one project folder. Reads the folder through the `git` CLI;
/// a folder without `.git` is `no git` and never runs a command.
pub fn git_state(path: &Path) -> GitState {
    if !path.join(".git").exists() {
        return GitState {
            state: "no git".to_string(),
            ..Default::default()
        };
    }
    let run = |args: &[&str]| -> Option<String> {
        let out = Command::new("git")
            .arg("-C")
            .arg(path)
            .args(args)
            .output()
            .ok()?;
        if !out.status.success() {
            return None;
        }
        Some(String::from_utf8_lossy(&out.stdout).trim().to_string())
    };
    let branch = run(&["rev-parse", "--abbrev-ref", "HEAD"]).unwrap_or_default();
    let commit = run(&["rev-parse", "--short", "HEAD"]).unwrap_or_default();
    let dirty = run(&["status", "--porcelain"])
        .map(|s| !s.is_empty())
        .unwrap_or(false);
    let state = if branch.is_empty() && commit.is_empty() {
        "git (no commits)".to_string()
    } else {
        let mut s = if branch.is_empty() || branch == "HEAD" {
            commit.clone()
        } else {
            format!("{} @ {}", branch, commit)
        };
        if dirty {
            s.push_str(" (dirty)");
        }
        s
    };
    GitState {
        repo: true,
        branch,
        commit,
        dirty,
        state,
    }
}

fn root_project_id(root: &str) -> String {
    fs::read_to_string(Path::new(root).join(".freebuff").join("project-id"))
        .map(|s| s.trim().to_string())
        .unwrap_or_default()
}

/// Count files and bytes in one folder using the same skip rules and caps as
/// the file map. Used by the copy inventory to match the disk.
pub fn measure_root(path: &str) -> (u64, u64, bool) {
    let mut files: Vec<FileEntry> = Vec::new();
    let mut truncated = false;
    walk(
        Path::new(path),
        "",
        0,
        "",
        "",
        path,
        &mut files,
        &mut truncated,
        MAX_TOTAL_FILES,
    );
    let bytes: u64 = files.iter().map(|f| f.size).sum();
    (files.len() as u64, bytes, truncated)
}

fn collect_roots(extra_roots: &[String]) -> (Vec<(String, String)>, Vec<String>) {
    let mut roots: Vec<(String, String)> = Vec::new();
    let mut errors: Vec<String> = Vec::new();
    let mut seen: Vec<String> = Vec::new();

    if extra_roots.is_empty() {
        let d = discover::run();
        for p in &d.projects {
            if !p.exists {
                continue;
            }
            let key = norm_root(&p.path);
            if seen.contains(&key) {
                continue;
            }
            if let Some(abs) = abs_root(&p.path) {
                seen.push(key);
                roots.push((
                    if p.name.is_empty() {
                        folder_name(&abs)
                    } else {
                        p.name.clone()
                    },
                    clean_path(&abs),
                ));
            }
        }
    }
    for raw in extra_roots {
        match abs_root(raw) {
            Some(abs) => {
                let clean = clean_path(&abs);
                let key = norm_root(&clean);
                if !seen.contains(&key) {
                    seen.push(key);
                    roots.push((folder_name(&abs), clean));
                }
            }
            None => errors.push(format!("not a folder: {}", raw)),
        }
    }
    if roots.is_empty() && extra_roots.is_empty() {
        if let Ok(cwd) = std::env::current_dir() {
            if let Some(abs) = abs_root(&cwd.display().to_string()) {
                roots.push((folder_name(&abs), abs.display().to_string()));
            }
        }
    }
    (roots, errors)
}

fn folder_name(p: &Path) -> String {
    p.file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| p.display().to_string())
}

/// Scan project roots for a PC. `extra_roots` adds folders; normal use passes none
/// and discovery finds the PC's projects. With no projects, scans the current folder.
pub fn scan_for_pc(pc: &str, extra_roots: &[String]) -> Result<FileMap, String> {
    let (roots, errors) = collect_roots(extra_roots);
    if !errors.is_empty() {
        return Err(errors.join("; "));
    }
    let now = store::now();
    let mut map = FileMap {
        version: 1,
        generated: now,
        pc: pc.to_string(),
        roots: Vec::new(),
        files: Vec::new(),
    };
    let mut total_hit = false;
    for (project, root) in roots {
        if map.files.len() >= MAX_TOTAL_FILES {
            map.roots.push(RootInfo {
                pc: pc.to_string(),
                project,
                root: root.clone(),
                files: 0,
                bytes: 0,
                scanned: 0,
                truncated: true,
                exists: true,
                project_id: root_project_id(&root),
                git: git_state(Path::new(&root)),
            });
            total_hit = true;
            continue;
        }
        let mut files: Vec<FileEntry> = Vec::new();
        let mut truncated = false;
        walk(
            Path::new(&root),
            "",
            0,
            pc,
            &project,
            &root,
            &mut files,
            &mut truncated,
            MAX_TOTAL_FILES.saturating_sub(map.files.len()),
        );
        let bytes: u64 = files.iter().map(|f| f.size).sum();
        let count = files.len() as u64;
        map.roots.push(RootInfo {
            pc: pc.to_string(),
            project,
            root: root.clone(),
            files: count,
            bytes,
            scanned: now,
            truncated: truncated || total_hit,
            exists: true,
            project_id: root_project_id(&root),
            git: git_state(Path::new(&root)),
        });
        map.files.extend(files);
        if map.files.len() >= MAX_TOTAL_FILES {
            total_hit = true;
        }
    }
    Ok(map)
}

pub fn scan_local(extra_roots: &[String]) -> Result<FileMap, String> {
    let map = scan_for_pc(&local_pc_id(), extra_roots)?;
    save_local(&map)?;
    Ok(map)
}

fn walk(
    dir: &Path,
    prefix: &str,
    depth: usize,
    pc: &str,
    project: &str,
    root: &str,
    out: &mut Vec<FileEntry>,
    truncated: &mut bool,
    cap: usize,
) {
    if depth > MAX_DEPTH || out.len() >= cap.min(MAX_FILES_PER_ROOT) {
        if depth > MAX_DEPTH || out.len() >= MAX_FILES_PER_ROOT {
            *truncated = true;
        }
        return;
    }
    let rd = match fs::read_dir(dir) {
        Ok(r) => r,
        Err(_) => return,
    };
    let mut entries: Vec<_> = rd.flatten().collect();
    entries.sort_by_key(|e| e.file_name().to_string_lossy().to_lowercase());
    for e in entries {
        if out.len() >= cap.min(MAX_FILES_PER_ROOT) {
            *truncated = true;
            break;
        }
        let ft = match e.file_type() {
            Ok(t) => t,
            Err(_) => continue,
        };
        if ft.is_symlink() {
            continue;
        }
        let name = e.file_name().to_string_lossy().to_string();
        let rel = if prefix.is_empty() {
            name.clone()
        } else {
            format!("{}/{}", prefix, name)
        };
        if ft.is_dir() {
            if is_skipped_dir(&name) {
                continue;
            }
            walk(&e.path(), &rel, depth + 1, pc, project, root, out, truncated, cap);
        } else if ft.is_file() {
            let meta = match e.metadata() {
                Ok(m) => m,
                Err(_) => continue,
            };
            let modified = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_secs())
                .unwrap_or(0);
            let ext = Path::new(&name)
                .extension()
                .and_then(|x| x.to_str())
                .map(|x| x.to_ascii_lowercase())
                .unwrap_or_default();
            out.push(FileEntry {
                pc: pc.to_string(),
                project: project.to_string(),
                root: root.to_string(),
                rel,
                size: meta.len(),
                modified,
                ext,
            });
        }
    }
}

/// Small summary used by API and CLI.
#[derive(Serialize, Clone, Debug, Default)]
pub struct MapSummary {
    pub generated: u64,
    pub maps: usize,
    pub pcs: Vec<String>,
    pub roots: Vec<RootInfo>,
    pub total_files: u64,
    pub total_bytes: u64,
    pub truncated_roots: u64,
    pub extensions: Vec<(String, u64)>,
}

pub fn summary() -> MapSummary {
    let maps = load_all();
    let mut pcs: Vec<String> = Vec::new();
    let mut roots: Vec<RootInfo> = Vec::new();
    let mut ext: BTreeMap<String, u64> = BTreeMap::new();
    let mut total_files = 0u64;
    let mut total_bytes = 0u64;
    let mut truncated_roots = 0u64;
    let mut generated = 0u64;
    for m in &maps {
        generated = generated.max(m.generated);
        if !m.pc.is_empty() && !pcs.contains(&m.pc) {
            pcs.push(m.pc.clone());
        }
        roots.extend(m.roots.clone());
        total_files += m.files.len() as u64;
        total_bytes += m.files.iter().map(|f| f.size).sum::<u64>();
        for f in &m.files {
            let key = if f.ext.is_empty() {
                "(none)".to_string()
            } else {
                f.ext.clone()
            };
            *ext.entry(key).or_insert(0) += 1;
        }
        truncated_roots += m.roots.iter().filter(|r| r.truncated).count() as u64;
    }
    let mut extensions: Vec<(String, u64)> = ext.into_iter().collect();
    extensions.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    extensions.truncate(10);
    MapSummary {
        generated,
        maps: maps.len(),
        pcs,
        roots,
        total_files,
        total_bytes,
        truncated_roots,
        extensions,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skips_noise_folders_and_finds_files() {
        let dir = std::env::temp_dir().join(format!("fbx-files-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("src")).unwrap();
        fs::create_dir_all(dir.join("node_modules/pkg")).unwrap();
        fs::write(dir.join("src/main.rs"), "fn main() {}").unwrap();
        fs::write(dir.join("node_modules/pkg/index.js"), "x").unwrap();
        let map = scan_for_pc("testpc", &[dir.display().to_string()]).unwrap();
        let rels: Vec<String> = map.files.iter().map(|f| f.rel.clone()).collect();
        assert!(rels.contains(&"src/main.rs".to_string()));
        assert!(!rels.iter().any(|r| r.contains("node_modules")));
        assert_eq!(map.roots.len(), 1);
        let _ = fs::remove_dir_all(&dir);
    }
}
