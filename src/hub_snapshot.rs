//! Hub workspace snapshots (T147, FR-H4, `docs/TOOLHUB.md` section 5).
//!
//! A snapshot leaves the home PC and lands in a hub workspace under
//! `<config_dir>/hub/workspaces/<id>/` (override the hub folder with
//! `FBX_HUB_DIR`). The home copy is never changed until a human accepts the
//! returned patch with `apply_return`. The local command-center snapshot wire
//! format in `jobs.rs` is not changed here.
//!
//! - `kind = git`: a git bundle carries repository history and the working
//!   tree (committed, modified and untracked files, minus excludes) is copied
//!   over the checkout, so the hub workspace is a real git repo at the base
//!   commit with the same files and bytes as the home working tree.
//! - `kind = tar`: non-git folders get a deterministic tar archive (sorted
//!   paths, fixed mtime, zero uid/gid) with the same excludes.
//! - Every packed file has a SHA-256 in the manifest. The manifest body hash
//!   is stored in `sha256`.
//! - Excludes reuse `files::SKIP_DIRS`/`is_skipped_dir`, `jobs::is_secret_file`
//!   and the T095 `git_transfer::default_excludes` list (caches, profiles,
//!   logs, secrets, fbx token/link files).
//! - `return_patch` compares the hub workspace with the base manifest and
//!   writes a `ReturnPatch` under `<hub>/results/<id>/`. Deletions are listed
//!   but never applied to the home copy. A path whose home copy changed since
//!   the snapshot is a conflict; `apply_return` refuses on any conflict (also
//!   when the home changed after the patch was built) and writes nothing.
//! - `discard_return` removes only the returned files, artifacts and the hub
//!   workspace, and marks the patch `discarded`. The home copy is untouched.
//! - Artifacts are optional files under `<workspace>/.fbx-artifacts/`; they
//!   are returned in the patch under `artifacts`, stored for the human, and
//!   never applied to the home copy automatically.
//!
//! Limits: at most 10,000 files and 256 MB per snapshot. Symlinks are refused.
//! This card proves pack/return/apply/discard locally; the LAN transport and
//! the hub job runner are T148/T156.

use crate::{files, git_transfer, jobs, store};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::UNIX_EPOCH;

pub const SCHEMA: u32 = 1;
pub const KIND_GIT: &str = "git";
pub const KIND_TAR: &str = "tar";
pub const MAX_FILES: usize = 10_000;
pub const MAX_BYTES: u64 = 256 * 1024 * 1024;

const META_DIR: &str = ".fbx";
const MANIFEST_FILE: &str = "manifest.json";
const BUNDLE_FILE: &str = "snapshot.bundle";
const ARCHIVE_FILE: &str = "snapshot.tar";
const ARTIFACT_DIR: &str = ".fbx-artifacts";

