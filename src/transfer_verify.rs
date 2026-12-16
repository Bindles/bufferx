//! Transfer verification: compare file count, SHA-256 checksums, Git
//! repository health (`git fsck`) and an open test on the target folder.
//!
//! Verification is fail-fast: the first mismatch stops the run and records the
//! stage, path and reason in the report. Excludes match the transfer modules
//! (`archive_transfer::scan_source`), so caches, profiles, logs and secret
//! files are skipped on both sides.

use crate::archive_transfer::{self, ArchiveFile};
use crate::store;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::Read;
use std::path::Path;
use std::process::{Command, Output};

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct VerifyReport {
    pub project: String,
    pub source: String,
    pub target: String,
    /// True only when every stage passed.
    pub ok: bool,
    /// True when a mismatch stopped the run before the end.
    pub stopped: bool,
    /// Last completed stage, or the stage that stopped the run.
    pub stage: String,
    /// Clear reason for the stopped run, with path where possible.
    pub error: String,
    pub source_files: usize,
    pub target_files: usize,
    pub files_checked: usize,
    pub bytes_checked: u64,
    pub file_count_match: bool,
    pub checksums_match: bool,
    pub open_test_ok: bool,
    pub zip_archives_checked: usize,
    pub git_repo: bool,
    pub git_fsck_ok: bool,
    pub source_commit: String,
    pub target_commit: String,
    pub git_branch: String,
    pub missing: Vec<String>,
    pub extra: Vec<String>,
    pub mismatches: Vec<String>,
    pub unreadable: Vec<String>,
    pub message: String,
    pub verified_at: u64,
}

fn base_report(source: &Path, target: &Path, project: &str) -> VerifyReport {
    VerifyReport {
        project: project.to_string(),
        source: archive_transfer::canonical_or_absolute(source)
            .display()
            .to_string(),
        target: archive_transfer::canonical_or_absolute(target)
            .display()
            .to_string(),
        stage: "inputs".into(),
        ..VerifyReport::default()
    }
}

fn stop(mut r: VerifyReport, stage: &str, error: String) -> VerifyReport {
    r.ok = false;
    r.stopped = true;
    r.stage = stage.to_string();
    r.message = format!("Verification stopped at {}: {}", stage, error);
    r.error = error;
    r
}

