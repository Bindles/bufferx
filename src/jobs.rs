//! Work queue, coordinator state, wait estimates, snapshots and command runner.
//!
//! A job is a shell command a human submitted for a PC's own tools. It is never
//! a Freebuff prompt and it never starts a Freebuff session.

use crate::files;
use crate::metrics;
use crate::pcstats::PcStats;
use crate::store;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant, UNIX_EPOCH};

pub const JOB_TIMEOUT_SECS: u64 = 300;
pub const PC_OFFLINE_SECS: u64 = 20;
pub const SNAP_MAX_BYTES: u64 = 5 * 1024 * 1024;
pub const SNAP_MAX_FILES: usize = 1200;
const MAX_JOBS_KEEP: usize = 80;
const OUT_CAP: usize = 64 * 1024;

/// Capability an agent reports when it can receive file pushes and answer clipboard_get.
/// Old agents do not send it, so transfers get a clear update message instead of hanging.
pub const CAP_TRANSFERS: &str = "transfers";
/// Capability an agent reports when it sends its local profile snapshots and
/// accepts profile start/stop/restart/focus actions from the panel PC.
pub const CAP_PROFILES: &str = "profiles";
/// Capability an agent reports when it can receive direct PC-to-PC file pulls.
pub const CAP_DIRECT: &str = "direct";

/// One account profile reported by a paired PC. It carries state only, never
/// login tokens or file bodies.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct RemoteProfile {
    pub id: String,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub email: String,
    #[serde(default)]
    pub person: String,
    #[serde(default)]
    pub note: String,
    #[serde(default)]
    pub dir: String,
    #[serde(default)]
    pub running: bool,
    #[serde(default)]
    pub signed_in: bool,
    #[serde(default)]
    pub health: String,
    #[serde(default)]
    pub health_text: String,
    #[serde(default)]
    pub pid: Option<u32>,
    #[serde(default)]
    pub port: Option<u16>,
    #[serde(default)]
    pub started: Option<u64>,
    #[serde(default)]
    pub last_started: u64,
    #[serde(default)]
    pub mem_bytes: u64,
    #[serde(default)]
    pub recent_errors: u64,
    #[serde(default)]
    pub last_line: String,
    #[serde(default)]
    pub log_tail: String,
    #[serde(default)]
    pub color_index: usize,
    #[serde(default)]
    pub session_secs_today: u64,
    #[serde(default)]
    pub sessions: u64,
    #[serde(default)]
    pub last_used: Option<u64>,
    #[serde(default)]
    pub account_ids: Vec<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct PcInfo {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub os: String,
    #[serde(default)]
    pub arch: String,
    #[serde(default)]
    pub cpu: String,
    #[serde(default)]
    pub ram_gb: f64,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub ip: String,
    #[serde(default)]
    pub remote: bool,
    #[serde(default)]
    pub registered: u64,
    #[serde(default)]
    pub last_seen: u64,
    #[serde(default)]
    pub current_job: Option<String>,
    #[serde(default)]
    pub jobs_done: u64,
    #[serde(default)]
    pub jobs_failed: u64,
    #[serde(default)]
    pub avg_secs: Option<f64>,
    #[serde(default)]
    pub stats: PcStats,
    #[serde(default)]
    pub caps: Vec<String>,
    /// Latest profile snapshot from a paired PC (state only).
    #[serde(default)]
    pub profiles: Vec<RemoteProfile>,
    /// Latest real probe report from this PC (tool versions, login, GPU).
    #[serde(default)]
    pub probe: Option<crate::probe::ProbeReport>,
    /// Capacity reported by this PC (copy cap and start limits).
    #[serde(default)]
    pub capacity: PcCapacity,
}

/// Capacity a PC reports on register and heartbeat: the copy cap and start
/// limits this PC works with. Free disk and RAM are live numbers in `stats`.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct PcCapacity {
    #[serde(default = "default_max_copies")]
    pub max_copies: usize,
    #[serde(default = "default_disk_floor")]
    pub disk_floor_gb: f64,
    #[serde(default = "default_mem_warn")]
    pub mem_warn_gb: f64,
}

fn default_max_copies() -> usize {
    crate::limits::DEFAULT_MAX_COPIES
}

fn default_disk_floor() -> f64 {
    crate::limits::DEFAULT_DISK_FLOOR_GB
}

fn default_mem_warn() -> f64 {
    crate::limits::DEFAULT_MEM_WARN_GB
}

impl Default for PcCapacity {
    fn default() -> Self {
        PcCapacity {
            max_copies: default_max_copies(),
            disk_floor_gb: default_disk_floor(),
            mem_warn_gb: default_mem_warn(),
        }
    }
}

impl PcCapacity {
    /// Read this PC's real limits from the same env switches the CLI uses.
    pub fn from_env() -> Self {
        let l = crate::limits::Limits::from_env();
        PcCapacity {
            max_copies: l.max_copies,
            disk_floor_gb: l.disk_floor_gb,
            mem_warn_gb: l.mem_warn_gb,
        }
    }
}

/// Keep a reported capacity in a sane range. Zero or bad numbers fall back to
/// the defaults instead of making a PC look unusable.
#[allow(dead_code)]
pub fn clean_capacity(cap: &PcCapacity) -> PcCapacity {
    let d = PcCapacity::default();
    PcCapacity {
        max_copies: if cap.max_copies == 0 { d.max_copies } else { cap.max_copies.min(64) },
        disk_floor_gb: if cap.disk_floor_gb.is_finite() && cap.disk_floor_gb >= 0.0 && cap.disk_floor_gb <= 100_000.0 {
            cap.disk_floor_gb
        } else {
            d.disk_floor_gb
        },
        mem_warn_gb: if cap.mem_warn_gb.is_finite() && cap.mem_warn_gb >= 0.0 && cap.mem_warn_gb <= 100_000.0 {
            cap.mem_warn_gb
        } else {
            d.mem_warn_gb
        },
    }
}

/// Normalize a reported tool list: lowercase, bounded, de-duplicated.
#[allow(dead_code)]
pub fn clean_tools(raw: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for t in raw {
        let t = t.trim().to_lowercase();
        if t.is_empty() || t.len() > 32 || out.len() >= 64 {
            continue;
        }
        if !t.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.') {
            continue;
        }
        if !out.contains(&t) {
            out.push(t);
        }
    }
    out
}

impl PcInfo {
    pub fn online(&self, now: u64) -> bool {
        !self.remote || now.saturating_sub(self.last_seen) <= PC_OFFLINE_SECS
    }

    /// Local profiles always have the full protocol. A remote PC needs the capability flag.
    pub fn can_transfer(&self) -> bool {
        !self.remote || self.caps.iter().any(|c| c == CAP_TRANSFERS)
    }

    /// True when this PC can report and control its local accounts from the panel.
    pub fn can_profiles(&self) -> bool {
        !self.remote || self.caps.iter().any(|c| c == CAP_PROFILES)
    }

    /// True when this PC can receive a direct PC-to-PC file pull.
    pub fn can_direct(&self) -> bool {
        !self.remote || self.caps.iter().any(|c| c == CAP_DIRECT)
    }
}

/// Keep only short, known capability words from an agent register call.
pub fn clean_caps(raw: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for c in raw {
        let c = c.trim().to_ascii_lowercase();
        if (c == CAP_TRANSFERS || c == CAP_PROFILES || c == CAP_DIRECT) && !out.contains(&c) {
            out.push(c);
        }
    }
    out
}

fn cut_chars(s: &str, max: usize) -> String {
    s.chars().take(max).collect()
}

