//! Transfer plan model: show what a project transfer will do before any byte
//! moves. It reports the method (git bundle plus working tree, or archive),
//! bytes and file count, estimated time, disk space on the target, sessions or
//! editors to stop, and one cost line with GB, minutes, disk, power and an
//! attention note. A human confirms once before a real transfer starts.
//! Time uses the learned transfer speed when one exists (T093).

use crate::copies::{self, CopyInfo};
use crate::discover::Discovery;
use crate::files;
use crate::jobs::CoordState;
use crate::launch;
use crate::pcstats;
use crate::store;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fs;
use std::path::Path;

pub use crate::transfer_speed::DEFAULT_SPEED_MB_S;
use crate::transfer_speed::{SpeedComparison, SpeedStatus};
/// Rough power draw of a PC and network link during a transfer, in watts.
pub const POWER_WATTS: f64 = 20.0;
const BYTES_PER_GB: f64 = 1024.0 * 1024.0 * 1024.0;

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct TransferPlan {
    pub project_id: String,
    pub project: String,
    pub from_pc: String,
    pub to_pc: String,
    pub source_path: String,
    /// `move` or `copy`.
    pub mode: String,
    pub mode_note: String,
    /// Plain words for the mode: what happens to the source and when it can go.
    #[serde(default)]
    pub mode_plain: String,
    /// Always true before the transfer: the source stays until you say so.
    #[serde(default)]
    pub source_kept: bool,
    #[serde(default)]
    pub source_kept_note: String,
    /// Patterns that keep profiles, logins and secrets off every transfer list.
    #[serde(default)]
    pub protected_excludes: Vec<String>,
    /// Protected paths found in the source folder (never transferred).
    #[serde(default)]
    pub excluded_protected: Vec<String>,
    /// `git-bundle+tree` or `archive-zip`.
    pub method: String,
    pub method_detail: String,
    pub excludes: Vec<String>,
    pub bytes: u64,
    pub files: u64,
    pub gb: f64,
    pub speed_mb_s: f64,
    pub est_seconds: u64,
    pub est_minutes: f64,
    pub time_text: String,
    pub disk_need_bytes: u64,
    pub disk_need_gb: f64,
    pub disk_free_gb: Option<f64>,
    /// `None` when the target disk free space is not known yet.
    pub disk_ok: Option<bool>,
    pub disk_note: String,
    pub power_watts: f64,
    pub power_note: String,
    /// How `speed_mb_s` was chosen: `learned`, `probe` or `default`.
    #[serde(default)]
    pub speed_source: String,
    #[serde(default)]
    pub speed_note: String,
    /// Last real transfer's estimate vs actual, when one has been recorded.
    #[serde(default)]
    pub last_actual: Option<SpeedComparison>,
    pub sessions_to_stop: Vec<String>,
    pub editors_to_stop: Vec<String>,
    pub attention: String,
    /// GB, minutes, disk, power and attention note, then one confirm.
    pub cost_line: String,
    pub warnings: Vec<String>,
    pub blockers: Vec<String>,
    /// Holder that blocks this transfer by a live copy lock, when any.
    #[serde(default)]
    pub locked_by: Option<String>,
    /// Clear options when a lock or offline home PC blocks the transfer.
    #[serde(default)]
    pub guard_options: Vec<String>,
    pub confirm_required: bool,
    pub ready: bool,
    pub generated_at: u64,
}

fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

fn human_bytes(n: u64) -> String {
    if n < 1024 {
        format!("{} B", n)
    } else if n < 1024 * 1024 {
        format!("{:.1} KB", n as f64 / 1024.0)
    } else if n < 1024 * 1024 * 1024 {
        format!("{:.1} MB", n as f64 / (1024.0 * 1024.0))
    } else {
        format!("{:.2} GB", n as f64 / BYTES_PER_GB)
    }
}

fn same_pc(a: &str, b: &str) -> bool {
    let a = a.trim();
    let b = b.trim();
    !a.is_empty() && !b.is_empty() && a.eq_ignore_ascii_case(b)
}