/// Verify a finished transfer between two local folders.
pub fn verify(source: &Path, target: &Path, project: &str) -> VerifyReport {
    let mut r = base_report(source, target, project);

    let src_meta = match fs::metadata(source) {
        Ok(m) => m,
        Err(e) => {
            return stop(
                r,
                "inputs",
                format!("source folder cannot be read: {}: {}", source.display(), e),
            )
        }
    };
    if !src_meta.is_dir() {
        return stop(
            r,
            "inputs",
            format!("source is not a folder: {}", source.display()),
        );
    }
    let tgt_meta = match fs::metadata(target) {
        Ok(m) => m,
        Err(e) => {
            return stop(
                r,
                "inputs",
                format!("target folder cannot be read: {}: {}", target.display(), e),
            )
        }
    };
    if !tgt_meta.is_dir() {
        return stop(
            r,
            "inputs",
            format!("target is not a folder: {}", target.display()),
        );
    }
    if archive_transfer::norm_cmp(&archive_transfer::canonical_or_absolute(source))
        == archive_transfer::norm_cmp(&archive_transfer::canonical_or_absolute(target))
    {
        return stop(
            r,
            "inputs",
            format!(
                "source and target are the same folder: {}",
                source.display()
            ),
        );
    }

    // Source scan: included files with size and SHA-256.
    let src_scan = match archive_transfer::scan_source(source) {
        Ok(s) => s,
        Err(e) => return stop(r, "source scan", e),
    };
    r.source_files = src_scan.files.len();

    // Target scan: open test on every target file (reads each file).
    let tgt_scan = match archive_transfer::scan_source(target) {
        Ok(s) => s,
        Err(e) => {
            return stop(
                r,
                "open test",
                format!("target open test failed: {}", e),
            )
        }
    };
    r.target_files = tgt_scan.files.len();

    let src_map: BTreeMap<String, &ArchiveFile> =
        src_scan.files.iter().map(|f| (f.path.clone(), f)).collect();
    let tgt_map: BTreeMap<String, &ArchiveFile> =
        tgt_scan.files.iter().map(|f| (f.path.clone(), f)).collect();

    // 1. File count: missing and unexpected files stop the run.
    r.missing = src_map
        .keys()
        .filter(|k| !tgt_map.contains_key(*k))
        .cloned()
        .collect();
    r.extra = tgt_map
        .keys()
        .filter(|k| !src_map.contains_key(*k))
        .cloned()
        .collect();
    if !r.missing.is_empty() || !r.extra.is_empty() || r.source_files != r.target_files {
        let mut parts = vec![format!(
            "file count mismatch: source {} file(s), target {} file(s)",
            r.source_files, r.target_files
        )];
        if !r.missing.is_empty() {
            parts.push(format!("missing on target: {}", r.missing.join(", ")));
        }
        if !r.extra.is_empty() {
            parts.push(format!("unexpected on target: {}", r.extra.join(", ")));
        }
        return stop(r, "file count", parts.join("; "));
    }
    r.file_count_match = true;

    // 2. Checksums: compare size and SHA-256 path by path; stop at first mismatch.
    let mut checked = 0usize;
    let mut checked_bytes = 0u64;
    for (path, exp) in &src_map {
        let got = tgt_map[path];
        if exp.size != got.size || exp.sha256 != got.sha256 {
            let msg = format!(
                "{}: expected {} ({} bytes), got {} ({} bytes)",
                path, exp.sha256, exp.size, got.sha256, got.size
            );
            r.mismatches.push(msg.clone());
            r.files_checked = checked;
            r.bytes_checked = checked_bytes;
            return stop(r, "checksums", format!("checksum mismatch: {}", msg));
        }
        checked += 1;
        checked_bytes += exp.size;
    }
    r.files_checked = checked;
    r.bytes_checked = checked_bytes;
    r.checksums_match = true;

    // 3. Open test: open each target file for reading; also open zip archives
    //    through their central directory.
    for path in tgt_map.keys() {
        let Some(rel) = archive_transfer::safe_rel(path) else {
            let msg = format!("unsafe path in target listing: {}", path);
            r.unreadable.push(msg.clone());
            return stop(r, "open test", msg);
        };
        let full = target.join(&rel);
        match File::open(&full) {
            Ok(mut fh) => {
                let mut buf = [0u8; 1];
                if let Err(e) = fh.read(&mut buf) {
                    let msg = format!("{}: {}", path, e);
                    r.unreadable.push(msg.clone());
                    return stop(r, "open test", format!("cannot read target file {}", msg));
                }
            }
            Err(e) => {
                let msg = format!("{}: {}", path, e);
                r.unreadable.push(msg.clone());
                return stop(r, "open test", format!("cannot open target file {}", msg));
            }
        }
    }
    for path in tgt_map.keys() {
        if !path.to_ascii_lowercase().ends_with(".zip") {
            continue;
        }
        let Some(rel) = archive_transfer::safe_rel(path) else {
            continue;
        };
        let full = target.join(&rel);
        match verify_zip_archive(&full) {
            Ok(_) => r.zip_archives_checked += 1,
            Err(e) => {
                let msg = format!("{}: {}", path, e);
                r.unreadable.push(msg.clone());
                return stop(
                    r,
                    "open test",
                    format!("zip archive open test failed: {}", msg),
                );
            }
        }
    }
    r.open_test_ok = true;

    // 4. Git repositories: target fsck and matching HEAD commit.
    let src_git = source.join(".git").exists();
    let tgt_git = target.join(".git").exists();
    if src_git || tgt_git {
        r.git_repo = true;
        if src_git && !tgt_git {
            return stop(
                r,
                "git",
                format!(
                    "target is not a Git repository (source is): {}",
                    target.display()
                ),
            );
        }
    }
    if tgt_git {
        match run_git(target, &["fsck", "--full", "--no-dangling"]) {
            Ok(out) => {
                if !out.status.success() {
                    let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
                    let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
                    let note = if !stderr.is_empty() {
                        stderr
                    } else if !stdout.is_empty() {
                        stdout
                    } else {
                        "repository has errors".to_string()
                    };
                    return stop(
                        r,
                        "git fsck",
                        format!("git fsck failed in {}: {}", target.display(), note),
                    );
                }
                r.git_fsck_ok = true;
            }
            Err(e) => return stop(r, "git fsck", e),
        }
        if src_git {
            let src_head = match git_head(source) {
                Ok(h) => h,
                Err(e) => return stop(r, "git", e),
            };
            let tgt_head = match git_head(target) {
                Ok(h) => h,
                Err(e) => return stop(r, "git", e),
            };
            r.source_commit = src_head.clone();
            r.target_commit = tgt_head.clone();
            r.git_branch = git_branch(target);
            if src_head != tgt_head {
                return stop(
                    r,
                    "git",
                    format!(
                        "git HEAD mismatch: source {}, target {}",
                        short_commit(&src_head),
                        short_commit(&tgt_head)
                    ),
                );
            }
        } else {
            r.target_commit = git_head(target).unwrap_or_default();
            r.git_branch = git_branch(target);
        }
    }

    r.ok = true;
    r.stopped = false;
    r.stage = "done".into();
    r.message = format!(
        "Verified {} file(s) ({} bytes): file count, SHA-256 checksums, open test{} match.",
        r.files_checked,
        r.bytes_checked,
        if r.git_repo { ", git fsck and HEAD" } else { "" }
    );
    r.verified_at = store::now();
    r
}