/// Keep a bounded, de-duplicated profile snapshot from an agent. Registers and
/// heartbeats are trusted with the shared token, but a buggy agent must not
/// flood coordinator state.
pub fn clean_profiles(list: Vec<RemoteProfile>) -> Vec<RemoteProfile> {
    let mut out: Vec<RemoteProfile> = Vec::new();
    for mut p in list {
        let id = p.id.trim().to_lowercase();
        if id.is_empty()
            || id.len() > 40
            || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.')
            || out.iter().any(|x| x.id == id)
        {
            continue;
        }
        p.id = id;
        p.label = cut_chars(p.label.trim(), 120);
        p.email = cut_chars(p.email.trim(), 160);
        p.person = cut_chars(p.person.trim(), 120);
        p.note = cut_chars(p.note.trim(), 300);
        p.dir = cut_chars(p.dir.trim(), 400);
        p.health = cut_chars(p.health.trim(), 20);
        p.health_text = cut_chars(p.health_text.trim(), 160);
        p.last_line = cut_chars(p.last_line.trim(), 400);
        p.log_tail = cut_chars(p.log_tail.trim(), 4000);
        p.account_ids = p
            .account_ids
            .iter()
            .map(|a| cut_chars(a.trim(), 40))
            .filter(|a| !a.is_empty())
            .take(16)
            .collect();
        out.push(p);
        if out.len() >= 32 {
            break;
        }
    }
    out
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Job {
    pub id: String,
    pub title: String,
    pub command: String,
    /// "auto" or a PC id.
    #[serde(default = "auto_target")]
    pub target: String,
    #[serde(default)]
    pub require: Vec<String>,
    #[serde(default)]
    pub project: Option<String>,
    /// Folder on the coordinator PC: working folder, or the folder to snapshot.
    #[serde(default)]
    pub root: Option<String>,
    #[serde(default)]
    pub send_files: bool,
    #[serde(default)]
    pub timeout_secs: u64,
    /// queued, running, done, failed, canceled
    pub status: String,
    pub created: u64,
    #[serde(default)]
    pub started: Option<u64>,
    #[serde(default)]
    pub ended: Option<u64>,
    #[serde(default)]
    pub pc: Option<String>,
    #[serde(default)]
    pub exit_code: Option<i32>,
    #[serde(default)]
    pub output: String,
    #[serde(default)]
    pub error: Option<String>,
    #[serde(default)]
    pub duration_secs: Option<f64>,
    #[serde(default)]
    pub attempts: u32,
    #[serde(default)]
    pub returned_paths: Vec<String>,
    #[serde(default)]
    pub apply_state: Option<String>,
}

fn auto_target() -> String {
    "auto".to_string()
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct WaitInfo {
    pub estimate_secs: Option<u64>,
    pub basis: String,
    pub samples: u64,
    pub workers: u64,
    pub ahead: u64,
    pub avg_job_secs: Option<f64>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct CoordState {
    pub version: u32,
    pub local_pc: String,
    pub next_job: u64,
    pub jobs: Vec<Job>,
    pub pcs: Vec<PcInfo>,
    pub updated: u64,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct SnapFile {
    pub path: String,
    /// Base64 bytes.
    pub data: String,
    #[serde(default)]
    pub modified: u64,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Snapshot {
    #[serde(default)]
    pub root_name: String,
    #[serde(default)]
    pub bytes: u64,
    #[serde(default)]
    pub files: Vec<SnapFile>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct JobPacket {
    pub job: Job,
    #[serde(default)]
    pub snapshot: Option<Snapshot>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct AgentResult {
    pub job_id: String,
    #[serde(default)]
    pub pc: String,
    pub exit_code: Option<i32>,
    pub output: String,
    pub error: Option<String>,
    pub duration_secs: f64,
    #[serde(default)]
    pub timed_out: bool,
    #[serde(default)]
    pub files: Option<Snapshot>,
}

#[derive(Debug, Clone)]
pub struct ExecOutcome {
    pub exit_code: Option<i32>,
    pub output: String,
    pub timed_out: bool,
    pub duration_secs: f64,
    pub spawn_error: Option<String>,
}

// ---------------------------------------------------------------------------
// State file

pub fn state_path() -> PathBuf {
    store::config_dir().join("coordinator.json")
}

pub fn results_root() -> PathBuf {
    store::config_dir().join("job_results")
}

fn safe_id(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
            out.push(c);
        } else {
            out.push('-');
        }
    }
    if out.is_empty() {
        "job".into()
    } else {
        out
    }
}

pub fn load_state(local_pc: &str) -> CoordState {
    let now = store::now();
    let mut st = fs::read_to_string(state_path())
        .ok()
        .and_then(|t| serde_json::from_str::<CoordState>(&t).ok())
        .unwrap_or_else(|| CoordState {
            version: 1,
            local_pc: local_pc.to_string(),
            next_job: 1,
            jobs: Vec::new(),
            pcs: Vec::new(),
            updated: now,
        });
    if st.version == 0 {
        st.version = 1;
    }
    if st.local_pc.is_empty() {
        st.local_pc = local_pc.to_string();
    }
    if st.next_job == 0 {
        st.next_job = 1;
    }
    st
}

pub fn save_state(state: &CoordState) {
    let path = state_path();
    if let Some(p) = path.parent() {
        let _ = fs::create_dir_all(p);
    }
    if let Ok(text) = serde_json::to_string_pretty(state) {
        let tmp = path.with_extension(format!("json.tmp{}", std::process::id()));
        if fs::write(&tmp, &text).is_ok() {
            if fs::rename(&tmp, &path).is_err() {
                let _ = fs::remove_file(&path);
                let _ = fs::rename(&tmp, &path);
            }
        }
    }
}

/// Ensure the coordinator PC is listed as a local worker.
pub fn ensure_local_pc(state: &mut CoordState, info: &PcInfo) {
    let now = store::now();
    if let Some(pc) = state.pcs.iter_mut().find(|p| p.id == info.id) {
        pc.name = info.name.clone();
        pc.os = info.os.clone();
        pc.arch = info.arch.clone();
        pc.cpu = info.cpu.clone();
        pc.ram_gb = info.ram_gb;
        pc.tags = info.tags.clone();
        pc.version = info.version.clone();
        pc.capacity = info.capacity.clone();
        if !info.ip.is_empty() {
            pc.ip = info.ip.clone();
        }
        pc.remote = false;
        pc.last_seen = now;
        if pc.registered == 0 {
            pc.registered = now;
        }
    } else {
        let mut pc = info.clone();
        pc.remote = false;
        pc.registered = now;
        pc.last_seen = now;
        state.pcs.push(pc);
    }
}

/// On server start, jobs that were "running" have no live worker. Requeue them once.
pub fn recover_on_start(state: &mut CoordState, now: u64) {
    for pc in state.pcs.iter_mut() {
        pc.current_job = None;
    }
    let mut failed: Vec<(String, String)> = Vec::new();
    for j in state.jobs.iter_mut() {
        if j.status == "running" {
            if j.attempts >= 2 {
                j.status = "failed".into();
                j.ended = Some(now);
                j.error = Some("interrupted when the coordinator stopped".into());
                if let Some(pc) = &j.pc {
                    failed.push((j.id.clone(), pc.clone()));
                }
            } else {
                j.status = "queued".into();
                j.pc = None;
                j.started = None;
                j.error = Some("requeued after coordinator restart".into());
            }
        }
    }
    for (_, pc_id) in failed {
        if let Some(pc) = state.pcs.iter_mut().find(|p| p.id == pc_id) {
            pc.jobs_failed += 1;
        }
    }
}

pub fn local_pc(id: &str, name: &str, tags: Vec<String>, cpu: &str, ram_gb: f64) -> PcInfo {
    PcInfo {
        id: id.to_string(),
        name: name.to_string(),
        os: std::env::consts::OS.to_string(),
        arch: std::env::consts::ARCH.to_string(),
        cpu: cpu.to_string(),
        ram_gb,
        tags,
        version: env!("CARGO_PKG_VERSION").to_string(),
        ip: crate::network::local_net().local_ip,
        remote: false,
        registered: store::now(),
        last_seen: store::now(),
        current_job: None,
        jobs_done: 0,
        jobs_failed: 0,
        avg_secs: None,
        stats: PcStats::default(),
        caps: vec![
            CAP_TRANSFERS.to_string(),
            CAP_PROFILES.to_string(),
            CAP_DIRECT.to_string(),
        ],
        profiles: Vec::new(),
        probe: crate::probe::load().ok(),
        capacity: PcCapacity::from_env(),
    }
}

// ---------------------------------------------------------------------------
// Queue

pub fn new_job(
    state: &mut CoordState,
    title: &str,
    command: &str,
    target: &str,
    require: Vec<String>,
    project: Option<String>,
    root: Option<String>,
    send_files: bool,
    timeout_secs: Option<u64>,
) -> Job {
    let now = store::now();
    let n = state.next_job.max(1);
    state.next_job = n + 1;
    let job = Job {
        id: format!("J{:03}", n),
        title: title.trim().to_string(),
        command: command.trim().to_string(),
        target: if target.trim().is_empty() {
            "auto".into()
        } else {
            target.trim().to_string()
        },
        require: require
            .into_iter()
            .map(|t| t.trim().to_lowercase())
            .filter(|t| !t.is_empty())
            .collect(),
        project,
        root,
        send_files,
        timeout_secs: timeout_secs.unwrap_or(JOB_TIMEOUT_SECS).clamp(5, 3600),
        status: "queued".into(),
        created: now,
        started: None,
        ended: None,
        pc: None,
        exit_code: None,
        output: String::new(),
        error: None,
        duration_secs: None,
        attempts: 0,
        returned_paths: Vec::new(),
        apply_state: None,
    };
    state.jobs.push(job.clone());
    prune_jobs(state);
    state.updated = now;
    job
}

fn prune_jobs(state: &mut CoordState) {
    while state.jobs.len() > MAX_JOBS_KEEP {
        let idx = state
            .jobs
            .iter()
            .position(|j| !matches!(j.status.as_str(), "queued" | "running"));
        match idx {
            Some(i) => {
                let j = state.jobs.remove(i);
                let _ = discard_result(&j.id);
            }
            None => break,
        }
    }
}

fn eligible(pc: &PcInfo, job: &Job, now: u64) -> bool {
    if !pc.online(now) {
        return false;
    }
    if job.target != "auto" && job.target != pc.id {
        return false;
    }
    job.require.iter().all(|t| pc.tags.iter().any(|x| x.eq_ignore_ascii_case(t)))
}

/// Claim the first compatible queued job for this PC. Caller persists state.
pub fn claim_job(state: &mut CoordState, pc_id: &str, now: u64) -> Option<Job> {
    let pc_idx = state.pcs.iter().position(|p| p.id == pc_id)?;
    if state.pcs[pc_idx].current_job.is_some() {
        return None;
    }
    let idx = state.jobs.iter().position(|j| {
        j.status == "queued" && eligible(&state.pcs[pc_idx], j, now)
    })?;
    let job_id = state.jobs[idx].id.clone();
    {
        let j = &mut state.jobs[idx];
        j.status = "running".into();
        j.started = Some(now);
        j.pc = Some(pc_id.to_string());
        j.attempts += 1;
        j.error = None;
        j.ended = None;
        j.duration_secs = None;
        j.exit_code = None;
        j.output.clear();
    }
    state.pcs[pc_idx].current_job = Some(job_id);
    state.pcs[pc_idx].last_seen = now;
    state.updated = now;
    Some(state.jobs[idx].clone())
}

pub fn cancel_job(state: &mut CoordState, job_id: &str) -> Result<Job, String> {
    let now = store::now();
    let j = state
        .jobs
        .iter_mut()
        .find(|j| j.id == job_id)
        .ok_or_else(|| format!("no such job: {}", job_id))?;
    if j.status != "queued" {
        return Err(format!(
            "job {} is {}; only queued jobs can be canceled here",
            job_id, j.status
        ));
    }
    j.status = "canceled".into();
    j.ended = Some(now);
    state.updated = now;
    Ok(j.clone())
}

/// Put a PC's current job back in the queue (or fail it after 2 attempts).
pub fn requeue_pc_job(state: &mut CoordState, pc_id: &str, now: u64) {
    let job_id = match state.pcs.iter_mut().find(|p| p.id == pc_id) {
        Some(pc) => pc.current_job.take(),
        None => None,
    };
    let Some(job_id) = job_id else { return };
    let Some(job) = state.jobs.iter_mut().find(|j| j.id == job_id) else {
        return;
    };
    if job.status != "running" {
        return;
    }
    if job.attempts >= 2 {
        job.status = "failed".into();
        job.ended = Some(now);
        job.duration_secs = job
            .started
            .map(|s| now.saturating_sub(s) as f64);
        job.error = Some(format!("{} went offline during the job", pc_id));
        metrics::record_event(metrics::Event {
            ts: now,
            kind: "job_failed".into(),
            profile: None,
            pc: Some(pc_id.to_string()),
            job: Some(job.id.clone()),
            title: Some(job.title.clone()),
            duration_secs: job.duration_secs,
            detail: Some("PC went offline".into()),
        });
        if let Some(pc) = state.pcs.iter_mut().find(|p| p.id == pc_id) {
            pc.jobs_failed += 1;
        }
    } else {
        job.status = "queued".into();
        job.pc = None;
        job.started = None;
        job.ended = None;
        job.output.clear();
        job.error = Some(format!("requeued: {} went offline", pc_id));
    }
    state.updated = now;
}

pub fn requeue_stale(state: &mut CoordState, now: u64) {
    let offline: Vec<String> = state
        .pcs
        .iter()
        .filter(|p| p.remote && !p.online(now) && p.current_job.is_some())
        .map(|p| p.id.clone())
        .collect();
    for pc_id in offline {
        requeue_pc_job(state, &pc_id, now);
    }
}

/// Finished jobs newest first, capped. Used for averages and the panel.
fn finished(state: &CoordState) -> Vec<&Job> {
    state
        .jobs
        .iter()
        .rev()
        .filter(|j| matches!(j.status.as_str(), "done" | "failed") && j.duration_secs.is_some())
        .collect()
}

fn mean(v: &[f64]) -> Option<f64> {
    if v.is_empty() {
        None
    } else {
        Some(v.iter().sum::<f64>() / v.len() as f64)
    }
}

/// Wait estimate with context. Uses at most the last 50 finished jobs, so it stays cheap.
pub fn wait_info(state: &CoordState, job: &Job, now: u64) -> WaitInfo {
    let recent: Vec<&Job> = finished(state).into_iter().take(50).collect();
    let (avg, samples): (Option<f64>, u64) = if job.target != "auto" {
        let per: Vec<f64> = recent
            .iter()
            .filter(|j| j.pc.as_deref() == Some(job.target.as_str()))
            .filter_map(|j| j.duration_secs)
            .collect();
        if !per.is_empty() {
            (mean(&per), per.len() as u64)
        } else {
            let all: Vec<f64> = recent.iter().filter_map(|j| j.duration_secs).collect();
            (mean(&all), all.len() as u64)
        }
    } else {
        let all: Vec<f64> = recent.iter().filter_map(|j| j.duration_secs).collect();
        (mean(&all), all.len() as u64)
    };

    let workers: Vec<&PcInfo> = state
        .pcs
        .iter()
        .filter(|p| eligible(p, job, now))
        .collect();

    if workers.is_empty() {
        let basis = if job.target == "auto" {
            if job.require.is_empty() {
                "No PC is online".to_string()
            } else {
                format!("No online PC has tags: {}", job.require.join(", "))
            }
        } else if let Some(pc) = state.pcs.iter().find(|p| p.id == job.target) {
            if !pc.online(now) {
                format!("{} is offline", pc.name)
            } else {
                format!("{} is missing tags: {}", pc.name, job.require.join(", "))
            }
        } else {
            format!("Unknown PC: {}", job.target)
        };
        return WaitInfo {
            estimate_secs: None,
            basis,
            samples,
            workers: 0,
            ahead: 0,
            avg_job_secs: avg,
        };
    }

    let worker_ids: Vec<&str> = workers.iter().map(|p| p.id.as_str()).collect();
    let idle = workers.iter().filter(|p| p.current_job.is_none()).count();

    // Queued jobs ahead that these workers could take first.
    let pos = state.jobs.iter().position(|j| j.id == job.id).unwrap_or(0);
    let ahead = state.jobs[..pos]
        .iter()
        .filter(|j| j.status == "queued")
        .filter(|j| {
            if job.target != "auto" {
                j.target == "auto" || j.target == job.target
            } else {
                j.target == "auto" || worker_ids.contains(&j.target.as_str())
            }
        })
        .filter(|j| {
            workers
                .iter()
                .any(|p| j.require.iter().all(|t| p.tags.iter().any(|x| x.eq_ignore_ascii_case(t))))
        })
        .count() as u64;

    if ahead < idle as u64 && idle > 0 {
        return WaitInfo {
            estimate_secs: Some(0),
            basis: format!(
                "A worker is free · starts on the next poll · {} online",
                workers.len()
            ),
            samples,
            workers: workers.len() as u64,
            ahead,
            avg_job_secs: avg,
        };
    }

    let Some(avg_val) = avg else {
        return WaitInfo {
            estimate_secs: None,
            basis: format!(
                "{} job(s) ahead · no finished jobs yet, so no estimate",
                ahead
            ),
            samples,
            workers: workers.len() as u64,
            ahead,
            avg_job_secs: None,
        };
    };

    let mut busy_remaining = 0.0_f64;
    for pc in &workers {
        if let Some(jid) = &pc.current_job {
            if let Some(run) = state.jobs.iter().find(|j| &j.id == jid && j.status == "running") {
                let elapsed = run
                    .started
                    .map(|s| now.saturating_sub(s) as f64)
                    .unwrap_or(0.0);
                let avg_pc = recent
                    .iter()
                    .filter(|j| j.pc.as_deref() == Some(pc.id.as_str()))
                    .filter_map(|j| j.duration_secs)
                    .collect::<Vec<_>>();
                let a = if avg_pc.len() >= 2 {
                    mean(&avg_pc).unwrap_or(avg_val)
                } else {
                    avg_val
                };
                busy_remaining += (a - elapsed).max(3.0);
            }
        }
    }
    let total = busy_remaining + ahead as f64 * avg_val;
    let est = (total / workers.len() as f64).ceil().max(1.0) as u64;
    let target_note = if job.target == "auto" {
        String::new()
    } else {
        format!(" on {}", job.target)
    };
    WaitInfo {
        estimate_secs: Some(est),
        basis: format!(
            "avg {:.1}s from {} past job{} · {} ahead · {} online{}",
            avg_val,
            samples,
            if samples == 1 { "" } else { "s" },
            ahead,
            workers.len(),
            target_note
        ),
        samples,
        workers: workers.len() as u64,
        ahead,
        avg_job_secs: Some(avg_val),
    }
}

// ---------------------------------------------------------------------------
// Finish, apply, discard

fn save_input_snapshot(job_id: &str, snap: &Snapshot) -> Result<(), String> {
    let dir = results_root().join(safe_id(job_id));
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let text = serde_json::to_string(snap).map_err(|e| e.to_string())?;
    fs::write(dir.join("input.json"), text).map_err(|e| e.to_string())
}

fn load_input_snapshot(job_id: &str) -> Result<Snapshot, String> {
    let path = results_root().join(safe_id(job_id)).join("input.json");
    let text = fs::read_to_string(&path)
        .map_err(|e| format!("no input snapshot for {}: {}", job_id, e))?;
    serde_json::from_str(&text).map_err(|e| format!("bad input snapshot: {}", e))
}

fn check_apply_conflicts(root: &Path, input: &Snapshot, returned: &Snapshot) -> Result<(), String> {
    let mut conflicts: Vec<String> = Vec::new();
    for f in &returned.files {
        let Some(path) = safe_join(root, &f.path) else {
            conflicts.push(f.path.clone());
            continue;
        };
        match input.files.iter().find(|x| x.path == f.path) {
            Some(before) => {
                let current = fs::read(&path).ok();
                let expected = b64_decode(&before.data).ok();
                if current != expected {
                    conflicts.push(f.path.clone());
                }
            }
            None => {
                if path.exists() {
                    conflicts.push(f.path.clone());
                }
            }
        }
    }
    if conflicts.is_empty() {
        Ok(())
    } else {
        conflicts.sort();
        conflicts.dedup();
        Err(format!(
            "home copy changed since the job started: {}. Discard the result or run the job again.",
            conflicts.join(", ")
        ))
    }
}

fn save_result(job_id: &str, snap: &Snapshot) -> Result<Vec<String>, String> {
    let dir = results_root().join(safe_id(job_id));
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let text = serde_json::to_string(snap).map_err(|e| e.to_string())?;
    fs::write(dir.join("snapshot.json"), text).map_err(|e| e.to_string())?;
    Ok(snap.files.iter().map(|f| f.path.clone()).collect())
}

pub fn load_result(job_id: &str) -> Result<Snapshot, String> {
    let path = results_root().join(safe_id(job_id)).join("snapshot.json");
    let text = fs::read_to_string(&path)
        .map_err(|e| format!("no returned files for {}: {}", job_id, e))?;
    serde_json::from_str(&text).map_err(|e| format!("bad returned files: {}", e))
}

fn discard_result(job_id: &str) -> Result<(), String> {
    let dir = results_root().join(safe_id(job_id));
    if dir.exists() {
        fs::remove_dir_all(&dir).map_err(|e| e.to_string())?;
    }
    Ok(())
}

fn clip_out(text: &str) -> String {
    if text.len() <= OUT_CAP {
        return text.to_string();
    }
    let mut end = OUT_CAP;
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}\n[output cut at {} KB]", &text[..end], OUT_CAP / 1024)
}

/// Finish a running job. `files` are changed files sent back by the worker.
pub fn complete_job(
    state: &mut CoordState,
    job_id: &str,
    exit_code: Option<i32>,
    output: &str,
    error: Option<String>,
    timed_out: bool,
    duration_secs: f64,
    files: Option<Snapshot>,
    now: u64,
) -> Result<Job, String> {
    let pc_id = {
        let job = state
            .jobs
            .iter()
            .find(|j| j.id == job_id)
            .ok_or_else(|| format!("no such job: {}", job_id))?;
        job.pc.clone().unwrap_or_default()
    };
    let mut final_error = error;
    if timed_out && final_error.is_none() {
        final_error = Some(format!("timed out after {}s", JOB_TIMEOUT_SECS));
    }
    if final_error.is_none() && exit_code != Some(0) {
        final_error = Some(match exit_code {
            Some(c) => format!("exit code {}", c),
            None => "command ended without an exit code".to_string(),
        });
    }
    let success = final_error.is_none();
    let mut returned_paths: Vec<String> = Vec::new();
    let mut files_warning: Option<String> = None;
    if let Some(snap) = files {
        if !snap.files.is_empty() {
            match save_result(job_id, &snap) {
                Ok(paths) => returned_paths = paths,
                Err(e) => files_warning = Some(format!("changes could not be stored: {}", e)),
            }
        }
    }
    let mut out_text = clip_out(output);
    if let Some(w) = files_warning {
        if !out_text.is_empty() && !out_text.ends_with('\n') {
            out_text.push('\n');
        }
        out_text.push_str(&format!("[{}]", w));
    }

    let job = state
        .jobs
        .iter_mut()
        .find(|j| j.id == job_id)
        .ok_or_else(|| format!("no such job: {}", job_id))?;
    job.status = if success { "done".into() } else { "failed".into() };
    job.exit_code = exit_code;
    job.output = out_text;
    job.error = final_error.clone();
    job.ended = Some(now);
    job.duration_secs = Some(duration_secs);
    job.returned_paths = returned_paths.clone();
    let title = job.title.clone();
    let jid = job.id.clone();

    if let Some(pc) = state.pcs.iter_mut().find(|p| p.id == pc_id) {
        pc.current_job = None;
        pc.last_seen = now;
        if success {
            pc.jobs_done += 1;
        } else {
            pc.jobs_failed += 1;
        }
        let n = (pc.jobs_done + pc.jobs_failed) as f64;
        let prev = pc.avg_secs.unwrap_or(0.0) * (n - 1.0).max(0.0);
        pc.avg_secs = Some((prev + duration_secs) / n.max(1.0));
    }
    state.updated = now;

    metrics::record_event(metrics::Event {
        ts: now,
        kind: if success { "job_done".into() } else { "job_failed".into() },
        profile: None,
        pc: if pc_id.is_empty() { None } else { Some(pc_id) },
        job: Some(jid),
        title: Some(title),
        duration_secs: Some(duration_secs),
        detail: final_error,
    });
    Ok(job.clone())
}

pub fn apply_returned(state: &mut CoordState, job_id: &str) -> Result<usize, String> {
    let root = {
        let job = state
            .jobs
            .iter()
            .find(|j| j.id == job_id)
            .ok_or_else(|| format!("no such job: {}", job_id))?;
        if job.returned_paths.is_empty() {
            return Err("this job has no returned files".into());
        }
        if job.apply_state.as_deref() == Some("applied") {
            return Err("these changes are already applied".into());
        }
        job.root
            .clone()
            .ok_or_else(|| "this job has no project folder".to_string())?
    };
    let snap = load_result(job_id)?;
    let input = load_input_snapshot(job_id)
        .map_err(|_| "cannot verify the home copy for this job. Run the job again.".to_string())?;
    check_apply_conflicts(Path::new(&root), &input, &snap)?;
    let n = apply_snapshot(Path::new(&root), &snap)?;
    if let Some(job) = state.jobs.iter_mut().find(|j| j.id == job_id) {
        job.apply_state = Some("applied".into());
    }
    metrics::record_event(metrics::Event {
        ts: store::now(),
        kind: "changes_applied".into(),
        profile: None,
        pc: None,
        job: Some(job_id.to_string()),
        title: None,
        duration_secs: None,
        detail: Some(format!("{} file(s) into {}", n, root)),
    });
    Ok(n)
}

pub fn discard_returned(state: &mut CoordState, job_id: &str) -> Result<(), String> {
    let job = state
        .jobs
        .iter_mut()
        .find(|j| j.id == job_id)
        .ok_or_else(|| format!("no such job: {}", job_id))?;
    if job.returned_paths.is_empty() && job.apply_state.is_none() {
        return Err("this job has no returned files".into());
    }
    discard_result(job_id)?;
    job.returned_paths.clear();
    job.apply_state = Some("discarded".into());
    Ok(())
}

// ---------------------------------------------------------------------------
// Snapshots and base64

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

pub fn b64_encode(data: &[u8]) -> String {
    let mut out = String::with_capacity((data.len() + 2) / 3 * 4);
    let mut i = 0;
    while i + 3 <= data.len() {
        let n = ((data[i] as u32) << 16) | ((data[i + 1] as u32) << 8) | data[i + 2] as u32;
        out.push(B64[(n >> 18) as usize & 63] as char);
        out.push(B64[(n >> 12) as usize & 63] as char);
        out.push(B64[(n >> 6) as usize & 63] as char);
        out.push(B64[n as usize & 63] as char);
        i += 3;
    }
    let left = data.len() - i;
    if left == 1 {
        let n = (data[i] as u32) << 16;
        out.push(B64[(n >> 18) as usize & 63] as char);
        out.push(B64[(n >> 12) as usize & 63] as char);
        out.push('=');
        out.push('=');
    } else if left == 2 {
        let n = ((data[i] as u32) << 16) | ((data[i + 1] as u32) << 8);
        out.push(B64[(n >> 18) as usize & 63] as char);
        out.push(B64[(n >> 12) as usize & 63] as char);
        out.push(B64[(n >> 6) as usize & 63] as char);
        out.push('=');
    }
    out
}

fn b64_val(c: u8) -> Option<u8> {
    match c {
        b'A'..=b'Z' => Some(c - b'A'),
        b'a'..=b'z' => Some(c - b'a' + 26),
        b'0'..=b'9' => Some(c - b'0' + 52),
        b'+' => Some(62),
        b'/' => Some(63),
        _ => None,
    }
}

pub fn b64_decode(s: &str) -> Result<Vec<u8>, String> {
    let mut vals: Vec<u8> = Vec::new();
    for b in s.bytes() {
        if b == b'=' || b == b'\n' || b == b'\r' || b == b' ' {
            continue;
        }
        match b64_val(b) {
            Some(v) => vals.push(v),
            None => return Err("invalid base64".into()),
        }
    }
    let mut out = Vec::with_capacity(vals.len() / 4 * 3);
    let mut i = 0;
    while i + 4 <= vals.len() {
        let n = ((vals[i] as u32) << 18)
            | ((vals[i + 1] as u32) << 12)
            | ((vals[i + 2] as u32) << 6)
            | vals[i + 3] as u32;
        out.push((n >> 16) as u8);
        out.push((n >> 8) as u8);
        out.push(n as u8);
        i += 4;
    }
    let rem = vals.len() - i;
    if rem == 1 {
        return Err("invalid base64 length".into());
    } else if rem == 2 {
        let n = ((vals[i] as u32) << 18) | ((vals[i + 1] as u32) << 12);
        out.push((n >> 16) as u8);
    } else if rem == 3 {
        let n = ((vals[i] as u32) << 18)
            | ((vals[i + 1] as u32) << 12)
            | ((vals[i + 2] as u32) << 6);
        out.push((n >> 16) as u8);
        out.push((n >> 8) as u8);
    }
    Ok(out)
}

/// Reject absolute paths, drive letters, `..`, NUL and odd separators.
pub fn safe_join(base: &Path, rel: &str) -> Option<PathBuf> {
    if rel.is_empty()
        || rel.contains('\0')
        || rel.contains(':')
        || rel.starts_with('/')
        || rel.starts_with('\\')
    {
        return None;
    }
    let mut out = base.to_path_buf();
    for part in rel.split(['/', '\\']) {
        if part.is_empty() || part == "." {
            continue;
        }
        if part == ".." {
            return None;
        }
        if part.contains(':') || part.contains('\0') {
            return None;
        }
        out.push(part);
    }
    if out == base {
        None
    } else {
        Some(out)
    }
}

pub fn is_secret_file(name: &str) -> bool {
    let n = name.to_lowercase();
    n == ".env"
        || n.starts_with(".env.")
        || n == ".npmrc"
        || n == ".pypirc"
        || n == ".git-credentials"
        || n == "id_rsa"
        || n == "id_ed25519"
        || n == "credentials"
        || n.starts_with("secrets.")
        || n.ends_with(".pem")
        || n.ends_with(".key")
        || n.ends_with(".pfx")
        || n.ends_with(".p12")
}

fn pack_walk(
    dir: &Path,
    prefix: &str,
    depth: usize,
    out: &mut Vec<SnapFile>,
    bytes: &mut u64,
) -> Result<(), String> {
    if depth > 10 {
        return Ok(());
    }
    let rd = fs::read_dir(dir).map_err(|e| e.to_string())?;
    let mut entries: Vec<_> = rd.flatten().collect();
    entries.sort_by_key(|e| e.file_name().to_string_lossy().to_lowercase());
    for e in entries {
        let ft = match e.file_type() {
            Ok(t) => t,
            Err(_) => continue,
        };
        if ft.is_symlink() {
            continue;
        }
        let name = e.file_name().to_string_lossy().to_string();
        let rel = if prefix.is_empty() {
            name.clone()
        } else {
            format!("{}/{}", prefix, name)
        };
        if ft.is_dir() {
            if files::is_skipped_dir(&name) {
                continue;
            }
            pack_walk(&e.path(), &rel, depth + 1, out, bytes)?;
        } else if ft.is_file() {
            if is_secret_file(&name) {
                continue;
            }
            let meta = match e.metadata() {
                Ok(m) => m,
                Err(_) => continue,
            };
            if out.len() >= SNAP_MAX_FILES {
                return Err(format!(
                    "snapshot too large (more than {} files, limit {} MB). Keep files on that PC and run the job there.",
                    SNAP_MAX_FILES,
                    SNAP_MAX_BYTES / (1024 * 1024)
                ));
            }
            *bytes += meta.len();
            if *bytes > SNAP_MAX_BYTES {
                return Err(format!(
                    "snapshot too large (more than {} MB). Keep files on that PC and run the job there.",
                    SNAP_MAX_BYTES / (1024 * 1024)
                ));
            }
            let data = fs::read(e.path()).map_err(|err| format!("read {}: {}", rel, err))?;
            let modified = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_secs())
                .unwrap_or(0);
            out.push(SnapFile {
                path: rel,
                data: b64_encode(&data),
                modified,
            });
        }
    }
    Ok(())
}

pub fn pack_snapshot(root: &Path) -> Result<Snapshot, String> {
    if !root.is_dir() {
        return Err(format!("folder not found: {}", root.display()));
    }
    let mut files_out = Vec::new();
    let mut bytes = 0u64;
    pack_walk(root, "", 0, &mut files_out, &mut bytes)?;
    let name = root
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "project".into());
    Ok(Snapshot {
        root_name: name,
        bytes,
        files: files_out,
    })
}

pub fn unpack_snapshot(snap: &Snapshot, dir: &Path) -> Result<(), String> {
    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    for f in &snap.files {
        let Some(path) = safe_join(dir, &f.path) else {
            return Err(format!("unsafe path in snapshot: {}", f.path));
        };
        let bytes = b64_decode(&f.data)?;
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        fs::write(&path, bytes).map_err(|e| format!("write {}: {}", f.path, e))?;
    }
    Ok(())
}

/// Write changed files from a snapshot into a project folder. Validates all paths first.
pub fn apply_snapshot(root: &Path, snap: &Snapshot) -> Result<usize, String> {
    if !root.is_dir() {
        return Err(format!("project folder not found: {}", root.display()));
    }
    let mut decoded: Vec<(PathBuf, Vec<u8>)> = Vec::new();
    for f in &snap.files {
        let Some(path) = safe_join(root, &f.path) else {
            return Err(format!("unsafe path: {}", f.path));
        };
        let bytes = b64_decode(&f.data)?;
        decoded.push((path, bytes));
    }
    for (path, bytes) in &decoded {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        fs::write(path, bytes).map_err(|e| format!("write {}: {}", path.display(), e))?;
    }
    Ok(decoded.len())
}

/// Files that are new or changed compared with the input snapshot (deletions are not sent).
pub fn diff_snapshot(before: &Snapshot, after: &Snapshot) -> Snapshot {
    let old: BTreeMap<&str, &str> = before
        .files
        .iter()
        .map(|f| (f.path.as_str(), f.data.as_str()))
        .collect();
    let mut files_out = Vec::new();
    let mut bytes = 0u64;
    for f in &after.files {
        if old.get(f.path.as_str()).copied() != Some(f.data.as_str()) {
            bytes += (f.data.len() * 3 / 4) as u64;
            files_out.push(f.clone());
        }
    }
    Snapshot {
        root_name: after.root_name.clone(),
        bytes,
        files: files_out,
    }
}

// ---------------------------------------------------------------------------
// Command runner

fn read_limited<R: Read>(mut r: R, cap: usize) -> Vec<u8> {
    let mut out = Vec::new();
    let mut buf = [0u8; 8192];
    loop {
        match r.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                if out.len() < cap {
                    let take = (cap - out.len()).min(n);
                    out.extend_from_slice(&buf[..take]);
                }
            }
            Err(_) => break,
        }
    }
    out
}