// ---------------------------------------------------------------------------
// Contract types (docs/TOOLHUB.md section 5)

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct SnapshotManifest {
    pub schema: u32,
    pub id: String,
    pub project_id: String,
    /// `git` or `tar`.
    pub kind: String,
    pub root_name: String,
    pub created: u64,
    pub base_commit: Option<String>,
    pub bundle_ref: Option<String>,
    pub archive_ref: Option<String>,
    pub total_files: u64,
    pub total_bytes: u64,
    pub files: Vec<SnapshotFile>,
    pub excludes: Vec<String>,
    pub path_map: Vec<PathMapEntry>,
    /// SHA-256 of the manifest body with this field empty.
    pub sha256: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct SnapshotFile {
    /// POSIX relative path inside the project root.
    pub path: String,
    pub size: u64,
    pub sha256: String,
    pub mode: u32,
    pub mtime: Option<u64>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct PathMapEntry {
    pub hub_path: String,
    pub local_path: String,
    pub local_root: String,
    pub hub_root: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct ReturnPatch {
    pub schema: u32,
    pub base_snapshot_id: String,
    pub changed: Vec<SnapshotFile>,
    pub added: Vec<SnapshotFile>,
    pub deleted: Vec<String>,
    pub patch_ref: Option<String>,
    pub artifacts: Vec<SnapshotFile>,
    pub conflicts: Vec<String>,
    /// `pending`, `applied` or `discarded`.
    pub apply_state: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct VerifyReport {
    pub snapshot_id: String,
    pub ok: bool,
    pub manifest_ok: bool,
    pub checked: usize,
    pub missing: Vec<String>,
    pub mismatched: Vec<String>,
    pub extra: Vec<String>,
    pub message: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct ApplyReport {
    pub snapshot_id: String,
    pub applied: bool,
    pub apply_state: String,
    pub written: Vec<String>,
    /// Deletions listed by the patch; never applied automatically.
    pub deleted_not_applied: Vec<String>,
    /// Artifacts returned by the patch; never applied automatically.
    pub artifacts_not_applied: Vec<String>,
    pub message: String,
}

// ---------------------------------------------------------------------------
// SHA-256 (pure Rust, no new crates)

pub fn sha256_hex(data: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut msg = data.to_vec();
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());
    for chunk in msg.chunks(64) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                chunk[i * 4],
                chunk[i * 4 + 1],
                chunk[i * 4 + 2],
                chunk[i * 4 + 3],
            ]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let (mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh) =
            (h[0], h[1], h[2], h[3], h[4], h[5], h[6], h[7]);
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let t1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }
    let mut out = String::with_capacity(64);
    for v in h {
        out.push_str(&format!("{:08x}", v));
    }
    out
}

fn sha256_file(path: &Path) -> Result<(String, u64), String> {
    let data = fs::read(path).map_err(|e| format!("cannot read {}: {}", path.display(), e))?;
    let len = data.len() as u64;
    Ok((sha256_hex(&data), len))
}

fn manifest_hash(manifest: &SnapshotManifest) -> String {
    let mut copy = manifest.clone();
    copy.sha256.clear();
    let body = serde_json::to_string(&copy).unwrap_or_default();
    sha256_hex(body.as_bytes())
}

// ---------------------------------------------------------------------------
// Small path and storage helpers

pub fn default_hub_dir() -> PathBuf {
    if let Ok(v) = std::env::var("FBX_HUB_DIR") {
        let t = v.trim();
        if !t.is_empty() {
            return PathBuf::from(t);
        }
    }
    store::config_dir().join("hub")
}

pub fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .chars()
            .next()
            .map(|c| c.is_ascii_alphanumeric())
            .unwrap_or(false)
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.')
}

fn check_id(id: &str) -> Result<(), String> {
    if valid_id(id) {
        Ok(())
    } else {
        Err(format!(
            "invalid snapshot id: {} (use letters, digits, dash, underscore, dot)",
            id
        ))
    }
}

pub fn workspaces_dir(hub: &Path) -> PathBuf {
    hub.join("workspaces")
}

pub fn results_dir(hub: &Path) -> PathBuf {
    hub.join("results")
}

pub fn workspace_dir(hub: &Path, id: &str) -> PathBuf {
    workspaces_dir(hub).join(id)
}

pub fn result_dir(hub: &Path, id: &str) -> PathBuf {
    results_dir(hub).join(id)
}

pub fn manifest_path(hub: &Path, id: &str) -> PathBuf {
    workspace_dir(hub, id).join(META_DIR).join(MANIFEST_FILE)
}

fn norm_parts(p: &Path) -> Vec<String> {
    let s = p.to_string_lossy().replace('\\', "/");
    let lower = cfg!(windows);
    s.split('/')
        .filter(|x| !x.is_empty() && *x != ".")
        .map(|x| if lower { x.to_ascii_lowercase() } else { x.to_string() })
        .collect()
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

fn path_excluded(rel: &str) -> bool {
    if rel.is_empty() {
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

fn protected_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    jobs::is_secret_file(name)
        || lower.ends_with(".log")
        || matches!(
            lower.as_str(),
            "panel_token" | "panel-link.txt" | "join-link.txt" | "join-long-link.txt"
        )
}

pub fn default_excludes() -> Vec<String> {
    git_transfer::default_excludes()
}

pub fn is_excluded(rel: &str) -> bool {
    path_excluded(rel)
}

#[cfg(unix)]
fn file_mode(meta: &fs::Metadata) -> u32 {
    use std::os::unix::fs::PermissionsExt;
    meta.permissions().mode() & 0o777
}

#[cfg(not(unix))]
fn file_mode(_meta: &fs::Metadata) -> u32 {
    0o644
}

#[cfg(unix)]
fn set_mode(path: &Path, mode: u32) {
    use std::os::unix::fs::PermissionsExt;
    let _ = fs::set_permissions(path, fs::Permissions::from_mode(mode & 0o777));
}

#[cfg(not(unix))]
fn set_mode(_path: &Path, _mode: u32) {}

fn resolve_hub_ref(hub: &Path, r: &str) -> Result<PathBuf, String> {
    if r.is_empty() || r.starts_with('/') || r.starts_with('\\') || r.contains(':') {
        return Err(format!("unsafe hub artifact ref: {}", r));
    }
    let mut out = hub.to_path_buf();
    for part in r.split('/') {
        if part.is_empty() || part == "." || part == ".." {
            return Err(format!("unsafe hub artifact ref: {}", r));
        }
        out.push(part);
    }
    Ok(out)
}

// ---------------------------------------------------------------------------
// Git helpers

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

/// Return the HEAD commit and branch name when `root` is a git work tree with
/// at least one commit. Folders without git (or git with no commits) fall back
/// to the tar archive.
fn detect_git(root: &Path) -> Option<(String, String)> {
    if !root.join(".git").exists() {
        return None;
    }
    let inside = git_ok(Some(root), &["rev-parse", "--is-inside-work-tree"]).ok()?;
    if inside != "true" {
        return None;
    }
    let commit = git_ok(Some(root), &["rev-parse", "HEAD"]).ok()?;
    if commit.is_empty() {
        return None;
    }
    let branch = git_ok(Some(root), &["rev-parse", "--abbrev-ref", "HEAD"])
        .unwrap_or_else(|_| "HEAD".to_string());
    let branch = if branch.trim().is_empty() {
        "HEAD".to_string()
    } else {
        branch.trim().to_string()
    };
    Some((commit, branch))
}

// ---------------------------------------------------------------------------
// Tar helpers (deterministic ustar, regular files only)

fn tar_octal(field: &mut [u8], value: u64) {
    let width = field.len() - 1;
    let s = format!("{:0width$o}", value, width = width);
    field[..width].copy_from_slice(s.as_bytes());
    field[width] = 0;
}

fn tar_header(rel: &str, size: u64, mode: u32) -> Result<[u8; 512], String> {
    let bytes = rel.as_bytes();
    if bytes.len() > 255 {
        return Err(format!("path too long for tar archive: {}", rel));
    }
    let (name, prefix) = if bytes.len() <= 100 {
        (rel, "")
    } else {
        let mut split: Option<usize> = None;
        for (i, b) in bytes.iter().enumerate() {
            if *b == b'/' && i > 0 && i <= 155 && bytes.len() - i - 1 <= 100 {
                split = Some(i);
            }
        }
        let Some(i) = split else {
            return Err(format!("path too long for tar archive: {}", rel));
        };
        (&rel[i + 1..], &rel[..i])
    };
    let mut h = [0u8; 512];
    h[..name.len()].copy_from_slice(name.as_bytes());
    tar_octal(&mut h[100..108], (mode & 0o777) as u64);
    tar_octal(&mut h[108..116], 0);
    tar_octal(&mut h[116..124], 0);
    tar_octal(&mut h[124..136], size);
    tar_octal(&mut h[136..148], 0);
    for b in &mut h[148..156] {
        *b = b' ';
    }
    h[156] = b'0';
    h[257..263].copy_from_slice(b"ustar\0");
    h[263..265].copy_from_slice(b"00");
    if !prefix.is_empty() {
        h[345..345 + prefix.len()].copy_from_slice(prefix.as_bytes());
    }
    let sum: u32 = h.iter().map(|b| *b as u32).sum();
    let cs = format!("{:06o}\0 ", sum);
    h[148..156].copy_from_slice(cs.as_bytes());
    Ok(h)
}

fn cstr_field(bytes: &[u8]) -> String {
    let end = bytes.iter().position(|b| *b == 0).unwrap_or(bytes.len());
    String::from_utf8_lossy(&bytes[..end]).to_string()
}

fn parse_octal(bytes: &[u8], what: &str) -> Result<u64, String> {
    let text = String::from_utf8_lossy(bytes);
    let t = text.trim_matches(|c: char| c == '\0' || c == ' ');
    if t.is_empty() {
        return Ok(0);
    }
    u64::from_str_radix(t, 8).map_err(|e| format!("bad tar {} field {:?}: {}", what, t, e))
}

fn write_tar_files(files: &[(String, &[u8], u32)], out: &Path) -> Result<(), String> {
    let mut sorted: Vec<&(String, &[u8], u32)> = files.iter().collect();
    sorted.sort_by(|a, b| a.0.cmp(&b.0));
    let mut f = File::create(out)
        .map_err(|e| format!("cannot create tar archive {}: {}", out.display(), e))?;
    for (rel, data, mode) in sorted {
        let header = tar_header(rel, data.len() as u64, *mode)?;
        f.write_all(&header)
            .map_err(|e| format!("cannot write tar archive {}: {}", out.display(), e))?;
        f.write_all(data)
            .map_err(|e| format!("cannot write tar archive {}: {}", out.display(), e))?;
        let pad = (512 - (data.len() % 512)) % 512;
        if pad > 0 {
            let zeros = [0u8; 512];
            f.write_all(&zeros[..pad])
                .map_err(|e| format!("cannot write tar archive {}: {}", out.display(), e))?;
        }
    }
    let end = [0u8; 1024];
    f.write_all(&end)
        .map_err(|e| format!("cannot write tar archive {}: {}", out.display(), e))?;
    Ok(())
}

fn read_tar(path: &Path) -> Result<Vec<(String, Vec<u8>, u32)>, String> {
    let raw = fs::read(path)
        .map_err(|e| format!("cannot read tar archive {}: {}", path.display(), e))?;
    if raw.len() % 512 != 0 {
        return Err(format!("tar archive is not a multiple of 512 bytes: {}", path.display()));
    }
    let mut entries = Vec::new();
    let mut pos = 0usize;
    while pos + 512 <= raw.len() {
        let h = &raw[pos..pos + 512];
        if h.iter().all(|b| *b == 0) {
            break;
        }
        let stored = parse_octal(&h[148..156], "checksum")?;
        let mut tmp = [0u8; 512];
        tmp.copy_from_slice(h);
        for b in &mut tmp[148..156] {
            *b = b' ';
        }
        let sum: u32 = tmp.iter().map(|b| *b as u32).sum();
        if sum as u64 != stored {
            return Err(format!("tar archive checksum mismatch in {} at {}", path.display(), pos));
        }
        let typeflag = h[156];
        if typeflag != b'0' && typeflag != 0 {
            return Err(format!(
                "tar archive entry type {:?} is not supported (regular files only) in {}",
                typeflag as char,
                path.display()
            ));
        }
        let name = cstr_field(&h[0..100]);
        let prefix = cstr_field(&h[345..500]);
        let rel = if prefix.is_empty() {
            name
        } else {
            format!("{}/{}", prefix, name)
        };
        if safe_rel(&rel).is_none() {
            return Err(format!(
                "unsafe path in tar archive {}: {}",
                path.display(),
                rel
            ));
        }
        let size = parse_octal(&h[124..136], "size")?;
        let mode = parse_octal(&h[100..108], "mode")? as u32;
        let data_start = pos + 512;
        let data_end = data_start
            .checked_add(size as usize)
            .ok_or_else(|| "tar archive entry size overflow".to_string())?;
        if data_end > raw.len() {
            return Err(format!(
                "tar archive is truncated at {} ({})",
                path.display(),
                rel
            ));
        }
        let data = raw[data_start..data_end].to_vec();
        entries.push((rel, data, mode));
        let padded = (size as usize + 511) / 512 * 512;
        pos = data_start + padded;
    }
    Ok(entries)
}

// ---------------------------------------------------------------------------
// Scanning and writing project trees

struct WalkedFile {
    rel: String,
    full: PathBuf,
    mode: u32,
    mtime: Option<u64>,
}

struct ScannedFile {
    rel: String,
    size: u64,
    mode: u32,
    mtime: Option<u64>,
    sha256: String,
}

fn mtime_of(meta: &fs::Metadata) -> Option<u64> {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
}

fn walk_pack(
    dir: &Path,
    prefix: &str,
    out: &mut Vec<WalkedFile>,
    total_bytes: &mut u64,
) -> Result<(), String> {
    let rd = fs::read_dir(dir)
        .map_err(|e| format!("cannot read folder {}: {}", dir.display(), e))?;
    let mut entries: Vec<_> = rd
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| format!("cannot read folder {}: {}", dir.display(), e))?;
    entries.sort_by_key(|e| e.file_name().to_string_lossy().to_ascii_lowercase());
    for e in entries {
        let name = e.file_name().to_string_lossy().to_string();
        let rel = if prefix.is_empty() {
            name.clone()
        } else {
            format!("{}/{}", prefix, name)
        };
        let ft = e
            .file_type()
            .map_err(|err| format!("cannot read type of {}: {}", rel, err))?;
        if ft.is_symlink() {
            return Err(format!(
                "symlink is not supported in snapshots: {}; replace it with a file or folder first",
                rel
            ));
        }
        if ft.is_dir() {
            if files::is_skipped_dir(&name) || name == ARTIFACT_DIR {
                continue;
            }
            walk_pack(&e.path(), &rel, out, total_bytes)?;
        } else if ft.is_file() {
            if path_excluded(&rel) {
                continue;
            }
            let meta = e
                .metadata()
                .map_err(|err| format!("cannot read metadata of {}: {}", rel, err))?;
            if out.len() >= MAX_FILES {
                return Err(format!(
                    "snapshot too large: more than {} files (limit {} MB)",
                    MAX_FILES,
                    MAX_BYTES / (1024 * 1024)
                ));
            }
            *total_bytes += meta.len();
            if *total_bytes > MAX_BYTES {
                return Err(format!(
                    "snapshot too large: more than {} MB uncompressed",
                    MAX_BYTES / (1024 * 1024)
                ));
            }
            out.push(WalkedFile {
                rel,
                full: e.path(),
                mode: file_mode(&meta),
                mtime: mtime_of(&meta),
            });
        }
    }
    Ok(())
}

fn walk_scan(dir: &Path, prefix: &str, out: &mut Vec<ScannedFile>) -> Result<(), String> {
    if !dir.is_dir() {
        return Ok(());
    }
    let rd = fs::read_dir(dir)
        .map_err(|e| format!("cannot read folder {}: {}", dir.display(), e))?;
    let mut entries: Vec<_> = rd
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| format!("cannot read folder {}: {}", dir.display(), e))?;
    entries.sort_by_key(|e| e.file_name().to_string_lossy().to_ascii_lowercase());
    for e in entries {
        let name = e.file_name().to_string_lossy().to_string();
        let rel = if prefix.is_empty() {
            name.clone()
        } else {
            format!("{}/{}", prefix, name)
        };
        let ft = e
            .file_type()
            .map_err(|err| format!("cannot read type of {}: {}", rel, err))?;
        if ft.is_symlink() {
            return Err(format!(
                "symlink in workspace is not supported: {}; replace it with a file first",
                rel
            ));
        }
        if ft.is_dir() {
            if files::is_skipped_dir(&name) {
                continue;
            }
            walk_scan(&e.path(), &rel, out)?;
        } else if ft.is_file() {
            if path_excluded(&rel) {
                continue;
            }
            let meta = e
                .metadata()
                .map_err(|err| format!("cannot read metadata of {}: {}", rel, err))?;
            let (sha, size) = sha256_file(&e.path())?;
            out.push(ScannedFile {
                rel,
                size,
                mode: file_mode(&meta),
                mtime: mtime_of(&meta),
                sha256: sha,
            });
        }
    }
    Ok(())
}

fn scan_tree(base: &Path) -> Result<Vec<ScannedFile>, String> {
    let mut out = Vec::new();
    walk_scan(base, "", &mut out)?;
    out.sort_by(|a, b| a.rel.cmp(&b.rel));
    Ok(out)
}

fn write_packed_files(
    ws: &Path,
    packed: &[(WalkedFile, Vec<u8>)],
    files_out: &[SnapshotFile],
) -> Result<(), String> {
    for ((w, data), f) in packed.iter().zip(files_out.iter()) {
        let rel = safe_rel(&f.path).ok_or_else(|| format!("unsafe path: {}", f.path))?;
        let dst = ws.join(&rel);
        if let Some(parent) = dst.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("cannot create folder for {}: {}", w.rel, e))?;
        }
        fs::write(&dst, data).map_err(|e| format!("cannot write {}: {}", w.rel, e))?;
        set_mode(&dst, f.mode);
    }
    Ok(())
}

