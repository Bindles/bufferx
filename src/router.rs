//! Router across PCs: pick a PC that can run a human-created task.
//!
//! The router applies the Where engine hard filters (online, OS, tools,
//! versions, GPU, RAM, free disk, policy) and adds three start rules:
//! the task account must exist on the PC and be allowed by the project policy,
//! the PC must have a free copy slot, and a project that lives on another PC
//! gets an explicit transfer offer. When no PC has a free slot it returns a
//! waiting entry. It never starts anything and never submits prompt text.

use crate::discover::{Discovery, ProjectInfo};
use crate::jobs::{self, CoordState};
use crate::needs;
use crate::tasks::{self, Task};
use crate::where_engine::{self, Candidate, CandidateResult, Decision, NoMatch};
use serde::{Deserialize, Serialize};

pub const OUTCOMES: [&str; 4] = ["suggested", "transfer", "waiting", "no_match"];

/// Copy load for one PC. `used` counts running copies plus human tasks created
/// for that PC and not started yet, so a fifth planned task waits at cap 4.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct PcLoad {
    pub pc: String,
    pub max_copies: usize,
    pub running_copies: usize,
    pub pending_tasks: usize,
}

impl PcLoad {
    pub fn used(&self) -> usize {
        self.running_copies.saturating_add(self.pending_tasks)
    }

    pub fn free(&self) -> usize {
        self.max_copies.saturating_sub(self.used())
    }

    pub fn full(&self) -> bool {
        self.free() == 0
    }
}

/// One full PC that holds up a waiting task.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct FullPc {
    pub pc: String,
    pub name: String,
    pub used: usize,
    pub max: usize,
    pub free: usize,
}

/// Waiting list entry when every otherwise matching PC is at its copy cap.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct WaitingEntry {
    pub project: String,
    pub account: String,
    pub action: String,
    pub reason: String,
    pub full_pcs: Vec<FullPc>,
    pub next_actions: Vec<String>,
}

/// Transfer suggestion when the chosen PC can run the task but the project
/// copy lives on another PC.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct TransferOffer {
    pub project: String,
    pub from_pc: String,
    pub to_pc: String,
    pub reason: String,
    pub command: String,
}

/// Router result for one project, account and action.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct RouteDecision {
    pub action: String,
    pub account: String,
    /// suggested, transfer, waiting or no_match
    pub outcome: String,
    pub choice: Option<String>,
    pub pc_name: Option<String>,
    pub score: i64,
    pub reasons: Vec<String>,
    pub missing: Vec<String>,
    pub candidates: Vec<CandidateResult>,
    #[serde(default)]
    pub no_match: Option<NoMatch>,
    #[serde(default)]
    pub waiting: Option<WaitingEntry>,
    #[serde(default)]
    pub transfer_offer: Option<TransferOffer>,
}

impl RouteDecision {
    /// Convert to the Where decision shape used by tasks and old callers.
    pub fn to_decision(&self) -> Decision {
        Decision {
            action: self.action.clone(),
            choice: self.choice.clone(),
            pc_name: self.pc_name.clone(),
            score: self.score,
            reasons: self.reasons.clone(),
            missing: self.missing.clone(),
            candidates: self.candidates.clone(),
            no_match: self.no_match.clone(),
        }
    }
}

fn lower(s: &str) -> String {
    s.trim().to_ascii_lowercase()
}

fn push_unique(list: &mut Vec<String>, value: String) {
    if !value.is_empty() && !list.iter().any(|x| x.eq_ignore_ascii_case(&value)) {
        list.push(value);
    }
}

/// True when the project policy allows this exact account. Unknown policy
/// fails closed. Shared policy with no allow-list allows every account.
pub fn policy_allows_account(policy: &str, allowed: &[String], account: &str) -> bool {
    let acct = account.trim();
    if acct.is_empty() {
        return true;
    }
    match lower(policy).as_str() {
        "exclusive" => allowed.iter().any(|a| a.eq_ignore_ascii_case(acct)),
        "shared" => {
            allowed.is_empty() || allowed.iter().any(|a| a.eq_ignore_ascii_case(acct))
        }
        _ => false,
    }
}