#[cfg(windows)]
fn shell_command(command: &str) -> Command {
    let mut c = Command::new("cmd");
    c.args(["/C", command]);
    c
}

#[cfg(not(windows))]
fn shell_command(command: &str) -> Command {
    let mut c = Command::new("sh");
    c.args(["-c", command]);
    c
}

pub fn run_command(command: &str, cwd: Option<&Path>, timeout_secs: u64) -> ExecOutcome {
    let start = Instant::now();
    let mut cmd = shell_command(command);
    if let Some(d) = cwd {
        cmd.current_dir(d);
    }
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => {
            return ExecOutcome {
                exit_code: None,
                output: format!("cannot start command: {}", e),
                timed_out: false,
                duration_secs: start.elapsed().as_secs_f64(),
                spawn_error: Some(e.to_string()),
            }
        }
    };
    let out_pipe = child.stdout.take();
    let err_pipe = child.stderr.take();
    let t_out = thread::spawn(move || out_pipe.map(|p| read_limited(p, OUT_CAP)).unwrap_or_default());
    let t_err = thread::spawn(move || err_pipe.map(|p| read_limited(p, OUT_CAP)).unwrap_or_default());
    let deadline = Instant::now() + Duration::from_secs(timeout_secs.max(1));
    let mut timed_out = false;
    let mut status = None;
    loop {
        match child.try_wait() {
            Ok(Some(s)) => {
                status = Some(s);
                break;
            }
            Ok(None) => {}
            Err(_) => break,
        }
        if Instant::now() >= deadline {
            timed_out = true;
            let _ = child.kill();
            let _ = child.wait();
            break;
        }
        thread::sleep(Duration::from_millis(40));
    }
    let so = String::from_utf8_lossy(&t_out.join().unwrap_or_default()).to_string();
    let se = String::from_utf8_lossy(&t_err.join().unwrap_or_default()).to_string();
    let mut text = so;
    if !se.is_empty() {
        if !text.is_empty() && !text.ends_with('\n') {
            text.push('\n');
        }
        text.push_str(&se);
    }
    ExecOutcome {
        exit_code: status.and_then(|s| s.code()),
        output: clip_out(&text),
        timed_out,
        duration_secs: start.elapsed().as_secs_f64(),
        spawn_error: None,
    }
}

