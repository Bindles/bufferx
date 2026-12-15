//! Tool and machine scan for one PC.
//!
//! Checks program names on PATH and records OS, CPU, RAM and disk numbers.
//! No command is spawned. The scan is stored as JSON with a timestamp
//! (`<config_dir>/tool-scan.json`; override with `FBX_TOOL_SCAN`).

use crate::pcstats;
use crate::store;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct ToolInfo {
    pub name: String,
    pub found: bool,
    #[serde(default)]
    pub path: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct ToolScan {
    #[serde(default)]
    pub schema: u32,
    pub scanned_at: u64,
    pub hostname: String,
    pub os: String,
    pub arch: String,
    pub cpu: String,
    pub ram_total_gb: f64,
    pub disk_total_gb: f64,
    pub disk_free_gb: f64,
    pub tools: Vec<ToolInfo>,
}

const CHECK_NAMES: &[(&str, &[&str])] = &[
    ("rustc", &["rustc"]),
    ("cargo", &["cargo"]),
    ("node", &["node"]),
    ("npm", &["npm"]),
    ("pnpm", &["pnpm"]),
    ("python", &["python", "python3", "py"]),
    ("pip", &["pip", "pip3"]),
    ("uv", &["uv"]),
    ("git", &["git"]),
    ("docker", &["docker"]),
    (
        "editor",
        &[
            "code",
            "code-insiders",
            "cursor",
            "notepad++",
            "sublime_text",
            "nvim",
            "vim",
            "emacs",
            "idea64",
            "rustrover",
        ],
    ),
    ("nvidia-smi", &["nvidia-smi"]),
    ("nvcc", &["nvcc"]),
    ("dotnet", &["dotnet"]),
    ("java", &["java"]),
    ("bun", &["bun"]),
    ("go", &["go"]),
    ("podman", &["podman"]),
    ("ffmpeg", &["ffmpeg"]),
    ("clang", &["clang", "gcc"]),
    ("deno", &["deno"]),
    ("ruby", &["ruby"]),
    ("php", &["php"]),
];

/// File that holds the last tool scan. Override with `FBX_TOOL_SCAN`.
pub fn scan_path() -> PathBuf {
    if let Ok(p) = std::env::var("FBX_TOOL_SCAN") {
        if !p.trim().is_empty() {
            return PathBuf::from(p);
        }
    }
    store::config_dir().join("tool-scan.json")
}

fn find_program(dirs: &[PathBuf], names: &[&str]) -> Option<PathBuf> {
    for dir in dirs {
        for name in names {
            let plain = dir.join(name);
            if plain.is_file() {
                return Some(plain);
            }
            #[cfg(windows)]
            for ext in ["exe", "cmd", "bat", "com"] {
                let p = dir.join(format!("{}.{}", name, ext));
                if p.is_file() {
                    return Some(p);
                }
            }
        }
    }
    None
}

fn cuda_from(
    nvcc_path: Option<&Path>,
    cuda_path_env: Option<&Path>,
    standard_dir: Option<&Path>,
) -> Option<String> {
    if let Some(p) = cuda_path_env {
        if p.is_dir() {
            return Some(p.to_string_lossy().to_string());
        }
    }
    if let Some(p) = standard_dir {
        if p.is_dir() {
            return Some(p.to_string_lossy().to_string());
        }
    }
    nvcc_path.map(|p| p.to_string_lossy().to_string())
}

fn cuda_dirs_in(dirs: &[PathBuf]) -> (Option<PathBuf>, Option<PathBuf>) {
    let mut env_dir = None;
    if let Ok(v) = std::env::var("CUDA_PATH") {
        if !v.trim().is_empty() {
            env_dir = Some(PathBuf::from(v));
        }
    }
    let standard = if cfg!(windows) {
        let base = PathBuf::from(r"C:\Program Files\NVIDIA GPU Computing Toolkit\CUDA");
        dirs.iter().find(|d| d.ends_with("CUDA")).cloned().or_else(|| {
            if base.is_dir() {
                fs::read_dir(&base)
                    .ok()
                    .and_then(|mut it| it.next().and_then(|e| e.ok()))
                    .map(|e| e.path())
            } else {
                None
            }
        })
    } else {
        let p = PathBuf::from("/usr/local/cuda");
        if p.is_dir() {
            Some(p)
        } else {
            None
        }
    };
    (env_dir, standard)
}

/// Build a scan from the given PATH folders and timestamp.
pub fn scan_with_dirs(dirs: &[PathBuf], scanned_at: u64) -> ToolScan {
    let mut prev = None;
    let stats = pcstats::sample_now(&mut prev);
    let mut tools: Vec<ToolInfo> = Vec::new();
    let mut nvcc_path: Option<PathBuf> = None;
    for (name, names) in CHECK_NAMES {
        let found = find_program(dirs, names);
        if *name == "nvcc" {
            nvcc_path = found.clone();
        }
        tools.push(ToolInfo {
            name: (*name).to_string(),
            found: found.is_some(),
            path: found.map(|p| p.to_string_lossy().to_string()),
        });
    }
    let (env_dir, standard) = cuda_dirs_in(dirs);
    let cuda = cuda_from(nvcc_path.as_deref(), env_dir.as_deref(), standard.as_deref());
    tools.push(ToolInfo {
        name: "cuda".to_string(),
        found: cuda.is_some(),
        path: cuda,
    });
    tools.sort_by(|a, b| a.name.cmp(&b.name));
    ToolScan {
        schema: 1,
        scanned_at,
        hostname: hostname(),
        os: std::env::consts::OS.to_string(),
        arch: std::env::consts::ARCH.to_string(),
        cpu: cpu_name(),
        ram_total_gb: stats.mem_total_gb,
        disk_total_gb: stats.disk_total_gb,
        disk_free_gb: stats.disk_free_gb,
        tools,
    }
}

/// Scan this PC using its current PATH and record the current time.
pub fn scan_now() -> ToolScan {
    let path = std::env::var_os("PATH").unwrap_or_default();
    let dirs: Vec<PathBuf> = std::env::split_paths(&path)
        .filter(|p| !p.as_os_str().is_empty())
        .collect();
    scan_with_dirs(&dirs, store::now())
}

pub fn save_to(path: &Path, scan: &ToolScan) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("cannot create {}: {}", parent.display(), e))?;
        }
    }
    let text = serde_json::to_string_pretty(scan)
        .map_err(|e| format!("cannot format tool scan: {}", e))?;
    fs::write(path, format!("{}\n", text))
        .map_err(|e| format!("cannot write {}: {}", path.display(), e))
}

