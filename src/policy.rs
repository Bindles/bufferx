//! Per-project policy store.
//!
//! Policy lives in `<project>/.freebuff/fbx-policy.json`. The file is the
//! source of truth; the registry is only a cache. A missing file is allowed.
//! An unreadable or invalid file is an error and blocks start (fail closed).

use crate::store::{self, Profile};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

pub const DIR_NAME: &str = ".freebuff";
pub const FILE_NAME: &str = "fbx-policy.json";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Exclusive,
    Shared,
}

impl Kind {
    pub fn as_str(self) -> &'static str {
        match self {
            Kind::Exclusive => "exclusive",
            Kind::Shared => "shared",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Policy {
    #[serde(default, alias = "projectId", skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    pub policy: Kind,
    #[serde(default, alias = "accounts", alias = "allowedAccounts")]
    pub allowed_accounts: Vec<String>,
    #[serde(default, alias = "updatedAt")]
    pub updated_at: u64,
    #[serde(default, alias = "updatedBy")]
    pub updated_by: String,
}

impl Policy {
    pub fn exclusive(account_id: &str) -> Self {
        Self {
            project_id: None,
            policy: Kind::Exclusive,
            allowed_accounts: vec![account_id.to_string()],
            updated_at: 0,
            updated_by: String::new(),
        }
    }

    pub fn shared(allowed_accounts: Vec<String>) -> Self {
        Self {
            project_id: None,
            policy: Kind::Shared,
            allowed_accounts,
            updated_at: 0,
            updated_by: String::new(),
        }
    }
}

pub fn file_path(project: &str) -> PathBuf {
    Path::new(project).join(DIR_NAME).join(FILE_NAME)
}

/// Read the policy file for a project. `Ok(None)` means no policy file yet.
/// Every other read or parse failure is an error: callers must not guess.
pub fn load(project: &str) -> Result<Option<Policy>, String> {
    read_file(&file_path(project))
}

pub fn read_file(path: &Path) -> Result<Option<Policy>, String> {
    let text = match fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(format!("cannot read {}: {}", path.display(), e)),
    };
    let policy: Policy = serde_json::from_str(&text)
        .map_err(|e| format!("invalid policy file {}: {}", path.display(), e))?;
    Ok(Some(policy))
}

/// Write the policy file. Creates `.freebuff` when needed and returns its path.
pub fn save(project: &str, policy: &Policy) -> Result<PathBuf, String> {
    let path = file_path(project);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("cannot create {}: {}", parent.display(), e))?;
    }
    let text = serde_json::to_string_pretty(policy).map_err(|e| e.to_string())?;
    fs::write(&path, text).map_err(|e| format!("cannot write {}: {}", path.display(), e))?;
    Ok(path)
}

/// Check every policy file referenced by the profile's Freebuff state.
/// Missing policy files are fine. An unreadable or invalid one blocks start.
pub fn check_profile_start(profile: &Profile) -> Result<(), String> {
    check_profile_state(&store::state_file(&profile.id))
}