/// Build a plan from a source copy and the target's free disk space.
/// Pure function so the plan numbers and messages can be tested.
#[allow(clippy::too_many_arguments)]
pub fn build(
    project_id: &str,
    project: &str,
    from_pc: &str,
    to_pc: &str,
    mode: &str,
    source: Option<&CopyInfo>,
    target_free_gb: Option<f64>,
    sessions: Vec<String>,
    editors: Vec<String>,
    speed_mb_s: f64,
    now: u64,
) -> TransferPlan {
    let mode_key = match mode.trim().to_ascii_lowercase().as_str() {
        "move" => "move",
        _ => "copy",
    };
    let explain = crate::transfer_source::explain_mode(mode_key);
    let mode_note = explain.plain.clone();
    let source_path = source.map(|c| c.path.clone()).unwrap_or_default();
    let bytes = source.map(|c| c.bytes).unwrap_or(0);
    let files = source.map(|c| c.files).unwrap_or(0);
    let is_git = source.map(|c| c.git.repo).unwrap_or(false);
    let (method, method_detail) = if is_git {
        (
            "git-bundle+tree",
            "git bundle for history plus working tree sync; caches are excluded",
        )
    } else {
        (
            "archive-zip",
            "zip archive of the project; caches are excluded",
        )
    };
    let mut excludes: Vec<String> = files::SKIP_DIRS.iter().map(|s| s.to_string()).collect();
    let protected_excludes = crate::transfer_source::protected_excludes();
    for extra in &protected_excludes {
        if !excludes.iter().any(|s| s == extra) {
            excludes.push(extra.clone());
        }
    }

    let speed = if speed_mb_s.is_finite() && speed_mb_s > 0.0 {
        speed_mb_s
    } else {
        DEFAULT_SPEED_MB_S
    };
    let est_seconds = if bytes == 0 {
        0
    } else {
        ((bytes as f64 / (speed * 1024.0 * 1024.0)).ceil() as u64).max(1)
    };
    let est_minutes = if est_seconds == 0 {
        0.0
    } else {
        (((est_seconds as f64 / 60.0) * 10.0).ceil() / 10.0).max(0.1)
    };
    let time_text = if bytes == 0 {
        "no bytes to move".to_string()
    } else if est_seconds < 60 {
        format!("under 1 min ({} s at {} MB/s)", est_seconds, speed)
    } else {
        format!(
            "about {:.0} min ({} s at {} MB/s)",
            est_minutes.ceil(),
            est_seconds,
            speed
        )
    };

    let disk_need_bytes = bytes.saturating_add(bytes / 10);
    let gb = round2(bytes as f64 / BYTES_PER_GB);
    let disk_need_gb = round2(disk_need_bytes as f64 / BYTES_PER_GB);
    let (disk_ok, disk_note) = match target_free_gb {
        Some(free) => {
            let ok = free * BYTES_PER_GB >= disk_need_bytes as f64;
            (
                Some(ok),
                format!(
                    "{} needed; {:.1} GB free on {}",
                    human_bytes(disk_need_bytes),
                    free,
                    to_pc
                ),
            )
        }
        None => (
            None,
            format!(
                "{} needed; free disk on {} unknown",
                human_bytes(disk_need_bytes),
                to_pc
            ),
        ),
    };

    let power_note = if est_seconds == 0 {
        "no transfer, no power cost".to_string()
    } else {
        let minutes = est_seconds as f64 / 60.0;
        let wh = POWER_WATTS * minutes / 60.0;
        format!(
            "about {:.0} W for {:.1} min (~{:.2} Wh)",
            POWER_WATTS, minutes, wh
        )
    };

    let mut blockers: Vec<String> = Vec::new();
    let mut warnings: Vec<String> = Vec::new();
    if source.is_none() {
        blockers.push(format!(
            "No existing copy of {} was found to transfer.",
            project
        ));
    }
    if same_pc(from_pc, to_pc) {
        blockers.push(format!(
            "Source and target are the same PC ({}); no transfer is needed.",
            to_pc
        ));
    }
    if disk_ok == Some(false) {
        blockers.push(format!(
            "Not enough free disk on {}: need {} but {:.1} GB free.",
            to_pc,
            human_bytes(disk_need_bytes),
            target_free_gb.unwrap_or(0.0)
        ));
    }
    if source.is_some() && bytes == 0 {
        warnings.push(format!("{} is empty (0 bytes).", project));
    }
    if source.map(|c| c.truncated).unwrap_or(false) {
        warnings.push(format!(
            "{} hit the file-map cap; the real size may be larger.",
            project
        ));
    }

    let mut stop_parts: Vec<String> = Vec::new();
    for s in &sessions {
        stop_parts.push(format!("stop session {}", s));
    }
    for e in &editors {
        stop_parts.push(e.clone());
    }
    let attention = if stop_parts.is_empty() {
        "No running sessions found. Close any editor on the source folder before the transfer starts."
            .to_string()
    } else {
        format!("Stop first: {}.", stop_parts.join("; "))
    };

    let disk_short = match disk_ok {
        Some(true) => "enough free disk".to_string(),
        Some(false) => "not enough free disk".to_string(),
        None => "free disk unknown".to_string(),
    };
    let confirm_required = true;
    let cost_line = format!(
        "{} ({} files) · {} · disk {} ({}) · {} · {} · one confirm before any byte moves",
        human_bytes(bytes),
        files,
        time_text,
        human_bytes(disk_need_bytes),
        disk_short,
        power_note,
        attention
    );

    let ready = blockers.is_empty();
    TransferPlan {
        project_id: project_id.to_string(),
        project: project.to_string(),
        from_pc: from_pc.to_string(),
        to_pc: to_pc.to_string(),
        source_path,
        mode: mode_key.to_string(),
        mode_note: mode_note.to_string(),
        mode_plain: mode_note.to_string(),
        source_kept: true,
        source_kept_note: "The source stays until you say it can be deleted. A verified target and your explicit yes are required."
            .to_string(),
        protected_excludes,
        excluded_protected: Vec::new(),
        method: method.to_string(),
        method_detail: method_detail.to_string(),
        excludes,
        bytes,
        files,
        gb,
        speed_mb_s: speed,
        est_seconds,
        est_minutes,
        time_text,
        disk_need_bytes,
        disk_need_gb,
        disk_free_gb: target_free_gb,
        disk_ok,
        disk_note,
        power_watts: POWER_WATTS,
        power_note,
        speed_source: "default".to_string(),
        speed_note: crate::transfer_speed::default_note(),
        last_actual: None,
        sessions_to_stop: sessions,
        editors_to_stop: editors,
        attention,
        cost_line,
        warnings,
        blockers,
        locked_by: None,
        guard_options: Vec::new(),
        confirm_required,
        ready,
        generated_at: now,
    }
}