fn find_load<'a>(loads: &'a [PcLoad], pc: &str, name: &str) -> Option<&'a PcLoad> {
    loads.iter().find(|l| {
        l.pc.eq_ignore_ascii_case(pc)
            || (!name.is_empty() && l.pc.eq_ignore_ascii_case(name))
    })
}

/// Copy loads for every candidate PC from the coordinator state, the local
/// profile list and human-created tasks. `exclude_task` skips one task id so
/// re-routing that task does not count itself as pending work.
pub fn build_loads(
    candidates: &[Candidate],
    local_running: usize,
    state: Option<&CoordState>,
    tasks: &[Task],
    exclude_task: Option<&str>,
) -> Vec<PcLoad> {
    let local_id = state
        .map(|s| s.local_pc.trim().to_string())
        .filter(|s| !s.is_empty())
        .or_else(|| candidates.first().map(|c| c.pc.clone()))
        .unwrap_or_default();
    let local_max = crate::limits::Limits::from_env().max_copies;
    let default_max = jobs::PcCapacity::default().max_copies;
    let mut out = Vec::new();
    for cand in candidates {
        let pc_info = state.and_then(|st| {
            st.pcs.iter().find(|p| {
                p.id.eq_ignore_ascii_case(&cand.pc)
                    || (!cand.name.is_empty() && p.name.eq_ignore_ascii_case(&cand.name))
            })
        });
        let is_local = (!local_id.is_empty() && cand.pc.eq_ignore_ascii_case(&local_id))
            || pc_info.map(|p| !p.remote).unwrap_or(state.is_none());
        let max_copies = if is_local {
            local_max
        } else {
            pc_info
                .map(|p| jobs::clean_capacity(&p.capacity).max_copies)
                .unwrap_or(default_max)
        };
        let running_copies = if is_local {
            local_running
        } else {
            pc_info
                .map(|p| p.profiles.iter().filter(|pr| pr.running).count())
                .unwrap_or(0)
        };
        let pending_tasks = tasks
            .iter()
            .filter(|t| {
                t.state == "created"
                    && exclude_task.map(|id| !t.id.eq_ignore_ascii_case(id)).unwrap_or(true)
                    && t.suggested_pc
                        .as_deref()
                        .map(|p| {
                            p.eq_ignore_ascii_case(&cand.pc)
                                || (!cand.name.is_empty() && p.eq_ignore_ascii_case(&cand.name))
                        })
                        .unwrap_or(false)
            })
            .count();
        out.push(PcLoad {
            pc: cand.pc.clone(),
            max_copies: max_copies.max(1),
            running_copies,
            pending_tasks,
        });
    }
    out
}

