//! Real probe of a target PC before a Where suggestion is trusted.
//!
//! The probe runs each installed tool with a quiet version command, checks the
//! signed-in profiles, and asks NVIDIA for the GPU model and VRAM. A tool that
//! is on PATH but fails its version command is reported as installed but
//! broken, so the Where engine does not trust it.

use crate::discover;
use crate::store;
use crate::tools::{self, ToolScan};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct ToolProbe {
    pub name: String,
    #[serde(default)]
    pub path: String,
    #[serde(default)]
    pub found: bool,
    #[serde(default)]
    pub ok: bool,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub problem: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct LoginProbe {
    /// Readable state: `signed in`, `not signed in`, `no profiles` or a count.
    #[serde(default)]
    pub state: String,
    #[serde(default)]
    pub signed_in: usize,
    #[serde(default)]
    pub total: usize,
    #[serde(default)]
    pub accounts: Vec<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct GpuProbe {
    #[serde(default)]
    pub gpu: bool,
    #[serde(default)]
    pub model: String,
    #[serde(default)]
    pub vram_gb: f64,
    #[serde(default)]
    pub cuda: String,
    #[serde(default)]
    pub problem: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct ProbeReport {
    #[serde(default)]
    pub schema: u32,
    #[serde(default)]
    pub probed_at: u64,
    #[serde(default)]
    pub hostname: String,
    #[serde(default)]
    pub tools: Vec<ToolProbe>,
    #[serde(default)]
    pub login: LoginProbe,
    #[serde(default)]
    pub gpu: GpuProbe,
    /// True when no installed tool failed its probe.
    #[serde(default)]
    pub ok: bool,
}

impl ProbeReport {
    /// Installed tools that failed their probe, keyed by tool name.
    pub fn broken_tools(&self) -> BTreeMap<String, String> {
        let mut out = BTreeMap::new();
        for t in &self.tools {
            if t.found && !t.ok {
                out.insert(t.name.to_ascii_lowercase(), t.problem.clone());
            }
        }
        out
    }

    /// Versions reported by tools that passed their probe.
    pub fn versions(&self) -> BTreeMap<String, String> {
        let mut out = BTreeMap::new();
        for t in &self.tools {
            if t.found && t.ok && !t.version.trim().is_empty() {
                out.insert(t.name.to_ascii_lowercase(), clean_version(&t.version));
            }
        }
        out
    }

    /// One-line summary for the panel or CLI.
    pub fn summary(&self) -> String {
        let broken = self.broken_tools();
        format!(
            "tools ok ({} broken), login {}, gpu {}",
            broken.len(),
            if self.login.state.is_empty() {
                "unknown"
            } else {
                &self.login.state
            },
            if self.gpu.gpu { "ready" } else { "none" }
        )
    }
}

/// File that holds the last probe report. Override with `FBX_PROBE`.
pub fn probe_path() -> PathBuf {
    if let Ok(p) = std::env::var("FBX_PROBE") {
        if !p.trim().is_empty() {
            return PathBuf::from(p);
        }
    }
    store::config_dir().join("probe.json")
}

fn clean_version(v: &str) -> String {
    let line = v.lines().map(|l| l.trim()).find(|l| !l.is_empty()).unwrap_or("");
    let first = line
        .split_whitespace()
        .find(|w| w.chars().any(|c| c.is_ascii_digit()))
        .unwrap_or(line);
    first.trim_start_matches(['v', 'V']).trim_matches(|c: char| !c.is_ascii_alphanumeric() && c != '.' && c != '-').to_string()
}

fn first_line(text: &str) -> String {
    text.lines().map(|l| l.trim()).find(|l| !l.is_empty()).unwrap_or("").to_string()
}

fn version_args(name: &str) -> &'static [&'static str] {
    match name {
        "java" => &["-version"],
        "go" => &["version"],
        "ffmpeg" => &["-version"],
        _ => &["--version"],
    }
}

fn clean_detail(s: &str) -> String {
    let line = first_line(s);
    let clean: String = line.chars().filter(|c| !c.is_control()).collect();
    if clean.chars().count() > 120 {
        format!("{}...", clean.chars().take(117).collect::<String>())
    } else {
        clean
    }
}

/// Probe each found tool with an injected command runner. `run` returns the
/// command output on success or an error string on failure. Tests use this to
/// simulate a tool that is installed but broken.
pub fn probe_tools_with<F>(scan: &ToolScan, run: &F) -> Vec<ToolProbe>
where
    F: Fn(&str, &[&str]) -> Result<String, String>,
{
    let mut out: Vec<ToolProbe> = Vec::new();
    for t in &scan.tools {
        let name = t.name.to_ascii_lowercase();
        let path = t.path.clone().unwrap_or_default();
        if !t.found || path.is_empty() {
            out.push(ToolProbe {
                name,
                path,
                found: false,
                ok: false,
                version: String::new(),
                problem: "not found".to_string(),
            });
            continue;
        }
        if name == "cuda" {
            out.push(ToolProbe {
                name,
                path,
                found: true,
                ok: true,
                version: "CUDA toolkit".to_string(),
                problem: String::new(),
            });
            continue;
        }
        let args = version_args(&name);
        match run(&path, args) {
            Ok(text) => {
                let line = first_line(&text);
                if line.is_empty() {
                    out.push(ToolProbe {
                        name,
                        path,
                        found: true,
                        ok: false,
                        version: String::new(),
                        problem: "installed but broken: no version output".to_string(),
                    });
                } else if !line.chars().any(|c| c.is_ascii_digit()) {
                    out.push(ToolProbe {
                        name,
                        path,
                        found: true,
                        ok: false,
                        version: String::new(),
                        problem: format!("installed but broken: {}", clean_detail(&line)),
                    });
                } else {
                    out.push(ToolProbe {
                        name,
                        path,
                        found: true,
                        ok: true,
                        version: line,
                        problem: String::new(),
                    });
                }
            }
            Err(e) => out.push(ToolProbe {
                name,
                path,
                found: true,
                ok: false,
                version: String::new(),
                problem: format!("installed but broken: {}", clean_detail(&e)),
            }),
        }
    }
    out
}

fn parse_gpu_line(line: &str) -> (String, f64) {
    let mut parts = line.split(',');
    let model = parts.next().unwrap_or("").trim().to_string();
    let mem = parts.next().unwrap_or("").trim().to_ascii_lowercase();
    let mut vram_gb = 0.0f64;
    let nums: String = mem.chars().take_while(|c| c.is_ascii_digit() || *c == '.').collect();
    if let Ok(v) = nums.parse::<f64>() {
        if mem.contains("mib") || mem.contains("mb") {
            vram_gb = (v / 1024.0 * 10.0).round() / 10.0;
        } else {
            vram_gb = v;
        }
    }
    (model, vram_gb)
}

/// Probe the GPU with an injected runner.
pub fn probe_gpu_with<F>(scan: &ToolScan, run: &F) -> GpuProbe
where
    F: Fn(&str, &[&str]) -> Result<String, String>,
{
    let cuda = scan
        .tools
        .iter()
        .find(|t| t.name == "cuda" && t.found)
        .and_then(|t| t.path.clone())
        .unwrap_or_default();
    if let Some(smi) = scan
        .tools
        .iter()
        .find(|t| t.name == "nvidia-smi" && t.found)
        .and_then(|t| t.path.clone())
    {
        let args = ["--query-gpu=name,memory.total", "--format=csv,noheader"];
        match run(&smi, &args) {
            Ok(text) if !first_line(&text).is_empty() => {
                let (model, vram_gb) = parse_gpu_line(&first_line(&text));
                return GpuProbe {
                    gpu: true,
                    model,
                    vram_gb,
                    cuda,
                    problem: String::new(),
                };
            }
            Ok(_) => {
                return GpuProbe {
                    gpu: false,
                    cuda,
                    problem: "installed but broken: nvidia-smi gave no GPU line".to_string(),
                    ..Default::default()
                };
            }
            Err(e) => {
                return GpuProbe {
                    gpu: false,
                    cuda,
                    problem: format!("installed but broken: nvidia-smi: {}", clean_detail(&e)),
                    ..Default::default()
                };
            }
        }
    }
    if !cuda.is_empty() {
        return GpuProbe {
            gpu: true,
            model: "CUDA toolkit".to_string(),
            cuda,
            problem: String::new(),
            ..Default::default()
        };
    }
    GpuProbe {
        gpu: false,
        problem: "no NVIDIA GPU detected".to_string(),
        ..Default::default()
    }
}

/// Login state from per-profile account id lists.
pub fn login_from_profiles(profiles: &[Vec<String>]) -> LoginProbe {
    let total = profiles.len();
    let mut accounts: Vec<String> = Vec::new();
    let mut signed_in = 0usize;
    for ids in profiles {
        let mut any = false;
        for id in ids {
            let clean = id.trim();
            if !clean.is_empty() {
                any = true;
                if !accounts.iter().any(|a| a.eq_ignore_ascii_case(clean)) {
                    accounts.push(clean.to_string());
                }
            }
        }
        if any {
            signed_in += 1;
        }
    }
    let state = if total == 0 {
        "no profiles".to_string()
    } else if signed_in == 0 {
        "not signed in".to_string()
    } else if signed_in == total {
        "signed in".to_string()
    } else {
        format!("signed in {}/{}", signed_in, total)
    };
    LoginProbe {
        state,
        signed_in,
        total,
        accounts,
    }
}

/// Local profiles' account id lists from discovery.
pub fn local_login_profiles() -> Vec<Vec<String>> {
    discover::run()
        .profiles
        .into_iter()
        .map(|p| p.account_ids)
        .collect()
}

#[cfg(windows)]
fn run_probe_cmd(program: &str, args: &[&str]) -> Result<String, String> {
    let p = Path::new(program);
    let ext = p
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let out = if ext == "cmd" || ext == "bat" {
        Command::new("cmd")
            .arg("/C")
            .arg(program)
            .args(args)
            .output()
    } else {
        Command::new(program).args(args).output()
    };
    finish_output(out, program)
}

#[cfg(not(windows))]
fn run_probe_cmd(program: &str, args: &[&str]) -> Result<String, String> {
    let out = Command::new(program).args(args).output();
    finish_output(out, program)
}

fn finish_output(
    out: std::io::Result<std::process::Output>,
    program: &str,
) -> Result<String, String> {
    let out = out.map_err(|e| format!("cannot run {}: {}", program, e))?;
    let stdout = String::from_utf8_lossy(&out.stdout).to_string();
    let stderr = String::from_utf8_lossy(&out.stderr).to_string();
    let text = if stdout.trim().is_empty() { stderr } else { stdout };
    if out.status.success() {
        Ok(text)
    } else {
        let detail = if text.trim().is_empty() {
            format!("exit code {:?}", out.status.code())
        } else {
            text
        };
        Err(detail)
    }
}

/// Run a real probe on this PC and return the report.
pub fn probe_local_at(now: u64) -> ProbeReport {
    let path = std::env::var_os("PATH").unwrap_or_default();
    let dirs: Vec<PathBuf> = std::env::split_paths(&path)
        .filter(|p| !p.as_os_str().is_empty())
        .collect();
    let scan = tools::scan_with_dirs(&dirs, now);
    let run = |program: &str, args: &[&str]| run_probe_cmd(program, args);
    let tools = probe_tools_with(&scan, &run);
    let gpu = probe_gpu_with(&scan, &run);
    let login = login_from_profiles(&local_login_profiles());
    let ok = !tools.iter().any(|t| t.found && !t.ok);
    ProbeReport {
        schema: 1,
        probed_at: now,
        hostname: scan.hostname,
        tools,
        login,
        gpu,
        ok,
    }
}

/// Run and store the report. Returns an error only when the file cannot be saved.
pub fn probe_and_save() -> Result<ProbeReport, String> {
    let report = probe_local_at(store::now());
    save_to(&probe_path(), &report)?;
    Ok(report)
}

pub fn save_to(path: &Path, report: &ProbeReport) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("cannot create {}: {}", parent.display(), e))?;
        }
    }
    let text = serde_json::to_string_pretty(report)
        .map_err(|e| format!("cannot format probe report: {}", e))?;
    fs::write(path, format!("{}\n", text))
        .map_err(|e| format!("cannot write {}: {}", path.display(), e))
}

