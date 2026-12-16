//! Packaging helpers: portable zip, startup shortcut and safe uninstall.
//!
//! The portable zip holds only fixed program and doc names. It never includes
//! profiles, logs, tokens or board files. The startup shortcut goes into the
//! user Startup folder (Windows) or autostart folder (Linux) and needs no
//! admin rights. Uninstall removes program files and the shortcut only;
//! project folders, profiles and fbx config data stay.

use std::fs;
use std::path::{Component, Path, PathBuf};

pub const BIN_FILES: [&str; 2] = ["fbx.exe", "fbx-board.exe"];
pub const DOC_FILES: [&str; 3] = ["README.md", "docs/NEW-USER.md", "docs/SPEC.md"];
pub const UNINSTALL_FILES: [&str; 2] = ["fbx.exe", "fbx-board.exe"];
pub const STARTUP_NAME_WINDOWS: &str = "Bufferx Panel.lnk";
pub const STARTUP_NAME_LINUX: &str = "bufferx-panel.desktop";
pub const STARTUP_ARGS: &str = "panel --lan --port 8788";

const ZIP_DOS_TIME: u16 = 0;
const ZIP_DOS_DATE: u16 = 0x0021;
const ZIP_LIMIT_BYTES: u64 = 0xFFFF_FFFE;

const PS_SHORTCUT_SCRIPT: &str = "\
$ErrorActionPreference = 'Stop'
$ws = New-Object -ComObject WScript.Shell
$sc = $ws.CreateShortcut($env:FBX_SHORTCUT_PATH)
$sc.TargetPath = $env:FBX_SHORTCUT_TARGET
$sc.Arguments = $env:FBX_SHORTCUT_ARGS
$sc.WorkingDirectory = $env:FBX_SHORTCUT_WORKDIR
$sc.Description = 'Start Bufferx panel (LAN) at sign-in'
$sc.WindowStyle = 7
$sc.Save()
";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PackageEntry {
    pub name: String,
    pub bytes: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PackageReport {
    pub out: String,
    pub bytes: u64,
    pub files: Vec<PackageEntry>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StartupReport {
    pub path: String,
    pub target: String,
    pub args: String,
    pub workdir: String,
    pub removed: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UninstallTargets {
    pub files: Vec<PathBuf>,
    pub present: Vec<PathBuf>,
    pub startup: PathBuf,
    pub startup_present: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UninstallReport {
    pub app_dir: String,
    pub startup_dir: String,
    pub startup_path: String,
    pub removed: Vec<String>,
    pub missing: Vec<String>,
    pub failed: Vec<String>,
    pub startup_removed: bool,
    pub kept: Vec<String>,
}

pub fn kept_notes() -> Vec<String> {
    vec![
        "profiles/ (logins)".to_string(),
        "project folders".to_string(),
        "fbx data in the config folder (token, links, audit, registry)".to_string(),
    ]
}

/// Folder that holds the fbx binaries. Default: the folder of this program.
pub fn default_bin_dir() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()))
        .unwrap_or_else(|| PathBuf::from("."))
}

fn put_u16(out: &mut Vec<u8>, v: u16) {
    out.extend_from_slice(&v.to_le_bytes());
}

fn put_u32(out: &mut Vec<u8>, v: u32) {
    out.extend_from_slice(&v.to_le_bytes());
}

