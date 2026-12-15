//! Where engine: match project needs to PCs.
//!
//! Hard filters run first: online state, OS, required tools, minimum version,
//! GPU, RAM, free disk and allowed account. Then a fit score ranks the matches
//! and two short reasons explain the choice. Where only suggests; it never
//! starts anything.

use crate::discover::{Discovery, ProjectInfo};
use crate::jobs::{CoordState, PcInfo};
use crate::needs::{self, ActionNeed, NeedsInfo};
use crate::tools::ToolScan;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

fn default_true() -> bool {
    true
}

/// One PC that can run a job. Local and paired PCs both map to this shape.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Candidate {
    /// Stable PC id (or hostname for the local PC).
    pub pc: String,
    /// Display name.
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub os: String,
    #[serde(default)]
    pub tools: Vec<String>,
    #[serde(default)]
    pub versions: BTreeMap<String, String>,
    #[serde(default)]
    pub gpu: bool,
    #[serde(default)]
    pub ram_gb: f64,
    #[serde(default)]
    pub disk_free_gb: f64,
    /// Account ids available on this PC.
    #[serde(default)]
    pub accounts: Vec<String>,
    #[serde(default = "default_true")]
    pub online: bool,
    /// True when the PC has no running job and is online.
    #[serde(default)]
    pub warm: bool,
    /// True when this PC holds the project's home copy.
    #[serde(default)]
    pub has_project: bool,
    #[serde(default)]
    pub last_used: Option<u64>,
    /// Installed tools that failed their real probe, with the problem text.
    #[serde(default)]
    pub broken_tools: BTreeMap<String, String>,
    /// Login state reported by the real probe or the profile list.
    #[serde(default)]
    pub login_state: String,
}

impl Default for Candidate {
    fn default() -> Self {
        Self {
            pc: String::new(),
            name: String::new(),
            os: String::new(),
            tools: Vec::new(),
            versions: BTreeMap::new(),
            gpu: false,
            ram_gb: 0.0,
            disk_free_gb: 0.0,
            accounts: Vec::new(),
            online: true,
            warm: false,
            has_project: false,
            last_used: None,
            broken_tools: BTreeMap::new(),
            login_state: String::new(),
        }
    }
}

/// Result for one PC: whether it passed hard filters, its fit score and the
/// short reasons or missing needs.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct CandidateResult {
    pub pc: String,
    pub name: String,
    pub ok: bool,
    pub score: i64,
    pub reasons: Vec<String>,
    pub missing: Vec<String>,
}

/// Where decision for one project and action.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Decision {
    pub action: String,
    /// Chosen PC id, or null when no PC passes the hard filters.
    pub choice: Option<String>,
    pub pc_name: Option<String>,
    pub score: i64,
    /// The top two reasons for the chosen PC.
    pub reasons: Vec<String>,
    /// Missing needs when no PC matches.
    pub missing: Vec<String>,
    /// Every candidate with its score or missing list, best first.
    pub candidates: Vec<CandidateResult>,
    /// Next actions when no PC matches; null when a PC matches.
    #[serde(default)]
    pub no_match: Option<NoMatch>,
}

/// One install guide step for a missing need.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct GuideStep {
    pub need: String,
    pub action: String,
}

/// A non-matching PC the user can pick, with the warning to show first.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct PickOption {
    pub pc: String,
    pub name: String,
    pub missing: Vec<String>,
    pub warning: String,
}

/// No-match card: the missing list plus the next actions a user can take.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct NoMatch {
    pub missing: Vec<String>,
    pub guide: Vec<GuideStep>,
    pub move_project: String,
    pub picks: Vec<PickOption>,
    pub next_actions: Vec<String>,
}

fn lower(s: &str) -> String {
    s.trim().to_ascii_lowercase()
}

fn push_unique(list: &mut Vec<String>, value: String) {
    if !value.is_empty() && !list.iter().any(|x| x.eq_ignore_ascii_case(&value)) {
        list.push(value);
    }
}

