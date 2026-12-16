//! Archive transfer mode: send a folder without Git as a zip (or 7z) archive
//! with excludes and per-file SHA-256 checksums.
//!
//! Both sides are local paths for now. The default action is a dry-run plan;
//! `apply` packs the included files, extracts them to a new or empty target
//! folder and verifies every file checksum on the target. The source is never
//! changed or deleted. Caches (`files::SKIP_DIRS`), profiles, logs and secret
//! files are excluded, like the Git transfer mode (T095).

use crate::{files, jobs, store};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

pub const METHOD_ZIP: &str = "archive-zip";
pub const METHOD_7Z: &str = "archive-7z";
const MAX_LISTED_EXCLUDED: usize = 50;
const ZIP_DOS_TIME: u16 = 0;
/// 1980-01-01, the first date a zip file can store. A fixed date keeps the
/// archive bytes deterministic for the same input files.
const ZIP_DOS_DATE: u16 = 0x0021;
const ZIP_LIMIT_BYTES: u64 = 0xFFFF_FFFE;

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct ArchiveFile {
    /// POSIX relative path inside the archive.
    pub path: String,
    pub size: u64,
    pub sha256: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct ArchiveTransferPlan {
    pub project: String,
    pub source: String,
    pub target: String,
    /// `archive-zip` or `archive-7z`.
    pub method: String,
    /// `zip` or `7z`.
    pub format: String,
    /// `new`, `empty` or `blocked`.
    pub target_state: String,
    pub files: Vec<ArchiveFile>,
    pub total_files: usize,
    pub total_bytes: u64,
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
pub struct ArchiveTransferReport {
    pub plan: ArchiveTransferPlan,
    pub applied: bool,
    pub verified: bool,
    pub checksums_match: bool,
    pub files_checked: usize,
    pub mismatches: Vec<String>,
    pub archive_path: String,
    pub archive_bytes: u64,
    pub archive_sha256: String,
    pub message: String,
    pub finished_at: u64,
}

pub(crate) struct SourceScan {
    pub(crate) files: Vec<ArchiveFile>,
    pub(crate) excluded_skipped: Vec<String>,
    pub(crate) excluded_count: usize,
    pub(crate) warnings: Vec<String>,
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
            "fbx-archive-transfer-{}-{}-{}",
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

/// Exact names and patterns the archive keeps out of the manifest.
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

pub(crate) fn safe_rel(rel: &str) -> Option<PathBuf> {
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

pub(crate) fn norm_cmp(p: &Path) -> String {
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

pub(crate) fn canonical_or_absolute(p: &Path) -> PathBuf {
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

fn push_excluded(scan: &mut SourceScan, rel: &str) {
    scan.excluded_count += 1;
    if scan.excluded_skipped.len() < MAX_LISTED_EXCLUDED {
        scan.excluded_skipped.push(rel.to_string());
    }
}

fn walk_source(
    root: &Path,
    rel_prefix: &str,
    depth: usize,
    scan: &mut SourceScan,
) -> Result<(), String> {
    if depth > 32 {
        scan.warnings
            .push("folder depth above 32 skipped".to_string());
        return Ok(());
    }
    let dir = if rel_prefix.is_empty() {
        root.to_path_buf()
    } else {
        root.join(safe_rel(rel_prefix).ok_or_else(|| format!("unsafe path: {}", rel_prefix))?)
    };
    let rd = fs::read_dir(&dir)
        .map_err(|e| format!("cannot read folder {}: {}", dir.display(), e))?;
    let mut entries: Vec<_> = Vec::new();
    for item in rd {
        let entry = item.map_err(|e| format!("cannot read folder {}: {}", dir.display(), e))?;
        entries.push(entry);
    }
    entries.sort_by_key(|e| {
        let name = e.file_name().to_string_lossy().to_string();
        (name.to_ascii_lowercase(), name)
    });
    for entry in entries {
        let name = entry.file_name().to_string_lossy().to_string();
        let rel = if rel_prefix.is_empty() {
            name.clone()
        } else {
            format!("{}/{}", rel_prefix, name)
        };
        let meta = match fs::symlink_metadata(entry.path()) {
            Ok(m) => m,
            Err(_) => continue,
        };
        if meta.file_type().is_symlink() {
            push_excluded(scan, &rel);
            scan.warnings
                .push(format!("symlink skipped: {}", rel));
            continue;
        }
        if meta.is_dir() {
            if files::is_skipped_dir(&name)
                || crate::transfer_source::excluded_reason(&rel).is_some()
            {
                push_excluded(scan, &rel);
            } else {
                walk_source(root, &rel, depth + 1, scan)?;
            }
            continue;
        }
        if !meta.is_file() {
            push_excluded(scan, &rel);
            continue;
        }
        if protected_name(&name)
            || crate::transfer_source::excluded_reason(&rel).is_some()
        {
            push_excluded(scan, &rel);
            continue;
        }
        let bytes = fs::read(entry.path())
            .map_err(|e| format!("cannot read source file {}: {}", rel, e))?;
        scan.files.push(ArchiveFile {
            path: rel,
            size: bytes.len() as u64,
            sha256: sha256_hex(&bytes),
        });
    }
    Ok(())
}

pub(crate) fn scan_source(src: &Path) -> Result<SourceScan, String> {
    let mut scan = SourceScan {
        files: Vec::new(),
        excluded_skipped: Vec::new(),
        excluded_count: 0,
        warnings: Vec::new(),
    };
    walk_source(src, "", 0, &mut scan)?;
    scan.files.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(scan)
}

fn find_7z() -> Option<PathBuf> {
    for name in ["7z", "7za", "7zz"] {
        let mut cmd = Command::new(name);
        cmd.arg("i");
        if let Ok(out) = cmd.output() {
            if out.status.success() {
                return Some(PathBuf::from(name));
            }
        }
    }
    #[cfg(windows)]
    {
        for candidate in [
            r"C:\Program Files\7-Zip\7z.exe",
            r"C:\Program Files (x86)\7-Zip\7z.exe",
        ] {
            let p = PathBuf::from(candidate);
            if p.is_file() {
                return Some(p);
            }
        }
    }
    None
}

fn inspect_target(target: &Path) -> (String, Vec<String>) {
    if !target.exists() {
        return ("new".to_string(), Vec::new());
    }
    if !target.is_dir() {
        return (
            "blocked".to_string(),
            vec![format!(
                "target path exists and is not a folder: {}",
                target.display()
            )],
        );
    }
    match fs::read_dir(target) {
        Ok(mut rd) => {
            if rd.next().is_some() {
                (
                    "blocked".to_string(),
                    vec![format!(
                        "target folder exists and is not empty: {}; choose an empty folder so no file is overwritten.",
                        target.display()
                    )],
                )
            } else {
                ("empty".to_string(), Vec::new())
            }
        }
        Err(e) => (
            "blocked".to_string(),
            vec![format!(
                "cannot read target folder {}: {}",
                target.display(),
                e
            )],
        ),
    }
}

fn resolve_format(raw: &str) -> Result<&'static str, String> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "" | "auto" | "zip" => Ok("zip"),
        "7z" | "7zip" => Ok("7z"),
        other => Err(format!(
            "unsupported archive format: {} (use zip or 7z)",
            other
        )),
    }
}

/// Build a dry-run archive transfer plan. No file is created or changed.
pub fn plan(source: &Path, target: &Path, project: &str) -> Result<ArchiveTransferPlan, String> {
    plan_with_format(source, target, project, "auto")
}

/// Build a dry-run plan with an explicit format (`auto`, `zip` or `7z`).
pub fn plan_with_format(
    source: &Path,
    target: &Path,
    project: &str,
    format: &str,
) -> Result<ArchiveTransferPlan, String> {
    if !source.exists() {
        return Err(format!("source folder not found: {}", source.display()));
    }
    if !source.is_dir() {
        return Err(format!("source is not a folder: {}", source.display()));
    }
    let format = resolve_format(format)?;
    let method = if format == "7z" {
        METHOD_7Z
    } else {
        METHOD_ZIP
    };
    let src = canonical_or_absolute(source);
    let dst = canonical_or_absolute(target);

    let mut blockers: Vec<String> = Vec::new();
    if src.join(".git").exists() {
        blockers.push(
            "source is a Git repository; use fbx transfer-git for Git folders, or archive a folder without .git."
                .to_string(),
        );
    }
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
            "target is inside source ({}); choose a folder outside the folder to archive.",
            target.display()
        ));
    } else if source_inside_target {
        blockers.push(format!(
            "source is inside target ({}); choose a separate target folder.",
            target.display()
        ));
    }

    let (target_state, target_blockers) = if ns == nt || target_inside_source || source_inside_target
    {
        ("blocked".to_string(), Vec::new())
    } else {
        inspect_target(&dst)
    };
    blockers.extend(target_blockers);

    if format == "7z" && find_7z().is_none() {
        blockers.push(
            "7z not found on this PC; install 7-Zip (7z on PATH) or use --format zip.".to_string(),
        );
    }

    let scan = scan_source(&src)?;
    let total_bytes: u64 = scan.files.iter().map(|f| f.size).sum();
    if format == "zip" && total_bytes > ZIP_LIMIT_BYTES {
        blockers.push(format!(
            "source is too large for a zip archive ({} bytes; limit {} bytes); use --format 7z.",
            total_bytes, ZIP_LIMIT_BYTES
        ));
    }
    let mut warnings = scan.warnings;
    if scan.files.is_empty() {
        warnings.push("no files to archive after excludes; the target will be empty.".to_string());
    }

    let project_label = if project.trim().is_empty() {
        src.file_name()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| "project".to_string())
    } else {
        project.trim().to_string()
    };
    let ready = blockers.is_empty();
    Ok(ArchiveTransferPlan {
        project: project_label,
        source: files::clean_path(&src),
        target: files::clean_path(&dst),
        method: method.to_string(),
        format: format.to_string(),
        target_state,
        total_files: scan.files.len(),
        total_bytes,
        files: scan.files,
        excluded_skipped: scan.excluded_skipped,
        excluded_count: scan.excluded_count,
        excludes: default_excludes(),
        blockers,
        warnings,
        ready,
        confirm_required: true,
        generated_at: store::now(),
    })
}

