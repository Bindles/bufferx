//! Per-project policy store.
//!
//! Policy lives in `<project>/.freebuff/fbx-policy.json`. The file is the
//! source of truth; the registry is only a cache. A missing file is allowed.
//! An unreadable or invalid file is an error and blocks start (fail closed).

use crate::audit::{self, AuditKind, AuditResult};
use crate::store::{self, Profile};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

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

    /// Can this account open the project under this policy?
    ///
    /// `exclusive` names one account: only that account passes. A list with
    /// more than one different account fails closed, so nobody passes until
    /// the list is fixed. `shared` with an empty allow-list means every
    /// account; a non-empty list limits it to those accounts.
    pub fn allows(&self, account_id: &str) -> bool {
        let want = account_id.trim();
        if want.is_empty() {
            return false;
        }
        match self.policy {
            Kind::Exclusive => {
                !self.allowed_accounts.is_empty()
                    && self.allowed_accounts.iter().all(|a| a.trim() == want)
            }
            Kind::Shared => {
                self.allowed_accounts.is_empty()
                    || self.allowed_accounts.iter().any(|a| a.trim() == want)
            }
        }
    }
}

/// Default D1: a locked project is exclusive; a cleared project is shared.
///
/// A project is locked when its Freebuff state record keeps an account id or
/// an api host. With no policy file, that lock decides the policy.
pub fn is_locked(account_id: Option<&str>, api_host: Option<&str>) -> bool {
    let has = |v: Option<&str>| v.map(|s| !s.trim().is_empty()).unwrap_or(false);
    has(account_id) || has(api_host)
}

/// The default D1 policy for a project without a policy file.
///
/// Locked with an account id: exclusive for that account. Locked with only an
/// api host: exclusive with an empty allow-list, so no account passes until a
/// policy file names the owner. Cleared: shared with an empty allow-list,
/// which allows every account.
pub fn default_for_lock(account_id: Option<&str>, api_host: Option<&str>) -> Policy {
    if !is_locked(account_id, api_host) {
        return Policy::shared(Vec::new());
    }
    let account = account_id.map(str::trim).unwrap_or("");
    if account.is_empty() {
        Policy {
            project_id: None,
            policy: Kind::Exclusive,
            allowed_accounts: Vec::new(),
            updated_at: 0,
            updated_by: String::new(),
        }
    } else {
        Policy::exclusive(account)
    }
}

/// Effective policy for one project: the policy file wins; without a file,
/// the default D1 rule (locked = exclusive, cleared = shared) applies.
pub fn effective(
    file: Option<&Policy>,
    account_id: Option<&str>,
    api_host: Option<&str>,
) -> Policy {
    match file {
        Some(p) => p.clone(),
        None => default_for_lock(account_id, api_host),
    }
}

pub fn file_path(project: &str) -> PathBuf {
    Path::new(project).join(DIR_NAME).join(FILE_NAME)
}

/// Parse a policy kind name from the CLI.
pub fn parse_kind(raw: &str) -> Result<Kind, String> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "exclusive" | "lock" | "locked" => Ok(Kind::Exclusive),
        "shared" | "share" => Ok(Kind::Shared),
        other => Err(format!(
            "unknown policy kind: {} (use exclusive or shared)",
            other
        )),
    }
}

/// Split comma-separated account ids, trim blanks and drop duplicates.
pub fn parse_accounts(items: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for item in items {
        for part in item.split(',') {
            let a = part.trim();
            if !a.is_empty() && !out.iter().any(|x| x == a) {
                out.push(a.to_string());
            }
        }
    }
    out
}

