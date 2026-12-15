//! Project needs: auto-detected from manifests plus `.freebuff/fbx-needs.json`.
//!
//! The file is editable by hand or through `fbx needs`. It adds tools and
//! overrides versions, GPU, OS, minimum RAM/disk and notes. Removed tools are
//! kept in `remove_tools` so a removal sticks after a new detect. Unknown
//! fields in the file are preserved and shown, so nothing is hidden.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

pub const FILE_NAME: &str = "fbx-needs.json";

/// Canonical action names for action needs, in display order.
pub const ACTIONS: [&str; 6] = ["start", "edit", "build", "test", "run", "render"];

/// Editable rule for one action in `.freebuff/fbx-needs.json`.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct ActionRule {
    #[serde(default)]
    pub tools: Vec<String>,
    #[serde(default)]
    pub gpu: Option<bool>,
    #[serde(default)]
    pub notes: Option<String>,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

/// Effective needs for one action: base project needs plus that action's rule.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct ActionNeed {
    #[serde(default)]
    pub tools: Vec<String>,
    #[serde(default)]
    pub gpu: bool,
    #[serde(default)]
    pub notes: String,
    /// "default" for built-in rules, "file" when the needs file sets the rule.
    #[serde(default)]
    pub source: String,
}

/// Contents of `.freebuff/fbx-needs.json`. Missing fields mean "use the
/// detected value / default". Unknown fields are kept in `extra`.
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct NeedsFile {
    #[serde(default)]
    pub tools: Vec<String>,
    #[serde(default)]
    pub remove_tools: Vec<String>,
    #[serde(default)]
    pub versions: BTreeMap<String, String>,
    #[serde(default)]
    pub gpu: Option<bool>,
    #[serde(default)]
    pub os: Option<String>,
    #[serde(default)]
    pub min_ram_gb: Option<f64>,
    #[serde(default)]
    pub min_disk_gb: Option<f64>,
    #[serde(default)]
    pub notes: Option<String>,
    #[serde(default)]
    pub actions: BTreeMap<String, ActionRule>,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

/// Effective needs for one project. This shows every input: tools found in
/// manifests, tools added/removed by the file, versions, GPU, OS, limits,
/// notes, other fields, the file path and any read error.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct NeedsInfo {
    #[serde(default)]
    pub tools: Vec<String>,
    #[serde(default)]
    pub versions: BTreeMap<String, String>,
    #[serde(default)]
    pub gpu: bool,
    #[serde(default)]
    pub os: String,
    #[serde(default)]
    pub min_ram_gb: Option<f64>,
    #[serde(default)]
    pub min_disk_gb: Option<f64>,
    #[serde(default)]
    pub notes: String,
    /// Effective needs per action (start, edit, build, test, run, render).
    #[serde(default)]
    pub actions: BTreeMap<String, ActionNeed>,
    #[serde(default)]
    pub detected_tools: Vec<String>,
    #[serde(default)]
    pub added_tools: Vec<String>,
    #[serde(default)]
    pub removed_tools: Vec<String>,
    #[serde(default)]
    pub file: bool,
    #[serde(default)]
    pub path: String,
    #[serde(default)]
    pub error: String,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

pub fn file_path(project: &str) -> PathBuf {
    Path::new(project).join(".freebuff").join(FILE_NAME)
}

fn normalize_name(s: &str) -> String {
    s.trim().to_ascii_lowercase()
}

/// Map a user or rule action name to its canonical name.
pub fn normalize_action(s: &str) -> Option<String> {
    let key = normalize_name(s).replace(['/', '_'], "-");
    match key.as_str() {
        "start" | "signin" | "sign-in" | "sign in" => Some("start".to_string()),
        "edit" | "open" => Some("edit".to_string()),
        "build" | "build-test" | "buildtest" | "build test" => Some("build".to_string()),
        "test" | "tests" => Some("test".to_string()),
        "run" => Some("run".to_string()),
        "render" => Some("render".to_string()),
        _ => None,
    }
}

fn check_action(action: &str) -> Result<String, String> {
    normalize_action(action).ok_or_else(|| {
        format!(
            "unknown action: {} (use start, edit, build, test, run or render)",
            action
        )
    })
}

/// Built-in rules: render always needs a GPU; other actions use project needs.
pub fn default_action_gpu(action: &str) -> bool {
    matches!(normalize_action(action).as_deref(), Some("render"))
}

fn normalize_action_rules(
    rules: &BTreeMap<String, ActionRule>,
) -> BTreeMap<String, ActionRule> {
    let mut out = BTreeMap::new();
    for (key, rule) in rules {
        let Some(action) = normalize_action(key) else {
            continue;
        };
        let mut clean = rule.clone();
        clean.tools = normalize_tools(&rule.tools);
        if let Some(notes) = &rule.notes {
            let text = notes.trim().to_string();
            clean.notes = if text.is_empty() { None } else { Some(text) };
        }
        out.insert(action, clean);
    }
    out
}

fn build_actions(
    rules: &BTreeMap<String, ActionRule>,
    base_tools: &[String],
) -> BTreeMap<String, ActionNeed> {
    let mut out = BTreeMap::new();
    for action in ACTIONS {
        let rule = rules.get(action).cloned().unwrap_or_default();
        let has_rule = rules.contains_key(action);
        let mut tools: BTreeSet<String> = base_tools.iter().cloned().collect();
        for tool in &rule.tools {
            tools.insert(tool.clone());
        }
        let gpu = rule.gpu.unwrap_or_else(|| default_action_gpu(action));
        out.insert(
            action.to_string(),
            ActionNeed {
                tools: tools.into_iter().collect(),
                gpu,
                notes: rule.notes.unwrap_or_default(),
                source: if has_rule { "file" } else { "default" }.to_string(),
            },
        );
    }
    out
}

fn action_needs_for(file: Option<&NeedsFile>, base_tools: &[String]) -> BTreeMap<String, ActionNeed> {
    let rules = file
        .map(|f| normalize_action_rules(&f.actions))
        .unwrap_or_default();
    build_actions(&rules, base_tools)
}

fn normalize_tools(tools: &[String]) -> Vec<String> {
    tools
        .iter()
        .map(|t| normalize_name(t))
        .filter(|t| !t.is_empty())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
}

fn clean_version(s: &str) -> String {
    let t = s.trim().trim_matches('"').trim_matches('\'');
    let first = t.split_whitespace().next().unwrap_or("");
    first
        .trim_start_matches(|c: char| c == '^' || c == '~' || c == '>' || c == '<' || c == '=' || c == 'v')
        .trim()
        .to_string()
}

fn read_text(path: &Path) -> Option<String> {
    fs::read_to_string(path).ok()
}

/// Detect tools and versions from common manifest files in a project folder.
pub fn detect(project: &str) -> (Vec<String>, BTreeMap<String, String>) {
    let dir = Path::new(project);
    let mut tools: BTreeSet<String> = BTreeSet::new();
    let mut versions: BTreeMap<String, String> = BTreeMap::new();

    let package_json = dir.join("package.json");
    if package_json.exists()
        || dir.join(".nvmrc").exists()
        || dir.join("package-lock.json").exists()
        || dir.join("pnpm-lock.yaml").exists()
        || dir.join("yarn.lock").exists()
    {
        tools.insert("node".to_string());
        if let Some(text) = read_text(&package_json) {
            if let Ok(v) = serde_json::from_str::<Value>(&text) {
                if let Some(node) = v
                    .get("engines")
                    .and_then(|e| e.get("node"))
                    .and_then(|n| n.as_str())
                {
                    let ver = clean_version(node);
                    if !ver.is_empty() {
                        versions.insert("node".to_string(), ver);
                    }
                }
            }
        }
    }
    if let Some(text) = read_text(&dir.join(".nvmrc")) {
        if let Some(line) = text.lines().map(str::trim).find(|l| !l.is_empty()) {
            let ver = clean_version(line);
            if !ver.is_empty() {
                versions.insert("node".to_string(), ver);
            }
        }
    }

    let cargo_toml = dir.join("Cargo.toml");
    if cargo_toml.exists()
        || dir.join("rust-toolchain.toml").exists()
        || dir.join("rust-toolchain").exists()
    {
        tools.insert("rust".to_string());
        if let Some(text) = read_text(&cargo_toml) {
            for line in text.lines() {
                if let Some(rest) = line.trim().strip_prefix("rust-version") {
                    if let Some((_, value)) = rest.split_once('=') {
                        let ver = clean_version(value);
                        if !ver.is_empty() {
                            versions.insert("rust".to_string(), ver);
                            break;
                        }
                    }
                }
            }
        }
        if let Some(text) = read_text(&dir.join("rust-toolchain.toml")) {
            for line in text.lines() {
                if let Some(rest) = line.trim().strip_prefix("channel") {
                    if let Some((_, value)) = rest.split_once('=') {
                        let ver = clean_version(value);
                        if !ver.is_empty() {
                            versions.insert("rust".to_string(), ver);
                            break;
                        }
                    }
                }
            }
        } else if let Some(text) = read_text(&dir.join("rust-toolchain")) {
            if let Some(line) = text.lines().map(str::trim).find(|l| !l.is_empty()) {
                let ver = clean_version(line);
                if !ver.is_empty() {
                    versions.insert("rust".to_string(), ver);
                }
            }
        }
    }

    let pyproject = dir.join("pyproject.toml");
    if pyproject.exists()
        || dir.join("requirements.txt").exists()
        || dir.join("setup.py").exists()
        || dir.join("Pipfile").exists()
    {
        tools.insert("python".to_string());
        if let Some(text) = read_text(&pyproject) {
            for line in text.lines() {
                if let Some(rest) = line.trim().strip_prefix("requires-python") {
                    if let Some((_, value)) = rest.split_once('=') {
                        let ver = clean_version(value);
                        if !ver.is_empty() {
                            versions.insert("python".to_string(), ver);
                            break;
                        }
                    }
                }
            }
        }
    }

    if dir.join("Dockerfile").exists()
        || dir.join("docker-compose.yml").exists()
        || dir.join("docker-compose.yaml").exists()
        || dir.join("compose.yml").exists()
        || dir.join("compose.yaml").exists()
    {
        tools.insert("docker".to_string());
    }

    if let Some(text) = read_text(&dir.join("go.mod")) {
        tools.insert("go".to_string());
        for line in text.lines() {
            let line = line.trim();
            if let Some(rest) = line.strip_prefix("go ") {
                let ver = clean_version(rest);
                if !ver.is_empty() {
                    versions.insert("go".to_string(), ver);
                    break;
                }
            }
        }
    }

    if dir.join("Gemfile").exists() {
        tools.insert("ruby".to_string());
    }
    if dir.join("composer.json").exists() {
        tools.insert("php".to_string());
    }
    if dir.join("global.json").exists() {
        tools.insert("dotnet".to_string());
    }

    (tools.into_iter().collect(), versions)
}

fn load_file(project: &str) -> Result<Option<NeedsFile>, String> {
    let path = file_path(project);
    if !path.exists() {
        return Ok(None);
    }
    let text = fs::read_to_string(&path)
        .map_err(|e| format!("cannot read needs file {}: {}", path.display(), e))?;
    if text.trim().is_empty() {
        return Ok(Some(NeedsFile::default()));
    }
    serde_json::from_str::<NeedsFile>(&text)
        .map(Some)
        .map_err(|e| format!("invalid needs file {}: {}", path.display(), e))
}

fn save_file(project: &str, file: &NeedsFile) -> Result<PathBuf, String> {
    let path = file_path(project);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| {
            format!("cannot create needs folder {}: {}", parent.display(), e)
        })?;
    }
    let text = serde_json::to_string_pretty(file)
        .map_err(|e| format!("cannot format needs file: {}", e))?;
    fs::write(&path, format!("{}\n", text))
        .map_err(|e| format!("cannot write needs file {}: {}", path.display(), e))?;
    Ok(path)
}