fn norm(s: &str) -> String {
    s.replace('\\', "/")
        .trim_end_matches('/')
        .to_ascii_lowercase()
}

fn state_mentions_project(state_path: &Path, project_path: &str) -> bool {
    let Ok(text) = fs::read_to_string(state_path) else {
        return false;
    };
    let Ok(v) = serde_json::from_str::<Value>(&text) else {
        return false;
    };
    let Some(projects) = v.get("projects").and_then(|x| x.as_object()) else {
        return false;
    };
    let want = crate::lock::norm(project_path);
    for (key, rec) in projects {
        if crate::lock::norm(key) == want {
            return true;
        }
        if let Some(sources) = rec.get("sources").and_then(|x| x.as_array()) {
            for s in sources {
                if let Some(lp) = s.get("localPath").and_then(|x| x.as_str()) {
                    if crate::lock::norm(lp) == want {
                        return true;
                    }
                }
            }
        }
    }
    false
}

/// Running local profiles whose Freebuff state includes this project folder.
fn local_sessions(project_path: &str) -> Vec<String> {
    let mut out = Vec::new();
    for (id, _) in launch::running() {
        if state_mentions_project(&store::state_file(&id), project_path) {
            out.push(format!("{} (profile running)", id));
        }
    }
    out
}

/// Running profiles reported by a paired PC. The remote side does not send
/// per-project state, so list its running profiles as sessions to stop.
fn remote_sessions(state: &CoordState, pc: &str) -> Vec<String> {
    let mut out = Vec::new();
    for info in state
        .pcs
        .iter()
        .filter(|p| same_pc(&p.id, pc) || same_pc(&p.name, pc))
    {
        for rp in info.profiles.iter().filter(|r| r.running) {
            let label = if rp.label.trim().is_empty() {
                rp.id.clone()
            } else {
                format!("{} ({})", rp.label, rp.id)
            };
            out.push(format!("{} on {}", label, info.name));
        }
    }
    out
}