/// Tool names that satisfy a needed tool. The scan uses binary names like
/// `rustc` and `python3`, while manifests name `rust` and `python`.
fn tool_aliases(tool: &str) -> &'static [&'static str] {
    match tool {
        "rust" => &["rust", "rustc", "cargo"],
        "node" => &["node", "npm", "pnpm"],
        "python" => &["python", "python3", "py", "pip", "pip3", "uv"],
        "editor" => &["editor", "code", "cursor", "sublime_text", "nvim", "vim", "emacs"],
        "clang" => &["clang", "gcc"],
        "gpu" | "cuda" => &["gpu", "cuda", "nvidia-smi", "nvcc"],
        _ => &[],
    }
}

fn tool_present(tools: &[String], tool: &str) -> bool {
    let want = lower(tool);
    if want.is_empty() {
        return true;
    }
    if tools.iter().any(|t| lower(t) == want) {
        return true;
    }
    tool_aliases(&want)
        .iter()
        .any(|alias| tools.iter().any(|t| lower(t) == *alias))
}

/// Problem text when an installed tool failed its real probe. Aliases count,
/// so a broken `rustc` also fails the `rust` need.
fn broken_tool_problem(cand: &Candidate, tool: &str) -> Option<String> {
    let want = lower(tool);
    if want.is_empty() {
        return None;
    }
    let mut names: Vec<String> = vec![want.clone()];
    names.extend(tool_aliases(&want).iter().map(|s| s.to_string()));
    for name in names {
        if let Some((_, problem)) = cand
            .broken_tools
            .iter()
            .find(|(k, _)| lower(k) == name)
        {
            return Some(problem.clone());
        }
    }
    None
}

/// True when the tool list names a GPU tool (NVIDIA driver or CUDA toolkit).
pub fn has_gpu_tools(tools: &[String]) -> bool {
    tools.iter().any(|t| {
        matches!(
            lower(t).as_str(),
            "gpu" | "cuda" | "nvidia-smi" | "nvcc" | "nvidia"
        )
    })
}

fn os_matches(required: &str, have: &str) -> bool {
    let req = lower(required);
    if req.is_empty() {
        return true;
    }
    let have = lower(have);
    if have.is_empty() {
        return false;
    }
    if req == have || have.contains(&req) || req.contains(&have) {
        return true;
    }
    let windows = |s: &str| matches!(s, "windows" | "win" | "win32" | "windows_nt");
    let mac = |s: &str| matches!(s, "macos" | "mac" | "darwin" | "osx");
    let linux = |s: &str| matches!(s, "linux" | "gnu/linux");
    (windows(&req) && windows(&have))
        || (mac(&req) && mac(&have))
        || (linux(&req) && linux(&have))
}

fn version_parts(v: &str) -> Vec<u32> {
    let clean = v
        .trim()
        .trim_start_matches(|c: char| !c.is_ascii_digit())
        .split(|c: char| !c.is_ascii_digit())
        .filter(|s| !s.is_empty())
        .filter_map(|s| s.parse::<u32>().ok())
        .collect();
    clean
}

/// Compare dotted versions; missing parts count as zero.
pub fn version_ge(have: &str, need: &str) -> bool {
    let a = version_parts(have);
    let b = version_parts(need);
    if b.is_empty() {
        return true;
    }
    if a.is_empty() {
        return false;
    }
    let len = a.len().max(b.len());
    for i in 0..len {
        let x = *a.get(i).unwrap_or(&0);
        let y = *b.get(i).unwrap_or(&0);
        if x != y {
            return x > y;
        }
    }
    true
}

fn account_allows(policy: &str, allowed: &[String], accounts: &[String]) -> bool {
    match lower(policy).as_str() {
        "exclusive" => {
            if allowed.is_empty() {
                return false;
            }
            allowed
                .iter()
                .any(|a| accounts.iter().any(|x| x.eq_ignore_ascii_case(a)))
        }
        "shared" => {
            if allowed.is_empty() {
                return true;
            }
            allowed
                .iter()
                .any(|a| accounts.iter().any(|x| x.eq_ignore_ascii_case(a)))
        }
        // Unknown policy (for example an unreadable policy file) fails closed.
        _ => false,
    }
}

