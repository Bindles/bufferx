//! Task objects: project, account, action, suggested PC and a human note.
//!
//! A task is created by a human and started by a human. It is visible before
//! start. Creating a task asks the Where engine for the best PC first; it never
//! moves files, starts Freebuff or stores/submits prompt text. Bufferx only
//! records the task and the human's start command.

use crate::discover::{Discovery, ProjectInfo};
use crate::jobs::CoordState;
use crate::needs;
use crate::policy;
use crate::store;
use crate::where_engine::{self, Decision};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};

pub const SCHEMA: u32 = 1;
pub const MAX_NOTE_CHARS: usize = 500;
pub const MAX_ACCOUNT_CHARS: usize = 120;
pub const MAX_TASKS: usize = 200;
pub const STATES: [&str; 3] = ["created", "started", "cancelled"];

/// One human-created task. It holds no prompt text.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Task {
    pub id: String,
    pub project: String,
    #[serde(default)]
    pub project_path: String,
    #[serde(default)]
    pub project_id: String,
    pub account: String,
    pub action: String,
    #[serde(default)]
    pub note: String,
    /// created, started or cancelled
    pub state: String,
    #[serde(default)]
    pub suggested_pc: Option<String>,
    #[serde(default)]
    pub suggested_pc_name: Option<String>,
    #[serde(default)]
    pub suggested_reasons: Vec<String>,
    #[serde(default)]
    pub suggested_missing: Vec<String>,
    #[serde(default)]
    pub suggested_next: Vec<String>,
    #[serde(default)]
    pub created_by: String,
    #[serde(default)]
    pub created: u64,
    #[serde(default)]
    pub started_by: Option<String>,
    #[serde(default)]
    pub started: Option<u64>,
    #[serde(default)]
    pub cancelled: Option<u64>,
    #[serde(default)]
    pub chosen_pc: Option<String>,
    #[serde(default)]
    pub chosen_pc_name: Option<String>,
    #[serde(default)]
    pub job_id: Option<String>,
    #[serde(default)]
    pub log_link: Option<String>,
    /// Router outcome: suggested, transfer, waiting or no_match (empty on old tasks).
    #[serde(default)]
    pub route_outcome: String,
    #[serde(default)]
    pub waiting: Option<crate::router::WaitingEntry>,
    #[serde(default)]
    pub transfer_offer: Option<crate::router::TransferOffer>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct TaskStore {
    #[serde(default)]
    pub schema: u32,
    #[serde(default)]
    pub next_task: u64,
    #[serde(default)]
    pub tasks: Vec<Task>,
}

/// Input for one new task. There is no prompt or command field on purpose.
#[derive(Clone, Debug, Default)]
pub struct CreateInput {
    pub project: String,
    pub account: String,
    pub action: String,
    pub note: String,
}

/// Task store path. Override with `FBX_TASKS`.
pub fn tasks_path() -> PathBuf {
    if let Ok(p) = std::env::var("FBX_TASKS") {
        if !p.trim().is_empty() {
            return PathBuf::from(p);
        }
    }
    store::config_dir().join("tasks.json")
}

fn id_number(id: &str) -> u64 {
    id.trim()
        .trim_start_matches("TK")
        .parse::<u64>()
        .unwrap_or(0)
}

/// Read a task store from one file. Bad JSON gives an empty store.
pub fn load_from(path: &Path) -> TaskStore {
    let mut st: TaskStore = fs::read_to_string(path)
        .ok()
        .and_then(|t| serde_json::from_str::<TaskStore>(&t).ok())
        .unwrap_or_default();
    st.schema = SCHEMA;
    st.tasks.retain(|t| !t.id.trim().is_empty());
    let max_id = st.tasks.iter().map(|t| id_number(&t.id)).max().unwrap_or(0);
    if st.next_task <= max_id {
        st.next_task = max_id + 1;
    }
    if st.next_task == 0 {
        st.next_task = 1;
    }
    st
}

pub fn load_store() -> TaskStore {
    load_from(&tasks_path())
}

pub fn load_all() -> Vec<Task> {
    load_store().tasks
}