fn exec_result(job: &Job, exit_code: Option<i32>, output: String, error: Option<String>, timed_out: bool, duration_secs: f64, files: Option<Snapshot>) -> AgentResult {
    AgentResult {
        job_id: job.id.clone(),
        pc: job.pc.clone().unwrap_or_default(),
        exit_code,
        output,
        error,
        duration_secs,
        timed_out,
        files,
    }
}

/// Run a claimed packet on this PC: snapshot jobs run in a temp copy; returns changed files.
pub fn exec_packet(packet: &JobPacket) -> AgentResult {
    let job = &packet.job;
    let start = Instant::now();
    if let Some(input) = &packet.snapshot {
        let tmp = std::env::temp_dir().join(format!("fbx-job-{}", safe_id(&job.id)));
        let _ = fs::remove_dir_all(&tmp);
        if let Err(e) = unpack_snapshot(input, &tmp) {
            let _ = fs::remove_dir_all(&tmp);
            return exec_result(job, None, format!("cannot unpack snapshot: {}", e), Some(e), false, start.elapsed().as_secs_f64(), None);
        }
        let out = run_command(&job.command, Some(&tmp), job.timeout_secs);
        let mut files_back = None;
        let mut note = String::new();
        if out.exit_code == Some(0) && !out.timed_out {
            match pack_snapshot(&tmp) {
                Ok(after) => files_back = Some(diff_snapshot(input, &after)),
                Err(e) => note = format!("\n[result not returned: {}]", e),
            }
        }
        let _ = fs::remove_dir_all(&tmp);
        let mut output = out.output;
        if !note.is_empty() {
            output.push_str(&note);
        }
        let err = if out.timed_out {
            Some(format!("timed out after {}s", job.timeout_secs))
        } else {
            out.spawn_error
        };
        return exec_result(job, out.exit_code, clip_out(&output), err, out.timed_out, start.elapsed().as_secs_f64(), files_back);
    }

    let cwd: Option<PathBuf> = job.root.as_ref().map(PathBuf::from);
    if let Some(dir) = &cwd {
        if !dir.is_dir() {
            return exec_result(
                job,
                None,
                format!("working folder not found on this PC: {}", dir.display()),
                Some("working folder not found".into()),
                false,
                start.elapsed().as_secs_f64(),
                None,
            );
        }
    }
    let out = run_command(&job.command, cwd.as_deref(), job.timeout_secs);
    let err = if out.timed_out {
        Some(format!("timed out after {}s", job.timeout_secs))
    } else {
        out.spawn_error
    };
    exec_result(job, out.exit_code, out.output, err, out.timed_out, start.elapsed().as_secs_f64(), None)
}