/// Built-in action needs without a needs file (render needs a GPU).
pub fn default_actions(base_tools: &[String]) -> BTreeMap<String, ActionNeed> {
    action_needs_for(None, base_tools)
}

impl NeedsInfo {
    /// Effective needs for one action (start, edit, build, test, run, render).
    pub fn for_action(&self, action: &str) -> Option<ActionNeed> {
        let key = normalize_action(action)?;
        self.actions.get(&key).cloned()
    }
}

/// Read detected and manual needs for a project. A bad file does not hide
/// the detected needs; the error is stored in `error` and shown.
pub fn inspect(project: &str) -> NeedsInfo {
    let path = file_path(project);
    let path_text = path.to_string_lossy().to_string();
    let (detected_tools, detected_versions) = detect(project);
    let mut info = NeedsInfo {
        tools: detected_tools.clone(),
        versions: detected_versions,
        detected_tools,
        path: path_text,
        ..Default::default()
    };
    info.actions = action_needs_for(None, &info.tools);
    if !path.exists() {
        return info;
    }
    info.file = true;
    match load_file(project) {
        Ok(Some(file)) => {
            info.added_tools = normalize_tools(&file.tools);
            info.removed_tools = normalize_tools(&file.remove_tools);
            let mut set: BTreeSet<String> = info.detected_tools.iter().cloned().collect();
            for t in &info.added_tools {
                set.insert(t.clone());
            }
            for t in &info.removed_tools {
                set.remove(t);
            }
            info.tools = set.into_iter().collect();
            let actions = action_needs_for(Some(&file), &info.tools);
            for (key, value) in file.versions {
                let key = normalize_name(&key);
                let value = clean_version(&value);
                if !key.is_empty() && !value.is_empty() {
                    info.versions.insert(key, value);
                }
            }
            info.gpu = file.gpu.unwrap_or(false);
            info.os = file.os.unwrap_or_default().trim().to_ascii_lowercase();
            info.min_ram_gb = file.min_ram_gb;
            info.min_disk_gb = file.min_disk_gb;
            info.notes = file.notes.unwrap_or_default();
            info.actions = actions;
            info.extra = file.extra;
        }
        Ok(None) => {
            info.actions = action_needs_for(None, &info.tools);
        }
        Err(e) => {
            info.actions = action_needs_for(None, &info.tools);
            info.error = e;
        }
    }
    info
}

