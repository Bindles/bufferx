//! Git transfer mode: send repository history as a git bundle and sync the
//! working tree (modified, deleted and untracked project files) with excludes.
//!
//! Both sides are local paths for now. PC-to-PC transport comes later (T097).
//! The default action is a dry-run plan; `apply` creates the bundle, prepares
//! or fast-forwards the target repo, syncs only the source's dirty paths and
//! verifies that the target has the same commit and the same dirty files.
//! Caches (`files::SKIP_DIRS`), profiles, logs and secret files are excluded
//! from the working-tree sync.

use crate::{files, jobs, store};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

pub const METHOD: &str = "git-bundle+tree";
const MAX_LISTED_EXCLUDED: usize = 50;
const MAX_LISTED_PROTECTED: usize = 5;

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct DirtyFile {
    pub path: String,
    /// `untracked`, `modified` or `deleted`.
    pub kind: String,
    pub bytes: u64,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct GitTransferPlan {
    pub project: String,
    pub source: String,
    pub target: String,
    pub method: String,
    pub branch: String,
    pub commit: String,
    /// `new`, `empty`, `repo-same`, `repo-behind` or `blocked`.
    pub target_state: String,
    pub target_commit: String,
    pub dirty_files: Vec<DirtyFile>,
    pub excluded_skipped: Vec<String>,
    pub excluded_count: usize,
    pub excludes: Vec<String>,
    pub blockers: Vec<String>,
    pub warnings: Vec<String>,
    pub ready: bool,
    pub confirm_required: bool,
    pub generated_at: u64,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct GitTransferReport {
    pub plan: GitTransferPlan,
    pub applied: bool,
    pub verified: bool,
    pub head_match: bool,
    pub dirty_match: bool,
    pub fsck_ok: bool,
    pub bundle_ok: bool,
    pub copied_files: usize,
    pub deleted_files: usize,
    pub target_commit: String,
    pub dirty_files_checked: usize,
    pub message: String,
    pub finished_at: u64,
}

#[derive(Clone, Debug, PartialEq)]
enum DirtySig {
    Deleted,
    File { size: u64, hash: u64 },
}

struct SourceInfo {
    dirty: Vec<DirtyFile>,
    excluded_skipped: Vec<String>,
    excluded_count: usize,
    protected_dirty: Vec<String>,
    blockers: Vec<String>,
}

struct TempWork {
    path: PathBuf,
}

static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);

impl TempWork {
    fn new() -> Result<Self, String> {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "fbx-git-transfer-{}-{}-{}",
            std::process::id(),
            nanos,
            seq
        ));
        fs::create_dir_all(&path)
            .map_err(|e| format!("cannot create temp folder {}: {}", path.display(), e))?;
        Ok(Self { path })
    }
}

impl Drop for TempWork {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

/// Exact names and patterns the working-tree sync keeps off the target.
pub fn default_excludes() -> Vec<String> {
    let mut out: Vec<String> = files::SKIP_DIRS.iter().map(|s| s.to_string()).collect();
    for extra in [
        ".fbx-*",
        ".env*",
        "secrets.*",
        "*.pem",
        "*.key",
        "*.pfx",
        "*.p12",
        "id_rsa",
        "id_ed25519",
        ".npmrc",
        ".pypirc",
        ".git-credentials",
        "*.log",
        "panel_token",
        "panel-link.txt",
        "join-link.txt",
        "join-long-link.txt",
    ] {
        if !out.iter().any(|s| s == extra) {
            out.push(extra.to_string());
        }
    }
    for extra in crate::transfer_source::protected_excludes() {
        if !out.iter().any(|s| *s == extra) {
            out.push(extra);
        }
    }
    out
}

fn protected_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    jobs::is_secret_file(name)
        || lower.ends_with(".log")
        || matches!(
            lower.as_str(),
            "panel_token" | "panel-link.txt" | "join-link.txt" | "join-long-link.txt"
        )
}

fn path_excluded(rel: &str) -> bool {
    if rel.is_empty() {
        return true;
    }
    if crate::transfer_source::excluded_reason(rel).is_some() {
        return true;
    }
    let parts: Vec<&str> = rel.split('/').collect();
    if parts.len() > 1 {
        for part in &parts[..parts.len() - 1] {
            if files::is_skipped_dir(part) {
                return true;
            }
        }
    }
    let Some(name) = parts.last() else {
        return true;
    };
    files::is_skipped_dir(name) || protected_name(name)
}

fn safe_rel(rel: &str) -> Option<PathBuf> {
    if rel.is_empty() || rel.starts_with('/') || rel.contains('\\') || rel.contains(':') {
        return None;
    }
    let mut out = PathBuf::new();
    for part in rel.split('/') {
        if part.is_empty() || part == "." || part == ".." {
            return None;
        }
        out.push(part);
    }
    Some(out)
}