/// Build a packet for a claimed job. Snapshot failures return an error string.
pub fn packet_for(job: &Job) -> Result<JobPacket, String> {
    let snapshot = if job.send_files {
        let root = job
            .root
            .as_deref()
            .ok_or_else(|| "send-files job has no folder".to_string())?;
        let snap = pack_snapshot(Path::new(root))?;
        save_input_snapshot(&job.id, &snap)?;
        Some(snap)
    } else {
        None
    };
    Ok(JobPacket {
        job: job.clone(),
        snapshot,
    })
}

// ---------------------------------------------------------------------------
// Tools and helpers

fn path_has_program(paths: &[PathBuf], names: &[&str]) -> bool {
    for dir in paths {
        for n in names {
            if dir.join(n).is_file() {
                return true;
            }
            #[cfg(windows)]
            for ext in ["exe", "cmd", "bat", "com"] {
                if dir.join(format!("{}.{}", n, ext)).is_file() {
                    return true;
                }
            }
        }
    }
    false
}

/// Simple tag detection from PATH. No commands are run.
pub fn detect_tags() -> Vec<String> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    let dirs: Vec<PathBuf> = std::env::split_paths(&path)
        .filter(|p| !p.as_os_str().is_empty())
        .collect();
    let mut tags: Vec<String> = Vec::new();
    let checks: &[(&str, &[&str])] = &[
        ("rust", &["cargo", "rustc"]),
        ("node", &["node", "npm"]),
        ("python", &["python", "python3", "py"]),
        ("git", &["git"]),
        ("docker", &["docker"]),
        ("dotnet", &["dotnet"]),
        ("java", &["java"]),
        ("bun", &["bun"]),
        ("gpu", &["nvidia-smi"]),
        ("podman", &["podman"]),
        ("go", &["go"]),
        ("ffmpeg", &["ffmpeg"]),
        ("clang", &["clang", "gcc"]),
        ("deno", &["deno"]),
        ("ruby", &["ruby"]),
        ("php", &["php"]),
    ];
    for (tag, names) in checks {
        if path_has_program(&dirs, names) {
            tags.push((*tag).to_string());
        }
    }
    tags
}