fn mutate<F>(project: &str, change: F) -> Result<NeedsInfo, String>
where
    F: FnOnce(&mut NeedsFile) -> Result<(), String>,
{
    if project.trim().is_empty() {
        return Err("project path is empty".to_string());
    }
    if !Path::new(project).exists() {
        return Err(format!("project folder is missing: {}", project));
    }
    let mut file = match load_file(project)? {
        Some(f) => f,
        None => NeedsFile::default(),
    };
    change(&mut file)?;
    file.tools = normalize_tools(&file.tools);
    file.remove_tools = normalize_tools(&file.remove_tools);
    // A tool the user added again is no longer marked removed.
    let added = file.tools.clone();
    file.remove_tools.retain(|t| !added.contains(t));
    // A tool the user removed is no longer in the added list.
    let removed = file.remove_tools.clone();
    file.tools.retain(|t| !removed.contains(t));
    let versions = file
        .versions
        .iter()
        .filter_map(|(k, v)| {
            let k = normalize_name(k);
            let v = clean_version(v);
            if k.is_empty() || v.is_empty() {
                None
            } else {
                Some((k, v))
            }
        })
        .collect();
    file.versions = versions;
    if let Some(os) = &file.os {
        file.os = Some(os.trim().to_ascii_lowercase());
    }
    if let Some(notes) = &file.notes {
        file.notes = Some(notes.trim().to_string());
    }
    file.actions = normalize_action_rules(&file.actions);
    save_file(project, &file)?;
    Ok(inspect(project))
}