fn extract_tar_entries(
    ws: &Path,
    entries: Vec<(String, Vec<u8>, u32)>,
    files_out: &[SnapshotFile],
) -> Result<(), String> {
    let base: BTreeMap<&str, &SnapshotFile> =
        files_out.iter().map(|f| (f.path.as_str(), f)).collect();
    let mut seen: BTreeSet<String> = BTreeSet::new();
    for (rel, data, mode) in entries {
        let Some(base_file) = base.get(rel.as_str()) else {
            return Err(format!("tar archive has a file not listed in the manifest: {}", rel));
        };
        let rel_path = safe_rel(&rel).ok_or_else(|| format!("unsafe path in tar archive: {}", rel))?;
        if data.len() as u64 != base_file.size || sha256_hex(&data) != base_file.sha256 {
            return Err(format!("tar archive entry does not match the manifest: {}", rel));
        }
        let dst = ws.join(&rel_path);
        if let Some(parent) = dst.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("cannot create folder for {}: {}", rel, e))?;
        }
        fs::write(&dst, &data).map_err(|e| format!("cannot unpack {}: {}", rel, e))?;
        set_mode(&dst, mode);
        seen.insert(rel);
    }
    if seen.len() != files_out.len() {
        let missing: Vec<String> = files_out
            .iter()
            .filter(|f| !seen.contains(&f.path))
            .take(5)
            .map(|f| f.path.clone())
            .collect();
        return Err(format!(
            "tar archive is missing {} file(s): {}",
            files_out.len() - seen.len(),
            missing.join(", ")
        ));
    }
    Ok(())
}