pub fn crc32(bytes: &[u8]) -> u32 {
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

/// Write a deterministic stored zip with fixed 1980-01-01 timestamps and
/// UTF-8 names. Sorted by name. Stored entries need no compressor.
fn write_stored_zip(out: &Path, entries: &[(String, Vec<u8>)]) -> Result<(), String> {
    let mut rows: Vec<(String, Vec<u8>)> = entries.to_vec();
    rows.sort_by(|a, b| a.0.cmp(&b.0));
    let mut data: Vec<u8> = Vec::new();
    let mut central: Vec<u8> = Vec::new();
    for (name, body) in &rows {
        if body.len() as u64 > ZIP_LIMIT_BYTES {
            return Err(format!("{} is too large for a zip entry", name));
        }
        if name.len() > 0xFFFF || rows.len() > 0xFFFF {
            return Err("too many entries or name too long for zip".to_string());
        }
        let off = data.len() as u32;
        let crc = crc32(body);
        let size = body.len() as u32;
        let name_b = name.as_bytes();
        put_u32(&mut data, 0x0403_4B50);
        put_u16(&mut data, 20);
        put_u16(&mut data, 0x0800);
        put_u16(&mut data, 0);
        put_u16(&mut data, ZIP_DOS_TIME);
        put_u16(&mut data, ZIP_DOS_DATE);
        put_u32(&mut data, crc);
        put_u32(&mut data, size);
        put_u32(&mut data, size);
        put_u16(&mut data, name_b.len() as u16);
        put_u16(&mut data, 0);
        data.extend_from_slice(name_b);
        data.extend_from_slice(body);

        put_u32(&mut central, 0x0201_4B50);
        put_u16(&mut central, 20);
        put_u16(&mut central, 20);
        put_u16(&mut central, 0x0800);
        put_u16(&mut central, 0);
        put_u16(&mut central, ZIP_DOS_TIME);
        put_u16(&mut central, ZIP_DOS_DATE);
        put_u32(&mut central, crc);
        put_u32(&mut central, size);
        put_u32(&mut central, size);
        put_u16(&mut central, name_b.len() as u16);
        put_u16(&mut central, 0);
        put_u16(&mut central, 0);
        put_u16(&mut central, 0);
        put_u16(&mut central, 0);
        put_u32(&mut central, 0);
        put_u32(&mut central, off);
        central.extend_from_slice(name_b);
    }
    if data.len() as u64 > ZIP_LIMIT_BYTES {
        return Err("package is too large for a zip file".to_string());
    }
    let cd_off = data.len() as u32;
    let cd_size = central.len() as u32;
    data.extend_from_slice(&central);
    put_u32(&mut data, 0x0605_4B50);
    put_u16(&mut data, 0);
    put_u16(&mut data, 0);
    put_u16(&mut data, rows.len() as u16);
    put_u16(&mut data, rows.len() as u16);
    put_u32(&mut data, cd_size);
    put_u32(&mut data, cd_off);
    put_u16(&mut data, 0);

    if let Some(parent) = out.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("cannot create {}: {}", parent.display(), e))?;
        }
    }
    fs::write(out, data).map_err(|e| format!("cannot write {}: {}", out.display(), e))
}

fn path_key(p: &Path) -> String {
    let full = if p.is_absolute() {
        p.to_path_buf()
    } else {
        std::env::current_dir()
            .unwrap_or_else(|_| PathBuf::from("."))
            .join(p)
    };
    // Canonicalize the nearest existing parent so a new file under a real
    // folder compares equal to the same path after the folder is made.
    let mut suffix: Vec<std::ffi::OsString> = Vec::new();
    let mut cur = full.clone();
    let canon = loop {
        if let Ok(c) = fs::canonicalize(&cur) {
            let mut out = c;
            for part in suffix.iter().rev() {
                out.push(part);
            }
            break out;
        }
        match cur.file_name() {
            Some(name) => {
                suffix.push(name.to_os_string());
                if !cur.pop() {
                    break full.clone();
                }
            }
            None => break full.clone(),
        }
    };
    let mut s = canon.to_string_lossy().replace('\\', "/").to_ascii_lowercase();
    while s.len() > 3 && s.ends_with('/') {
        s.pop();
    }
    s
}

fn is_token_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    crate::jobs::is_secret_file(name)
        || matches!(
            lower.as_str(),
            "panel_token" | "panel-link.txt" | "join-link.txt" | "join-long-link.txt"
        )
}