fn check_tool(tool: &str) -> Result<String, String> {
    let name = normalize_name(tool);
    if name.is_empty() {
        return Err("tool name is empty".to_string());
    }
    Ok(name)
}

pub fn add_tool(project: &str, tool: &str) -> Result<NeedsInfo, String> {
    let name = check_tool(tool)?;
    mutate(project, |file| {
        file.remove_tools.retain(|t| normalize_name(t) != name);
        if !file.tools.iter().any(|t| normalize_name(t) == name) {
            file.tools.push(name.clone());
        }
        Ok(())
    })
}

pub fn remove_tool(project: &str, tool: &str) -> Result<NeedsInfo, String> {
    let name = check_tool(tool)?;
    mutate(project, |file| {
        file.tools.retain(|t| normalize_name(t) != name);
        if !file
            .remove_tools
            .iter()
            .any(|t| normalize_name(t) == name)
        {
            file.remove_tools.push(name.clone());
        }
        Ok(())
    })
}

pub fn set_version(project: &str, tool: &str, version: &str) -> Result<NeedsInfo, String> {
    let name = check_tool(tool)?;
    let ver = clean_version(version);
    if ver.is_empty() {
        return Err("version is empty".to_string());
    }
    mutate(project, |file| {
        file.versions.insert(name.clone(), ver.clone());
        Ok(())
    })
}

