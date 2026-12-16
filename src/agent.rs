//! Worker agent: registers with a coordinator and runs queued human jobs.

use crate::direct_transfer;
use crate::discover;
use crate::files;
use crate::jobs::{self, JobPacket};
use crate::pairing;
use crate::pcstats;
use crate::server;
use crate::transfers;
use serde_json::json;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

pub struct AgentOptions {
    pub coord: String,
    pub id: String,
    pub name: String,
    pub token: String,
    /// One-time join token from the panel (`fbx pair token` or a join link).
    pub join_token: String,
    pub tags: Vec<String>,
    pub scan: bool,
    pub roots: Vec<String>,
}

/// Tool names this PC reports: live PATH detection plus tools that passed
/// the real probe, lowercased and de-duplicated.
pub fn tool_names(stats: &pcstats::PcStats, probe: Option<&crate::probe::ProbeReport>) -> Vec<String> {
    let mut raw: Vec<String> = stats.tools.clone();
    if let Some(p) = probe {
        for t in &p.tools {
            if t.found && t.ok {
                raw.push(t.name.clone());
            }
        }
    }
    jobs::clean_tools(&raw)
}

/// Build the register body: name, spec, tools, capacity, version, live stats,
/// capabilities, profile snapshots and the probe report. Old top-level spec
/// fields stay so an older coordinator still understands the call.
pub fn register_body(
    id: &str,
    name: &str,
    pc: &discover::Pc,
    tags: &[String],
    stats: &pcstats::PcStats,
    probe: Option<&crate::probe::ProbeReport>,
    capacity: &jobs::PcCapacity,
    fresh: bool,
) -> serde_json::Value {
    let tools = tool_names(stats, probe);
    json!({
        "id": id,
        "name": name,
        "spec": {
            "os": pc.os,
            "arch": pc.arch,
            "cpu": pc.cpu,
            "ram_gb": pc.ram_gb
        },
        "os": pc.os,
        "arch": pc.arch,
        "cpu": pc.cpu,
        "ram_gb": pc.ram_gb,
        "tags": tags,
        "tools": tools,
        "capacity": capacity,
        "version": env!("CARGO_PKG_VERSION"),
        "stats": stats,
        "caps": [jobs::CAP_TRANSFERS, jobs::CAP_PROFILES, jobs::CAP_DIRECT],
        "profiles": server::local_profile_snapshots(),
        "probe": probe,
        "fresh": fresh
    })
}

fn register(
    coord: &str,
    id: &str,
    name: &str,
    pc: &discover::Pc,
    tags: &[String],
    token: &str,
    pair_token: &str,
    fresh: bool,
    stats: &pcstats::PcStats,
) -> Result<(), String> {
    let probe = crate::probe::probe_and_save().ok();
    let capacity = jobs::PcCapacity::from_env();
    let body = register_body(id, name, pc, tags, stats, probe.as_ref(), &capacity, fresh);
    match server::http_post_pair(
        &format!("{}/api/agent/register", coord),
        &body,
        Some(token),
        Some(pair_token),
    ) {
        Ok((200, _)) => Ok(()),
        Ok((s, v)) => Err(format!(
            "status {}: {}",
            s,
            v.get("error").and_then(|x| x.as_str()).unwrap_or("register refused")
        )),
        Err(e) => Err(e),
    }
}

fn heartbeat_loop(coord: &str, id: &str, token: &str, pair_token: &str, stop: &AtomicBool) {
    let mut sampler = pcstats::Sampler::new();
    while !stop.load(Ordering::Relaxed) {
        let body = json!({
            "id": id,
            "capacity": jobs::PcCapacity::from_env(),
            "stats": sampler.sample(),
            "profiles": server::local_profile_snapshots(),
            "probe": crate::probe::load().ok()
        });
        match server::http_post_pair(
            &format!("{}/api/agent/heartbeat", coord),
            &body,
            Some(token),
            Some(pair_token),
        ) {
            Ok((401, _)) | Ok((403, _)) => {
                stop.store(true, Ordering::Relaxed);
                return;
            }
            _ => {}
        }
        for _ in 0..50 {
            if stop.load(Ordering::Relaxed) {
                return;
            }
            thread::sleep(Duration::from_millis(100));
        }
    }
}