fn verify_target(target: &Path, files: &[ArchiveFile]) -> (bool, usize, Vec<String>) {
    let mut mismatches: Vec<String> = Vec::new();
    let mut expected: BTreeMap<String, &ArchiveFile> = BTreeMap::new();
    for f in files {
        expected.insert(f.path.clone(), f);
    }
    for f in files {
        let Some(rel) = safe_rel(&f.path) else {
            mismatches.push(format!("unsafe path in manifest: {}", f.path));
            continue;
        };
        let full = target.join(&rel);
        match fs::read(&full) {
            Ok(bytes) => {
                let got = sha256_hex(&bytes);
                if bytes.len() as u64 != f.size || got != f.sha256 {
                    mismatches.push(format!(
                        "checksum differs on target: {} (expected {}, got {})",
                        f.path, f.sha256, got
                    ));
                }
            }
            Err(_) => mismatches.push(format!("missing on target: {}", f.path)),
        }
    }
    match list_all_files(target) {
        Ok(actual) => {
            for rel in actual {
                if !expected.contains_key(&rel) {
                    mismatches.push(format!("unexpected file on target: {}", rel));
                }
            }
        }
        Err(e) => mismatches.push(format!("cannot list target folder: {}", e)),
    }
    (mismatches.is_empty(), files.len(), mismatches)
}

