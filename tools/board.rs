//! fbx-board: validate board/board.json and render the agent view and the website.
//!
//! Run:   cargo run --release --bin fbx-board
//! Check: cargo run --release --bin fbx-board -- --check
//!
//! Both views come from the same computed view model, so they always match.

use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;
use std::fs;
use std::process::ExitCode;

const BOARD_PATH: &str = "board/board.json";
const MD_PATH: &str = "docs/TASKS.md";
const HTML_PATH: &str = "docs/board.html";
const SUMMARY_PATH: &str = "site/src/board-summary.json";
const EPS: f64 = 0.001;

#[derive(Deserialize, Clone)]
struct Board {
    schema: u32,
    project: String,
    updated: String,
    start_date: String,
    hours_per_day: f64,
    buffer_pct: f64,
    days_per_week: f64,
    epics: Vec<Meta>,
    milestones: Vec<Meta>,
    tasks: Vec<Task>,
}

#[derive(Deserialize, Clone)]
struct Meta {
    id: String,
    name: String,
    #[serde(default)]
    goal: String,
}

#[derive(Deserialize, Clone)]
struct Task {
    id: String,
    title: String,
    epic: String,
    ms: String,
    req: String,
    status: String,
    days: f64,
    owner: String,
    #[serde(default)]
    deps: Vec<String>,
    done_when: String,
    #[serde(default)]
    optional: bool,
    #[serde(default)]
    claimed_by: String,
    #[serde(default)]
    claimed_at: String,
    #[serde(default)]
    blocked_reason: String,
    #[serde(default)]
    done_at: String,
}

#[derive(Serialize, Clone)]
struct Totals {
    tasks_total: usize,
    tasks_done: usize,
    tasks_optional_total: usize,
    tasks_optional_open: usize,
    days_done: f64,
    days_remaining_required: f64,
    days_remaining_optional: f64,
    days_with_buffer: f64,
    hours_remaining_required: f64,
    weeks_5: f64,
    weeks_3: f64,
    finish_5: String,
    finish_3: String,
    percent_done_days: f64,
    percent_done_tasks: f64,
}

#[derive(Serialize, Clone)]
struct GroupView {
    id: String,
    name: String,
    goal: String,
    tasks: usize,
    tasks_done: usize,
    days_total: f64,
    days_done: f64,
    days_remaining: f64,
    days_optional: f64,
    percent: f64,
}

#[derive(Serialize, Clone)]
struct ViewTask {
    id: String,
    title: String,
    epic: String,
    epic_name: String,
    ms: String,
    ms_name: String,
    req: String,
    status: String,
    column: String,
    days: f64,
    size: String,
    owner: String,
    deps: Vec<String>,
    done_when: String,
    optional: bool,
    claimed_by: String,
    claimed_at: String,
    blocked_reason: String,
    done_at: String,
    order: usize,
}

#[derive(Serialize, Clone)]
struct View {
    project: String,
    updated: String,
    start_date: String,
    hours_per_day: f64,
    buffer_pct: f64,
    days_per_week: f64,
    totals: Totals,
    next_task: Option<String>,
    human_queue: Vec<String>,
    milestones: Vec<GroupView>,
    epics: Vec<GroupView>,
    tasks: Vec<ViewTask>,
}

fn size_of(days: f64) -> &'static str {
    if days <= 0.5 {
        "S"
    } else if days <= 1.5 {
        "M"
    } else if days <= 3.0 {
        "L"
    } else {
        "XL"
    }
}

fn num(n: f64) -> String {
    if (n - n.round()).abs() < EPS {
        format!("{}", n.round() as i64)
    } else {
        format!("{:.1}", n)
    }
}

fn round1(n: f64) -> f64 {
    (n * 10.0).round() / 10.0
}

fn parse_date(s: &str) -> Option<(i64, u32, u32)> {
    let mut parts = s.split('-');
    let y: i64 = parts.next()?.parse().ok()?;
    let m: u32 = parts.next()?.parse().ok()?;
    let d: u32 = parts.next()?.parse().ok()?;
    if parts.next().is_some() || !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    Some((y, m, d))
}

fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (m as i64 + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let mut y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    if m <= 2 {
        y += 1;
    }
    (y, m as u32, d as u32)
}

fn add_days(start: &str, days: i64) -> String {
    match parse_date(start) {
        Some((y, m, d)) => {
            let (y, m, d) = civil_from_days(days_from_civil(y, m, d) + days);
            format!("{:04}-{:02}-{:02}", y, m, d)
        }
        None => start.to_string(),
    }
}

fn validate(board: &Board) -> Result<(), String> {
    let mut errors: Vec<String> = Vec::new();
    if board.schema != 1 {
        errors.push(format!("schema must be 1, got {}", board.schema));
    }
    if parse_date(&board.updated).is_none() {
        errors.push(format!("updated is not YYYY-MM-DD: {}", board.updated));
    }
    if parse_date(&board.start_date).is_none() {
        errors.push(format!("start_date is not YYYY-MM-DD: {}", board.start_date));
    }
    if board.hours_per_day <= 0.0 || board.days_per_week <= 0.0 || board.buffer_pct < 0.0 {
        errors.push("hours_per_day, days_per_week and buffer_pct must be positive".into());
    }
    let mut epic_seen: HashSet<&str> = HashSet::new();
    for e in &board.epics {
        if !epic_seen.insert(e.id.as_str()) {
            errors.push(format!("duplicate epic id {}", e.id));
        }
    }
    let mut ms_seen: HashSet<&str> = HashSet::new();
    for m in &board.milestones {
        if !ms_seen.insert(m.id.as_str()) {
            errors.push(format!("duplicate milestone id {}", m.id));
        }
    }
    let mut doing_agents: HashSet<&str> = HashSet::new();
    for t in &board.tasks {
        let agent = t.claimed_by.trim();
        if t.status == "doing" {
            if agent.is_empty() {
                errors.push(format!("{}: status doing needs claimed_by", t.id));
            } else if !doing_agents.insert(agent) {
                errors.push(format!(
                    "{}: agent {} already has a doing task (WIP limit is 1 doing task per agent)",
                    t.id, agent
                ));
            }
            if t.claimed_at.trim().is_empty() {
                errors.push(format!("{}: status doing needs claimed_at (YYYY-MM-DD)", t.id));
            }
        }
        if !agent.is_empty() {
            if agent.len() > 40
                || !agent
                    .chars()
                    .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.'))
            {
                errors.push(format!(
                    "{}: claimed_by must be 1-40 letters, digits, dot, dash or underscore",
                    t.id
                ));
            }
            if t.status == "todo" {
                errors.push(format!(
                    "{}: todo task has claimed_by {}; use --release first",
                    t.id, agent
                ));
            }
        }
        if !t.claimed_at.trim().is_empty() && parse_date(t.claimed_at.trim()).is_none() {
            errors.push(format!("{}: claimed_at is not YYYY-MM-DD: {}", t.id, t.claimed_at));
        }
        if t.status == "blocked" {
            if agent.is_empty() {
                errors.push(format!("{}: status blocked needs claimed_by", t.id));
            }
            if t.claimed_at.trim().is_empty() {
                errors.push(format!("{}: status blocked needs claimed_at (YYYY-MM-DD)", t.id));
            }
            if t.blocked_reason.trim().is_empty() {
                errors.push(format!("{}: status blocked needs blocked_reason", t.id));
            }
        }
        if !t.done_at.trim().is_empty() {
            if parse_date(t.done_at.trim()).is_none() {
                errors.push(format!("{}: done_at is not YYYY-MM-DD: {}", t.id, t.done_at));
            }
            if t.status != "done" {
                errors.push(format!("{}: done_at set but status is {}", t.id, t.status));
            }
        }
    }
    let epic_ids: HashSet<&str> = board.epics.iter().map(|e| e.id.as_str()).collect();
    let ms_ids: HashSet<&str> = board.milestones.iter().map(|m| m.id.as_str()).collect();
    let mut ids: HashSet<&str> = HashSet::new();
    for t in &board.tasks {
        if !ids.insert(t.id.as_str()) {
            errors.push(format!("{}: duplicate task id", t.id));
        }
        if !epic_ids.contains(t.epic.as_str()) {
            errors.push(format!("{}: unknown epic {}", t.id, t.epic));
        }
        if !ms_ids.contains(t.ms.as_str()) {
            errors.push(format!("{}: unknown milestone {}", t.id, t.ms));
        }
        if !["done", "todo", "doing", "blocked"].contains(&t.status.as_str()) {
            errors.push(format!("{}: bad status {}", t.id, t.status));
        }
        if !["agent", "human", "both"].contains(&t.owner.as_str()) {
            errors.push(format!("{}: bad owner {}", t.id, t.owner));
        }
        if t.days <= 0.0 {
            errors.push(format!("{}: days must be > 0", t.id));
        }
        if t.done_when.trim().is_empty() {
            errors.push(format!("{}: done_when is empty", t.id));
        }
    }
    for t in &board.tasks {
        for d in &t.deps {
            if d == &t.id {
                errors.push(format!("{}: depends on itself", t.id));
            } else if !ids.contains(d.as_str()) {
                errors.push(format!("{}: unknown dependency {}", t.id, d));
            }
        }
    }
    // Cycle check (Kahn): count tasks that can be resolved.
    let index: HashMap<&str, usize> = board
        .tasks
        .iter()
        .enumerate()
        .map(|(i, t)| (t.id.as_str(), i))
        .collect();
    let mut indeg: Vec<usize> = board.tasks.iter().map(|t| t.deps.len()).collect();
    let mut dependents: Vec<Vec<usize>> = vec![Vec::new(); board.tasks.len()];
    for (i, t) in board.tasks.iter().enumerate() {
        for d in &t.deps {
            if let Some(&j) = index.get(d.as_str()) {
                dependents[j].push(i);
            }
        }
    }
    let mut queue: Vec<usize> = indeg
        .iter()
        .enumerate()
        .filter(|(_, n)| **n == 0)
        .map(|(i, _)| i)
        .collect();
    let mut seen = 0usize;
    while let Some(i) = queue.pop() {
        seen += 1;
        for &k in &dependents[i] {
            indeg[k] -= 1;
            if indeg[k] == 0 {
                queue.push(k);
            }
        }
    }
    if seen != board.tasks.len() {
        errors.push("dependency cycle found".into());
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors.join("\n  "))
    }
}