/// Check a user-given output path before writing a package or export.
/// Refuses `..`, secret/token file names and folders. With `profiles_root`,
/// also refuses any path inside that folder.
pub fn validate_output_path_in(
    out: &Path,
    force: bool,
    profiles_root: &Path,
) -> Result<(), String> {
    if out.as_os_str().is_empty() {
        return Err("output path is empty; give a file path".to_string());
    }
    if out.components().any(|c| matches!(c, Component::ParentDir)) {
        return Err("output path must not contain '..'".to_string());
    }
    let name = match out.file_name().and_then(|n| n.to_str()) {
        Some(n) if !n.trim().is_empty() => n,
        _ => return Err("output path needs a file name".to_string()),
    };
    if is_token_name(name) {
        return Err(format!(
            "refusing to write a secret or token file name: {}",
            name
        ));
    }
    if out.is_dir() {
        return Err(format!(
            "{} is a folder; choose a file path",
            out.display()
        ));
    }
    if let Ok(meta) = fs::symlink_metadata(out) {
        if meta.file_type().is_symlink() {
            return Err(format!(
                "refusing to write through the link {}",
                out.display()
            ));
        }
    }
    let key = path_key(out);
    let profiles = path_key(profiles_root);
    if key == profiles || key.starts_with(&format!("{}/", profiles)) {
        return Err("refusing to write inside the profiles folder (it holds logins)".to_string());
    }
    if out.exists() && !force {
        return Err(format!(
            "{} already exists; use --force or choose another path",
            out.display()
        ));
    }
    Ok(())
}

/// Check an output path against this PC's profiles folder.
pub fn validate_output_path(out: &Path, force: bool) -> Result<(), String> {
    validate_output_path_in(out, force, &crate::store::root())
}

/// Build the portable zip from fixed binaries and docs. Refuses to include
/// any other file; profiles, logs, tokens and board files stay out.
pub fn build_portable_zip(
    out: &Path,
    bin_dir: &Path,
    root: &Path,
    force: bool,
) -> Result<PackageReport, String> {
    validate_output_path(out, force)?;
    let mut entries: Vec<(String, Vec<u8>)> = Vec::new();
    for name in BIN_FILES {
        let src = bin_dir.join(name);
        if !src.is_file() {
            return Err(format!(
                "missing {} (looked in {}); build both binaries first: cargo build --release --bin fbx --bin fbx-board, or pass --bin-dir DIR",
                name,
                bin_dir.display()
            ));
        }
        let bytes =
            fs::read(&src).map_err(|e| format!("cannot read {}: {}", src.display(), e))?;
        entries.push((name.to_string(), bytes));
    }
    for name in DOC_FILES {
        let src = root.join(name);
        if !src.is_file() {
            return Err(format!(
                "missing {} (looked in {}); run from the Bufferx folder or pass --root DIR",
                name,
                src.display()
            ));
        }
        let bytes =
            fs::read(&src).map_err(|e| format!("cannot read {}: {}", src.display(), e))?;
        entries.push((name.to_string(), bytes));
    }
    entries.sort_by(|a, b| a.0.cmp(&b.0));
    let total: u64 = entries.iter().map(|(_, b)| b.len() as u64).sum();
    if total > ZIP_LIMIT_BYTES {
        return Err("package is too large for a zip file".to_string());
    }
    write_stored_zip(out, &entries)?;
    let bytes = fs::metadata(out)
        .map_err(|e| format!("cannot read {}: {}", out.display(), e))?
        .len();
    Ok(PackageReport {
        out: out.display().to_string(),
        bytes,
        files: entries
            .into_iter()
            .map(|(name, body)| PackageEntry {
                name,
                bytes: body.len() as u64,
            })
            .collect(),
    })
}