fn list_all_files(root: &Path) -> Result<Vec<String>, String> {
    fn walk(root: &Path, rel: &str, out: &mut Vec<String>) -> Result<(), String> {
        let dir = if rel.is_empty() {
            root.to_path_buf()
        } else {
            root.join(rel)
        };
        let rd = fs::read_dir(&dir).map_err(|e| format!("{}: {}", dir.display(), e))?;
        for entry in rd {
            let entry = entry.map_err(|e| format!("{}: {}", dir.display(), e))?;
            let name = entry.file_name().to_string_lossy().to_string();
            let child = if rel.is_empty() {
                name
            } else {
                format!("{}/{}", rel, name)
            };
            let meta = fs::symlink_metadata(entry.path())
                .map_err(|e| format!("{}: {}", entry.path().display(), e))?;
            if meta.is_dir() {
                walk(root, &child, out)?;
            } else if meta.is_file() {
                out.push(child);
            }
        }
        Ok(())
    }
    let mut out = Vec::new();
    if root.is_dir() {
        walk(root, "", &mut out)?;
    }
    out.sort();
    Ok(out)
}

/// Apply an archive transfer and verify every checksum on the target.
pub fn apply(
    source: &Path,
    target: &Path,
    project: &str,
) -> Result<ArchiveTransferReport, String> {
    apply_with_format(source, target, project, "auto")
}

/// Apply an archive transfer with an explicit format (`auto`, `zip` or `7z`).
pub fn apply_with_format(
    source: &Path,
    target: &Path,
    project: &str,
    format: &str,
) -> Result<ArchiveTransferReport, String> {
    let plan = plan_with_format(source, target, project, format)?;
    if !plan.ready {
        return Err(format!(
            "archive transfer is blocked:\n- {}",
            plan.blockers.join("\n- ")
        ));
    }
    let src = canonical_or_absolute(source);
    let dst = canonical_or_absolute(target);
    let temp = TempWork::new()?;
    let archive_path = temp.path.join(format!("project.{}", plan.format));

    match plan.format.as_str() {
        "zip" => write_zip_archive(&archive_path, &src, &plan.files)?,
        "7z" => write_7z_archive(&archive_path, &temp.path, &src, &plan.files)?,
        other => return Err(format!("unsupported archive format: {}", other)),
    }
    let archive_bytes = fs::read(&archive_path)
        .map_err(|e| format!("cannot read archive {}: {}", archive_path.display(), e))?;
    let archive_sha256 = sha256_hex(&archive_bytes);
    let archive_len = archive_bytes.len() as u64;

    fs::create_dir_all(&dst)
        .map_err(|e| format!("cannot create target folder {}: {}", dst.display(), e))?;
    match plan.format.as_str() {
        "zip" => {
            extract_zip_archive(&archive_bytes, &dst)?;
        }
        "7z" => extract_7z_archive(&archive_path, &dst)?,
        other => return Err(format!("unsupported archive format: {}", other)),
    }

    let (checksums_match, files_checked, mismatches) = verify_target(&dst, &plan.files);
    let verified = checksums_match;
    let message = if verified {
        format!(
            "Checksums match for {} file(s) on target ({} archive bytes).",
            files_checked, archive_len
        )
    } else {
        format!("Checksum verification failed: {}", mismatches.join("; "))
    };
    Ok(ArchiveTransferReport {
        plan,
        applied: true,
        verified,
        checksums_match,
        files_checked,
        mismatches,
        archive_path: files::clean_path(&archive_path),
        archive_bytes: archive_len,
        archive_sha256,
        message,
        finished_at: store::now(),
    })
}

fn put_u16(out: &mut Vec<u8>, v: u16) {
    out.extend_from_slice(&v.to_le_bytes());
}