fn column_of(t: &Task, done: &HashSet<&str>) -> &'static str {
    match t.status.as_str() {
        "done" => "done",
        "doing" => "doing",
        "blocked" => "blocked",
        _ => {
            if t.deps.iter().all(|d| done.contains(d.as_str())) {
                "ready"
            } else {
                "backlog"
            }
        }
    }
}

fn build_view(board: &Board) -> Result<View, String> {
    validate(board)?;
    let done_ids: HashSet<&str> = board
        .tasks
        .iter()
        .filter(|t| t.status == "done")
        .map(|t| t.id.as_str())
        .collect();
    let epic_names: HashMap<&str, &str> = board
        .epics
        .iter()
        .map(|e| (e.id.as_str(), e.name.as_str()))
        .collect();
    let ms_names: HashMap<&str, &str> = board
        .milestones
        .iter()
        .map(|m| (m.id.as_str(), m.name.as_str()))
        .collect();

    let tasks: Vec<ViewTask> = board
        .tasks
        .iter()
        .enumerate()
        .map(|(order, t)| ViewTask {
            id: t.id.clone(),
            title: t.title.clone(),
            epic: t.epic.clone(),
            epic_name: epic_names.get(t.epic.as_str()).copied().unwrap_or("").to_string(),
            ms: t.ms.clone(),
            ms_name: ms_names.get(t.ms.as_str()).copied().unwrap_or("").to_string(),
            req: t.req.clone(),
            status: t.status.clone(),
            column: column_of(t, &done_ids).to_string(),
            days: t.days,
            size: size_of(t.days).to_string(),
            owner: t.owner.clone(),
            deps: t.deps.clone(),
            done_when: t.done_when.clone(),
            optional: t.optional,
            claimed_by: t.claimed_by.trim().to_string(),
            claimed_at: t.claimed_at.trim().to_string(),
            blocked_reason: t.blocked_reason.trim().to_string(),
            done_at: t.done_at.trim().to_string(),
            order,
        })
        .collect();

    let next_task = tasks
        .iter()
        .find(|t| t.column == "ready" && !t.optional)
        .map(|t| t.id.clone());
    let human_queue: Vec<String> = tasks
        .iter()
        .filter(|t| t.column != "done" && t.owner == "human")
        .map(|t| t.id.clone())
        .collect();

    let days_done: f64 = tasks
        .iter()
        .filter(|t| t.column == "done" && !t.optional)
        .map(|t| t.days)
        .sum();
    let days_remaining_required: f64 = tasks
        .iter()
        .filter(|t| t.column != "done" && !t.optional)
        .map(|t| t.days)
        .sum();
    let days_remaining_optional: f64 = tasks
        .iter()
        .filter(|t| t.column != "done" && t.optional)
        .map(|t| t.days)
        .sum();
    let required: Vec<&ViewTask> = tasks.iter().filter(|t| !t.optional).collect();
    let tasks_total = required.len();
    let tasks_done = required.iter().filter(|t| t.column == "done").count();
    let tasks_optional_total = tasks.iter().filter(|t| t.optional).count();
    let tasks_optional_open = tasks
        .iter()
        .filter(|t| t.optional && t.column != "done")
        .count();
    let days_with_buffer =
        round1(days_remaining_required * (1.0 + board.buffer_pct / 100.0));
    let weeks_5 = days_with_buffer / board.days_per_week;
    let weeks_3 = days_with_buffer / 3.0;
    let finish_5 = add_days(&board.start_date, (weeks_5 * 7.0).round() as i64);
    let finish_3 = add_days(&board.start_date, (weeks_3 * 7.0).round() as i64);
    let spent_scope = days_done + days_remaining_required;
    let percent_done_days = if spent_scope > 0.0 {
        round1(100.0 * days_done / spent_scope)
    } else {
        0.0
    };
    let percent_done_tasks = if tasks_total > 0 {
        round1(100.0 * tasks_done as f64 / tasks_total as f64)
    } else {
        0.0
    };

    let totals = Totals {
        tasks_total,
        tasks_done,
        tasks_optional_total,
        tasks_optional_open,
        days_done: round1(days_done),
        days_remaining_required: round1(days_remaining_required),
        days_remaining_optional: round1(days_remaining_optional),
        days_with_buffer,
        hours_remaining_required: round1(days_remaining_required * board.hours_per_day),
        weeks_5: round1(weeks_5),
        weeks_3: round1(weeks_3),
        finish_5,
        finish_3,
        percent_done_days,
        percent_done_tasks,
    };

    let mut milestones: Vec<GroupView> = board
        .milestones
        .iter()
        .map(|m| GroupView {
            id: m.id.clone(),
            name: m.name.clone(),
            goal: m.goal.clone(),
            tasks: 0,
            tasks_done: 0,
            days_total: 0.0,
            days_done: 0.0,
            days_remaining: 0.0,
            days_optional: 0.0,
            percent: 0.0,
        })
        .collect();
    let mut epics: Vec<GroupView> = board
        .epics
        .iter()
        .map(|e| GroupView {
            id: e.id.clone(),
            name: e.name.clone(),
            goal: String::new(),
            tasks: 0,
            tasks_done: 0,
            days_total: 0.0,
            days_done: 0.0,
            days_remaining: 0.0,
            days_optional: 0.0,
            percent: 0.0,
        })
        .collect();
    let ms_index: HashMap<&str, usize> = board
        .milestones
        .iter()
        .enumerate()
        .map(|(i, m)| (m.id.as_str(), i))
        .collect();
    let epic_index: HashMap<&str, usize> = board
        .epics
        .iter()
        .enumerate()
        .map(|(i, e)| (e.id.as_str(), i))
        .collect();
    for t in &tasks {
        for (map, key, group) in [
            (&ms_index, t.ms.as_str(), &mut milestones),
            (&epic_index, t.epic.as_str(), &mut epics),
        ] {
            if let Some(&i) = map.get(key) {
                let g = &mut group[i];
                if t.optional {
                    if t.column != "done" {
                        g.days_optional += t.days;
                    }
                } else {
                    g.tasks += 1;
                    g.days_total += t.days;
                    if t.column == "done" {
                        g.tasks_done += 1;
                        g.days_done += t.days;
                    } else {
                        g.days_remaining += t.days;
                    }
                }
            }
        }
    }
    for group in milestones.iter_mut().chain(epics.iter_mut()) {
        group.days_total = round1(group.days_total);
        group.days_done = round1(group.days_done);
        group.days_remaining = round1(group.days_remaining);
        group.days_optional = round1(group.days_optional);
        group.percent = if group.days_total > 0.0 {
            round1(100.0 * group.days_done / group.days_total)
        } else {
            0.0
        };
    }

    Ok(View {
        project: board.project.clone(),
        updated: board.updated.clone(),
        start_date: board.start_date.clone(),
        hours_per_day: board.hours_per_day,
        buffer_pct: board.buffer_pct,
        days_per_week: board.days_per_week,
        totals,
        next_task,
        human_queue,
        milestones,
        epics,
        tasks,
    })
}

fn render_task_md(out: &mut String, t: &ViewTask, next: bool) {
    let mark = if t.column == "done" { "x" } else { " " };
    let flag = if next { " **NEXT**" } else { "" };
    let _ = writeln!(out, "### [{}] {} - {}{}", mark, t.id, t.title, flag);
    let optional = if t.optional { " - **optional**" } else { "" };
    let _ = writeln!(
        out,
        "- **Size:** {} - {} focused day{} - **Owner:** {} - **Milestone:** {} {} - **Epic:** {} {}{}",
        t.size,
        num(t.days),
        if (t.days - 1.0).abs() < 0.001 { "" } else { "s" },
        t.owner,
        t.ms,
        t.ms_name,
        t.epic,
        t.epic_name,
        optional
    );
    let deps = if t.deps.is_empty() {
        "none".to_string()
    } else {
        t.deps.join(", ")
    };
    let _ = writeln!(out, "- **Needs:** {} - **After:** {}", t.req, deps);
    if !t.claimed_by.is_empty() {
        let mut claim = format!("**Claimed by:** {}", t.claimed_by);
        if !t.claimed_at.is_empty() {
            let _ = write!(claim, " since {}", t.claimed_at);
        }
        if !t.done_at.is_empty() {
            let _ = write!(claim, " - done {}", t.done_at);
        }
        let _ = writeln!(out, "- {}", claim);
    }
    if !t.blocked_reason.is_empty() {
        let _ = writeln!(out, "- **Blocked:** {}", t.blocked_reason);
    }
    let _ = writeln!(out, "- **Done when:** {}", t.done_when);
    out.push('\n');
}

fn render_site_summary(view: &View) -> String {
    let milestones: Vec<serde_json::Value> = view
        .milestones
        .iter()
        .filter(|m| m.tasks > 0)
        .map(|m| {
            serde_json::json!({
                "id": &m.id,
                "name": &m.name,
                "tasks_done": m.tasks_done,
                "tasks": m.tasks,
                "days_remaining": m.days_remaining,
                "percent": m.percent,
            })
        })
        .collect();
    let milestones_total = milestones.len();
    let milestones_done = view
        .milestones
        .iter()
        .filter(|m| m.tasks > 0 && m.tasks_done == m.tasks)
        .count();
    let summary = serde_json::json!({
        "updated": &view.updated,
        "tasks_done": view.totals.tasks_done,
        "tasks_total": view.totals.tasks_total,
        "percent_tasks_done": view.totals.percent_done_tasks,
        "days_done": view.totals.days_done,
        "days_remaining": view.totals.days_remaining_required,
        "milestones_done": milestones_done,
        "milestones_total": milestones_total,
        "milestones": milestones,
    });
    format!(
        "{}\n",
        serde_json::to_string_pretty(&summary).unwrap_or_default()
    )
}