pub fn load_from(path: &Path) -> Result<ToolScan, String> {
    let text = fs::read_to_string(path)
        .map_err(|e| format!("cannot read {}: {}", path.display(), e))?;
    serde_json::from_str(&text).map_err(|e| format!("cannot parse {}: {}", path.display(), e))
}

/// Scan now and store the scan with its time.
pub fn scan_and_save() -> Result<ToolScan, String> {
    let scan = scan_now();
    save_to(&scan_path(), &scan)?;
    Ok(scan)
}

/// Load the stored scan.
pub fn load() -> Result<ToolScan, String> {
    load_from(&scan_path())
}

/// A scan older than this is shown as stale. Refresh with `fbx tools --refresh`.
pub const STALE_AFTER_SECS: u64 = 24 * 60 * 60;

/// Seconds since the scan was taken.
pub fn age_secs(scan: &ToolScan, now: u64) -> u64 {
    now.saturating_sub(scan.scanned_at)
}

/// Short readable age text, for example `just now`, `5m ago`, `2h 10m ago`.
pub fn age_text(secs: u64) -> String {
    if secs < 60 {
        return "just now".to_string();
    }
    let mins = secs / 60;
    if mins < 60 {
        return format!("{}m ago", mins);
    }
    let hours = mins / 60;
    let rem_mins = mins % 60;
    if hours < 24 {
        if rem_mins == 0 {
            return format!("{}h ago", hours);
        }
        return format!("{}h {}m ago", hours, rem_mins);
    }
    let days = hours / 24;
    let rem_hours = hours % 24;
    if rem_hours == 0 {
        format!("{}d ago", days)
    } else {
        format!("{}d {}h ago", days, rem_hours)
    }
}

/// True when a scan is missing, empty or older than `STALE_AFTER_SECS`.
pub fn is_stale(scan: &ToolScan, now: u64) -> bool {
    scan.schema == 0
        || scan.scanned_at == 0
        || scan.tools.is_empty()
        || age_secs(scan, now) >= STALE_AFTER_SECS
}