/// Write a task store to one file with a temp file and rename.
pub fn save_to(path: &Path, st: &TaskStore) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("cannot create {}: {}", parent.display(), e))?;
        }
    }
    let text = serde_json::to_string_pretty(st)
        .map_err(|e| format!("cannot format task store: {}", e))?;
    let tmp = path.with_extension(format!("json.tmp{}", std::process::id()));
    fs::write(&tmp, &text).map_err(|e| format!("cannot write {}: {}", tmp.display(), e))?;
    if fs::rename(&tmp, path).is_err() {
        let _ = fs::remove_file(path);
        fs::rename(&tmp, path).map_err(|e| format!("cannot write {}: {}", path.display(), e))?;
    }
    Ok(())
}

pub fn save_store(st: &TaskStore) -> Result<(), String> {
    save_to(&tasks_path(), st)
}

/// Refuse prompt-like fields in a JSON body. Bufferx never holds or submits
/// prompt text; the human writes prompts in the real Freebuff window.
pub fn check_task_json(v: &Value) -> Result<(), String> {
    const PROMPT_KEYS: [&str; 11] = [
        "prompt",
        "prompts",
        "prompt_text",
        "command",
        "commands",
        "submit",
        "submitted",
        "input",
        "message",
        "messages",
        "instructions",
    ];
    if let Some(obj) = v.as_object() {
        for k in obj.keys() {
            let low = k.trim().to_ascii_lowercase().replace('-', "_");
            if PROMPT_KEYS.contains(&low.as_str()) {
                return Err(format!(
                    "Tasks do not hold prompt text (field '{}'). Bufferx never submits prompts; write the prompt in the real Freebuff window.",
                    k
                ));
            }
        }
    }
    Ok(())
}

pub fn normalize_account(s: &str) -> Result<String, String> {
    let t = s.trim();
    if t.is_empty() {
        return Err("account is required (account id, label or email)".to_string());
    }
    if t.chars().count() > MAX_ACCOUNT_CHARS {
        return Err(format!(
            "account is too long ({} chars; max {})",
            t.chars().count(),
            MAX_ACCOUNT_CHARS
        ));
    }
    if t.chars().any(|c| c.is_control()) {
        return Err("account has control characters".to_string());
    }
    Ok(t.to_string())
}

pub fn normalize_note(s: &str) -> Result<String, String> {
    let t = s.trim();
    if t.chars().count() > MAX_NOTE_CHARS {
        return Err(format!(
            "note is too long ({} chars; max {})",
            t.chars().count(),
            MAX_NOTE_CHARS
        ));
    }
    if t.chars().any(|c| c.is_control() && c != '\n' && c != '\t') {
        return Err("note has control characters".to_string());
    }
    Ok(t.to_string())
}

fn norm_path(s: &str) -> String {
    s.replace('\\', "/")
        .trim_end_matches('/')
        .to_ascii_lowercase()
}

fn looks_like_path(s: &str) -> bool {
    s.contains('/') || s.contains('\\') || s.contains(':') || s.starts_with('.')
}

