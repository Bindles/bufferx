//! Live PC registry: one coordinator list of every PC, its state and the
//! project copies on it.
//!
//! The list joins coordinator state (`PcInfo`: heartbeat, job, capacity) with
//! the file maps on this PC (`files::load_all`) and live-copy records. It is
//! read-only: it never changes a PC, a copy or a file.

use crate::files::FileMap;
use crate::jobs::{CoordState, PcInfo, PC_OFFLINE_SECS};
use crate::live_copy::LiveCopyRecord;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const SCHEMA: u32 = 1;
/// A remote PC whose heartbeat is older than this is shown as offline.
pub const PC_STALE_SECS: u64 = 60;

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct PcCopy {
    pub project: String,
    #[serde(default)]
    pub project_id: String,
    pub path: String,
    /// `home`, `archived` or `copy` when no live-copy record exists yet.
    pub role: String,
    pub files: u64,
    pub bytes: u64,
    #[serde(default)]
    pub git: String,
    #[serde(default)]
    pub truncated: bool,
    #[serde(default)]
    pub scanned: Option<u64>,
    #[serde(default)]
    pub last_synced: Option<u64>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct PcEntry {
    pub id: String,
    pub name: String,
    pub local: bool,
    pub remote: bool,
    #[serde(default)]
    pub map_only: bool,
    pub online: bool,
    /// `free`, `busy`, `stale` or `offline`.
    pub state: String,
    pub state_text: String,
    pub ip: String,
    pub os: String,
    pub arch: String,
    pub tags: Vec<String>,
    pub version: String,
    pub capacity: usize,
    pub profiles: usize,
    pub running_profiles: usize,
    pub current_job: Option<String>,
    pub current_title: String,
    pub last_seen: u64,
    pub last_sync: Option<u64>,
    pub copies: Vec<PcCopy>,
    pub copies_count: usize,
    pub copies_bytes: u64,
    pub jobs_done: u64,
    pub jobs_failed: u64,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct PcTotals {
    pub pcs: usize,
    pub online: usize,
    pub stale: usize,
    pub offline: usize,
    pub copies: usize,
    pub copies_bytes: u64,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct PcList {
    pub schema: u32,
    pub now: u64,
    pub local_pc: String,
    pub pcs: Vec<PcEntry>,
    pub totals: PcTotals,
}

fn same_pc(a: &str, b: &str) -> bool {
    let a = a.trim();
    let b = b.trim();
    !a.is_empty() && !b.is_empty() && a.eq_ignore_ascii_case(b)
}

fn norm_path(s: &str) -> String {
    s.replace('\\', "/")
        .trim_end_matches('/')
        .to_ascii_lowercase()
}

fn ago_text(secs: u64) -> String {
    if secs < 60 {
        format!("{}s", secs)
    } else if secs < 3600 {
        format!("{}m", secs / 60)
    } else if secs < 86400 {
        format!("{}h", secs / 3600)
    } else {
        format!("{}d", secs / 86400)
    }
}

/// State of one registered PC from its heartbeat age and current job.
/// Local PCs are always online; remote PCs are online for 20 s, stale up to
/// 60 s and offline after that.
pub fn pc_state(pc: &PcInfo, now: u64) -> (&'static str, String) {
    if !pc.remote {
        return match &pc.current_job {
            Some(j) => ("busy", format!("Local · busy with {}", j)),
            None => ("free", "Local · online and free".to_string()),
        };
    }
    let age = now.saturating_sub(pc.last_seen);
    if age <= PC_OFFLINE_SECS {
        return match &pc.current_job {
            Some(j) => ("busy", format!("Online · busy with {}", j)),
            None => ("free", "Online · free".to_string()),
        };
    }
    if age <= PC_STALE_SECS {
        ("stale", format!("Heartbeat late · last seen {}s ago", age))
    } else {
        ("offline", format!("Offline · last seen {} ago", ago_text(age)))
    }
}

fn canonical_pc(raw: &str, known: &[String], local_id: &str) -> String {
    let raw = raw.trim();
    if raw.is_empty() {
        return String::new();
    }
    if same_pc(raw, local_id) {
        return local_id.to_string();
    }
    if let Some(k) = known.iter().find(|k| same_pc(raw, k)) {
        return k.clone();
    }
    raw.to_string()
}

fn find_record<'a>(
    records: &'a [LiveCopyRecord],
    project_id: &str,
    project: &str,
    path: &str,
) -> Option<&'a LiveCopyRecord> {
    let pid = project_id.trim();
    if !pid.is_empty() {
        if let Some(r) = records
            .iter()
            .find(|r| !r.project_id.trim().is_empty() && r.project_id.trim().eq_ignore_ascii_case(pid))
        {
            return Some(r);
        }
    }
    let name = project.trim();
    if !name.is_empty() {
        if let Some(r) = records
            .iter()
            .find(|r| r.project.trim().eq_ignore_ascii_case(name))
        {
            return Some(r);
        }
    }
    records
        .iter()
        .find(|r| !r.home_path.trim().is_empty() && norm_path(&r.home_path) == norm_path(path))
}

fn copy_role(record: &LiveCopyRecord, pc: &str, path: &str) -> Option<&'static str> {
    let entry = record
        .copies
        .iter()
        .find(|c| same_pc(&c.pc, pc) && norm_path(&c.path) == norm_path(path));
    if entry.map(|c| c.role == "home").unwrap_or(false)
        || (same_pc(&record.home_pc, pc) && norm_path(&record.home_path) == norm_path(path))
    {
        return Some("home");
    }
    if entry.is_some() {
        return Some("archived");
    }
    None
}