/// True when machine facts or the found-tool list changed. The scan time and
/// free disk space are not part of the comparison.
pub fn changed(old: &ToolScan, new: &ToolScan) -> bool {
    old.hostname != new.hostname
        || old.os != new.os
        || old.arch != new.arch
        || old.cpu != new.cpu
        || (old.ram_total_gb - new.ram_total_gb).abs() > 0.05
        || (old.disk_total_gb - new.disk_total_gb).abs() > 0.05
        || old.tools != new.tools
}

/// Refresh the stored scan when it is missing or the machine or tools changed.
/// When nothing changed, keep the stored scan and its original time so its age
/// stays visible. Returns `(scan, refreshed)`.
pub fn refresh_if_changed_at(
    path: &Path,
    dirs: &[PathBuf],
    now: u64,
) -> Result<(ToolScan, bool), String> {
    let fresh = scan_with_dirs(dirs, now);
    match load_from(path) {
        Ok(old) if old.schema > 0 && !old.tools.is_empty() => {
            if changed(&old, &fresh) {
                save_to(path, &fresh)?;
                Ok((fresh, true))
            } else {
                Ok((old, false))
            }
        }
        _ => {
            save_to(path, &fresh)?;
            Ok((fresh, true))
        }
    }
}

/// Load the stored scan or refresh it when the machine or tools changed.
/// Returns `(scan, refreshed)`.
pub fn sync() -> Result<(ToolScan, bool), String> {
    let path = scan_path();
    let path_env = std::env::var_os("PATH").unwrap_or_default();
    let dirs: Vec<PathBuf> = std::env::split_paths(&path_env)
        .filter(|p| !p.as_os_str().is_empty())
        .collect();
    refresh_if_changed_at(&path, &dirs, store::now())
}