pub fn remove_version(project: &str, tool: &str) -> Result<NeedsInfo, String> {
    let name = check_tool(tool)?;
    mutate(project, |file| {
        file.versions
            .retain(|k, _| normalize_name(k) != name);
        Ok(())
    })
}

/// Parse an on/off value for the `gpu` field.
pub fn parse_on_off(value: &str) -> Result<bool, String> {
    match normalize_name(value).as_str() {
        "on" | "true" | "yes" | "1" => Ok(true),
        "off" | "false" | "no" | "0" => Ok(false),
        other => Err(format!("gpu must be on or off, got {}", other)),
    }
}

pub fn set_gpu(project: &str, on: bool) -> Result<NeedsInfo, String> {
    mutate(project, |file| {
        file.gpu = Some(on);
        Ok(())
    })
}

pub fn set_os(project: &str, os: &str) -> Result<NeedsInfo, String> {
    let value = os.trim().to_ascii_lowercase();
    if value.is_empty() {
        return Err("os is empty".to_string());
    }
    mutate(project, |file| {
        file.os = Some(value.clone());
        Ok(())
    })
}

pub fn set_min_ram(project: &str, gb: f64) -> Result<NeedsInfo, String> {
    if !gb.is_finite() || gb < 0.0 {
        return Err("min ram must be a number >= 0".to_string());
    }
    mutate(project, |file| {
        file.min_ram_gb = Some(gb);
        Ok(())
    })
}

pub fn set_min_disk(project: &str, gb: f64) -> Result<NeedsInfo, String> {
    if !gb.is_finite() || gb < 0.0 {
        return Err("min disk must be a number >= 0".to_string());
    }
    mutate(project, |file| {
        file.min_disk_gb = Some(gb);
        Ok(())
    })
}

pub fn set_notes(project: &str, notes: &str) -> Result<NeedsInfo, String> {
    let text = notes.trim().to_string();
    mutate(project, |file| {
        file.notes = Some(text.clone());
        Ok(())
    })
}

/// Override the GPU rule for one action (`render` defaults to GPU on).
pub fn set_action_gpu(project: &str, action: &str, on: bool) -> Result<NeedsInfo, String> {
    let key = check_action(action)?;
    mutate(project, |file| {
        file.actions.entry(key.clone()).or_default().gpu = Some(on);
        Ok(())
    })
}

/// Add a tool required by one action.
pub fn add_action_tool(project: &str, action: &str, tool: &str) -> Result<NeedsInfo, String> {
    let key = check_action(action)?;
    let name = check_tool(tool)?;
    mutate(project, |file| {
        let rule = file.actions.entry(key.clone()).or_default();
        if !rule.tools.iter().any(|t| normalize_name(t) == name) {
            rule.tools.push(name.clone());
        }
        Ok(())
    })
}

/// Remove a tool added by one action rule.
pub fn remove_action_tool(project: &str, action: &str, tool: &str) -> Result<NeedsInfo, String> {
    let key = check_action(action)?;
    let name = check_tool(tool)?;
    mutate(project, |file| {
        if let Some(rule) = file.actions.get_mut(&key) {
            rule.tools.retain(|t| normalize_name(t) != name);
        }
        Ok(())
    })
}

/// Set an optional note on one action rule.
pub fn set_action_notes(project: &str, action: &str, notes: &str) -> Result<NeedsInfo, String> {
    let key = check_action(action)?;
    let text = notes.trim().to_string();
    mutate(project, |file| {
        file.actions.entry(key.clone()).or_default().notes =
            if text.is_empty() { None } else { Some(text.clone()) };
        Ok(())
    })
}

