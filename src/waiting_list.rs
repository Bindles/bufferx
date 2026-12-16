//! One waiting list across all PCs, with a copy cap per PC.
//!
//! The list is computed from human-created tasks and each PC's copy slots:
//! running copies count first, then created tasks take the free slots in
//! creation order. A task that finds no free slot waits in the same list with
//! its position and blocker. Nothing here starts anything: a human starts
//! every item through the normal confirmed task start path.

use crate::discover::Discovery;
use crate::jobs::CoordState;
use crate::router::{self, FullPc, PcLoad};
use crate::tasks::{self, Task};
use crate::where_engine;
use serde::{Deserialize, Serialize};

pub const SCHEMA: u32 = 1;
pub const STATUSES: [&str; 2] = ["ready", "waiting"];

/// One PC and its copy slots. `pending_tasks` is recomputed by `build` from
/// created tasks that fit; `used` is running copies plus those ready tasks.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct PcSlot {
    pub pc: String,
    pub name: String,
    pub online: bool,
    pub max_copies: usize,
    pub running_copies: usize,
    pub pending_tasks: usize,
    pub used: usize,
    pub free: usize,
    pub full: bool,
}

impl PcSlot {
    /// Start a slot row from a router load. Pending tasks are counted later.
    pub fn from_load(load: &PcLoad, name: &str, online: bool) -> Self {
        let max = load.max_copies.max(1);
        let used = load.running_copies;
        PcSlot {
            pc: load.pc.clone(),
            name: if name.trim().is_empty() {
                load.pc.clone()
            } else {
                name.trim().to_string()
            },
            online,
            max_copies: max,
            running_copies: used,
            pending_tasks: 0,
            used,
            free: max.saturating_sub(used),
            full: used >= max,
        }
    }
}

/// One created task in the waiting list. Status `ready` means a human may
/// start it now; `waiting` means every matching PC is at its cap or offline.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct QueueItem {
    pub task_id: String,
    pub project: String,
    pub account: String,
    pub action: String,
    /// ready or waiting
    pub status: String,
    /// 1-based position in the one list across PCs
    pub position: usize,
    /// 1-based position among waiting items, when status is waiting
    #[serde(default)]
    pub waiting_position: Option<usize>,
    /// Assigned PC when ready
    #[serde(default)]
    pub pc: Option<String>,
    #[serde(default)]
    pub pc_name: Option<String>,
    pub reason: String,
    #[serde(default)]
    pub full_pcs: Vec<FullPc>,
    #[serde(default)]
    pub next_actions: Vec<String>,
    /// Always false: Bufferx never starts a task by itself.
    pub auto_start: bool,
}

/// One waiting list for every PC.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct WaitingList {
    pub schema: u32,
    pub generated: u64,
    /// Always false: a human starts each item.
    pub auto_start: bool,
    pub count: usize,
    pub ready_count: usize,
    pub waiting_count: usize,
    pub entries: Vec<QueueItem>,
    pub pcs: Vec<PcSlot>,
    pub note: String,
}

fn key(s: &str) -> String {
    s.trim().to_ascii_lowercase()
}

fn find_slot(slots: &[PcSlot], pc: &str, name: &str) -> Option<usize> {
    let pc = key(pc);
    let name = key(name);
    if pc.is_empty() && name.is_empty() {
        return None;
    }
    slots.iter().position(|s| {
        (!pc.is_empty() && key(&s.pc) == pc)
            || (!name.is_empty() && key(&s.name) == name)
    })
}

fn task_targets(task: &Task, slots: &[PcSlot]) -> Vec<usize> {
    let mut out = Vec::new();
    if let Some(spc) = task.suggested_pc.as_deref() {
        let sname = task.suggested_pc_name.as_deref().unwrap_or("");
        if let Some(i) = find_slot(slots, spc, sname) {
            out.push(i);
            return out;
        }
    }
    if let Some(w) = &task.waiting {
        for f in &w.full_pcs {
            if let Some(i) = find_slot(slots, &f.pc, &f.name) {
                if !out.contains(&i) {
                    out.push(i);
                }
            }
        }
    }
    out
}

fn waiting_item(
    task: &Task,
    position: usize,
    waiting_position: usize,
    reason: String,
    full_pcs: Vec<FullPc>,
    next_actions: Vec<String>,
) -> QueueItem {
    QueueItem {
        task_id: task.id.clone(),
        project: task.project.clone(),
        account: task.account.clone(),
        action: task.action.clone(),
        status: "waiting".to_string(),
        position,
        waiting_position: Some(waiting_position),
        pc: None,
        pc_name: None,
        reason,
        full_pcs,
        next_actions,
        auto_start: false,
    }
}