fn short_commit(commit: &str) -> String {
    if commit.is_empty() {
        "none".to_string()
    } else {
        commit.chars().take(8).collect()
    }
}

fn run_git(dir: &Path, args: &[&str]) -> Result<Output, String> {
    Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .output()
        .map_err(|e| {
            format!(
                "cannot run git {} (is Git installed and on PATH?): {}",
                args.join(" "),
                e
            )
        })
}

fn git_head(dir: &Path) -> Result<String, String> {
    let out = run_git(dir, &["rev-parse", "--verify", "HEAD"])?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
    } else {
        // An empty repository has no HEAD yet.
        Ok(String::new())
    }
}

fn git_branch(dir: &Path) -> String {
    match run_git(dir, &["rev-parse", "--abbrev-ref", "HEAD"]) {
        Ok(out) if out.status.success() => {
            String::from_utf8_lossy(&out.stdout).trim().to_string()
        }
        _ => String::new(),
    }
}

fn le_u16(data: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([data[at], data[at + 1]])
}

fn le_u32(data: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([data[at], data[at + 1], data[at + 2], data[at + 3]])
}

/// Open test for a zip archive: find the end of central directory, walk every
/// central directory entry and check its local header. Returns the entry count.
fn verify_zip_archive(path: &Path) -> Result<usize, String> {
    let data = fs::read(path).map_err(|e| format!("cannot read archive: {}", e))?;
    if data.len() < 22 {
        return Err("not a zip archive (too short)".into());
    }
    let min = data.len().saturating_sub(22 + 65535);
    let mut eocd: Option<usize> = None;
    let mut i = data.len() - 22;
    loop {
        if data[i..i + 4] == [0x50, 0x4b, 0x05, 0x06] {
            eocd = Some(i);
            break;
        }
        if i == min {
            break;
        }
        i -= 1;
    }
    let Some(eocd) = eocd else {
        return Err("not a zip archive (no end of central directory)".into());
    };
    if le_u16(&data, eocd + 4) != 0 || le_u16(&data, eocd + 6) != 0 {
        return Err("multi-disk zip archives are not supported".into());
    }
    let entries_disk = le_u16(&data, eocd + 8) as usize;
    let entries = le_u16(&data, eocd + 10) as usize;
    if entries_disk != entries {
        return Err(format!(
            "zip entry count mismatch in central directory ({} vs {})",
            entries_disk, entries
        ));
    }
    let cd_size = le_u32(&data, eocd + 12) as usize;
    let cd_offset = le_u32(&data, eocd + 16) as usize;
    let Some(cd_end) = cd_offset.checked_add(cd_size) else {
        return Err("zip central directory offset overflow".into());
    };
    if cd_end > eocd {
        return Err("zip central directory points past end of archive".into());
    }
    if cd_size == 0 && entries > 0 {
        return Err("zip central directory is empty but entries are listed".into());
    }
    let mut pos = cd_offset;
    let mut count = 0usize;
    while pos < cd_end && count < entries {
        if pos + 46 > data.len() {
            return Err("truncated zip central directory entry".into());
        }
        if le_u32(&data, pos) != 0x0201_4b50 {
            return Err(format!("bad central directory signature at offset {}", pos));
        }
        let name_len = le_u16(&data, pos + 28) as usize;
        let extra_len = le_u16(&data, pos + 30) as usize;
        let comment_len = le_u16(&data, pos + 32) as usize;
        let local = le_u32(&data, pos + 42) as usize;
        let Some(next) = pos.checked_add(46 + name_len + extra_len + comment_len) else {
            return Err("zip central directory entry length overflow".into());
        };
        if next > cd_end {
            return Err("zip central directory entry overflows its size".into());
        }
        if name_len == 0 {
            return Err("zip entry has an empty name".into());
        }
        if local + 30 > data.len() || le_u32(&data, local) != 0x0403_4b50 {
            return Err(format!("bad local header for zip entry at offset {}", local));
        }
        pos = next;
        count += 1;
    }
    if count != entries {
        return Err(format!(
            "zip central directory has {} entries, header says {}",
            count, entries
        ));
    }
    if pos != cd_end {
        return Err("zip central directory size does not match its entries".into());
    }
    Ok(entries)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{SystemTime, UNIX_EPOCH};

    static SEQ: AtomicU64 = AtomicU64::new(0);

    struct TestDir {
        path: std::path::PathBuf,
    }

    impl TestDir {
        fn new(tag: &str) -> Self {
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0);
            let seq = SEQ.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "fbx-transfer-verify-{}-{}-{}-{}",
                tag,
                std::process::id(),
                nanos,
                seq
            ));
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

    fn minimal_zip(name: &str, payload: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        out.extend_from_slice(&20u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0x0021u16.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        out.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        out.extend_from_slice(&(name.len() as u16).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(name.as_bytes());
        out.extend_from_slice(payload);
        let cd_offset = out.len() as u32;
        let mut cd = Vec::new();
        cd.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
        cd.extend_from_slice(&20u16.to_le_bytes());
        cd.extend_from_slice(&20u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0x0021u16.to_le_bytes());
        cd.extend_from_slice(&0u32.to_le_bytes());
        cd.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        cd.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        cd.extend_from_slice(&(name.len() as u16).to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u32.to_le_bytes());
        cd.extend_from_slice(&0u32.to_le_bytes());
        cd.extend_from_slice(name.as_bytes());
        let cd_size = cd.len() as u32;
        out.extend_from_slice(&cd);
        out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&cd_size.to_le_bytes());
        out.extend_from_slice(&cd_offset.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out
    }

    fn git(dir: &Path, args: &[&str]) {
        let out = Command::new("git")
            .arg("-C")
            .arg(dir)
            .args(args)
            .output()
            .expect("run git");
        assert!(
            out.status.success(),
            "git {:?} failed in {}: {}",
            args,
            dir.display(),
            String::from_utf8_lossy(&out.stderr)
        );
    }

    fn init_repo(dir: &Path) {
        fs::create_dir_all(dir).unwrap();
        git(dir, &["init", "-q", "-b", "main"]);
        git(dir, &["config", "user.email", "tester@example.com"]);
        git(dir, &["config", "user.name", "Tester"]);
        git(dir, &["config", "core.autocrlf", "false"]);
        git(dir, &["config", "core.safecrlf", "false"]);
    }

    fn find_loose_object(repo: &Path) -> std::path::PathBuf {
        let objects = repo.join(".git").join("objects");
        for entry in fs::read_dir(&objects).unwrap() {
            let entry = entry.unwrap();
            let name = entry.file_name().to_string_lossy().to_string();
            if name.len() == 2 && entry.path().is_dir() {
                for obj in fs::read_dir(entry.path()).unwrap() {
                    let obj = obj.unwrap();
                    if obj.path().is_file() {
                        return obj.path();
                    }
                }
            }
        }
        panic!("no loose git object found in {}", objects.display());
    }

    #[test]
    fn pass_checks_file_count_checksums_open_and_zip() {
        let root = TestDir::new("pass");
        let src = root.path.join("source");
        let dst = root.path.join("target");
        write(&src, "main.txt", b"hello transfer\n");
        write(&src, "nested/data.bin", &[1u8, 2, 3, 4]);
        write(&src, "bundle.zip", &minimal_zip("note.txt", b"zipped"));
        write(&src, ".env", b"SECRET=1");
        write(&src, "debug.log", b"log line\n");
        copy_dir(&src, &dst);

        let r = verify(&src, &dst, "demo");
        assert!(r.ok, "unexpected failure: {} ({})", r.error, r.stage);
        assert!(!r.stopped);
        assert_eq!(r.stage, "done");
        assert_eq!(r.source_files, 3);
        assert_eq!(r.target_files, 3);
        assert_eq!(r.files_checked, 3);
        assert!(r.file_count_match);
        assert!(r.checksums_match);
        assert!(r.open_test_ok);
        assert_eq!(r.zip_archives_checked, 1);
        assert!(!r.git_repo);
        assert!(r.error.is_empty());
        assert!(r.message.starts_with("Verified 3 file(s)"));
    }

    #[test]
    fn missing_and_extra_files_stop_at_file_count() {
        let root = TestDir::new("count");
        let src = root.path.join("source");
        let dst = root.path.join("target");
        write(&src, "a.txt", b"one");
        write(&src, "b.txt", b"two");
        copy_dir(&src, &dst);
        fs::remove_file(dst.join("b.txt")).unwrap();
        write(&dst, "extra.txt", b"extra");

        let r = verify(&src, &dst, "demo");
        assert!(!r.ok);
        assert!(r.stopped);
        assert_eq!(r.stage, "file count");
        assert!(!r.file_count_match);
        assert_eq!(r.missing, vec!["b.txt".to_string()]);
        assert_eq!(r.extra, vec!["extra.txt".to_string()]);
        assert!(r.error.contains("file count mismatch"));
        assert!(r.error.contains("b.txt"));
        assert!(r.error.contains("extra.txt"));
        assert!(!r.checksums_match);
        assert_eq!(r.files_checked, 0);
    }

    #[test]
    fn checksum_mismatch_stops_and_reports_path() {
        let root = TestDir::new("checksum");
        let src = root.path.join("source");
        let dst = root.path.join("target");
        write(&src, "a.txt", b"same");
        write(&src, "b.txt", b"expected content");
        copy_dir(&src, &dst);
        write(&dst, "b.txt", b"changed content");

        let r = verify(&src, &dst, "demo");
        assert!(!r.ok);
        assert!(r.stopped);
        assert_eq!(r.stage, "checksums");
        assert!(r.file_count_match);
        assert!(!r.checksums_match);
        assert_eq!(r.files_checked, 1);
        assert_eq!(r.mismatches.len(), 1);
        assert!(r.mismatches[0].starts_with("b.txt: expected "));
        assert!(r.error.contains("checksum mismatch"));
        assert!(r.error.contains("b.txt"));
        assert!(!r.open_test_ok);
    }

    #[test]
    fn corrupt_zip_fails_open_test_after_checksums_match() {
        let root = TestDir::new("zip");
        let src = root.path.join("source");
        let dst = root.path.join("target");
        write(&src, "note.txt", b"same");
        write(&src, "broken.zip", b"PK\x03\x04 this is not a complete zip archive");
        copy_dir(&src, &dst);

        let r = verify(&src, &dst, "demo");
        assert!(!r.ok, "corrupt zip should fail: {}", r.message);
        assert!(r.stopped);
        assert_eq!(r.stage, "open test");
        assert!(r.file_count_match);
        assert!(r.checksums_match);
        assert!(!r.open_test_ok);
        assert!(r.error.contains("broken.zip"));
        assert!(r.error.contains("zip archive open test failed"));
        assert_eq!(r.zip_archives_checked, 0);
    }

    #[test]
    fn git_repo_verifies_commit_and_fsck() {
        let root = TestDir::new("git-pass");
        let src = root.path.join("source");
        let dst = root.path.join("target");
        init_repo(&src);
        write(&src, "main.rs", b"fn main() {}\n");
        git(&src, &["add", "."]);
        git(&src, &["commit", "-q", "-m", "first"]);
        copy_dir(&src, &dst);

        let r = verify(&src, &dst, "demo");
        assert!(r.ok, "unexpected failure: {} ({})", r.error, r.stage);
        assert!(r.git_repo);
        assert!(r.git_fsck_ok);
        assert_eq!(r.source_commit, r.target_commit);
        assert_eq!(r.source_commit.len(), 40);
        assert_eq!(r.git_branch, "main");
        assert_eq!(r.files_checked, 1);
    }

    #[test]
    fn corrupt_git_object_stops_at_fsck() {
        let root = TestDir::new("git-bad");
        let src = root.path.join("source");
        let dst = root.path.join("target");
        init_repo(&src);
        write(&src, "main.rs", b"fn main() {}\n");
        git(&src, &["add", "."]);
        git(&src, &["commit", "-q", "-m", "first"]);
        copy_dir(&src, &dst);

        let obj = find_loose_object(&dst);
        let mut perms = fs::metadata(&obj).unwrap().permissions();
        #[cfg(windows)]
        perms.set_readonly(false);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            perms.set_mode(0o644);
        }
        fs::set_permissions(&obj, perms).unwrap();
        fs::write(&obj, b"corrupt object bytes").unwrap();

        let r = verify(&src, &dst, "demo");
        assert!(!r.ok, "corrupt git repo should fail: {}", r.message);
        assert!(r.stopped);
        assert_eq!(r.stage, "git fsck");
        assert!(r.git_repo);
        assert!(!r.git_fsck_ok);
        assert!(r.error.contains("git fsck failed"));
        assert!(r.error.contains(&dst.display().to_string()));
    }

    #[test]
    fn git_head_mismatch_stops_at_git() {
        let root = TestDir::new("git-head");
        let src = root.path.join("source");
        let dst = root.path.join("target");
        init_repo(&src);
        write(&src, "main.rs", b"fn main() {}\n");
        git(&src, &["add", "."]);
        git(&src, &["commit", "-q", "-m", "first"]);
        copy_dir(&src, &dst);
        git(&src, &["commit", "-q", "--allow-empty", "-m", "second"]);

        let r = verify(&src, &dst, "demo");
        assert!(!r.ok);
        assert!(r.stopped);
        assert_eq!(r.stage, "git");
        assert!(r.git_fsck_ok);
        assert_ne!(r.source_commit, r.target_commit);
        assert!(r.error.contains("git HEAD mismatch"));
    }

    #[test]
    fn missing_target_and_same_folder_are_refused() {
        let root = TestDir::new("inputs");
        let src = root.path.join("source");
        write(&src, "a.txt", b"one");

        let r = verify(&src, &root.path.join("missing"), "demo");
        assert!(!r.ok);
        assert_eq!(r.stage, "inputs");
        assert!(r.error.contains("target folder cannot be read"));

        let r = verify(&src, &src, "demo");
        assert!(!r.ok);
        assert_eq!(r.stage, "inputs");
        assert!(r.error.contains("same folder"));
    }
}