/// Effective needs for the selected action, falling back to project needs.
pub fn action_needs(needs: &NeedsInfo, action: &str) -> ActionNeed {
    let key = needs::normalize_action(action).unwrap_or_else(|| lower(action));
    needs.for_action(&key).unwrap_or_else(|| ActionNeed {
        tools: needs.tools.clone(),
        gpu: needs.gpu,
        notes: needs.notes.clone(),
        source: "project".to_string(),
    })
}

fn check_candidate(
    cand: &Candidate,
    required_tools: &[String],
    required_gpu: bool,
    required_os: &str,
    min_ram: Option<f64>,
    min_disk: Option<f64>,
    required_versions: &BTreeMap<String, String>,
    policy: &str,
    allowed_accounts: &[String],
) -> Vec<String> {
    let mut missing: Vec<String> = Vec::new();
    if !cand.online {
        missing.push("online".to_string());
    }
    if !os_matches(required_os, &cand.os) {
        missing.push(format!("OS {}", required_os.trim()));
    }
    let gpu_broken = ["nvidia-smi", "nvcc", "cuda", "gpu"]
        .iter()
        .any(|t| broken_tool_problem(cand, t).is_some());
    if required_gpu && !cand.gpu && !(has_gpu_tools(&cand.tools) && !gpu_broken) {
        missing.push("GPU".to_string());
    }
    for tool in required_tools {
        if broken_tool_problem(cand, tool).is_some() {
            push_unique(&mut missing, format!("{} installed but broken", lower(tool)));
        } else if !tool_present(&cand.tools, tool) {
            push_unique(&mut missing, lower(tool));
        }
    }
    for (tool, need) in required_versions {
        if need.trim().is_empty() {
            continue;
        }
        if let Some(have) = cand
            .versions
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(tool))
            .map(|(_, v)| v)
        {
            if !version_ge(have, need) {
                push_unique(&mut missing, format!("{} >= {}", lower(tool), need.trim()));
            }
        }
    }
    if let Some(gb) = min_ram {
        if gb > 0.0 && cand.ram_gb > 0.0 && cand.ram_gb + 1e-9 < gb {
            missing.push(format!("RAM {} GB", trim_num(gb)));
        }
    }
    if let Some(gb) = min_disk {
        if gb > 0.0 && cand.disk_free_gb > 0.0 && cand.disk_free_gb + 1e-9 < gb {
            missing.push(format!("free disk {} GB", trim_num(gb)));
        }
    }
    if !account_allows(policy, allowed_accounts, &cand.accounts) {
        missing.push("allowed account".to_string());
    }
    missing
}

fn trim_num(v: f64) -> String {
    if (v.fract()).abs() < 1e-9 {
        format!("{:.0}", v)
    } else {
        format!("{:.1}", v)
    }
}

fn fit_score(
    cand: &Candidate,
    required_tools: &[String],
    required_gpu: bool,
) -> (i64, Vec<String>) {
    let mut score = 0i64;
    let mut reasons: Vec<String> = Vec::new();

    if cand.has_project {
        score += 100;
        reasons.push("project already on this PC".to_string());
    }
    if required_gpu {
        score += 45;
        reasons.push("has GPU".to_string());
    } else if cand.gpu || has_gpu_tools(&cand.tools) {
        score += 5;
    }
    if !required_tools.is_empty() {
        score += 20;
        reasons.push(format!("tools ready: {}", required_tools.join(", ")));
    } else if !cand.tools.is_empty() {
        score += 4;
    }
    if cand.warm {
        score += 15;
        reasons.push("PC is idle and ready".to_string());
    } else {
        score -= 5;
    }
    if cand.disk_free_gb > 0.0 {
        score += (cand.disk_free_gb.min(200.0) / 10.0) as i64;
        if reasons.len() < 3 {
            reasons.push(format!("{} GB free disk", trim_num(cand.disk_free_gb)));
        }
    }
    if cand.ram_gb > 0.0 {
        score += (cand.ram_gb.min(64.0) / 8.0) as i64;
    }
    if cand.last_used.is_some() {
        score += 3;
    }
    reasons.truncate(2);
    (score, reasons)
}