fn is_local(name: &str, local_name: &str, local_pc_id: &str) -> bool {
    same_pc(name, local_name) || same_pc(name, local_pc_id)
}

/// Copy the estimator's source, note and last estimate-vs-actual line onto a
/// plan. The speed number itself is passed to `build` so time math matches.
pub fn apply_speed_status(plan: &mut TransferPlan, status: &SpeedStatus) {
    plan.speed_source = status.source.clone();
    plan.speed_note = status.note.clone();
    plan.last_actual = status.last.clone();
}

fn target_free_gb(
    state: &CoordState,
    target: &str,
    local_name: &str,
    local_pc_id: &str,
) -> Option<f64> {
    if is_local(target, local_name, local_pc_id) {
        let mut prev = None;
        let s = pcstats::sample_now(&mut prev);
        if s.disk_total_gb > 0.0 {
            return Some(s.disk_free_gb);
        }
        return None;
    }
    for p in &state.pcs {
        if same_pc(&p.id, target) || same_pc(&p.name, target) {
            if p.stats.disk_total_gb > 0.0 {
                return Some(p.stats.disk_free_gb);
            }
        }
    }
    None
}

/// Build a "bring here" plan for one project from discovery and coordinator
/// state. The default target is this PC; `from_pc` defaults to the home copy.
#[allow(clippy::too_many_arguments)]
pub fn plan_from_discovery(
    d: &Discovery,
    state: &CoordState,
    local_name: &str,
    local_pc_id: &str,
    key: &str,
    from_pc: Option<&str>,
    to_pc: Option<&str>,
    mode: &str,
) -> Result<TransferPlan, String> {
    let k = key.trim();
    if k.is_empty() {
        return Err("project is required".into());
    }
    let nk = norm(k);
    let project = d
        .projects
        .iter()
        .find(|p| {
            p.name.to_ascii_lowercase() == nk
                || p.id
                    .as_deref()
                    .map(|id| id.to_ascii_lowercase() == nk)
                    .unwrap_or(false)
                || norm(&p.path) == nk
        })
        .ok_or_else(|| format!("project not found: {} (run `fbx copies` to list projects)", k))?;

    let maps = files::load_all();
    let inv = copies::inventory(&d.projects, &maps, local_pc_id);
    let project_copies = inv.iter().find(|pc| {
        (!pc.project_id.is_empty()
            && project
                .id
                .as_deref()
                .map(|id| pc.project_id.eq_ignore_ascii_case(id))
                .unwrap_or(false))
            || pc.name.eq_ignore_ascii_case(&project.name)
            || norm(&pc.path) == norm(&project.path)
    });

    let mut warnings: Vec<String> = Vec::new();
    let chosen: Option<&CopyInfo> = if let Some(from) = from_pc.map(str::trim).filter(|s| !s.is_empty()) {
        let found = project_copies.and_then(|pc| {
            pc.copies.iter().find(|c| {
                same_pc(&c.pc, from)
                    || (is_local(from, local_name, local_pc_id)
                        && is_local(&c.pc, local_name, local_pc_id))
            })
        });
        if found.is_none() {
            warnings.push(format!("no copy of {} was found on {}", project.name, from));
        }
        found
    } else if let Some(pc) = project_copies {
        pc.copies.iter().find(|c| c.home).or_else(|| pc.copies.first())
    } else {
        None
    };

    let source_pc = chosen
        .map(|c| c.pc.clone())
        .or_else(|| from_pc.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()))
        .unwrap_or_else(|| local_name.to_string());
    let target_pc = to_pc
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
        .unwrap_or_else(|| {
            if local_name.trim().is_empty() {
                local_pc_id.to_string()
            } else {
                local_name.to_string()
            }
        });

    let source_path = chosen.map(|c| c.path.clone()).unwrap_or_default();
    let sessions = if is_local(&source_pc, local_name, local_pc_id) {
        local_sessions(&source_path)
    } else {
        remote_sessions(state, &source_pc)
    };
    let editors = if source_path.is_empty() {
        Vec::new()
    } else {
        vec![format!(
            "Close any editor or terminal with {} open",
            source_path
        )]
    };
    let free = target_free_gb(state, &target_pc, local_name, local_pc_id);
    let speed = crate::transfer_speed::load_status();
    let mut plan = build(
        project.id.as_deref().unwrap_or(""),
        &project.name,
        &source_pc,
        &target_pc,
        mode,
        chosen,
        free,
        sessions,
        editors,
        speed.active_mb_s,
        store::now(),
    );
    apply_speed_status(&mut plan, &speed);
    plan.warnings.extend(warnings);
    if is_local(&source_pc, local_name, local_pc_id)
        && !source_path.is_empty()
        && Path::new(&source_path).is_dir()
    {
        if let Ok(list) = crate::transfer_source::list_transfer_files(Path::new(&source_path)) {
            plan.excluded_protected = list
                .excluded
                .into_iter()
                .filter(|e| matches!(e.reason.as_str(), "profile" | "login" | "secret" | "token"))
                .map(|e| e.path)
                .collect();
        }
    }
    let now = store::now();
    let records = crate::live_copy::load_all();
    let rec = crate::live_copy::find_record_for(
        &records,
        project.id.as_deref().unwrap_or(""),
        &project.name,
        &project.path,
    );
    let home_online = match rec {
        Some(r) => crate::copy_guard::pc_is_online(
            &r.home_pc,
            state,
            local_name,
            local_pc_id,
            now,
        ),
        None => true,
    };
    let guard = crate::copy_guard::check_transfer(rec, "plan", now, home_online);
    if !guard.allowed {
        plan.blockers.push(guard.message.clone());
        plan.locked_by = guard.holder.clone();
        plan.guard_options = guard.options.clone();
        plan.ready = false;
    }
    Ok(plan)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::files::GitState;

    fn copy(pc: &str, path: &str, bytes: u64, files: u64, git: bool) -> CopyInfo {
        CopyInfo {
            pc: pc.to_string(),
            path: path.to_string(),
            bytes,
            files,
            exists: true,
            role: "home".to_string(),
            home: true,
            archived: false,
            git: GitState {
                repo: git,
                branch: if git { "main".to_string() } else { String::new() },
                commit: if git { "abc1234".to_string() } else { String::new() },
                dirty: false,
                state: if git { "main @ abc1234".to_string() } else { "no git".to_string() },
            },
            truncated: false,
            scanned: Some(1),
            source: "disk".to_string(),
        }
    }

    #[test]
    fn plan_shows_method_time_disk_power_and_confirm() {
        let src = copy("homepc", "D:/work/demo", 20 * 1024 * 1024, 12, true);
        let plan = build(
            "p1",
            "demo",
            "homepc",
            "laptop",
            "copy",
            Some(&src),
            Some(10.0),
            vec![],
            vec!["Close any editor with D:/work/demo open".to_string()],
            DEFAULT_SPEED_MB_S,
            100,
        );
        assert_eq!(plan.method, "git-bundle+tree");
        assert!(plan.method_detail.contains("excluded") || plan.method_detail.contains("excludes"));
        assert_eq!(plan.bytes, 20 * 1024 * 1024);
        assert_eq!(plan.files, 12);
        assert_eq!(plan.est_seconds, 1);
        assert!(plan.est_minutes > 0.0 && plan.est_minutes < 1.0);
        assert!(plan.time_text.contains("20 MB/s"));
        assert_eq!(plan.disk_need_bytes, 22 * 1024 * 1024);
        assert_eq!(plan.disk_ok, Some(true));
        assert!(plan.disk_note.contains("10.0 GB free"));
        assert!(plan.power_note.contains("W"));
        assert!(plan.attention.contains("Stop first"));
        assert!(plan.cost_line.contains("20.0 MB"));
        assert!(plan.cost_line.contains("min"));
        assert!(plan.cost_line.contains("disk"));
        assert!(plan.cost_line.contains("one confirm before any byte moves"));
        assert!(plan.confirm_required);
        assert!(plan.ready);
        assert_eq!(plan.mode, "copy");
        assert!(plan.mode_note.contains("source stays"));
    }

    #[test]
    fn plan_uses_archive_for_no_git_and_blocks_low_disk() {
        let src = copy("homepc", "D:/assets/typex", 2 * 1024 * 1024 * 1024, 40, false);
        let plan = build(
            "p2",
            "typex",
            "homepc",
            "hub",
            "move",
            Some(&src),
            Some(0.5),
            vec!["main (profile running)".to_string()],
            vec![],
            DEFAULT_SPEED_MB_S,
            100,
        );
        assert_eq!(plan.method, "archive-zip");
        assert_eq!(plan.mode, "move");
        assert!(plan.mode_note.contains("source becomes archived"));
        assert_eq!(plan.disk_ok, Some(false));
        assert!(!plan.ready);
        assert!(plan.blockers.iter().any(|b| b.contains("Not enough free disk")));
        assert!(plan.blockers.iter().any(|b| b.contains("2.20 GB")));
        assert!(plan.attention.contains("main (profile running)"));
        assert!(plan.excludes.iter().any(|e| e == "node_modules"));
        assert!(plan.excludes.iter().any(|e| e == "target"));
    }

    #[test]
    fn plan_without_source_or_with_same_pc_is_blocked() {
        let no_src = build("p3", "demo", "a", "b", "copy", None, None, vec![], vec![], 20.0, 1);
        assert!(!no_src.ready);
        assert!(no_src.blockers.iter().any(|b| b.contains("No existing copy")));
        assert_eq!(no_src.disk_ok, None);
        assert!(no_src.cost_line.contains("free disk unknown"));

        let src = copy("pc1", "C:/demo", 1000, 1, false);
        let same = build("p4", "demo", "pc1", "PC1", "copy", Some(&src), Some(5.0), vec![], vec![], 20.0, 1);
        assert!(!same.ready);
        assert!(same.blockers.iter().any(|b| b.contains("same PC")));
    }

    #[test]
    fn learned_speed_changes_estimate_and_plan_shows_both_numbers() {
        let src = copy("homepc", "D:/work/demo", 80 * 1024 * 1024, 12, true);
        let slow = build(
            "p1",
            "demo",
            "homepc",
            "laptop",
            "copy",
            Some(&src),
            Some(10.0),
            vec![],
            vec![],
            DEFAULT_SPEED_MB_S,
            100,
        );
        assert_eq!(slow.est_seconds, 4);
        let fast = build(
            "p1",
            "demo",
            "homepc",
            "laptop",
            "copy",
            Some(&src),
            Some(10.0),
            vec![],
            vec![],
            40.0,
            100,
        );
        assert_eq!(fast.est_seconds, 2);
        assert!(fast.time_text.contains("40 MB/s"));

        let status = SpeedStatus {
            default_mb_s: DEFAULT_SPEED_MB_S,
            active_mb_s: 40.0,
            source: "learned".to_string(),
            note: "40 MB/s learned from the last real transfer".to_string(),
            learned_mb_s: Some(40.0),
            samples: 1,
            last: Some(SpeedComparison {
                project: "demo".to_string(),
                bytes: src.bytes,
                estimate_mb_s: 20.0,
                estimate_seconds: 4,
                actual_mb_s: 40.0,
                actual_seconds: 2.0,
                text: "Last transfer demo: estimate 4.0 s at 20 MB/s · actual 2.0 s at 40 MB/s".to_string(),
                recorded_at: 99,
            }),
            updated_at: 99,
        };
        let mut plan = fast;
        apply_speed_status(&mut plan, &status);
        assert_eq!(plan.speed_source, "learned");
        assert!(plan.speed_note.contains("learned"));
        let last = plan.last_actual.expect("last actual");
        assert!(last.text.contains("estimate 4.0 s at 20 MB/s"));
        assert!(last.text.contains("actual 2.0 s at 40 MB/s"));
    }

    #[test]
    fn state_file_project_path_is_found_for_sessions() {
        let dir = std::env::temp_dir().join(format!("fbx-plan-state-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let state = dir.join("state");
        let project = if cfg!(windows) { "C:/work/demo" } else { "/work/demo" };
        fs::write(
            &state,
            serde_json::json!({
                "projects": {
                    project: {
                        "name": "demo",
                        "accountId": "acct-a",
                        "sources": [{"localPath": project}]
                    }
                }
            })
            .to_string(),
        )
        .unwrap();
        assert!(state_mentions_project(&state, project));
        let other = if cfg!(windows) { "C:/work/other" } else { "/work/other" };
        assert!(!state_mentions_project(&state, other));
        let _ = fs::remove_dir_all(&dir);
    }
}