fn safe_join(root: &Path, rel: &str) -> Option<PathBuf> {
    Some(root.join(safe_rel(rel)?))
}

fn norm_cmp(p: &Path) -> String {
    let s = p
        .to_string_lossy()
        .replace('\\', "/")
        .trim_end_matches('/')
        .to_string();
    if cfg!(windows) {
        s.to_ascii_lowercase()
    } else {
        s
    }
}

fn canonical_or_absolute(p: &Path) -> PathBuf {
    if let Ok(c) = fs::canonicalize(p) {
        return c;
    }
    let abs = if p.is_absolute() {
        p.to_path_buf()
    } else {
        std::env::current_dir()
            .unwrap_or_else(|_| PathBuf::from("."))
            .join(p)
    };
    let mut base = abs.clone();
    let mut tail: Vec<std::ffi::OsString> = Vec::new();
    while !base.exists() {
        let Some(name) = base.file_name().map(|s| s.to_os_string()) else {
            break;
        };
        tail.push(name);
        let Some(parent) = base.parent().map(|s| s.to_path_buf()) else {
            break;
        };
        base = parent;
    }
    let mut out = fs::canonicalize(&base).unwrap_or(base);
    for part in tail.into_iter().rev() {
        out.push(part);
    }
    out
}

fn short(commit: &str) -> String {
    commit.chars().take(8).collect()
}

fn run_git(dir: Option<&Path>, args: &[&str]) -> Result<Output, String> {
    let mut cmd = Command::new("git");
    if let Some(d) = dir {
        cmd.arg("-C").arg(d);
    }
    cmd.args(args).output().map_err(|e| {
        format!(
            "cannot run git {} (is Git installed and on PATH?): {}",
            args.join(" "),
            e
        )
    })
}