/// Route one project/account/action across candidates with copy loads.
/// Hard filters run first; policy wins over score. A task account that the
/// policy blocks or that no PC has is never suggested.
pub fn route(
    project: &ProjectInfo,
    account: &str,
    action: &str,
    candidates: &[Candidate],
    loads: &[PcLoad],
) -> RouteDecision {
    let acct = account.trim().to_string();
    let base = where_engine::decide(
        &project.needs,
        action,
        &project.policy,
        &project.allowed_accounts,
        &project.policy_error,
        candidates,
    );
    let action_key = base.action.clone();
    let mut results: Vec<CandidateResult> = Vec::new();
    let mut full_pcs: Vec<FullPc> = Vec::new();
    for res in &base.candidates {
        let cand = candidates.iter().find(|c| c.pc == res.pc);
        let mut missing = res.missing.clone();
        let where_ok = res.ok;
        let mut capacity_failed = false;
        let mut only_capacity = false;
        if let Some(c) = cand {
            let mut route_missing: Vec<String> = Vec::new();
            if !acct.is_empty() {
                if !project.policy_error.trim().is_empty() {
                    push_unique(&mut route_missing, "readable policy".to_string());
                } else if !policy_allows_account(&project.policy, &project.allowed_accounts, &acct) {
                    push_unique(&mut route_missing, "account not allowed by policy".to_string());
                }
                if !c.accounts.iter().any(|a| a.eq_ignore_ascii_case(&acct)) {
                    push_unique(&mut route_missing, format!("account {}", acct));
                }
            }
            if where_ok {
                if let Some(load) = find_load(loads, &c.pc, &c.name) {
                    if load.full() {
                        capacity_failed = true;
                        push_unique(
                            &mut route_missing,
                            format!(
                                "free copy slot ({}/{} copies in use)",
                                load.used(),
                                load.max_copies
                            ),
                        );
                    }
                }
            }
            only_capacity = where_ok && capacity_failed && route_missing.len() == 1;
            for m in route_missing {
                push_unique(&mut missing, m);
            }
        }
        let ok = where_ok && missing.is_empty();
        if only_capacity && !ok {
            if let (Some(c), Some(load)) = (cand, find_load(loads, &res.pc, &res.name)) {
                full_pcs.push(FullPc {
                    pc: c.pc.clone(),
                    name: if c.name.trim().is_empty() {
                        c.pc.clone()
                    } else {
                        c.name.clone()
                    },
                    used: load.used(),
                    max: load.max_copies,
                    free: load.free(),
                });
            }
        }
        results.push(CandidateResult {
            pc: res.pc.clone(),
            name: res.name.clone(),
            ok,
            score: if ok { res.score } else { 0 },
            reasons: if ok { res.reasons.clone() } else { Vec::new() },
            missing: if ok { Vec::new() } else { missing },
        });
    }
    let is_better = |a: &CandidateResult, b: &CandidateResult| {
        if a.ok != b.ok {
            return a.ok;
        }
        if a.ok {
            a.score > b.score
                || (a.score == b.score
                    && a.name.to_ascii_lowercase() < b.name.to_ascii_lowercase())
        } else {
            a.missing.len() < b.missing.len()
                || (a.missing.len() == b.missing.len()
                    && a.name.to_ascii_lowercase() < b.name.to_ascii_lowercase())
        }
    };
    results.sort_by(|a, b| {
        if is_better(a, b) {
            std::cmp::Ordering::Less
        } else if is_better(b, a) {
            std::cmp::Ordering::Greater
        } else {
            std::cmp::Ordering::Equal
        }
    });

    if let Some(winner) = results.first().filter(|r| r.ok) {
        let winner_cand = candidates.iter().find(|c| c.pc == winner.pc);
        let mut offer: Option<TransferOffer> = None;
        if let Some(c) = winner_cand {
            let home = project.home_pc.trim();
            let winner_name = if winner.name.trim().is_empty() {
                winner.pc.clone()
            } else {
                winner.name.clone()
            };
            let same = !home.is_empty()
                && (home.eq_ignore_ascii_case(&winner.pc)
                    || home.eq_ignore_ascii_case(&winner.name));
            if !c.has_project && project.exists && !home.is_empty() && !same {
                offer = Some(TransferOffer {
                    project: project.name.clone(),
                    from_pc: home.to_string(),
                    to_pc: winner_name.clone(),
                    reason: format!(
                        "project is on {}; transfer it to {} before work starts",
                        home, winner_name
                    ),
                    command: format!("fbx plan {} --to {}", project.name, winner.pc),
                });
            }
        }
        let outcome = if offer.is_some() { "transfer" } else { "suggested" };
        return RouteDecision {
            action: action_key,
            account: acct,
            outcome: outcome.to_string(),
            choice: Some(winner.pc.clone()),
            pc_name: Some(winner.name.clone()),
            score: winner.score,
            reasons: winner.reasons.clone(),
            missing: Vec::new(),
            candidates: results,
            no_match: None,
            waiting: None,
            transfer_offer: offer,
        };
    }

    if !full_pcs.is_empty() {
        full_pcs.sort_by(|a, b| {
            a.name
                .to_ascii_lowercase()
                .cmp(&b.name.to_ascii_lowercase())
                .then(a.pc.cmp(&b.pc))
        });
        full_pcs.dedup_by(|a, b| a.pc.eq_ignore_ascii_case(&b.pc));
        let names: Vec<String> = full_pcs.iter().map(|f| f.name.clone()).collect();
        let waiting = WaitingEntry {
            project: project.name.clone(),
            account: acct.clone(),
            action: action_key.clone(),
            reason: format!(
                "all matching PCs are at their copy cap ({})",
                full_pcs
                    .iter()
                    .map(|f| format!("{} {}/{}", f.name, f.used, f.max))
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
            full_pcs,
            next_actions: vec![
                format!("Wait for a free copy slot on {}", names.join(" or ")),
                "Or stop an account or close a copy on that PC, then route again.".to_string(),
                "Or pick another PC with the needed tools and account.".to_string(),
            ],
        };
        return RouteDecision {
            action: action_key,
            account: acct,
            outcome: "waiting".to_string(),
            choice: None,
            pc_name: None,
            score: 0,
            reasons: Vec::new(),
            missing: vec!["capacity".to_string()],
            candidates: results,
            no_match: None,
            waiting: Some(waiting),
            transfer_offer: None,
        };
    }

    let mut missing: Vec<String> = Vec::new();
    if let Some(best) = results.first() {
        for m in &best.missing {
            push_unique(&mut missing, m.clone());
        }
    } else {
        missing.push("no PCs".to_string());
    }
    let no_match = Some(where_engine::no_match_card(&missing, &results));
    RouteDecision {
        action: action_key,
        account: acct,
        outcome: "no_match".to_string(),
        choice: None,
        pc_name: None,
        score: 0,
        reasons: Vec::new(),
        missing,
        candidates: results,
        no_match,
        waiting: None,
        transfer_offer: None,
    }
}

/// Build candidates, loads and the route for one project, account and action.
pub fn route_project(
    discovery: &Discovery,
    state: Option<&CoordState>,
    tasks_list: &[Task],
    project: &ProjectInfo,
    account: &str,
    action: &str,
    exclude_task: Option<&str>,
) -> RouteDecision {
    let now = crate::store::now();
    let mut cands = where_engine::candidates(discovery, state, now);
    where_engine::apply_project(&mut cands, project);
    let local_running = discovery.profiles.iter().filter(|p| p.running).count();
    let loads = build_loads(&cands, local_running, state, tasks_list, exclude_task);
    route(project, account, action, &cands, &loads)
}

/// Resolve a task's project and route its stored account and action.
pub fn route_task(
    discovery: &Discovery,
    state: Option<&CoordState>,
    tasks_list: &[Task],
    task: &Task,
) -> Result<RouteDecision, String> {
    let key = if task.project_path.trim().is_empty() {
        task.project.as_str()
    } else {
        task.project_path.as_str()
    };
    let project = tasks::resolve_project(discovery, key)?;
    let action = if task.action.trim().is_empty() {
        "start"
    } else {
        task.action.as_str()
    };
    Ok(route_project(
        discovery,
        state,
        tasks_list,
        &project,
        &task.account,
        action,
        Some(&task.id),
    ))
}

/// Normalize an action for callers that accept a raw string.
pub fn check_action(action: &str) -> Result<String, String> {
    needs::normalize_action(action).ok_or_else(|| {
        format!(
            "unknown action: {} (use start, edit, build, test, run or render)",
            action.trim()
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::needs::NeedsInfo;
    use std::collections::BTreeMap;

    fn project(policy: &str, allowed: &[&str], home: &str) -> ProjectInfo {
        ProjectInfo {
            path: "C:/work/demo".to_string(),
            name: "demo".to_string(),
            id: Some("p-demo".to_string()),
            account_id: None,
            api_host: None,
            policy: policy.to_string(),
            policy_file: true,
            policy_error: String::new(),
            allowed_accounts: allowed.iter().map(|s| s.to_string()).collect(),
            exists: true,
            git_remote: None,
            copies: Vec::new(),
            home_pc: home.to_string(),
            needs: NeedsInfo {
                tools: Vec::new(),
                gpu: false,
                os: "windows".to_string(),
                ..Default::default()
            },
        }
    }

    fn needs_tools(project: &mut ProjectInfo, tools: &[&str], gpu: bool) {
        project.needs.tools = tools.iter().map(|s| s.to_string()).collect();
        project.needs.gpu = gpu;
        project.needs.actions = needs::default_actions(&project.needs.tools);
    }

    fn pc(name: &str, tools: &[&str], accounts: &[&str], gpu: bool) -> Candidate {
        Candidate {
            pc: name.to_string(),
            name: name.to_string(),
            os: "windows".to_string(),
            tools: tools.iter().map(|s| s.to_string()).collect(),
            versions: BTreeMap::new(),
            gpu,
            ram_gb: 32.0,
            disk_free_gb: 120.0,
            accounts: accounts.iter().map(|s| s.to_string()).collect(),
            online: true,
            warm: true,
            ..Default::default()
        }
    }

    fn load(pc: &str, max: usize, running: usize, pending: usize) -> PcLoad {
        PcLoad {
            pc: pc.to_string(),
            max_copies: max,
            running_copies: running,
            pending_tasks: pending,
        }
    }

    #[test]
    fn picks_pc_with_allowed_account_tools_and_capacity() {
        let mut p = project("shared", &[], "home");
        needs_tools(&mut p, &["node"], false);
        let mut home = pc("home", &["node"], &["acct-a"], false);
        home.has_project = true;
        let other = pc("other", &["node"], &["acct-a"], false);
        let loads = vec![load("home", 4, 4, 0), load("other", 4, 1, 0)];
        let d = route(&p, "acct-a", "build", &[home, other], &loads);
        assert_eq!(d.outcome, "transfer");
        assert_eq!(d.choice.as_deref(), Some("other"));
        assert!(d.waiting.is_none());
        assert!(d.transfer_offer.is_some());
        assert!(!d.candidates.iter().any(|c| c.ok && c.pc == "home"));
    }

    #[test]
    fn blocked_profile_is_never_suggested_and_policy_wins_over_score() {
        let mut p = project("exclusive", &["acct-a"], "home");
        needs_tools(&mut p, &["node"], false);
        let mut home = pc("home", &["node"], &["acct-b"], false);
        home.has_project = true;
        let other = pc("other", &["node"], &["acct-a"], false);
        let loads = vec![load("home", 4, 0, 0), load("other", 4, 0, 0)];
        let d = route(&p, "acct-a", "start", &[home, other], &loads);
        assert_eq!(d.outcome, "transfer");
        assert_eq!(d.choice.as_deref(), Some("other"));
        let home_result = d.candidates.iter().find(|c| c.pc == "home").unwrap();
        assert!(!home_result.ok);
        assert!(!home_result.missing.is_empty());

        // Only the blocked home PC exists: refuse instead of suggesting it.
        let mut home_only = pc("home", &["node"], &["acct-b"], false);
        home_only.has_project = true;
        let d = route(&p, "acct-a", "start", &[home_only], &[load("home", 4, 0, 0)]);
        assert_eq!(d.outcome, "no_match");
        assert!(d.choice.is_none());
        assert!(d
            .missing
            .iter()
            .any(|m| m == "account not allowed by policy" || m == "account acct-a"));
        assert!(d.no_match.is_some());
    }

    #[test]
    fn task_account_policy_mismatch_blocks_even_if_pc_has_account() {
        let mut p = project("exclusive", &["acct-a"], "home");
        needs_tools(&mut p, &["node"], false);
        let home = pc("home", &["node"], &["acct-b"], false);
        let d = route(&p, "acct-b", "start", &[home], &[load("home", 4, 0, 0)]);
        assert_eq!(d.outcome, "no_match");
        assert!(d.choice.is_none());
        assert!(d.missing.iter().any(|m| m == "account not allowed by policy"));
    }

    #[test]
    fn missing_tool_is_never_suggested() {
        let mut p = project("shared", &[], "home");
        needs_tools(&mut p, &["docker"], true);
        let cpu = pc("cpu", &["node", "docker"], &["acct-a"], false);
        let no_tool = pc("gpu-no-docker", &["node"], &["acct-a"], true);
        let loads = vec![load("cpu", 4, 0, 0), load("gpu-no-docker", 4, 0, 0)];
        let d = route(&p, "acct-a", "build", &[cpu, no_tool], &loads);
        assert_eq!(d.outcome, "no_match");
        assert!(d.choice.is_none());
        assert!(d.missing.iter().any(|m| m == "GPU" || m == "docker"));
        assert!(d.no_match.as_ref().unwrap().next_actions.len() >= 2);
    }

    #[test]
    fn full_capacity_gives_waiting_entry_not_a_suggestion() {
        let mut p = project("shared", &[], "home");
        needs_tools(&mut p, &["node"], false);
        let mut home = pc("home", &["node"], &["acct-a"], false);
        home.has_project = true;
        let loads = vec![load("home", 2, 1, 1)];
        let d = route(&p, "acct-a", "build", &[home], &loads);
        assert_eq!(d.outcome, "waiting");
        assert!(d.choice.is_none());
        let w = d.waiting.expect("waiting entry");
        assert_eq!(w.project, "demo");
        assert_eq!(w.account, "acct-a");
        assert_eq!(w.full_pcs.len(), 1);
        assert_eq!(w.full_pcs[0].used, 2);
        assert_eq!(w.full_pcs[0].max, 2);
        assert!(w.next_actions.iter().any(|a| a.contains("Wait")));
        assert!(d.missing.iter().any(|m| m == "capacity"));
    }

    #[test]
    fn ready_pc_with_project_at_home_has_no_transfer_offer() {
        let mut p = project("shared", &[], "home");
        needs_tools(&mut p, &["node"], false);
        let mut home = pc("home", &["node"], &["acct-a"], false);
        home.has_project = true;
        let d = route(&p, "acct-a", "build", &[home], &[load("home", 4, 0, 0)]);
        assert_eq!(d.outcome, "suggested");
        assert!(d.transfer_offer.is_none());
    }

    #[test]
    fn offline_pc_is_skipped() {
        let mut p = project("shared", &[], "home");
        needs_tools(&mut p, &["node"], false);
        let mut off = pc("off", &["node"], &["acct-a"], false);
        off.online = false;
        off.has_project = true;
        let on = pc("on", &["node"], &["acct-a"], false);
        let d = route(
            &p,
            "acct-a",
            "build",
            &[off, on],
            &[load("off", 4, 0, 0), load("on", 4, 0, 0)],
        );
        assert_eq!(d.choice.as_deref(), Some("on"));
    }

    #[test]
    fn build_loads_counts_running_copies_and_pending_tasks() {
        let cands = vec![pc("local", &["node"], &["acct-a"], false)];
        let t1 = tasks::Task {
            id: "TK001".into(),
            project: "demo".into(),
            project_path: "".into(),
            project_id: "".into(),
            account: "acct-a".into(),
            action: "build".into(),
            note: "".into(),
            state: "created".into(),
            suggested_pc: Some("local".into()),
            suggested_pc_name: Some("local".into()),
            suggested_reasons: vec![],
            suggested_missing: vec![],
            suggested_next: vec![],
            created_by: "human".into(),
            created: 1,
            started_by: None,
            started: None,
            cancelled: None,
            chosen_pc: None,
            chosen_pc_name: None,
            job_id: None,
            log_link: None,
            route_outcome: "suggested".into(),
            waiting: None,
            transfer_offer: None,
        };
        let mut t2 = t1.clone();
        t2.id = "TK002".into();
        let loads = build_loads(&cands, 1, None, &[t1.clone(), t2], None);
        assert_eq!(loads.len(), 1);
        assert_eq!(loads[0].running_copies, 1);
        assert_eq!(loads[0].pending_tasks, 2);
        assert_eq!(loads[0].used(), 3);
        // Excluding TK001 drops it from the pending count.
        let loads = build_loads(&cands, 1, None, &[t1], Some("TK001"));
        assert_eq!(loads[0].pending_tasks, 0);
    }

    #[test]
    fn check_action_accepts_known_actions_only() {
        assert_eq!(check_action("Build").unwrap(), "build");
        assert!(check_action("prompt").is_err());
    }
}
