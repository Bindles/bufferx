//! Supported-hook registry: documented Freebuff integration points only.
//!
//! Each hook records what Bufferx uses, why it is safe, its source and the
//! date it was checked. The Desktop app source is closed, so flags and state
//! paths that were proven on this PC are marked `tested-local`, not official.
//! After a Freebuff update the app signature changes and every hook is marked
//! for a fresh check. A broken hook can be disabled without turning off the
//! other features.

use crate::recap;
use crate::store;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

pub const SCHEMA: u32 = 1;
pub const CHECKED_DATE: &str = "2026-12-16";

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Hook {
    pub id: String,
    pub name: String,
    /// `flag`, `env`, `state` or `mobile_app`.
    pub kind: String,
    /// The Bufferx feature that stops if this hook is disabled.
    pub feature: String,
    /// Exact flag, variable, path or app name.
    pub value: String,
    /// What Bufferx does with the hook. Never submits prompts or input.
    pub use_text: String,
    /// Where the fact comes from (local doc, code path or public URL).
    pub source: String,
    /// `documented-official` or `tested-local`.
    pub basis: String,
    /// Date the source was checked, `YYYY-MM-DD`.
    pub checked: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct AppFingerprint {
    pub found: bool,
    pub path: String,
    /// Version from `FREEBUFF_VERSION`, or `unknown`.
    pub version: String,
    /// Path, size and modified time at check time (or `missing`).
    pub signature: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct HooksState {
    #[serde(default)]
    pub schema: u32,
    #[serde(default)]
    pub app_version: String,
    #[serde(default)]
    pub app_signature: String,
    #[serde(default)]
    pub rechecked_at: u64,
    /// Hook id -> date of the last confirmed check.
    #[serde(default)]
    pub checked: BTreeMap<String, String>,
    /// Hook id -> reason it is disabled.
    #[serde(default)]
    pub disabled: BTreeMap<String, String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct HookView {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub feature: String,
    pub value: String,
    pub use_text: String,
    pub source: String,
    pub basis: String,
    pub checked: String,
    pub disabled_reason: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct CheckOutcome {
    pub app_found: bool,
    pub baseline_recorded: bool,
    pub update_detected: bool,
    pub message: String,
}

fn hook(
    id: &str,
    name: &str,
    kind: &str,
    feature: &str,
    value: &str,
    use_text: &str,
    source: &str,
    basis: &str,
) -> Hook {
    Hook {
        id: id.into(),
        name: name.into(),
        kind: kind.into(),
        feature: feature.into(),
        value: value.into(),
        use_text: use_text.into(),
        source: source.into(),
        basis: basis.into(),
        checked: CHECKED_DATE.into(),
    }
}

/// The complete supported-hook list. Nothing undocumented is added here.
pub fn registry() -> Vec<Hook> {
    vec![
        hook(
            "flag.user-data-dir",
            "Separate user data folder flag",
            "flag",
            "launch",
            "--user-data-dir=<profile>/userdata",
            "Starts the official app with one data folder and login per profile.",
            "docs/FREEBUFF.md (What Bufferx does) and src/launch.rs",
            "tested-local",
        ),
        hook(
            "env.desktop-state-path",
            "Separate desktop state prefix",
            "env",
            "state",
            "FREEBUFF_DESKTOP_STATE_PATH=<profile>/state",
            "Keeps each profile's state file separate from the main app state.",
            "docs/FREEBUFF.md (What Bufferx does) and src/launch.rs",
            "tested-local",
        ),
        hook(
            "env.temp-isolation",
            "Separate TEMP, TMP and TMPDIR",
            "env",
            "launch",
            "TEMP, TMP, TMPDIR=<profile>/tmp",
            "Gives each running copy its own temporary folder.",
            "docs/FREEBUFF.md (What Bufferx does) and src/launch.rs",
            "tested-local",
        ),
        hook(
            "state.main-state-file",
            "Main app state file",
            "state",
            "state",
            "~/.config/freebuff-desktop/state.json",
            "Reads project records to find folder locks; clears only accountId and apiHost for allowed projects, with a backup.",
            "src/lock.rs and docs/HANDOFF.md",
            "tested-local",
        ),
        hook(
            "state.profile-state-prefix",
            "Profile state prefix",
            "state",
            "state",
            "<profile>/state (app writes state.json and backups)",
            "Reads project locks and policy for one profile; never edits login data.",
            "src/store.rs, src/lock.rs and docs/HANDOFF.md",
            "tested-local",
        ),
        hook(
            "mobile.ios",
            "Official Freebuff iOS app",
            "mobile_app",
            "phone",
            "Official Freebuff app for iOS",
            "Links the human to the official app to follow or continue chats; Bufferx never automates it.",
            "https://github.com/CodebuffAI/freebuff README (mobile apps), recorded in docs/FREEBUFF.md",
            "documented-official",
        ),
        hook(
            "mobile.android",
            "Official Freebuff Android app",
            "mobile_app",
            "phone",
            "Official Freebuff app for Android",
            "Links the human to the official app to follow or continue chats; Bufferx never automates it.",
            "https://github.com/CodebuffAI/freebuff README (mobile apps), recorded in docs/FREEBUFF.md",
            "documented-official",
        ),
    ]
}

fn valid_date(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 10
        && b[4] == b'-'
        && b[7] == b'-'
        && b.iter()
            .enumerate()
            .all(|(i, c)| i == 4 || i == 7 || c.is_ascii_digit())
}

/// Check that every hook has a source, a date and a known kind.
pub fn validate_registry(hooks: &[Hook]) -> Result<(), String> {
    if hooks.is_empty() {
        return Err("hook registry is empty".into());
    }
    let mut seen = BTreeSet::new();
    for h in hooks {
        if h.id.trim().is_empty() {
            return Err("hook has no id".into());
        }
        if !seen.insert(h.id.clone()) {
            return Err(format!("duplicate hook id: {}", h.id));
        }
        if h.name.trim().is_empty()
            || h.value.trim().is_empty()
            || h.use_text.trim().is_empty()
            || h.feature.trim().is_empty()
        {
            return Err(format!("hook {} is missing a name, value, use or feature", h.id));
        }
        if !["flag", "env", "state", "mobile_app"].contains(&h.kind.as_str()) {
            return Err(format!("hook {} has unknown kind {}", h.id, h.kind));
        }
        if h.source.trim().is_empty() {
            return Err(format!("hook {} has no source", h.id));
        }
        if !["documented-official", "tested-local"].contains(&h.basis.as_str()) {
            return Err(format!("hook {} has unknown basis {}", h.id, h.basis));
        }
        if !valid_date(&h.checked) {
            return Err(format!("hook {} has no valid checked date", h.id));
        }
    }
    Ok(())
}

pub fn hooks_path() -> PathBuf {
    if let Ok(p) = std::env::var("FBX_HOOKS_FILE") {
        if !p.trim().is_empty() {
            return PathBuf::from(p);
        }
    }
    store::config_dir().join("hooks.json")
}

pub fn load() -> HooksState {
    load_from(&hooks_path()).unwrap_or_default()
}

pub fn load_from(path: &Path) -> Result<HooksState, String> {
    let text = match fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(HooksState::default()),
        Err(e) => return Err(format!("cannot read {}: {}", path.display(), e)),
    };
    let state: HooksState = serde_json::from_str(&text)
        .map_err(|e| format!("bad json in {}: {}", path.display(), e))?;
    if state.schema != 0 && state.schema > SCHEMA {
        return Err(format!(
            "hooks state {} uses schema {}; this build supports {}",
            path.display(),
            state.schema,
            SCHEMA
        ));
    }
    Ok(state)
}

pub fn save(state: &HooksState) -> Result<(), String> {
    save_to(&hooks_path(), state)
}

pub fn save_to(path: &Path, state: &HooksState) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).map_err(|e| format!("cannot create {}: {}", parent.display(), e))?;
        }
    }
    let mut copy = state.clone();
    copy.schema = SCHEMA;
    let text = serde_json::to_string_pretty(&copy).map_err(|e| e.to_string())?;
    fs::write(path, text).map_err(|e| format!("cannot write {}: {}", path.display(), e))
}