/// Remove tracked files that are excluded or not part of the manifest, so a
/// git checkout cannot bring secrets, caches or deleted files into the
/// workspace working tree.
fn cleanup_git_workspace(ws: &Path, manifest_paths: &BTreeSet<String>) -> Result<(), String> {
    let out = run_git(Some(ws), &["ls-files", "-z"])?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        return Err(format!("git ls-files failed in workspace: {}", err));
    }
    let text = String::from_utf8_lossy(&out.stdout);
    for rel in text.split('\0') {
        if rel.is_empty() {
            continue;
        }
        let keep = manifest_paths.contains(rel) && !path_excluded(rel);
        if keep {
            continue;
        }
        let Some(rel_path) = safe_rel(rel) else {
            return Err(format!("unsafe tracked path in workspace: {}", rel));
        };
        let full = ws.join(rel_path);
        if let Ok(meta) = fs::symlink_metadata(&full) {
            if meta.is_file() {
                let _ = fs::remove_file(&full);
            }
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Manifest load/save and path mapping

pub fn load_manifest(hub: &Path, id: &str) -> Result<SnapshotManifest, String> {
    check_id(id)?;
    let path = manifest_path(hub, id);
    let text = fs::read_to_string(&path).map_err(|e| {
        format!(
            "snapshot {} manifest not found at {}: {}",
            id,
            path.display(),
            e
        )
    })?;
    let manifest: SnapshotManifest = serde_json::from_str(&text)
        .map_err(|e| format!("cannot parse snapshot manifest {}: {}", path.display(), e))?;
    if manifest.schema != SCHEMA {
        return Err(format!(
            "snapshot {} manifest schema {} is not supported (expected {})",
            id, manifest.schema, SCHEMA
        ));
    }
    if manifest.id != id {
        return Err(format!(
            "snapshot manifest id {} does not match requested id {}",
            manifest.id, id
        ));
    }
    Ok(manifest)
}

fn load_base_manifest(hub: &Path, id: &str) -> Result<SnapshotManifest, String> {
    let path = result_dir(hub, id).join("base.json");
    if path.is_file() {
        let text = fs::read_to_string(&path)
            .map_err(|e| format!("cannot read {}: {}", path.display(), e))?;
        let manifest: SnapshotManifest = serde_json::from_str(&text)
            .map_err(|e| format!("cannot parse {}: {}", path.display(), e))?;
        if manifest.schema != SCHEMA {
            return Err(format!("unsupported snapshot schema in {}", path.display()));
        }
        return Ok(manifest);
    }
    load_manifest(hub, id)
}

pub fn load_patch(hub: &Path, id: &str) -> Result<ReturnPatch, String> {
    check_id(id)?;
    let path = result_dir(hub, id).join("return.json");
    let text = fs::read_to_string(&path).map_err(|e| {
        format!(
            "no return patch for snapshot {} at {}: {}",
            id,
            path.display(),
            e
        )
    })?;
    let patch: ReturnPatch = serde_json::from_str(&text)
        .map_err(|e| format!("cannot parse return patch {}: {}", path.display(), e))?;
    if patch.schema != SCHEMA {
        return Err(format!(
            "return patch schema {} is not supported (expected {})",
            patch.schema, SCHEMA
        ));
    }
    if patch.base_snapshot_id != id {
        return Err(format!(
            "return patch snapshot id {} does not match {}",
            patch.base_snapshot_id, id
        ));
    }
    Ok(patch)
}

fn save_patch(hub: &Path, id: &str, patch: &ReturnPatch) -> Result<(), String> {
    let dir = result_dir(hub, id);
    fs::create_dir_all(&dir).map_err(|e| format!("cannot create {}: {}", dir.display(), e))?;
    let path = dir.join("return.json");
    let text = serde_json::to_string_pretty(patch).map_err(|e| e.to_string())?;
    fs::write(&path, text).map_err(|e| format!("cannot write {}: {}", path.display(), e))
}

fn local_root_of(manifest: &SnapshotManifest) -> Option<String> {
    for entry in &manifest.path_map {
        if !entry.local_root.trim().is_empty() {
            return Some(entry.local_root.clone());
        }
        if !entry.local_path.trim().is_empty() {
            return Some(entry.local_path.clone());
        }
    }
    None
}

fn path_tail(child: &str, root: &str) -> Option<String> {
    let c = norm_parts(Path::new(child));
    let r = norm_parts(Path::new(root));
    if c.len() < r.len() {
        return None;
    }
    for (a, b) in c.iter().zip(r.iter()) {
        if a != b {
            return None;
        }
    }
    let tail = c[r.len()..].join("/");
    Some(tail)
}

/// Map an absolute hub workspace path back to the local home path using the
/// snapshot `path_map`. Fails when the path is outside the hub root.
pub fn map_hub_to_local_in(manifest: &SnapshotManifest, hub_path: &str) -> Result<String, String> {
    if manifest.path_map.is_empty() {
        return Err("snapshot manifest has no path map".to_string());
    }
    for entry in &manifest.path_map {
        let Some(tail) = path_tail(hub_path, &entry.hub_root) else {
            continue;
        };
        let base = if !entry.local_root.trim().is_empty() {
            &entry.local_root
        } else {
            &entry.local_path
        };
        if base.trim().is_empty() {
            return Err("path map entry has no local path".to_string());
        }
        let mut out = PathBuf::from(base);
        if !tail.is_empty() {
            for part in tail.split('/') {
                if part == ".." {
                    return Err(format!("unsafe path outside hub root: {}", hub_path));
                }
                out.push(part);
            }
        }
        return Ok(files::clean_path(&out));
    }
    Err(format!(
        "path is outside the hub workspace root: {}",
        hub_path
    ))
}

/// Map a local home path to the hub workspace path using the snapshot path map.
pub fn map_local_to_hub_in(manifest: &SnapshotManifest, local_path: &str) -> Result<String, String> {
    if manifest.path_map.is_empty() {
        return Err("snapshot manifest has no path map".to_string());
    }
    for entry in &manifest.path_map {
        let base = if !entry.local_root.trim().is_empty() {
            &entry.local_root
        } else {
            &entry.local_path
        };
        let Some(tail) = path_tail(local_path, base) else {
            continue;
        };
        if entry.hub_root.trim().is_empty() {
            return Err("path map entry has no hub root".to_string());
        }
        let mut out = PathBuf::from(&entry.hub_root);
        if !tail.is_empty() {
            for part in tail.split('/') {
                if part == ".." {
                    return Err(format!("unsafe path outside local root: {}", local_path));
                }
                out.push(part);
            }
        }
        return Ok(files::clean_path(&out));
    }
    Err(format!(
        "path is outside the snapshot local root: {}",
        local_path
    ))
}

pub fn map_hub_to_local(hub: &Path, id: &str, hub_path: &str) -> Result<String, String> {
    let manifest = load_manifest(hub, id)?;
    map_hub_to_local_in(&manifest, hub_path)
}

pub fn map_local_to_hub(hub: &Path, id: &str, local_path: &str) -> Result<String, String> {
    let manifest = load_manifest(hub, id)?;
    map_local_to_hub_in(&manifest, local_path)
}

// ---------------------------------------------------------------------------
// Pack

static ID_SEQ: AtomicU64 = AtomicU64::new(0);

fn generate_id(hub: &Path, root_name: &str) -> String {
    let mut base = String::new();
    for c in root_name.chars() {
        if c.is_ascii_alphanumeric() {
            base.push(c.to_ascii_lowercase());
        } else if !base.ends_with('-') {
            base.push('-');
        }
        if base.len() >= 16 {
            break;
        }
    }
    let base = base.trim_matches('-').to_string();
    let base = if base.is_empty() {
        "project".to_string()
    } else {
        base
    };
    loop {
        let seq = ID_SEQ.fetch_add(1, Ordering::Relaxed);
        let id = format!("snap-{}-{}-{}", base, store::now(), seq);
        if !workspace_dir(hub, &id).exists() {
            return id;
        }
    }
}

fn read_project_id(root: &Path) -> Option<String> {
    let raw = fs::read_to_string(root.join(".freebuff").join("project-id")).ok()?;
    let t = raw.trim().to_string();
    if t.is_empty() {
        None
    } else {
        Some(t)
    }
}

/// Pack a project folder into a hub snapshot workspace.
pub fn pack_snapshot(root: &Path, project_id: &str, hub: &Path) -> Result<SnapshotManifest, String> {
    pack_snapshot_with_id(root, project_id, hub, None)
}

/// Pack with an explicit snapshot id (otherwise `snap-<name>-<time>-<n>`).
pub fn pack_snapshot_with_id(
    root: &Path,
    project_id: &str,
    hub: &Path,
    id: Option<&str>,
) -> Result<SnapshotManifest, String> {
    if !root.is_dir() {
        return Err(format!(
            "project folder not found or not a folder: {}",
            root.display()
        ));
    }
    let src = canonical_or_absolute(root);
    let src = PathBuf::from(files::clean_path(&src));
    let root_name = src
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "project".to_string());
    let project_id = if project_id.trim().is_empty() {
        read_project_id(&src).unwrap_or_else(|| root_name.to_ascii_lowercase())
    } else {
        project_id.trim().to_string()
    };
    let id = match id {
        Some(v) => {
            check_id(v)?;
            v.to_string()
        }
        None => generate_id(hub, &root_name),
    };

    let ws = workspace_dir(hub, &id);
    if ws.exists() {
        return Err(format!(
            "snapshot {} already exists in {}; choose another id or discard it first",
            id,
            hub.display()
        ));
    }

    // Validate and collect the whole working tree before creating anything.
    let mut walked: Vec<WalkedFile> = Vec::new();
    let mut total_bytes = 0u64;
    walk_pack(&src, "", &mut walked, &mut total_bytes)?;
    walked.sort_by(|a, b| a.rel.cmp(&b.rel));
    let mut packed: Vec<(WalkedFile, Vec<u8>)> = Vec::with_capacity(walked.len());
    let mut files_out: Vec<SnapshotFile> = Vec::with_capacity(walked.len());
    for w in walked {
        let data = fs::read(&w.full)
            .map_err(|e| format!("cannot read {} in {}: {}", w.rel, src.display(), e))?;
        files_out.push(SnapshotFile {
            path: w.rel.clone(),
            size: data.len() as u64,
            sha256: sha256_hex(&data),
            mode: w.mode,
            mtime: w.mtime,
        });
        packed.push((w, data));
    }
    let total_bytes: u64 = files_out.iter().map(|f| f.size).sum();

    let meta_dir = ws.join(META_DIR);
    let result = (|| -> Result<SnapshotManifest, String> {
        fs::create_dir_all(&meta_dir)
            .map_err(|e| format!("cannot create snapshot folder {}: {}", meta_dir.display(), e))?;

        let git_info = detect_git(&src);
        let kind: String;
        let mut base_commit: Option<String> = None;
        let mut bundle_ref: Option<String> = None;
        let mut archive_ref: Option<String> = None;

        if let Some((commit, branch)) = git_info {
            kind = KIND_GIT.to_string();
            base_commit = Some(commit);
            let bundle = meta_dir.join(BUNDLE_FILE);
            let bundle_s = bundle.to_string_lossy().to_string();
            git_ok(Some(&src), &["bundle", "create", "-q", &bundle_s, "--all"])?;
            git_ok(Some(&src), &["bundle", "verify", &bundle_s])?;
            bundle_ref = Some(format!("workspaces/{}/{}/{}", id, META_DIR, BUNDLE_FILE));

            git_ok(Some(&ws), &["init", "-q"])?;
            git_ok(Some(&ws), &["fetch", "-q", &bundle_s, "HEAD"])?;
            if branch == "HEAD" || branch.trim().is_empty() {
                git_ok(Some(&ws), &["checkout", "-q", "--detach", "FETCH_HEAD"])?;
            } else {
                git_ok(Some(&ws), &["checkout", "-q", "-B", &branch, "FETCH_HEAD"])?;
            }
            let manifest_paths: BTreeSet<String> =
                files_out.iter().map(|f| f.path.clone()).collect();
            cleanup_git_workspace(&ws, &manifest_paths)?;
            write_packed_files(&ws, &packed, &files_out)?;
        } else {
            kind = KIND_TAR.to_string();
            let tar = meta_dir.join(ARCHIVE_FILE);
            let tar_entries: Vec<(String, &[u8], u32)> = packed
                .iter()
                .map(|(w, data)| (w.rel.clone(), data.as_slice(), w.mode))
                .collect();
            write_tar_files(&tar_entries, &tar)?;
            archive_ref = Some(format!("workspaces/{}/{}/{}", id, META_DIR, ARCHIVE_FILE));
            let entries = read_tar(&tar)?;
            extract_tar_entries(&ws, entries, &files_out)?;
        }

        let hub_root = files::clean_path(&canonical_or_absolute(&ws));
        let local_root = files::clean_path(&src);
        let path_map = vec![PathMapEntry {
            hub_path: hub_root.clone(),
            local_path: local_root.clone(),
            local_root,
            hub_root,
        }];
        let mut manifest = SnapshotManifest {
            schema: SCHEMA,
            id: id.clone(),
            project_id,
            kind,
            root_name,
            created: store::now(),
            base_commit,
            bundle_ref,
            archive_ref,
            total_files: files_out.len() as u64,
            total_bytes,
            files: files_out.clone(),
            excludes: default_excludes(),
            path_map,
            sha256: String::new(),
        };
        manifest.sha256 = manifest_hash(&manifest);
        let manifest_text = serde_json::to_string_pretty(&manifest).map_err(|e| e.to_string())?;
        let manifest_file = manifest_path(hub, &id);
        fs::write(&manifest_file, manifest_text)
            .map_err(|e| format!("cannot write {}: {}", manifest_file.display(), e))?;

        // Prove the workspace matches the manifest before reporting success.
        let report = verify_workspace_at(hub, &id, &manifest)?;
        if !report.ok {
            return Err(format!(
                "snapshot workspace failed verification: {}",
                report.message
            ));
        }
        Ok(manifest)
    })();

    if result.is_err() {
        let _ = fs::remove_dir_all(&ws);
    }
    result
}

// ---------------------------------------------------------------------------
// Verify

fn verify_workspace_at(
    hub: &Path,
    id: &str,
    manifest: &SnapshotManifest,
) -> Result<VerifyReport, String> {
    let ws = workspace_dir(hub, id);
    let manifest_ok = manifest_hash(manifest) == manifest.sha256;
    // Prove the bundle or tar archive still exists (and the bundle verifies).
    let mut artifact_missing: Vec<String> = Vec::new();
    if let Some(r) = &manifest.bundle_ref {
        match resolve_hub_ref(hub, r) {
            Ok(p) if p.is_file() => {
                let out = run_git(Some(&ws), &["bundle", "verify", &p.to_string_lossy()])?;
                if !out.status.success() {
                    artifact_missing.push(r.clone());
                }
            }
            _ => artifact_missing.push(r.clone()),
        }
    }
    if let Some(r) = &manifest.archive_ref {
        match resolve_hub_ref(hub, r) {
            Ok(p) if p.is_file() => {}
            _ => artifact_missing.push(r.clone()),
        }
    }
    let current = scan_tree(&ws)?;
    let current_map: BTreeMap<&str, &ScannedFile> =
        current.iter().map(|f| (f.rel.as_str(), f)).collect();
    let mut missing: Vec<String> = Vec::new();
    let mut mismatched: Vec<String> = Vec::new();
    let mut checked = 0usize;
    for base in &manifest.files {
        checked += 1;
        match current_map.get(base.path.as_str()) {
            None => missing.push(base.path.clone()),
            Some(cur) => {
                if cur.size != base.size || cur.sha256 != base.sha256 {
                    mismatched.push(base.path.clone());
                }
            }
        }
    }
    let base_paths: BTreeSet<&str> = manifest.files.iter().map(|f| f.path.as_str()).collect();
    let mut extra: Vec<String> = current
        .iter()
        .filter(|f| !base_paths.contains(f.rel.as_str()))
        .map(|f| f.rel.clone())
        .collect();
    extra.sort();
    missing.extend(artifact_missing);
    let ok = manifest_ok && missing.is_empty() && mismatched.is_empty();
    let message = if ok {
        format!("workspace matches manifest: {} file(s) verified", checked)
    } else {
        let mut parts: Vec<String> = Vec::new();
        if !manifest_ok {
            parts.push("manifest hash mismatch".to_string());
        }
        if !missing.is_empty() {
            parts.push(format!("missing: {}", missing.join(", ")));
        }
        if !mismatched.is_empty() {
            parts.push(format!("checksum mismatch: {}", mismatched.join(", ")));
        }
        parts.join("; ")
    };
    Ok(VerifyReport {
        snapshot_id: id.to_string(),
        ok,
        manifest_ok,
        checked,
        missing,
        mismatched,
        extra,
        message,
    })
}

/// Verify that the hub workspace files and payload match the snapshot manifest.
pub fn verify_workspace(hub: &Path, id: &str) -> Result<VerifyReport, String> {
    let manifest = load_manifest(hub, id)?;
    verify_workspace_at(hub, id, &manifest)
}

// ---------------------------------------------------------------------------
// Return patch

fn home_conflict(
    home_root: &Path,
    base: Option<&SnapshotFile>,
    rel: &str,
) -> Result<bool, String> {
    let Some(rel_path) = safe_rel(rel) else {
        return Err(format!("unsafe path in snapshot patch: {}", rel));
    };
    let home = home_root.join(rel_path);
    match base {
        Some(base) => match fs::symlink_metadata(&home) {
            Ok(m) if m.is_file() => {
                let (sha, size) = sha256_file(&home)?;
                Ok(sha != base.sha256 || size != base.size)
            }
            Ok(_) => Ok(true),
            Err(_) => Ok(true),
        },
        None => match fs::symlink_metadata(&home) {
            Ok(_) => Ok(true),
            Err(_) => Ok(false),
        },
    }
}

/// Compare the hub workspace with the base manifest, save the returned files,
/// artifacts and `ReturnPatch` under `<hub>/results/<id>/`, and return it.
/// The home copy is not changed.
pub fn return_patch(hub: &Path, id: &str) -> Result<ReturnPatch, String> {
    let manifest = load_manifest(hub, id)?;
    let ws = workspace_dir(hub, id);
    if !ws.is_dir() {
        return Err(format!(
            "hub workspace for snapshot {} not found at {}",
            id,
            ws.display()
        ));
    }
    let existing = result_dir(hub, id).join("return.json");
    if existing.is_file() {
        let state = load_patch(hub, id)
            .map(|p| p.apply_state)
            .unwrap_or_else(|_| "unknown".to_string());
        return Err(format!(
            "a return patch already exists for snapshot {} (state: {}); apply or discard it first",
            id, state
        ));
    }

    let base_map: BTreeMap<&str, &SnapshotFile> =
        manifest.files.iter().map(|f| (f.path.as_str(), f)).collect();
    let current = scan_tree(&ws)?;
    let current_map: BTreeMap<&str, &ScannedFile> =
        current.iter().map(|f| (f.rel.as_str(), f)).collect();

    let mut changed: Vec<SnapshotFile> = Vec::new();
    let mut added: Vec<SnapshotFile> = Vec::new();
    for cur in &current {
        let entry = SnapshotFile {
            path: cur.rel.clone(),
            size: cur.size,
            sha256: cur.sha256.clone(),
            mode: cur.mode,
            mtime: cur.mtime,
        };
        match base_map.get(cur.rel.as_str()) {
            Some(base) => {
                if base.sha256 != cur.sha256 || base.size != cur.size {
                    changed.push(entry);
                }
            }
            None => added.push(entry),
        }
    }
    let mut deleted: Vec<String> = manifest
        .files
        .iter()
        .filter(|f| !current_map.contains_key(f.path.as_str()))
        .map(|f| f.path.clone())
        .collect();
    deleted.sort();

    let artifacts = scan_tree(&ws.join(ARTIFACT_DIR))?;

    let local_root = local_root_of(&manifest);
    let mut conflicts: Vec<String> = Vec::new();
    if let Some(root) = &local_root {
        let home_root = PathBuf::from(root);
        for f in changed.iter().chain(added.iter()) {
            if safe_rel(&f.path).is_none() {
                return Err(format!("unsafe path in workspace: {}", f.path));
            }
            if home_conflict(&home_root, base_map.get(f.path.as_str()).copied(), &f.path)? {
                conflicts.push(f.path.clone());
            }
        }
    }

    let rdir = result_dir(hub, id);
    let files_dir = rdir.join("files");
    let artifacts_dir = rdir.join("artifacts");
    if rdir.exists() {
        fs::remove_dir_all(&rdir)
            .map_err(|e| format!("cannot reset results folder {}: {}", rdir.display(), e))?;
    }
    fs::create_dir_all(&files_dir)
        .map_err(|e| format!("cannot create results folder {}: {}", files_dir.display(), e))?;

    // Save returned file bodies so Apply writes the exact reviewed bytes.
    for f in changed.iter().chain(added.iter()) {
        let rel = safe_rel(&f.path).ok_or_else(|| format!("unsafe path: {}", f.path))?;
        let src = ws.join(&rel);
        let data = fs::read(&src)
            .map_err(|e| format!("cannot read workspace file {}: {}", f.path, e))?;
        if data.len() as u64 != f.size || sha256_hex(&data) != f.sha256 {
            return Err(format!(
                "workspace file {} changed while building the return patch",
                f.path
            ));
        }
        let dst = files_dir.join(&rel);
        if let Some(parent) = dst.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("cannot create {}: {}", parent.display(), e))?;
        }
        fs::write(&dst, data).map_err(|e| format!("cannot save returned {}: {}", f.path, e))?;
    }
    if !artifacts.is_empty() {
        fs::create_dir_all(&artifacts_dir)
            .map_err(|e| format!("cannot create {}: {}", artifacts_dir.display(), e))?;
    }
    for a in &artifacts {
        let rel = safe_rel(&a.rel).ok_or_else(|| format!("unsafe artifact path: {}", a.rel))?;
        let src = ws.join(ARTIFACT_DIR).join(&rel);
        let data = fs::read(&src)
            .map_err(|e| format!("cannot read artifact {}: {}", a.rel, e))?;
        if data.len() as u64 != a.size || sha256_hex(&data) != a.sha256 {
            return Err(format!(
                "artifact {} changed while building the return patch",
                a.rel
            ));
        }
        let dst = artifacts_dir.join(&rel);
        if let Some(parent) = dst.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("cannot create {}: {}", parent.display(), e))?;
        }
        fs::write(&dst, data).map_err(|e| format!("cannot save artifact {}: {}", a.rel, e))?;
    }

    let base_text = serde_json::to_string_pretty(&manifest).map_err(|e| e.to_string())?;
    let base_path = rdir.join("base.json");
    fs::write(&base_path, base_text)
        .map_err(|e| format!("cannot write {}: {}", base_path.display(), e))?;

    let patch = ReturnPatch {
        schema: SCHEMA,
        base_snapshot_id: id.to_string(),
        changed,
        added,
        deleted,
        patch_ref: Some(format!("results/{}/return.json", id)),
        artifacts: artifacts
            .iter()
            .map(|a| SnapshotFile {
                path: a.rel.clone(),
                size: a.size,
                sha256: a.sha256.clone(),
                mode: a.mode,
                mtime: a.mtime,
            })
            .collect(),
        conflicts,
        apply_state: "pending".to_string(),
    };
    save_patch(hub, id, &patch)?;
    Ok(patch)
}