/// Build the one waiting list from created tasks and PC copy slots. Slots
/// carry the cap and running copies; ready tasks take the free slots in
/// creation order and the rest wait. No task state is changed.
pub fn build(tasks: &[Task], slots_in: &[PcSlot], now: u64) -> WaitingList {
    let mut slots: Vec<PcSlot> = slots_in
        .iter()
        .map(|s| {
            let max = s.max_copies.max(1);
            let running = s.running_copies;
            PcSlot {
                pc: s.pc.clone(),
                name: if s.name.trim().is_empty() {
                    s.pc.clone()
                } else {
                    s.name.clone()
                },
                online: s.online,
                max_copies: max,
                running_copies: running,
                pending_tasks: 0,
                used: running,
                free: max.saturating_sub(running),
                full: running >= max,
            }
        })
        .collect();

    let mut queued: Vec<(usize, &Task)> = tasks
        .iter()
        .enumerate()
        .filter(|(_, t)| t.state == "created")
        .collect();
    queued.sort_by(|(ia, a), (ib, b)| {
        a.created
            .cmp(&b.created)
            .then_with(|| a.id.cmp(&b.id))
            .then_with(|| ia.cmp(ib))
    });

    let mut entries: Vec<QueueItem> = Vec::new();
    let mut waiting_pos = 0usize;
    for (_, task) in queued {
        let targets = task_targets(task, &slots);
        if targets.is_empty() {
            let stored = task.waiting.as_ref();
            let is_waiting = task.route_outcome.eq_ignore_ascii_case("waiting")
                || stored.is_some();
            if !is_waiting {
                // A task with no PC because tools or account are missing is
                // not a capacity wait; it stays in the task list instead.
                continue;
            }
            waiting_pos += 1;
            let position = entries.len() + 1;
            let reason = stored
                .map(|w| w.reason.clone())
                .filter(|r| !r.trim().is_empty())
                .unwrap_or_else(|| {
                    format!(
                        "no recorded PC is available for this task (was waiting for {})",
                        task.suggested_pc.as_deref().unwrap_or("a free copy slot")
                    )
                });
            let full_pcs = stored.map(|w| w.full_pcs.clone()).unwrap_or_default();
            let next = stored
                .map(|w| w.next_actions.clone())
                .filter(|v| !v.is_empty())
                .unwrap_or_else(|| {
                    vec![
                        "Route the task again after a PC is available.".to_string(),
                        "A human starts every task; nothing starts by itself.".to_string(),
                    ]
                });
            entries.push(waiting_item(
                task,
                position,
                waiting_pos,
                reason,
                full_pcs,
                next,
            ));
            continue;
        }

        let free_idx = targets
            .iter()
            .copied()
            .find(|&i| slots[i].online && slots[i].used < slots[i].max_copies);
        if let Some(idx) = free_idx {
            let max = slots[idx].max_copies;
            slots[idx].pending_tasks += 1;
            slots[idx].used = slots[idx].running_copies + slots[idx].pending_tasks;
            slots[idx].free = max.saturating_sub(slots[idx].used);
            slots[idx].full = slots[idx].free == 0;
            let name = slots[idx].name.clone();
            let pc = slots[idx].pc.clone();
            let used = slots[idx].used;
            let free = slots[idx].free;
            let position = entries.len() + 1;
            entries.push(QueueItem {
                task_id: task.id.clone(),
                project: task.project.clone(),
                account: task.account.clone(),
                action: task.action.clone(),
                status: "ready".to_string(),
                position,
                waiting_position: None,
                pc: Some(pc.clone()),
                pc_name: Some(name.clone()),
                reason: format!(
                    "copy slot for this task on {} ({}/{} copies in use, {} still free)",
                    name, used, max, free
                ),
                full_pcs: Vec::new(),
                next_actions: vec![
                    format!(
                        "Start it yourself: fbx task start {} --confirm-human --pc {}",
                        task.id, pc
                    ),
                    "Bufferx never starts it by itself.".to_string(),
                ],
                auto_start: false,
            });
        } else {
            waiting_pos += 1;
            let position = entries.len() + 1;
            let mut full = Vec::new();
            let mut full_names = Vec::new();
            let mut offline = Vec::new();
            for &i in &targets {
                let s = &slots[i];
                if !s.online {
                    offline.push(s.name.clone());
                } else if s.used >= s.max_copies {
                    full.push(FullPc {
                        pc: s.pc.clone(),
                        name: s.name.clone(),
                        used: s.used,
                        max: s.max_copies,
                        free: s.free,
                    });
                    full_names.push(format!("{} {}/{}", s.name, s.used, s.max_copies));
                }
            }
            let reason = if !full.is_empty() && offline.is_empty() {
                format!(
                    "all matching PCs are at their copy cap ({})",
                    full_names.join(", ")
                )
            } else if full.is_empty() && !offline.is_empty() {
                format!("matching PC is offline ({})", offline.join(", "))
            } else {
                format!(
                    "at copy cap ({}) and offline ({})",
                    full_names.join(", "),
                    offline.join(", ")
                )
            };
            let target_names: Vec<String> = targets
                .iter()
                .map(|&i| slots[i].name.clone())
                .collect();
            let next_actions = if full.is_empty() && !offline.is_empty() {
                vec![
                    format!("Wait for {} to come back online.", offline.join(" or ")),
                    "Or pick another PC with the needed tools and account.".to_string(),
                    "A human starts every task; nothing starts by itself.".to_string(),
                ]
            } else {
                vec![
                    format!("Wait for a free copy slot on {}", target_names.join(" or ")),
                    "Or stop an account or close a copy on that PC, then route again.".to_string(),
                    "Or pick another PC with the needed tools and account.".to_string(),
                ]
            };
            entries.push(waiting_item(
                task,
                position,
                waiting_pos,
                reason,
                full,
                next_actions,
            ));
        }
    }

    let ready_count = entries.iter().filter(|e| e.status == "ready").count();
    let waiting_count = entries.iter().filter(|e| e.status == "waiting").count();
    WaitingList {
        schema: SCHEMA,
        generated: now,
        auto_start: false,
        count: entries.len(),
        ready_count,
        waiting_count,
        entries,
        pcs: slots,
        note: "One list across all PCs. Capacity is checked per PC. A human starts every item; nothing starts by itself.".to_string(),
    }
}