pub fn load_from(path: &Path) -> Result<ProbeReport, String> {
    let text = fs::read_to_string(path)
        .map_err(|e| format!("cannot read {}: {}", path.display(), e))?;
    serde_json::from_str(&text).map_err(|e| format!("cannot parse {}: {}", path.display(), e))
}

/// Load the stored report when one exists.
pub fn load() -> Result<ProbeReport, String> {
    load_from(&probe_path())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static SEQ: AtomicU64 = AtomicU64::new(0);

    fn temp_dir(tag: &str) -> PathBuf {
        let n = SEQ.fetch_add(1, Ordering::SeqCst);
        let dir = std::env::temp_dir().join(format!(
            "fbx-probe-{}-{}-{}",
            tag,
            std::process::id(),
            n
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn scan_with(tools: &[(&str, bool, &str)]) -> ToolScan {
        ToolScan {
            schema: 1,
            scanned_at: 100,
            hostname: "TESTPC".to_string(),
            os: "windows".to_string(),
            arch: "x86_64".to_string(),
            cpu: "test".to_string(),
            ram_total_gb: 32.0,
            disk_total_gb: 500.0,
            disk_free_gb: 100.0,
            tools: tools
                .iter()
                .map(|(name, found, path)| tools::ToolInfo {
                    name: name.to_string(),
                    found: *found,
                    path: if path.is_empty() {
                        None
                    } else {
                        Some(path.to_string())
                    },
                })
                .collect(),
        }
    }

    #[test]
    fn probe_records_version_and_login_state() {
        let scan = scan_with(&[
            ("node", true, "C:/bin/node.exe"),
            ("git", true, "C:/bin/git.exe"),
            ("docker", false, ""),
        ]);
        let run = |program: &str, _args: &[&str]| -> Result<String, String> {
            if program.contains("node") {
                Ok("v22.1.0\n".to_string())
            } else {
                Ok("git version 2.47.0\n".to_string())
            }
        };
        let tools = probe_tools_with(&scan, &run);
        assert_eq!(tools.len(), 3);
        let node = tools.iter().find(|t| t.name == "node").unwrap();
        assert!(node.found && node.ok);
        assert_eq!(node.version, "v22.1.0");
        let docker = tools.iter().find(|t| t.name == "docker").unwrap();
        assert!(!docker.found && !docker.ok);
        assert_eq!(docker.problem, "not found");

        let login = login_from_profiles(&[
            vec!["acct-a".to_string()],
            vec!["acct-b".to_string(), "acct-a".to_string()],
        ]);
        assert_eq!(login.state, "signed in");
        assert_eq!(login.signed_in, 2);
        assert_eq!(login.total, 2);
        assert_eq!(login.accounts.len(), 2);

        let report = ProbeReport {
            schema: 1,
            probed_at: 123,
            hostname: "TESTPC".to_string(),
            tools,
            login,
            gpu: GpuProbe::default(),
            ok: true,
        };
        let dir = temp_dir("save");
        let path = dir.join("probe.json");
        save_to(&path, &report).unwrap();
        assert_eq!(load_from(&path).unwrap(), report);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn installed_but_broken_tool_is_caught() {
        let scan = scan_with(&[
            ("node", true, "C:/bin/node.exe"),
            ("docker", true, "C:/bin/docker.exe"),
            ("git", true, "C:/bin/git.exe"),
        ]);
        let run = |program: &str, _args: &[&str]| -> Result<String, String> {
            if program.contains("node") {
                Ok("v20.0.0\n".to_string())
            } else if program.contains("docker") {
                Err("Cannot connect to the Docker daemon".to_string())
            } else {
                Ok("not a version\n".to_string())
            }
        };
        let tools = probe_tools_with(&scan, &run);
        let docker = tools.iter().find(|t| t.name == "docker").unwrap();
        assert!(docker.found);
        assert!(!docker.ok);
        assert!(docker.problem.contains("installed but broken"));
        let git = tools.iter().find(|t| t.name == "git").unwrap();
        assert!(git.found && !git.ok);
        assert!(git.problem.contains("installed but broken"));
        let node = tools.iter().find(|t| t.name == "node").unwrap();
        assert!(node.ok);
        let report = ProbeReport {
            tools,
            ..Default::default()
        };
        let broken = report.broken_tools();
        assert!(broken.contains_key("docker"));
        assert!(broken.contains_key("git"));
        assert!(!broken.contains_key("node"));
        let all_ok = !report.tools.iter().any(|t| t.found && !t.ok);
        assert!(!all_ok);
    }

    #[test]
    fn gpu_probe_parses_model_and_catches_broken_smi() {
        let scan = scan_with(&[
            ("nvidia-smi", true, "C:/bin/nvidia-smi.exe"),
            ("cuda", true, "C:/CUDA"),
        ]);
        let good = |_p: &str, _a: &[&str]| Ok("NVIDIA GeForce RTX 3060, 12288 MiB\n".to_string());
        let gpu = probe_gpu_with(&scan, &good);
        assert!(gpu.gpu);
        assert_eq!(gpu.model, "NVIDIA GeForce RTX 3060");
        assert!((gpu.vram_gb - 12.0).abs() < 0.1);
        assert_eq!(gpu.cuda, "C:/CUDA");

        let broken = |_p: &str, _a: &[&str]| Err("driver error".to_string());
        let gpu = probe_gpu_with(&scan, &broken);
        assert!(!gpu.gpu);
        assert!(gpu.problem.contains("installed but broken"));
    }
}