// ---------------------------------------------------------------------------
// Apply and discard

/// Apply a pending return patch to the home copy after a human accept. Changed
/// and added files are written; deletions and artifacts are never applied.
/// Refuses and writes nothing on conflicts, unsafe paths or checksum mismatch.
pub fn apply_return(hub: &Path, id: &str) -> Result<ApplyReport, String> {
    let mut patch = load_patch(hub, id)?;
    if patch.apply_state != "pending" {
        return Err(format!(
            "return patch for snapshot {} is {}; only a pending patch can be applied",
            id, patch.apply_state
        ));
    }
    let base = load_base_manifest(hub, id)?;
    let local_root = local_root_of(&base).ok_or_else(|| {
        format!(
            "snapshot {} has no local path map; cannot apply the patch",
            id
        )
    })?;
    let root = PathBuf::from(&local_root);
    if !root.is_dir() {
        return Err(format!(
            "home folder not found: {}; nothing applied",
            local_root
        ));
    }
    let base_map: BTreeMap<&str, &SnapshotFile> =
        base.files.iter().map(|f| (f.path.as_str(), f)).collect();

    // Check every returned path before writing anything.
    let mut conflicts: Vec<String> = Vec::new();
    for f in patch.changed.iter().chain(patch.added.iter()) {
        if safe_rel(&f.path).is_none() {
            return Err(format!(
                "unsafe path in return patch: {}; nothing applied",
                f.path
            ));
        }
        if path_excluded(&f.path) {
            return Err(format!(
                "protected path {} is not allowed in a return patch; nothing applied",
                f.path
            ));
        }
        if f.sha256.len() != 64 || !f.sha256.chars().all(|c| c.is_ascii_hexdigit()) {
            return Err(format!(
                "invalid checksum in return patch for {}; nothing applied",
                f.path
            ));
        }
        if home_conflict(&root, base_map.get(f.path.as_str()).copied(), &f.path)? {
            if !conflicts.contains(&f.path) {
                conflicts.push(f.path.clone());
            }
        }
    }
    for c in &patch.conflicts {
        if !conflicts.contains(c) {
            conflicts.push(c.clone());
        }
    }
    if !conflicts.is_empty() {
        patch.conflicts = conflicts.clone();
        save_patch(hub, id, &patch)?;
        return Err(format!(
            "apply refused: the home copy changed since the snapshot for {} path(s): {}; nothing applied",
            conflicts.len(),
            conflicts.join(", ")
        ));
    }

    // Validate returned bodies before the first write.
    let files_dir = result_dir(hub, id).join("files");
    let mut writes: Vec<(String, PathBuf, Vec<u8>, u32)> = Vec::new();
    for f in patch.changed.iter().chain(patch.added.iter()) {
        let rel = safe_rel(&f.path).ok_or_else(|| {
            format!("unsafe path in return patch: {}; nothing applied", f.path)
        })?;
        let src = files_dir.join(&rel);
        let data = fs::read(&src).map_err(|e| {
            format!(
                "returned file {} is missing from the results folder: {}; nothing applied",
                f.path, e
            )
        })?;
        if data.len() as u64 != f.size || sha256_hex(&data) != f.sha256 {
            return Err(format!(
                "returned file {} does not match its checksum; nothing applied",
                f.path
            ));
        }
        writes.push((f.path.clone(), root.join(&rel), data, f.mode));
    }

    let mut written: Vec<String> = Vec::new();
    for (rel, dst, data, mode) in &writes {
        if let Some(parent) = dst.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("cannot create folder for {}: {}", rel, e))?;
        }
        fs::write(dst, data).map_err(|e| format!("cannot write {}: {}", rel, e))?;
        set_mode(dst, *mode);
        written.push(rel.clone());
    }

    // Checksums on the home copy must match the patch after the writes.
    for f in patch.changed.iter().chain(patch.added.iter()) {
        let rel = safe_rel(&f.path).ok_or_else(|| format!("unsafe path: {}", f.path))?;
        let home = root.join(&rel);
        let (sha, size) = sha256_file(&home)
            .map_err(|e| format!("cannot verify {} after apply: {}", f.path, e))?;
        if sha != f.sha256 || size != f.size {
            return Err(format!(
                "checksum mismatch after apply for {}; check the home copy",
                f.path
            ));
        }
    }

    patch.apply_state = "applied".to_string();
    save_patch(hub, id, &patch)?;

    let deleted_not_applied = patch.deleted.clone();
    let artifacts_not_applied: Vec<String> =
        patch.artifacts.iter().map(|a| a.path.clone()).collect();
    let message = format!(
        "Applied {} file(s) to the home copy; {} deletion(s) listed but not applied; {} artifact(s) not applied.",
        written.len(),
        deleted_not_applied.len(),
        artifacts_not_applied.len()
    );
    Ok(ApplyReport {
        snapshot_id: id.to_string(),
        applied: true,
        apply_state: patch.apply_state,
        written,
        deleted_not_applied,
        artifacts_not_applied,
        message,
    })
}

