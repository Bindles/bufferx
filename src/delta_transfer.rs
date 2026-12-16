//! Delta transfer mode for large folders: copy once, then send only new or
//! changed files.
//!
//! The first transfer copies every included file to a new or empty target and
//! writes a manifest to `<target>/.fbx-delta/manifest.json`. Later transfers
//! check the target copy against that manifest, compare it with the source by
//! size and SHA-256, and copy only new or changed files. Files removed from
//! the source are listed in the plan and removed on apply. The target is
//! refused when it has no previous manifest or when its files changed since
//! the last transfer, so foreign files are never overwritten. Scans reuse the
//! archive transfer excludes (caches, profiles, logs, secrets).

use crate::archive_transfer::{
    self, default_excludes, sha256_hex, ArchiveFile, SourceScan,
};
use crate::files;
use crate::store;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

pub const METHOD: &str = "delta-sync";
pub const MANIFEST_DIR: &str = ".fbx-delta";
pub const MANIFEST_FILE: &str = "manifest.json";
pub const MANIFEST_VERSION: u32 = 1;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct DeltaManifest {
    pub version: u32,
    pub project: String,
    pub updated_at: u64,
    pub files: Vec<ArchiveFile>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct DeltaItem {
    /// POSIX path relative to the target root.
    pub path: String,
    pub size: u64,
    pub sha256: String,
    /// `new` or `changed`.
    pub action: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct DeltaTransferPlan {
    pub project: String,
    pub source: String,
    pub target: String,
    /// `delta-sync`.
    pub method: String,
    /// `new`, `empty`, `copy` or `blocked`.
    pub target_state: String,
    /// True when the target has no previous copy (all files are sent).
    pub first_transfer: bool,
    /// Every included source file with size and SHA-256.
    pub files: Vec<ArchiveFile>,
    pub total_files: usize,
    pub total_bytes: u64,
    /// New or changed files to copy. Empty when nothing changed.
    pub send: Vec<DeltaItem>,
    pub send_files: usize,
    pub send_bytes: u64,
    pub unchanged_files: usize,
    pub unchanged_bytes: u64,
    /// Paths in the previous manifest that are gone from the source.
    pub removed: Vec<String>,
    pub removed_count: usize,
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
pub struct DeltaTransferReport {
    pub plan: DeltaTransferPlan,
    pub applied: bool,
    pub verified: bool,
    pub checksums_match: bool,
    pub files_sent: usize,
    pub bytes_sent: u64,
    pub files_unchanged: usize,
    pub removed_applied: Vec<String>,
    pub files_checked: usize,
    pub mismatches: Vec<String>,
    pub manifest_path: String,
    pub message: String,
    pub finished_at: u64,
}

pub fn manifest_path(target: &Path) -> PathBuf {
    target.join(MANIFEST_DIR).join(MANIFEST_FILE)
}

fn read_manifest(target: &Path) -> Result<Option<DeltaManifest>, String> {
    let path = manifest_path(target);
    if !path.exists() {
        return Ok(None);
    }
    let raw = fs::read_to_string(&path)
        .map_err(|e| format!("cannot read delta manifest {}: {}", path.display(), e))?;
    let manifest: DeltaManifest = serde_json::from_str(&raw)
        .map_err(|e| format!("invalid delta manifest {}: {}", path.display(), e))?;
    if manifest.version != MANIFEST_VERSION {
        return Err(format!(
            "unsupported delta manifest version {} in {}",
            manifest.version,
            path.display()
        ));
    }
    let mut seen: BTreeMap<String, ()> = BTreeMap::new();
    for f in &manifest.files {
        if archive_transfer::safe_rel(&f.path).is_none() {
            return Err(format!("unsafe path in delta manifest: {}", f.path));
        }
        if f.sha256.len() != 64 || !f.sha256.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(format!("bad checksum in delta manifest: {}", f.path));
        }
        if seen.insert(f.path.clone(), ()).is_some() {
            return Err(format!("duplicate path in delta manifest: {}", f.path));
        }
    }
    Ok(Some(manifest))
}

/// List every file in a target copy, skipping the `.fbx-delta` manifest folder.
fn list_copy_files(root: &Path) -> Result<Vec<String>, String> {
    fn walk(root: &Path, rel: &str, out: &mut Vec<String>) -> Result<(), String> {
        let dir = if rel.is_empty() {
            root.to_path_buf()
        } else {
            root.join(rel)
        };
        let rd = fs::read_dir(&dir).map_err(|e| format!("{}: {}", dir.display(), e))?;
        let mut entries: Vec<_> = Vec::new();
        for item in rd {
            entries.push(item.map_err(|e| format!("{}: {}", dir.display(), e))?);
        }
        entries.sort_by_key(|e| e.file_name());
        for entry in entries {
            let name = entry.file_name().to_string_lossy().to_string();
            if rel.is_empty() && name == MANIFEST_DIR {
                continue;
            }
            let child = if rel.is_empty() {
                name
            } else {
                format!("{}/{}", rel, name)
            };
            let meta = fs::symlink_metadata(entry.path())
                .map_err(|e| format!("{}: {}", entry.path().display(), e))?;
            if meta.is_dir() {
                walk(root, &child, out)?;
            } else {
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

/// Blockers when a target copy no longer matches its last manifest.
fn check_copy(target: &Path, manifest: &DeltaManifest) -> Vec<String> {
    let mut blockers = Vec::new();
    let mut expected: BTreeMap<&str, &ArchiveFile> = BTreeMap::new();
    for f in &manifest.files {
        expected.insert(f.path.as_str(), f);
    }
    for f in &manifest.files {
        let Some(rel) = archive_transfer::safe_rel(&f.path) else {
            blockers.push(format!("unsafe path in delta manifest: {}", f.path));
            continue;
        };
        let full = target.join(&rel);
        match fs::read(&full) {
            Ok(bytes) => {
                if bytes.len() as u64 != f.size || sha256_hex(&bytes) != f.sha256 {
                    blockers.push(format!(
                        "target file changed since the last transfer: {}; fix or remove the target copy before a delta transfer.",
                        f.path
                    ));
                }
            }
            Err(_) => blockers.push(format!(
                "target copy is missing a file from the last transfer: {}; run a full transfer to a new or empty target.",
                f.path
            )),
        }
    }
    match list_copy_files(target) {
        Ok(actual) => {
            for rel in actual {
                if !expected.contains_key(rel.as_str()) {
                    blockers.push(format!(
                        "unexpected file on target: {}; choose an empty folder so no file is overwritten.",
                        rel
                    ));
                }
            }
        }
        Err(e) => blockers.push(format!("cannot list target folder: {}", e)),
    }
    blockers
}

fn verify_target(target: &Path, files: &[ArchiveFile]) -> (bool, usize, Vec<String>) {
    let mut mismatches: Vec<String> = Vec::new();
    let mut expected: BTreeMap<&str, &ArchiveFile> = BTreeMap::new();
    for f in files {
        expected.insert(f.path.as_str(), f);
    }
    for f in files {
        let Some(rel) = archive_transfer::safe_rel(&f.path) else {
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
    match list_copy_files(target) {
        Ok(actual) => {
            for rel in actual {
                if !expected.contains_key(rel.as_str()) {
                    mismatches.push(format!("unexpected file on target: {}", rel));
                }
            }
        }
        Err(e) => mismatches.push(format!("cannot list target folder: {}", e)),
    }
    (mismatches.is_empty(), files.len(), mismatches)
}

/// Build a dry-run delta transfer plan. No file is created or changed.
pub fn plan(source: &Path, target: &Path, project: &str) -> Result<DeltaTransferPlan, String> {
    if !source.exists() {
        return Err(format!("source folder not found: {}", source.display()));
    }
    if !source.is_dir() {
        return Err(format!("source is not a folder: {}", source.display()));
    }
    let src = archive_transfer::canonical_or_absolute(source);
    let dst = archive_transfer::canonical_or_absolute(target);

    let mut blockers: Vec<String> = Vec::new();
    if src.join(".git").exists() {
        blockers.push(
            "source is a Git repository; use fbx transfer-git for Git folders, or delta transfer a folder without .git."
                .to_string(),
        );
    }
    let ns = archive_transfer::norm_cmp(&src);
    let nt = archive_transfer::norm_cmp(&dst);
    let target_inside_source = nt.starts_with(&format!("{}/", ns));
    let source_inside_target = ns.starts_with(&format!("{}/", nt));
    if ns == nt {
        blockers.push(
            "source and target are the same folder; no transfer is needed.".to_string(),
        );
    } else if target_inside_source {
        blockers.push(format!(
            "target is inside source ({}); choose a folder outside the folder to transfer.",
            target.display()
        ));
    } else if source_inside_target {
        blockers.push(format!(
            "source is inside target ({}); choose a separate target folder.",
            target.display()
        ));
    }

    let mut target_state = "blocked".to_string();
    let mut first_transfer = true;
    let mut previous: Option<DeltaManifest> = None;
    if !(ns == nt || target_inside_source || source_inside_target) {
        if !dst.exists() {
            target_state = "new".to_string();
        } else if !dst.is_dir() {
            blockers.push(format!(
                "target path exists and is not a folder: {}",
                target.display()
            ));
        } else {
            match fs::read_dir(&dst) {
                Ok(mut rd) => {
                    if rd.next().is_none() {
                        target_state = "empty".to_string();
                    } else {
                        match read_manifest(&dst) {
                            Ok(Some(manifest)) => {
                                let drift = check_copy(&dst, &manifest);
                                if drift.is_empty() {
                                    target_state = "copy".to_string();
                                    first_transfer = false;
                                    previous = Some(manifest);
                                } else {
                                    blockers.extend(drift);
                                }
                            }
                            Ok(None) => blockers.push(format!(
                                "target folder exists and is not empty, and it has no previous delta manifest ({}); choose an empty folder for the first transfer so no file is overwritten.",
                                target.display()
                            )),
                            Err(e) => blockers.push(e),
                        }
                    }
                }
                Err(e) => blockers.push(format!(
                    "cannot read target folder {}: {}",
                    target.display(),
                    e
                )),
            }
        }
    }

    let scan: SourceScan = archive_transfer::scan_source(&src)?;
    let total_bytes: u64 = scan.files.iter().map(|f| f.size).sum();

    let mut send: Vec<DeltaItem> = Vec::new();
    let mut removed: Vec<String> = Vec::new();
    let mut unchanged_files = 0usize;
    let mut unchanged_bytes = 0u64;
    if let Some(prev) = &previous {
        let prev_map: BTreeMap<&str, &ArchiveFile> =
            prev.files.iter().map(|f| (f.path.as_str(), f)).collect();
        let src_paths: BTreeMap<&str, ()> =
            scan.files.iter().map(|f| (f.path.as_str(), ())).collect();
        for f in &scan.files {
            match prev_map.get(f.path.as_str()) {
                Some(old) if old.size == f.size && old.sha256 == f.sha256 => {
                    unchanged_files += 1;
                    unchanged_bytes += f.size;
                }
                Some(_) => send.push(DeltaItem {
                    path: f.path.clone(),
                    size: f.size,
                    sha256: f.sha256.clone(),
                    action: "changed".to_string(),
                }),
                None => send.push(DeltaItem {
                    path: f.path.clone(),
                    size: f.size,
                    sha256: f.sha256.clone(),
                    action: "new".to_string(),
                }),
            }
        }
        for old in &prev.files {
            if !src_paths.contains_key(old.path.as_str()) {
                removed.push(old.path.clone());
            }
        }
        removed.sort();
    } else {
        for f in &scan.files {
            send.push(DeltaItem {
                path: f.path.clone(),
                size: f.size,
                sha256: f.sha256.clone(),
                action: "new".to_string(),
            });
        }
    }
    let send_files = send.len();
    let send_bytes: u64 = send.iter().map(|f| f.size).sum();

    let mut warnings = scan.warnings;
    if scan.files.is_empty() {
        warnings.push("no files to send after excludes; the target will be empty.".to_string());
    } else if !first_transfer && send.is_empty() && removed.is_empty() {
        warnings.push("no changes: target already matches the source.".to_string());
    }

    let project_label = if project.trim().is_empty() {
        src.file_name()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| "project".to_string())
    } else {
        project.trim().to_string()
    };
    let ready = blockers.is_empty();
    Ok(DeltaTransferPlan {
        project: project_label,
        source: files::clean_path(&src),
        target: files::clean_path(&dst),
        method: METHOD.to_string(),
        target_state,
        first_transfer,
        total_files: scan.files.len(),
        total_bytes,
        files: scan.files,
        send_files,
        send_bytes,
        send,
        unchanged_files,
        unchanged_bytes,
        removed_count: removed.len(),
        removed,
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

/// Apply a delta transfer: copy only new or changed files, remove files gone
/// from the source, verify every target checksum and save the new manifest.
pub fn apply(source: &Path, target: &Path, project: &str) -> Result<DeltaTransferReport, String> {
    let plan = plan(source, target, project)?;
    if !plan.ready {
        return Err(format!(
            "delta transfer is blocked:\n- {}",
            plan.blockers.join("\n- ")
        ));
    }
    let src = archive_transfer::canonical_or_absolute(source);
    let dst = archive_transfer::canonical_or_absolute(target);
    fs::create_dir_all(&dst)
        .map_err(|e| format!("cannot create target folder {}: {}", dst.display(), e))?;

    let mut files_sent = 0usize;
    let mut bytes_sent = 0u64;
    for item in &plan.send {
        let rel = archive_transfer::safe_rel(&item.path)
            .ok_or_else(|| format!("unsafe path in delta plan: {}", item.path))?;
        let bytes = fs::read(src.join(&rel))
            .map_err(|e| format!("cannot read source file {}: {}", item.path, e))?;
        if bytes.len() as u64 != item.size || sha256_hex(&bytes) != item.sha256 {
            return Err(format!("source file changed during transfer: {}", item.path));
        }
        let out_path = dst.join(&rel);
        if let Some(parent) = out_path.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("cannot create folder for {}: {}", item.path, e))?;
        }
        fs::write(&out_path, &bytes)
            .map_err(|e| format!("cannot write target file {}: {}", item.path, e))?;
        files_sent += 1;
        bytes_sent += bytes.len() as u64;
    }

    let mut removed_applied: Vec<String> = Vec::new();
    for rel_str in &plan.removed {
        let rel = archive_transfer::safe_rel(rel_str)
            .ok_or_else(|| format!("unsafe path in delta plan: {}", rel_str))?;
        let full = dst.join(&rel);
        match fs::remove_file(&full) {
            Ok(()) => {
                removed_applied.push(rel_str.clone());
                let mut parent = full.parent().map(|p| p.to_path_buf());
                while let Some(p) = parent {
                    if p == dst || !p.starts_with(&dst) {
                        break;
                    }
                    if fs::remove_dir(&p).is_err() {
                        break;
                    }
                    parent = p.parent().map(|q| q.to_path_buf());
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(format!("cannot remove target file {}: {}", rel_str, e)),
        }
    }

    let (checksums_match, files_checked, mismatches) = verify_target(&dst, &plan.files);
    let mut manifest_written = String::new();
    if checksums_match {
        let dir = dst.join(MANIFEST_DIR);
        fs::create_dir_all(&dir)
            .map_err(|e| format!("cannot create manifest folder {}: {}", dir.display(), e))?;
        let manifest = DeltaManifest {
            version: MANIFEST_VERSION,
            project: plan.project.clone(),
            updated_at: store::now(),
            files: plan.files.clone(),
        };
        let text = serde_json::to_string_pretty(&manifest)
            .map_err(|e| format!("cannot format delta manifest: {}", e))?;
        let path = manifest_path(&dst);
        fs::write(&path, format!("{}\n", text))
            .map_err(|e| format!("cannot write delta manifest {}: {}", path.display(), e))?;
        manifest_written = files::clean_path(&path);
    }

    let message = if !checksums_match {
        format!("Checksum verification failed: {}", mismatches.join("; "))
    } else if plan.first_transfer {
        format!(
            "First transfer copied {} file(s) ({} bytes); manifest saved.",
            files_sent, bytes_sent
        )
    } else if files_sent == 0 && removed_applied.is_empty() {
        format!(
            "No changes: 0 bytes sent; {} file(s) unchanged.",
            plan.unchanged_files
        )
    } else {
        format!(
            "Delta transfer sent {} file(s) ({} bytes); {} file(s) unchanged; {} removed.",
            files_sent,
            bytes_sent,
            plan.unchanged_files,
            removed_applied.len()
        )
    };
    let verified = checksums_match;
    let files_unchanged = plan.unchanged_files;
    Ok(DeltaTransferReport {
        plan,
        applied: true,
        verified,
        checksums_match,
        files_sent,
        bytes_sent,
        files_unchanged,
        removed_applied,
        files_checked,
        mismatches,
        manifest_path: manifest_written,
        message,
        finished_at: store::now(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    struct TestDir {
        path: PathBuf,
    }

    impl TestDir {
        fn new(name: &str) -> Self {
            let path = std::env::temp_dir().join(format!(
                "fbx-delta-transfer-test-{}-{}-{}",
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
    fn delta_first_transfer_then_only_changed_files_are_sent() {
        let root = TestDir::new("delta");
        let src = root.path.join("src");
        let dst = root.path.join("dst");
        write(&src, "a.txt", b"one\n");
        write(&src, "b.txt", b"two\n");
        write(&src, "nested/c.txt", b"three\n");
        // Excluded paths never enter the copy or the manifest.
        write(&src, ".env", b"TOKEN=secret\n");
        write(&src, "node_modules/pkg/index.js", b"cache\n");
        write(&src, "debug.log", b"log line\n");

        let first = plan(&src, &dst, "assets").unwrap();
        assert!(first.ready, "first plan ready: {:?}", first.blockers);
        assert_eq!(first.method, METHOD);
        assert_eq!(first.target_state, "new");
        assert!(first.first_transfer);
        assert_eq!(first.total_files, 3);
        assert_eq!(first.send_files, 3);
        assert_eq!(first.send_bytes, first.total_bytes);
        assert_eq!(first.unchanged_files, 0);
        assert_eq!(first.removed_count, 0);
        assert!(first.send.iter().all(|f| f.action == "new"));
        assert_eq!(first.excluded_count, 3);
        assert!(first.send.iter().all(|f| !f.path.starts_with(".env")));
        assert!(!dst.exists(), "plan must not create the target");

        let report = apply(&src, &dst, "assets").unwrap();
        assert!(report.applied);
        assert!(report.verified, "{}", report.message);
        assert!(report.checksums_match);
        assert_eq!(report.files_sent, 3);
        assert_eq!(report.bytes_sent, first.total_bytes);
        assert_eq!(report.files_checked, 3);
        assert!(report.mismatches.is_empty());
        assert!(
            report.message.starts_with("First transfer copied 3 file(s)"),
            "{}",
            report.message
        );
        assert_eq!(fs::read(dst.join("a.txt")).unwrap(), b"one\n");
        assert_eq!(fs::read(dst.join("nested/c.txt")).unwrap(), b"three\n");
        assert!(!dst.join(".env").exists());
        assert!(!dst.join("node_modules").exists());
        assert!(!dst.join("debug.log").exists());
        assert!(manifest_path(&dst).is_file());
        assert!(!manifest_path(&dst).starts_with(&dst.join("a.txt")));

        // Second transfer with no source changes sends nothing.
        let second = plan(&src, &dst, "assets").unwrap();
        assert!(second.ready, "second plan ready: {:?}", second.blockers);
        assert_eq!(second.target_state, "copy");
        assert!(!second.first_transfer);
        assert_eq!(second.send_files, 0);
        assert_eq!(second.send_bytes, 0);
        assert_eq!(second.unchanged_files, 3);
        assert_eq!(second.unchanged_bytes, first.total_bytes);
        assert!(second.removed.is_empty());
        assert!(second.warnings.iter().any(|w| w.contains("no changes")), "{:?}", second.warnings);
        let second_report = apply(&src, &dst, "assets").unwrap();
        assert!(second_report.verified, "{}", second_report.message);
        assert_eq!(second_report.files_sent, 0);
        assert_eq!(second_report.bytes_sent, 0);
        assert_eq!(second_report.files_unchanged, 3);
        assert!(
            second_report.message.starts_with("No changes: 0 bytes sent"),
            "{}",
            second_report.message
        );

        // Change one file (same size, new bytes), add one, remove one.
        write(&src, "a.txt", b"ONE\n");
        write(&src, "d.txt", b"four\n");
        fs::remove_file(src.join("nested/c.txt")).unwrap();

        let third = plan(&src, &dst, "assets").unwrap();
        assert!(third.ready, "third plan ready: {:?}", third.blockers);
        assert_eq!(third.target_state, "copy");
        assert!(!third.first_transfer);
        assert_eq!(third.total_files, 3);
        assert_eq!(third.send_files, 2);
        assert_eq!(third.send_bytes, 4 + 5);
        assert_eq!(third.unchanged_files, 1);
        assert_eq!(third.removed, vec!["nested/c.txt".to_string()]);
        let changed = third.send.iter().find(|f| f.path == "a.txt").unwrap();
        assert_eq!(changed.action, "changed");
        let added = third.send.iter().find(|f| f.path == "d.txt").unwrap();
        assert_eq!(added.action, "new");
        assert!(third.send.iter().all(|f| f.path != "b.txt"));

        let third_report = apply(&src, &dst, "assets").unwrap();
        assert!(third_report.verified, "{}", third_report.message);
        assert_eq!(third_report.files_sent, 2);
        assert_eq!(third_report.bytes_sent, 9);
        assert_eq!(third_report.files_unchanged, 1);
        assert_eq!(third_report.removed_applied, vec!["nested/c.txt".to_string()]);
        assert_eq!(fs::read(dst.join("a.txt")).unwrap(), b"ONE\n");
        assert_eq!(fs::read(dst.join("b.txt")).unwrap(), b"two\n");
        assert_eq!(fs::read(dst.join("d.txt")).unwrap(), b"four\n");
        assert!(!dst.join("nested/c.txt").exists());
        assert!(!dst.join("nested").exists());
        assert!(
            third_report.message.starts_with("Delta transfer sent 2 file(s) (9 bytes); 1 file(s) unchanged; 1 removed."),
            "{}",
            third_report.message
        );

        // The saved manifest now matches the new source, so a fourth plan is empty.
        let fourth = plan(&src, &dst, "assets").unwrap();
        assert!(fourth.ready, "fourth plan ready: {:?}", fourth.blockers);
        assert_eq!(fourth.send_files, 0);
        assert_eq!(fourth.unchanged_files, 3);
        assert_eq!(fourth.removed_count, 0);
        let fourth_report = apply(&src, &dst, "assets").unwrap();
        assert!(fourth_report.verified, "{}", fourth_report.message);
        assert_eq!(fourth_report.bytes_sent, 0);
        assert_eq!(fourth_report.files_sent, 0);
    }

    #[test]
    fn delta_refuses_foreign_or_changed_targets() {
        let root = TestDir::new("refuse-target");
        let src = root.path.join("src");
        write(&src, "a.txt", b"one\n");
        write(&src, "b.txt", b"two\n");

        // Non-empty target without a previous manifest is refused and untouched.
        let busy = root.path.join("busy");
        write(&busy, "keep.txt", b"mine\n");
        let busy_plan = plan(&src, &busy, "demo").unwrap();
        assert!(!busy_plan.ready);
        assert!(
            busy_plan.blockers.iter().any(|b| b.contains("no previous delta manifest")),
            "{:?}",
            busy_plan.blockers
        );
        assert_eq!(fs::read(busy.join("keep.txt")).unwrap(), b"mine\n");
        let err = apply(&src, &busy, "demo").unwrap_err();
        assert!(err.contains("blocked"), "{}", err);

        // First transfer to an empty folder works.
        let dst = root.path.join("dst");
        fs::create_dir_all(&dst).unwrap();
        let empty_plan = plan(&src, &dst, "demo").unwrap();
        assert!(empty_plan.ready, "empty target ready: {:?}", empty_plan.blockers);
        assert_eq!(empty_plan.target_state, "empty");
        assert!(empty_plan.first_transfer);
        let report = apply(&src, &dst, "demo").unwrap();
        assert!(report.verified, "{}", report.message);

        // A changed target file blocks the next delta transfer.
        write(&dst, "a.txt", b"local edit\n");
        let plan_changed = plan(&src, &dst, "demo").unwrap();
        assert!(!plan_changed.ready);
        assert!(
            plan_changed
                .blockers
                .iter()
                .any(|b| b.contains("target file changed since the last transfer: a.txt")),
            "{:?}",
            plan_changed.blockers
        );
        assert_eq!(fs::read(dst.join("a.txt")).unwrap(), b"local edit\n");

        // A missing target file blocks too.
        fs::remove_file(dst.join("a.txt")).unwrap();
        let plan_missing = plan(&src, &dst, "demo").unwrap();
        assert!(!plan_missing.ready);
        assert!(
            plan_missing
                .blockers
                .iter()
                .any(|b| b.contains("missing a file from the last transfer: a.txt")),
            "{:?}",
            plan_missing.blockers
        );
        write(&dst, "a.txt", b"one\n");

        // An extra file on the target blocks.
        write(&dst, "extra.txt", b"extra\n");
        let plan_extra = plan(&src, &dst, "demo").unwrap();
        assert!(!plan_extra.ready);
        assert!(
            plan_extra
                .blockers
                .iter()
                .any(|b| b.contains("unexpected file on target: extra.txt")),
            "{:?}",
            plan_extra.blockers
        );
        fs::remove_file(dst.join("extra.txt")).unwrap();
        assert!(plan(&src, &dst, "demo").unwrap().ready);

        // A bad manifest is reported, not ignored.
        let mpath = manifest_path(&dst);
        let good = fs::read_to_string(&mpath).unwrap();
        fs::write(&mpath, "not json").unwrap();
        let plan_bad = plan(&src, &dst, "demo").unwrap();
        assert!(!plan_bad.ready);
        assert!(
            plan_bad.blockers.iter().any(|b| b.contains("invalid delta manifest")),
            "{:?}",
            plan_bad.blockers
        );
        fs::write(&mpath, &good).unwrap();

        // Unsafe manifest paths are refused.
        let bad = DeltaManifest {
            version: MANIFEST_VERSION,
            project: "demo".to_string(),
            updated_at: 0,
            files: vec![ArchiveFile {
                path: "../escape.txt".to_string(),
                size: 1,
                sha256: "0".repeat(64),
            }],
        };
        fs::write(&mpath, serde_json::to_string(&bad).unwrap()).unwrap();
        let plan_unsafe = plan(&src, &dst, "demo").unwrap();
        assert!(!plan_unsafe.ready);
        assert!(
            plan_unsafe
                .blockers
                .iter()
                .any(|b| b.contains("unsafe path in delta manifest: ../escape.txt")),
            "{:?}",
            plan_unsafe.blockers
        );
        fs::write(&mpath, &good).unwrap();

        // Verify catches a corrupted target copy.
        write(&dst, "b.txt", b"tampered\n");
        let (ok, checked, mismatches) = verify_target(&dst, &report.plan.files);
        assert!(!ok);
        assert_eq!(checked, 2);
        assert!(mismatches.iter().any(|m| m.contains("checksum differs on target: b.txt")));
    }

    #[test]
    fn delta_refuses_unsafe_inputs() {
        let root = TestDir::new("refuse-input");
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

        // Target inside source and source inside target.
        let inside = plan(&src, &src.join("nested-target"), "demo").unwrap();
        assert!(!inside.ready);
        assert!(inside.blockers.iter().any(|b| b.contains("inside source")));
        let around = root.path.join("around");
        fs::create_dir_all(around.join("child")).unwrap();
        write(&around, "outer.txt", b"outer\n");
        let src_nested = around.join("child").join("src");
        write(&src_nested, "a.txt", b"one\n");
        let parent = plan(&src_nested, &around, "demo").unwrap();
        assert!(!parent.ready);
        assert!(parent.blockers.iter().any(|b| b.contains("inside target")), "{:?}", parent.blockers);

        // Target is a file.
        let file_target = root.path.join("target-file");
        fs::write(&file_target, b"x").unwrap();
        let ft_plan = plan(&src, &file_target, "demo").unwrap();
        assert!(!ft_plan.ready);
        assert!(ft_plan.blockers.iter().any(|b| b.contains("not a folder")));

        // Git folders use Git transfer mode instead.
        let git_src = root.path.join("git-src");
        write(&git_src, "a.txt", b"one\n");
        fs::create_dir_all(git_src.join(".git")).unwrap();
        fs::write(git_src.join(".git/HEAD"), b"ref: refs/heads/main\n").unwrap();
        let git_plan = plan(&git_src, &root.path.join("git-dst"), "demo").unwrap();
        assert!(!git_plan.ready);
        assert!(
            git_plan.blockers.iter().any(|b| b.contains("Git repository")),
            "{:?}",
            git_plan.blockers
        );
        let err = apply(&git_src, &root.path.join("git-dst"), "demo").unwrap_err();
        assert!(err.contains("blocked"), "{}", err);
    }
}