fn git_ok(dir: Option<&Path>, args: &[&str]) -> Result<String, String> {
    let out = run_git(dir, args)?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
        let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
        let msg = if !stderr.is_empty() { stderr } else { stdout };
        return Err(format!("git {} failed: {}", args.join(" "), msg));
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

fn rev_parse(dir: &Path, rev: &str) -> Result<String, String> {
    git_ok(Some(dir), &["rev-parse", rev])
}

fn status_entries(root: &Path) -> Result<Vec<(String, String)>, String> {
    let out = run_git(
        Some(root),
        &[
            "status",
            "--porcelain=v1",
            "-z",
            "--untracked-files=all",
            "--no-renames",
        ],
    )?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        return Err(format!("git status failed in {}: {}", root.display(), err));
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let mut entries = Vec::new();
    for chunk in text.split('\0') {
        if chunk.is_empty() {
            continue;
        }
        if chunk.len() < 4 || chunk.as_bytes()[2] != b' ' {
            return Err(format!("unexpected git status line: {}", chunk));
        }
        let code = chunk[..2].to_string();
        let path = chunk[3..].to_string();
        entries.push((code, path));
    }
    Ok(entries)
}

fn git_is_ancestor(repo: &Path, ancestor: &str, descendant: &str) -> Result<bool, String> {
    let out = run_git(
        Some(repo),
        &["merge-base", "--is-ancestor", ancestor, descendant],
    )?;
    // Exit 1 means "not an ancestor". A missing target commit also lands here
    // (for example an unrelated repo), which is a diverging target for us.
    Ok(out.status.success())
}

fn head_protected_paths(root: &Path) -> Vec<String> {
    let Ok(out) = run_git(Some(root), &["ls-tree", "-r", "--name-only", "-z", "HEAD"]) else {
        return Vec::new();
    };
    if !out.status.success() {
        return Vec::new();
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let mut out_paths = Vec::new();
    for p in text.split('\0') {
        if !p.is_empty() && path_excluded(p) {
            out_paths.push(p.to_string());
        }
    }
    out_paths
}

fn fnv1a(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf29ce484222325;
    for b in bytes {
        hash ^= *b as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

fn dirty_sigs(root: &Path) -> Result<BTreeMap<String, DirtySig>, String> {
    let entries = status_entries(root)?;
    let mut out = BTreeMap::new();
    for (_, rel) in entries {
        if path_excluded(&rel) {
            continue;
        }
        if safe_rel(&rel).is_none() {
            return Err(format!("unsafe git path: {}", rel));
        }
        let full = safe_join(root, &rel).ok_or_else(|| format!("unsafe git path: {}", rel))?;
        let sig = match fs::symlink_metadata(&full) {
            Ok(meta) if meta.file_type().is_symlink() => {
                return Err(format!(
                    "dirty symlink is not supported in Git transfer: {}",
                    rel
                ));
            }
            Ok(meta) if meta.is_file() => {
                let data = fs::read(&full)
                    .map_err(|e| format!("cannot read {} in {}: {}", rel, root.display(), e))?;
                DirtySig::File {
                    size: data.len() as u64,
                    hash: fnv1a(&data),
                }
            }
            Ok(_) => {
                return Err(format!(
                    "dirty path is not a regular file (submodule or folder): {}",
                    rel
                ));
            }
            Err(_) => DirtySig::Deleted,
        };
        out.insert(rel, sig);
    }
    Ok(out)
}

fn scan_source(root: &Path) -> Result<SourceInfo, String> {
    let entries = status_entries(root)?;
    let mut info = SourceInfo {
        dirty: Vec::new(),
        excluded_skipped: Vec::new(),
        excluded_count: 0,
        protected_dirty: Vec::new(),
        blockers: Vec::new(),
    };
    for (code, rel) in entries {
        if safe_rel(&rel).is_none() {
            info.blockers
                .push(format!("unsafe git path in source status: {}", rel));
            continue;
        }
        let untracked = code == "??";
        if path_excluded(&rel) {
            if untracked {
                info.excluded_count += 1;
                if info.excluded_skipped.len() < MAX_LISTED_EXCLUDED {
                    info.excluded_skipped.push(rel);
                }
            } else {
                info.protected_dirty.push(rel);
            }
            continue;
        }
        let full = root.join(safe_rel(&rel).unwrap_or_default());
        let meta = fs::symlink_metadata(&full).ok();
        if let Some(m) = &meta {
            if m.file_type().is_symlink() {
                info.blockers.push(format!(
                    "dirty symlink is not supported in Git transfer: {}; replace it with a file first.",
                    rel
                ));
                continue;
            }
            if m.is_dir() {
                info.blockers.push(format!(
                    "dirty path is a folder or submodule, not a file: {}; commit or revert it first.",
                    rel
                ));
                continue;
            }
        }
        let (kind, bytes) = if untracked {
            match &meta {
                Some(m) if m.is_file() => ("untracked", m.len()),
                _ => {
                    info.blockers.push(format!(
                        "untracked path is not a regular file: {}",
                        rel
                    ));
                    continue;
                }
            }
        } else {
            match &meta {
                Some(m) if m.is_file() => ("modified", m.len()),
                Some(_) => {
                    info.blockers.push(format!(
                        "tracked dirty path is not a regular file: {}",
                        rel
                    ));
                    continue;
                }
                None => ("deleted", 0),
            }
        };
        info.dirty.push(DirtyFile {
            path: rel,
            kind: kind.to_string(),
            bytes,
        });
    }
    info.dirty.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(info)
}

fn inspect_target(
    source: &Path,
    target: &Path,
    source_commit: &str,
) -> Result<(String, String, Vec<String>), String> {
    let mut blockers = Vec::new();
    if !target.exists() {
        return Ok(("new".to_string(), String::new(), blockers));
    }
    if !target.is_dir() {
        blockers.push(format!(
            "target path exists and is not a folder: {}",
            target.display()
        ));
        return Ok(("blocked".to_string(), String::new(), blockers));
    }
    if target.join(".git").exists() {
        if let Err(e) = git_ok(Some(target), &["rev-parse", "--is-inside-work-tree"]) {
            blockers.push(format!(
                "target .git is not a valid git repository: {}",
                e
            ));
            return Ok(("blocked".to_string(), String::new(), blockers));
        }
        let dirty = status_entries(target)?;
        if !dirty.is_empty() {
            let sample: Vec<String> = dirty
                .iter()
                .take(5)
                .map(|(_, p)| p.clone())
                .collect();
            let extra = if dirty.len() > sample.len() {
                format!(" and {} more", dirty.len() - sample.len())
            } else {
                String::new()
            };
            blockers.push(format!(
                "target repo has uncommitted changes ({}); clean or commit them first: {}{}",
                dirty.len(),
                sample.join(", "),
                extra
            ));
            return Ok(("blocked".to_string(), String::new(), blockers));
        }
        let head = match rev_parse(target, "HEAD") {
            Ok(h) => h,
            Err(_) => {
                blockers.push(
                    "target git repository has no commits; use an empty target folder instead."
                        .to_string(),
                );
                return Ok(("blocked".to_string(), String::new(), blockers));
            }
        };
        if head == source_commit {
            return Ok(("repo-same".to_string(), head, blockers));
        }
        if git_is_ancestor(source, &head, source_commit)? {
            return Ok(("repo-behind".to_string(), head, blockers));
        }
        blockers.push(format!(
            "target repo has diverging commits (target {} is not an ancestor of source {}); choose an empty folder or sync it manually.",
            short(&head),
            short(source_commit)
        ));
        return Ok(("blocked".to_string(), head, blockers));
    }
    match fs::read_dir(target) {
        Ok(mut rd) => {
            if rd.next().is_some() {
                blockers.push(format!(
                    "target folder exists and is not empty or a git repository: {}; choose an empty folder or a clean git repo.",
                    target.display()
                ));
                return Ok(("blocked".to_string(), String::new(), blockers));
            }
            Ok(("empty".to_string(), String::new(), blockers))
        }
        Err(e) => {
            blockers.push(format!(
                "cannot read target folder {}: {}",
                target.display(),
                e
            ));
            Ok(("blocked".to_string(), String::new(), blockers))
        }
    }
}

/// Build a dry-run Git transfer plan. No file is created or changed.
pub fn plan(source: &Path, target: &Path, project: &str) -> Result<GitTransferPlan, String> {
    if !source.exists() {
        return Err(format!("source folder not found: {}", source.display()));
    }
    if !source.is_dir() {
        return Err(format!("source is not a folder: {}", source.display()));
    }
    let src = canonical_or_absolute(source);
    if !src.join(".git").exists() {
        return Err(format!(
            "not a git repository (no .git folder in source): {}",
            source.display()
        ));
    }
    let inside = git_ok(Some(&src), &["rev-parse", "--is-inside-work-tree"])
        .map_err(|e| format!("not a git repository: {} ({})", source.display(), e))?;
    if inside != "true" {
        return Err(format!(
            "not a git working tree (bare repository or invalid .git): {}",
            source.display()
        ));
    }
    let commit = rev_parse(&src, "HEAD").map_err(|e| {
        format!(
            "source git repository has no commit at HEAD; make one commit first ({})",
            e
        )
    })?;
    let branch = git_ok(Some(&src), &["rev-parse", "--abbrev-ref", "HEAD"])
        .unwrap_or_else(|_| "HEAD".to_string());
    let branch = if branch.trim().is_empty() {
        "HEAD".to_string()
    } else {
        branch.trim().to_string()
    };
    let dst = canonical_or_absolute(target);

    let mut blockers: Vec<String> = Vec::new();
    let ns = norm_cmp(&src);
    let nt = norm_cmp(&dst);
    let target_inside_source = nt.starts_with(&format!("{}/", ns));
    let source_inside_target = ns.starts_with(&format!("{}/", nt));
    if ns == nt {
        blockers.push(
            "source and target are the same folder; no transfer is needed.".to_string(),
        );
    } else if target_inside_source {
        blockers.push(format!(
            "target is inside source ({}); choose a folder outside the source repo.",
            target.display()
        ));
    } else if source_inside_target {
        blockers.push(format!(
            "source is inside target ({}); choose a separate target folder.",
            target.display()
        ));
    }

    let (target_state, target_commit, target_blockers) = if ns == nt
        || target_inside_source
        || source_inside_target
    {
        ("blocked".to_string(), String::new(), Vec::new())
    } else {
        inspect_target(&src, &dst, &commit)?
    };
    blockers.extend(target_blockers);

    let source_info = scan_source(&src)?;
    blockers.extend(source_info.blockers.iter().cloned());
    for p in &source_info.protected_dirty {
        blockers.push(format!(
            "source has a modified tracked protected path {}; excludes keep caches, profiles, logs and secrets off the target. Commit or revert it before transfer.",
            p
        ));
    }
    if target_state == "repo-same"
        || target_state == "repo-behind"
        || target_state == "empty"
    {
        for item in &source_info.dirty {
            if item.kind != "untracked" {
                continue;
            }
            if let Some(p) = safe_join(&dst, &item.path) {
                if fs::symlink_metadata(&p).is_ok() {
                    blockers.push(format!(
                        "target already has a file at {}; move it away before transfer so nothing unrelated is overwritten.",
                        item.path
                    ));
                }
            }
        }
    }

    let mut warnings: Vec<String> = Vec::new();
    let protected_head = head_protected_paths(&src);
    if !protected_head.is_empty() {
        let shown: Vec<String> = protected_head
            .iter()
            .take(MAX_LISTED_PROTECTED)
            .map(|p| p.clone())
            .collect();
        let extra = if protected_head.len() > shown.len() {
            format!(" and {} more", protected_head.len() - shown.len())
        } else {
            String::new()
        };
        warnings.push(format!(
            "source commit tracks {} protected path(s) ({}); the git bundle keeps committed history as-is, but working-tree sync will not copy them.",
            protected_head.len(),
            format!("{}{}", shown.join(", "), extra)
        ));
    }

    let project_label = if project.trim().is_empty() {
        src.file_name()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| "project".to_string())
    } else {
        project.trim().to_string()
    };
    let ready = blockers.is_empty();
    Ok(GitTransferPlan {
        project: project_label,
        source: files::clean_path(&src),
        target: files::clean_path(&dst),
        method: METHOD.to_string(),
        branch,
        commit,
        target_state,
        target_commit,
        dirty_files: source_info.dirty,
        excluded_skipped: source_info.excluded_skipped,
        excluded_count: source_info.excluded_count,
        excludes: default_excludes(),
        blockers,
        warnings,
        ready,
        confirm_required: true,
        generated_at: store::now(),
    })
}

fn checkout_source(dst: &Path, branch: &str) -> Result<(), String> {
    if branch.trim().is_empty() || branch == "HEAD" {
        git_ok(Some(dst), &["checkout", "-q", "--detach", "FETCH_HEAD"])?;
    } else {
        git_ok(Some(dst), &["checkout", "-q", "-B", branch, "FETCH_HEAD"])?;
    }
    Ok(())
}

fn verify_dirty(source: &Path, target: &Path) -> Result<(bool, usize, Vec<String>), String> {
    let src = dirty_sigs(source)?;
    let dst = dirty_sigs(target)?;
    let mut mismatches = Vec::new();
    for (path, sig) in &src {
        match dst.get(path) {
            Some(t) if t == sig => {}
            Some(_) => mismatches.push(format!("content differs: {}", path)),
            None => mismatches.push(format!("missing on target: {}", path)),
        }
    }
    for path in dst.keys() {
        if !src.contains_key(path) {
            mismatches.push(format!("extra dirty path on target: {}", path));
        }
    }
    Ok((mismatches.is_empty(), src.len(), mismatches))
}

/// Apply a Git transfer and verify the result. Returns an error when the plan
/// is blocked or a Git command fails. A verification mismatch returns a
/// report with `verified = false` and a clear message.
pub fn apply(source: &Path, target: &Path, project: &str) -> Result<GitTransferReport, String> {
    let plan = plan(source, target, project)?;
    if !plan.ready {
        return Err(format!(
            "git transfer is blocked:\n- {}",
            plan.blockers.join("\n- ")
        ));
    }
    let src = canonical_or_absolute(source);
    let dst = canonical_or_absolute(target);

    let temp = TempWork::new()?;
    let bundle = temp.path.join("transfer.bundle");
    let bundle_s = bundle
        .to_string_lossy()
        .to_string();
    git_ok(Some(&src), &["bundle", "create", "-q", &bundle_s, "--all"])?;
    // bundle verify needs a repository; the source has every bundled object.
    git_ok(Some(&src), &["bundle", "verify", &bundle_s])?;
    let bundle_ok = true;

    match plan.target_state.as_str() {
        "new" | "empty" => {
            fs::create_dir_all(&dst)
                .map_err(|e| format!("cannot create target folder {}: {}", dst.display(), e))?;
            git_ok(Some(&dst), &["init", "-q"])?;
            git_ok(Some(&dst), &["fetch", "-q", &bundle_s, "HEAD"])?;
            checkout_source(&dst, &plan.branch)?;
        }
        "repo-behind" => {
            git_ok(Some(&dst), &["fetch", "-q", &bundle_s, "HEAD"])?;
            checkout_source(&dst, &plan.branch)?;
        }
        "repo-same" => {}
        other => {
            return Err(format!(
                "unexpected target state for apply: {}",
                other
            ));
        }
    }

    let mut copied_files = 0usize;
    let mut deleted_files = 0usize;
    for item in &plan.dirty_files {
        let rel = safe_rel(&item.path)
            .ok_or_else(|| format!("unsafe git path: {}", item.path))?;
        let src_path = src.join(&rel);
        let dst_path = dst.join(&rel);
        if item.kind == "deleted" {
            match fs::symlink_metadata(&dst_path) {
                Ok(meta) if meta.is_dir() => {
                    return Err(format!(
                        "cannot delete folder on target for deleted file {}; remove it by hand.",
                        item.path
                    ));
                }
                Ok(_) => {
                    fs::remove_file(&dst_path).map_err(|e| {
                        format!(
                            "cannot delete target file {}: {}",
                            item.path, e
                        )
                    })?;
                }
                Err(_) => {}
            }
            deleted_files += 1;
        } else {
            let bytes = fs::read(&src_path)
                .map_err(|e| format!("cannot read source file {}: {}", item.path, e))?;
            if let Some(parent) = dst_path.parent() {
                fs::create_dir_all(parent).map_err(|e| {
                    format!(
                        "cannot create target folder for {}: {}",
                        item.path, e
                    )
                })?;
            }
            fs::write(&dst_path, &bytes)
                .map_err(|e| format!("cannot write target file {}: {}", item.path, e))?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                if let Ok(meta) = fs::metadata(&src_path) {
                    let mode = meta.permissions().mode();
                    let _ = fs::set_permissions(
                        &dst_path,
                        fs::Permissions::from_mode(mode),
                    );
                }
            }
            copied_files += 1;
        }
    }

    let target_commit = rev_parse(&dst, "HEAD").unwrap_or_default();
    let head_match = target_commit == plan.commit;
    let fsck = run_git(Some(&dst), &["fsck", "--full", "--no-dangling"])?;
    let fsck_ok = fsck.status.success();
    let fsck_note = String::from_utf8_lossy(&fsck.stderr).trim().to_string();
    let (dirty_match, dirty_files_checked, mismatches) = verify_dirty(&src, &dst)?;

    let mut failures: Vec<String> = Vec::new();
    if !head_match {
        failures.push(format!(
            "HEAD mismatch (target {}, source {})",
            short(&target_commit),
            short(&plan.commit)
        ));
    }
    if !fsck_ok {
        failures.push(format!(
            "git fsck failed{}",
            if fsck_note.is_empty() {
                String::new()
            } else {
                format!(": {}", fsck_note)
            }
        ));
    }
    if !dirty_match {
        failures.push(format!("dirty files differ: {}", mismatches.join("; ")));
    }
    if !bundle_ok {
        failures.push("bundle verify failed".to_string());
    }
    let verified = head_match && dirty_match && fsck_ok && bundle_ok;
    let message = if verified {
        format!(
            "Same commit {} and {} dirty path(s) verified on target.",
            short(&plan.commit),
            dirty_files_checked
        )
    } else {
        format!("Verification failed: {}", failures.join("; "))
    };

    Ok(GitTransferReport {
        plan,
        applied: true,
        verified,
        head_match,
        dirty_match,
        fsck_ok,
        bundle_ok,
        copied_files,
        deleted_files,
        target_commit,
        dirty_files_checked,
        message,
        finished_at: store::now(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn git(args: &[&str], cwd: &Path) -> String {
        let out = Command::new("git")
            .arg("-C")
            .arg(cwd)
            .args(args)
            .output()
            .expect("run git");
        assert!(
            out.status.success(),
            "git {:?} failed in {}: {}",
            args,
            cwd.display(),
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    }

    fn init_repo(dir: &Path, branch: &str) {
        fs::create_dir_all(dir).unwrap();
        git(&["init", "-q", "-b", branch], dir);
        git(&["config", "user.email", "tester@example.com"], dir);
        git(&["config", "user.name", "Tester"], dir);
        git(&["config", "core.autocrlf", "false"], dir);
        git(&["config", "core.safecrlf", "false"], dir);
    }

    fn commit_all(dir: &Path, message: &str) -> String {
        git(&["add", "-A"], dir);
        git(&["commit", "-q", "-m", message], dir);
        git(&["rev-parse", "HEAD"], dir)
    }

    struct TestDir {
        path: PathBuf,
    }

    impl TestDir {
        fn new(name: &str) -> Self {
            let path = std::env::temp_dir().join(format!(
                "fbx-git-transfer-test-{}-{}-{}",
                name,
                std::process::id(),
                SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map(|d| d.as_nanos())
                    .unwrap_or(0)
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

    #[test]
    fn git_transfer_syncs_commit_and_dirty_files_with_excludes() {
        let root = TestDir::new("sync");
        let src = root.path.join("src");
        let dst = root.path.join("dst");
        init_repo(&src, "main");
        fs::create_dir_all(src.join("src")).unwrap();
        fs::write(src.join("src").join("main.txt"), "one\n").unwrap();
        fs::write(src.join("old.txt"), "old\n").unwrap();
        fs::write(src.join("rename-me.txt"), "move\n").unwrap();
        let c1 = commit_all(&src, "first");

        // Clean source: commit and no dirty files.
        let clean_plan = plan(&src, &dst, "demo").unwrap();
        assert!(clean_plan.ready, "clean plan ready: {:?}", clean_plan.blockers);
        assert_eq!(clean_plan.commit, c1);
        assert_eq!(clean_plan.branch, "main");
        assert!(clean_plan.dirty_files.is_empty());
        assert_eq!(clean_plan.target_state, "new");

        // Dirty tracked files, a deleted tracked file and untracked files.
        fs::write(src.join("src").join("main.txt"), "two\n").unwrap();
        fs::remove_file(src.join("old.txt")).unwrap();
        git(&["mv", "rename-me.txt", "renamed.txt"], &src);
        fs::write(src.join("new.txt"), "new project file\n").unwrap();
        fs::create_dir_all(src.join("nested")).unwrap();
        fs::write(src.join("nested").join("note.md"), "nested\n").unwrap();

        // Caches, profiles, logs and secrets must stay off the target.
        fs::create_dir_all(src.join("node_modules").join("pkg")).unwrap();
        fs::write(src.join("node_modules").join("pkg").join("index.js"), "cache\n").unwrap();
        fs::create_dir_all(src.join("target").join("debug")).unwrap();
        fs::write(src.join("target").join("debug").join("app.exe"), "cache\n").unwrap();
        fs::create_dir_all(src.join("profiles").join("acct1")).unwrap();
        fs::write(src.join("profiles").join("acct1").join("state.json"), "secret\n").unwrap();
        fs::write(src.join(".env"), "TOKEN=secret\n").unwrap();
        fs::write(src.join("debug.log"), "log line\n").unwrap();

        let p = plan(&src, &dst, "demo").unwrap();
        assert!(p.ready, "dirty plan ready: {:?}", p.blockers);
        assert_eq!(p.method, METHOD);
        assert_eq!(p.commit, c1);
        let dirty_paths: Vec<&str> = p.dirty_files.iter().map(|f| f.path.as_str()).collect();
        assert!(dirty_paths.contains(&"src/main.txt"));
        assert!(dirty_paths.contains(&"new.txt"));
        assert!(dirty_paths.contains(&"nested/note.md"));
        assert!(dirty_paths.contains(&"old.txt"));
        assert!(dirty_paths.contains(&"rename-me.txt"));
        assert!(dirty_paths.contains(&"renamed.txt"));
        assert!(!dirty_paths.contains(&"node_modules/pkg/index.js"));
        assert!(!dirty_paths.contains(&"target/debug/app.exe"));
        assert!(!dirty_paths.contains(&"profiles/acct1/state.json"));
        assert!(!dirty_paths.contains(&".env"));
        assert!(!dirty_paths.contains(&"debug.log"));
        assert!(p.excluded_count >= 5, "excluded count {}", p.excluded_count);
        assert!(p.excluded_skipped.iter().any(|f| f == ".env"));
        assert!(p.excluded_skipped.iter().any(|f| f == "debug.log"));
        assert!(p.excludes.iter().any(|e| e == "node_modules"));
        assert!(p.excludes.iter().any(|e| e == "*.log"));
        assert!(!dst.exists(), "plan must not create the target");

        let report = apply(&src, &dst, "demo").unwrap();
        assert!(report.verified, "{}", report.message);
        assert!(report.head_match);
        assert!(report.dirty_match);
        assert!(report.fsck_ok);
        assert!(report.bundle_ok);
        assert_eq!(report.target_commit, c1);
        assert_eq!(git(&["rev-parse", "HEAD"], &dst), c1);
        assert_eq!(git(&["rev-parse", "--abbrev-ref", "HEAD"], &dst), "main");

        // Same content as the source's dirty files.
        assert_eq!(
            fs::read_to_string(dst.join("src").join("main.txt")).unwrap(),
            "two\n"
        );
        assert_eq!(
            fs::read_to_string(dst.join("new.txt")).unwrap(),
            "new project file\n"
        );
        assert_eq!(
            fs::read_to_string(dst.join("nested").join("note.md")).unwrap(),
            "nested\n"
        );
        assert!(dst.join("renamed.txt").exists());
        assert!(!dst.join("old.txt").exists());
        assert!(!dst.join("rename-me.txt").exists());

        // Excluded paths were not copied to the new target.
        assert!(!dst.join("node_modules").exists());
        assert!(!dst.join("target").exists());
        assert!(!dst.join("profiles").exists());
        assert!(!dst.join(".env").exists());
        assert!(!dst.join("debug.log").exists());

        // Source was not modified by the transfer.
        assert_eq!(
            fs::read_to_string(src.join("src").join("main.txt")).unwrap(),
            "two\n"
        );
        assert_eq!(git(&["rev-parse", "HEAD"], &src), c1);

        // Target is dirty with the same path set as source.
        let src_status = status_entries(&src).unwrap();
        let dst_status = status_entries(&dst).unwrap();
        let mut src_paths: Vec<&str> = src_status
            .iter()
            .filter(|(_, p)| !path_excluded(p))
            .map(|(_, p)| p.as_str())
            .collect();
        let mut dst_paths: Vec<&str> = dst_status
            .iter()
            .filter(|(_, p)| !path_excluded(p))
            .map(|(_, p)| p.as_str())
            .collect();
        src_paths.sort_unstable();
        dst_paths.sort_unstable();
        assert_eq!(src_paths, dst_paths, "same dirty paths on target");
    }

    #[test]
    fn git_transfer_updates_clean_target_repo_behind() {
        let root = TestDir::new("behind");
        let src = root.path.join("src");
        let dst = root.path.join("dst");
        init_repo(&src, "main");
        fs::write(src.join("a.txt"), "one\n").unwrap();
        let c1 = commit_all(&src, "first");

        // Target is a clean repo at the older commit.
        fs::create_dir_all(&dst).unwrap();
        git(&["clone", "-q", src.to_str().unwrap(), dst.to_str().unwrap()], &root.path);
        assert_eq!(git(&["rev-parse", "HEAD"], &dst), c1);

        // Source moves ahead and has a dirty file.
        fs::write(src.join("a.txt"), "two\n").unwrap();
        fs::write(src.join("b.txt"), "new\n").unwrap();
        let c2 = commit_all(&src, "second");
        fs::write(src.join("a.txt"), "dirty\n").unwrap();

        let p = plan(&src, &dst, "demo").unwrap();
        assert!(p.ready, "behind plan ready: {:?}", p.blockers);
        assert_eq!(p.target_state, "repo-behind");
        assert_eq!(p.target_commit, c1);

        let report = apply(&src, &dst, "demo").unwrap();
        assert!(report.verified, "{}", report.message);
        assert_eq!(git(&["rev-parse", "HEAD"], &dst), c2);
        assert_eq!(fs::read_to_string(dst.join("a.txt")).unwrap(), "dirty\n");
        assert_eq!(
            fs::read_to_string(dst.join("b.txt"))
                .unwrap()
                .replace("\r\n", "\n"),
            "new\n"
        );
        assert_eq!(git(&["rev-parse", "HEAD"], &src), c2);
    }

    #[test]
    fn git_transfer_refuses_unsafe_inputs() {
        let root = TestDir::new("refuse");
        let src = root.path.join("src");
        init_repo(&src, "main");
        fs::write(src.join("a.txt"), "one\n").unwrap();
        commit_all(&src, "first");

        // Non-repo source.
        let not_repo = root.path.join("plain");
        fs::create_dir_all(&not_repo).unwrap();
        let err = plan(&not_repo, &root.path.join("dst"), "plain").unwrap_err();
        assert!(err.contains("not a git repository"), "{}", err);

        // Same source and target.
        let same = plan(&src, &src, "demo").unwrap();
        assert!(!same.ready);
        assert!(same.blockers.iter().any(|b| b.contains("same folder")));

        // Target inside source.
        let inside = plan(&src, &src.join("nested-target"), "demo").unwrap();
        assert!(!inside.ready);
        assert!(inside.blockers.iter().any(|b| b.contains("inside source")));

        // Existing non-empty non-git target.
        let busy = root.path.join("busy");
        fs::create_dir_all(&busy).unwrap();
        fs::write(busy.join("keep.txt"), "mine\n").unwrap();
        let busy_plan = plan(&src, &busy, "demo").unwrap();
        assert!(!busy_plan.ready);
        assert!(busy_plan.blockers.iter().any(|b| b.contains("not empty")));

        // Target repo with diverging commits.
        let diverged = root.path.join("diverged");
        init_repo(&diverged, "main");
        fs::write(diverged.join("other.txt"), "other\n").unwrap();
        commit_all(&diverged, "diverged");
        let div_plan = plan(&src, &diverged, "demo").unwrap();
        assert!(!div_plan.ready);
        assert!(div_plan.blockers.iter().any(|b| b.contains("diverging")));

        // Dirty target repo.
        let dirty_target = root.path.join("dirty-target");
        fs::create_dir_all(&dirty_target).unwrap();
        git(&["clone", "-q", src.to_str().unwrap(), dirty_target.to_str().unwrap()], &root.path);
        fs::write(dirty_target.join("a.txt"), "changed\n").unwrap();
        let dirty_plan = plan(&src, &dirty_target, "demo").unwrap();
        assert!(!dirty_plan.ready);
        assert!(dirty_plan.blockers.iter().any(|b| b.contains("uncommitted changes")));

        // Modified tracked secret is refused; untracked secret is excluded.
        let secret_src = root.path.join("secret-src");
        init_repo(&secret_src, "main");
        fs::write(secret_src.join(".env"), "TOKEN=initial\n").unwrap();
        fs::write(secret_src.join("a.txt"), "one\n").unwrap();
        commit_all(&secret_src, "with env");
        fs::write(secret_src.join(".env"), "TOKEN=changed\n").unwrap();
        let secret_plan = plan(&secret_src, &root.path.join("secret-dst"), "demo").unwrap();
        assert!(!secret_plan.ready);
        assert!(secret_plan.blockers.iter().any(|b| b.contains(".env")));
    }

    #[test]
    fn git_transfer_blocks_when_source_is_missing() {
        let root = TestDir::new("missing");
        let err = plan(
            &root.path.join("does-not-exist"),
            &root.path.join("dst"),
            "demo",
        )
        .unwrap_err();
        assert!(err.contains("source folder not found"), "{}", err);
    }
}