/// Build the waiting list from discovery, the coordinator state and the task
/// store. Uses the same PC candidates and capacity rules as the router.
pub fn build_for(discovery: &Discovery, state: Option<&CoordState>, now: u64) -> WaitingList {
    let cands = where_engine::candidates(discovery, state, now);
    let local_running = discovery.profiles.iter().filter(|p| p.running).count();
    let all_tasks = tasks::load_all();
    let loads = router::build_loads(&cands, local_running, state, &all_tasks, None);
    let slots: Vec<PcSlot> = loads
        .iter()
        .map(|l| {
            let cand = cands.iter().find(|c| c.pc.eq_ignore_ascii_case(&l.pc));
            let name = cand
                .map(|c| {
                    if c.name.trim().is_empty() {
                        c.pc.clone()
                    } else {
                        c.name.clone()
                    }
                })
                .unwrap_or_else(|| l.pc.clone());
            let online = cand.map(|c| c.online).unwrap_or(false);
            PcSlot::from_load(l, &name, online)
        })
        .collect();
    build(&all_tasks, &slots, now)
}

pub fn find_item<'a>(list: &'a WaitingList, task_id: &str) -> Option<&'a QueueItem> {
    let id = task_id.trim();
    list.entries
        .iter()
        .find(|e| e.task_id.eq_ignore_ascii_case(id))
}