fn known_version(v: &str) -> bool {
    let v = v.trim();
    !v.is_empty() && !v.eq_ignore_ascii_case("unknown")
}

/// Read the current app folder metadata and optional version override.
pub fn app_fingerprint() -> AppFingerprint {
    let version = std::env::var("FREEBUFF_VERSION")
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| "unknown".into());
    match crate::launch::exe() {
        Ok(path) => {
            let meta = fs::metadata(&path).ok();
            let signature = match meta {
                Some(m) => {
                    let mtime = m
                        .modified()
                        .ok()
                        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                        .map(|d| d.as_secs())
                        .unwrap_or(0);
                    format!("{}:{}:{}", path.display(), m.len(), mtime)
                }
                None => format!("{}:missing", path.display()),
            };
            AppFingerprint {
                found: true,
                path: path.display().to_string(),
                version,
                signature,
            }
        }
        Err(_) => AppFingerprint {
            found: false,
            path: String::new(),
            version,
            signature: "missing".into(),
        },
    }
}

/// True when the installed app differs from the saved check.
pub fn update_detected(state: &HooksState, current: &AppFingerprint) -> bool {
    if !current.found || state.app_signature.trim().is_empty() {
        return false;
    }
    if state.app_signature != current.signature {
        return true;
    }
    known_version(&state.app_version)
        && known_version(&current.version)
        && state.app_version != current.version
}