fn put_u32(out: &mut Vec<u8>, v: u32) {
    out.extend_from_slice(&v.to_le_bytes());
}

fn le_u16(data: &[u8], at: usize) -> Option<u16> {
    let s = data.get(at..at + 2)?;
    Some(u16::from_le_bytes([s[0], s[1]]))
}

fn le_u32(data: &[u8], at: usize) -> Option<u32> {
    let s = data.get(at..at + 4)?;
    Some(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

fn crc32(bytes: &[u8]) -> u32 {
    let mut crc: u32 = 0xFFFF_FFFF;
    for &b in bytes {
        crc ^= b as u32;
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

/// Write a deterministic zip archive with stored (uncompressed) entries.
/// File order comes from the sorted manifest and timestamps are fixed.
fn write_zip_archive(path: &Path, src: &Path, files: &[ArchiveFile]) -> Result<(), String> {
    let mut out: Vec<u8> = Vec::new();
    let mut central: Vec<u8> = Vec::new();
    if files.len() > u16::MAX as usize {
        return Err(format!(
            "too many files for a zip archive ({}; limit {})",
            files.len(),
            u16::MAX
        ));
    }
    for f in files {
        let rel = safe_rel(&f.path).ok_or_else(|| format!("unsafe path in manifest: {}", f.path))?;
        let bytes = fs::read(src.join(&rel))
            .map_err(|e| format!("cannot read source file {}: {}", f.path, e))?;
        if bytes.len() as u64 != f.size {
            return Err(format!(
                "source file changed during pack: {} ({} bytes, manifest says {})",
                f.path,
                bytes.len(),
                f.size
            ));
        }
        if sha256_hex(&bytes) != f.sha256 {
            return Err(format!("source file changed during pack: {}", f.path));
        }
        let name = f.path.as_bytes();
        if name.len() > u16::MAX as usize {
            return Err(format!("path too long for zip: {}", f.path));
        }
        let offset = out.len() as u64;
        if offset > ZIP_LIMIT_BYTES {
            return Err("zip archive is too large (over 4 GB); use --format 7z".to_string());
        }
        let crc = crc32(&bytes);
        let size = bytes.len() as u32;
        // Local file header.
        put_u32(&mut out, 0x0403_4b50);
        put_u16(&mut out, 20);
        put_u16(&mut out, 0x0800); // UTF-8 names
        put_u16(&mut out, 0); // stored
        put_u16(&mut out, ZIP_DOS_TIME);
        put_u16(&mut out, ZIP_DOS_DATE);
        put_u32(&mut out, crc);
        put_u32(&mut out, size);
        put_u32(&mut out, size);
        put_u16(&mut out, name.len() as u16);
        put_u16(&mut out, 0);
        out.extend_from_slice(name);
        out.extend_from_slice(&bytes);

        // Central directory entry.
        put_u32(&mut central, 0x0201_4b50);
        put_u16(&mut central, 20); // made by
        put_u16(&mut central, 20); // needed
        put_u16(&mut central, 0x0800);
        put_u16(&mut central, 0);
        put_u16(&mut central, ZIP_DOS_TIME);
        put_u16(&mut central, ZIP_DOS_DATE);
        put_u32(&mut central, crc);
        put_u32(&mut central, size);
        put_u32(&mut central, size);
        put_u16(&mut central, name.len() as u16);
        put_u16(&mut central, 0); // extra
        put_u16(&mut central, 0); // comment
        put_u16(&mut central, 0); // disk
        put_u16(&mut central, 0); // internal attrs
        put_u32(&mut central, 0o100644u32 << 16); // unix regular file mode
        put_u32(&mut central, offset as u32);
        central.extend_from_slice(name);
    }
    let cd_offset = out.len() as u64;
    if cd_offset > ZIP_LIMIT_BYTES || cd_offset + central.len() as u64 > ZIP_LIMIT_BYTES {
        return Err("zip archive is too large (over 4 GB); use --format 7z".to_string());
    }
    out.extend_from_slice(&central);
    put_u32(&mut out, 0x0605_4b50);
    put_u16(&mut out, 0);
    put_u16(&mut out, 0);
    put_u16(&mut out, files.len() as u16);
    put_u16(&mut out, files.len() as u16);
    put_u32(&mut out, central.len() as u32);
    put_u32(&mut out, cd_offset as u32);
    put_u16(&mut out, 0);
    let mut f = fs::File::create(path)
        .map_err(|e| format!("cannot write archive {}: {}", path.display(), e))?;
    f.write_all(&out)
        .map_err(|e| format!("cannot write archive {}: {}", path.display(), e))?;
    Ok(())
}

fn find_eocd(data: &[u8]) -> Option<usize> {
    if data.len() < 22 {
        return None;
    }
    let min = data.len().saturating_sub(22 + 65535);
    let mut i = data.len() - 22;
    loop {
        if data.get(i..i + 4) == Some(&[0x50, 0x4b, 0x05, 0x06]) {
            let comment_len = le_u16(data, i + 20)? as usize;
            if i + 22 + comment_len == data.len() {
                return Some(i);
            }
        }
        if i == min {
            break;
        }
        i -= 1;
    }
    None
}

/// Extract a stored zip archive into `dst`, refusing unsafe or unsupported
/// entries. Only regular file entries written by this module are accepted.
fn extract_zip_archive(data: &[u8], dst: &Path) -> Result<usize, String> {
    let eocd = find_eocd(data).ok_or_else(|| "not a valid zip archive (no end record)".to_string())?;
    let disk = le_u16(data, eocd + 4).unwrap_or(0);
    let cd_disk = le_u16(data, eocd + 6).unwrap_or(0);
    let entries_disk = le_u16(data, eocd + 8).unwrap_or(0) as usize;
    let entries = le_u16(data, eocd + 10).unwrap_or(0) as usize;
    let cd_size = le_u32(data, eocd + 12).unwrap_or(0) as usize;
    let cd_offset = le_u32(data, eocd + 16).unwrap_or(0) as usize;
    if disk != 0 || cd_disk != 0 || entries_disk != entries {
        return Err("multi-disk zip archives are not supported".to_string());
    }
    if entries == 0xFFFF || cd_size == 0xFFFF_FFFF || cd_offset == 0xFFFF_FFFF {
        return Err("zip64 archives are not supported".to_string());
    }
    let cd_end = cd_offset
        .checked_add(cd_size)
        .ok_or_else(|| "zip central directory out of range".to_string())?;
    if cd_end > data.len() {
        return Err("zip central directory out of range".to_string());
    }
    let mut pos = cd_offset;
    let mut seen: BTreeMap<String, ()> = BTreeMap::new();
    let mut written = 0usize;
    for _ in 0..entries {
        if pos + 46 > cd_end {
            return Err("zip central directory is cut off".to_string());
        }
        if le_u32(data, pos) != Some(0x0201_4b50) {
            return Err("bad zip central directory entry".to_string());
        }
        let flags = le_u16(data, pos + 8).unwrap_or(0);
        let method = le_u16(data, pos + 10).unwrap_or(0);
        let crc = le_u32(data, pos + 16).unwrap_or(0);
        let comp = le_u32(data, pos + 20).unwrap_or(0) as usize;
        let uncomp = le_u32(data, pos + 24).unwrap_or(0) as usize;
        let name_len = le_u16(data, pos + 28).unwrap_or(0) as usize;
        let extra_len = le_u16(data, pos + 30).unwrap_or(0) as usize;
        let comment_len = le_u16(data, pos + 32).unwrap_or(0) as usize;
        let local_off = le_u32(data, pos + 42).unwrap_or(0) as usize;
        let name_start = pos + 46;
        let name_end = name_start
            .checked_add(name_len)
            .ok_or_else(|| "zip entry name out of range".to_string())?;
        if name_end > cd_end {
            return Err("zip entry name out of range".to_string());
        }
        let name = std::str::from_utf8(&data[name_start..name_end])
            .map_err(|_| "zip entry name is not UTF-8".to_string())?
            .to_string();
        pos = name_end + extra_len + comment_len;
        if flags & 1 != 0 {
            return Err(format!("encrypted zip entry is not supported: {}", name));
        }
        if method != 0 {
            return Err(format!(
                "unsupported zip compression method {} for {} (only stored archives are supported)",
                method, name
            ));
        }
        if comp != uncomp {
            return Err(format!("zip entry size mismatch: {}", name));
        }
        if seen.insert(name.clone(), ()).is_some() {
            return Err(format!("duplicate zip entry: {}", name));
        }
        if local_off + 30 > data.len() || le_u32(data, local_off) != Some(0x0403_4b50) {
            return Err(format!("bad zip local header for {}", name));
        }
        let l_name = le_u16(data, local_off + 26).unwrap_or(0) as usize;
        let l_extra = le_u16(data, local_off + 28).unwrap_or(0) as usize;
        let data_start = local_off + 30 + l_name + l_extra;
        let data_end = data_start
            .checked_add(comp)
            .ok_or_else(|| format!("zip entry out of range: {}", name))?;
        if data_end > data.len() {
            return Err(format!("zip data out of range: {}", name));
        }
        let bytes = &data[data_start..data_end];
        if crc32(bytes) != crc {
            return Err(format!("zip CRC mismatch for {}", name));
        }
        if name.ends_with('/') {
            let dir_rel = safe_rel(name.trim_end_matches('/'))
                .ok_or_else(|| format!("unsafe path in zip: {}", name))?;
            fs::create_dir_all(dst.join(dir_rel))
                .map_err(|e| format!("cannot create folder for {}: {}", name, e))?;
            continue;
        }
        let rel = safe_rel(&name).ok_or_else(|| format!("unsafe path in zip: {}", name))?;
        let out_path = dst.join(&rel);
        if let Some(parent) = out_path.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("cannot create folder for {}: {}", name, e))?;
        }
        fs::write(&out_path, bytes)
            .map_err(|e| format!("cannot write target file {}: {}", name, e))?;
        written += 1;
    }
    if pos != cd_end {
        return Err("zip central directory size mismatch".to_string());
    }
    Ok(written)
}

fn write_7z_archive(
    archive: &Path,
    temp: &Path,
    src: &Path,
    files: &[ArchiveFile],
) -> Result<(), String> {
    let tool = find_7z().ok_or_else(|| {
        "7z not found on this PC; install 7-Zip (7z on PATH) or use --format zip.".to_string()
    })?;
    let list_path = temp.join("files.txt");
    let mut list = String::new();
    for f in files {
        if safe_rel(&f.path).is_none() || f.path.contains('\n') {
            return Err(format!("unsafe path for 7z archive: {}", f.path));
        }
        list.push_str(&f.path);
        list.push('\n');
    }
    fs::write(&list_path, list)
        .map_err(|e| format!("cannot write 7z file list: {}", e))?;
    let out = Command::new(&tool)
        .arg("a")
        .arg("-t7z")
        .arg("-y")
        .arg("-bd")
        .arg(archive)
        .arg(format!("@{}", list_path.display()))
        .current_dir(src)
        .output()
        .map_err(|e| format!("cannot run 7z: {}", e))?;
    if !out.status.success() {
        return Err(format!(
            "7z pack failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok(())
}

fn extract_7z_archive(archive: &Path, dst: &Path) -> Result<(), String> {
    let tool = find_7z().ok_or_else(|| {
        "7z not found on this PC; install 7-Zip (7z on PATH) or use --format zip.".to_string()
    })?;
    let out = Command::new(&tool)
        .arg("x")
        .arg("-y")
        .arg("-bd")
        .arg(format!("-o{}", dst.display()))
        .arg(archive)
        .output()
        .map_err(|e| format!("cannot run 7z: {}", e))?;
    if !out.status.success() {
        return Err(format!(
            "7z extract failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok(())
}

/// SHA-256 (FIPS 180-4) as lowercase hex. Kept here to avoid a new crate.
pub fn sha256_hex(bytes: &[u8]) -> String {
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
    let bit_len = (bytes.len() as u64).wrapping_mul(8);
    let mut msg = bytes.to_vec();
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
        let mut a = h[0];
        let mut b = h[1];
        let mut c = h[2];
        let mut d = h[3];
        let mut e = h[4];
        let mut f = h[5];
        let mut g = h[6];
        let mut hh = h[7];
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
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
    for word in h {
        out.push_str(&format!("{:08x}", word));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TestDir {
        path: PathBuf,
    }

    impl TestDir {
        fn new(name: &str) -> Self {
            let path = std::env::temp_dir().join(format!(
                "fbx-archive-transfer-test-{}-{}-{}",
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

    fn write(root: &Path, rel: &str, bytes: &[u8]) {
        let full = root.join(rel);
        if let Some(parent) = full.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(full, bytes).unwrap();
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
        assert_eq!(
            sha256_hex(b"hello world"),
            "b94d27b9934d3e08a52e52d7da7dabfac484efe37a5380ee9088f7ace2efcde9"
        );
    }

    #[test]
    fn archive_round_trip_with_excludes_and_checksums() {
        let root = TestDir::new("roundtrip");
        let src = root.path.join("assets");
        let dst = root.path.join("target");
        write(&src, "main.txt", b"one\n");
        write(&src, "nested/note.md", b"nested text\n");
        write(&src, "space name/caf\u{e9} \u{2013} \u{fc}n\u{ef}code.txt", b"utf8\n");
        write(&src, "empty.bin", b"");
        write(&src, "image.bin", &[0u8, 1, 2, 3, 254, 255]);

        // Caches, profiles, logs and secrets must stay off the target.
        write(&src, "node_modules/pkg/index.js", b"cache\n");
        write(&src, "target/debug/app.exe", b"cache\n");
        write(&src, "profiles/acct1/state.json", b"secret\n");
        write(&src, ".env", b"TOKEN=secret\n");
        write(&src, "debug.log", b"log line\n");
        write(&src, ".fbx-temp/state.json", b"state\n");
        write(&src, "secrets.json", b"secret\n");
        write(&src, "id_rsa", b"key\n");

        // A dry-run plan must not create the target.
        let p = plan(&src, &dst, "assets").unwrap();
        assert!(p.ready, "plan ready: {:?}", p.blockers);
        assert_eq!(p.method, METHOD_ZIP);
        assert_eq!(p.format, "zip");
        assert_eq!(p.target_state, "new");
        assert_eq!(p.total_files, 5);
        let paths: Vec<&str> = p.files.iter().map(|f| f.path.as_str()).collect();
        assert_eq!(
            paths,
            vec![
                "empty.bin",
                "image.bin",
                "main.txt",
                "nested/note.md",
                "space name/caf\u{e9} \u{2013} \u{fc}n\u{ef}code.txt"
            ]
        );
        assert!(!paths.contains(&"node_modules/pkg/index.js"));
        assert!(!paths.contains(&"target/debug/app.exe"));
        assert!(!paths.contains(&"profiles/acct1/state.json"));
        assert!(!paths.contains(&".env"));
        assert!(!paths.contains(&"debug.log"));
        assert!(!paths.contains(&".fbx-temp/state.json"));
        assert!(!paths.contains(&"secrets.json"));
        assert!(!paths.contains(&"id_rsa"));
        assert!(p.excluded_count >= 8, "excluded count {}", p.excluded_count);
        assert!(p.excluded_skipped.iter().any(|f| f == ".env"));
        assert!(p.excluded_skipped.iter().any(|f| f == "debug.log"));
        assert!(p.excludes.iter().any(|e| e == "node_modules"));
        assert!(p.excludes.iter().any(|e| e == "*.log"));
        assert!(!dst.exists(), "plan must not create the target");

        // Every manifest entry carries a SHA-256 of the source file.
        let main = p.files.iter().find(|f| f.path == "main.txt").unwrap();
        assert_eq!(main.size, 4);
        assert_eq!(
            main.sha256,
            "2c8b08da5ce60398e1f19af0e5dccc744df274b826abe585eaba68c525434806"
        );

        let report = apply(&src, &dst, "assets").unwrap();
        assert!(report.applied);
        assert!(report.verified, "{}", report.message);
        assert!(report.checksums_match);
        assert_eq!(report.files_checked, 5);
        assert!(report.mismatches.is_empty());
        assert!(
            report.message.starts_with("Checksums match for 5 file(s) on target"),
            "{}",
            report.message
        );
        assert!(report.archive_bytes > 0);
        assert_eq!(report.archive_sha256.len(), 64);

        // Target files match the source bytes.
        assert_eq!(fs::read(dst.join("main.txt")).unwrap(), b"one\n");
        assert_eq!(fs::read(dst.join("nested/note.md")).unwrap(), b"nested text\n");
        assert_eq!(fs::read(dst.join("image.bin")).unwrap(), vec![0u8, 1, 2, 3, 254, 255]);
        assert_eq!(fs::read(dst.join("space name/caf\u{e9} \u{2013} \u{fc}n\u{ef}code.txt")).unwrap(), b"utf8\n");
        assert!(dst.join("empty.bin").exists());

        // Excluded paths were not extracted.
        assert!(!dst.join("node_modules").exists());
        assert!(!dst.join("target").exists());
        assert!(!dst.join("profiles").exists());
        assert!(!dst.join(".env").exists());
        assert!(!dst.join("debug.log").exists());
        assert!(!dst.join(".fbx-temp").exists());
        assert!(!dst.join("secrets.json").exists());
        assert!(!dst.join("id_rsa").exists());

        // Source stays as it is.
        assert_eq!(fs::read(src.join("main.txt")).unwrap(), b"one\n");
        assert!(src.join(".env").exists());

        // The archive bytes are deterministic for the same source.
        let dst2 = root.path.join("target2");
        let report2 = apply(&src, &dst2, "assets").unwrap();
        assert!(report2.verified, "{}", report2.message);
        assert_eq!(report.archive_sha256, report2.archive_sha256);
    }

    #[test]
    fn archive_detects_checksum_mismatch_on_target() {
        let root = TestDir::new("mismatch");
        let src = root.path.join("src");
        let dst = root.path.join("dst");
        write(&src, "a.txt", b"alpha\n");
        write(&src, "nested/b.txt", b"beta\n");
        let report = apply(&src, &dst, "demo").unwrap();
        assert!(report.verified, "{}", report.message);

        // A changed target file fails verification with its path.
        fs::write(dst.join("a.txt"), b"tampered\n").unwrap();
        let (ok, checked, mismatches) = verify_target(&dst, &report.plan.files);
        assert!(!ok);
        assert_eq!(checked, 2);
        assert!(mismatches.iter().any(|m| m.contains("checksum differs on target: a.txt")), "{:?}", mismatches);

        // A missing file is reported as missing.
        fs::remove_file(dst.join("nested/b.txt")).unwrap();
        let (ok, _, mismatches) = verify_target(&dst, &report.plan.files);
        assert!(!ok);
        assert!(mismatches.iter().any(|m| m.contains("missing on target: nested/b.txt")), "{:?}", mismatches);

        // An extra file on the target is reported too.
        fs::write(dst.join("a.txt"), b"alpha\n").unwrap();
        fs::write(dst.join("nested/b.txt"), b"beta\n").unwrap();
        fs::write(dst.join("extra.txt"), b"extra\n").unwrap();
        let (ok, _, mismatches) = verify_target(&dst, &report.plan.files);
        assert!(!ok);
        assert!(mismatches.iter().any(|m| m.contains("unexpected file on target: extra.txt")), "{:?}", mismatches);
    }

    #[test]
    fn archive_refuses_unsafe_inputs() {
        let root = TestDir::new("refuse");
        let src = root.path.join("src");
        write(&src, "a.txt", b"one\n");

        // Missing and non-folder source.
        let err = plan(&root.path.join("missing"), &root.path.join("dst"), "demo").unwrap_err();
        assert!(err.contains("source folder not found"), "{}", err);
        let file_src = root.path.join("a-file.txt");
        fs::write(&file_src, b"x").unwrap();
        let err = plan(&file_src, &root.path.join("dst"), "demo").unwrap_err();
        assert!(err.contains("source is not a folder"), "{}", err);

        // Same source and target.
        let same = plan(&src, &src, "demo").unwrap();
        assert!(!same.ready);
        assert!(same.blockers.iter().any(|b| b.contains("same folder")));

        // Target inside source.
        let inside = plan(&src, &src.join("nested-target"), "demo").unwrap();
        assert!(!inside.ready);
        assert!(inside.blockers.iter().any(|b| b.contains("inside source")));

        // Non-empty target is refused, and the plan does not change it.
        let busy = root.path.join("busy");
        write(&busy, "keep.txt", b"mine\n");
        let busy_plan = plan(&src, &busy, "demo").unwrap();
        assert!(!busy_plan.ready);
        assert!(busy_plan.blockers.iter().any(|b| b.contains("not empty")));
        assert_eq!(fs::read(busy.join("keep.txt")).unwrap(), b"mine\n");
        let err = apply(&src, &busy, "demo").unwrap_err();
        assert!(err.contains("blocked"), "{}", err);
        assert_eq!(fs::read(busy.join("keep.txt")).unwrap(), b"mine\n");

        // Target is a file.
        let file_target = root.path.join("target-file");
        fs::write(&file_target, b"x").unwrap();
        let ft_plan = plan(&src, &file_target, "demo").unwrap();
        assert!(!ft_plan.ready);
        assert!(ft_plan.blockers.iter().any(|b| b.contains("not a folder")));

        // Empty target folder is allowed.
        let empty = root.path.join("empty");
        fs::create_dir_all(&empty).unwrap();
        let empty_plan = plan(&src, &empty, "demo").unwrap();
        assert!(empty_plan.ready, "empty target ready: {:?}", empty_plan.blockers);
        assert_eq!(empty_plan.target_state, "empty");
        let report = apply(&src, &empty, "demo").unwrap();
        assert!(report.verified, "{}", report.message);
        assert_eq!(fs::read(empty.join("a.txt")).unwrap(), b"one\n");

        // Git folders use Git transfer mode instead.
        let git_src = root.path.join("git-src");
        write(&git_src, "a.txt", b"one\n");
        fs::create_dir_all(git_src.join(".git")).unwrap();
        fs::write(git_src.join(".git").join("HEAD"), b"ref: refs/heads/main\n").unwrap();
        let git_plan = plan(&git_src, &root.path.join("git-dst"), "demo").unwrap();
        assert!(!git_plan.ready);
        assert!(git_plan.blockers.iter().any(|b| b.contains("Git repository")), "{:?}", git_plan.blockers);
        assert!(
            git_plan.files.iter().all(|f| !f.path.starts_with(".git/")),
            ".git is not archived"
        );

        // Bad format is refused with a clear message.
        let err = plan_with_format(&src, &root.path.join("other-dst"), "demo", "rar").unwrap_err();
        assert!(err.contains("unsupported archive format"), "{}", err);
    }

    #[test]
    fn archive_extract_refuses_unsafe_zip_entries() {
        let root = TestDir::new("unsafe-zip");
        let dst = root.path.join("dst");
        fs::create_dir_all(&dst).unwrap();
        // A minimal stored zip with one entry named ../escape.txt.
        let name = b"../escape.txt";
        let data = b"bad";
        let crc = crc32(data);
        let mut zip = Vec::new();
        put_u32(&mut zip, 0x0403_4b50);
        put_u16(&mut zip, 20);
        put_u16(&mut zip, 0x0800);
        put_u16(&mut zip, 0);
        put_u16(&mut zip, 0);
        put_u16(&mut zip, ZIP_DOS_DATE);
        put_u32(&mut zip, crc);
        put_u32(&mut zip, data.len() as u32);
        put_u32(&mut zip, data.len() as u32);
        put_u16(&mut zip, name.len() as u16);
        put_u16(&mut zip, 0);
        zip.extend_from_slice(name);
        zip.extend_from_slice(data);
        let cd_offset = zip.len() as u32;
        put_u32(&mut zip, 0x0201_4b50);
        put_u16(&mut zip, 20);
        put_u16(&mut zip, 20);
        put_u16(&mut zip, 0x0800);
        put_u16(&mut zip, 0);
        put_u16(&mut zip, 0);
        put_u16(&mut zip, ZIP_DOS_DATE);
        put_u32(&mut zip, crc);
        put_u32(&mut zip, data.len() as u32);
        put_u32(&mut zip, data.len() as u32);
        put_u16(&mut zip, name.len() as u16);
        put_u16(&mut zip, 0);
        put_u16(&mut zip, 0);
        put_u16(&mut zip, 0);
        put_u16(&mut zip, 0);
        put_u32(&mut zip, 0o100644u32 << 16);
        put_u32(&mut zip, 0);
        zip.extend_from_slice(name);
        put_u32(&mut zip, 0x0605_4b50);
        put_u16(&mut zip, 0);
        put_u16(&mut zip, 0);
        put_u16(&mut zip, 1);
        put_u16(&mut zip, 1);
        put_u32(&mut zip, 46 + name.len() as u32);
        put_u32(&mut zip, cd_offset);
        put_u16(&mut zip, 0);

        let err = extract_zip_archive(&zip, &dst).unwrap_err();
        assert!(err.contains("unsafe path in zip"), "{}", err);
        assert!(!root.path.join("escape.txt").exists());
    }
}