/// User Startup folder (Windows) or autostart folder (Linux).
/// Override with `FBX_STARTUP_DIR` (used by tests).
pub fn startup_dir() -> Result<PathBuf, String> {
    if let Ok(p) = std::env::var("FBX_STARTUP_DIR") {
        if !p.trim().is_empty() {
            return Ok(PathBuf::from(p));
        }
    }
    #[cfg(windows)]
    {
        if let Ok(a) = std::env::var("APPDATA") {
            if !a.trim().is_empty() {
                return Ok(PathBuf::from(a)
                    .join("Microsoft")
                    .join("Windows")
                    .join("Start Menu")
                    .join("Programs")
                    .join("Startup"));
            }
        }
        Err("APPDATA is not set; pass --startup-dir DIR".to_string())
    }
    #[cfg(unix)]
    {
        if let Ok(x) = std::env::var("XDG_CONFIG_HOME") {
            if !x.trim().is_empty() {
                return Ok(PathBuf::from(x).join("autostart"));
            }
        }
        if let Ok(h) = std::env::var("HOME") {
            if !h.trim().is_empty() {
                return Ok(PathBuf::from(h).join(".config").join("autostart"));
            }
        }
        Err("HOME is not set; pass --startup-dir DIR".to_string())
    }
    #[cfg(not(any(windows, unix)))]
    {
        Err("startup shortcut is supported on Windows and Linux; pass --startup-dir DIR".to_string())
    }
}

pub fn shortcut_file(startup_dir: &Path) -> PathBuf {
    startup_dir.join(if cfg!(windows) {
        STARTUP_NAME_WINDOWS
    } else {
        STARTUP_NAME_LINUX
    })
}

/// Windows PowerShell script that makes the `.lnk` with WScript.Shell.
/// Values come from env vars, so no path is interpolated into the script.
pub fn ps_shortcut_script() -> &'static str {
    PS_SHORTCUT_SCRIPT
}

fn desktop_quote(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '`' => out.push_str("\\`"),
            '$' => out.push_str("\\$"),
            '\n' | '\r' => {}
            other => out.push(other),
        }
    }
    out.push('"');
    out
}

/// Linux autostart entry text.
pub fn desktop_entry(exe: &Path, args: &str, workdir: &Path) -> String {
    format!(
        "[Desktop Entry]\nType=Application\nName=Bufferx Panel\nComment=Start Bufferx panel on the home LAN\nExec={} {}\nPath={}\nTerminal=false\nX-GNOME-Autostart-enabled=true\n",
        desktop_quote(&exe.display().to_string()),
        args,
        workdir.display()
    )
}

fn abs_path(p: &Path) -> Result<PathBuf, String> {
    if p.is_absolute() {
        Ok(p.to_path_buf())
    } else {
        std::env::current_dir()
            .map(|d| d.join(p))
            .map_err(|e| format!("cannot read the current folder: {}", e))
    }
}

/// Add the Startup shortcut for the LAN panel. No admin rights are needed.
pub fn install_startup_at(
    exe: &Path,
    workdir: &Path,
    startup_dir: &Path,
) -> Result<StartupReport, String> {
    let exe = abs_path(exe)?;
    let workdir = abs_path(workdir)?;
    if !exe.is_file() {
        return Err(format!(
            "startup needs the fbx program at {}; build it first or pass --exe PATH",
            exe.display()
        ));
    }
    if !workdir.is_dir() {
        return Err(format!(
            "working folder not found: {}; pass --workdir DIR",
            workdir.display()
        ));
    }
    fs::create_dir_all(startup_dir)
        .map_err(|e| format!("cannot create {}: {}", startup_dir.display(), e))?;
    let path = shortcut_file(startup_dir);
    if path.is_dir() {
        return Err(format!(
            "{} is a folder; remove it or choose another --startup-dir",
            path.display()
        ));
    }

    #[cfg(windows)]
    {
        use std::process::Command;
        let out = Command::new("powershell")
            .args([
                "-NoProfile",
                "-ExecutionPolicy",
                "Bypass",
                "-Command",
                ps_shortcut_script(),
            ])
            .env("FBX_SHORTCUT_PATH", &path)
            .env("FBX_SHORTCUT_TARGET", &exe)
            .env("FBX_SHORTCUT_ARGS", STARTUP_ARGS)
            .env("FBX_SHORTCUT_WORKDIR", &workdir)
            .output()
            .map_err(|e| {
                format!(
                    "cannot run PowerShell to make the startup shortcut: {}",
                    e
                )
            })?;
        if !out.status.success() {
            let _ = fs::remove_file(&path);
            let err = String::from_utf8_lossy(&out.stderr);
            return Err(format!(
                "cannot make startup shortcut {}: {}",
                path.display(),
                err.trim()
            ));
        }
        if !path.is_file() {
            return Err(format!(
                "startup shortcut was not created: {}",
                path.display()
            ));
        }
    }

    #[cfg(unix)]
    {
        fs::write(&path, desktop_entry(&exe, STARTUP_ARGS, &workdir))
            .map_err(|e| format!("cannot write {}: {}", path.display(), e))?;
    }

    Ok(StartupReport {
        path: path.display().to_string(),
        target: exe.display().to_string(),
        args: STARTUP_ARGS.to_string(),
        workdir: workdir.display().to_string(),
        removed: false,
    })
}

