//! Fixture checks for project policy (T025).
//!
//! Each case uses the same profile state fixture (account `acct-b`) and a
//! policy fixture written into the project folder. The three cases are:
//! exclusive blocks, shared opens, and a policy change unlocks.

use fbx::policy::{self, Policy};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

static NEXT_CASE: AtomicUsize = AtomicUsize::new(1);

fn fixture_text(name: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
        .join("policy")
        .join(name);
    fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("cannot read fixture {}: {}", path.display(), e))
}

fn fixture_policy(name: &str) -> Policy {
    let text = fixture_text(name);
    serde_json::from_str(&text)
        .unwrap_or_else(|e| panic!("fixture {} is not a Policy: {}", name, e))
}

fn escape_json_path(path: &str) -> String {
    path.replace('\\', "\\\\").replace('"', "\\\"")
}

struct FixtureCase {
    dir: PathBuf,
    project: PathBuf,
    state: PathBuf,
}

impl FixtureCase {
    fn new(name: &str) -> Self {
        let n = NEXT_CASE.fetch_add(1, Ordering::SeqCst);
        let dir = std::env::temp_dir().join(format!(
            "fbx-policy-fixture-{}-{}-{}",
            std::process::id(),
            n,
            name
        ));
        let _ = fs::remove_dir_all(&dir);
        let project = dir.join("project");
        fs::create_dir_all(project.join(".freebuff")).unwrap();
        let project_text = project.to_string_lossy().to_string();
        let state = dir.join("state.json");
        let state_text = fixture_text("state.json")
            .replace("__PROJECT__", &escape_json_path(&project_text));
        fs::write(&state, state_text).unwrap();
        Self {
            dir,
            project,
            state,
        }
    }

    fn project_text(&self) -> String {
        self.project.to_string_lossy().to_string()
    }

    fn write_policy(&self, policy: &Policy) {
        policy::save(&self.project_text(), policy).unwrap();
    }
}

impl Drop for FixtureCase {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

#[test]
fn exclusive_policy_blocks_disallowed_account() {
    let case = FixtureCase::new("exclusive-blocks");
    case.write_policy(&fixture_policy("exclusive.json"));

    let err = policy::check_profile_state(&case.state).unwrap_err();
    assert!(err.starts_with("blocked:"), "unexpected error: {}", err);
    assert!(err.contains("Fixture Project"), "unexpected error: {}", err);
    assert!(err.contains("acct-b"), "unexpected error: {}", err);
    assert!(err.contains("change policy"), "unexpected error: {}", err);
}

#[test]
fn shared_policy_opens_for_allowed_account() {
    let case = FixtureCase::new("shared-opens");
    case.write_policy(&fixture_policy("shared.json"));

    assert!(
        policy::check_profile_state(&case.state).is_ok(),
        "shared policy for acct-b must open the fixture project"
    );
}

#[test]
fn policy_change_unlocks_start() {
    let case = FixtureCase::new("policy-change");
    case.write_policy(&fixture_policy("exclusive.json"));
    assert!(
        policy::check_profile_state(&case.state).is_err(),
        "exclusive policy for acct-a must block acct-b first"
    );

    // Change the project policy to the shared fixture that allows acct-b.
    case.write_policy(&fixture_policy("shared.json"));
    assert!(
        policy::check_profile_state(&case.state).is_ok(),
        "the policy change must unlock start for acct-b"
    );

    let unlocked = policy::allowed_unlock_paths(&case.state);
    assert!(
        unlocked.iter().any(|p| p == &case.project_text()),
        "the allowed folder must be available to scoped unlock"
    );
}