/// Check whether a human may start this listed item now. This only checks;
/// the caller records the start through the normal human-confirmed path.
pub fn check_human_start(
    list: &WaitingList,
    task_id: &str,
    confirm_human: bool,
) -> Result<QueueItem, String> {
    if !confirm_human {
        return Err(
            "Tasks must be started by a human. Confirm first (CLI: --confirm-human; panel: Start task)."
                .to_string(),
        );
    }
    let item = find_item(list, task_id)
        .ok_or_else(|| format!("task {} is not in the waiting list", task_id.trim()))?;
    if item.status == "ready" {
        return Ok(item.clone());
    }
    Err(format!(
        "task {} is waiting at position {}: {}. {}",
        item.task_id,
        item.waiting_position.unwrap_or(item.position),
        item.reason,
        item.next_actions.join(" ")
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn task(id: &str, created: u64, suggested: Option<&str>, route_outcome: &str, waiting: Option<router::WaitingEntry>) -> Task {
        Task {
            id: id.to_string(),
            project: "demo".to_string(),
            project_path: "C:/work/demo".to_string(),
            project_id: "p-demo".to_string(),
            account: "acct-a".to_string(),
            action: "build".to_string(),
            note: String::new(),
            state: "created".to_string(),
            suggested_pc: suggested.map(String::from),
            suggested_pc_name: suggested.map(String::from),
            suggested_reasons: Vec::new(),
            suggested_missing: Vec::new(),
            suggested_next: Vec::new(),
            created_by: "human".to_string(),
            created,
            started_by: None,
            started: None,
            cancelled: None,
            chosen_pc: None,
            chosen_pc_name: None,
            job_id: None,
            log_link: None,
            route_outcome: route_outcome.to_string(),
            waiting,
            transfer_offer: None,
        }
    }

    fn slot(pc: &str, max: usize, running: usize, online: bool) -> PcSlot {
        PcSlot {
            pc: pc.to_string(),
            name: pc.to_string(),
            online,
            max_copies: max,
            running_copies: running,
            pending_tasks: 0,
            used: running,
            free: max.saturating_sub(running),
            full: running >= max,
        }
    }

    fn full_entry(pc: &str, used: usize, max: usize) -> router::WaitingEntry {
        router::WaitingEntry {
            project: "demo".to_string(),
            account: "acct-a".to_string(),
            action: "build".to_string(),
            reason: format!("all matching PCs are at their copy cap ({} {}/{})", pc, used, max),
            full_pcs: vec![FullPc {
                pc: pc.to_string(),
                name: pc.to_string(),
                used,
                max,
                free: 0,
            }],
            next_actions: vec!["Wait for a free copy slot".to_string()],
        }
    }

    #[test]
    fn fifth_task_waits_at_cap_four_and_nothing_auto_starts() {
        let slots = vec![slot("pc", 4, 0, true)];
        let tasks = vec![
            task("TK001", 1, Some("pc"), "suggested", None),
            task("TK002", 2, Some("pc"), "suggested", None),
            task("TK003", 3, Some("pc"), "suggested", None),
            task("TK004", 4, Some("pc"), "suggested", None),
            task("TK005", 5, None, "waiting", Some(full_entry("pc", 4, 4))),
        ];
        let list = build(&tasks, &slots, 100);
        assert_eq!(list.schema, SCHEMA);
        assert!(!list.auto_start);
        assert_eq!(list.count, 5);
        assert_eq!(list.ready_count, 4);
        assert_eq!(list.waiting_count, 1);
        let fifth = find_item(&list, "TK005").expect("fifth task in list");
        assert_eq!(fifth.status, "waiting");
        assert_eq!(fifth.position, 5);
        assert_eq!(fifth.waiting_position, Some(1));
        assert!(fifth.reason.contains("pc 4/4"), "{}", fifth.reason);
        assert_eq!(fifth.full_pcs.len(), 1);
        assert_eq!(fifth.full_pcs[0].used, 4);
        assert_eq!(fifth.full_pcs[0].max, 4);
        assert!(!fifth.auto_start);
        let rows = &list.pcs;
        assert_eq!(rows[0].max_copies, 4);
        assert_eq!(rows[0].pending_tasks, 4);
        assert_eq!(rows[0].used, 4);
        assert_eq!(rows[0].free, 0);
        assert!(rows[0].full);
        assert!(list.note.contains("nothing starts by itself"));
        // The build only reads tasks: every task is still created.
        assert!(tasks.iter().all(|t| t.state == "created"));
        assert!(tasks.iter().all(|t| t.started_by.is_none()));
    }

    #[test]
    fn one_list_covers_waiting_tasks_on_multiple_pcs() {
        let slots = vec![slot("pc-a", 2, 0, true), slot("pc-b", 1, 0, true)];
        let waiting_a = full_entry("pc-a", 2, 2);
        let waiting_b = full_entry("pc-b", 1, 1);
        let tasks = vec![
            task("TK001", 1, Some("pc-a"), "suggested", None),
            task("TK002", 2, Some("pc-a"), "suggested", None),
            task("TK003", 3, None, "waiting", Some(waiting_a)),
            task("TK004", 4, Some("pc-b"), "suggested", None),
            task("TK005", 5, None, "waiting", Some(waiting_b)),
        ];
        let list = build(&tasks, &slots, 200);
        assert_eq!(list.count, 5);
        assert_eq!(list.ready_count, 3);
        assert_eq!(list.waiting_count, 2);
        let a = find_item(&list, "TK003").unwrap();
        let b = find_item(&list, "TK005").unwrap();
        assert_eq!(a.status, "waiting");
        assert_eq!(a.waiting_position, Some(1));
        assert_eq!(b.status, "waiting");
        assert_eq!(b.waiting_position, Some(2));
        assert_eq!(a.full_pcs[0].pc, "pc-a");
        assert_eq!(b.full_pcs[0].pc, "pc-b");
        // Per-PC caps, not one global cap: both PCs are full at their own cap.
        let row_a = list.pcs.iter().find(|p| p.pc == "pc-a").unwrap();
        let row_b = list.pcs.iter().find(|p| p.pc == "pc-b").unwrap();
        assert_eq!((row_a.used, row_a.max_copies), (2, 2));
        assert_eq!((row_b.used, row_b.max_copies), (1, 1));
        assert!(row_a.full && row_b.full);
    }

    #[test]
    fn running_copies_count_against_the_cap() {
        let slots = vec![slot("pc", 4, 2, true)];
        let tasks = vec![
            task("TK001", 1, Some("pc"), "suggested", None),
            task("TK002", 2, Some("pc"), "suggested", None),
            task("TK003", 3, Some("pc"), "suggested", None),
        ];
        let list = build(&tasks, &slots, 300);
        assert_eq!(list.ready_count, 2);
        assert_eq!(list.waiting_count, 1);
        let third = find_item(&list, "TK003").unwrap();
        assert_eq!(third.status, "waiting");
        assert_eq!(third.full_pcs[0].used, 4);
        assert_eq!(list.pcs[0].running_copies, 2);
        assert_eq!(list.pcs[0].used, 4);
    }

    #[test]
    fn waiting_task_is_refused_while_full_and_allowed_when_a_human_starts_it() {
        let slots = vec![slot("pc", 4, 0, true)];
        let waiting = full_entry("pc", 4, 4);
        let mut tasks = vec![
            task("TK001", 1, Some("pc"), "suggested", None),
            task("TK002", 2, Some("pc"), "suggested", None),
            task("TK003", 3, Some("pc"), "suggested", None),
            task("TK004", 4, Some("pc"), "suggested", None),
            task("TK005", 5, None, "waiting", Some(waiting)),
        ];
        let list = build(&tasks, &slots, 400);
        let err = check_human_start(&list, "TK005", true).unwrap_err();
        assert!(err.contains("waiting at position 1"), "{}", err);
        assert!(err.contains("copy cap"), "{}", err);
        assert!(check_human_start(&list, "TK005", false).is_err());
        assert_eq!(tasks[4].state, "created");

        // A human cancels one task; the 5th task becomes ready in the same list.
        tasks[0].state = "cancelled".to_string();
        let list = build(&tasks, &slots, 401);
        assert_eq!(list.ready_count, 4);
        assert_eq!(list.waiting_count, 0);
        let fifth = find_item(&list, "TK005").unwrap();
        assert_eq!(fifth.status, "ready");
        assert_eq!(fifth.pc.as_deref(), Some("pc"));
        assert!(check_human_start(&list, "TK005", true).is_ok());
        assert!(check_human_start(&list, "TK005", false).is_err());

        // Only the human-confirmed start path records the start.
        let mut store = tasks::TaskStore {
            schema: 1,
            next_task: 6,
            tasks: tasks.clone(),
        };
        let started = tasks::start_task(
            &mut store,
            "TK005",
            true,
            Some(("pc".to_string(), "pc".to_string())),
            None,
            None,
            402,
        )
        .unwrap();
        assert_eq!(started.state, "started");
        assert_eq!(started.started_by.as_deref(), Some("human"));
        assert_eq!(find_task_state(&store, "TK005"), "started");
    }

    fn find_task_state(store: &tasks::TaskStore, id: &str) -> String {
        store
            .tasks
            .iter()
            .find(|t| t.id == id)
            .map(|t| t.state.clone())
            .unwrap_or_default()
    }

    #[test]
    fn offline_pc_waits_with_offline_reason_and_no_slot_is_taken() {
        let slots = vec![slot("pc", 4, 0, false)];
        let tasks = vec![task("TK001", 1, Some("pc"), "suggested", None)];
        let list = build(&tasks, &slots, 500);
        assert_eq!(list.ready_count, 0);
        assert_eq!(list.waiting_count, 1);
        let item = find_item(&list, "TK001").unwrap();
        assert_eq!(item.status, "waiting");
        assert!(item.reason.contains("offline"), "{}", item.reason);
        assert!(item.full_pcs.is_empty());
        assert!(item.next_actions.iter().any(|a| a.contains("come back online")));
        assert_eq!(list.pcs[0].pending_tasks, 0);
    }

    #[test]
    fn no_match_tasks_are_not_in_the_capacity_waiting_list() {
        let slots = vec![slot("pc", 4, 0, true)];
        let tasks = vec![task("TK001", 1, None, "no_match", None)];
        let list = build(&tasks, &slots, 600);
        assert_eq!(list.count, 0);
        assert!(list.entries.is_empty());
    }
}