pub fn check_profile_state(state_path: &Path) -> Result<(), String> {
    let text = match fs::read_to_string(state_path) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => {
            return Err(format!(
                "blocked: cannot read profile state {}: {}",
                state_path.display(),
                e
            ))
        }
    };
    let v: serde_json::Value = match serde_json::from_str(&text) {
        Ok(v) => v,
        // The launch path reports a bad state file itself. Do not invent a
        // policy error for a file we cannot inspect.
        Err(_) => return Ok(()),
    };
    let Some(projects) = v.get("projects").and_then(|x| x.as_object()) else {
        return Ok(());
    };
    let mut errors: Vec<String> = Vec::new();
    for (key, rec) in projects {
        let mut paths = vec![key.clone()];
        if let Some(sources) = rec.get("sources").and_then(|x| x.as_array()) {
            for source in sources {
                if let Some(path) = source.get("localPath").and_then(|x| x.as_str()) {
                    if !paths.iter().any(|p| p == path) {
                        paths.push(path.to_string());
                    }
                }
            }
        }
        for path in paths {
            if let Err(e) = load(&path) {
                if !errors.contains(&e) {
                    errors.push(e);
                }
            }
        }
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "blocked: unreadable policy file: {}. Repair or remove .freebuff/fbx-policy.json before start.",
            errors.join("; ")
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "fbx-policy-test-{}-{}",
            std::process::id(),
            name
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn policy_round_trips() {
        let dir = temp_dir("roundtrip");
        let project = dir.to_string_lossy().to_string();
        let policy = Policy {
            project_id: Some("project-1".to_string()),
            policy: Kind::Shared,
            allowed_accounts: vec!["acct-a".to_string(), "acct-b".to_string()],
            updated_at: 1_797_000_000,
            updated_by: "local-1".to_string(),
        };
        let path = save(&project, &policy).unwrap();
        assert_eq!(path, file_path(&project));
        assert_eq!(load(&project).unwrap(), Some(policy.clone()));
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("\"allowed_accounts\""));
        assert!(text.contains("\"acct-a\""));

        let exclusive = Policy::exclusive("acct-c");
        save(&project, &exclusive).unwrap();
        assert_eq!(load(&project).unwrap(), Some(exclusive));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn policy_accepts_old_field_names() {
        let dir = temp_dir("aliases");
        let project = dir.to_string_lossy().to_string();
        save(
            &project,
            &Policy {
                project_id: None,
                policy: Kind::Exclusive,
                allowed_accounts: vec![],
                updated_at: 0,
                updated_by: String::new(),
            },
        )
        .unwrap();
        let path = file_path(&project);
        fs::write(
            &path,
            json!({
                "projectId": "old-id",
                "policy": "exclusive",
                "accounts": ["acct-a"],
                "updatedAt": 42,
                "updatedBy": "import"
            })
            .to_string(),
        )
        .unwrap();
        let loaded = load(&project).unwrap().unwrap();
        assert_eq!(loaded.project_id.as_deref(), Some("old-id"));
        assert_eq!(loaded.allowed_accounts, vec!["acct-a".to_string()]);
        assert_eq!(loaded.updated_at, 42);
        assert_eq!(loaded.updated_by, "import");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn unreadable_or_invalid_policy_is_error() {
        let dir = temp_dir("bad");
        let project = dir.to_string_lossy().to_string();
        fs::create_dir_all(dir.join(DIR_NAME)).unwrap();
        let path = file_path(&project);
        fs::write(&path, "{not json").unwrap();
        let err = load(&project).unwrap_err();
        assert!(err.contains("invalid policy file"));
        fs::write(&path, json!({"policy": "sometimes"}).to_string()).unwrap();
        assert!(load(&project).is_err());
        assert!(load(&dir.join("missing").to_string_lossy()).unwrap().is_none());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn unreadable_policy_blocks_start() {
        let dir = temp_dir("block-start");
        let project = dir.join("project");
        fs::create_dir_all(project.join(DIR_NAME)).unwrap();
        fs::write(
            project.join(DIR_NAME).join(FILE_NAME),
            "{broken",
        )
        .unwrap();
        let state = dir.join("state");
        let project_text = project.to_string_lossy().to_string();
        fs::write(
            &state,
            json!({
                "projects": {
                    &project_text: { "name": "Project", "sources": [{"localPath": project_text}] }
                }
            })
            .to_string(),
        )
        .unwrap();
        let err = check_profile_state(&state).unwrap_err();
        assert!(err.contains("blocked: unreadable policy file"));
        assert!(err.contains(FILE_NAME));

        // A valid policy file lets the same state pass.
        save(
            &project_text,
            &Policy::exclusive("acct-a"),
        )
        .unwrap();
        assert!(check_profile_state(&state).is_ok());

        // No policy file is allowed.
        fs::remove_file(project.join(DIR_NAME).join(FILE_NAME)).unwrap();
        assert!(check_profile_state(&state).is_ok());
        let _ = fs::remove_dir_all(&dir);
    }
}