fn new_project_info(key: &str) -> ProjectInfo {
    let path = Path::new(key);
    let name = path
        .file_name()
        .and_then(|s| s.to_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(key)
        .to_string();
    let mut info = ProjectInfo {
        path: key.to_string(),
        name,
        id: None,
        account_id: None,
        api_host: None,
        // A new project is cleared, so default D1 is shared (no account block).
        policy: "shared".to_string(),
        policy_file: false,
        policy_error: String::new(),
        allowed_accounts: Vec::new(),
        exists: path.exists(),
        git_remote: None,
        copies: Vec::new(),
        home_pc: String::new(),
        needs: needs::inspect(key),
    };
    match policy::read_file(&policy::file_path(key)) {
        Ok(Some(file)) => {
            let pol = policy::effective(Some(&file), None, None);
            info.policy_file = true;
            info.policy = pol.policy.as_str().to_string();
            info.allowed_accounts = pol.allowed_accounts;
        }
        Ok(None) => {}
        Err(e) => {
            info.policy_file = true;
            info.policy = "unknown".to_string();
            info.policy_error = e;
        }
    }
    info
}

/// Find one discovered project by path, project id or unique name. A path
/// that is not discovered yet becomes a new project record for Where; no file
/// or folder is created.
pub fn resolve_project(d: &Discovery, key: &str) -> Result<ProjectInfo, String> {
    let k = key.trim();
    if k.is_empty() {
        return Err("project is required".to_string());
    }
    let nk = norm_path(k);
    if let Some(p) = d.projects.iter().find(|p| norm_path(&p.path) == nk) {
        return Ok(p.clone());
    }
    if let Some(p) = d
        .projects
        .iter()
        .find(|p| p.id.as_deref().map(|id| id.eq_ignore_ascii_case(k)).unwrap_or(false))
    {
        return Ok(p.clone());
    }
    let by_name: Vec<&ProjectInfo> = d
        .projects
        .iter()
        .filter(|p| p.name.eq_ignore_ascii_case(k))
        .collect();
    if by_name.len() == 1 {
        return Ok(by_name[0].clone());
    }
    if by_name.len() > 1 {
        return Err(format!(
            "project name {} matches {} projects; use the full path or project id",
            k,
            by_name.len()
        ));
    }
    if looks_like_path(k) {
        return Ok(new_project_info(k));
    }
    Err(format!(
        "project not found: {} (run fbx discover, or pass the full path for a new project)",
        k
    ))
}

/// Add a task to a store with the Where decision from the same moment. This
/// only records the task: no folder, file, session or job is created.
pub fn add_task(
    store: &mut TaskStore,
    input: &CreateInput,
    project: &ProjectInfo,
    decision: &Decision,
    now: u64,
) -> Result<Task, String> {
    let account = normalize_account(&input.account)?;
    let action = needs::normalize_action(&input.action).ok_or_else(|| {
        format!(
            "unknown action: {} (use start, edit, build, test, run or render)",
            input.action.trim()
        )
    })?;
    let note = normalize_note(&input.note)?;
    let n = store.next_task.max(1);
    store.next_task = n + 1;
    store.schema = SCHEMA;
    let task = Task {
        id: format!("TK{:03}", n),
        project: project.name.clone(),
        project_path: project.path.clone(),
        project_id: project.id.clone().unwrap_or_default(),
        account,
        action,
        note,
        state: "created".to_string(),
        suggested_pc: decision.choice.clone(),
        suggested_pc_name: decision.pc_name.clone(),
        suggested_reasons: decision.reasons.clone(),
        suggested_missing: decision.missing.clone(),
        suggested_next: decision
            .no_match
            .as_ref()
            .map(|nm| nm.next_actions.clone())
            .unwrap_or_default(),
        created_by: "human".to_string(),
        created: now,
        started_by: None,
        started: None,
        cancelled: None,
        chosen_pc: None,
        chosen_pc_name: None,
        job_id: None,
        log_link: None,
        route_outcome: String::new(),
        waiting: None,
        transfer_offer: None,
    };
    store.tasks.push(task.clone());
    if store.tasks.len() > MAX_TASKS {
        let extra = store.tasks.len() - MAX_TASKS;
        store.tasks.drain(0..extra);
    }
    Ok(task)
}

/// Add a task using the T112 router result: records the outcome, waiting
/// entry and transfer offer together with the suggested PC.
pub fn add_routed_task(
    store: &mut TaskStore,
    input: &CreateInput,
    project: &ProjectInfo,
    route: &crate::router::RouteDecision,
    now: u64,
) -> Result<Task, String> {
    let mut task = add_task(store, input, project, &route.to_decision(), now)?;
    let next = if let Some(w) = &route.waiting {
        w.next_actions.clone()
    } else {
        route
            .no_match
            .as_ref()
            .map(|nm| nm.next_actions.clone())
            .unwrap_or_default()
    };
    if let Some(t) = store.tasks.iter_mut().find(|t| t.id == task.id) {
        t.route_outcome = route.outcome.clone();
        t.waiting = route.waiting.clone();
        t.transfer_offer = route.transfer_offer.clone();
        t.suggested_missing = route.missing.clone();
        t.suggested_next = next;
        task = t.clone();
    }
    Ok(task)
}

pub fn find_task<'a>(store: &'a TaskStore, id: &str) -> Option<&'a Task> {
    store
        .tasks
        .iter()
        .find(|t| t.id.eq_ignore_ascii_case(id.trim()))
}

