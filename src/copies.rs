//! Copy inventory: list every known copy of each project with its PC, path,
//! size, git state and whether it is the home copy or an archived copy.
//!
//! Local copies are measured from disk. Copies reported by other PCs come from
//! their file maps (`files::load_all`). A project has one home copy on its
//! `home_pc`; every other existing copy is marked archived.

use crate::discover::ProjectInfo;
use crate::files::{self, FileMap, GitState};
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct CopyInfo {
    pub pc: String,
    pub path: String,
    pub bytes: u64,
    pub files: u64,
    pub exists: bool,
    /// `home` or `archived`.
    pub role: String,
    pub home: bool,
    pub archived: bool,
    pub git: GitState,
    pub truncated: bool,
    pub scanned: Option<u64>,
    /// `disk` for a copy measured on this PC, `filemap` for a reported copy.
    pub source: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct ProjectCopies {
    pub project_id: String,
    pub name: String,
    pub path: String,
    pub home_pc: String,
    pub copies: Vec<CopyInfo>,
}

fn norm(s: &str) -> String {
    s.replace('\\', "/")
        .trim_end_matches('/')
        .to_ascii_lowercase()
}

fn same_pc(a: &str, b: &str) -> bool {
    let a = a.trim();
    let b = b.trim();
    !a.is_empty() && !b.is_empty() && a.eq_ignore_ascii_case(b)
}

/// Build the copy inventory for every discovered project.
pub fn inventory(projects: &[ProjectInfo], maps: &[FileMap], local_pc: &str) -> Vec<ProjectCopies> {
    let local = if local_pc.trim().is_empty() {
        files::local_pc_id()
    } else {
        local_pc.trim().to_string()
    };
    let now = crate::store::now();
    let mut out = Vec::new();
    for p in projects {
        let mut copies: Vec<CopyInfo> = Vec::new();
        let mut seen: Vec<(String, String)> = Vec::new();

        // The local project folder is the truth for this PC.
        let local_path = Path::new(&p.path);
        if p.exists && local_path.is_dir() {
            let (files_n, bytes, truncated) = files::measure_root(&p.path);
            let git = files::git_state(local_path);
            copies.push(CopyInfo {
                pc: local.clone(),
                path: p.path.clone(),
                bytes,
                files: files_n,
                exists: true,
                role: String::new(),
                home: false,
                archived: false,
                git,
                truncated,
                scanned: Some(now),
                source: "disk".to_string(),
            });
            seen.push((local.to_ascii_lowercase(), norm(&p.path)));
        }

        // Copies reported by this PC or other PCs through the file map.
        for map in maps {
            for root in &map.roots {
                if !root.exists {
                    continue;
                }
                let id_conflict = match (p.id.as_deref(), root.project_id.as_str()) {
                    (Some(a), b) if !a.is_empty() && !b.is_empty() => !a.eq_ignore_ascii_case(b),
                    _ => false,
                };
                if id_conflict {
                    continue;
                }
                let id_match = match (p.id.as_deref(), root.project_id.as_str()) {
                    (Some(a), b) if !a.is_empty() && !b.is_empty() => a.eq_ignore_ascii_case(b),
                    _ => false,
                };
                let path_match = norm(&root.root) == norm(&p.path);
                let name_match = !p.name.is_empty() && root.project.eq_ignore_ascii_case(&p.name);
                if !(id_match || path_match || name_match) {
                    continue;
                }
                let pc = if root.pc.trim().is_empty() {
                    map.pc.clone()
                } else {
                    root.pc.clone()
                };
                if pc.trim().is_empty() {
                    continue;
                }
                let key = (pc.to_ascii_lowercase(), norm(&root.root));
                if seen.contains(&key) {
                    continue;
                }
                seen.push(key);
                copies.push(CopyInfo {
                    pc,
                    path: root.root.clone(),
                    bytes: root.bytes,
                    files: root.files,
                    exists: root.exists,
                    role: String::new(),
                    home: false,
                    archived: false,
                    git: root.git.clone(),
                    truncated: root.truncated,
                    scanned: Some(root.scanned),
                    source: "filemap".to_string(),
                });
            }
        }

        mark_home(&mut copies, &p.home_pc, &p.path);
        copies.sort_by(|a, b| {
            b.home
                .cmp(&a.home)
                .then(a.pc.to_lowercase().cmp(&b.pc.to_lowercase()))
                .then(a.path.to_lowercase().cmp(&b.path.to_lowercase()))
        });
        out.push(ProjectCopies {
            project_id: p.id.clone().unwrap_or_default(),
            name: p.name.clone(),
            path: p.path.clone(),
            home_pc: p.home_pc.clone(),
            copies,
        });
    }
    out
}

/// Mark one copy on the home PC as home. Prefer the copy whose path matches
/// the project path; otherwise use the first copy on that PC. Every other copy
/// is archived.
fn mark_home(copies: &mut [CopyInfo], home_pc: &str, project_path: &str) {
    let mut home_idx: Option<usize> = None;
    if !home_pc.trim().is_empty() {
        for (i, c) in copies.iter().enumerate() {
            if same_pc(&c.pc, home_pc) {
                if home_idx.is_none() {
                    home_idx = Some(i);
                }
                if norm(&c.path) == norm(project_path) {
                    home_idx = Some(i);
                    break;
                }
            }
        }
    } else if !copies.is_empty() {
        home_idx = Some(0);
    }
    for (i, c) in copies.iter_mut().enumerate() {
        let is_home = home_idx == Some(i);
        c.home = is_home;
        c.archived = !is_home;
        c.role = if is_home { "home" } else { "archived" }.to_string();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::files::RootInfo;
    use std::fs;
    use std::process::Command;

    fn project(id: &str, name: &str, path: &str, home: &str, exists: bool) -> ProjectInfo {
        ProjectInfo {
            path: path.to_string(),
            name: name.to_string(),
            id: Some(id.to_string()),
            account_id: None,
            api_host: None,
            policy: "exclusive".to_string(),
            policy_file: false,
            policy_error: String::new(),
            allowed_accounts: Vec::new(),
            exists,
            git_remote: None,
            copies: Vec::new(),
            home_pc: home.to_string(),
            needs: Default::default(),
        }
    }

    fn root(pc: &str, project: &str, root: &str, files: u64, bytes: u64, id: &str) -> RootInfo {
        RootInfo {
            pc: pc.to_string(),
            project: project.to_string(),
            root: root.to_string(),
            files,
            bytes,
            scanned: 123,
            truncated: false,
            exists: true,
            project_id: id.to_string(),
            git: GitState {
                repo: true,
                branch: "main".to_string(),
                commit: "abc1234".to_string(),
                dirty: false,
                state: "main @ abc1234".to_string(),
            },
        }
    }

    #[test]
    fn inventory_matches_disk_and_git_state() {
        let dir = std::env::temp_dir().join(format!("fbx-copies-disk-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("src")).unwrap();
        fs::create_dir_all(dir.join("node_modules")).unwrap();
        fs::write(dir.join("src").join("main.rs"), "hello").unwrap();
        fs::write(dir.join("note.txt"), "abc").unwrap();
        fs::write(dir.join("node_modules").join("x.js"), "ignored").unwrap();

        let git_ok = Command::new("git")
            .arg("-C")
            .arg(&dir)
            .args(["init", "-q"])
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
            && Command::new("git")
                .arg("-C")
                .arg(&dir)
                .args(["config", "user.email", "test@example.com"])
                .status()
                .map(|s| s.success())
                .unwrap_or(false)
            && Command::new("git")
                .arg("-C")
                .arg(&dir)
                .args(["config", "user.name", "Tester"])
                .status()
                .map(|s| s.success())
                .unwrap_or(false)
            && Command::new("git")
                .arg("-C")
                .arg(&dir)
                .args(["add", "."])
                .status()
                .map(|s| s.success())
                .unwrap_or(false)
            && Command::new("git")
                .arg("-C")
                .arg(&dir)
                .args(["commit", "-q", "-m", "init"])
                .status()
                .map(|s| s.success())
                .unwrap_or(false);

        let path = dir.to_string_lossy().to_string();
        let p = project("p1", "demo", &path, "THISPC", true);
        let inv = inventory(&[p.clone()], &[], "thispc");
        assert_eq!(inv.len(), 1);
        let c = &inv[0].copies;
        assert_eq!(c.len(), 1, "one local copy");
        assert_eq!(c[0].pc, "thispc");
        assert_eq!(c[0].path, path);
        assert_eq!(c[0].files, 2, "node_modules is skipped");
        assert_eq!(c[0].bytes, 8);
        assert!(c[0].home);
        assert!(!c[0].archived);
        assert_eq!(c[0].role, "home");
        assert_eq!(c[0].source, "disk");
        if git_ok {
            assert!(c[0].git.repo);
            assert!(!c[0].git.commit.is_empty());
            assert!(!c[0].git.dirty);
            assert!(c[0].git.state.contains('@'));
            // A changed tracked file makes the copy dirty and changes its size.
            fs::write(dir.join("note.txt"), "abcd").unwrap();
            let inv2 = inventory(&[p], &[], "thispc");
            let c2 = &inv2[0].copies[0];
            assert_eq!(c2.bytes, 9);
            assert!(c2.git.dirty);
            assert!(c2.git.state.contains("(dirty)"));
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn inventory_marks_remote_copy_archived_and_dedups_local() {
        let dir = std::env::temp_dir().join(format!("fbx-copies-remote-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("a.txt"), "12345").unwrap();
        let path = dir.to_string_lossy().to_string();

        let p = project("p1", "demo", &path, "hubpc", true);
        let mut local_map = FileMap {
            version: 1,
            generated: 1,
            pc: "thispc".to_string(),
            roots: vec![root("thispc", "demo", &path, 99, 999, "p1")],
            files: Vec::new(),
        };
        let remote_map = FileMap {
            version: 1,
            generated: 2,
            pc: "hubpc".to_string(),
            roots: vec![
                root("hubpc", "demo", "D:/work/demo", 7, 700, "p1"),
                root("otherpc", "demo", "E:/work/demo", 3, 300, "p1"),
            ],
            files: Vec::new(),
        };
        // A copy from another project id must not match by name.
        local_map.roots[0].project_id = "p-other".to_string();
        let inv = inventory(&[p], &[remote_map, local_map], "thispc");
        let copies = &inv[0].copies;
        assert_eq!(copies.len(), 3, "local + two remote copies");
        assert_eq!(copies[0].pc, "hubpc");
        assert!(copies[0].home);
        assert_eq!(copies[0].role, "home");
        assert_eq!(copies[0].git.branch, "main");
        assert!(copies.iter().any(|c| c.pc == "thispc" && c.source == "disk"));
        assert!(copies
            .iter()
            .any(|c| c.pc == "otherpc" && c.archived && c.role == "archived"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn inventory_skips_missing_home_and_marks_remaining_archived() {
        let p = project("p1", "demo", "C:/missing/demo", "HUB", false);
        let mut map = FileMap {
            version: 1,
            generated: 1,
            pc: "laptop".to_string(),
            roots: vec![root("laptop", "demo", "C:/work/demo", 1, 10, "p1")],
            files: Vec::new(),
        };
        let inv = inventory(&[p], &[map.clone()], "laptop");
        assert_eq!(inv[0].copies.len(), 1);
        assert!(inv[0].copies[0].archived);
        assert_eq!(inv[0].copies[0].role, "archived");
        map.roots[0].exists = false;
        let inv2 = inventory(
            &[project("p1", "demo", "C:/missing/demo", "HUB", false)],
            &[map],
            "laptop",
        );
        assert!(inv2[0].copies.is_empty(), "missing copies are not listed");
    }
}