/// Remove only the Bufferx startup shortcut from a Startup folder.
pub fn remove_startup_at(startup_dir: &Path) -> Result<bool, String> {
    let path = shortcut_file(startup_dir);
    if !path.exists() {
        return Ok(false);
    }
    if !path.is_file() {
        return Err(format!(
            "{} is not a file; refusing to remove it",
            path.display()
        ));
    }
    fs::remove_file(&path).map_err(|e| format!("cannot remove {}: {}", path.display(), e))?;
    Ok(true)
}

/// List the program files and shortcut that uninstall targets.
pub fn plan_uninstall(app_dir: &Path, startup_dir: &Path) -> UninstallTargets {
    let files: Vec<PathBuf> = UNINSTALL_FILES
        .iter()
        .map(|name| app_dir.join(name))
        .collect();
    let present: Vec<PathBuf> = files
        .iter()
        .filter(|p| p.is_file())
        .cloned()
        .collect();
    let startup = shortcut_file(startup_dir);
    let startup_present = startup.is_file();
    UninstallTargets {
        files,
        present,
        startup,
        startup_present,
    }
}

/// Remove only `fbx.exe`, `fbx-board.exe` and the Bufferx startup shortcut.
/// Never removes folders, profiles, projects or config data. Missing files are
/// listed as missing; files that fail to remove (for example a running exe on
/// Windows) are listed as failed so nothing is hidden.
pub fn uninstall_at(app_dir: &Path, startup_dir: &Path) -> Result<UninstallReport, String> {
    if !app_dir.is_dir() {
        return Err(format!(
            "app folder not found: {}; pass --dir DIR",
            app_dir.display()
        ));
    }
    let targets = plan_uninstall(app_dir, startup_dir);
    let mut removed = Vec::new();
    let mut missing = Vec::new();
    let mut failed = Vec::new();
    for path in &targets.files {
        if !path.exists() {
            missing.push(path.display().to_string());
            continue;
        }
        if !path.is_file() {
            failed.push(format!("{}: not a file; left in place", path.display()));
            continue;
        }
        match fs::remove_file(path) {
            Ok(()) => removed.push(path.display().to_string()),
            Err(e) => failed.push(format!(
                "{}: {} (close Bufferx and run uninstall again)",
                path.display(),
                e
            )),
        }
    }
    let mut startup_removed = false;
    if targets.startup_present {
        match fs::remove_file(&targets.startup) {
            Ok(()) => startup_removed = true,
            Err(e) => failed.push(format!(
                "{}: {} (close Bufferx and run uninstall again)",
                targets.startup.display(),
                e
            )),
        }
    }
    Ok(UninstallReport {
        app_dir: app_dir.display().to_string(),
        startup_dir: startup_dir.display().to_string(),
        startup_path: targets.startup.display().to_string(),
        removed,
        missing,
        failed,
        startup_removed,
        kept: kept_notes(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "fbx-package-test-{}-{}",
            std::process::id(),
            name
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn make_package_tree(dir: &Path) {
        let bin = dir.join("bin");
        let docs = dir.join("docs");
        fs::create_dir_all(&bin).unwrap();
        fs::create_dir_all(&docs).unwrap();
        fs::write(bin.join("fbx.exe"), b"fbx program bytes").unwrap();
        fs::write(bin.join("fbx-board.exe"), b"fbx board bytes").unwrap();
        fs::write(dir.join("README.md"), b"readme text").unwrap();
        fs::write(docs.join("NEW-USER.md"), b"new user text").unwrap();
        fs::write(docs.join("SPEC.md"), b"spec text").unwrap();
    }

    #[test]
    fn portable_zip_has_only_fixed_files_and_is_a_valid_zip() {
        let dir = temp_dir("zip");
        make_package_tree(&dir);
        let out = dir.join("bufferx-portable.zip");
        let report = build_portable_zip(&out, &dir.join("bin"), &dir, false).unwrap();
        let names: Vec<String> = report.files.iter().map(|f| f.name.clone()).collect();
        assert_eq!(
            names,
            vec![
                "README.md",
                "docs/NEW-USER.md",
                "docs/SPEC.md",
                "fbx-board.exe",
                "fbx.exe"
            ]
        );
        let data = fs::read(&out).unwrap();
        assert_eq!(data.len() as u64, report.bytes);
        assert_eq!(&data[..4], b"PK\x03\x04");
        assert!(data.windows(4).any(|w| w == b"PK\x05\x06"));
        let text = String::from_utf8_lossy(&data);
        assert!(text.contains("fbx.exe"));
        assert!(text.contains("fbx-board.exe"));
        assert!(text.contains("docs/NEW-USER.md"));
        // No profiles, logs, tokens or board files are picked up by accident.
        fs::write(dir.join("profiles-secret.txt"), b"secret").unwrap();
        assert!(!text.contains("profiles-secret"));

        // Existing output needs --force.
        let err = build_portable_zip(&out, &dir.join("bin"), &dir, false).unwrap_err();
        assert!(err.contains("already exists"));
        assert!(build_portable_zip(&out, &dir.join("bin"), &dir, true).is_ok());

        // Missing program file gives a clear error naming the build command.
        fs::remove_file(dir.join("bin").join("fbx-board.exe")).unwrap();
        let err = build_portable_zip(&out, &dir.join("bin"), &dir, true).unwrap_err();
        assert!(err.contains("fbx-board.exe"));
        assert!(err.contains("cargo build --release"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn output_path_checks_refuse_unsafe_paths() {
        let dir = temp_dir("paths");
        let profiles = dir.join("profiles");
        fs::create_dir_all(&profiles).unwrap();
        let ok = dir.join("exports").join("audit.txt");
        // A new file with no parent yet is fine (callers create the parent).
        assert!(validate_output_path_in(&ok, false, &profiles).is_ok());
        assert!(validate_output_path_in(&profiles.join("audit.txt"), false, &profiles)
            .unwrap_err()
            .contains("profiles folder"));
        let dotdot = PathBuf::from(format!("{}/sub/../x.zip", dir.display()));
        assert!(validate_output_path_in(&dotdot, false, &profiles)
            .unwrap_err()
            .contains(".."));
        assert!(validate_output_path_in(&dir.join("panel_token"), false, &profiles)
            .unwrap_err()
            .contains("secret"));
        assert!(validate_output_path_in(&dir.join(".env"), false, &profiles)
            .unwrap_err()
            .contains("secret"));
        assert!(validate_output_path_in(&dir.join("join-link.txt"), false, &profiles)
            .unwrap_err()
            .contains("secret"));
        fs::write(&dir.join("exists.txt"), b"old").unwrap();
        assert!(validate_output_path_in(&dir.join("exists.txt"), false, &profiles)
            .unwrap_err()
            .contains("--force"));
        assert!(validate_output_path_in(&dir.join("exists.txt"), true, &profiles).is_ok());
        assert!(validate_output_path_in(&dir, false, &profiles)
            .unwrap_err()
            .contains("folder"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn uninstall_removes_program_files_and_shortcut_only() {
        let dir = temp_dir("uninstall");
        let app = dir.join("app");
        let startup = dir.join("startup");
        fs::create_dir_all(app.join("profiles").join("alpha")).unwrap();
        fs::create_dir_all(app.join("projects").join("demo")).unwrap();
        fs::create_dir_all(&startup).unwrap();
        fs::write(app.join("fbx.exe"), b"exe").unwrap();
        fs::write(app.join("fbx-board.exe"), b"board").unwrap();
        fs::write(app.join("profiles").join("alpha").join("profile.json"), b"{}").unwrap();
        fs::write(app.join("projects").join("demo").join("main.rs"), b"fn main() {}").unwrap();
        fs::write(app.join("notes.txt"), b"keep me").unwrap();
        fs::write(shortcut_file(&startup), b"shortcut").unwrap();

        let plan = plan_uninstall(&app, &startup);
        assert_eq!(plan.files.len(), 2);
        assert_eq!(plan.present.len(), 2);
        assert!(plan.startup_present);

        let report = uninstall_at(&app, &startup).unwrap();
        assert_eq!(report.removed.len(), 2);
        assert!(report.missing.is_empty());
        assert!(report.failed.is_empty());
        assert!(report.startup_removed);
        assert!(!app.join("fbx.exe").exists());
        assert!(!app.join("fbx-board.exe").exists());
        assert!(!shortcut_file(&startup).exists());
        assert!(app.join("profiles").join("alpha").join("profile.json").exists());
        assert!(app.join("projects").join("demo").join("main.rs").exists());
        assert!(app.join("notes.txt").exists());
        assert!(report.kept.iter().any(|k| k.contains("profiles")));
        assert!(report.kept.iter().any(|k| k.contains("project")));

        // A second run finds nothing to remove and never errors.
        let again = uninstall_at(&app, &startup).unwrap();
        assert!(again.removed.is_empty());
        assert_eq!(again.missing.len(), 2);
        assert!(!again.startup_removed);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn startup_entry_has_safe_quoting_and_expected_args() {
        let text = desktop_entry(Path::new("/opt/fbx/fbx"), STARTUP_ARGS, Path::new("/home/me/fbx"));
        assert!(text.contains("Type=Application"));
        assert!(text.contains("Exec=\"/opt/fbx/fbx\" panel --lan --port 8788"));
        assert!(text.contains("Path=/home/me/fbx"));
        assert!(text.contains("X-GNOME-Autostart-enabled=true"));
        let quoted = desktop_entry(
            Path::new("/opt/my \"tools\"/fbx$1"),
            STARTUP_ARGS,
            Path::new("/home/me"),
        );
        assert!(quoted.contains("Exec=\"/opt/my \\\"tools\\\"/fbx\\$1\" panel --lan --port 8788"));
        let script = ps_shortcut_script();
        assert!(script.contains("WScript.Shell"));
        assert!(script.contains("$sc.Save()"));
        assert!(script.contains("$env:FBX_SHORTCUT_ARGS"));
        assert!(!script.contains("panel --lan"));
        // [unix] startup install writes a .desktop file and remove deletes only that file.
        #[cfg(unix)]
        {
            let dir = temp_dir("startup");
            fs::create_dir_all(&dir).unwrap();
            let exe = dir.join("fbx");
            fs::write(&exe, b"bin").unwrap();
            let report = install_startup_at(&exe, &dir, &dir).unwrap();
            assert!(report.path.ends_with(STARTUP_NAME_LINUX));
            let body = fs::read_to_string(&report.path).unwrap();
            assert!(body.contains("Exec=\""));
            assert!(remove_startup_at(&dir).unwrap());
            assert!(!remove_startup_at(&dir).unwrap());
            let _ = fs::remove_dir_all(&dir);
        }
    }
}