/// Match a human PC pick by id or display name.
pub fn match_pc(cands: &[where_engine::Candidate], key: &str) -> Option<(String, String)> {
    let k = key.trim();
    if k.is_empty() {
        return None;
    }
    cands
        .iter()
        .find(|c| c.pc.eq_ignore_ascii_case(k) || c.name.eq_ignore_ascii_case(k))
        .map(|c| {
            let name = if c.name.trim().is_empty() {
                c.pc.clone()
            } else {
                c.name.clone()
            };
            (c.pc.clone(), name)
        })
}

pub fn job_exists(state: &CoordState, job_id: &str) -> bool {
    let k = job_id.trim();
    !k.is_empty() && state.jobs.iter().any(|j| j.id.eq_ignore_ascii_case(k))
}

/// Record the human's start. This does not launch Freebuff, queue work, move
/// files or submit prompt text; the human does the task by hand.
pub fn start_task(
    store: &mut TaskStore,
    id: &str,
    confirm_human: bool,
    chosen_pc: Option<(String, String)>,
    job_id: Option<String>,
    log_link: Option<String>,
    now: u64,
) -> Result<Task, String> {
    if !confirm_human {
        return Err(
            "Tasks must be started by a human. Confirm first (CLI: --confirm-human; panel: Start task)."
                .to_string(),
        );
    }
    let task = store
        .tasks
        .iter_mut()
        .find(|t| t.id.eq_ignore_ascii_case(id.trim()))
        .ok_or_else(|| format!("no such task: {}", id))?;
    if task.state != "created" {
        return Err(format!(
            "task {} is {}; only a created task can be started",
            task.id, task.state
        ));
    }
    let (pc, name) = match chosen_pc {
        Some((pc, name)) => (pc, name),
        None => match (&task.suggested_pc, &task.suggested_pc_name) {
            (Some(pc), name) => (
                pc.clone(),
                name.clone()
                    .filter(|n| !n.trim().is_empty())
                    .unwrap_or_else(|| pc.clone()),
            ),
            _ => {
                return Err(format!(
                    "no PC matched task {}. Pick a PC first (--pc), or add the needed tools.",
                    task.id
                ))
            }
        },
    };
    task.state = "started".to_string();
    task.started_by = Some("human".to_string());
    task.started = Some(now);
    task.chosen_pc = Some(pc);
    task.chosen_pc_name = Some(name);
    task.job_id = job_id.map(|j| j.trim().to_ascii_uppercase()).filter(|j| !j.is_empty());
    task.log_link = log_link;
    Ok(task.clone())
}