fn render_markdown(view: &View) -> String {
    let mut out = String::new();
    out.push_str("# Bufferx board - agent view\n\n");
    let _ = writeln!(
        out,
        "> Generated from `board/board.json` on {}. Do not edit this file by hand; edit the JSON and run `cargo run --release --bin fbx-board`. Human view: [board.html](board.html). Rules: [BOARD.md](BOARD.md).",
        view.updated
    );
    out.push('\n');

    let t = &view.totals;
    out.push_str("## Now\n\n");
    if let Some(id) = &view.next_task {
        if let Some(task) = view.tasks.iter().find(|x| &x.id == id) {
            let _ = writeln!(
                out,
                "**Next up:** {} - {} ({} focused day{}). Pick a Ready card and claim it. WIP limit: 1 Doing card per agent.",
                task.id,
                task.title,
                num(task.days),
                if (task.days - 1.0).abs() < 0.001 { "" } else { "s" }
            );
        }
    } else {
        out.push_str("**Next up:** nothing is ready. Clear a Blocked task or add a task.\n");
    }
    let _ = writeln!(
        out,
        "\n- Required progress: **{}/{} tasks** ({:.1}%), **{} of {} focused days** done.",
        t.tasks_done, t.tasks_total, t.percent_done_tasks, num(t.days_done), num(t.days_done + t.days_remaining_required)
    );
    let _ = writeln!(
        out,
        "- Work left (required): **{} focused days** ({} hours at {} h/day).",
        num(t.days_remaining_required), num(t.hours_remaining_required), num(view.hours_per_day)
    );
    let _ = writeln!(
        out,
        "- With a {}% buffer: **{} focused days**. At {} focused days/week: **{} weeks**, finish about **{}**.",
        num(view.buffer_pct), num(t.days_with_buffer), num(view.days_per_week), num(t.weeks_5), t.finish_5
    );
    let _ = writeln!(
        out,
        "- At 3 focused days/week: **{} weeks**, finish about **{}**.",
        num(t.weeks_3), t.finish_3
    );
    let _ = writeln!(
        out,
        "- Optional work: {} days ({} open tasks), not counted above.",
        num(t.days_remaining_optional), t.tasks_optional_open
    );
    out.push('\n');

    out.push_str("## How to use this board\n\n");
    out.push_str("Read [AGENTS.md](../AGENTS.md) and [BOARD.md](BOARD.md) for the full multi-agent rules.\n\n");
    out.push_str("1. Read [SPEC.md](SPEC.md) section 5.1 (honest use) before any task. If a task conflicts with it, stop and update the spec.\n");
    out.push_str("2. Pick a **Ready** task whose owner is `agent` (or `both` only when the user is present). Never pull `owner: human`; those are under Needs you.\n");
    out.push_str("3. Claim it before you code: `cargo run --release --bin fbx-board -- --claim <id> --agent <name>`. This sets `doing`, `claimed_by` and `claimed_at`. One Doing card per agent. Run the same `--claim` again to resume your own Blocked card.\n");
    out.push_str("4. Work only on your claimed card and its files. Do not edit another agent's claimed card or claim. Check its **Done when** line and update the matching FR status in SPEC.md when the work proves it.\n");
    out.push_str("5. Finish with `--done <id> --agent <name>` (sets `done` and `done_at`). If blocked, use `--block <id> --agent <name> --reason \"...\"`; you may claim another Ready card while blocked. If you stop, use `--release <id> --agent <name>` (only the owner can release). Add a new task if you found new work.\n");
    out.push_str("6. Run `cargo run --release --bin fbx-board`, then `cargo run --release --bin fbx-board -- --check`, and the checks in AGENTS.md. The generator also writes `site/src/board-summary.json` for the public site.\n");
    out.push_str("7. Commit the JSON, SPEC.md, TASKS.md, board.html and site/src/board-summary.json together; if totals changed, run `bun tools/build-site.js` and include `site/dist`. Never edit TASKS.md, board.html or board-summary.json by hand. Do not commit profiles, tokens, secrets or target.\n\n");

    out.push_str("## Needs you (owner: human)\n\n");
    if view.human_queue.is_empty() {
        out.push_str("Nothing needs you alone right now.\n\n");
    } else {
        for id in &view.human_queue {
            if let Some(task) = view.tasks.iter().find(|x| &x.id == id) {
                let _ = writeln!(
                    out,
                    "- **{}** - {} ({} {} - {} d){}\n  - Done when: {}",
                    task.id,
                    task.title,
                    task.ms,
                    task.ms_name,
                    num(task.days),
                    if task.optional { " - optional" } else { "" },
                    task.done_when
                );
            }
        }
        out.push('\n');
    }

    out.push_str("## Milestones\n\n");
    out.push_str("| ID | Milestone | Tasks | Done days | Left (days) | Optional | Progress | Goal |\n|---|---|---|---|---|---|---|---|\n");
    for m in &view.milestones {
        let opt = if m.days_optional > 0.0 {
            format!("{} d", num(m.days_optional))
        } else {
            "-".to_string()
        };
        let _ = writeln!(
            out,
            "| {} | {} | {}/{} | {} | {} | {} | {:.0}% | {} |",
            m.id, m.name, m.tasks_done, m.tasks, num(m.days_done), num(m.days_remaining), opt, m.percent, m.goal
        );
    }
    out.push('\n');

    out.push_str("## Epics\n\n");
    out.push_str("| ID | Epic | Tasks | Left (days) | Optional | Progress |\n|---|---|---|---|---|---|\n");
    for e in &view.epics {
        let opt = if e.days_optional > 0.0 {
            format!("{} d", num(e.days_optional))
        } else {
            "-".to_string()
        };
        let _ = writeln!(
            out,
            "| {} | {} | {}/{} | {} | {} | {:.0}% |",
            e.id, e.name, e.tasks_done, e.tasks, num(e.days_remaining), opt, e.percent
        );
    }
    out.push('\n');

    let sections: [(&str, &str, &str); 5] = [
        ("ready", "Ready - pull next", "Dependencies are done. Claim a card with fbx-board --claim. One Doing card per agent."),
        ("doing", "Doing - one per agent", "Claimed cards in progress. Each agent has at most one Doing card."),
        ("blocked", "Blocked - waiting on a person or answer", "Read Blocked. Release the card if you stop work on it."),
        ("backlog", "Backlog - waiting on other tasks", "Becomes Ready when its After tasks are done."),
        ("done", "Done - proven", "Done when its acceptance line was true."),
    ];
    for (key, title, hint) in sections {
        let items: Vec<&ViewTask> = view
            .tasks
            .iter()
            .filter(|x| x.column == key)
            .collect();
        let days: f64 = items.iter().filter(|x| !x.optional).map(|x| x.days).sum();
        let _ = writeln!(
            out,
            "## {} ({} tasks, {} required days)\n\n> {}\n",
            title,
            items.len(),
            num(days),
            hint
        );
        if items.is_empty() {
            out.push_str("_No cards here._\n\n");
        }
        for item in items {
            let next = view.next_task.as_deref() == Some(item.id.as_str());
            render_task_md(&mut out, item, next);
        }
    }
    out
}