pub fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Project id from `<project>/.freebuff/project-id`, when present.
pub fn marker_project_id(project: &str) -> Option<String> {
    let path = Path::new(project).join(DIR_NAME).join("project-id");
    fs::read_to_string(path)
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

/// Build the next policy record. Pure so the validation can be tested without
/// touching disk. An exclusive policy must name exactly one account; a shared
/// policy may have an empty allow-list (all accounts) or a list of accounts.
pub fn build_updated(
    existing: Option<&Policy>,
    marker_id: Option<String>,
    kind: Kind,
    allowed_accounts: &[String],
    actor: &str,
    now: u64,
) -> Result<Policy, String> {
    let accounts = parse_accounts(allowed_accounts);
    if kind == Kind::Exclusive && accounts.len() != 1 {
        return Err("exclusive policy needs exactly one account id".to_string());
    }
    let project_id = existing
        .and_then(|p| p.project_id.clone())
        .filter(|s| !s.trim().is_empty())
        .or(marker_id);
    let who = if actor.trim().is_empty() {
        "local"
    } else {
        actor.trim()
    };
    Ok(Policy {
        project_id,
        policy: kind,
        allowed_accounts: accounts,
        updated_at: now,
        updated_by: who.to_string(),
    })
}

/// Validate, save and audit a policy change for one project folder.
pub fn set_policy(
    project: &str,
    kind: Kind,
    allowed_accounts: &[String],
    actor: &str,
) -> Result<Policy, String> {
    let existing = load(project)?;
    let policy = build_updated(
        existing.as_ref(),
        marker_project_id(project),
        kind,
        allowed_accounts,
        actor,
        now_unix(),
    )?;
    save_audited(project, &policy, actor)?;
    Ok(policy)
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

/// Build the audit event for a policy change. Shared by the CLI, the panel
/// dialog and tests so the readable line always has the same shape.
pub fn policy_change_event(project: &str, policy: &Policy, actor: &str) -> audit::AuditEvent {
    let who = if actor.trim().is_empty() { "local" } else { actor.trim() };
    let mut ev = audit::local(
        AuditKind::PolicyChange,
        who,
        AuditResult::Ok,
        &format!(
            "{} policy for {} ({} allowed account(s))",
            policy.policy.as_str(),
            project,
            policy.allowed_accounts.len()
        ),
    );
    ev.project_id = policy
        .project_id
        .clone()
        .filter(|s| !s.trim().is_empty())
        .or_else(|| Some(Path::new(project).file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| project.to_string())));
    ev
}

/// Save the policy file and write an audit line for the change.
pub fn save_audited(project: &str, policy: &Policy, actor: &str) -> Result<PathBuf, String> {
    let path = save(project, policy)?;
    audit::record(&policy_change_event(project, policy, actor));
    Ok(path)
}

/// The fix options every blocked start must name (FR-R8).
pub const FIX_OPTIONS: &str =
    "Fix: add account, change policy (.freebuff/fbx-policy.json), or move PC.";

/// Check every project in the profile's Freebuff state before start.
/// Missing policy files are fine (D1 applies). An unreadable or invalid file
/// blocks start. A policy that does not allow the profile's account blocks
/// start with a message that names the fix options (add account, change
/// policy, or move PC).
pub fn check_profile_start(profile: &Profile) -> Result<(), String> {
    check_profile_state(&store::state_file(&profile.id))
}

pub fn check_profile_state(state_path: &Path) -> Result<(), String> {
    let text = match fs::read_to_string(state_path) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => {
            return Err(format!(
                "blocked: cannot read profile state {}: {}. {}",
                state_path.display(),
                e,
                FIX_OPTIONS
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
    let accounts = state_accounts(projects);
    let mut errors: Vec<String> = Vec::new();
    let mut denied: Vec<String> = Vec::new();
    for (key, rec) in projects {
        let name = rec
            .get("name")
            .and_then(|x| x.as_str())
            .map(str::trim)
            .unwrap_or("");
        let label = if name.is_empty() { key.as_str() } else { name };
        let account = rec
            .get("accountId")
            .and_then(|x| x.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let api_host = rec
            .get("apiHost")
            .and_then(|x| x.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty());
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
            match load(&path) {
                Err(e) => {
                    if !errors.contains(&e) {
                        errors.push(e);
                    }
                }
                Ok(file) => {
                    let pol = effective(file.as_ref(), account, api_host);
                    let candidate = account.or_else(|| accounts.first().map(|s| s.as_str()));
                    let allowed = match candidate {
                        Some(a) if !a.is_empty() => pol.allows(a),
                        // No account in state yet: a cleared record stays open
                        // so a first sign-in can create the account; a host-only
                        // lock has no owner and fails closed unless the policy
                        // file opens it as shared with an empty allow-list.
                        _ => api_host.is_none()
                            || (pol.policy == Kind::Shared && pol.allowed_accounts.is_empty()),
                    };
                    if !allowed {
                        let who = candidate.unwrap_or("(no account yet)");
                        let line = format!(
                            "project \"{}\" policy {} does not allow account {}",
                            label,
                            pol.policy.as_str(),
                            who
                        );
                        if !denied.contains(&line) {
                            denied.push(line);
                        }
                    }
                }
            }
        }
    }
    if !errors.is_empty() {
        return Err(format!(
            "blocked: unreadable policy file: {}. Repair or remove .freebuff/fbx-policy.json before start. {}",
            errors.join("; "),
            FIX_OPTIONS
        ));
    }
    if !denied.is_empty() {
        return Err(format!("blocked: {}. {}", denied.join("; "), FIX_OPTIONS));
    }
    Ok(())
}

fn state_accounts(projects: &serde_json::Map<String, serde_json::Value>) -> Vec<String> {
    let mut accounts: Vec<String> = Vec::new();
    for rec in projects.values() {
        if let Some(a) = rec.get("accountId").and_then(|x| x.as_str()) {
            let a = a.trim();
            if !a.is_empty() && !accounts.iter().any(|x| x == a) {
                accounts.push(a.to_string());
            }
        }
    }
    accounts
}

fn record_account_and_host(rec: &serde_json::Value) -> (Option<&str>, Option<&str>) {
    let account = rec
        .get("accountId")
        .and_then(|x| x.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let api_host = rec
        .get("apiHost")
        .and_then(|x| x.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty());
    (account, api_host)
}

fn record_paths(key: &str, rec: &serde_json::Value) -> Vec<String> {
    let mut paths = vec![key.to_string()];
    if let Some(sources) = rec.get("sources").and_then(|x| x.as_array()) {
        for source in sources {
            if let Some(path) = source.get("localPath").and_then(|x| x.as_str()) {
                if !paths.iter().any(|p| p == path) {
                    paths.push(path.to_string());
                }
            }
        }
    }
    paths
}

fn policy_allows_record(pol: &Policy, candidate: Option<&str>, api_host: Option<&str>) -> bool {
    match candidate {
        Some(a) if !a.is_empty() => pol.allows(a),
        _ => api_host.is_none() || (pol.policy == Kind::Shared && pol.allowed_accounts.is_empty()),
    }
}

/// Paths of state projects whose effective policy allows this profile.
/// Start and `fbx unlock <profile>` unlock only these folders; a blocked
/// project keeps its lock. An unreadable state or policy file adds no paths.
pub fn allowed_unlock_paths(state_path: &Path) -> Vec<String> {
    let text = match fs::read_to_string(state_path) {
        Ok(t) => t,
        Err(_) => return Vec::new(),
    };
    let v: serde_json::Value = match serde_json::from_str(&text) {
        Ok(v) => v,
        Err(_) => return Vec::new(),
    };
    let Some(projects) = v.get("projects").and_then(|x| x.as_object()) else {
        return Vec::new();
    };
    let accounts = state_accounts(projects);
    let mut out: Vec<String> = Vec::new();
    for (key, rec) in projects {
        let (account, api_host) = record_account_and_host(rec);
        let candidate = account.or_else(|| accounts.first().map(|s| s.as_str()));
        let paths = record_paths(key, rec);
        let mut allowed = true;
        for path in &paths {
            match load(path) {
                Err(_) => {
                    allowed = false;
                    break;
                }
                Ok(file) => {
                    let pol = effective(file.as_ref(), account, api_host);
                    if !policy_allows_record(&pol, candidate, api_host) {
                        allowed = false;
                        break;
                    }
                }
            }
        }
        if allowed {
            for path in paths {
                if !out.iter().any(|p| p == &path) {
                    out.push(path);
                }
            }
        }
    }
    out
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
    fn locked_means_exclusive_and_cleared_means_shared() {
        let locked = default_for_lock(Some("acct-a"), None);
        assert_eq!(locked.policy, Kind::Exclusive);
        assert_eq!(locked.allowed_accounts, vec!["acct-a".to_string()]);
        assert!(locked.allows("acct-a"));
        assert!(!locked.allows("acct-b"));

        let locked_host = default_for_lock(Some("acct-a"), Some("https://api.freebuff.com"));
        assert_eq!(locked_host.policy, Kind::Exclusive);

        let host_only = default_for_lock(None, Some("https://api.freebuff.com"));
        assert_eq!(host_only.policy, Kind::Exclusive);
        assert!(!host_only.allows("acct-a"));

        let cleared = default_for_lock(None, None);
        assert_eq!(cleared.policy, Kind::Shared);
        assert!(cleared.allowed_accounts.is_empty());
        assert!(cleared.allows("acct-a"));
        assert!(cleared.allows("acct-b"));

        // Blank fields are the same as a cleared lock.
        let blank = default_for_lock(Some("  "), Some(""));
        assert_eq!(blank.policy, Kind::Shared);
        assert!(!is_locked(Some(""), Some(" ")));
    }

    #[test]
    fn policy_file_wins_over_lock_default() {
        let file = Policy::shared(vec!["acct-b".to_string()]);
        let pol = effective(Some(&file), Some("acct-a"), None);
        assert_eq!(pol.policy, Kind::Shared);
        assert!(pol.allows("acct-b"));
        assert!(!pol.allows("acct-a"));

        let file = Policy::exclusive("acct-a");
        let pol = effective(Some(&file), None, None);
        assert_eq!(pol.policy, Kind::Exclusive);
        assert!(pol.allows("acct-a"));
        assert!(!pol.allows("acct-b"));

        let pol = effective(None, Some("acct-a"), None);
        assert_eq!(pol.policy, Kind::Exclusive);
        assert!(pol.allows("acct-a"));

        let pol = effective(None, None, None);
        assert_eq!(pol.policy, Kind::Shared);
        assert!(pol.allows("acct-a"));
    }

    #[test]
    fn allow_list_rules_fail_closed() {
        let exclusive = Policy::exclusive("acct-a");
        assert!(exclusive.allows("acct-a"));
        assert!(!exclusive.allows("acct-b"));
        assert!(!exclusive.allows(""));

        // Exclusive with two different accounts blocks everyone.
        let broken = Policy {
            project_id: None,
            policy: Kind::Exclusive,
            allowed_accounts: vec!["acct-a".to_string(), "acct-b".to_string()],
            updated_at: 0,
            updated_by: String::new(),
        };
        assert!(!broken.allows("acct-a"));
        assert!(!broken.allows("acct-b"));

        let empty_exclusive = Policy {
            allowed_accounts: vec![],
            ..exclusive
        };
        assert!(!empty_exclusive.allows("acct-a"));

        let shared_some = Policy::shared(vec!["acct-a".to_string()]);
        assert!(shared_some.allows("acct-a"));
        assert!(!shared_some.allows("acct-b"));

        let shared_all = Policy::shared(vec![]);
        assert!(shared_all.allows("acct-a"));
        assert!(shared_all.allows("acct-b"));
        assert!(!shared_all.allows(" "));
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
        assert!(err.contains("add account"));
        assert!(err.contains("change policy"));
        assert!(err.contains("move PC"));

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

    #[test]
    fn blocked_policy_names_add_account_change_policy_or_move_pc() {
        let dir = temp_dir("blocked-fix");
        let project = dir.join("project");
        fs::create_dir_all(&project).unwrap();
        let project_text = project.to_string_lossy().to_string();
        save(&project_text, &Policy::exclusive("acct-a")).unwrap();
        let state = dir.join("state");
        fs::write(
            &state,
            json!({
                "projects": {
                    &project_text: {
                        "name": "Project",
                        "accountId": "acct-b",
                        "sources": [{"localPath": project_text}]
                    }
                }
            })
            .to_string(),
        )
        .unwrap();

        let err = check_profile_state(&state).unwrap_err();
        assert!(err.starts_with("blocked:"));
        assert!(err.contains("Project"));
        assert!(err.contains("acct-b"));
        assert!(err.contains("add account"));
        assert!(err.contains("change policy"));
        assert!(err.contains("move PC"));

        // Changing the policy to allow the profile's account lets start pass.
        save(&project_text, &Policy::shared(vec!["acct-b".to_string()])).unwrap();
        assert!(check_profile_state(&state).is_ok());

        // A shared policy with an allow-list still blocks another account.
        save(&project_text, &Policy::shared(vec!["acct-a".to_string()])).unwrap();
        let err = check_profile_state(&state).unwrap_err();
        assert!(err.contains("change policy"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn cleared_project_allows_start_and_host_only_lock_blocks_with_fix() {
        let dir = temp_dir("cleared-host");
        let project = dir.join("project");
        fs::create_dir_all(&project).unwrap();
        let project_text = project.to_string_lossy().to_string();
        let state = dir.join("cleared");
        fs::write(
            &state,
            json!({
                "projects": {
                    &project_text: {
                        "name": "Cleared",
                        "sources": [{"localPath": project_text}]
                    }
                }
            })
            .to_string(),
        )
        .unwrap();
        assert!(check_profile_state(&state).is_ok());

        // A lock with only an API host has no account owner, so nobody passes
        // until a policy file names one (default D1).
        let host_state = dir.join("host-only");
        fs::write(
            &host_state,
            json!({
                "projects": {
                    &project_text: {
                        "name": "Host only",
                        "apiHost": "https://api.freebuff.com",
                        "sources": [{"localPath": project_text}]
                    }
                }
            })
            .to_string(),
        )
        .unwrap();
        let err = check_profile_state(&host_state).unwrap_err();
        assert!(err.contains("no account yet"));
        assert!(err.contains("add account"));
        assert!(err.contains("change policy"));
        assert!(err.contains("move PC"));

        // A policy file that opens the project as shared lets start pass.
        save(&project_text, &Policy::shared(Vec::new())).unwrap();
        assert!(check_profile_state(&host_state).is_ok());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn scoped_unlock_keeps_blocked_project_lock() {
        let dir = temp_dir("scoped-unlock");
        let allowed = dir.join("allowed");
        let blocked = dir.join("blocked");
        fs::create_dir_all(&allowed).unwrap();
        fs::create_dir_all(&blocked).unwrap();
        let allowed_text = allowed.to_string_lossy().to_string();
        let blocked_text = blocked.to_string_lossy().to_string();
        save(&allowed_text, &Policy::exclusive("acct-a")).unwrap();
        save(&blocked_text, &Policy::exclusive("acct-a")).unwrap();
        let state_file = dir.join("state");
        fs::write(
            &state_file,
            json!({
                "projects": {
                    &allowed_text: {
                        "name": "Allowed",
                        "accountId": "acct-a",
                        "apiHost": "https://api.freebuff.com",
                        "sources": [{"localPath": allowed_text}]
                    },
                    &blocked_text: {
                        "name": "Blocked",
                        "accountId": "acct-b",
                        "apiHost": "https://api.freebuff.com",
                        "sources": [{"localPath": blocked_text}]
                    }
                }
            })
            .to_string(),
        )
        .unwrap();

        let paths = allowed_unlock_paths(&state_file);
        assert!(paths.iter().any(|p| p == &allowed_text));
        assert!(!paths.iter().any(|p| p == &blocked_text));

        let rep = crate::lock::unlock_state_file(&state_file, Some(&paths)).unwrap();
        assert!(rep.wrote);
        let after: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(&state_file).unwrap()).unwrap();
        let a = after["projects"].get(&allowed_text).unwrap();
        assert!(a.get("accountId").is_none());
        assert!(a.get("apiHost").is_none());
        let b = after["projects"].get(&blocked_text).unwrap();
        assert_eq!(b["accountId"], "acct-b");
        assert_eq!(b["apiHost"], "https://api.freebuff.com");
        assert!(check_profile_state(&state_file).is_err());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn parse_kind_and_accounts_for_cli() {
        assert_eq!(parse_kind("exclusive").unwrap(), Kind::Exclusive);
        assert_eq!(parse_kind(" SHARED ").unwrap(), Kind::Shared);
        assert!(parse_kind("sometimes").is_err());

        let got = parse_accounts(&[
            "acct-a, acct-b".to_string(),
            " acct-a ".to_string(),
            ",,".to_string(),
            "acct-c".to_string(),
        ]);
        assert_eq!(got, vec!["acct-a", "acct-b", "acct-c"]);
    }

    #[test]
    fn build_updated_validates_and_sets_fields() {
        let earlier = Policy::exclusive("acct-old");
        let marker = Some("proj-1".to_string());

        let err = build_updated(
            None,
            marker.clone(),
            Kind::Exclusive,
            &["acct-a".to_string(), "acct-b".to_string()],
            "tester",
            100,
        )
        .unwrap_err();
        assert!(err.contains("exactly one account"));
        let err = build_updated(None, None, Kind::Exclusive, &[], "tester", 100).unwrap_err();
        assert!(err.contains("exactly one account"));

        let locked = build_updated(
            Some(&earlier),
            marker.clone(),
            Kind::Exclusive,
            &[" acct-a ".to_string()],
            "tester",
            100,
        )
        .unwrap();
        assert_eq!(locked.policy, Kind::Exclusive);
        assert_eq!(locked.allowed_accounts, vec!["acct-a".to_string()]);
        assert_eq!(locked.project_id.as_deref(), Some("proj-1"));
        assert_eq!(locked.updated_at, 100);
        assert_eq!(locked.updated_by, "tester");
        assert!(locked.allows("acct-a"));
        assert!(!locked.allows("acct-b"));

        let shared = build_updated(
            None,
            marker,
            Kind::Shared,
            &["acct-a,acct-b".to_string(), "acct-a".to_string()],
            "tester",
            200,
        )
        .unwrap();
        assert_eq!(shared.policy, Kind::Shared);
        assert_eq!(
            shared.allowed_accounts,
            vec!["acct-a".to_string(), "acct-b".to_string()]
        );
        assert_eq!(shared.project_id.as_deref(), Some("proj-1"));
        assert!(shared.allows("acct-b"));
        assert!(!shared.allows("acct-c"));

        let all = build_updated(None, None, Kind::Shared, &[], "", 300).unwrap();
        assert!(all.allowed_accounts.is_empty());
        assert_eq!(all.updated_by, "local");
        assert!(all.allows("acct-a"));
    }

    #[test]
    fn policy_dialog_toggle_account_saves_and_makes_readable_audit_line() {
        let dir = temp_dir("policy-dialog");
        let project = dir.join("project");
        fs::create_dir_all(&project).unwrap();
        let project_text = project.to_string_lossy().to_string();

        // Start exclusive for acct-a, then toggle to shared for acct-b in one change.
        save(&project_text, &Policy::exclusive("acct-a")).unwrap();
        let existing = load(&project_text).unwrap();
        let next = build_updated(
            existing.as_ref(),
            marker_project_id(&project_text),
            Kind::Shared,
            &["acct-b".to_string()],
            "panel",
            1_797_000_000,
        )
        .unwrap();
        save_audited(&project_text, &next, "panel").unwrap();

        let saved = load(&project_text).unwrap().unwrap();
        assert_eq!(saved.policy, Kind::Shared);
        assert_eq!(saved.allowed_accounts, vec!["acct-b".to_string()]);
        assert_eq!(saved.updated_by, "panel");
        assert!(saved.allows("acct-b"));
        assert!(!saved.allows("acct-a"));

        // The same event shape is written to a readable audit log.
        let ev = policy_change_event(&project_text, &saved, "panel");
        let audit_path = dir.join("audit.jsonl");
        audit::append_to(&audit_path, &ev, 1_000_000, 3).unwrap();
        let events = audit::load_from(&audit_path);
        assert_eq!(events.len(), 1);
        let line = audit::readable_line(&events[0]);
        assert!(line.contains("policy change"));
        assert!(line.contains("who=panel"));
        assert!(line.contains("shared policy for"));
        assert!(line.contains("1 allowed account(s)"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn set_policy_rejects_bad_exclusive_without_writing() {
        let dir = temp_dir("set-bad");
        let project = dir.to_string_lossy().to_string();
        let err = set_policy(&project, Kind::Exclusive, &[], "tester").unwrap_err();
        assert!(err.contains("exactly one account"));
        assert!(!file_path(&project).exists());
        let _ = fs::remove_dir_all(&dir);
    }
}