fn hostname() -> String {
    std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .unwrap_or_else(|_| {
            fs::read_to_string("/etc/hostname")
                .map(|s| s.trim().to_string())
                .unwrap_or_else(|_| "unknown".to_string())
        })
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
        String::from_utf16_lossy(&buf[..end]).trim().to_string()
    } else {
        std::env::var("PROCESSOR_IDENTIFIER").unwrap_or_default()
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static SEQ: AtomicU64 = AtomicU64::new(0);

    fn temp_dir(tag: &str) -> PathBuf {
        let n = SEQ.fetch_add(1, Ordering::SeqCst);
        let dir = std::env::temp_dir().join(format!(
            "fbx-tools-{}-{}-{}",
            tag,
            std::process::id(),
            n
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn checks_required_tools_and_finds_them_on_path() {
        let dir = temp_dir("path");
        let names: &[&str] = if cfg!(windows) {
            &["cargo.exe", "node.exe", "python.exe", "git.exe", "docker.exe", "code.exe", "nvidia-smi.exe"]
        } else {
            &["cargo", "node", "python", "git", "docker", "code", "nvidia-smi"]
        };
        for n in names {
            fs::write(dir.join(n), b"").unwrap();
        }
        let scan = scan_with_dirs(&[dir.clone()], 12345);
        assert_eq!(scan.scanned_at, 12345);
        assert!(!scan.hostname.is_empty());
        assert!(!scan.os.is_empty());
        assert!(!scan.arch.is_empty());
        for required in ["rustc", "cargo", "node", "npm", "python", "git", "docker", "editor", "cuda"] {
            assert!(scan.tools.iter().any(|t| t.name == required), "missing {} in scan", required);
        }
        let cargo = scan.tools.iter().find(|t| t.name == "cargo").unwrap();
        assert!(cargo.found);
        assert!(cargo.path.as_ref().unwrap().ends_with(if cfg!(windows) { "cargo.exe" } else { "cargo" }));
        assert!(scan.tools.iter().find(|t| t.name == "git").unwrap().found);
        assert!(scan.tools.iter().find(|t| t.name == "editor").unwrap().found);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn scan_saves_and_loads_with_time() {
        let dir = temp_dir("save");
        let empty = dir.join("empty");
        fs::create_dir_all(&empty).unwrap();
        let scan = scan_with_dirs(&[empty], 987654);
        assert!(scan.tools.iter().find(|t| t.name == "docker").unwrap().found == false);
        let path = dir.join("tool-scan.json");
        save_to(&path, &scan).unwrap();
        let loaded = load_from(&path).unwrap();
        assert_eq!(loaded, scan);
        assert_eq!(loaded.scanned_at, 987654);
        assert_eq!(loaded.schema, 1);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn cuda_uses_env_dir_or_nvcc() {
        let dir = temp_dir("cuda");
        let nvcc = dir.join(if cfg!(windows) { "nvcc.exe" } else { "nvcc" });
        fs::write(&nvcc, b"").unwrap();
        assert_eq!(cuda_from(Some(&nvcc), None, None), Some(nvcc.to_string_lossy().to_string()));
        assert_eq!(cuda_from(Some(&nvcc), Some(&dir), None), Some(dir.to_string_lossy().to_string()));
        assert_eq!(cuda_from(None, None, Some(&dir)), Some(dir.to_string_lossy().to_string()));
        assert_eq!(cuda_from(None, Some(&dir.join("missing")), None), None);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn scan_now_stores_locally_without_commands() {
        let scan = scan_now();
        assert!(scan.scanned_at > 0);
        assert!(scan.tools.iter().any(|t| t.name == "rustc"));
    }

    #[test]
    fn age_text_and_stale_marker_follow_scan_time() {
        let scan = scan_with_dirs(&[], 1000);
        assert_eq!(age_secs(&scan, 1000), 0);
        assert_eq!(age_text(0), "just now");
        assert_eq!(age_text(59), "just now");
        assert_eq!(age_text(90), "1m ago");
        assert_eq!(age_text(3600), "1h ago");
        assert_eq!(age_text(3700), "1h 1m ago");
        assert_eq!(age_text(86400), "1d ago");
        assert_eq!(age_text(90000), "1d 1h ago");
        assert!(!is_stale(&scan, 1000 + 10));
        assert!(!is_stale(&scan, 1000 + STALE_AFTER_SECS - 1));
        assert!(is_stale(&scan, 1000 + STALE_AFTER_SECS));
        let mut empty = scan.clone();
        empty.tools.clear();
        assert!(is_stale(&empty, 1000));
        let mut missing = scan.clone();
        missing.scanned_at = 0;
        assert!(is_stale(&missing, 1000));
    }

    #[test]
    fn refresh_keeps_time_when_unchanged_and_updates_when_tools_change() {
        let dir = temp_dir("refresh");
        let bin = dir.join("bin");
        fs::create_dir_all(&bin).unwrap();
        let cargo = if cfg!(windows) { "cargo.exe" } else { "cargo" };
        let node = if cfg!(windows) { "node.exe" } else { "node" };
        fs::write(bin.join(cargo), b"").unwrap();
        let path = dir.join("tool-scan.json");

        let (first, refreshed) = refresh_if_changed_at(&path, &[bin.clone()], 1000).unwrap();
        assert!(refreshed);
        assert_eq!(first.scanned_at, 1000);
        assert!(first.tools.iter().find(|t| t.name == "cargo").unwrap().found);
        assert!(!first.tools.iter().find(|t| t.name == "node").unwrap().found);

        let (same, refreshed) = refresh_if_changed_at(&path, &[bin.clone()], 2000).unwrap();
        assert!(!refreshed);
        assert_eq!(same.scanned_at, 1000);
        assert_eq!(load_from(&path).unwrap().scanned_at, 1000);

        fs::write(bin.join(node), b"").unwrap();
        let (changed_scan, refreshed) =
            refresh_if_changed_at(&path, &[bin.clone()], 3000).unwrap();
        assert!(refreshed);
        assert_eq!(changed_scan.scanned_at, 3000);
        assert!(changed_scan.tools.iter().find(|t| t.name == "node").unwrap().found);
        assert_eq!(load_from(&path).unwrap().scanned_at, 3000);

        // A changed machine field also refreshes the scan.
        let mut other = changed_scan.clone();
        other.hostname = "OTHER-PC".to_string();
        assert!(changed(&other, &changed_scan));
        let mut newer = changed_scan.clone();
        newer.scanned_at = 9999;
        newer.disk_free_gb = 1.0;
        assert!(!changed(&changed_scan, &newer));
        let _ = fs::remove_dir_all(&dir);
    }
}