fn push_files(coord: &str, id: &str, roots: &[String], token: &str, pair_token: &str) {
    match files::scan_for_pc(id, roots) {
        Ok(map) => match serde_json::to_value(&map) {
            Ok(v) => match server::http_post_pair(
                &format!("{}/api/agent/files", coord),
                &v,
                Some(token),
                Some(pair_token),
            ) {
                Ok((200, resp)) => println!(
                    "files: sent {} file(s) in {} folder(s)",
                    resp.get("files").and_then(|x| x.as_u64()).unwrap_or(0),
                    resp.get("roots").and_then(|x| x.as_u64()).unwrap_or(0)
                ),
                Ok((s, v)) => eprintln!("files refused ({}): {}", s, v),
                Err(e) => eprintln!("cannot send file map: {}", e),
            },
            Err(e) => eprintln!("file map encode failed: {}", e),
        },
        Err(e) => eprintln!("file scan failed: {}", e),
    }
}

fn expand_home(path: &str) -> PathBuf {
    let p = path.trim();
    if p == "~" || p.starts_with("~/") || p.starts_with("~\\") {
        let home = if cfg!(windows) {
            std::env::var("USERPROFILE").ok()
        } else {
            std::env::var("HOME").ok()
        };
        if let Some(h) = home {
            let rest = p[1..].trim_start_matches(['/', '\\']);
            return PathBuf::from(h).join(rest);
        }
    }
    PathBuf::from(p)
}

fn read_transfer_file(path: &str) -> Result<Vec<u8>, String> {
    let pb = expand_home(path);
    let meta = fs::metadata(&pb).map_err(|e| format!("cannot read {}: {}", pb.display(), e))?;
    if !meta.is_file() {
        return Err(format!("not a file: {}", pb.display()));
    }
    if meta.len() > transfers::MAX_BYTES {
        return Err(format!(
            "File is too large ({} MB). Limit is {} MB.",
            meta.len() / (1024 * 1024),
            transfers::MAX_BYTES / (1024 * 1024)
        ));
    }
    fs::read(&pb).map_err(|e| format!("cannot read {}: {}", pb.display(), e))
}

fn post_agent_reply(
    coord: &str,
    token: &str,
    pair_token: &str,
    path: &str,
    body: &serde_json::Value,
    what: &str,
) {
    let url = format!("{}{}", coord, path);
    for attempt in 0..4 {
        match server::http_post_pair(&url, body, Some(token), Some(pair_token)) {
            Ok((200, _)) => return,
            Ok((s, v)) => {
                if s < 500 {
                    eprintln!("{} refused ({}): {}", what, s, v);
                    return;
                }
                eprintln!("{} failed ({}), retrying: {}", what, s, v);
            }
            Err(e) => eprintln!("cannot send {} (try {}): {}", what, attempt + 1, e),
        }
        if attempt < 3 {
            thread::sleep(Duration::from_millis(250 * (1 << attempt)));
        }
    }
}