/// Mark a task cancelled. Nothing auto-runs, so this only records the state.
pub fn cancel_task(store: &mut TaskStore, id: &str, now: u64) -> Result<Task, String> {
    let task = store
        .tasks
        .iter_mut()
        .find(|t| t.id.eq_ignore_ascii_case(id.trim()))
        .ok_or_else(|| format!("no such task: {}", id))?;
    if task.state == "cancelled" {
        return Err(format!("task {} is already cancelled", task.id));
    }
    task.state = "cancelled".to_string();
    task.cancelled = Some(now);
    Ok(task.clone())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::where_engine::Decision;

    fn project() -> ProjectInfo {
        ProjectInfo {
            path: "C:/work/demo".to_string(),
            name: "demo".to_string(),
            id: Some("p-demo".to_string()),
            account_id: None,
            api_host: None,
            policy: "shared".to_string(),
            policy_file: false,
            policy_error: String::new(),
            allowed_accounts: Vec::new(),
            exists: true,
            git_remote: None,
            copies: Vec::new(),
            home_pc: "home".to_string(),
            needs: needs::NeedsInfo::default(),
        }
    }

    fn decision(choice: Option<&str>) -> Decision {
        Decision {
            action: "build".to_string(),
            choice: choice.map(String::from),
            pc_name: choice.map(String::from),
            score: if choice.is_some() { 120 } else { 0 },
            reasons: if choice.is_some() {
                vec!["project already on this PC".to_string()]
            } else {
                Vec::new()
            },
            missing: if choice.is_some() {
                Vec::new()
            } else {
                vec!["docker".to_string()]
            },
            candidates: Vec::new(),
            no_match: if choice.is_some() {
                None
            } else {
                Some(where_engine::no_match_card(
                    &["docker".to_string()],
                    &[],
                ))
            },
        }
    }

    fn input() -> CreateInput {
        CreateInput {
            project: "demo".to_string(),
            account: "alex@example.com".to_string(),
            action: "Build".to_string(),
            note: "  run the test suite  ".to_string(),
        }
    }

    #[test]
    fn add_task_records_fields_where_and_human_origin_without_creating_files() {
        let dir = std::env::temp_dir().join(format!(
            "fbx-tasks-create-{}-{}",
            std::process::id(),
            store::now()
        ));
        let _ = fs::remove_dir_all(&dir);
        let new_project = dir.join("newproj");
        let mut project = project();
        project.path = new_project.to_string_lossy().to_string();
        project.name = "newproj".to_string();
        project.exists = false;
        let mut store = TaskStore::default();
        let task = add_task(&mut store, &input(), &project, &decision(Some("gpu-pc")), 1000).unwrap();
        assert_eq!(task.id, "TK001");
        assert_eq!(task.project, "newproj");
        assert_eq!(task.project_id, "p-demo");
        assert_eq!(task.account, "alex@example.com");
        assert_eq!(task.action, "build");
        assert_eq!(task.note, "run the test suite");
        assert_eq!(task.state, "created");
        assert_eq!(task.created_by, "human");
        assert_eq!(task.created, 1000);
        assert_eq!(task.started_by, None);
        assert_eq!(task.started, None);
        assert_eq!(task.suggested_pc.as_deref(), Some("gpu-pc"));
        assert_eq!(task.suggested_pc_name.as_deref(), Some("gpu-pc"));
        assert!(task.suggested_reasons.iter().any(|r| r.contains("project already")));
        assert!(task.suggested_missing.is_empty());
        assert!(task.suggested_next.is_empty());
        // Nothing created the project folder. Only the task store file is written.
        assert!(!new_project.exists());
        let store_file = dir.join("tasks.json");
        save_to(&store_file, &store).unwrap();
        assert!(store_file.exists());
        assert!(!new_project.exists());
        let loaded = load_from(&store_file);
        assert_eq!(loaded.tasks.len(), 1);
        assert_eq!(loaded.tasks[0], task);
        assert_eq!(loaded.next_task, 2);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn no_match_stores_missing_and_next_actions() {
        let mut store = TaskStore::default();
        let task = add_task(&mut store, &input(), &project(), &decision(None), 2000).unwrap();
        assert_eq!(task.suggested_pc, None);
        assert!(task.suggested_missing.iter().any(|m| m == "docker"));
        assert!(task.suggested_next.iter().any(|s| s.contains("Install docker")));
        assert_eq!(store.next_task, 2);
    }

    #[test]
    fn bad_input_is_refused() {
        let mut store = TaskStore::default();
        let mut bad = input();
        bad.account = "  ".to_string();
        assert!(add_task(&mut store, &bad, &project(), &decision(Some("pc")), 1)
            .unwrap_err()
            .contains("account is required"));
        let mut bad = input();
        bad.action = "deploy".to_string();
        assert!(add_task(&mut store, &bad, &project(), &decision(Some("pc")), 1)
            .unwrap_err()
            .contains("unknown action"));
        let mut bad = input();
        bad.note = "x".repeat(MAX_NOTE_CHARS + 1);
        assert!(add_task(&mut store, &bad, &project(), &decision(Some("pc")), 1)
            .unwrap_err()
            .contains("note is too long"));
        let mut bad = input();
        bad.account = "alex\u{0007}".to_string();
        assert!(add_task(&mut store, &bad, &project(), &decision(Some("pc")), 1)
            .unwrap_err()
            .contains("control characters"));
        let mut bad = input();
        bad.action = "Render".to_string();
        let ok = add_task(&mut store, &bad, &project(), &decision(Some("pc")), 1).unwrap();
        assert_eq!(ok.action, "render");
    }

    #[test]
    fn prompt_like_fields_are_refused() {
        for key in ["prompt", "prompt_text", "command", "submit", "input", "message", "Instructions"] {
            let v = serde_json::json!({"project": "demo", key: "write a game"});
            let err = check_task_json(&v).unwrap_err();
            assert!(err.contains("never submits prompts"), "{}", err);
        }
        let ok = serde_json::json!({"project": "demo", "account": "a", "action": "edit", "note": "fix login"});
        assert!(check_task_json(&ok).is_ok());
    }

    #[test]
    fn start_needs_human_confirm_and_uses_suggested_pc_or_pick() {
        let mut store = TaskStore::default();
        add_task(&mut store, &input(), &project(), &decision(Some("gpu-pc")), 10).unwrap();
        add_task(&mut store, &input(), &project(), &decision(Some("gpu-pc")), 11).unwrap();
        add_task(&mut store, &input(), &project(), &decision(None), 12).unwrap();

        let err = start_task(&mut store, "TK001", false, None, None, None, 20).unwrap_err();
        assert!(err.contains("started by a human"));
        assert_eq!(find_task(&store, "TK001").unwrap().state, "created");

        let started =
            start_task(&mut store, "TK001", true, None, None, None, 20).unwrap();
        assert_eq!(started.state, "started");
        assert_eq!(started.started_by.as_deref(), Some("human"));
        assert_eq!(started.started, Some(20));
        assert_eq!(started.chosen_pc.as_deref(), Some("gpu-pc"));
        assert_eq!(started.chosen_pc_name.as_deref(), Some("gpu-pc"));
        assert_eq!(started.job_id, None);

        let again = start_task(&mut store, "TK001", true, None, None, None, 21).unwrap_err();
        assert!(again.contains("only a created task can be started"));

        // A human pick overrides the suggestion, with an optional job log pointer.
        let picked = start_task(
            &mut store,
            "TK002",
            true,
            Some(("hub".to_string(), "3060 hub".to_string())),
            Some("j003".to_string()),
            Some("panel Work tab · job J003".to_string()),
            22,
        )
        .unwrap();
        assert_eq!(picked.chosen_pc.as_deref(), Some("hub"));
        assert_eq!(picked.chosen_pc_name.as_deref(), Some("3060 hub"));
        assert_eq!(picked.job_id.as_deref(), Some("J003"));
        assert_eq!(picked.log_link.as_deref(), Some("panel Work tab · job J003"));

        // No suggestion and no human pick is refused; the task stays created.
        let none = start_task(&mut store, "TK003", true, None, None, None, 23).unwrap_err();
        assert!(none.contains("no PC matched"));
        assert_eq!(find_task(&store, "TK003").unwrap().state, "created");
    }

    #[test]
    fn cancel_and_pc_and_job_helpers() {
        let mut store = TaskStore::default();
        add_task(&mut store, &input(), &project(), &decision(Some("gpu-pc")), 10).unwrap();
        let cancelled = cancel_task(&mut store, "TK001", 30).unwrap();
        assert_eq!(cancelled.state, "cancelled");
        assert_eq!(cancelled.cancelled, Some(30));
        assert!(cancel_task(&mut store, "TK001", 31).unwrap_err().contains("already cancelled"));
        assert!(start_task(&mut store, "TK001", true, None, None, None, 32)
            .unwrap_err()
            .contains("only a created task can be started"));
        assert!(cancel_task(&mut store, "TK999", 33).unwrap_err().contains("no such task"));

        let mut a = where_engine::Candidate::default();
        a.pc = "legion".into();
        a.name = "LEGIONPC".into();
        let mut b = where_engine::Candidate::default();
        b.pc = "hub".into();
        b.name = "3060 hub".into();
        let cands = vec![a, b];
        assert_eq!(match_pc(&cands, "legion").unwrap().0, "legion");
        assert_eq!(match_pc(&cands, "3060 hub").unwrap().1, "3060 hub");
        assert!(match_pc(&cands, "other").is_none());
        assert!(match_pc(&cands, " ").is_none());

        let st = CoordState {
            version: 1,
            local_pc: "legion".into(),
            next_job: 2,
            jobs: vec![],
            pcs: vec![],
            updated: 0,
        };
        assert!(!job_exists(&st, "J001"));
    }

    #[test]
    fn new_project_path_gets_shared_policy_and_name_without_files() {
        let dir = std::env::temp_dir().join(format!(
            "fbx-tasks-newproj-{}-{}",
            std::process::id(),
            store::now()
        ));
        let path = dir.join("feature-x");
        let key = path.to_string_lossy().to_string();
        let info = new_project_info(&key);
        assert_eq!(info.name, "feature-x");
        assert_eq!(info.path, key);
        assert_eq!(info.policy, "shared");
        assert!(info.allowed_accounts.is_empty());
        assert!(!info.exists);
        assert!(!path.exists());
        let _ = fs::remove_dir_all(&dir);
    }
}