/// Apply hard filters, score the matches and return the best PC with two
/// short reasons. Never returns an auto-start action; it only suggests.
pub fn decide(
    needs_info: &NeedsInfo,
    action: &str,
    policy: &str,
    allowed_accounts: &[String],
    policy_error: &str,
    candidates: &[Candidate],
) -> Decision {
    let req = action_needs(needs_info, action);
    let action_key = needs::normalize_action(action).unwrap_or_else(|| lower(action));
    let required_gpu = req.gpu || needs_info.gpu;
    let required_os = needs_info.os.clone();
    let mut results: Vec<CandidateResult> = Vec::new();
    if !policy_error.trim().is_empty() {
        for cand in candidates {
            results.push(CandidateResult {
                pc: cand.pc.clone(),
                name: cand.name.clone(),
                ok: false,
                score: 0,
                reasons: Vec::new(),
                missing: vec!["readable policy".to_string()],
            });
        }
    } else {
        for cand in candidates {
            let missing = check_candidate(
                cand,
                &req.tools,
                required_gpu,
                &required_os,
                needs_info.min_ram_gb,
                needs_info.min_disk_gb,
                &needs_info.versions,
                policy,
                allowed_accounts,
            );
            if missing.is_empty() {
                let (score, reasons) = fit_score(cand, &req.tools, required_gpu);
                results.push(CandidateResult {
                    pc: cand.pc.clone(),
                    name: cand.name.clone(),
                    ok: true,
                    score,
                    reasons,
                    missing: Vec::new(),
                });
            } else {
                results.push(CandidateResult {
                    pc: cand.pc.clone(),
                    name: cand.name.clone(),
                    ok: false,
                    score: 0,
                    reasons: Vec::new(),
                    missing,
                });
            }
        }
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
        return Decision {
            action: action_key,
            choice: Some(winner.pc.clone()),
            pc_name: Some(winner.name.clone()),
            score: winner.score,
            reasons: winner.reasons.clone(),
            missing: Vec::new(),
            candidates: results,
            no_match: None,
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
    let no_match = Some(no_match_card(&missing, &results));
    Decision {
        action: action_key,
        choice: None,
        pc_name: None,
        score: 0,
        reasons: Vec::new(),
        missing,
        candidates: results,
        no_match,
    }
}

/// Install guide rows for the missing list.
fn guide_for_missing(missing: &[String]) -> Vec<GuideStep> {
    missing
        .iter()
        .map(|raw| {
            let need = raw.trim();
            let low = lower(need);
            let action = if low == "gpu" {
                "Install an NVIDIA driver and CUDA toolkit (nvidia-smi or nvcc), or use a PC with a GPU.".to_string()
            } else if low == "online" {
                "Bring that PC online, or pick another PC.".to_string()
            } else if low == "allowed account" {
                "Add an allowed account on that PC, change the project policy, or move the project to another PC.".to_string()
            } else if low == "readable policy" {
                "Fix or remove .freebuff/fbx-policy.json so the policy loads.".to_string()
            } else if low == "no pcs" {
                "Pair a PC with the join link or run fbx discover so Where can see PCs.".to_string()
            } else if low.starts_with("os ") {
                format!("Use a PC with {}, or move the project there.", need[3..].trim())
            } else if low.starts_with("ram ") {
                "Free memory or use a PC with at least the listed RAM.".to_string()
            } else if low.starts_with("free disk ") {
                "Free disk space or use a PC with the listed free disk.".to_string()
            } else if low.contains(" >= ") {
                let tool = need.split(">=").next().unwrap_or(need).trim();
                format!("Install the required version of {} on that PC, or use a PC that has it.", tool)
            } else {
                format!("Install {} on that PC (check with fbx tools), or move the project to a PC where it is installed.", need)
            };
            GuideStep {
                need: need.to_string(),
                action,
            }
        })
        .collect()
}

/// Build the no-match card: missing list, install guide, move action, warning
/// picks for non-matching PCs and one plain next-action line per choice.
pub fn no_match_card(missing: &[String], results: &[CandidateResult]) -> NoMatch {
    let guide = guide_for_missing(missing);
    let move_project = if missing.iter().any(|m| lower(m) == "no pcs") {
        "Pair a PC or open the project on a PC that has the needed tools, then run fbx where again.".to_string()
    } else {
        "Move the project to a PC that has the missing needs (or install them there), then run fbx where again.".to_string()
    };
    let picks: Vec<PickOption> = results
        .iter()
        .filter(|r| !r.ok)
        .map(|r| {
            let name = if r.name.is_empty() { r.pc.clone() } else { r.name.clone() };
            let miss = if r.missing.is_empty() {
                "the required needs".to_string()
            } else {
                r.missing.join(", ")
            };
            PickOption {
                pc: r.pc.clone(),
                name: name.clone(),
                missing: r.missing.clone(),
                warning: format!(
                    "Warning: {} does not match (missing: {}). Pick it only if you accept that the job may fail.",
                    name, miss
                ),
            }
        })
        .collect();
    let mut next_actions: Vec<String> = Vec::new();
    for g in &guide {
        next_actions.push(format!("Install guide for {}: {}", g.need, g.action));
    }
    next_actions.push(format!("Move project: {}", move_project));
    if picks.is_empty() {
        next_actions.push(
            "Pick another PC: no other PCs are known yet. Pair a PC or run fbx discover.".to_string(),
        );
    } else {
        for p in &picks {
            next_actions.push(format!("Pick {}: {}", p.name, p.warning));
        }
    }
    NoMatch {
        missing: missing.to_vec(),
        guide,
        move_project,
        picks,
        next_actions,
    }
}

/// Local PC candidate from a tool scan and the local account ids.
pub fn local_candidate(
    scan: &ToolScan,
    accounts: Vec<String>,
    report: Option<&crate::probe::ProbeReport>,
) -> Candidate {
    let tools: Vec<String> = scan
        .tools
        .iter()
        .filter(|t| t.found)
        .map(|t| lower(&t.name))
        .collect();
    let broken_tools = report.map(|r| r.broken_tools()).unwrap_or_default();
    let versions = report.map(|r| r.versions()).unwrap_or_default();
    let gpu = match report {
        Some(r) => r.gpu.gpu,
        None => has_gpu_tools(&tools),
    };
    let login_state = match report {
        Some(r) if !r.login.state.is_empty() => r.login.state.clone(),
        _ if !accounts.is_empty() => "signed in".to_string(),
        _ => "not signed in".to_string(),
    };
    Candidate {
        pc: scan.hostname.clone(),
        name: scan.hostname.clone(),
        os: scan.os.clone(),
        tools,
        versions,
        gpu,
        ram_gb: scan.ram_total_gb,
        disk_free_gb: scan.disk_free_gb,
        accounts,
        online: true,
        warm: true,
        has_project: false,
        last_used: None,
        broken_tools,
        login_state,
    }
}

/// Candidate from one coordinator PC record (a paired PC, or the local PC).
pub fn candidate_from_pc(pc: &PcInfo, now: u64) -> Candidate {
    let mut tools: Vec<String> = Vec::new();
    for t in pc.tags.iter().chain(pc.stats.tools.iter()) {
        push_unique(&mut tools, lower(t));
    }
    for t in &mut tools {
        *t = lower(t);
    }
    let mut accounts: Vec<String> = Vec::new();
    let mut signed_profiles = 0usize;
    for p in &pc.profiles {
        let mut any = false;
        for a in &p.account_ids {
            if !a.trim().is_empty() {
                any = true;
                push_unique(&mut accounts, a.clone());
            }
        }
        if any {
            signed_profiles += 1;
        }
    }
    let broken_tools = pc
        .probe
        .as_ref()
        .map(|r| r.broken_tools())
        .unwrap_or_default();
    let versions = pc
        .probe
        .as_ref()
        .map(|r| r.versions())
        .unwrap_or_default();
    let gpu = match pc.probe.as_ref() {
        Some(r) => r.gpu.gpu,
        None => has_gpu_tools(&tools),
    };
    let login_state = match pc.probe.as_ref() {
        Some(r) if !r.login.state.is_empty() => r.login.state.clone(),
        _ if !pc.profiles.is_empty() && signed_profiles == 0 => "not signed in".to_string(),
        _ if signed_profiles > 0 => "signed in".to_string(),
        _ => "no profiles".to_string(),
    };
    let ram_gb = if pc.stats.mem_total_gb > 0.0 {
        pc.stats.mem_total_gb
    } else {
        pc.ram_gb
    };
    let online = pc.online(now);
    Candidate {
        pc: pc.id.clone(),
        name: pc.name.clone(),
        os: pc.os.clone(),
        tools,
        versions,
        gpu,
        ram_gb,
        disk_free_gb: pc.stats.disk_free_gb,
        accounts,
        online,
        warm: online && pc.current_job.is_none(),
        has_project: false,
        last_used: None,
        broken_tools,
        login_state,
    }
}

/// All local and paired PCs as Where candidates. The local PC comes from the
/// discovery tool scan; paired PCs come from the coordinator state.
pub fn candidates(
    discovery: &Discovery,
    state: Option<&CoordState>,
    now: u64,
) -> Vec<Candidate> {
    let local_accounts: Vec<String> = {
        let mut a = Vec::new();
        for p in &discovery.profiles {
            for id in &p.account_ids {
                push_unique(&mut a, id.clone());
            }
        }
        a
    };
    let local_probe = crate::probe::load().ok();
    let mut out = vec![local_candidate(
        &discovery.tools,
        local_accounts,
        local_probe.as_ref(),
    )];
    if let Some(st) = state {
        for pc in &st.pcs {
            if !pc.remote || pc.id == st.local_pc {
                continue;
            }
            let cand = candidate_from_pc(pc, now);
            if !out.iter().any(|c| c.pc == cand.pc) {
                out.push(cand);
            }
        }
    }
    out
}

/// Mark which candidate holds the project's home copy.
pub fn apply_project(candidates: &mut [Candidate], project: &ProjectInfo) {
    let home = lower(&project.home_pc);
    for cand in candidates.iter_mut() {
        cand.has_project = !home.is_empty()
            && (lower(&cand.name) == home || lower(&cand.pc) == home);
    }
}

/// Best suggestion for one project and action across the candidate PCs.
pub fn suggest(project: &ProjectInfo, action: &str, candidates: &[Candidate]) -> Decision {
    decide(
        &project.needs,
        action,
        &project.policy,
        &project.allowed_accounts,
        &project.policy_error,
        candidates,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pc(name: &str, tools: &[&str], gpu: bool) -> Candidate {
        Candidate {
            pc: name.to_string(),
            name: name.to_string(),
            os: "windows".to_string(),
            tools: tools.iter().map(|s| s.to_string()).collect(),
            gpu,
            ram_gb: 32.0,
            disk_free_gb: 120.0,
            accounts: vec!["acct-a".to_string()],
            online: true,
            warm: true,
            ..Default::default()
        }
    }

    fn needs_for(tools: &[&str], gpu: bool) -> NeedsInfo {
        let mut n = NeedsInfo {
            tools: tools.iter().map(|s| s.to_string()).collect(),
            gpu,
            os: "windows".to_string(),
            ..Default::default()
        };
        n.actions = needs::default_actions(&n.tools);
        n
    }

    #[test]
    fn gpu_job_picks_gpu_pc_and_shows_two_reasons() {
        let needs = needs_for(&["node"], true);
        let cpu = pc("cpu-pc", &["node", "git"], false);
        let gpu = pc("gpu-pc", &["node", "git", "nvidia-smi"], true);
        let d = decide(
            &needs,
            "render",
            "shared",
            &[],
            "",
            &[cpu, gpu],
        );
        assert_eq!(d.choice.as_deref(), Some("gpu-pc"));
        assert_eq!(d.pc_name.as_deref(), Some("gpu-pc"));
        assert_eq!(d.reasons.len(), 2);
        assert!(d.reasons.iter().any(|r| r.contains("GPU")));
        assert!(d.missing.is_empty());
        // The CPU PC is rejected for the missing GPU, not only scored lower.
        let cpu_result = d.candidates.iter().find(|c| c.name == "cpu-pc").unwrap();
        assert!(!cpu_result.ok);
        assert!(cpu_result.missing.iter().any(|m| m == "GPU"));
    }

    #[test]
    fn hard_filters_check_tools_os_ram_disk_version_and_account() {
        let mut needs = needs_for(&["node", "python"], false);
        needs.os = "linux".to_string();
        needs.min_ram_gb = Some(16.0);
        needs.min_disk_gb = Some(50.0);
        needs.versions.insert("node".to_string(), "20.0".to_string());
        let good = Candidate {
            pc: "good".into(),
            name: "good".into(),
            os: "linux".into(),
            tools: vec!["node".into(), "python3".into(), "git".into()],
            versions: BTreeMap::from([("node".to_string(), "22.1".to_string())]),
            ram_gb: 32.0,
            disk_free_gb: 100.0,
            accounts: vec!["acct-a".into()],
            online: true,
            warm: true,
            ..Default::default()
        };
        let bad = Candidate {
            pc: "bad".into(),
            name: "bad".into(),
            os: "windows".into(),
            tools: vec!["node".into()],
            versions: BTreeMap::from([("node".to_string(), "18.0".to_string())]),
            ram_gb: 8.0,
            disk_free_gb: 10.0,
            accounts: vec!["acct-b".into()],
            online: true,
            warm: true,
            ..Default::default()
        };
        let d = decide(
            &needs,
            "build",
            "exclusive",
            &["acct-a".to_string()],
            "",
            &[bad, good],
        );
        assert_eq!(d.choice.as_deref(), Some("good"));
        let bad_result = d.candidates.iter().find(|c| c.name == "bad").unwrap();
        assert!(!bad_result.ok);
        let missing = bad_result.missing.join(",");
        assert!(missing.contains("OS linux"), "{}", missing);
        assert!(missing.contains("python"), "{}", missing);
        assert!(missing.contains("RAM 16 GB"), "{}", missing);
        assert!(missing.contains("free disk 50 GB"), "{}", missing);
        assert!(missing.contains("node >= 20.0"), "{}", missing);
        assert!(missing.contains("allowed account"), "{}", missing);
    }

    #[test]
    fn no_match_shows_missing_list() {
        let needs = needs_for(&["node", "docker"], false);
        let a = pc("a", &["node"], false);
        let b = pc("b", &["node"], false);
        let d = decide(&needs, "build", "shared", &[], "", &[a, b]);
        assert!(d.choice.is_none());
        assert!(d.reasons.is_empty());
        assert!(d.missing.iter().any(|m| m == "docker"));
    }

    #[test]
    fn no_match_card_has_install_guide_move_and_pick_warnings() {
        let needs = needs_for(&["node", "docker"], true);
        let a = pc("a", &["node"], false);
        let b = pc("b", &["node", "git"], false);
        let d = decide(&needs, "render", "shared", &[], "", &[a, b]);
        assert!(d.choice.is_none());
        let nm = d.no_match.as_ref().expect("no-match card");
        assert!(nm.missing.iter().any(|m| m == "GPU"));
        assert!(nm.missing.iter().any(|m| m == "docker"));
        assert!(nm.guide.iter().any(|g| g.need == "GPU" && g.action.contains("NVIDIA")));
        assert!(nm.guide.iter().any(|g| g.need == "docker" && g.action.contains("Install docker")));
        assert!(nm.move_project.contains("Move the project"));
        assert_eq!(nm.picks.len(), 2);
        assert!(nm.picks.iter().all(|p| p.warning.contains("Warning:") && p.warning.contains("missing:")));
        assert!(nm.next_actions.iter().any(|s| s.contains("Install guide for GPU")));
        assert!(nm.next_actions.iter().any(|s| s.contains("Move project:")));
        assert!(nm.next_actions.iter().any(|s| s.contains("Pick a:") && s.contains("Warning:")));
        assert!(d.missing.iter().any(|m| m == "GPU"));
    }

    #[test]
    fn matching_decision_has_no_no_match_card_and_empty_candidates_has_action() {
        let needs = needs_for(&["node"], false);
        let ok = pc("ok", &["node"], false);
        let d = decide(&needs, "start", "shared", &[], "", &[ok]);
        assert!(d.choice.is_some());
        assert!(d.no_match.is_none());
        let none = decide(&needs, "start", "shared", &[], "", &[]);
        assert!(none.choice.is_none());
        let nm = none.no_match.as_ref().expect("no-match card");
        assert!(nm.missing.iter().any(|m| m == "no PCs"));
        assert!(nm.guide.iter().any(|g| g.action.contains("Pair a PC")));
        assert!(nm.next_actions.iter().any(|s| s.contains("Pick another PC:")));
    }

    #[test]
    fn score_prefers_home_project_and_explains_two_things() {
        let needs = needs_for(&["node"], false);
        let mut home = pc("home", &["node"], false);
        home.has_project = true;
        let other = pc("other", &["node"], false);
        let d = decide(&needs, "edit", "shared", &[], "", &[other, home]);
        assert_eq!(d.choice.as_deref(), Some("home"));
        assert_eq!(d.reasons.len(), 2);
        assert!(d.reasons[0].contains("project already"));
        assert!(d.reasons.iter().any(|r| r.contains("tools ready")));
    }

    #[test]
    fn offline_and_unreadable_policy_fail_closed() {
        let needs = needs_for(&["node"], false);
        let mut off = pc("off", &["node"], false);
        off.online = false;
        let d = decide(&needs, "run", "shared", &[], "", &[off.clone()]);
        assert!(d.choice.is_none());
        assert!(d.missing.iter().any(|m| m == "online"));
        let d = decide(&needs, "run", "shared", &[], "bad json", &[off]);
        assert!(d.choice.is_none());
        assert!(d.missing.iter().any(|m| m == "readable policy"));
    }

    #[test]
    fn version_compare_handles_short_and_v_prefixes() {
        assert!(version_ge("v22.1.0", "20"));
        assert!(version_ge("20.0", "20"));
        assert!(!version_ge("18.9", "20"));
        assert!(version_ge("anything", ""));
        assert!(!version_ge("", "1"));
    }

    #[test]
    fn installed_but_broken_tool_is_caught() {
        let needs = needs_for(&["node"], false);
        let mut broken = pc("broken", &["node", "git"], false);
        broken
            .broken_tools
            .insert("node".to_string(), "installed but broken: exit 1".to_string());
        let good = pc("good", &["node"], false);
        let d = decide(&needs, "run", "shared", &[], "", &[broken, good]);
        assert_eq!(d.choice.as_deref(), Some("good"));
        let bad = d.candidates.iter().find(|c| c.name == "broken").unwrap();
        assert!(!bad.ok);
        assert!(bad
            .missing
            .iter()
            .any(|m| m == "node installed but broken"));
    }

    #[test]
    fn broken_gpu_tool_does_not_count_as_gpu() {
        let needs = needs_for(&["node"], true);
        let mut broken_gpu = pc("broken-gpu", &["node", "nvidia-smi"], false);
        broken_gpu
            .broken_tools
            .insert("nvidia-smi".to_string(), "installed but broken".to_string());
        let d = decide(&needs, "render", "shared", &[], "", &[broken_gpu]);
        assert!(d.choice.is_none());
        assert!(d.missing.iter().any(|m| m == "GPU"));
    }
}