pub fn run_agent(opts: AgentOptions) -> Result<(), String> {
    let coord = opts.coord.trim().trim_end_matches('/').to_string();
    if !coord.starts_with("http://") {
        return Err("--coord must start with http:// (for example http://192.168.1.20:8787)".into());
    }
    let id = opts.id.trim().to_lowercase();
    if id.is_empty() || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
        return Err("--id must be letters, digits, dash or underscore".into());
    }
    let d = discover::run();
    let name = if opts.name.trim().is_empty() {
        files::host_name()
    } else {
        opts.name.trim().to_string()
    };
    let mut tags: Vec<String> = jobs::detect_tags();
    for t in &opts.tags {
        if !tags.iter().any(|x| x.eq_ignore_ascii_case(t)) {
            tags.push(t.clone());
        }
    }
    let mut sampler = pcstats::Sampler::new();
    let initial_stats = sampler.sample();
    // A saved PC token lets an agent restart without a new join link. With no
    // saved token, pair once with the one-time join token from the panel.
    let pc_token = match pairing::load_agent_token(&coord, &id) {
        Some(t) => t,
        None => {
            if opts.join_token.trim().is_empty() {
                return Err(format!(
                    "this PC ({}) is not paired with {}. On the panel PC run `fbx pair token`, then start the agent with `--join-token <token>` (or open a fresh Pair a PC link).",
                    id, coord
                ));
            }
            let body = json!({"id": id, "name": name, "join_token": opts.join_token.trim()});
            match server::http_post(&format!("{}/api/agent/pair", coord), &body, Some(&opts.token)) {
                Ok((200, v)) => {
                    let tok = v
                        .get("pc_token")
                        .and_then(|x| x.as_str())
                        .unwrap_or("")
                        .trim()
                        .to_string();
                    if tok.is_empty() {
                        return Err("coordinator did not return a pairing token".into());
                    }
                    if let Err(e) = pairing::save_agent_token(&coord, &id, &tok) {
                        eprintln!("warning: cannot save pairing for later restarts: {}", e);
                    }
                    println!("paired with coordinator");
                    tok
                }
                Ok((s, v)) => {
                    return Err(format!(
                        "pairing refused (status {}): {}",
                        s,
                        v.get("error").and_then(|x| x.as_str()).unwrap_or("pairing refused")
                    ));
                }
                Err(e) => return Err(format!("cannot pair with coordinator: {}", e)),
            }
        }
    };
    println!(
        "agent {} ({}): coordinator {} | tags: {}",
        id,
        name,
        coord,
        if tags.is_empty() { "(none)".into() } else { tags.join(", ") }
    );
    let mut registered = false;
    let mut fresh = true;
    let mut last_scan = 0u64;
    let hb_stop = Arc::new(AtomicBool::new(false));
    let mut hb_started = false;
    loop {
        if hb_stop.load(Ordering::Relaxed) {
            return Err("coordinator refused this PC: its pairing was revoked or the token is no longer valid.".into());
        }
        if !registered {
            match register(
                &coord,
                &id,
                &name,
                &d.pc,
                &tags,
                &opts.token,
                &pc_token,
                fresh,
                &initial_stats,
            ) {
                Ok(_) => {
                    registered = true;
                    fresh = false;
                    println!("registered with coordinator");
                    if !hb_started {
                        let coord = coord.clone();
                        let id = id.clone();
                        let token = opts.token.clone();
                        let pair_token = pc_token.clone();
                        let stop = hb_stop.clone();
                        thread::spawn(move || heartbeat_loop(&coord, &id, &token, &pair_token, &stop));
                        hb_started = true;
                    }
                }
                Err(e) => {
                    if e.starts_with("status 401") || e.starts_with("status 403") {
                        return Err(format!("coordinator refused this PC: {}", e));
                    }
                    eprintln!("cannot register: {}; retrying in 3s", e);
                    thread::sleep(Duration::from_secs(3));
                    continue;
                }
            }
        }
        if opts.scan && crate::store::now().saturating_sub(last_scan) >= 300 {
            last_scan = crate::store::now();
            push_files(&coord, &id, &opts.roots, &opts.token, &pc_token);
        }
        let poll_body = json!({"id": id});
        match server::http_post_pair(
            &format!("{}/api/agent/poll", coord),
            &poll_body,
            Some(&opts.token),
            Some(&pc_token),
        ) {
            Ok((204, _)) => {
                thread::sleep(Duration::from_millis(650));
            }
            Ok((200, v)) => {
                if let Some(clip) = v.get("clipboard") {
                    let text = clip.get("text").and_then(|x| x.as_str()).unwrap_or("");
                    let clip_id = clip.get("id").and_then(|x| x.as_u64()).unwrap_or(0);
                    let chars = text.chars().count();
                    let (ok, err) = match crate::clipboard::set_text(text) {
                        Ok(_) => {
                            println!("clipboard received ({} chars)", chars);
                            (true, String::new())
                        }
                        Err(e) => {
                            eprintln!("clipboard received, but could not set it: {}", e);
                            (false, e)
                        }
                    };
                    let body = json!({
                        "id": clip_id,
                        "pc": id,
                        "ok": ok,
                        "chars": if ok { chars } else { 0 },
                        "error": err
                    });
                    if let Err(e) = server::http_post_pair(
                        &format!("{}/api/agent/clipboard/result", coord),
                        &body,
                        Some(&opts.token),
                        Some(&pc_token),
                    ) {
                        eprintln!("cannot send clipboard result: {}", e);
                    }
                    continue;
                }
                if let Some(get) = v.get("clipboard_get") {
                    let rid = get.get("id").and_then(|x| x.as_u64()).unwrap_or(0);
                    let to = get.get("to").and_then(|x| x.as_str()).unwrap_or("");
                    let (ok, text, err) = match crate::clipboard::get_text() {
                        Ok(t) if t.is_empty() => (false, String::new(), "that PC's clipboard is empty".to_string()),
                        Ok(t) if t.len() > crate::clipboard::MAX_CLIP_BYTES => (
                            false,
                            String::new(),
                            format!(
                                "clipboard text is too large ({} KB). Limit is {} KB.",
                                t.len() / 1024,
                                crate::clipboard::MAX_CLIP_BYTES / 1024
                            ),
                        ),
                        Ok(t) => {
                            println!("clipboard read for {} ({} chars)", to, t.chars().count());
                            (true, t, String::new())
                        }
                        Err(e) => (false, String::new(), e),
                    };
                    let body = json!({"id": rid, "pc": id, "ok": ok, "text": text, "error": err});
                    post_agent_reply(&coord, &opts.token, &pc_token, "/api/agent/clipboard/data", &body, "clipboard reply");
                    continue;
                }
                if let Some(dp) = v.get("direct_pull") {
                    let pull: direct_transfer::DirectPull = match serde_json::from_value(dp.clone()) {
                        Ok(p) => p,
                        Err(e) => {
                            eprintln!("bad direct transfer packet: {}; ignoring", e);
                            continue;
                        }
                    };
                    println!(
                        "direct transfer {}: {} ({}) from {}",
                        pull.id,
                        pull.name,
                        direct_transfer::human_bytes(pull.bytes),
                        if pull.from.is_empty() { "source PC" } else { &pull.from }
                    );
                    let dir = direct_transfer::transfer_dir();
                    let dest = transfers::downloads_dir();
                    let mut last_report_percent = 0u64;
                    let mut on_progress = |got: u64, total: u64| {
                        let pct = direct_transfer::progress_percent(got, total);
                        if pct >= last_report_percent + 1 || got == total {
                            last_report_percent = pct;
                            println!(
                                "direct transfer {}: {}",
                                pull.id,
                                direct_transfer::progress_line(got, total)
                            );
                            let body = json!({
                                "pc": id,
                                "id": pull.id,
                                "status": "running",
                                "received": got,
                                "error": ""
                            });
                            let _ = server::http_post_pair(
                                &format!("{}/api/agent/direct/progress", coord),
                                &body,
                                Some(&opts.token),
                                Some(&pc_token),
                            );
                        }
                    };
                    let opts_pull = direct_transfer::PullOptions {
                        base: &coord,
                        token: &opts.token,
                        dir: &dir,
                        dest_dir: &dest,
                        local_stop: None,
                        chunk_bytes: direct_transfer::CHUNK_BYTES,
                    };
                    let outcome = direct_transfer::pull_direct(&opts_pull, &pull, &mut on_progress);
                    match outcome.status.as_str() {
                        "done" => println!(
                            "direct transfer {} done: {} -> {}",
                            pull.id,
                            direct_transfer::human_bytes(outcome.received),
                            outcome.saved_path
                        ),
                        "stopped" => println!(
                            "direct transfer {} stopped at {}; partial file kept for resume",
                            pull.id,
                            direct_transfer::progress_line(outcome.received, outcome.total)
                        ),
                        _ => eprintln!(
                            "direct transfer {} failed at {}: {}",
                            pull.id,
                            direct_transfer::progress_line(outcome.received, outcome.total),
                            outcome.error
                        ),
                    }
                    let body = json!({
                        "pc": id,
                        "id": pull.id,
                        "status": outcome.status,
                        "received": outcome.received,
                        "saved_path": outcome.saved_path,
                        "error": outcome.error
                    });
                    post_agent_reply(
                        &coord,
                        &opts.token,
                        &pc_token,
                        "/api/agent/direct/progress",
                        &body,
                        "direct transfer result",
                    );
                    continue;
                }
                if let Some(t) = v.get("transfer") {
                    let tid = t.get("id").and_then(|x| x.as_str()).unwrap_or("");
                    let name = t.get("name").and_then(|x| x.as_str()).unwrap_or("file");
                    let data = t.get("data").and_then(|x| x.as_str()).unwrap_or("");
                    let saved = jobs::b64_decode(data).and_then(|bytes| {
                        let n = bytes.len() as u64;
                        transfers::save_download(name, &bytes).map(|p| (n, p))
                    });
                    let body = match saved {
                        Ok((n, p)) => {
                            println!("file received: {} ({} KB) -> {}", name, (n + 1023) / 1024, p.display());
                            json!({
                                "pc": id,
                                "id": tid,
                                "ok": true,
                                "saved_path": p.display().to_string(),
                                "error": ""
                            })
                        }
                        Err(e) => {
                            eprintln!("file receive failed ({}): {}", name, e);
                            json!({"pc": id, "id": tid, "ok": false, "saved_path": "", "error": e})
                        }
                    };
                    post_agent_reply(&coord, &opts.token, &pc_token, "/api/agent/transfer/result", &body, "file result");
                    continue;
                }
                if let Some(t) = v.get("transfer_pull") {
                    let tid = t.get("id").and_then(|x| x.as_str()).unwrap_or("");
                    let path = t.get("path").and_then(|x| x.as_str()).unwrap_or("");
                    let body = match read_transfer_file(path) {
                        Ok(bytes) => {
                            println!("file sent: {} ({} KB)", path, (bytes.len() as u64 + 1023) / 1024);
                            json!({
                                "pc": id,
                                "id": tid,
                                "ok": true,
                                "data": jobs::b64_encode(&bytes),
                                "error": ""
                            })
                        }
                        Err(e) => {
                            eprintln!("file read failed ({}): {}", path, e);
                            json!({"pc": id, "id": tid, "ok": false, "data": "", "error": e})
                        }
                    };
                    post_agent_reply(&coord, &opts.token, &pc_token, "/api/agent/transfer/data", &body, "file data");
                    continue;
                }
                if let Some(pa) = v.get("profile_action") {
                    let action = pa.get("action").and_then(|x| x.as_str()).unwrap_or("");
                    let profile = pa.get("profile").and_then(|x| x.as_str()).unwrap_or("*");
                    let (ok, message) = match server::local_profile_action(action, profile) {
                        Ok(m) => {
                            println!("profile action {} {}: {}", action, profile, m);
                            (true, m)
                        }
                        Err(e) => {
                            eprintln!("profile action {} {} failed: {}", action, profile, e);
                            (false, e)
                        }
                    };
                    let body = json!({
                        "id": id,
                        "profile": profile,
                        "action": action,
                        "ok": ok,
                        "message": message,
                        "profiles": server::local_profile_snapshots()
                    });
                    post_agent_reply(&coord, &opts.token, &pc_token, "/api/agent/profile/result", &body, "profile action result");
                    continue;
                }
                let packet: JobPacket = match serde_json::from_value(v) {
                    Ok(p) => p,
                    Err(e) => {
                        eprintln!("bad job packet: {}; ignoring", e);
                        thread::sleep(Duration::from_secs(1));
                        continue;
                    }
                };
                let title = packet.job.title.clone();
                let jid = packet.job.id.clone();
                // The global heartbeat keeps the PC online while a long job runs.
                let res = jobs::exec_packet(&packet);
                let status = match res.exit_code {
                    Some(0) if res.error.is_none() && !res.timed_out => "done".to_string(),
                    Some(c) => format!("failed (exit {})", c),
                    None => "failed".to_string(),
                };
                println!("job {} {}: {} in {:.1}s", jid, title, status, res.duration_secs);
                let mut delivered = false;
                match serde_json::to_value(&res) {
                    Ok(body) => {
                        for attempt in 0..5u32 {
                            match server::http_post_pair(
                                &format!("{}/api/agent/result", coord),
                                &body,
                                Some(&opts.token),
                                Some(&pc_token),
                            ) {
                                Ok((200, _)) => {
                                    delivered = true;
                                    break;
                                }
                                Ok((s, v)) => {
                                    eprintln!("result refused ({}): {}", s, v);
                                    if s == 401 || s == 400 {
                                        registered = false;
                                    }
                                    // 409 means the job is no longer running here;
                                    // retrying the same result cannot help.
                                    break;
                                }
                                Err(e) => {
                                    eprintln!("cannot send result (attempt {}): {}", attempt + 1, e);
                                    if attempt < 4 {
                                        thread::sleep(Duration::from_secs(1u64 << attempt));
                                    }
                                }
                            }
                        }
                    }
                    Err(e) => eprintln!("result encode failed: {}", e),
                }
                if !delivered {
                    registered = false;
                }
            }
            Ok((s, v)) => {
                let msg = v.get("error").and_then(|x| x.as_str()).unwrap_or("");
                if s == 401 || s == 403 {
                    return Err(format!("coordinator refused this PC (status {}): {}", s, msg));
                }
                eprintln!("poll refused ({}): {}; re-registering in 2s", s, msg);
                registered = false;
                thread::sleep(Duration::from_secs(2));
            }
            Err(e) => {
                eprintln!("coordinator unreachable: {}; retrying in 3s", e);
                registered = false;
                thread::sleep(Duration::from_secs(3));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_pc() -> discover::Pc {
        discover::Pc {
            name: "TESTPC".into(),
            os: "windows".into(),
            arch: "x86_64".into(),
            cpu: "Test CPU".into(),
            ram_gb: 16.0,
            user: "tester".into(),
        }
    }

    #[test]
    fn register_body_has_spec_tools_and_capacity() {
        let mut stats = pcstats::PcStats::default();
        stats.tools = vec!["git".into(), "Rust".into(), "git".into()];
        let cap = jobs::PcCapacity { max_copies: 2, disk_floor_gb: 8.0, mem_warn_gb: 3.0 };
        let body = register_body(
            "testpc",
            "Test PC",
            &test_pc(),
            &["rust".into(), "git".into()],
            &stats,
            None,
            &cap,
            true,
        );
        assert_eq!(body["id"], "testpc");
        assert_eq!(body["spec"]["os"], "windows");
        assert_eq!(body["spec"]["arch"], "x86_64");
        assert_eq!(body["spec"]["cpu"], "Test CPU");
        assert_eq!(body["spec"]["ram_gb"], 16.0);
        assert_eq!(body["os"], "windows");
        assert_eq!(body["tools"], json!(["git", "rust"]));
        assert_eq!(body["capacity"]["max_copies"], 2);
        assert_eq!(body["capacity"]["disk_floor_gb"], 8.0);
        assert_eq!(body["capacity"]["mem_warn_gb"], 3.0);
        assert_eq!(body["fresh"], true);
        assert_eq!(body["caps"], json!(["transfers", "profiles", "direct"]));
    }

    #[test]
    fn tool_names_merge_probe_ok_tools() {
        let mut stats = pcstats::PcStats::default();
        stats.tools = vec!["node".into()];
        let probe = crate::probe::ProbeReport {
            tools: vec![
                crate::probe::ToolProbe { name: "Git".into(), found: true, ok: true, ..Default::default() },
                crate::probe::ToolProbe { name: "broken".into(), found: true, ok: false, ..Default::default() },
            ],
            ..Default::default()
        };
        assert_eq!(tool_names(&stats, Some(&probe)), vec!["node".to_string(), "git".to_string()]);
    }
}