fn render_html(view: &View) -> Result<String, String> {
    let json = serde_json::to_string(view).map_err(|e| e.to_string())?;
    let safe_json = json
        .replace('<', "\\u003c")
        .replace('>', "\\u003e")
        .replace('&', "\\u0026");
    let template = r###"<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>Bufferx Board</title>
<style>
:root{--bg:#0b0d14;--panel:#131622;--panel2:#181c2b;--line:#272c40;--text:#e6e8f2;--muted:#9aa1b9;--dim:#6f7690;--blue:#7aa2f7;--green:#3ecf8e;--amber:#e0af68;--red:#f7768e;--purple:#bb9af7;--cyan:#2ac3de;--radius:14px;--shadow:0 8px 24px rgba(0,0,0,.28)}
*{box-sizing:border-box}
html{scroll-behavior:smooth}
body{margin:0;background:radial-gradient(1200px 600px at 15% -10%,#1a2140 0,transparent 60%),radial-gradient(900px 400px at 100% 0,#1c1838 0,transparent 55%),var(--bg);color:var(--text);font:15px/1.5 -apple-system,BlinkMacSystemFont,"Segoe UI",Inter,Roboto,Helvetica,Arial,sans-serif;min-height:100vh}
.mono,.tid,.tag,.badge{font-family:ui-monospace,SFMono-Regular,Consolas,"Liberation Mono",Menlo,monospace}
.top{display:flex;flex-wrap:wrap;gap:16px;align-items:center;justify-content:space-between;padding:22px 28px;border-bottom:1px solid var(--line);background:rgba(11,13,20,.82);backdrop-filter:blur(8px);position:sticky;top:0;z-index:10}
.brand{display:flex;gap:14px;align-items:center}
.logo{width:42px;height:42px;border-radius:12px;display:grid;place-items:center;font-weight:800;letter-spacing:-.5px;color:#0b0d14;background:linear-gradient(135deg,#7aa2f7,#3ecf8e);box-shadow:0 6px 18px rgba(122,162,247,.35)}
h1{margin:0;font-size:20px;letter-spacing:-.2px}
.top p{margin:2px 0 0;color:var(--muted);font-size:13px}
.pills{display:flex;gap:8px;flex-wrap:wrap}
.pill{font-size:12px;color:var(--muted);border:1px solid var(--line);background:var(--panel);padding:6px 10px;border-radius:999px}
.wrap{max-width:1680px;margin:0 auto;padding:24px 28px 60px}
.stats{display:grid;grid-template-columns:repeat(auto-fit,minmax(168px,1fr));gap:12px;margin-bottom:16px}
.stat{background:var(--panel);border:1px solid var(--line);border-radius:var(--radius);padding:14px 16px;box-shadow:var(--shadow)}
.stat .k{font-size:12px;color:var(--muted);text-transform:uppercase;letter-spacing:.06em}
.stat .v{font-size:24px;font-weight:750;letter-spacing:-.4px;margin:4px 0 2px}
.stat .s{font-size:12px;color:var(--dim)}
.grid2{display:grid;grid-template-columns:minmax(0,1.5fr) minmax(0,1fr);gap:16px;margin-bottom:16px}
@media(max-width:1000px){.grid2{grid-template-columns:1fr}}
.panel{background:var(--panel);border:1px solid var(--line);border-radius:var(--radius);padding:18px 20px;box-shadow:var(--shadow)}
.eyebrow{font-size:11px;color:var(--muted);text-transform:uppercase;letter-spacing:.1em;font-weight:650}
.big{font-size:26px;font-weight:760;letter-spacing:-.5px;margin:6px 0 6px}
.big span{font-size:14px;font-weight:500;color:var(--muted);letter-spacing:0}
.panel p{margin:8px 0;color:var(--muted)}
.panel p b{color:var(--text)}
.chips{display:flex;gap:8px;flex-wrap:wrap;margin-top:12px}
.chip{font-size:12px;color:var(--muted);background:var(--panel2);border:1px solid var(--line);border-radius:999px;padding:4px 10px}
.bar{height:10px;border-radius:999px;background:#1c2133;overflow:hidden;border:1px solid var(--line)}
.bar i{display:block;height:100%;border-radius:999px;background:linear-gradient(90deg,#7aa2f7,#3ecf8e)}
.bar.small{height:7px}.bar.tiny{height:5px}
.progress-line{display:flex;align-items:center;gap:12px;margin-top:14px}
.progress-line .bar{flex:1}
.progress-line b{font-variant-numeric:tabular-nums;font-size:13px}
.next-card{display:flex;gap:14px;align-items:flex-start}
.next-card h2{margin:4px 0 6px;font-size:18px;letter-spacing:-.2px}
.badge{display:inline-block;font-size:10.5px;font-weight:700;letter-spacing:.05em;padding:3px 7px;border-radius:6px;border:1px solid var(--line);background:var(--panel2);color:var(--muted);white-space:nowrap}
.next-badge{color:#07130d;background:var(--green);border-color:transparent}
.opt-badge{color:#2b1d05;background:var(--amber);border-color:transparent}
.size{color:var(--blue)}
.sec-head{display:flex;align-items:end;justify-content:space-between;gap:12px;margin:22px 0 10px;flex-wrap:wrap}
.sec-head h2{margin:0;font-size:17px;letter-spacing:-.1px}
.sec-head .hint{color:var(--muted);font-size:13px;margin-top:2px}
.milestones{display:grid;grid-template-columns:repeat(auto-fit,minmax(230px,1fr));gap:10px}
.ms-card{background:var(--panel);border:1px solid var(--line);border-radius:12px;padding:12px 14px;box-shadow:var(--shadow)}
.ms-card.ms-opt{opacity:.85;border-style:dashed}
.ms-top{display:flex;justify-content:space-between;color:var(--muted);font-size:12px}
.ms-id{font-weight:700;color:var(--text)}
.ms-name{font-weight:650;margin-top:4px}
.ms-goal{font-size:12px;color:var(--muted);min-height:32px;margin:2px 0 8px}
.ms-foot{display:flex;justify-content:space-between;font-size:12px;color:var(--muted);margin-top:6px}
.ms-foot .opt{color:var(--amber)}
.filters{display:flex;gap:10px;flex-wrap:wrap;align-items:center;background:var(--panel);border:1px solid var(--line);border-radius:var(--radius);padding:12px 14px;margin:22px 0 14px;box-shadow:var(--shadow)}
.filters input[type=search],.filters select{background:var(--panel2);color:var(--text);border:1px solid var(--line);border-radius:9px;padding:8px 10px;font:inherit;font-size:13px;outline:none}
.filters input[type=search]{flex:1;min-width:200px}
.filters input[type=search]:focus,.filters select:focus{border-color:var(--blue)}
.filters label{display:flex;gap:6px;align-items:center;color:var(--muted);font-size:13px;cursor:pointer;user-select:none}
.filters button{background:var(--panel2);color:var(--muted);border:1px solid var(--line);border-radius:9px;padding:8px 12px;font:inherit;font-size:13px;cursor:pointer}
.filters button:hover{color:var(--text);border-color:var(--blue)}
.board{display:grid;grid-template-columns:repeat(5,minmax(255px,1fr));gap:12px;align-items:start;overflow-x:auto;padding-bottom:8px}
.col{background:rgba(19,22,34,.72);border:1px solid var(--line);border-radius:var(--radius);padding:10px;min-height:140px}
.col-head{display:flex;justify-content:space-between;gap:8px;align-items:flex-start;padding:4px 4px 10px}
.col-head h3{margin:0;font-size:14px;letter-spacing:.02em}
.col-head .hint{display:block;font-size:11.5px;color:var(--dim);margin-top:2px}
.count{font-size:12px;color:var(--muted);white-space:nowrap;background:var(--panel2);border:1px solid var(--line);border-radius:999px;padding:3px 8px}
.cards{display:flex;flex-direction:column;gap:9px}
.card{position:relative;background:var(--panel2);border:1px solid var(--line);border-left:3px solid var(--e,#7aa2f7);border-radius:10px;padding:11px 12px 10px;box-shadow:0 3px 10px rgba(0,0,0,.18)}
.card.is-done{opacity:.72}
.card.optional{border-style:dashed;border-left-style:solid}
.card-top{display:flex;justify-content:space-between;gap:8px;align-items:center}
.tid{font-size:11.5px;color:var(--muted);font-weight:700;letter-spacing:.03em}
.card h4{margin:6px 0 4px;font-size:13.5px;line-height:1.35;font-weight:650;letter-spacing:-.05px}
.card-meta{display:flex;justify-content:space-between;gap:8px;font-size:11.5px;color:var(--dim);margin-bottom:6px}
.tags{display:flex;gap:4px;flex-wrap:wrap}
.tag{font-size:10.5px;color:var(--muted);background:rgba(255,255,255,.03);border:1px solid var(--line);border-radius:5px;padding:1px 5px}
.tag.req{color:#a9c4ff}
.tag.dep{color:var(--amber)}
.done-when{margin:7px 0 0;font-size:11.5px;line-height:1.45;color:var(--muted)}
.done-when b{color:var(--dim);font-weight:600}
.done-when a{color:#7dcfff;text-decoration:underline;overflow-wrap:anywhere}
.empty{color:var(--dim);font-size:12.5px;padding:10px 4px;font-style:italic}
.col-doing{border-color:rgba(122,162,247,.45)}
.col-ready{border-color:rgba(62,207,142,.4)}
.col-blocked{border-color:rgba(247,118,142,.4)}
.col-done{border-color:rgba(111,118,144,.35)}
.side-grid{display:grid;grid-template-columns:minmax(0,1fr) minmax(0,1fr);gap:16px;margin-top:22px}
@media(max-width:1000px){.side-grid{grid-template-columns:1fr}}
.panel h3{margin:0 0 4px;font-size:15px}
.panel-sub{color:var(--muted);font-size:12.5px;margin:0 0 12px}
.queue-item{display:grid;grid-template-columns:auto 1fr auto;gap:10px;align-items:baseline;padding:8px 0;border-bottom:1px solid var(--line);font-size:13px}
.queue-item:last-child{border-bottom:0}
.qtitle{line-height:1.35}
.qmeta{color:var(--dim);font-size:11.5px;white-space:nowrap}
.epic-row{padding:7px 0;border-bottom:1px solid var(--line)}
.epic-row:last-child{border-bottom:0}
.epic-top{display:flex;justify-content:space-between;gap:10px;font-size:12.5px;margin-bottom:5px}
.epic-top span:last-child{color:var(--dim);white-space:nowrap;font-variant-numeric:tabular-nums}
.dot{display:inline-block;width:8px;height:8px;border-radius:50%;margin-right:6px}
footer{color:var(--dim);font-size:12px;padding:0 28px 30px;max-width:1680px;margin:0 auto}
footer code{color:var(--muted)}
@media(max-width:700px){.top{padding:16px}.wrap{padding:16px 14px 40px}.board{grid-template-columns:repeat(5,minmax(240px,86vw))}.big{font-size:22px}}
@media print{.top{position:static}.filters{display:none}.board{grid-template-columns:repeat(5,1fr)}body{background:#fff;color:#111}.panel,.card,.stat,.ms-card{box-shadow:none}}
</style>
</head>
<body>
<header class="top">
  <div class="brand">
    <div class="logo">Bx</div>
    <div>
      <h1>Bufferx Board</h1>
      <p id="updated"></p>
    </div>
  </div>
  <div class="pills">
    <span class="pill">source: board/board.json</span>
    <span class="pill">generated: TASKS.md + board.html</span>
    <span class="pill">WIP limit: 1 per agent</span>
  </div>
</header>
<div class="wrap">
  <section class="stats" id="stats"></section>
  <section class="grid2">
    <div class="panel" id="estimate"></div>
    <div class="panel" id="next"></div>
  </section>
  <div class="sec-head">
    <div><h2>Milestones</h2><div class="hint">Required days only. Optional scope is shown in amber.</div></div>
  </div>
  <section class="milestones" id="milestones"></section>
  <section class="filters" aria-label="Filters">
    <input type="search" id="f-q" placeholder="Search id, title, requirement, done when..." aria-label="Search">
    <select id="f-ms" aria-label="Milestone"><option value="all">All milestones</option></select>
    <select id="f-epic" aria-label="Epic"><option value="all">All epics</option></select>
    <select id="f-owner" aria-label="Owner"><option value="all">All owners</option><option value="agent">Agent</option><option value="human">Human</option><option value="both">Both</option></select>
    <select id="f-agent" aria-label="Agent"><option value="all">All agents</option></select>
    <label><input type="checkbox" id="f-hidedone"> Hide done</label>
    <label><input type="checkbox" id="f-hideopt"> Hide optional</label>
    <button type="button" id="f-reset">Reset</button>
  </section>
  <section class="board" id="board" aria-label="Kanban board"></section>
  <section class="side-grid">
    <div class="panel" id="human"></div>
    <div class="panel" id="epics"></div>
  </section>
</div>
<footer>
  Generated from <code>board/board.json</code>. Edit the JSON, then run <code>cargo run --release --bin fbx-board</code>. Agent view: <code>docs/TASKS.md</code>. One focused day = <span id="f-hours"></span> hours; buffer <span id="f-buffer"></span>%; headline estimate at <span id="f-dpw"></span> focused days per week.
</footer>
<script id="board-data" type="application/json">__BOARD_DATA__</script>
<script>
(function () {
  'use strict';
  var DATA = JSON.parse(document.getElementById('board-data').textContent);
  var EPIC_COLORS = {E0:'#6b7280',E1:'#f7768e',E2:'#7aa2f7',E3:'#2ac3de',E4:'#bb9af7',E5:'#3ecf8e',E6:'#e0af68',E7:'#ff9e64',E8:'#f7768e',E9:'#7dcfff',E10:'#73daca',E11:'#565f89',E12:'#a9b1d6'};
  var COLS = [
    {key:'backlog', title:'Backlog', hint:'Waiting on other tasks'},
    {key:'ready', title:'Ready', hint:'Claim a card. WIP 1 per agent'},
    {key:'doing', title:'Doing', hint:'One claimed task per agent'},
    {key:'blocked', title:'Blocked', hint:'Waiting on a person or answer'},
    {key:'done', title:'Done', hint:'Done when proven'}
  ];
  var state = {q:'', ms:'all', epic:'all', owner:'all', agent:'all', hideDone:false, hideOptional:false};
  function $(id) { return document.getElementById(id); }
  function esc(s) { return String(s == null ? '' : s).replace(/[&<>"']/g, function (c) { return {'&':'&amp;','<':'&lt;','>':'&gt;','"':'&quot;',"'":'&#39;'}[c]; }); }
  function linkify(s) {
    return esc(s).replace(/https?:\/\/[^\s<>"']+/g, function (url) {
      var trail = '';
      while (/[.,;:!?)]$/.test(url)) { trail = url.slice(-1) + trail; url = url.slice(0, -1); }
      return '<a href="' + url + '" target="_blank" rel="noopener noreferrer">' + url + '</a>' + trail;
    });
  }
  function fmt(n) { n = Number(n || 0); return Math.abs(n - Math.round(n)) < 0.001 ? String(Math.round(n)) : n.toFixed(1); }
  function monthLabel(iso) {
    var p = String(iso).split('-'); if (p.length !== 3) return iso;
    var d = new Date(Number(p[0]), Number(p[1]) - 1, Number(p[2]));
    if (isNaN(d.getTime())) return iso;
    return d.toLocaleDateString('en-US', {year:'numeric', month:'short', day:'numeric'});
  }
  function stat(k, v, s) { return '<div class="stat"><div class="k">' + esc(k) + '</div><div class="v">' + esc(v) + '</div><div class="s">' + esc(s) + '</div></div>'; }
  function renderHead() {
    $('updated').textContent = DATA.project + ' - updated ' + DATA.updated + ' - start ' + DATA.start_date;
    $('f-hours').textContent = fmt(DATA.hours_per_day);
    $('f-buffer').textContent = fmt(DATA.buffer_pct);
    $('f-dpw').textContent = fmt(DATA.days_per_week);
  }
  function renderStats() {
    var T = DATA.totals;
    $('stats').innerHTML = [
      stat('Required tasks', T.tasks_done + ' / ' + T.tasks_total, fmt(T.percent_done_tasks) + '% done'),
      stat('Work left', fmt(T.days_remaining_required) + ' d', fmt(T.hours_remaining_required) + ' focused hours'),
      stat('With buffer', fmt(T.days_with_buffer) + ' d', '+' + fmt(DATA.buffer_pct) + '% buffer'),
      stat('At ' + fmt(DATA.days_per_week) + ' days/week', fmt(T.weeks_5) + ' weeks', 'finish about ' + monthLabel(T.finish_5)),
      stat('At 3 days/week', fmt(T.weeks_3) + ' weeks', 'finish about ' + monthLabel(T.finish_3)),
      stat('Optional scope', fmt(T.days_remaining_optional) + ' d', T.tasks_optional_open + ' tasks, not in total')
    ].join('');
  }
  function renderEstimate() {
    var T = DATA.totals;
    var html = '<div class="eyebrow">Estimated remaining</div>';
    html += '<div class="big">' + fmt(T.days_remaining_required) + ' focused days <span>left in required scope</span></div>';
    html += '<p>One focused day = ' + fmt(DATA.hours_per_day) + ' hours. With a ' + fmt(DATA.buffer_pct) + '% buffer = <b>' + fmt(T.days_with_buffer) + ' focused days</b>.</p>';
    html += '<p>At <b>' + fmt(DATA.days_per_week) + ' focused days per week</b> (Mon-Fri): <b>' + fmt(T.weeks_5) + ' weeks</b>, finish about <b>' + esc(monthLabel(T.finish_5)) + '</b> (' + esc(T.finish_5) + ').</p>';
    html += '<p>At 3 focused days per week: <b>' + fmt(T.weeks_3) + ' weeks</b>, finish about <b>' + esc(monthLabel(T.finish_3)) + '</b> (' + esc(T.finish_3) + ').</p>';
    html += '<div class="progress-line"><div class="bar"><i style="width:' + Math.max(0, Math.min(100, T.percent_done_days)) + '%"></i></div><b>' + fmt(T.percent_done_days) + '% of required days done</b></div>';
    var activeAgents = {}; DATA.tasks.forEach(function (t) { if (t.column === 'doing' && t.claimed_by) activeAgents[t.claimed_by] = 1; });
    var agentNames = Object.keys(activeAgents);
    html += '<div class="chips"><span class="chip">' + fmt(T.days_done) + ' focused days done</span><span class="chip">WIP 1 per agent</span><span class="chip">' + agentNames.length + ' active agent' + (agentNames.length === 1 ? '' : 's') + '</span><span class="chip">' + T.tasks_total + ' required tasks</span><span class="chip">' + T.tasks_optional_total + ' optional tasks</span></div>';
    $('estimate').innerHTML = html;
  }
  function msLabel(id) { var m = DATA.milestones.find(function (x) { return x.id === id; }); return m ? m.id + ' ' + m.name : id; }
  function renderNext() {
    var t = DATA.tasks.find(function (x) { return x.id === DATA.next_task; });
    if (!t) { $('next').innerHTML = '<div class="eyebrow">Next up</div><div class="big">Nothing ready</div><p>Clear a blocked task or add a task to the board.</p>'; return; }
    $('next').innerHTML = '<div class="eyebrow">Pull next - top of Ready</div>' +
      '<div class="next-card"><span class="badge next-badge">NEXT</span><div><h2>' + esc(t.id) + ' - ' + esc(t.title) + '</h2>' +
      '<p><b>Done when:</b> ' + esc(t.done_when) + '</p>' +
      '<div class="tags"><span class="tag req">' + esc(t.req) + '</span><span class="tag">' + esc(msLabel(t.ms)) + '</span><span class="tag">owner: ' + esc(t.owner) + '</span><span class="tag">' + esc(t.size) + ' - ' + fmt(t.days) + ' d</span>' + (t.deps.length ? '<span class="tag dep">after ' + esc(t.deps.join(', ')) + '</span>' : '') + '</div></div></div>';
  }
  function renderMilestones() {
    $('milestones').innerHTML = DATA.milestones.map(function (m) {
      var pct = Math.max(0, Math.min(100, Math.round(m.percent)));
      var opt = m.days_optional > 0 ? '<span class="opt">optional ' + fmt(m.days_optional) + ' d</span>' : '';
      var left = m.days_total > 0 || m.days_remaining > 0 ? fmt(m.days_remaining) + ' d left' : 'optional only';
      if (m.days_optional > 0 && m.days_total === 0) {
        return '<div class="ms-card ms-opt"><div class="ms-top"><span class="ms-id">' + esc(m.id) + '</span><span>' + m.tasks_done + '/' + m.tasks + ' tasks</span></div><div class="ms-name">' + esc(m.name) + '</div><div class="ms-goal">' + esc(m.goal) + '</div><div class="ms-foot"><span>' + esc(left) + '</span>' + opt + '</div></div>';
      }
      return '<div class="ms-card"><div class="ms-top"><span class="ms-id">' + esc(m.id) + '</span><span>' + m.tasks_done + '/' + m.tasks + ' tasks</span></div><div class="ms-name">' + esc(m.name) + '</div><div class="ms-goal">' + esc(m.goal) + '</div><div class="bar small"><i style="width:' + pct + '%"></i></div><div class="ms-foot"><span>' + esc(left) + '</span>' + opt + '</div></div>';
    }).join('');
  }
  function visible(t) {
    if (state.hideDone && t.column === 'done') return false;
    if (state.hideOptional && t.optional) return false;
    if (state.ms !== 'all' && t.ms !== state.ms) return false;
    if (state.epic !== 'all' && t.epic !== state.epic) return false;
    if (state.owner !== 'all' && t.owner !== state.owner) return false;
    if (state.agent !== 'all' && t.claimed_by !== state.agent) return false;
    if (state.q) {
      var hay = [t.id, t.title, t.req, t.done_when, t.ms, t.ms_name, t.epic, t.epic_name, t.owner, t.claimed_by, t.blocked_reason, t.deps.join(' ')].join(' ').toLowerCase();
      if (hay.indexOf(state.q) === -1) return false;
    }
    return true;
  }
  function card(t) {
    var color = EPIC_COLORS[t.epic] || '#7aa2f7';
    var isNext = t.id === DATA.next_task && t.column === 'ready';
    var badges = '';
    if (isNext) badges += '<span class="badge next-badge">NEXT</span>';
    if (t.optional) badges += '<span class="badge opt-badge">OPTIONAL</span>';
    badges += '<span class="badge size">' + esc(t.size) + ' - ' + fmt(t.days) + ' d</span>';
    var reqs = String(t.req || '').split(',').map(function (r) { r = r.trim(); return r ? '<span class="tag req">' + esc(r) + '</span>' : ''; }).join('');
    var deps = t.deps.length ? '<span class="tag dep">after ' + esc(t.deps.join(', ')) + '</span>' : '';
    return '<article class="card' + (t.optional ? ' optional' : '') + (t.column === 'done' ? ' is-done' : '') + '" style="--e:' + color + '">' +
      '<div class="card-top"><span class="tid">' + esc(t.id) + '</span><span class="tags">' + badges + '</span></div>' +
      '<h4>' + esc(t.title) + '</h4>' +
      '<div class="card-meta"><span>' + esc(t.ms) + ' - ' + esc(t.ms_name) + '</span><span>owner: ' + esc(t.owner) + '</span>' + (t.claimed_by ? '<span>agent: ' + esc(t.claimed_by) + (t.status === 'done' ? ' (done)' : '') + '</span>' : '') + '</div>' +
      '<div class="tags">' + reqs + deps + '</div>' +
      (t.blocked_reason ? '<p class="done-when"><b>Blocked:</b> ' + linkify(t.blocked_reason) + '</p>' : '') +
      '<p class="done-when"><b>Done when:</b> ' + esc(t.done_when) + '</p>' +
      '</article>';
  }
  function renderBoard() {
    var list = DATA.tasks.filter(visible);
    $('board').innerHTML = COLS.map(function (c) {
      var items = list.filter(function (t) { return t.column === c.key; });
      var days = items.reduce(function (a, t) { return a + t.days; }, 0);
      var body = items.length ? items.map(card).join('') : '<div class="empty">No cards here.</div>';
      return '<section class="col col-' + c.key + '"><div class="col-head"><div><h3>' + esc(c.title) + '</h3><span class="hint">' + esc(c.hint) + '</span></div><span class="count">' + items.length + ' - ' + fmt(days) + ' d</span></div><div class="cards">' + body + '</div></section>';
    }).join('');
    var shown = list.length;
    var total = DATA.tasks.length;
    $('f-reset').textContent = shown === total ? 'Reset' : 'Reset (' + shown + '/' + total + ')';
  }
  function renderHuman() {
    var both = DATA.tasks.filter(function (t) { return t.owner === 'both' && t.column !== 'done'; }).length;
    var html = '<h3>Needs you</h3><p class="panel-sub">Only you can do these. ' + both + ' more open tasks are pair sessions (owner: both).</p>';
    if (!DATA.human_queue.length) {
      html += '<div class="empty">Nothing needs you alone right now.</div>';
    } else {
      html += DATA.human_queue.map(function (id) {
        var t = DATA.tasks.find(function (x) { return x.id === id; });
        if (!t) return '';
        return '<div class="queue-item"><span class="tid">' + esc(t.id) + '</span><span class="qtitle">' + esc(t.title) + (t.optional ? ' <span class="badge opt-badge">OPTIONAL</span>' : '') + '</span><span class="qmeta">' + esc(t.ms) + ' - ' + fmt(t.days) + ' d</span></div>';
      }).join('');
    }
    $('human').innerHTML = html;
  }
  function renderEpics() {
    $('epics').innerHTML = '<h3>Epics</h3><p class="panel-sub">Progress counts required days in each epic.</p>' + DATA.epics.map(function (e) {
      var color = EPIC_COLORS[e.id] || '#7aa2f7';
      var pct = Math.max(0, Math.min(100, Math.round(e.percent)));
      var right = e.days_total > 0 || e.days_remaining > 0 ? fmt(e.days_remaining) + ' d left' : 'optional ' + fmt(e.days_optional) + ' d';
      return '<div class="epic-row"><div class="epic-top"><span><i class="dot" style="background:' + color + '"></i>' + esc(e.id) + ' ' + esc(e.name) + '</span><span>' + e.tasks_done + '/' + e.tasks + ' - ' + esc(right) + '</span></div><div class="bar tiny"><i style="width:' + pct + '%"></i></div></div>';
    }).join('');
  }
  function initFilters() {
    $('f-ms').innerHTML = '<option value="all">All milestones</option>' + DATA.milestones.map(function (m) { return '<option value="' + esc(m.id) + '">' + esc(m.id) + ' ' + esc(m.name) + '</option>'; }).join('');
    $('f-epic').innerHTML = '<option value="all">All epics</option>' + DATA.epics.map(function (e) { return '<option value="' + esc(e.id) + '">' + esc(e.id) + ' ' + esc(e.name) + '</option>'; }).join('');
    var agents = []; DATA.tasks.forEach(function (t) { if (t.claimed_by && agents.indexOf(t.claimed_by) === -1) agents.push(t.claimed_by); });
    $('f-agent').innerHTML = '<option value="all">All agents</option>' + agents.map(function (a) { return '<option value="' + esc(a) + '">' + esc(a) + '</option>'; }).join('');
    $('f-q').addEventListener('input', function (e) { state.q = e.target.value.trim().toLowerCase(); renderBoard(); });
    $('f-ms').addEventListener('change', function (e) { state.ms = e.target.value; renderBoard(); });
    $('f-epic').addEventListener('change', function (e) { state.epic = e.target.value; renderBoard(); });
    $('f-owner').addEventListener('change', function (e) { state.owner = e.target.value; renderBoard(); });
    $('f-agent').addEventListener('change', function (e) { state.agent = e.target.value; renderBoard(); });
    $('f-hidedone').addEventListener('change', function (e) { state.hideDone = e.target.checked; renderBoard(); });
    $('f-hideopt').addEventListener('change', function (e) { state.hideOptional = e.target.checked; renderBoard(); });
    $('f-reset').addEventListener('click', function () {
      state = {q:'', ms:'all', epic:'all', owner:'all', agent:'all', hideDone:false, hideOptional:false};
      $('f-q').value = ''; $('f-ms').value = 'all'; $('f-epic').value = 'all'; $('f-owner').value = 'all'; $('f-agent').value = 'all';
      $('f-hidedone').checked = false; $('f-hideopt').checked = false;
      renderBoard();
    });
  }
  renderHead();
  renderStats();
  renderEstimate();
  renderNext();
  renderMilestones();
  initFilters();
  renderBoard();
  renderHuman();
  renderEpics();
})();
</script>
</body>
</html>
"###;
    Ok(template.replace("__BOARD_DATA__", &safe_json))
}

fn today_ymd() -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let (y, m, d) = civil_from_days((secs / 86_400) as i64);
    format!("{:04}-{:02}-{:02}", y, m, d)
}

fn valid_agent(agent: &str) -> bool {
    !agent.is_empty()
        && agent.len() <= 40
        && agent
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.'))
}

fn load_board_value() -> Result<serde_json::Value, String> {
    let raw = fs::read_to_string(BOARD_PATH).map_err(|e| format!("cannot read {}: {}", BOARD_PATH, e))?;
    serde_json::from_str(&raw).map_err(|e| format!("cannot parse {}: {}", BOARD_PATH, e))
}

fn save_board_value(v: &serde_json::Value) -> Result<(), String> {
    let mut s = serde_json::to_string_pretty(v).map_err(|e| e.to_string())?;
    s.push('\n');
    fs::write(BOARD_PATH, s).map_err(|e| format!("cannot write {}: {}", BOARD_PATH, e))
}

fn str_field<'a>(item: &'a serde_json::Value, key: &str) -> &'a str {
    item.get(key).and_then(|v| v.as_str()).unwrap_or("")
}

fn task_map_mut<'a>(
    v: &'a mut serde_json::Value,
    id: &str,
) -> Result<&'a mut serde_json::Map<String, serde_json::Value>, String> {
    let arr = v
        .get_mut("tasks")
        .and_then(|t| t.as_array_mut())
        .ok_or_else(|| "board has no tasks array".to_string())?;
    for item in arr.iter_mut() {
        if str_field(item, "id") == id {
            return item
                .as_object_mut()
                .ok_or_else(|| format!("{} is not an object", id));
        }
    }
    Err(format!("unknown task {}", id))
}

fn task_snapshot(v: &serde_json::Value, id: &str) -> Result<(String, String, String, Vec<String>), String> {
    let arr = v
        .get("tasks")
        .and_then(|t| t.as_array())
        .ok_or_else(|| "board has no tasks array".to_string())?;
    let t = arr
        .iter()
        .find(|t| str_field(t, "id") == id)
        .ok_or_else(|| format!("unknown task {}", id))?;
    let deps = t
        .get("deps")
        .and_then(|d| d.as_array())
        .map(|a| a.iter().filter_map(|x| x.as_str()).map(String::from).collect())
        .unwrap_or_default();
    Ok((
        str_field(t, "owner").to_string(),
        str_field(t, "status").to_string(),
        str_field(t, "claimed_by").to_string(),
        deps,
    ))
}

fn value_claim(v: &mut serde_json::Value, id: &str, agent: &str, today: &str) -> Result<(), String> {
    if !valid_agent(agent) {
        return Err("agent needs 1-40 letters, digits, dot, dash or underscore".into());
    }
    let (owner, status, claimed_by, deps) = task_snapshot(v, id)?;
    if owner == "human" {
        return Err(format!("{} is a human task; agents must not claim it", id));
    }
    if status == "blocked" {
        if claimed_by.is_empty() {
            return Err(format!("{} is blocked with no claim; fix the board first", id));
        }
        if claimed_by != agent {
            return Err(format!(
                "{} is blocked and claimed by {}, not {}",
                id, claimed_by, agent
            ));
        }
    } else if status != "todo" {
        return Err(format!(
            "{} is {} ({}); only a todo task or your own blocked task can be claimed",
            id,
            status,
            if claimed_by.is_empty() { "unclaimed" } else { &claimed_by }
        ));
    }
    let arr = v.get("tasks").and_then(|t| t.as_array()).ok_or("board has no tasks array")?;
    let unfinished: Vec<String> = deps
        .iter()
        .filter(|d| !arr.iter().any(|t| str_field(t, "id") == d.as_str() && str_field(t, "status") == "done"))
        .cloned()
        .collect();
    if !unfinished.is_empty() {
        return Err(format!("{} is not Ready; unfinished dependencies: {}", id, unfinished.join(", ")));
    }
    if arr
        .iter()
        .any(|t| str_field(t, "status") == "doing" && str_field(t, "claimed_by") == agent)
    {
        return Err(format!(
            "{} already has a doing card (WIP limit is 1 doing task per agent)",
            agent
        ));
    }
    let resumed = status == "blocked";
    let task = task_map_mut(v, id)?;
    let keep_claimed_at = resumed
        && !task
            .get("claimed_at")
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .is_empty();
    task.insert("status".into(), serde_json::Value::String("doing".into()));
    task.insert("claimed_by".into(), serde_json::Value::String(agent.into()));
    if !keep_claimed_at {
        task.insert("claimed_at".into(), serde_json::Value::String(today.into()));
    }
    task.remove("blocked_reason");
    task.remove("done_at");
    Ok(())
}

fn value_done(v: &mut serde_json::Value, id: &str, agent: &str, today: &str) -> Result<(), String> {
    let (_owner, status, claimed_by, _deps) = task_snapshot(v, id)?;
    if status == "blocked" {
        return Err(format!(
            "{} is blocked; resume it with --claim {} --agent {} first",
            id, id, agent
        ));
    }
    if status != "doing" {
        return Err(format!("{} is {}, not doing", id, status));
    }
    if claimed_by != agent {
        return Err(format!("{} is claimed by {}, not {}", id, claimed_by, agent));
    }
    let task = task_map_mut(v, id)?;
    task.insert("status".into(), serde_json::Value::String("done".into()));
    task.insert("done_at".into(), serde_json::Value::String(today.into()));
    task.remove("blocked_reason");
    Ok(())
}

fn value_block(v: &mut serde_json::Value, id: &str, agent: &str, reason: &str) -> Result<(), String> {
    let reason = reason.trim();
    if reason.is_empty() {
        return Err("--block needs a non-empty --reason".into());
    }
    let (_owner, status, claimed_by, _deps) = task_snapshot(v, id)?;
    if status == "done" {
        return Err(format!("{} is already done", id));
    }
    if claimed_by != agent {
        return Err(format!("{} is not claimed by {}", id, agent));
    }
    let task = task_map_mut(v, id)?;
    task.insert("status".into(), serde_json::Value::String("blocked".into()));
    task.insert("blocked_reason".into(), serde_json::Value::String(reason.into()));
    Ok(())
}

fn value_release(v: &mut serde_json::Value, id: &str, agent: &str) -> Result<(), String> {
    if !valid_agent(agent) {
        return Err("release needs --agent <name>".into());
    }
    let (_owner, status, claimed_by, _deps) = task_snapshot(v, id)?;
    if status == "done" {
        return Err(format!("{} is already done", id));
    }
    if status == "todo" && claimed_by.is_empty() {
        return Err(format!("{} is not claimed", id));
    }
    if claimed_by.is_empty() {
        return Err(format!("{} has no claim to release", id));
    }
    if claimed_by != agent {
        return Err(format!("{} is claimed by {}, not {}", id, claimed_by, agent));
    }
    let task = task_map_mut(v, id)?;
    task.insert("status".into(), serde_json::Value::String("todo".into()));
    task.remove("claimed_by");
    task.remove("claimed_at");
    task.remove("blocked_reason");
    task.remove("done_at");
    Ok(())
}

fn mutate_and_render(v: &serde_json::Value, message: String) -> Result<(), String> {
    let board: Board = serde_json::from_value(v.clone())
        .map_err(|e| format!("board errors:\n  {}", e))?;
    build_view(&board).map_err(|e| format!("board errors:\n  {}", e))?;
    save_board_value(v)?;
    println!("fbx-board: {}", message);
    run(false)
}

fn cmd_claim(id: &str, agent: &str) -> Result<(), String> {
    let mut v = load_board_value()?;
    value_claim(&mut v, id, agent, &today_ymd())?;
    mutate_and_render(&v, format!("{} claimed by {}", id, agent))
}

fn cmd_done(id: &str, agent: &str) -> Result<(), String> {
    let mut v = load_board_value()?;
    value_done(&mut v, id, agent, &today_ymd())?;
    mutate_and_render(&v, format!("{} done by {}", id, agent))
}

fn cmd_block(id: &str, agent: &str, reason: &str) -> Result<(), String> {
    let mut v = load_board_value()?;
    value_block(&mut v, id, agent, reason)?;
    mutate_and_render(&v, format!("{} blocked by {}", id, agent))
}

fn cmd_release(id: &str, agent: &str) -> Result<(), String> {
    let mut v = load_board_value()?;
    value_release(&mut v, id, agent)?;
    mutate_and_render(&v, format!("{} released by {}", id, agent))
}

fn arg_after(args: &[String], flag: &str) -> Option<String> {
    args.iter()
        .position(|a| a == flag)
        .and_then(|i| args.get(i + 1))
        .cloned()
}

fn run(check_only: bool) -> Result<(), String> {
    let raw = fs::read_to_string(BOARD_PATH)
        .map_err(|e| format!("cannot read {}: {}", BOARD_PATH, e))?;
    let board: Board = serde_json::from_str(&raw)
        .map_err(|e| format!("cannot parse {}: {}", BOARD_PATH, e))?;
    let view = build_view(&board).map_err(|e| format!("board errors:\n  {}", e))?;
    let md = render_markdown(&view);
    let html = render_html(&view)?;
    let summary = render_site_summary(&view);
    if check_only {
        let old_md = fs::read_to_string(MD_PATH).unwrap_or_default();
        let old_html = fs::read_to_string(HTML_PATH).unwrap_or_default();
        let old_summary = fs::read_to_string(SUMMARY_PATH).unwrap_or_default();
        if old_md != md || old_html != html || old_summary != summary {
            return Err(format!(
                "{}, {} or {} is stale; run: cargo run --release --bin fbx-board",
                MD_PATH, HTML_PATH, SUMMARY_PATH
            ));
        }
        println!(
            "fbx-board: {}, {} and {} match {}",
            MD_PATH, HTML_PATH, SUMMARY_PATH, BOARD_PATH
        );
    } else {
        fs::write(MD_PATH, md).map_err(|e| format!("cannot write {}: {}", MD_PATH, e))?;
        fs::write(HTML_PATH, html).map_err(|e| format!("cannot write {}: {}", HTML_PATH, e))?;
        fs::write(SUMMARY_PATH, summary)
            .map_err(|e| format!("cannot write {}: {}", SUMMARY_PATH, e))?;
        println!(
            "fbx-board: wrote {}, {} and {}",
            MD_PATH, HTML_PATH, SUMMARY_PATH
        );
    }
    let t = &view.totals;
    println!(
        "{} | required tasks {}/{} | done {} d | left {} focused days ({} h) | with {}% buffer {} d | {} weeks at {} d/wk, finish ~{} | optional {} d",
        view.project,
        t.tasks_done,
        t.tasks_total,
        num(t.days_done),
        num(t.days_remaining_required),
        num(t.hours_remaining_required),
        num(view.buffer_pct),
        num(t.days_with_buffer),
        num(t.weeks_5),
        num(view.days_per_week),
        t.finish_5,
        num(t.days_remaining_optional)
    );
    match &view.next_task {
        Some(id) => println!("next: {}", id),
        None => println!("next: none ready"),
    }
    Ok(())
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let has = |flag: &str| args.iter().any(|a| a == flag);
    let result = if has("--check") {
        run(true)
    } else if has("--claim") {
        let id = arg_after(&args, "--claim").unwrap_or_default();
        let agent = arg_after(&args, "--agent").unwrap_or_default();
        cmd_claim(&id, &agent)
    } else if has("--done") {
        let id = arg_after(&args, "--done").unwrap_or_default();
        let agent = arg_after(&args, "--agent").unwrap_or_default();
        cmd_done(&id, &agent)
    } else if has("--block") {
        let id = arg_after(&args, "--block").unwrap_or_default();
        let agent = arg_after(&args, "--agent").unwrap_or_default();
        let reason = arg_after(&args, "--reason").unwrap_or_default();
        cmd_block(&id, &agent, &reason)
    } else if has("--release") {
        let id = arg_after(&args, "--release").unwrap_or_default();
        let agent = arg_after(&args, "--agent").unwrap_or_default();
        cmd_release(&id, &agent)
    } else if !args.is_empty() {
        Err(format!("unknown arguments: {}", args.join(" ")))
    } else {
        run(false)
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("fbx-board: {}", e);
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn date_math() {
        assert_eq!(add_days("2026-12-15", 0), "2026-12-15");
        assert_eq!(add_days("2026-12-15", 17), "2027-01-01");
        assert_eq!(add_days("2028-02-28", 1), "2028-02-29");
        assert_eq!(add_days("2026-12-15", 365), "2027-12-15");
    }

    #[test]
    fn sizes() {
        assert_eq!(size_of(0.5), "S");
        assert_eq!(size_of(1.0), "M");
        assert_eq!(size_of(1.5), "M");
        assert_eq!(size_of(2.0), "L");
        assert_eq!(size_of(3.0), "L");
        assert_eq!(size_of(4.0), "XL");
    }

    fn mini(tasks: &str) -> Board {
        serde_json::from_str(&format!(
            r#"{{"schema":1,"project":"X","updated":"2026-12-15","start_date":"2026-12-15","hours_per_day":6,"buffer_pct":25,"days_per_week":5,"epics":[{{"id":"E0","name":"e"}}],"milestones":[{{"id":"M0","name":"m"}}],"tasks":[{}]}}"#,
            tasks
        ))
        .unwrap()
    }

    fn raw_task(id: &str, status: &str, deps: &str) -> String {
        format!(
            r#"{{"id":"{}","title":"x","epic":"E0","ms":"M0","req":"FR-X","status":"{}","days":1,"owner":"agent","deps":[{}],"done_when":"x"}}"#,
            id, status, deps
        )
    }

    fn raw_task_claimed(id: &str, status: &str, agent: &str) -> String {
        format!(
            r#"{{"id":"{}","title":"x","epic":"E0","ms":"M0","req":"FR-X","status":"{}","days":1,"owner":"agent","deps":[],"done_when":"x","claimed_by":"{}","claimed_at":"2026-12-15","blocked_reason":"waiting"}}"#,
            id, status, agent
        )
    }

    #[test]
    fn validation_catches_bad_boards() {
        let unknown = mini(&raw_task("A", "todo", "\"B\""));
        assert!(validate(&unknown).unwrap_err().contains("unknown dependency"));
        let cycle = mini(&format!(
            "{},{}",
            raw_task("A", "todo", "\"B\""),
            raw_task("B", "todo", "\"A\"")
        ));
        assert!(validate(&cycle).unwrap_err().contains("cycle"));
        let duplicate = mini(&format!(
            "{},{}",
            raw_task("A", "todo", ""),
            raw_task("A", "todo", "")
        ));
        assert!(validate(&duplicate).unwrap_err().contains("duplicate task id"));
        let wip = mini(&format!(
            "{},{}",
            raw_task_claimed("A", "doing", "agent-1"),
            raw_task_claimed("B", "doing", "agent-1")
        ));
        assert!(validate(&wip).unwrap_err().contains("WIP limit"));
        let two_agents = mini(&format!(
            "{},{}",
            raw_task_claimed("A", "doing", "agent-1"),
            raw_task_claimed("B", "doing", "agent-2")
        ));
        assert!(validate(&two_agents).is_ok());
        let no_claim = mini(&raw_task("A", "doing", ""));
        assert!(validate(&no_claim).unwrap_err().contains("needs claimed_by"));
        let todo_claimed = mini(&raw_task_claimed("A", "todo", "agent-1"));
        assert!(validate(&todo_claimed).unwrap_err().contains("todo task has claimed_by"));
        let blocked_no_claim = mini(&raw_task("A", "blocked", ""));
        let err = validate(&blocked_no_claim).unwrap_err();
        assert!(err.contains("status blocked needs claimed_by"));
        assert!(err.contains("status blocked needs claimed_at"));
        assert!(err.contains("status blocked needs blocked_reason"));
        let blocked_no_reason = mini(&raw_task_claimed("A", "blocked", "agent-1").replace(",\"blocked_reason\":\"waiting\"", ""));
        assert!(validate(&blocked_no_reason).unwrap_err().contains("status blocked needs blocked_reason"));
        let blocked_ok = mini(&raw_task_claimed("A", "blocked", "agent-1"));
        assert!(validate(&blocked_ok).is_ok());
        let good = mini(&format!(
            "{},{}",
            raw_task("A", "done", ""),
            raw_task("B", "todo", "\"A\"")
        ));
        assert!(validate(&good).is_ok());
    }

    #[test]
    fn columns_follow_dependencies() {
        let done: HashSet<&str> = ["A"].into_iter().collect();
        let mk = |status: &str, deps: Vec<&str>| Task {
            id: "X".into(),
            title: "x".into(),
            epic: "E0".into(),
            ms: "M0".into(),
            req: "FR-X".into(),
            status: status.into(),
            days: 1.0,
            owner: "agent".into(),
            deps: deps.into_iter().map(String::from).collect(),
            done_when: "x".into(),
            optional: false,
            claimed_by: String::new(),
            claimed_at: String::new(),
            blocked_reason: String::new(),
            done_at: String::new(),
        };
        assert_eq!(column_of(&mk("done", vec![]), &done), "done");
        assert_eq!(column_of(&mk("doing", vec!["B"]), &done), "doing");
        assert_eq!(column_of(&mk("blocked", vec![]), &done), "blocked");
        assert_eq!(column_of(&mk("todo", vec!["A"]), &done), "ready");
        assert_eq!(column_of(&mk("todo", vec!["B"]), &done), "backlog");
    }

    #[test]
    fn multi_agent_claim_flow() {
        let raw = format!(
            r#"{{"schema":1,"project":"X","updated":"2026-12-15","start_date":"2026-12-15","hours_per_day":6,"buffer_pct":25,"days_per_week":5,"epics":[{{"id":"E0","name":"e"}}],"milestones":[{{"id":"M0","name":"m"}}],"tasks":[{},{},{},{}]}}"#,
            raw_task("A", "todo", ""),
            raw_task("B", "todo", "\"A\""),
            raw_task("C", "todo", ""),
            raw_task("D", "todo", "")
        );
        let mut v: serde_json::Value = serde_json::from_str(&raw).unwrap();
        assert!(value_claim(&mut v, "B", "cloud-1", "2026-12-15")
            .unwrap_err()
            .contains("not Ready"));
        value_claim(&mut v, "A", "cloud-1", "2026-12-15").unwrap();
        assert!(value_claim(&mut v, "C", "cloud-1", "2026-12-15")
            .unwrap_err()
            .contains("WIP limit"));
        value_claim(&mut v, "C", "local-1", "2026-12-15").unwrap();
        let board: Board = serde_json::from_str(&v.to_string()).unwrap();
        assert!(validate(&board).is_ok());
        assert!(value_block(&mut v, "A", "cloud-1", " ").unwrap_err().contains("--reason"));
        value_block(&mut v, "A", "cloud-1", "waiting on answer").unwrap();
        let board: Board = serde_json::from_str(&v.to_string()).unwrap();
        assert_eq!(board.tasks[0].status, "blocked");
        assert_eq!(board.tasks[0].claimed_by, "cloud-1");
        assert!(validate(&board).is_ok());
        assert!(value_done(&mut v, "A", "cloud-1", "2026-12-16")
            .unwrap_err()
            .contains("blocked"));
        // Blocked frees the Doing slot, so cloud-1 can take another Ready card.
        value_claim(&mut v, "D", "cloud-1", "2026-12-15").unwrap();
        let board: Board = serde_json::from_str(&v.to_string()).unwrap();
        assert!(validate(&board).is_ok());
        // Resuming while another Doing card is held hits the WIP limit.
        assert!(value_claim(&mut v, "A", "cloud-1", "2026-12-16")
            .unwrap_err()
            .contains("WIP limit"));
        assert!(value_claim(&mut v, "A", "local-1", "2026-12-16")
            .unwrap_err()
            .contains("blocked and claimed by cloud-1"));
        assert!(value_release(&mut v, "A", "local-1")
            .unwrap_err()
            .contains("claimed by cloud-1, not local-1"));
        value_release(&mut v, "D", "cloud-1").unwrap();
        // The owner resumes the blocked card with --claim.
        value_claim(&mut v, "A", "cloud-1", "2026-12-16").unwrap();
        let board: Board = serde_json::from_str(&v.to_string()).unwrap();
        assert_eq!(board.tasks[0].status, "doing");
        assert_eq!(board.tasks[0].claimed_at, "2026-12-15");
        assert!(board.tasks[0].blocked_reason.is_empty());
        assert!(validate(&board).is_ok());
        value_release(&mut v, "A", "cloud-1").unwrap();
        let board: Board = serde_json::from_str(&v.to_string()).unwrap();
        assert_eq!(board.tasks[0].status, "todo");
        assert!(board.tasks[0].claimed_by.is_empty());
        assert!(value_release(&mut v, "A", "cloud-1")
            .unwrap_err()
            .contains("not claimed"));
        value_claim(&mut v, "A", "cloud-1", "2026-12-15").unwrap();
        assert!(value_done(&mut v, "A", "local-1", "2026-12-16")
            .unwrap_err()
            .contains("not local-1"));
        value_done(&mut v, "A", "cloud-1", "2026-12-16").unwrap();
        let board: Board = serde_json::from_str(&v.to_string()).unwrap();
        assert_eq!(board.tasks[0].status, "done");
        assert_eq!(board.tasks[0].claimed_by, "cloud-1");
        assert_eq!(board.tasks[0].done_at, "2026-12-16");
        assert!(validate(&board).is_ok());
        assert!(value_claim(&mut v, "A", "cloud-1", "2026-12-16")
            .unwrap_err()
            .contains("only a todo task"));
    }

    #[test]
    fn site_summary_uses_view_totals() {
        let raw = format!(
            r#"{{"schema":1,"project":"X","updated":"2026-12-15","start_date":"2026-12-15","hours_per_day":6,"buffer_pct":25,"days_per_week":5,"epics":[{{"id":"E0","name":"e"}}],"milestones":[{{"id":"M0","name":"m"}},{{"id":"M1","name":"optional"}}],"tasks":[{},{}]}}"#,
            raw_task("A", "done", ""),
            r#"{"id":"B","title":"x","epic":"E0","ms":"M1","req":"FR-X","status":"todo","days":2,"owner":"agent","deps":[],"done_when":"x","optional":true}"#
        );
        let board: Board = serde_json::from_str(&raw).unwrap();
        let view = build_view(&board).unwrap();
        let text = render_site_summary(&view);
        assert!(text.ends_with('\n'));
        let summary: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(summary["tasks_done"], 1);
        assert_eq!(summary["tasks_total"], 1);
        assert_eq!(summary["days_remaining"], 0.0);
        assert_eq!(summary["milestones_total"], 1);
        assert_eq!(summary["milestones_done"], 1);
        assert_eq!(summary["milestones"][0]["id"], "M0");
        assert_eq!(summary["milestones"][0]["tasks_done"], 1);
    }
}