fn today_string(now: u64) -> String {
    recap::date_string(now / 86_400)
}

fn record_check(state: &mut HooksState, hooks: &[Hook], current: &AppFingerprint, today: &str, now: u64) {
    state.schema = SCHEMA;
    state.app_version = current.version.clone();
    state.app_signature = current.signature.clone();
    state.rechecked_at = now;
    for h in hooks {
        state.checked.insert(h.id.clone(), today.to_string());
    }
}

/// Compare the app with the saved check. The first check records a baseline.
pub fn check_app(
    state: &mut HooksState,
    hooks: &[Hook],
    current: &AppFingerprint,
    now: u64,
) -> CheckOutcome {
    let today = today_string(now);
    if !current.found {
        return CheckOutcome {
            app_found: false,
            baseline_recorded: false,
            update_detected: false,
            message: "Freebuff app not found; set FREEBUFF_EXE. Hooks were not rechecked.".into(),
        };
    }
    if state.app_signature.trim().is_empty() && state.app_version.trim().is_empty() {
        record_check(state, hooks, current, &today, now);
        return CheckOutcome {
            app_found: true,
            baseline_recorded: true,
            update_detected: false,
            message: "Recorded the first app baseline. After a Freebuff update run `fbx hooks --check` again.".into(),
        };
    }
    if update_detected(state, current) {
        return CheckOutcome {
            app_found: true,
            baseline_recorded: false,
            update_detected: true,
            message: "Freebuff app changed since the last check. Recheck every hook, then run `fbx hooks --confirm`.".into(),
        };
    }
    CheckOutcome {
        app_found: true,
        baseline_recorded: false,
        update_detected: false,
        message: "Freebuff app matches the last check; no hook recheck is due.".into(),
    }
}

/// Record a fresh check after a human rechecked the hooks.
pub fn confirm_recheck(
    state: &mut HooksState,
    hooks: &[Hook],
    current: &AppFingerprint,
    now: u64,
) -> Result<(), String> {
    if !current.found {
        return Err("Freebuff app not found; set FREEBUFF_EXE before confirming the check".into());
    }
    let today = today_string(now);
    record_check(state, hooks, current, &today, now);
    Ok(())
}