/// Discard a pending return patch: removes the hub workspace and returned files,
/// marks the patch `discarded`, and leaves the home copy untouched.
pub fn discard_return(hub: &Path, id: &str) -> Result<ReturnPatch, String> {
    let mut patch = load_patch(hub, id)?;
    if patch.apply_state == "applied" {
        return Err(format!(
            "return patch for snapshot {} is already applied; discard refused (home files were changed)",
            id
        ));
    }
    if patch.apply_state == "pending" {
        patch.apply_state = "discarded".to_string();
        save_patch(hub, id, &patch)?;
    }
    let rdir = result_dir(hub, id);
    let _ = fs::remove_dir_all(rdir.join("files"));
    let _ = fs::remove_dir_all(rdir.join("artifacts"));
    let _ = fs::remove_dir_all(workspace_dir(hub, id));
    Ok(patch)
}

// ---------------------------------------------------------------------------
// Tests

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::SystemTime;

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
                "fbx-hub-snapshot-test-{}-{}-{}",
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
    fn sha256_matches_known_vectors() {
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(sha256_hex(b"abc").len(), 64);
        // A multi-block message exercises padding and length encoding.
        let long = vec![b'a'; 1000];
        assert_eq!(sha256_hex(&long).len(), 64);
    }

    #[test]
    fn git_snapshot_round_trips_with_excludes_and_mapping() {
        let root = TestDir::new("git-round");
        let src = root.path.join("proj");
        let hub = root.path.join("hub");
        init_repo(&src, "main");
        fs::create_dir_all(src.join("src")).unwrap();
        fs::write(src.join("src").join("main.txt"), "one\n").unwrap();
        fs::write(src.join("old.txt"), "old\n").unwrap();
        fs::write(src.join(".env"), "SECRET=top\n").unwrap();
        let c1 = commit_all(&src, "first");

        // Dirty working tree: modified, deleted, untracked and excluded files.
        fs::write(src.join("src").join("main.txt"), "two\n").unwrap();
        fs::remove_file(src.join("old.txt")).unwrap();
        fs::create_dir_all(src.join("nested")).unwrap();
        fs::write(src.join("nested").join("note.md"), "nested\n").unwrap();
        fs::create_dir_all(src.join("node_modules").join("pkg")).unwrap();
        fs::write(src.join("node_modules").join("pkg").join("index.js"), "cache\n").unwrap();
        fs::create_dir_all(src.join("target").join("debug")).unwrap();
        fs::write(src.join("target").join("debug").join("app.exe"), "cache\n").unwrap();
        fs::create_dir_all(src.join("profiles").join("acct1")).unwrap();
        fs::write(src.join("profiles").join("acct1").join("state.json"), "login\n").unwrap();
        fs::write(src.join("debug.log"), "log line\n").unwrap();
        fs::write(src.join("secrets.json"), "{\"k\":1}\n").unwrap();

        let manifest = pack_snapshot(&src, "demo", &hub).unwrap();
        assert_eq!(manifest.schema, SCHEMA);
        assert_eq!(manifest.kind, KIND_GIT);
        assert_eq!(manifest.project_id, "demo");
        assert_eq!(manifest.root_name, "proj");
        assert_eq!(manifest.base_commit.as_deref(), Some(c1.as_str()));
        assert!(manifest.bundle_ref.is_some());
        assert!(manifest.archive_ref.is_none());
        assert_eq!(manifest.sha256.len(), 64);
        assert_eq!(manifest.sha256, manifest_hash(&manifest));
        assert_eq!(manifest.total_files, manifest.files.len() as u64);
        let paths: Vec<&str> = manifest.files.iter().map(|f| f.path.as_str()).collect();
        assert!(paths.contains(&"src/main.txt"));
        assert!(paths.contains(&"nested/note.md"));
        assert!(!paths.contains(&"old.txt"), "deleted working file not packed");
        assert!(!paths.iter().any(|p| p.contains("node_modules")));
        assert!(!paths.iter().any(|p| p.contains("target/")));
        assert!(!paths.iter().any(|p| p.contains("profiles")));
        assert!(!paths.contains(&".env"));
        assert!(!paths.contains(&"debug.log"));
        assert!(!paths.contains(&"secrets.json"));
        assert!(manifest.excludes.iter().any(|e| e == "node_modules"));
        assert!(manifest.excludes.iter().any(|e| e == "*.log"));

        let report = verify_workspace(&hub, &manifest.id).unwrap();
        assert!(report.ok, "{}", report.message);
        assert!(report.manifest_ok);

        let ws = workspace_dir(&hub, &manifest.id);
        assert_eq!(git(&["rev-parse", "HEAD"], &ws), c1);
        assert_eq!(
            fs::read_to_string(ws.join("src").join("main.txt")).unwrap(),
            "two\n"
        );
        assert!(ws.join("nested").join("note.md").exists());
        assert!(!ws.join("old.txt").exists(), "dirty deletion removed from workspace");
        assert!(!ws.join(".env").exists(), "tracked secret stays out of workspace tree");
        assert!(!ws.join("node_modules").exists());
        assert!(!ws.join("target").exists());
        assert!(!ws.join("profiles").exists());
        assert!(!ws.join("debug.log").exists());
        assert!(!ws.join("secrets.json").exists());

        // Path map: hub path maps back to the local home path.
        let local_root = files::clean_path(&canonical_or_absolute(&src));
        let hub_file = files::clean_path(&canonical_or_absolute(&ws.join("src").join("main.txt")));
        let mapped = map_hub_to_local(&hub, &manifest.id, &hub_file).unwrap();
        assert_eq!(
            norm_parts(Path::new(&mapped)),
            norm_parts(&Path::new(&local_root).join("src").join("main.txt"))
        );
        let mapped_hub = map_local_to_hub(&hub, &manifest.id, &mapped).unwrap();
        assert_eq!(
            norm_parts(Path::new(&mapped_hub)),
            norm_parts(Path::new(&hub_file))
        );
        assert!(map_hub_to_local(&hub, &manifest.id, &files::clean_path(&root.path)).is_err());

        // The hub changes files: one modified, one added, one deleted, plus
        // excluded files and an artifact.
        fs::write(ws.join("src").join("main.txt"), "three from hub\n").unwrap();
        fs::write(ws.join("from-hub.txt"), "new from hub\n").unwrap();
        fs::remove_file(ws.join("nested").join("note.md")).unwrap();
        fs::write(ws.join(".env"), "SECRET=hub\n").unwrap();
        fs::write(ws.join("debug.log"), "hub log\n").unwrap();
        fs::create_dir_all(ws.join("node_modules")).unwrap();
        fs::write(ws.join("node_modules").join("x.js"), "cache\n").unwrap();
        fs::create_dir_all(ws.join(ARTIFACT_DIR)).unwrap();
        fs::write(ws.join(ARTIFACT_DIR).join("report.txt"), "artifact data\n").unwrap();

        let patch = return_patch(&hub, &manifest.id).unwrap();
        assert_eq!(patch.schema, SCHEMA);
        assert_eq!(patch.base_snapshot_id, manifest.id);
        assert_eq!(patch.apply_state, "pending");
        assert!(patch.conflicts.is_empty(), "conflicts: {:?}", patch.conflicts);
        let changed: Vec<&str> = patch.changed.iter().map(|f| f.path.as_str()).collect();
        let added: Vec<&str> = patch.added.iter().map(|f| f.path.as_str()).collect();
        assert_eq!(changed, vec!["src/main.txt"]);
        assert_eq!(added, vec!["from-hub.txt"]);
        assert_eq!(patch.deleted, vec!["nested/note.md"]);
        assert_eq!(patch.artifacts.len(), 1);
        assert_eq!(patch.artifacts[0].path, "report.txt");
        assert!(!changed.iter().any(|p| p.starts_with('.') || p.contains("debug.log")));
        assert!(!added.iter().any(|p| p.contains(".env") || p.contains("node_modules")));
        assert!(patch.patch_ref.is_some());
        // Returned copies exist under results.
        assert!(result_dir(&hub, &manifest.id).join("files").join("from-hub.txt").is_file());
        assert!(result_dir(&hub, &manifest.id).join("artifacts").join("report.txt").is_file());

        // Home copy is unchanged until apply.
        assert_eq!(fs::read_to_string(src.join("src").join("main.txt")).unwrap(), "two\n");
        assert!(!src.join("from-hub.txt").exists());
        assert_eq!(fs::read_to_string(src.join("nested").join("note.md")).unwrap(), "nested\n");
        assert_eq!(fs::read_to_string(src.join(".env")).unwrap(), "SECRET=top\n");

        let apply = apply_return(&hub, &manifest.id).unwrap();
        assert!(apply.applied);
        assert_eq!(apply.apply_state, "applied");
        assert_eq!(apply.written.len(), 2);
        assert_eq!(apply.deleted_not_applied, vec!["nested/note.md"]);
        assert_eq!(apply.artifacts_not_applied, vec!["report.txt"]);
        // Home has the accepted changes, checksums match, deletion not applied.
        assert_eq!(
            fs::read_to_string(src.join("src").join("main.txt")).unwrap(),
            "three from hub\n"
        );
        assert_eq!(
            fs::read_to_string(src.join("from-hub.txt")).unwrap(),
            "new from hub\n"
        );
        assert_eq!(fs::read_to_string(src.join("nested").join("note.md")).unwrap(), "nested\n");
        assert_eq!(fs::read_to_string(src.join(".env")).unwrap(), "SECRET=top\n");
        assert_eq!(
            fs::read_to_string(src.join("debug.log")).unwrap(),
            "log line\n"
        );
        assert!(!src.join("node_modules").join("x.js").exists());
        assert!(!src.join("report.txt").exists());
        let patch2 = load_patch(&hub, &manifest.id).unwrap();
        let changed_file = patch2.changed.iter().find(|f| f.path == "src/main.txt").unwrap();
        let (sha, size) = sha256_file(&src.join("src").join("main.txt")).unwrap();
        assert_eq!(sha, changed_file.sha256);
        assert_eq!(size, changed_file.size);

        // A second apply is refused.
        assert!(apply_return(&hub, &manifest.id).is_err());
        // Discard after apply is refused.
        assert!(discard_return(&hub, &manifest.id).is_err());
    }

    #[test]
    fn non_git_folder_uses_deterministic_tar_and_round_trips() {
        let root = TestDir::new("tar-round");
        let src = root.path.join("plain");
        let hub = root.path.join("hub");
        fs::create_dir_all(src.join("assets")).unwrap();
        fs::write(src.join("index.txt"), "hello\n").unwrap();
        fs::write(src.join("assets").join("logo.bin"), [0u8, 1, 2, 255]).unwrap();
        // Long path to exercise the ustar prefix field (more than 100 bytes).
        let deep = format!("deep/{}/file.txt", "a".repeat(90));
        fs::create_dir_all(src.join("deep").join("a".repeat(90))).unwrap();
        fs::write(src.join(&deep), "deep content\n").unwrap();
        // Excluded paths.
        fs::write(src.join(".env"), "TOKEN=home\n").unwrap();
        fs::write(src.join("debug.log"), "log\n").unwrap();
        fs::write(src.join("secrets.json"), "{}\n").unwrap();
        fs::create_dir_all(src.join("node_modules").join("p")).unwrap();
        fs::write(src.join("node_modules").join("p").join("i.js"), "x\n").unwrap();
        fs::create_dir_all(src.join("profiles").join("a")).unwrap();
        fs::write(src.join("profiles").join("a").join("state.json"), "login\n").unwrap();

        let m1 = pack_snapshot(&src, "", &hub).unwrap();
        assert_eq!(m1.kind, KIND_TAR);
        assert!(m1.base_commit.is_none());
        assert!(m1.bundle_ref.is_none());
        assert!(m1.archive_ref.is_some());
        assert_eq!(m1.project_id, "plain");
        let paths: Vec<&str> = m1.files.iter().map(|f| f.path.as_str()).collect();
        assert!(paths.contains(&"index.txt"));
        assert!(paths.contains(&deep.as_str()));
        assert!(!paths.contains(&".env"));
        assert!(!paths.contains(&"debug.log"));
        assert!(!paths.contains(&"secrets.json"));
        assert!(!paths.iter().any(|p| p.contains("node_modules") || p.contains("profiles")));
        let report = verify_workspace(&hub, &m1.id).unwrap();
        assert!(report.ok, "{}", report.message);
        let ws = workspace_dir(&hub, &m1.id);
        assert_eq!(fs::read(ws.join(&deep)).unwrap(), b"deep content\n");
        assert_eq!(fs::read(ws.join("assets").join("logo.bin")).unwrap(), vec![0u8, 1, 2, 255]);
        assert!(!ws.join(".env").exists());
        assert!(!ws.join("node_modules").exists());

        // Deterministic archive: a second pack of the same folder gives the
        // same tar bytes.
        let m2 = pack_snapshot(&src, "", &hub).unwrap();
        let tar1 = resolve_hub_ref(&hub, m1.archive_ref.as_deref().unwrap()).unwrap();
        let tar2 = resolve_hub_ref(&hub, m2.archive_ref.as_deref().unwrap()).unwrap();
        assert_eq!(fs::read(tar1).unwrap(), fs::read(tar2).unwrap());

        // Modify the hub workspace, add excluded noise, return and apply.
        fs::write(ws.join("index.txt"), "hello hub\n").unwrap();
        fs::write(ws.join("added.txt"), "added\n").unwrap();
        fs::write(ws.join(".env"), "TOKEN=hub\n").unwrap();
        fs::write(ws.join("debug.log"), "hub log\n").unwrap();
        let patch = return_patch(&hub, &m1.id).unwrap();
        let changed: Vec<&str> = patch.changed.iter().map(|f| f.path.as_str()).collect();
        let added: Vec<&str> = patch.added.iter().map(|f| f.path.as_str()).collect();
        assert_eq!(changed, vec!["index.txt"]);
        assert_eq!(added, vec!["added.txt"]);
        assert!(patch.conflicts.is_empty());
        assert_eq!(fs::read_to_string(src.join("index.txt")).unwrap(), "hello\n");
        assert!(!src.join("added.txt").exists());

        let applied = apply_return(&hub, &m1.id).unwrap();
        assert!(applied.applied);
        assert_eq!(fs::read_to_string(src.join("index.txt")).unwrap(), "hello hub\n");
        assert_eq!(fs::read_to_string(src.join("added.txt")).unwrap(), "added\n");
        assert_eq!(fs::read_to_string(src.join(".env")).unwrap(), "TOKEN=home\n");
        assert_eq!(fs::read_to_string(src.join("debug.log")).unwrap(), "log\n");
        let f = patch.added.iter().find(|f| f.path == "added.txt").unwrap();
        assert_eq!(sha256_hex(&fs::read(src.join("added.txt")).unwrap()), f.sha256);
    }

    #[test]
    fn home_change_before_return_is_a_conflict_and_apply_refuses() {
        let root = TestDir::new("conflict");
        let src = root.path.join("proj");
        let hub = root.path.join("hub");
        fs::create_dir_all(&src).unwrap();
        fs::write(src.join("a.txt"), "base\n").unwrap();
        fs::write(src.join("b.txt"), "stay\n").unwrap();
        let m = pack_snapshot(&src, "conflict-demo", &hub).unwrap();
        let ws = workspace_dir(&hub, &m.id);
        fs::write(ws.join("a.txt"), "hub change\n").unwrap();

        // Home changes for the same path after the snapshot.
        fs::write(src.join("a.txt"), "home changed\n").unwrap();
        let patch = return_patch(&hub, &m.id).unwrap();
        assert_eq!(patch.conflicts, vec!["a.txt"]);
        let err = apply_return(&hub, &m.id).unwrap_err();
        assert!(err.contains("apply refused"), "{}", err);
        assert!(err.contains("a.txt"), "{}", err);
        assert_eq!(fs::read_to_string(src.join("a.txt")).unwrap(), "home changed\n");
        assert_eq!(load_patch(&hub, &m.id).unwrap().apply_state, "pending");
    }

    #[test]
    fn home_change_after_return_refuses_apply_and_writes_nothing() {
        let root = TestDir::new("late-change");
        let src = root.path.join("proj");
        let hub = root.path.join("hub");
        fs::create_dir_all(&src).unwrap();
        fs::write(src.join("a.txt"), "base\n").unwrap();
        let m = pack_snapshot(&src, "late-demo", &hub).unwrap();
        let ws = workspace_dir(&hub, &m.id);
        fs::write(ws.join("a.txt"), "hub change\n").unwrap();
        fs::write(ws.join("new.txt"), "new hub file\n").unwrap();
        let patch = return_patch(&hub, &m.id).unwrap();
        assert!(patch.conflicts.is_empty());
        // Home changes after the return patch was built.
        fs::write(src.join("a.txt"), "late home edit\n").unwrap();
        let err = apply_return(&hub, &m.id).unwrap_err();
        assert!(err.contains("apply refused"), "{}", err);
        assert_eq!(fs::read_to_string(src.join("a.txt")).unwrap(), "late home edit\n");
        assert!(!src.join("new.txt").exists(), "no partial apply on a conflict");
    }

    #[test]
    fn added_path_already_on_home_is_a_conflict() {
        let root = TestDir::new("added-conflict");
        let src = root.path.join("proj");
        let hub = root.path.join("hub");
        fs::create_dir_all(&src).unwrap();
        fs::write(src.join("a.txt"), "base\n").unwrap();
        let m = pack_snapshot(&src, "added-demo", &hub).unwrap();
        let ws = workspace_dir(&hub, &m.id);
        fs::write(ws.join("new.txt"), "from hub\n").unwrap();
        fs::write(src.join("new.txt"), "already here\n").unwrap();
        let patch = return_patch(&hub, &m.id).unwrap();
        assert_eq!(patch.conflicts, vec!["new.txt"]);
        let err = apply_return(&hub, &m.id).unwrap_err();
        assert!(err.contains("new.txt"), "{}", err);
        assert_eq!(fs::read_to_string(src.join("new.txt")).unwrap(), "already here\n");
    }

    #[test]
    fn discard_leaves_home_unchanged_and_removes_workspace() {
        let root = TestDir::new("discard");
        let src = root.path.join("proj");
        let hub = root.path.join("hub");
        fs::create_dir_all(&src).unwrap();
        fs::write(src.join("a.txt"), "base\n").unwrap();
        let m = pack_snapshot(&src, "discard-demo", &hub).unwrap();
        let ws = workspace_dir(&hub, &m.id);
        fs::write(ws.join("a.txt"), "hub change\n").unwrap();
        fs::write(ws.join("new.txt"), "new\n").unwrap();
        let patch = return_patch(&hub, &m.id).unwrap();
        assert_eq!(patch.apply_state, "pending");
        let rdir = result_dir(&hub, &m.id);
        assert!(rdir.join("files").join("new.txt").is_file());

        let discarded = discard_return(&hub, &m.id).unwrap();
        assert_eq!(discarded.apply_state, "discarded");
        assert!(!ws.exists(), "hub workspace removed on discard");
        assert!(!rdir.join("files").exists());
        assert!(!rdir.join("artifacts").exists());
        assert_eq!(fs::read_to_string(src.join("a.txt")).unwrap(), "base\n");
        assert!(!src.join("new.txt").exists());
        assert_eq!(load_patch(&hub, &m.id).unwrap().apply_state, "discarded");
        assert!(apply_return(&hub, &m.id).is_err());
        // A second discard is idempotent.
        assert_eq!(discard_return(&hub, &m.id).unwrap().apply_state, "discarded");
    }

    #[test]
    fn verify_detects_workspace_tamper() {
        let root = TestDir::new("verify");
        let src = root.path.join("proj");
        let hub = root.path.join("hub");
        fs::create_dir_all(&src).unwrap();
        fs::write(src.join("a.txt"), "base\n").unwrap();
        let m = pack_snapshot(&src, "verify-demo", &hub).unwrap();
        let ws = workspace_dir(&hub, &m.id);
        fs::write(ws.join("a.txt"), "BASE\n").unwrap();
        let report = verify_workspace(&hub, &m.id).unwrap();
        assert!(!report.ok);
        assert_eq!(report.mismatched, vec!["a.txt"]);
        // New non-excluded workspace file is reported as extra.
        fs::write(ws.join("extra.txt"), "extra\n").unwrap();
        let report2 = verify_workspace(&hub, &m.id).unwrap();
        assert_eq!(report2.extra, vec!["extra.txt"]);
        fs::write(ws.join("a.txt"), "base\n").unwrap();
        let report3 = verify_workspace(&hub, &m.id).unwrap();
        assert!(report3.missing.is_empty());
        assert!(report3.mismatched.is_empty());
    }

    #[test]
    fn unsafe_paths_and_bad_checksums_are_refused() {
        let root = TestDir::new("unsafe");
        let src = root.path.join("proj");
        let hub = root.path.join("hub");
        fs::create_dir_all(&src).unwrap();
        fs::write(src.join("a.txt"), "base\n").unwrap();
        let m = pack_snapshot(&src, "unsafe-demo", &hub).unwrap();
        let ws = workspace_dir(&hub, &m.id);
        fs::write(ws.join("new.txt"), "new\n").unwrap();
        let patch = return_patch(&hub, &m.id).unwrap();

        // Path outside the hub root cannot map to a local path.
        assert!(map_hub_to_local(&hub, &m.id, &files::clean_path(&root.path)).is_err());

        // Tamper the patch with a traversal path: apply refuses and writes nothing.
        let mut bad = patch.clone();
        bad.added[0].path = "../escape.txt".to_string();
        save_patch(&hub, &m.id, &bad).unwrap();
        let err = apply_return(&hub, &m.id).unwrap_err();
        assert!(err.contains("unsafe path"), "{}", err);
        assert!(!root.path.join("escape.txt").exists());
        assert!(!src.join("new.txt").exists());

        // Tamper a checksum: apply refuses before writing any file.
        let mut bad2 = patch.clone();
        bad2.changed.push(SnapshotFile {
            path: "new.txt".to_string(),
            size: 4,
            sha256: "0".repeat(64),
            mode: 0o644,
            mtime: None,
        });
        fs::write(result_dir(&hub, &m.id).join("files").join("new.txt"), "new\n").unwrap();
        save_patch(&hub, &m.id, &bad2).unwrap();
        let err2 = apply_return(&hub, &m.id).unwrap_err();
        assert!(
            err2.contains("does not match its checksum") || err2.contains("changed since the snapshot"),
            "{}",
            err2
        );
        assert!(!src.join("new.txt").exists());
    }

    #[test]
    fn pack_refuses_missing_folder_and_bad_id() {
        let root = TestDir::new("bad");
        let hub = root.path.join("hub");
        let err = pack_snapshot(&root.path.join("missing"), "x", &hub).unwrap_err();
        assert!(err.contains("not found"), "{}", err);
        let src = root.path.join("proj");
        fs::create_dir_all(&src).unwrap();
        let err2 = pack_snapshot_with_id(&src, "x", &hub, Some("../bad")).unwrap_err();
        assert!(err2.contains("invalid snapshot id"), "{}", err2);
        assert!(load_manifest(&hub, "..").is_err());
        assert!(return_patch(&hub, "nope").is_err());
    }

    #[cfg(unix)]
    #[test]
    fn symlinks_are_refused() {
        use std::os::unix::fs::symlink;
        let root = TestDir::new("symlink");
        let src = root.path.join("proj");
        let hub = root.path.join("hub");
        fs::create_dir_all(&src).unwrap();
        fs::write(src.join("a.txt"), "base\n").unwrap();
        symlink("/etc/hosts", src.join("outside")).unwrap();
        let err = pack_snapshot(&src, "symlink-demo", &hub).unwrap_err();
        assert!(err.contains("symlink"), "{}", err);
    }
}