fn make_copy(
    map_pc: &str,
    root: &crate::files::RootInfo,
    records: &[LiveCopyRecord],
) -> Option<PcCopy> {
    if !root.exists {
        return None;
    }
    let pc = if root.pc.trim().is_empty() {
        map_pc
    } else {
        root.pc.trim()
    };
    if pc.is_empty() {
        return None;
    }
    let record = find_record(records, &root.project_id, &root.project, &root.root);
    let role = record
        .and_then(|r| copy_role(r, pc, &root.root))
        .unwrap_or("copy")
        .to_string();
    let entry_sync = record.and_then(|r| {
        r.copies
            .iter()
            .find(|c| same_pc(&c.pc, pc) && norm_path(&c.path) == norm_path(&root.root))
            .and_then(|c| c.last_synced)
    });
    let last_synced = entry_sync.or_else(|| {
        if role == "home" {
            record.and_then(|r| r.last_synced)
        } else {
            None
        }
    });
    Some(PcCopy {
        project: root.project.clone(),
        project_id: root.project_id.clone(),
        path: root.root.clone(),
        role,
        files: root.files,
        bytes: root.bytes,
        git: root.git.state.clone(),
        truncated: root.truncated,
        scanned: if root.scanned > 0 { Some(root.scanned) } else { None },
        last_synced,
    })
}

fn entry_from_pc(
    pc: &PcInfo,
    state: &CoordState,
    copies: Vec<PcCopy>,
    now: u64,
) -> PcEntry {
    let (state_name, state_text) = pc_state(pc, now);
    let current_title = pc
        .current_job
        .as_ref()
        .and_then(|jid| state.jobs.iter().find(|j| &j.id == jid))
        .map(|j| j.title.clone())
        .unwrap_or_default();
    let mut copies = copies;
    copies.sort_by(|a, b| {
        a.project
            .to_ascii_lowercase()
            .cmp(&b.project.to_ascii_lowercase())
            .then(a.path.to_ascii_lowercase().cmp(&b.path.to_ascii_lowercase()))
    });
    let copies_bytes = copies.iter().map(|c| c.bytes).sum();
    let last_sync = copies
        .iter()
        .filter_map(|c| c.last_synced.or(c.scanned))
        .max();
    PcEntry {
        id: pc.id.clone(),
        name: pc.name.clone(),
        local: !pc.remote,
        remote: pc.remote,
        map_only: false,
        online: pc.online(now),
        state: state_name.to_string(),
        state_text,
        ip: pc.ip.clone(),
        os: pc.os.clone(),
        arch: pc.arch.clone(),
        tags: pc.tags.clone(),
        version: pc.version.clone(),
        capacity: pc.capacity.max_copies,
        profiles: pc.profiles.len(),
        running_profiles: pc.profiles.iter().filter(|p| p.running).count(),
        current_job: pc.current_job.clone(),
        current_title,
        last_seen: pc.last_seen,
        last_sync,
        copies_count: copies.len(),
        copies_bytes,
        copies,
        jobs_done: pc.jobs_done,
        jobs_failed: pc.jobs_failed,
    }
}