pub fn disable(state: &mut HooksState, id: &str, reason: &str) -> Result<(), String> {
    let reason = reason.trim();
    if reason.is_empty() {
        return Err("--disable needs a non-empty --reason".into());
    }
    if !registry().iter().any(|h| h.id == id) {
        return Err(format!("unknown hook id: {}", id));
    }
    state.disabled.insert(id.to_string(), reason.to_string());
    Ok(())
}

pub fn enable(state: &mut HooksState, id: &str) -> Result<bool, String> {
    if !registry().iter().any(|h| h.id == id) {
        return Err(format!("unknown hook id: {}", id));
    }
    Ok(state.disabled.remove(id).is_some())
}

/// Features whose hook is disabled. Other features keep working.
pub fn disabled_features(state: &HooksState) -> Vec<String> {
    let hooks = registry();
    let mut out = BTreeSet::new();
    for id in state.disabled.keys() {
        if let Some(h) = hooks.iter().find(|h| h.id == *id) {
            out.insert(h.feature.clone());
        }
    }
    out.into_iter().collect()
}

pub fn feature_available(state: &HooksState, feature: &str) -> bool {
    !disabled_features(state).iter().any(|f| f == feature)
}

pub fn views(state: &HooksState) -> Vec<HookView> {
    registry()
        .into_iter()
        .map(|h| HookView {
            checked: state.checked.get(&h.id).cloned().unwrap_or(h.checked),
            disabled_reason: state.disabled.get(&h.id).cloned().unwrap_or_default(),
            id: h.id,
            name: h.name,
            kind: h.kind,
            feature: h.feature,
            value: h.value,
            use_text: h.use_text,
            source: h.source,
            basis: h.basis,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_file(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("fbx-hooks-{}-{}", std::process::id(), name));
        let _ = fs::create_dir_all(&dir);
        dir.join("hooks.json")
    }

    fn fp(sig: &str, ver: &str) -> AppFingerprint {
        AppFingerprint {
            found: true,
            path: "C:/Apps/Freebuff.exe".into(),
            version: ver.into(),
            signature: sig.into(),
        }
    }

    #[test]
    fn every_hook_has_a_source_and_a_date() {
        let hooks = registry();
        validate_registry(&hooks).unwrap();
        assert!(hooks.iter().any(|h| h.kind == "flag"));
        assert!(hooks.iter().any(|h| h.kind == "mobile_app"));
        assert!(hooks.iter().any(|h| h.kind == "state"));
        for h in &hooks {
            assert!(!h.source.trim().is_empty(), "{} has no source", h.id);
            assert_eq!(h.checked.len(), 10, "{} has no checked date", h.id);
            assert!(h.basis == "documented-official" || h.basis == "tested-local");
        }
    }

    #[test]
    fn bad_registry_entries_are_refused() {
        let mut hooks = registry();
        hooks[0].source.clear();
        assert!(validate_registry(&hooks).unwrap_err().contains("no source"));
        let mut hooks = registry();
        hooks[0].checked = "Dec 16".into();
        assert!(validate_registry(&hooks).unwrap_err().contains("checked date"));
        let mut hooks = registry();
        hooks[1].id = hooks[0].id.clone();
        assert!(validate_registry(&hooks).unwrap_err().contains("duplicate"));
    }

    #[test]
    fn first_check_records_baseline_and_an_app_update_triggers_recheck() {
        let hooks = registry();
        let mut state = HooksState::default();
        let now = 86_400 * 20_803; // 2026-12-16
        let out = check_app(&mut state, &hooks, &fp("sig-1", "1.0.0"), now);
        assert!(out.baseline_recorded);
        assert!(!out.update_detected);
        assert_eq!(state.app_signature, "sig-1");
        assert_eq!(state.app_version, "1.0.0");
        assert_eq!(state.checked.get("mobile.ios").map(String::as_str), Some("2026-12-16"));
        assert!(!update_detected(&state, &fp("sig-1", "1.0.0")));

        // Same install: no recheck.
        let out = check_app(&mut state, &hooks, &fp("sig-1", "1.0.0"), now);
        assert!(!out.update_detected);

        // App file changed: update detected, saved baseline stays until confirm.
        let out = check_app(&mut state, &hooks, &fp("sig-2", "1.0.0"), now + 60);
        assert!(out.update_detected);
        assert_eq!(state.app_signature, "sig-1");

        // Confirm records the new signature and today's check date.
        confirm_recheck(&mut state, &hooks, &fp("sig-2", "1.1.0"), now + 120).unwrap();
        assert_eq!(state.app_signature, "sig-2");
        assert_eq!(state.app_version, "1.1.0");
        assert_eq!(
            state.checked.get("flag.user-data-dir").map(String::as_str),
            Some("2026-12-16")
        );
        let out = check_app(&mut state, &hooks, &fp("sig-2", "1.1.0"), now + 180);
        assert!(!out.update_detected);
    }

    #[test]
    fn version_change_alone_triggers_recheck() {
        let hooks = registry();
        let mut state = HooksState::default();
        record_check(&mut state, &hooks, &fp("sig-1", "1.0.0"), "2026-12-16", 100);
        assert!(update_detected(&state, &fp("sig-1", "1.2.0")));
        assert!(!update_detected(&state, &fp("sig-1", "unknown")));
    }

    #[test]
    fn missing_app_is_not_claimed_as_checked() {
        let hooks = registry();
        let mut state = HooksState::default();
        let missing = AppFingerprint {
            found: false,
            path: String::new(),
            version: "unknown".into(),
            signature: "missing".into(),
        };
        let out = check_app(&mut state, &hooks, &missing, 100);
        assert!(!out.app_found);
        assert!(!out.baseline_recorded);
        assert!(state.app_signature.is_empty());
        assert!(confirm_recheck(&mut state, &hooks, &missing, 100).is_err());
    }

    #[test]
    fn disabling_a_hook_turns_off_only_its_feature() {
        let mut state = HooksState::default();
        disable(&mut state, "mobile.ios", "official app link changed").unwrap();
        assert!(state.disabled.contains_key("mobile.ios"));
        assert_eq!(disabled_features(&state), vec!["phone".to_string()]);
        assert!(!feature_available(&state, "phone"));
        assert!(feature_available(&state, "launch"));
        assert!(feature_available(&state, "state"));
        assert!(enable(&mut state, "mobile.ios").unwrap());
        assert!(feature_available(&state, "phone"));
        assert!(disable(&mut state, "state.main-state-file", "state format changed").is_ok());
        assert!(!feature_available(&state, "state"));
        assert!(feature_available(&state, "phone"));
        assert!(disable(&mut state, "no.such.hook", "x").is_err());
        assert!(disable(&mut state, "mobile.ios", "  ").is_err());
    }

    #[test]
    fn state_saves_and_loads_round_trip() {
        let path = temp_file("roundtrip");
        let mut state = HooksState::default();
        disable(&mut state, "env.temp-isolation", "temp folder failed").unwrap();
        state.checked.insert("mobile.ios".into(), "2026-12-16".into());
        save_to(&path, &state).unwrap();
        let loaded = load_from(&path).unwrap();
        assert_eq!(loaded.schema, SCHEMA);
        assert_eq!(loaded.disabled.get("env.temp-isolation").map(String::as_str), Some("temp folder failed"));
        assert_eq!(loaded.checked.get("mobile.ios").map(String::as_str), Some("2026-12-16"));
        // Missing file is an empty state, not an error.
        let empty = load_from(&path.with_file_name("missing.json")).unwrap();
        assert_eq!(empty, HooksState::default());
        let _ = fs::remove_dir_all(path.parent().unwrap());
    }
}