/// Remove one action's rule so it falls back to the built-in default.
pub fn clear_action(project: &str, action: &str) -> Result<NeedsInfo, String> {
    let key = check_action(action)?;
    mutate(project, |file| {
        file.actions.remove(&key);
        Ok(())
    })
}

/// Clear one editable field: `gpu`, `os`, `ram`, `disk` or `notes`.
pub fn clear_field(project: &str, field: &str) -> Result<NeedsInfo, String> {
    let key = normalize_name(field);
    match key.as_str() {
        "gpu" | "os" | "ram" | "disk" | "notes" => {}
        other => {
            return Err(format!(
                "cannot clear {} (use gpu, os, ram, disk or notes)",
                other
            ))
        }
    }
    mutate(project, |file| {
        match key.as_str() {
            "gpu" => file.gpu = None,
            "os" => file.os = None,
            "ram" => file.min_ram_gb = None,
            "disk" => file.min_disk_gb = None,
            "notes" => file.notes = None,
            _ => {}
        }
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "fbx-needs-test-{}-{}",
            std::process::id(),
            name
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn detects_tools_and_versions_from_manifests() {
        let dir = temp_dir("detect");
        let project = dir.to_string_lossy().to_string();
        fs::write(
            dir.join("package.json"),
            r#"{"name":"x","engines":{"node":">=20.11.0"}}"#,
        )
        .unwrap();
        fs::write(dir.join(".nvmrc"), "v18.19.0\n").unwrap();
        fs::write(dir.join("Cargo.toml"), "[package]\nrust-version = \"1.75\"\n").unwrap();
        fs::write(dir.join("rust-toolchain.toml"), "channel = \"stable\"\n").unwrap();
        fs::write(dir.join("pyproject.toml"), "requires-python = \">=3.11\"\n").unwrap();
        fs::write(dir.join("Dockerfile"), "FROM scratch\n").unwrap();
        fs::write(dir.join("go.mod"), "module x\n\ngo 1.22\n").unwrap();

        let info = inspect(&project);
        assert_eq!(
            info.tools,
            vec!["docker", "go", "node", "python", "rust"]
        );
        assert_eq!(info.detected_tools, info.tools);
        assert_eq!(info.versions.get("node").map(String::as_str), Some("18.19.0"));
        assert_eq!(info.versions.get("rust").map(String::as_str), Some("stable"));
        assert_eq!(info.versions.get("python").map(String::as_str), Some("3.11"));
        assert_eq!(info.versions.get("go").map(String::as_str), Some("1.22"));
        assert!(!info.file);
        assert!(info.error.is_empty());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn edits_stick_and_show_everything() {
        let dir = temp_dir("edits");
        let project = dir.to_string_lossy().to_string();
        fs::write(dir.join("package.json"), r#"{"name":"x"}"#).unwrap();
        fs::write(dir.join("Cargo.toml"), "[package]\nname = \"x\"\n").unwrap();
        assert_eq!(inspect(&project).tools, vec!["node", "rust"]);

        let info = add_tool(&project, "FFmpeg").unwrap();
        assert_eq!(info.tools, vec!["ffmpeg", "node", "rust"]);
        assert_eq!(info.added_tools, vec!["ffmpeg"]);
        assert!(info.file);
        assert!(info.error.is_empty());

        let info = remove_tool(&project, "rust").unwrap();
        assert_eq!(info.tools, vec!["ffmpeg", "node"]);
        assert_eq!(info.detected_tools, vec!["node", "rust"]);
        assert_eq!(info.removed_tools, vec!["rust"]);

        set_gpu(&project, true).unwrap();
        set_os(&project, "Linux").unwrap();
        set_min_ram(&project, 16.0).unwrap();
        set_min_disk(&project, 50.0).unwrap();
        set_version(&project, "node", "^20.1.0").unwrap();
        set_notes(&project, "needs ffmpeg for audio").unwrap();

        let saved = inspect(&project);
        assert_eq!(saved.tools, vec!["ffmpeg", "node"]);
        assert!(saved.gpu);
        assert_eq!(saved.os, "linux");
        assert_eq!(saved.min_ram_gb, Some(16.0));
        assert_eq!(saved.min_disk_gb, Some(50.0));
        assert_eq!(saved.versions.get("node").map(String::as_str), Some("20.1.0"));
        assert_eq!(saved.notes, "needs ffmpeg for audio");
        assert_eq!(saved.added_tools, vec!["ffmpeg"]);
        assert_eq!(saved.removed_tools, vec!["rust"]);
        assert!(file_path(&project).exists());

        // Adding a removed tool again makes it stick too.
        let info = add_tool(&project, "rust").unwrap();
        assert!(info.tools.contains(&"rust".to_string()));
        assert!(info.removed_tools.is_empty());

        // Clearing an optional field goes back to the default.
        let info = clear_field(&project, "gpu").unwrap();
        assert!(!info.gpu);
        remove_version(&project, "node").unwrap();
        assert!(!inspect(&project).versions.contains_key("node"));
        assert!(set_min_ram(&project, -1.0).is_err());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn invalid_file_is_shown_and_not_overwritten() {
        let dir = temp_dir("bad");
        let project = dir.to_string_lossy().to_string();
        fs::write(dir.join("package.json"), "{}").unwrap();
        fs::create_dir_all(dir.join(".freebuff")).unwrap();
        fs::write(file_path(&project), "{bad").unwrap();

        let info = inspect(&project);
        assert!(info.file);
        assert!(!info.error.is_empty(), "error must be visible");
        assert_eq!(info.tools, vec!["node"]);
        assert!(add_tool(&project, "git").is_err());
        assert_eq!(fs::read_to_string(file_path(&project)).unwrap(), "{bad");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn render_adds_gpu_need_and_action_rules_are_editable() {
        let dir = temp_dir("actions");
        let project = dir.to_string_lossy().to_string();
        fs::write(dir.join("package.json"), r#"{"name":"x"}"#).unwrap();

        let info = inspect(&project);
        assert!(!info.for_action("start").unwrap().gpu);
        let render = info.for_action("render").unwrap();
        assert!(render.gpu, "render must add a GPU need by default");
        assert_eq!(render.tools, vec!["node"]);
        assert_eq!(render.source, "default");
        assert!(info.for_action("build/test").is_some());
        assert!(info.for_action("nope").is_none());

        let info = set_action_gpu(&project, "render", false).unwrap();
        let render = info.for_action("render").unwrap();
        assert!(!render.gpu);
        assert_eq!(render.source, "file");

        let info = add_action_tool(&project, "render", "ffmpeg").unwrap();
        let render = info.for_action("render").unwrap();
        assert_eq!(render.tools, vec!["ffmpeg", "node"]);

        let info = add_action_tool(&project, "build/test", "docker").unwrap();
        assert!(info.for_action("build").unwrap().tools.contains(&"docker".to_string()));

        let info = remove_action_tool(&project, "render", "ffmpeg").unwrap();
        assert_eq!(info.for_action("render").unwrap().tools, vec!["node"]);

        set_action_notes(&project, "run", "use dev server").unwrap();
        assert_eq!(inspect(&project).for_action("run").unwrap().notes, "use dev server");

        let info = clear_action(&project, "render").unwrap();
        let render = info.for_action("render").unwrap();
        assert!(render.gpu, "clearing render falls back to GPU default");
        assert_eq!(render.source, "default");
        assert!(set_action_gpu(&project, "dance", true).is_err());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn unknown_fields_are_kept_and_shown() {
        let dir = temp_dir("extra");
        let project = dir.to_string_lossy().to_string();
        fs::create_dir_all(dir.join(".freebuff")).unwrap();
        fs::write(
            file_path(&project),
            r#"{"tools":["git"],"custom":{"why":"keep me"}}"#,
        )
        .unwrap();
        let info = inspect(&project);
        assert_eq!(info.tools, vec!["git"]);
        assert!(info.extra.contains_key("custom"));
        set_notes(&project, "note").unwrap();
        let text = fs::read_to_string(file_path(&project)).unwrap();
        assert!(text.contains("\"custom\""));
        assert!(text.contains("keep me"));
        let _ = fs::remove_dir_all(&dir);
    }
}