fn map_only_entry(id: &str, copies: Vec<PcCopy>, local: bool) -> PcEntry {
    let mut copies = copies;
    copies.sort_by(|a, b| {
        a.project
            .to_ascii_lowercase()
            .cmp(&b.project.to_ascii_lowercase())
            .then(a.path.to_ascii_lowercase().cmp(&b.path.to_ascii_lowercase()))
    });
    let copies_bytes = copies.iter().map(|c| c.bytes).sum();
    let last_sync = copies
        .iter()
        .filter_map(|c| c.last_synced.or(c.scanned))
        .max();
    PcEntry {
        id: id.to_string(),
        name: id.to_string(),
        local,
        remote: !local,
        map_only: true,
        online: local,
        state: if local { "free" } else { "offline" }.to_string(),
        state_text: if local {
            "Local · online and free".to_string()
        } else {
            "Offline · file map only, no agent registered".to_string()
        },
        capacity: crate::jobs::PcCapacity::default().max_copies,
        last_sync,
        copies_count: copies.len(),
        copies_bytes,
        copies,
        ..Default::default()
    }
}

/// Build the one live PC list: every registered PC plus any PC that has a
/// file map, each with its state and copies.
pub fn build_list(
    state: &CoordState,
    maps: &[FileMap],
    records: &[LiveCopyRecord],
    local_id: &str,
    now: u64,
) -> PcList {
    let local = local_id.trim();
    let mut known: Vec<String> = Vec::new();
    for p in &state.pcs {
        known.push(p.id.clone());
    }
    if !local.is_empty() && !known.iter().any(|k| same_pc(k, local)) {
        known.push(local.to_string());
    }
    if !state.local_pc.trim().is_empty() && !known.iter().any(|k| same_pc(k, &state.local_pc)) {
        known.push(state.local_pc.clone());
    }

    let mut copies_by_pc: BTreeMap<String, Vec<PcCopy>> = BTreeMap::new();
    let mut pc_names: BTreeMap<String, String> = BTreeMap::new();
    for map in maps {
        let map_pc = canonical_pc(&map.pc, &known, local);
        for root in &map.roots {
            let root_pc = if root.pc.trim().is_empty() {
                map_pc.clone()
            } else {
                canonical_pc(&root.pc, &known, local)
            };
            if root_pc.is_empty() {
                continue;
            }
            if let Some(copy) = make_copy(&map_pc, root, records) {
                let key = root_pc.to_ascii_lowercase();
                pc_names.entry(key.clone()).or_insert_with(|| root_pc.clone());
                let slot = copies_by_pc.entry(key).or_default();
                let dup = slot.iter().any(|c| {
                    norm_path(&c.path) == norm_path(&copy.path) && c.project_id == copy.project_id
                });
                if !dup {
                    slot.push(copy);
                }
            }
        }
    }

    let mut entries: Vec<PcEntry> = Vec::new();
    let mut seen: Vec<String> = Vec::new();
    for pc in &state.pcs {
        let id = canonical_pc(&pc.id, &known, local);
        if id.is_empty() || seen.iter().any(|s| same_pc(s, &id)) {
            continue;
        }
        seen.push(id.clone());
        let copies = copies_by_pc.remove(&id.to_ascii_lowercase()).unwrap_or_default();
        let mut entry = entry_from_pc(pc, state, copies, now);
        entry.id = id;
        entries.push(entry);
    }
    // PCs that only have a file map (for example after a coordinator reset).
    for (key, copies) in copies_by_pc {
        let id = pc_names.get(&key).cloned().unwrap_or_else(|| key.clone());
        if seen.iter().any(|s| same_pc(s, &id)) {
            continue;
        }
        seen.push(id.clone());
        let is_local = same_pc(&id, local);
        entries.push(map_only_entry(&id, copies, is_local));
    }
    entries.sort_by(|a, b| {
        (a.state == "offline")
            .cmp(&(b.state == "offline"))
            .then(b.local.cmp(&a.local))
            .then(a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()))
            .then(a.id.cmp(&b.id))
    });

    let online = entries.iter().filter(|e| e.online).count();
    let stale = entries.iter().filter(|e| e.state == "stale").count();
    let offline = entries.iter().filter(|e| e.state == "offline").count();
    let pcs_count = entries.len();
    let copies = entries.iter().map(|e| e.copies_count).sum();
    let copies_bytes = entries.iter().map(|e| e.copies_bytes).sum();
    PcList {
        schema: SCHEMA,
        now,
        local_pc: local.to_string(),
        pcs: entries,
        totals: PcTotals {
            pcs: pcs_count,
            online,
            stale,
            offline,
            copies,
            copies_bytes,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::files::{FileMap, GitState, RootInfo};
    use crate::jobs::{Job, PcCapacity};
    use crate::live_copy::{CopyEntry, LiveCopyRecord};

    fn pc(id: &str, remote: bool, last_seen: u64, job: Option<&str>) -> PcInfo {
        PcInfo {
            id: id.into(),
            name: id.into(),
            os: "linux".into(),
            arch: "x86_64".into(),
            cpu: "cpu".into(),
            ram_gb: 16.0,
            tags: vec!["rust".into()],
            version: "0.2.0".into(),
            ip: if remote { "10.0.0.9".into() } else { String::new() },
            remote,
            registered: 100,
            last_seen,
            current_job: job.map(str::to_string),
            jobs_done: 2,
            jobs_failed: 0,
            avg_secs: None,
            stats: Default::default(),
            caps: Vec::new(),
            profiles: Vec::new(),
            probe: None,
            capacity: PcCapacity::default(),
        }
    }

    fn root(pc: &str, project: &str, path: &str, bytes: u64, scanned: u64) -> RootInfo {
        RootInfo {
            pc: pc.into(),
            project: project.into(),
            root: path.into(),
            files: 3,
            bytes,
            scanned,
            truncated: false,
            exists: true,
            project_id: format!("id-{}", project),
            git: GitState {
                state: "main @ abc1234".into(),
                ..Default::default()
            },
        }
    }

    fn state() -> CoordState {
        CoordState {
            version: 1,
            local_pc: "local".into(),
            next_job: 2,
            jobs: vec![Job {
                id: "J001".into(),
                title: "Build".into(),
                command: "cargo build".into(),
                target: "auto".into(),
                require: Vec::new(),
                project: None,
                root: None,
                send_files: false,
                timeout_secs: 10,
                status: "running".into(),
                created: 100,
                started: Some(101),
                ended: None,
                pc: Some("rig".into()),
                exit_code: None,
                output: String::new(),
                error: None,
                duration_secs: None,
                attempts: 1,
                returned_paths: Vec::new(),
                apply_state: None,
            }],
            pcs: vec![
                pc("local", false, 100, None),
                pc("rig", true, 990, Some("J001")),
                pc("hub", true, 970, None),
                pc("oldpc", true, 900, None),
            ],
            updated: 100,
        }
    }

    #[test]
    fn states_follow_heartbeat_age_and_jobs() {
        let now = 1000;
        let st = state();
        let list = build_list(&st, &[], &[], "local", now);
        let by = |id: &str| list.pcs.iter().find(|p| p.id == id).unwrap().clone();
        assert_eq!(by("local").state, "free");
        assert!(by("local").online);
        assert_eq!(by("rig").state, "busy");
        assert_eq!(by("rig").current_title, "Build");
        assert!(by("rig").online);
        assert_eq!(by("hub").state, "stale");
        assert_eq!(by("hub").state_text, "Heartbeat late · last seen 30s ago");
        assert!(!by("hub").online);
        assert_eq!(by("oldpc").state, "offline");
        assert!(by("oldpc").state_text.starts_with("Offline · last seen"));
        assert_eq!(list.totals.pcs, 4);
        assert_eq!(list.totals.online, 2);
        assert_eq!(list.totals.stale, 1);
        assert_eq!(list.totals.offline, 1);
        assert!(list.pcs.iter().all(|p| p.copies_count == 0));
    }

    #[test]
    fn copies_group_by_pc_with_roles_and_sizes() {
        let now = 1000;
        let st = state();
        let local_map = FileMap {
            version: 1,
            generated: 900,
            pc: "local".into(),
            roots: vec![
                root("local", "alpha", "C:/work/alpha", 1000, 900),
                root("local", "beta", "C:/work/beta", 500, 950),
            ],
            files: Vec::new(),
        };
        let rig_map = FileMap {
            version: 1,
            generated: 920,
            pc: "rig".into(),
            roots: vec![root("rig", "alpha", "/home/me/alpha", 700, 920)],
            files: Vec::new(),
        };
        let ghost_map = FileMap {
            version: 1,
            generated: 800,
            pc: "ghost".into(),
            roots: vec![root("ghost", "gamma", "/srv/gamma", 300, 800)],
            files: Vec::new(),
        };
        let records = vec![LiveCopyRecord {
            project_id: "id-alpha".into(),
            project: "alpha".into(),
            home_pc: "local".into(),
            home_path: "C:/work/alpha".into(),
            copies: vec![
                CopyEntry {
                    pc: "local".into(),
                    path: "C:/work/alpha".into(),
                    role: "home".into(),
                    last_synced: Some(950),
                },
                CopyEntry {
                    pc: "rig".into(),
                    path: "/home/me/alpha".into(),
                    role: "archived".into(),
                    last_synced: None,
                },
            ],
            writer: None,
            last_synced: Some(950),
            updated_at: 950,
        }];
        let list = build_list(
            &st,
            &[local_map, rig_map, ghost_map],
            &records,
            "local",
            now,
        );
        let by = |id: &str| list.pcs.iter().find(|p| p.id == id).unwrap().clone();
        let local = by("local");
        assert_eq!(local.copies_count, 2);
        assert_eq!(local.copies_bytes, 1500);
        assert_eq!(local.last_sync, Some(950));
        let a = local.copies.iter().find(|c| c.project == "alpha").unwrap();
        assert_eq!(a.role, "home");
        assert_eq!(a.last_synced, Some(950));
        let b = local.copies.iter().find(|c| c.project == "beta").unwrap();
        assert_eq!(b.role, "copy");
        assert_eq!(b.files, 3);
        let rig = by("rig");
        assert_eq!(rig.copies_count, 1);
        assert_eq!(rig.copies[0].role, "archived");
        assert_eq!(rig.copies[0].git, "main @ abc1234");
        assert_eq!(rig.last_sync, Some(920));
        // A PC that only has a file map still appears, offline, with its copies.
        let ghost = by("ghost");
        assert!(ghost.map_only);
        assert!(!ghost.online);
        assert_eq!(ghost.state, "offline");
        assert_eq!(ghost.copies_count, 1);
        assert_eq!(ghost.copies[0].project, "gamma");
        // Empty state entry still has its row.
        assert_eq!(by("oldpc").copies_count, 0);
        assert_eq!(list.totals.copies, 4);
        assert_eq!(list.totals.copies_bytes, 2500);
        assert_eq!(list.totals.pcs, 5);
    }
}