pub fn parse_tags(s: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for t in s.split(',') {
        let t = t.trim().to_lowercase();
        if !t.is_empty() && !out.contains(&t) {
            out.push(t);
        }
    }
    out
}

/// Short text for an output line in the panel.
pub fn output_tail(text: &str, max: usize) -> String {
    let n = text.chars().count();
    if n <= max {
        return text.to_string();
    }
    let skip = n - max;
    format!("…{}", text.chars().skip(skip).collect::<String>())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pc(id: &str, tags: &[&str], local: bool) -> PcInfo {
        PcInfo {
            id: id.into(),
            name: id.into(),
            os: "test".into(),
            arch: "x64".into(),
            cpu: "cpu".into(),
            ram_gb: 8.0,
            tags: tags.iter().map(|s| s.to_string()).collect(),
            version: "test".into(),
            ip: String::new(),
            remote: !local,
            registered: 1,
            last_seen: 1_700_000_000,
            current_job: None,
            jobs_done: 0,
            jobs_failed: 0,
            avg_secs: None,
            stats: PcStats::default(),
            caps: Vec::new(),
            profiles: Vec::new(),
            probe: None,
            capacity: PcCapacity::default(),
        }
    }

    #[test]
    fn capabilities_separate_old_and_new_agents() {
        let mut p = pc("remote", &[], false);
        assert!(!p.can_transfer());
        assert!(!p.can_profiles());
        let cleaned = clean_caps(&[
            " TRANSFERS ".into(),
            "evil".into(),
            "transfers".into(),
            " PROFILES ".into(),
        ]);
        assert_eq!(cleaned, vec!["transfers".to_string(), "profiles".to_string()]);
        p.caps = cleaned;
        assert!(p.can_transfer());
        assert!(p.can_profiles());
        assert!(pc("local", &[], true).can_transfer());
        assert!(pc("local", &[], true).can_profiles());
        let old: PcInfo = serde_json::from_str(r#"{"id":"old","name":"Old","remote":true}"#).unwrap();
        assert!(!old.can_transfer());
        assert!(!old.can_profiles());
        assert!(old.profiles.is_empty());
    }

    #[test]
    fn clean_profiles_bounds_and_dedupes() {
        let raw = vec![
            RemoteProfile { id: " Alpha ".into(), label: "A".repeat(200), ..Default::default() },
            RemoteProfile { id: "alpha".into(), ..Default::default() },
            RemoteProfile { id: "../evil".into(), ..Default::default() },
            RemoteProfile { id: "beta".into(), log_tail: "x".repeat(9000), ..Default::default() },
        ];
        let out = clean_profiles(raw);
        assert_eq!(out.len(), 2);
        assert_eq!(out[0].id, "alpha");
        assert_eq!(out[0].label.chars().count(), 120);
        assert_eq!(out[1].id, "beta");
        assert_eq!(out[1].log_tail.chars().count(), 4000);
    }

    fn empty_state(local: &str) -> CoordState {
        CoordState {
            version: 1,
            local_pc: local.into(),
            next_job: 1,
            jobs: Vec::new(),
            pcs: vec![pc(local, &["rust"], true)],
            updated: 0,
        }
    }

    #[test]
    fn ensure_local_pc_refreshes_ip_and_keeps_counts() {
        let mut st = empty_state("local");
        st.pcs[0].ip.clear();
        st.pcs[0].jobs_done = 2;
        let mut info = pc("local", &["rust", "bun"], true);
        info.ip = "10.0.0.168".into();
        ensure_local_pc(&mut st, &info);
        assert_eq!(st.pcs.len(), 1);
        assert_eq!(st.pcs[0].ip, "10.0.0.168");
        assert_eq!(st.pcs[0].jobs_done, 2);
        assert_eq!(st.pcs[0].tags, vec!["rust".to_string(), "bun".to_string()]);
    }

    #[test]
    fn base64_roundtrip() {
        for data in [b"".as_slice(), b"a", b"ab", b"abc", b"hello world!\n", &[0u8, 255, 128, 7, 9]] {
            let enc = b64_encode(data);
            assert_eq!(b64_decode(&enc).unwrap(), data);
        }
        assert!(b64_decode("!!!!").is_err());
    }

    #[test]
    fn estimate_uses_history_workers_and_queue() {
        let now = 1_700_000_100;
        let mut st = empty_state("local");
        st.pcs[0].last_seen = now;
        let mut j1 = new_job(&mut st, "a", "echo a", "auto", vec![], None, None, false, None);
        j1.status = "done".into();
        j1.duration_secs = Some(10.0);
        j1.pc = Some("local".into());
        st.jobs[0] = j1.clone();
        // Mark local busy so the next job waits for the 10 s average.
        let run = new_job(&mut st, "run", "echo run", "auto", vec![], None, None, false, None);
        st.jobs.iter_mut().find(|j| j.id == run.id).unwrap().status = "running".into();
        st.jobs.iter_mut().find(|j| j.id == run.id).unwrap().started = Some(now);
        st.pcs[0].current_job = Some(run.id.clone());
        let q1 = new_job(&mut st, "q1", "echo 1", "auto", vec![], None, None, false, None);
        let q2 = new_job(&mut st, "q2", "echo 2", "auto", vec![], None, None, false, None);

        let w1 = wait_info(&st, &q1, now);
        assert_eq!(w1.average_exists(), true);
        assert_eq!(w1.workers, 1);
        assert_eq!(w1.ahead, 0);
        let e1 = w1.estimate_secs.unwrap();
        assert!((9..=10).contains(&e1), "got {}", e1);

        let w2 = wait_info(&st, &q2, now);
        assert_eq!(w2.ahead, 1);
        let e2 = w2.estimate_secs.unwrap();
        assert!((19..=20).contains(&e2), "got {}", e2);

        // When the local worker is idle, a new job starts at once.
        st.pcs[0].current_job = None;
        let w3 = wait_info(&st, &q1, now);
        assert_eq!(w3.estimate_secs, Some(0));
    }

    trait AvgCheck {
        fn average_exists(&self) -> bool;
    }
    impl AvgCheck for WaitInfo {
        fn average_exists(&self) -> bool {
            self.avg_job_secs.is_some() && self.samples >= 1
        }
    }

    #[test]
    fn estimate_unknown_without_history() {
        let now = 1_700_000_100;
        let st = empty_state("local");
        assert_eq!(st.pcs[0].last_seen, 1_700_000_000);
        let st = {
            let mut s = st;
            s.pcs[0].last_seen = now;
            s
        };
        let q = new_job(&mut { st.clone() }, "q", "echo 1", "auto", vec![], None, None, false, None);
        let w = wait_info(&st, &q, now);
        assert_eq!(w.estimate_secs, Some(0));
        let mut busy = st.clone();
        busy.pcs[0].current_job = Some("JX".into());
        let mut running = q.clone();
        running.id = "JX".into();
        running.status = "running".into();
        running.started = Some(now);
        running.pc = Some("local".into());
        busy.jobs.push(running);
        let q2 = Job { id: "J900".into(), ..q.clone() };
        busy.jobs.push(q2.clone());
        let w2 = wait_info(&busy, &q2, now);
        assert_eq!(w2.estimate_secs, None);
        assert!(w2.basis.contains("no finished jobs yet"), "{}", w2.basis);
    }

    #[test]
    fn snapshot_pack_diff_apply_and_unsafe_paths() {
        let base = std::env::temp_dir().join(format!("fbx-jobs-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let src = base.join("src");
        let work = base.join("work");
        fs::create_dir_all(src.join("sub")).unwrap();
        fs::write(src.join("a.txt"), "one").unwrap();
        fs::write(src.join("sub/b.txt"), "two").unwrap();
        fs::write(src.join(".env"), "SECRET_TOKEN=super-secret").unwrap();
        fs::create_dir_all(src.join("node_modules/x")).unwrap();
        fs::write(src.join("node_modules/x/c.js"), "skip").unwrap();
        let snap = pack_snapshot(&src).unwrap();
        assert_eq!(snap.files.len(), 2);
        assert!(snap.files.iter().all(|f| !f.path.contains("node_modules")));
        assert!(snap.files.iter().all(|f| f.path != ".env"));
        unpack_snapshot(&snap, &work).unwrap();
        fs::write(work.join("a.txt"), "ONE").unwrap();
        fs::write(work.join("new.txt"), "new").unwrap();
        let after = pack_snapshot(&work).unwrap();
        let diff = diff_snapshot(&snap, &after);
        let paths: Vec<&str> = diff.files.iter().map(|f| f.path.as_str()).collect();
        assert!(paths.contains(&"a.txt"));
        assert!(paths.contains(&"new.txt"));
        assert!(!paths.contains(&"sub/b.txt"));
        let target = base.join("target");
        fs::create_dir_all(&target).unwrap();
        fs::write(target.join("a.txt"), "old").unwrap();
        let n = apply_snapshot(&target, &diff).unwrap();
        assert_eq!(n, 2);
        assert_eq!(fs::read_to_string(target.join("a.txt")).unwrap(), "ONE");
        assert_eq!(fs::read_to_string(target.join("new.txt")).unwrap(), "new");
        assert!(safe_join(&target, "../escape.txt").is_none());
        assert!(safe_join(&target, "/abs.txt").is_none());
        assert!(safe_join(&target, "C:/x.txt").is_none());
        assert!(safe_join(&target, "ok/file.txt").is_some());

        // Apply must refuse when the home copy changed after the job started.
        let input = pack_snapshot(&src).unwrap();
        let mut returned = input.clone();
        let first = returned.files.iter_mut().find(|f| f.path == "a.txt").unwrap();
        first.data = b64_encode(b"ONE");
        let home = base.join("home");
        fs::create_dir_all(home.join("sub")).unwrap();
        fs::write(home.join("a.txt"), "one").unwrap();
        fs::write(home.join("sub/b.txt"), "two").unwrap();
        assert!(check_apply_conflicts(&home, &input, &returned).is_ok());
        fs::write(home.join("a.txt"), "newer").unwrap();
        let err = check_apply_conflicts(&home, &input, &returned).unwrap_err();
        assert!(err.contains("home copy changed"), "{}", err);
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn command_runner_captures_output() {
        let out = run_command("echo hello-fbx", None, 10);
        assert_eq!(out.exit_code, Some(0));
        assert!(out.output.contains("hello-fbx"), "{}", out.output);
        assert!(!out.timed_out);
    }
}
