//! Local control panel server and coordinator.
//!
//! `fbx panel` serves the dashboard on 127.0.0.1. The same process is the
//! coordinator for work jobs and the local worker. Other PCs join with
//! `fbx agent`. All state is local files under the fbx config folder.

use crate::audit::{self, AuditKind, AuditResult};
use crate::clipboard;
use crate::copies;
use crate::direct_transfer;
use crate::discover;
use crate::files;
use crate::jobs::{self, AgentResult, CoordState, Job, PcInfo, RemoteProfile, WaitInfo};
use crate::launch;
use crate::metrics;
use crate::migrate;
use crate::needs;
use crate::network;
use crate::pairing;
use crate::pc_registry;
use crate::pcstats;
use crate::proc;
use crate::recap;
use crate::router;
use crate::store;
use crate::tasks;
use crate::transfer_plan;
use crate::transfer_source;
use crate::transfer_speed;
use crate::transfer_verify;
use crate::transfers;
use crate::waiting_list;
use crate::where_engine;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::fs;
use std::io::{Read, Write};
use std::net::{IpAddr, TcpListener, TcpStream, UdpSocket};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

pub const DASHBOARD_HTML: &str = include_str!("dashboard.html");
pub const JOIN_HTML: &str = include_str!("join.html");

#[derive(Clone, Debug)]
pub struct ServeOptions {
    pub bind: String,
    pub port: u16,
    pub token: String,
    pub tags: Vec<String>,
    pub quiet: bool,
}

impl Default for ServeOptions {
    fn default() -> Self {
        Self {
            bind: "127.0.0.1".into(),
            port: 8787,
            token: String::new(),
            tags: Vec::new(),
            quiet: false,
        }
    }
}

#[derive(Clone)]
struct Ctx {
    state: Arc<Mutex<CoordState>>,
    opts: ServeOptions,
    local_id: String,
    local_name: String,
    machine: discover::Pc,
    local_tags: Vec<String>,
    port: u16,
    network: Arc<Mutex<NetworkCache>>,
    clipboard: Arc<Mutex<Vec<ClipItem>>>,
    clip_requests: Arc<Mutex<Vec<ClipRequest>>>,
    clip_status: Arc<Mutex<BTreeMap<String, ClipStatus>>>,
    transfers: Arc<Mutex<transfers::TransferState>>,
    direct: Arc<Mutex<direct_transfer::OfferState>>,
    profile_actions: Arc<Mutex<Vec<ProfileAction>>>,
    profile_notes: Arc<Mutex<BTreeMap<String, ProfileNote>>>,
    /// Short code for the LAN join page. It only opens the join page; it is
    /// not the panel token and cannot call the API.
    join_code: Arc<Mutex<JoinCode>>,
    join_attempts: Arc<Mutex<BTreeMap<String, Vec<u64>>>>,
    /// Paired PCs and one-time join tokens. Only token hashes are stored.
    pairing: Arc<Mutex<pairing::PairingStore>>,
}

#[derive(Default)]
struct NetworkCache {
    local: Option<network::LocalNet>,
    local_at: u64,
    devices: Vec<network::Device>,
    scanned_at: u64,
    scan_ms: u64,
    scanned: bool,
    passive_at: u64,
}

const PASSIVE_NETWORK_TTL_SECS: u64 = 15;

fn cache_fresh(now: u64, at: u64, ttl: u64) -> bool {
    at > 0 && now.saturating_sub(at) < ttl
}

struct ClipItem {
    id: u64,
    target: String,
    text: String,
    created: u64,
}

struct ClipRequest {
    id: u64,
    from: String,
    to: String,
    created: u64,
}

#[derive(Clone, Debug, Serialize)]
struct ClipStatus {
    ok: bool,
    error: String,
    chars: usize,
    at: u64,
    id: u64,
    /// "to" means text was delivered to this PC; "from" means it was copied out of it.
    direction: String,
}

static CLIP_SEQ: AtomicU64 = AtomicU64::new(1);

struct ProfileAction {
    id: u64,
    pc: String,
    profile: String,
    action: String,
    created: u64,
}

#[derive(Clone, Debug)]
struct ProfileNote {
    ok: bool,
    message: String,
    at: u64,
}

struct JoinCode {
    code: String,
    expires: u64,
}

const JOIN_CODE_TTL_SECS: u64 = 600;
const JOIN_MAX_FAILS: usize = 10;
const JOIN_FAIL_WINDOW_SECS: u64 = 60;

fn action_label(action: &str) -> &'static str {
    match action {
        "start" => "Start",
        "stop" => "Stop",
        "restart" => "Restart",
        "focus" => "Open window",
        "start-all" => "Start all",
        "stop-all" => "Stop all",
        _ => "Action",
    }
}

fn put_profile_note(notes: &mut BTreeMap<String, ProfileNote>, key: String, note: ProfileNote) {
    notes.insert(key, note);
    if notes.len() > 100 {
        let mut aged: Vec<(u64, String)> = notes.iter().map(|(k, n)| (n.at, k.clone())).collect();
        aged.sort();
        let extra = notes.len().saturating_sub(100);
        for (_, k) in aged.into_iter().take(extra) {
            notes.remove(&k);
        }
    }
}

/// Store one agent result. A batch result (`*`) updates every profile on that PC
/// so the last-action line is visible on each lane; the wildcard key remains
/// for profiles that join later or for an expiry note.
fn store_profile_result_note(
    notes: &mut BTreeMap<String, ProfileNote>,
    now: u64,
    pc_id: &str,
    profile: &str,
    profile_ids: &[String],
    ok: bool,
    message: &str,
) {
    notes.retain(|_, n| now.saturating_sub(n.at) < 3600);
    let profile = profile.trim().to_lowercase();
    let note = ProfileNote {
        ok,
        message: message.trim().chars().take(300).collect(),
        at: now,
    };
    if profile == "*" || profile.is_empty() {
        for pid in profile_ids {
            put_profile_note(notes, format!("{}::{}", pc_id, pid), note.clone());
        }
    }
    put_profile_note(notes, format!("{}::{}", pc_id, profile), note);
}

/// Drop expired queued actions and leave a clear failed note so a queued action
/// that never reached the PC does not vanish without a word.
fn sweep_profile_actions(ctx: &Ctx, now: u64) {
    let expired: Vec<ProfileAction> = match ctx.profile_actions.lock() {
        Ok(mut q) => {
            let mut expired = Vec::new();
            let mut keep = Vec::with_capacity(q.len());
            for a in q.drain(..) {
                if now.saturating_sub(a.created) >= 300 {
                    expired.push(a);
                } else {
                    keep.push(a);
                }
            }
            *q = keep;
            expired
        }
        Err(_) => return,
    };
    if expired.is_empty() {
        return;
    }
    if let Ok(mut notes) = ctx.profile_notes.lock() {
        notes.retain(|_, n| now.saturating_sub(n.at) < 3600);
        for a in expired {
            let who = if a.profile == "*" {
                "all accounts".to_string()
            } else {
                a.profile.clone()
            };
            let msg = format!(
                "{} for {} was not delivered: {} did not answer in 5 minutes.",
                action_label(&a.action),
                who,
                a.pc
            );
            put_profile_note(
                &mut notes,
                format!("{}::{}", a.pc, a.profile),
                ProfileNote { ok: false, message: msg.chars().take(300).collect(), at: now },
            );
        }
    }
}

static PROFILE_ACTION_SEQ: AtomicU64 = AtomicU64::new(1);

struct Response {
    status: u16,
    content_type: String,
    body: Vec<u8>,
}

impl Response {
    fn json(v: Value) -> Self {
        Self {
            status: 200,
            content_type: "application/json; charset=utf-8".into(),
            body: serde_json::to_vec(&v).unwrap_or_else(|_| b"{}".to_vec()),
        }
    }
    fn err(status: u16, msg: &str) -> Self {
        Self {
            status,
            content_type: "application/json; charset=utf-8".into(),
            body: serde_json::to_vec(&json!({"ok": false, "error": msg})).unwrap_or_default(),
        }
    }
    fn html(s: &str) -> Self {
        Self::html_status(200, s)
    }
    fn html_status(status: u16, s: &str) -> Self {
        Self {
            status,
            content_type: "text/html; charset=utf-8".into(),
            body: s.as_bytes().to_vec(),
        }
    }
    fn text(status: u16, s: &str) -> Self {
        Self {
            status,
            content_type: "text/plain; charset=utf-8".into(),
            body: s.as_bytes().to_vec(),
        }
    }
    fn bytes(status: u16, content_type: &str, body: Vec<u8>) -> Self {
        Self {
            status,
            content_type: content_type.into(),
            body,
        }
    }
}

fn is_loopback(bind: &str) -> bool {
    bind == "127.0.0.1" || bind == "localhost" || bind == "::1"
}

fn lan_ip() -> Option<String> {
    let s = UdpSocket::bind("0.0.0.0:0").ok()?;
    s.connect("8.8.8.8:80").ok()?;
    match s.local_addr().ok()?.ip() {
        IpAddr::V4(ip) if !ip.is_loopback() => Some(ip.to_string()),
        _ => None,
    }
}

/// Start the panel + coordinator. Blocks until the process ends.
pub fn serve(mut opts: ServeOptions) -> Result<(), String> {
    if opts.token.trim().is_empty() {
        opts.token = load_or_create_lan_token()
            .map_err(|e| format!("cannot prepare the panel token: {}", e))?;
    }
    let local_id = files::local_pc_id();
    let local_name = files::host_name();
    let machine = discover::run().pc;
    let mut tags: Vec<String> = if opts.tags.is_empty() {
        jobs::detect_tags()
    } else {
        opts.tags.clone()
    };
    tags.sort();
    tags.dedup();

    let addr = format!("{}:{}", opts.bind, opts.port);
    let listener = TcpListener::bind(&addr).map_err(|e| format!("cannot listen on {}: {}", addr, e))?;
    let port = listener.local_addr().map(|a| a.port()).unwrap_or(opts.port);

    let mut st = jobs::load_state(&local_id);
    let now = store::now();
    jobs::recover_on_start(&mut st, now);
    let local = jobs::local_pc(&local_id, &local_name, tags.clone(), &machine.cpu, machine.ram_gb);
    jobs::ensure_local_pc(&mut st, &local);
    jobs::save_state(&st);

    let ctx = Ctx {
        state: Arc::new(Mutex::new(st)),
        opts: opts.clone(),
        local_id: local_id.clone(),
        local_name: local_name.clone(),
        machine,
        local_tags: tags.clone(),
        port,
        network: Arc::new(Mutex::new(NetworkCache::default())),
        clipboard: Arc::new(Mutex::new(Vec::new())),
        clip_requests: Arc::new(Mutex::new(Vec::new())),
        clip_status: Arc::new(Mutex::new(BTreeMap::new())),
        transfers: Arc::new(Mutex::new(transfers::load_state())),
        direct: Arc::new(Mutex::new(direct_transfer::load_offers(&direct_transfer::transfer_dir()))),
        profile_actions: Arc::new(Mutex::new(Vec::new())),
        profile_notes: Arc::new(Mutex::new(BTreeMap::new())),
        join_code: Arc::new(Mutex::new(JoinCode {
            code: random_join_code(),
            expires: store::now() + JOIN_CODE_TTL_SECS,
        })),
        join_attempts: Arc::new(Mutex::new(BTreeMap::new())),
        pairing: Arc::new(Mutex::new(pairing::load())),
    };

    let lan_http_base = if is_loopback(&opts.bind) { None } else { lan_base(&ctx) };
    if !opts.token.is_empty() {
        if let Some(base) = &lan_http_base {
            save_lan_links(base, &opts.token, &current_join_code(&ctx));
        }
    }

    // Keep the saved short link current even when no dashboard is open.
    {
        let rotator_ctx = ctx.clone();
        thread::spawn(move || join_code_rotator_loop(rotator_ctx));
    }

    if !opts.quiet {
        let token_q = if opts.token.is_empty() {
            String::new()
        } else {
            format!("?token={}", url_encode_component(&opts.token))
        };
        if is_loopback(&opts.bind) {
            println!("Bufferx panel:  http://{}:{}/{}", opts.bind, port, token_q);
            println!("Local tags:     {}", if tags.is_empty() { "(none)".into() } else { tags.join(", ") });
            println!("Other PCs:      restart with --lan (or --bind 0.0.0.0 --token <secret>) to pair over Wi-Fi.");
        } else {
            let base = lan_http_base
                .clone()
                .unwrap_or_else(|| format!("http://127.0.0.1:{}", port));
            println!("Bufferx panel:  {}/{}", base, token_q);
            println!("Join a PC:      {}/join{}", base, token_q);
            println!("Short join (expires in 10 min): {}/j/{}", base, current_join_code(&ctx));
            println!("Local tags:     {}", if tags.is_empty() { "(none)".into() } else { tags.join(", ") });
            println!("Agents:         fbx pair token, then fbx agent --coord {} --id <name> --token <secret> --join-token <token>", base);
            if lan_http_base.is_some() {
                println!("Links saved:    {}", store::config_dir().join("panel-link.txt").display());
            } else {
                println!("LAN IP:         not found. Check Wi-Fi, then restart the panel.");
            }
            println!("Warning:        anyone with the token can queue commands on this PC. Keep it private.");
        }
        println!("Press Ctrl+C to stop.");
    }

    // Local worker: takes queued jobs for this PC when its tags fit.
    {
        let worker_ctx = ctx.clone();
        thread::spawn(move || local_worker_loop(worker_ctx));
    }

    for incoming in listener.incoming() {
        match incoming {
            Ok(stream) => {
                let c = ctx.clone();
                thread::spawn(move || handle_conn(stream, c));
            }
            Err(_) => thread::sleep(Duration::from_millis(30)),
        }
    }
    Ok(())
}

fn local_worker_loop(ctx: Ctx) {
    loop {
        let claimed = {
            let mut st = match ctx.state.lock() {
                Ok(g) => g,
                Err(_) => return,
            };
            let now = store::now();
            jobs::requeue_stale(&mut st, now);
            match jobs::claim_job(&mut st, &ctx.local_id, now) {
                Some(job) => {
                    jobs::save_state(&st);
                    Some(job)
                }
                None => None,
            }
        };
        let Some(job) = claimed else {
            thread::sleep(Duration::from_millis(250));
            continue;
        };
        let res = match jobs::packet_for(&job) {
            Ok(packet) => jobs::exec_packet(&packet),
            Err(e) => AgentResult {
                job_id: job.id.clone(),
                pc: ctx.local_id.clone(),
                exit_code: None,
                output: format!("cannot prepare job: {}", e),
                error: Some(e),
                duration_secs: 0.0,
                timed_out: false,
                files: None,
            },
        };
        let finished = if let Ok(mut st) = ctx.state.lock() {
            let done = jobs::complete_job(
                &mut st,
                &res.job_id,
                res.exit_code,
                &res.output,
                res.error,
                res.timed_out,
                res.duration_secs,
                res.files,
                store::now(),
            );
            jobs::save_state(&st);
            done.ok()
        } else {
            None
        };
        if let Some(job) = finished {
            let ok = job.status == "done";
            let mut ev = audit::local(
                if ok { AuditKind::JobDone } else { AuditKind::JobFail },
                "local",
                if ok { AuditResult::Ok } else { AuditResult::Error },
                &format!("job {} {} on {}: {}", job.id, job.status, job.target, job.title),
            );
            ev.job_id = Some(job.id.clone());
            ev.project_id = job.project.clone();
            audit::record(&ev);
        }
    }
}

// ---------------------------------------------------------------------------
// HTTP plumbing

struct Request {
    method: String,
    path: String,
    query: String,
    headers: BTreeMap<String, String>,
    body: Vec<u8>,
    peer: String,
}

fn find_bytes(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).position(|w| w == needle)
}

fn read_request(stream: &mut TcpStream) -> Result<Request, String> {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(60)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(60)));
    let peer = stream
        .peer_addr()
        .map(|a| a.ip().to_string())
        .unwrap_or_default();
    let mut buf: Vec<u8> = Vec::new();
    let mut tmp = [0u8; 8192];
    let head_end;
    loop {
        if let Some(pos) = find_bytes(&buf, b"\r\n\r\n") {
            head_end = pos;
            break;
        }
        if buf.len() > 128 * 1024 {
            return Err("headers too large".into());
        }
        let n = stream.read(&mut tmp).map_err(|e| e.to_string())?;
        if n == 0 {
            return Err("connection closed".into());
        }
        buf.extend_from_slice(&tmp[..n]);
    }
    let head = String::from_utf8_lossy(&buf[..head_end]).to_string();
    let mut lines = head.split("\r\n");
    let first = lines.next().unwrap_or("");
    let mut parts = first.split_whitespace();
    let method = parts.next().unwrap_or("").to_ascii_uppercase();
    let target = parts.next().unwrap_or("/");
    let (raw_path, query) = match target.split_once('?') {
        Some((p, q)) => (p, q.to_string()),
        None => (target, String::new()),
    };
    let path = percent_decode(raw_path);
    let mut headers = BTreeMap::new();
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
        }
    }
    let len: usize = headers
        .get("content-length")
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    if len > 32 * 1024 * 1024 {
        return Err("body too large".into());
    }
    let mut body: Vec<u8> = buf[head_end + 4..].to_vec();
    while body.len() < len {
        let n = stream.read(&mut tmp).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        body.extend_from_slice(&tmp[..n]);
    }
    body.truncate(len);
    Ok(Request {
        method,
        path,
        query,
        headers,
        body,
        peer,
    })
}

fn respond(stream: &mut TcpStream, r: Response) {
    let reason = match r.status {
        200 => "OK",
        204 => "No Content",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        409 => "Conflict",
        415 => "Unsupported Media Type",
        500 => "Internal Server Error",
        _ => "OK",
    };
    let head = format!(
        "HTTP/1.1 {} {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nX-Frame-Options: DENY\r\nReferrer-Policy: no-referrer\r\nConnection: close\r\n\r\n",
        r.status,
        reason,
        r.content_type,
        r.body.len()
    );
    let _ = stream.write_all(head.as_bytes());
    if !r.body.is_empty() {
        let _ = stream.write_all(&r.body);
    }
    let _ = stream.flush();
}

fn post_guard(req: &Request) -> Option<Response> {
    if req.method != "POST" || !req.path.starts_with("/api/") {
        return None;
    }
    let ct = req.headers.get("content-type").map(String::as_str).unwrap_or("");
    if !ct.to_ascii_lowercase().starts_with("application/json") {
        return Some(Response::err(415, "POST /api/* needs Content-Type: application/json."));
    }
    if let Some(origin) = req.headers.get("origin") {
        let host = req.headers.get("host").map(String::as_str).unwrap_or("");
        let expected = format!("http://{}", host);
        if host.is_empty() || !origin.eq_ignore_ascii_case(&expected) {
            return Some(Response::err(403, "cross-origin request refused."));
        }
    }
    None
}

fn handle_conn(mut stream: TcpStream, ctx: Ctx) {
    let req = match read_request(&mut stream) {
        Ok(r) => r,
        Err(_) => return,
    };
    let resp = if req.path.starts_with("/api/") {
        let got = req.headers.get("x-fbx-token").map(String::as_str).unwrap_or("");
        if !secure_eq(got, &ctx.opts.token) {
            Response::err(401, "missing or wrong token. Open the panel link with ?token=... or add --token to the agent.")
        } else if let Some(deny) = post_guard(&req) {
            deny
        } else {
            dispatch(&ctx, &req)
        }
    } else {
        dispatch(&ctx, &req)
    };
    respond(&mut stream, resp);
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out: Vec<u8> = Vec::new();
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'%' if i + 2 < b.len() => {
                let h = (b[i + 1] as char).to_digit(16);
                let l = (b[i + 2] as char).to_digit(16);
                if let (Some(h), Some(l)) = (h, l) {
                    out.push((h * 16 + l) as u8);
                    i += 3;
                } else {
                    out.push(b[i]);
                    i += 1;
                }
            }
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            c => {
                out.push(c);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).to_string()
}

fn query_param(query: &str, key: &str) -> Option<String> {
    for pair in query.split('&') {
        let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
        if percent_decode(k) == key {
            return Some(percent_decode(v));
        }
    }
    None
}

// ---------------------------------------------------------------------------
// LAN pairing: join page, one-click Windows script, local binaries

fn url_encode_component(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{:02X}", b));
        }
    }
    out
}

fn html_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(c),
        }
    }
    out
}

fn sh_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

fn ps_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "''"))
}

fn lan_base_for(bind: &str, port: u16, detected: Option<String>) -> Option<String> {
    if is_loopback(bind) {
        return None;
    }
    if bind == "0.0.0.0" || bind == "::" {
        return detected
            .filter(|ip| !ip.trim().is_empty())
            .map(|ip| format!("http://{}:{}", ip, port));
    }
    Some(format!("http://{}:{}", bind, port))
}

fn detected_lan_ip() -> Option<String> {
    lan_ip().or_else(|| {
        let n = network::local_net();
        if n.local_ip.trim().is_empty() {
            None
        } else {
            Some(n.local_ip)
        }
    })
}

fn lan_base(ctx: &Ctx) -> Option<String> {
    let detected = if ctx.opts.bind == "0.0.0.0" || ctx.opts.bind == "::" {
        detected_lan_ip()
    } else {
        None
    };
    lan_base_for(&ctx.opts.bind, ctx.port, detected)
}

fn join_link(base: &str, token: &str) -> String {
    format!("{}/join?token={}", base, url_encode_component(token))
}

fn join_url_for(ctx: &Ctx) -> String {
    match lan_base(ctx) {
        Some(base) => join_link(&base, &ctx.opts.token),
        None => String::new(),
    }
}

fn short_join_link(base: &str, code: &str) -> String {
    format!("{}/j/{}", base, code)
}

fn rotate_join_code_if_due(jc: &mut JoinCode, now: u64) -> Option<String> {
    if now < jc.expires {
        return None;
    }
    jc.code = random_join_code();
    jc.expires = now + JOIN_CODE_TTL_SECS;
    Some(jc.code.clone())
}

fn current_join_code(ctx: &Ctx) -> String {
    let now = store::now();
    let mut jc = match ctx.join_code.lock() {
        Ok(g) => g,
        Err(_) => return String::new(),
    };
    if let Some(code) = rotate_join_code_if_due(&mut jc, now) {
        drop(jc);
        save_short_join_link(ctx, &code);
        return code;
    }
    jc.code.clone()
}

fn save_short_join_link(ctx: &Ctx, code: &str) {
    let Some(base) = lan_base(ctx) else {
        return;
    };
    let dir = store::config_dir();
    let _ = fs::create_dir_all(&dir);
    let path = dir.join("join-link.txt");
    let _ = fs::write(&path, short_join_link(&base, code));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&path, fs::Permissions::from_mode(0o600));
    }
}

fn join_code_rotator_loop(ctx: Ctx) {
    loop {
        thread::sleep(Duration::from_secs(5));
        let now = store::now();
        let due = match ctx.join_code.lock() {
            Ok(jc) => now >= jc.expires,
            Err(_) => false,
        };
        if due {
            let _ = current_join_code(&ctx);
        }
    }
}

fn join_code_expires_in(ctx: &Ctx) -> u64 {
    let now = store::now();
    match ctx.join_code.lock() {
        Ok(jc) => jc.expires.saturating_sub(now),
        Err(_) => 0,
    }
}

fn join_code_ok(expected: &str, got: &str) -> bool {
    !expected.is_empty() && secure_eq(expected, got)
}

fn join_rate_limited(ctx: &Ctx, peer: &str, now: u64) -> bool {
    let mut attempts = match ctx.join_attempts.lock() {
        Ok(g) => g,
        Err(_) => return false,
    };
    let list = attempts.entry(peer.to_string()).or_default();
    list.retain(|t| now.saturating_sub(*t) < JOIN_FAIL_WINDOW_SECS);
    list.len() >= JOIN_MAX_FAILS
}

fn record_join_failure(ctx: &Ctx, peer: &str, now: u64) {
    if let Ok(mut attempts) = ctx.join_attempts.lock() {
        let list = attempts.entry(peer.to_string()).or_default();
        list.push(now);
        list.retain(|t| now.saturating_sub(*t) < JOIN_FAIL_WINDOW_SECS);
        if attempts.len() > 1000 {
            attempts.retain(|_, v| !v.is_empty());
        }
    }
}

fn clear_join_failures(ctx: &Ctx, peer: &str) {
    if let Ok(mut attempts) = ctx.join_attempts.lock() {
        attempts.remove(peer);
    }
}

fn join_info(ctx: &Ctx) -> Value {
    let base = lan_base(ctx);
    let enabled = base.is_some();
    let code = if enabled { current_join_code(ctx) } else { String::new() };
    let short_url = match &base {
        Some(base) if !code.is_empty() => short_join_link(base, &code),
        _ => String::new(),
    };
    json!({
        "enabled": enabled,
        "url": join_url_for(ctx),
        "short_url": short_url,
        "code": code,
        "expires_in": if enabled { join_code_expires_in(ctx) } else { 0 },
        "address": base.unwrap_or_default(),
        "token": if enabled { ctx.opts.token.clone() } else { String::new() },
        "port": ctx.port
    })
}

fn secure_eq(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for i in 0..a.len() {
        diff |= a[i] ^ b[i];
    }
    diff == 0
}

fn token_matches(expected: &str, query: Option<&str>, header: Option<&str>) -> bool {
    if expected.is_empty() {
        return false;
    }
    query.map(|q| secure_eq(q, expected)).unwrap_or(false) || header.map(|h| secure_eq(h, expected)).unwrap_or(false)
}

fn join_token_ok(req: &Request, ctx: &Ctx) -> bool {
    token_matches(
        &ctx.opts.token,
        query_param(&req.query, "token").as_deref(),
        req.headers.get("x-fbx-token").map(String::as_str),
    )
}

fn save_lan_links(base: &str, token: &str, code: &str) {
    let dir = store::config_dir();
    let _ = fs::create_dir_all(&dir);
    let q = url_encode_component(token);
    let panel = format!("{}/?token={}", base, q);
    let short_join = short_join_link(base, code);
    let long_join = join_link(base, token);
    let panel_path = dir.join("panel-link.txt");
    let join_path = dir.join("join-link.txt");
    let long_path = dir.join("join-long-link.txt");
    let _ = fs::write(&panel_path, panel);
    let _ = fs::write(&join_path, short_join);
    let _ = fs::write(&long_path, long_join);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&panel_path, fs::Permissions::from_mode(0o600));
        let _ = fs::set_permissions(&join_path, fs::Permissions::from_mode(0o600));
        let _ = fs::set_permissions(&long_path, fs::Permissions::from_mode(0o600));
    }
}

fn random_token() -> String {
    let mut bytes = [0u8; 24];
    #[cfg(windows)]
    {
        use windows_sys::Win32::Security::Cryptography::{BCryptGenRandom, BCRYPT_USE_SYSTEM_PREFERRED_RNG};
        let ok = unsafe {
            BCryptGenRandom(
                std::ptr::null_mut(),
                bytes.as_mut_ptr(),
                bytes.len() as u32,
                BCRYPT_USE_SYSTEM_PREFERRED_RNG,
            )
        } >= 0;
        if ok {
            return bytes.iter().map(|b| format!("{:02x}", b)).collect();
        }
    }
    #[cfg(not(windows))]
    {
        if let Ok(mut f) = fs::File::open("/dev/urandom") {
            if f.read_exact(&mut bytes).is_ok() {
                return bytes.iter().map(|b| format!("{:02x}", b)).collect();
            }
        }
    }
    use std::hash::{BuildHasher, Hasher};
    let mut out = String::new();
    for i in 0..4u8 {
        let mut h = std::collections::hash_map::RandomState::new().build_hasher();
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        h.write_u128(nanos);
        h.write_u32(std::process::id());
        h.write_u8(i);
        out.push_str(&format!("{:016x}", h.finish()));
    }
    out
}

/// Eight digits for the short LAN join link. This is not the panel token:
/// it only opens the join page and cannot call the API.
fn random_join_code() -> String {
    let raw = random_token();
    let mut out = String::new();
    for pair in raw.as_bytes().chunks(2) {
        if pair.len() < 2 || out.len() == 8 {
            break;
        }
        let hi = (pair[0] as char).to_digit(16).unwrap_or(0);
        let lo = (pair[1] as char).to_digit(16).unwrap_or(0);
        out.push(char::from(b'0' + ((hi * 16 + lo) % 10) as u8));
    }
    while out.len() < 8 {
        out.push('0');
    }
    out
}

/// Load the saved LAN token, or create one. `fbx panel --lan` uses this.
pub fn load_or_create_lan_token() -> Result<String, String> {
    let dir = store::config_dir();
    let path = dir.join("panel_token");
    if let Ok(t) = fs::read_to_string(&path) {
        let t = t.trim().to_string();
        if t.len() >= 24 {
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ = fs::set_permissions(&path, fs::Permissions::from_mode(0o600));
            }
            return Ok(t);
        }
    }
    let t = random_token();
    fs::create_dir_all(&dir).map_err(|e| format!("cannot create config folder {}: {}", dir.display(), e))?;
    fs::write(&path, &t).map_err(|e| format!("cannot save LAN token {}: {}", path.display(), e))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&path, fs::Permissions::from_mode(0o600));
    }
    Ok(t)
}

fn batch_value(s: &str) -> Result<String, String> {
    if s.contains('"') || s.contains('\r') || s.contains('\n') {
        return Err("The token has characters the one-click script cannot use. Use the PowerShell or Linux command instead.".into());
    }
    Ok(s.replace('%', "%%"))
}

fn windows_join_script(base: &str, token: &str, join_token: &str) -> Result<String, String> {
    let base_b = batch_value(base)?;
    let token_b = batch_value(token)?;
    let join_b = batch_value(join_token)?;
    let url_b = batch_value(&format!("{}/join/fbx.exe?token={}", base, url_encode_component(token)))?;
    let lines = vec![
        "@echo off".to_string(),
        "setlocal".to_string(),
        "title Bufferx agent".to_string(),
        "echo.".to_string(),
        "echo  Bufferx: connecting this PC to the panel PC...".to_string(),
        "echo  Keep this window open. Close it to stop.".to_string(),
        "echo.".to_string(),
        "if not exist \"profiles\\\" (".to_string(),
        "  echo  Warning: no profiles folder here. Save this file in the Bufferx folder that has profiles,".to_string(),
        "  echo  or set FBX_PROFILES to that folder before you run it.".to_string(),
        "  echo.".to_string(),
        ")".to_string(),
        format!("set \"FBX_URL={}\"", base_b),
        format!("set \"FBX_TOKEN={}\"", token_b),
        format!("set \"FBX_JOIN_TOKEN={}\"", join_b),
        "set \"FBX_EXE=%TEMP%\\fbx-join-%RANDOM%.exe\"".to_string(),
        format!("curl.exe -fsSL --connect-timeout 10 \"{}\" -o \"%FBX_EXE%\"", url_b),
        "if errorlevel 1 (".to_string(),
        "  echo Could not download Bufferx from %FBX_URL%.".to_string(),
        "  echo Make sure this PC is on the same Wi-Fi and the panel PC is running.".to_string(),
        "  pause".to_string(),
        "  exit /b 1".to_string(),
        ")".to_string(),
        "\"%FBX_EXE%\" agent --coord \"%FBX_URL%\" --token \"%FBX_TOKEN%\" --join-token \"%FBX_JOIN_TOKEN%\"".to_string(),
        "del \"%FBX_EXE%\" >nul 2>nul".to_string(),
        "pause".to_string(),
    ];
    Ok(lines.join("\r\n") + "\r\n")
}

fn linux_binary_path() -> Option<PathBuf> {
    let mut cands: Vec<PathBuf> = Vec::new();
    if let Ok(p) = std::env::var("FBX_LINUX_BIN") {
        if !p.trim().is_empty() {
            cands.push(PathBuf::from(p));
        }
    }
    cands.push(PathBuf::from("target/x86_64-unknown-linux-musl/release/fbx"));
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            cands.push(dir.join("fbx-linux"));
            for anc in dir.ancestors().take(6) {
                cands.push(anc.join("target/x86_64-unknown-linux-musl/release/fbx"));
            }
        }
    }
    for p in cands {
        if let Ok(mut f) = fs::File::open(&p) {
            let mut magic = [0u8; 4];
            if f.read_exact(&mut magic).is_ok() && &magic == b"\x7fELF" {
                return Some(p);
            }
        }
    }
    None
}

fn join_error_page(msg: &str) -> Response {
    let html = format!(
        "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width, initial-scale=1\"><title>Join Bufferx</title><style>body{{margin:0;min-height:100vh;display:grid;place-items:center;background:#070a14;color:#e9eeff;font-family:ui-sans-serif,system-ui,sans-serif;padding:24px}}div{{max-width:520px;background:#121a30;border:1px solid rgba(148,163,184,.2);border-radius:18px;padding:26px}}h1{{font-size:21px;margin:0 0 10px}}p{{margin:0;color:#8d9ab8;line-height:1.6}}</style></head><body><div><h1>Join link not accepted</h1><p>{}</p></div></body></html>",
        html_escape(msg)
    );
    Response::html_status(401, &html)
}

fn handle_join_page(req: &Request, ctx: &Ctx) -> Response {
    if !join_token_ok(req, ctx) {
        return join_error_page("This join link is missing or wrong. On the panel PC, open the Network tab and copy the Pair a PC link.");
    }
    join_page(ctx)
}

fn handle_short_join(req: &Request, path: &str, ctx: &Ctx) -> Response {
    let now = store::now();
    let peer = req.peer.clone();
    if join_rate_limited(ctx, &peer, now) {
        return Response::text(429, "Too many wrong join codes. Wait a minute and try again.");
    }
    let code = path
        .strip_prefix("/j/")
        .unwrap_or("")
        .trim_end_matches('/');
    let expected = current_join_code(ctx);
    if join_code_ok(&expected, code) {
        clear_join_failures(ctx, &peer);
        join_page(ctx)
    } else {
        record_join_failure(ctx, &peer, now);
        join_error_page("That join code is wrong or expired. On the panel PC, open Network and use the short link shown in Pair a PC.")
    }
}

fn new_join_token(ctx: &Ctx, now: u64) -> String {
    let mut store = match ctx.pairing.lock() {
        Ok(g) => g,
        Err(_) => return String::new(),
    };
    let (token, _) = pairing::create_join_token(&mut store, now, pairing::JOIN_TTL_SECS);
    if let Err(e) = pairing::save(&mut store, now) {
        eprintln!("cannot save join token: {}", e);
        return String::new();
    }
    token
}

fn join_page(ctx: &Ctx) -> Response {
    let lan_on = lan_base(ctx);
    let base = lan_on
        .clone()
        .unwrap_or_else(|| format!("http://127.0.0.1:{}", ctx.port));
    let tok = &ctx.opts.token;
    let tok_url = url_encode_component(tok);
    let join_class = if lan_on.is_some() { "" } else { "hidden" };
    let notice = if lan_on.is_some() {
        String::new()
    } else {
        format!(
            "<div class=\"notice\"><b>LAN mode is off.</b> This panel only listens on its own PC. Stop it and run <code>fbx panel --lan --port {}</code> (or <code>--bind 0.0.0.0 --token ...</code>), then open the join link from the Network tab.</div>",
            ctx.port
        )
    };
    let cmd_url = html_escape(&format!("{}/join/join.cmd?token={}", base, tok_url));
    let exe_url = html_escape(&format!("{}/join/fbx.exe?token={}", base, tok_url));
    let linux_raw = format!("{}/join/fbx-linux?token={}", base, tok_url);
    let linux_url = html_escape(&linux_raw);
    let join_tok = new_join_token(ctx, store::now());
    let ps_cmd = html_escape(&format!(
        "$u={}; $t={}; $j={}; $f=\"$env:TEMP\\fbx-join.exe\"; Invoke-WebRequest -UseBasicParsing -Uri \"$u/join/fbx.exe?token={}\" -OutFile $f; & $f agent --coord $u --token $t --join-token $j",
        ps_quote(&base),
        ps_quote(tok),
        ps_quote(&join_tok),
        tok_url
    ));
    let linux_cmd = html_escape(&format!(
        "curl -fsSL {} -o ~/fbx && chmod +x ~/fbx && ~/fbx agent --coord {} --token {} --join-token {}",
        sh_quote(&linux_raw),
        sh_quote(&base),
        sh_quote(tok),
        sh_quote(&join_tok)
    ));
    let hub_raw = format!("{}/join/hub-install.sh?token={}", base, tok_url);
    let hub_cmd = html_escape(&format!("curl -fsSL {} | sh", sh_quote(&hub_raw)));
    let agent_cmd = html_escape(&format!(
        "fbx.exe agent --coord \"{}\" --token \"{}\" --join-token \"{}\"",
        base, tok, join_tok
    ));
    let windows_download = if cfg!(windows) {
        format!(
            "<a class=\"btn\" href=\"{}\" download=\"fbx.exe\">Download fbx.exe only</a>",
            exe_url
        )
    } else {
        "<span class=\"hint\">Copy fbx.exe from the panel PC.</span>".to_string()
    };
    let linux_download = if linux_binary_path().is_some() {
        format!(
            "<a class=\"btn\" href=\"{}\" download=\"fbx\">Download fbx (Linux)</a>",
            linux_url
        )
    } else {
        "<span class=\"hint\">Linux build not found here; copy target/x86_64-unknown-linux-musl/release/fbx from the panel PC.</span>".to_string()
    };
    let page = JOIN_HTML
        .replace("{{HOST}}", &html_escape(&ctx.local_name))
        .replace("{{BASE}}", &html_escape(&base))
        .replace("{{PORT}}", &ctx.port.to_string())
        .replace("{{NOTICE}}", &notice)
        .replace("{{JOIN_CLASS}}", join_class)
        .replace("{{CMD_URL}}", &cmd_url)
        .replace("{{WINDOWS_DOWNLOAD}}", &windows_download)
        .replace("{{PS_CMD}}", &ps_cmd)
        .replace("{{AGENT_CMD}}", &agent_cmd)
        .replace("{{LINUX_DOWNLOAD}}", &linux_download)
        .replace("{{LINUX_CMD}}", &linux_cmd)
        .replace("{{HUB_CMD}}", &hub_cmd);
    Response::html(&page)
}

fn hub_install_script(base: &str, token: &str, join_token: &str) -> String {
    let base_q = sh_quote(base);
    let token_q = sh_quote(token);
    let join_q = sh_quote(join_token);
    format!(
        r#"#!/bin/sh
set -eu
# Bufferx Omarchy hub agent installer. No admin rights. Run inside the desktop terminal.
BASE={base_q}
TOKEN={token_q}
JOIN_TOKEN={join_q}
ID="${{1:-hub3060}}"
NAME="${{2:-Hub 3060}}"
case "$ID" in
  ''|*[!a-zA-Z0-9_-]*) echo "ID must use letters, digits, dash or underscore" >&2; exit 1 ;;
esac
NAME=$(printf '%s' "$NAME" | tr -cd 'A-Za-z0-9 ._-' | cut -c1-40)
[ -n "$NAME" ] || NAME="Hub 3060"
BIN_DIR="$HOME/.local/bin"
mkdir -p "$BIN_DIR"
echo "Downloading Bufferx for Linux..."
curl -fsSL "$BASE/join/fbx-linux?token=$TOKEN" -o "$BIN_DIR/fbx"
chmod +x "$BIN_DIR/fbx"
case ":$PATH:" in
  *":$BIN_DIR:"*) ;;
  *) printf '\nexport PATH="$HOME/.local/bin:$PATH"\n' >> "$HOME/.bashrc" ;;
esac
UNIT_DIR="$HOME/.config/systemd/user"
mkdir -p "$UNIT_DIR"
UNIT="$UNIT_DIR/fbx-agent.service"
cat > "$UNIT" <<EOF
[Unit]
Description=Bufferx agent (Tool Hub)
After=network-online.target graphical-session.target
[Service]
Type=simple
ExecStart="$BIN_DIR/fbx" agent --coord "$BASE" --token "$TOKEN" --join-token "$JOIN_TOKEN" --id "$ID" --name "$NAME" --tags hub
Restart=always
RestartSec=3
Environment=XDG_RUNTIME_DIR=${{XDG_RUNTIME_DIR:-/run/user/$(id -u)}}
Environment=WAYLAND_DISPLAY=${{WAYLAND_DISPLAY:-wayland-1}}
Environment=PATH=%h/.local/bin:%h/.cargo/bin:%h/.bun/bin:/usr/local/bin:/usr/bin:/bin
[Install]
WantedBy=default.target
EOF
chmod 600 "$UNIT"
systemctl --user daemon-reload
if systemctl --user enable fbx-agent.service && systemctl --user restart fbx-agent.service; then
  echo "Bufferx hub agent started as $ID ($NAME)."
  echo "Check the panel Fleet tab for live stats and tools."
  echo "Logs: journalctl --user -u fbx-agent -f"
else
  echo "Could not start the user service. Run the agent in this desktop terminal instead:" >&2
  echo "  $BIN_DIR/fbx agent --coord $BASE --token $TOKEN --join-token $JOIN_TOKEN --id $ID --name \"$NAME\" --tags hub" >&2
  exit 1
fi
"#,
        base_q = base_q,
        token_q = token_q,
        join_q = join_q
    )
}

fn handle_join_hub_script(req: &Request, ctx: &Ctx) -> Response {
    if !join_token_ok(req, ctx) {
        return Response::text(401, "Wrong join token. Copy the Pair a PC link from the Network tab.");
    }
    let Some(base) = lan_base(ctx) else {
        return Response::text(400, "LAN mode is off. Restart the panel with: fbx panel --lan");
    };
    let join_tok = new_join_token(ctx, store::now());
    let script = hub_install_script(&base, &ctx.opts.token, &join_tok);
    Response::bytes(200, "application/x-sh", script.into_bytes())
}

fn handle_join_cmd(req: &Request, ctx: &Ctx) -> Response {
    if !join_token_ok(req, ctx) {
        return Response::text(401, "Wrong join token. Copy the Pair a PC link from the Network tab.");
    }
    let Some(base) = lan_base(ctx) else {
        return Response::text(400, "LAN mode is off. Restart the panel with: fbx panel --lan");
    };
    let join_tok = new_join_token(ctx, store::now());
    match windows_join_script(&base, &ctx.opts.token, &join_tok) {
        Ok(s) => Response::bytes(200, "application/octet-stream", s.into_bytes()),
        Err(e) => Response::text(400, &e),
    }
}

fn handle_join_windows(req: &Request, ctx: &Ctx) -> Response {
    if !join_token_ok(req, ctx) {
        return Response::text(401, "Wrong join token. Copy the Pair a PC link from the Network tab.");
    }
    if !cfg!(windows) {
        return Response::text(404, "The Windows app is not available from this panel. Copy fbx.exe from the panel PC.");
    }
    let res: Result<Vec<u8>, String> = std::env::current_exe()
        .map_err(|e| format!("cannot find this program: {}", e))
        .and_then(|p| fs::read(&p).map_err(|e| format!("{}: {}", p.display(), e)));
    match res {
        Ok(bytes) => Response::bytes(200, "application/octet-stream", bytes),
        Err(e) => Response::text(500, &format!("Cannot read fbx.exe: {}", e)),
    }
}

fn handle_join_linux(req: &Request, ctx: &Ctx) -> Response {
    if !join_token_ok(req, ctx) {
        return Response::text(401, "Wrong join token. Copy the Pair a PC link from the Network tab.");
    }
    match linux_binary_path() {
        Some(p) => match fs::read(&p) {
            Ok(bytes) => Response::bytes(200, "application/octet-stream", bytes),
            Err(e) => Response::text(500, &format!("Cannot read the Linux app: {}", e)),
        },
        None => Response::text(
            404,
            "Linux build not found on the panel PC. Copy target/x86_64-unknown-linux-musl/release/fbx by USB.",
        ),
    }
}

fn json_body(body: &[u8]) -> Result<Value, String> {
    serde_json::from_slice::<Value>(body).map_err(|e| format!("bad json: {}", e))
}

fn dispatch(ctx: &Ctx, req: &Request) -> Response {
    let m = req.method.as_str();
    let p = req.path.as_str();
    match (m, p) {
        ("GET", "/") | ("GET", "/index.html") => Response::html(DASHBOARD_HTML),
        ("GET", "/hello") => Response::json(json!({
            "ok": true,
            "app": "bufferx",
            "hostname": ctx.local_name,
            "port": ctx.port,
            "version": env!("CARGO_PKG_VERSION")
        })),
        ("GET", p) if p.starts_with("/j/") => handle_short_join(req, p, ctx),
        ("GET", "/join") => handle_join_page(req, ctx),
        ("GET", "/join/join.cmd") => handle_join_cmd(req, ctx),
        ("GET", "/join/fbx.exe") => handle_join_windows(req, ctx),
        ("GET", "/join/fbx-linux") => handle_join_linux(req, ctx),
        ("GET", "/join/hub-install.sh") => handle_join_hub_script(req, ctx),
        ("GET", "/favicon.ico") => Response {
            status: 204,
            content_type: "image/x-icon".into(),
            body: Vec::new(),
        },
        ("GET", "/api/state") => match build_state(ctx) {
            Ok(v) => Response::json(v),
            Err(e) => Response::err(500, &e),
        },
        ("GET", "/api/migrate") => handle_migrate(ctx),
        ("GET", "/api/pcs") => handle_pc_list(ctx),
        ("GET", "/api/pair") => handle_pair_list(ctx),
        ("POST", "/api/pair/token") => handle_pair_token(req, ctx),
        ("POST", "/api/pair/revoke") => handle_pair_revoke(req, ctx),
        ("POST", "/api/agent/pair") => handle_agent_pair(req, ctx),
        ("POST", "/api/agent/register") => handle_agent_register(req, ctx),
        ("GET", "/api/where") => handle_where(ctx),
        ("GET", "/api/route") => handle_route(ctx, req),
        ("GET", "/api/waiting") => handle_waiting(ctx),
        ("GET", "/api/tasks") => handle_task_list(),
        ("POST", "/api/tasks") => handle_task_create(req, ctx),
        ("POST", "/api/tasks/start") => handle_task_start(req, ctx),
        ("POST", "/api/tasks/cancel") => handle_task_cancel(req),
        ("GET", "/api/copies") => handle_copies(req),
        ("GET", "/api/live-copy") => handle_live_copy_get(req),
        ("POST", "/api/live-copy") => handle_live_copy_post(req, ctx),
        ("GET", "/api/copy-guard") => handle_copy_guard(ctx, req),
        ("GET", "/api/local-edit") => handle_local_edit_get(req),
        ("POST", "/api/local-edit") => handle_local_edit_post(req, ctx),
        ("GET", "/api/transfer-plan") => handle_transfer_plan(ctx, req),
        ("GET", "/api/transfer-source") => handle_transfer_source_get(),
        ("POST", "/api/transfer-source") => handle_transfer_source_post(req),
        ("GET", "/api/transfer-speed") => handle_transfer_speed(),
        ("GET", "/api/policy") => handle_policy_get(req),
        ("POST", "/api/policy") => handle_policy_set(req),
        ("GET", "/api/recap") => handle_recap(),
        ("POST", "/api/recap/note") => handle_recap_note(req),
        ("GET", "/api/recap/export") => handle_recap_export(req),
        ("GET", "/api/files") => {
            let q = query_param(&req.query, "q").unwrap_or_default();
            let pc = query_param(&req.query, "pc");
            let project = query_param(&req.query, "project");
            let limit = query_param(&req.query, "limit")
                .and_then(|v| v.parse::<usize>().ok())
                .unwrap_or(120)
                .clamp(1, 400);
            let hits = files::search(limit, &q, pc.as_deref(), project.as_deref());
            Response::json(json!({"ok": true, "count": hits.len(), "hits": hits}))
        }
        ("POST", "/api/profile/add") => handle_profile_add(req),
        ("POST", "/api/profile/update") => handle_profile_update(req),
        ("POST", "/api/profile/start") => handle_profile_start(req, ctx, false),
        ("POST", "/api/profile/stop") => handle_profile_stop(req, ctx),
        ("POST", "/api/profile/restart") => handle_profile_restart(req, ctx),
        ("POST", "/api/profile/open") => handle_profile_open(req),
        ("POST", "/api/profile/focus") => handle_profile_focus(req, ctx),
        ("POST", "/api/profiles/start-all") => handle_profiles_start_all(req, ctx),
        ("POST", "/api/profiles/stop-all") => handle_profiles_stop_all(req, ctx),
        ("POST", "/api/files/scan") => handle_files_scan(req, ctx),
        ("POST", "/api/jobs") => handle_job_add(req, ctx),
        ("POST", "/api/jobs/cancel") => handle_job_action(req, ctx, "cancel"),
        ("POST", "/api/jobs/apply") => handle_job_action(req, ctx, "apply"),
        ("POST", "/api/jobs/discard") => handle_job_action(req, ctx, "discard"),
        ("POST", "/api/agent/heartbeat") => handle_agent_heartbeat(req, ctx),
        ("POST", "/api/agent/poll") => handle_agent_poll(req, ctx),
        ("POST", "/api/agent/result") => handle_agent_result(req, ctx),
        ("POST", "/api/agent/files") => handle_agent_files(req, ctx),
        ("POST", "/api/agent/clipboard/result") => handle_agent_clipboard_result(req, ctx),
        ("POST", "/api/agent/clipboard/data") => handle_agent_clipboard_data(req, ctx),
        ("POST", "/api/agent/profile/result") => handle_agent_profile_result(req, ctx),
        ("POST", "/api/agent/transfer/result") => handle_agent_transfer_result(req, ctx),
        ("POST", "/api/agent/transfer/data") => handle_agent_transfer_data(req, ctx),
        ("GET", "/api/network") => handle_network(req, ctx, false),
        ("POST", "/api/network/scan") => handle_network(req, ctx, true),
        ("POST", "/api/network/probe") => handle_network_probe(req),
        ("POST", "/api/clipboard/send") => handle_clipboard_transfer(req, ctx),
        ("POST", "/api/clipboard/transfer") => handle_clipboard_transfer(req, ctx),
        ("POST", "/api/transfers") => handle_transfer_add(req, ctx),
        ("POST", "/api/transfers/clear") => handle_transfer_clear(ctx),
        ("GET", "/api/transfers/download") => handle_transfer_download(req, ctx),
        ("POST", "/api/direct/send") => handle_direct_send(req, ctx),
        ("GET", "/api/direct/list") => handle_direct_list(ctx),
        ("POST", "/api/direct/stop") => handle_direct_action(req, ctx, "stop"),
        ("POST", "/api/direct/resume") => handle_direct_action(req, ctx, "resume"),
        ("GET", "/api/direct/status") => handle_direct_status(req, ctx),
        ("GET", "/api/direct/chunk") => handle_direct_chunk(req, ctx),
        ("POST", "/api/agent/direct/progress") => handle_agent_direct_progress(req, ctx),
        _ => Response::err(404, "unknown route"),
    }
}

// ---------------------------------------------------------------------------
// Profiles

fn handle_profile_add(req: &Request) -> Response {
    let v = match json_body(&req.body) {
        Ok(v) => v,
        Err(e) => return Response::err(400, &e),
    };
    let id = v.get("id").and_then(Value::as_str).unwrap_or("").trim().to_lowercase();
    if !store::valid_id(&id) {
        return Response::err(400, "name must be letters, digits, dot, dash or underscore");
    }
    if store::exists(&id) {
        return Response::err(409, &format!("profile already exists: {}", id));
    }
    let label = v.get("label").and_then(Value::as_str).unwrap_or("").trim().to_string();
    let email = v.get("email").and_then(Value::as_str).unwrap_or("").trim().to_string();
    let person = v.get("person").and_then(Value::as_str).unwrap_or("").trim().to_string();
    let note = v.get("note").and_then(Value::as_str).unwrap_or("").trim().to_string();
    let p = store::Profile {
        id: id.clone(),
        label: if label.is_empty() { id.clone() } else { label },
        note,
        created: store::now(),
        args: Vec::new(),
        last_started: 0,
        email,
        person,
    };
    if let Err(e) = store::save(&p) {
        return Response::err(500, &e);
    }
    metrics::record("profile_added", Some(&id), None, None);
    Response::json(json!({"ok": true, "id": id, "message": format!("created {}", id)}))
}

fn handle_profile_update(req: &Request) -> Response {
    let v = match json_body(&req.body) {
        Ok(v) => v,
        Err(e) => return Response::err(400, &e),
    };
    let id = v.get("id").and_then(Value::as_str).unwrap_or("");
    let mut p = match store::load(id) {
        Ok(p) => p,
        Err(e) => return Response::err(404, &e),
    };
    if let Some(s) = v.get("label").and_then(Value::as_str) {
        let s = s.trim();
        if !s.is_empty() {
            p.label = s.to_string();
        }
    }
    if let Some(s) = v.get("email").and_then(Value::as_str) {
        p.email = s.trim().to_string();
    }
    if let Some(s) = v.get("person").and_then(Value::as_str) {
        p.person = s.trim().to_string();
    }
    if let Some(s) = v.get("note").and_then(Value::as_str) {
        p.note = s.trim().to_string();
    }
    if let Err(e) = store::save(&p) {
        return Response::err(500, &e);
    }
    Response::json(json!({"ok": true, "message": format!("saved {}", id)}))
}

fn max_copies() -> usize {
    std::env::var("FBX_MAX")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(4)
}

fn start_profile(id: &str) -> Result<String, String> {
    let p = store::load(id)?;
    if let Some(rs) = store::read_run(id) {
        if proc::alive(rs.pid) {
            return Ok(format!(
                "{} is already running (pid {}). Type the login in the real Freebuff window.",
                id, rs.pid
            ));
        }
    }
    let running = launch::running().len();
    if running >= max_copies() {
        return Err(format!(
            "{} copies already running (cap {}). Stop one first, or raise FBX_MAX.",
            running,
            max_copies()
        ));
    }
    let warnings = crate::limits::preflight(false)?;
    let rs = launch::start_with(&p, 180, false)?;
    let warn = if warnings.is_empty() {
        String::new()
    } else {
        format!(" {}", warnings.join(" "))
    };
    Ok(format!(
        "{} is open (pid {}, port {}). Sign in inside the real Freebuff window; Bufferx never types your password.{}",
        id,
        rs.pid,
        rs.port.map(|v| v.to_string()).unwrap_or_else(|| "?".into()),
        warn
    ))
}

/// Queue a profile action for a paired PC. The agent executes it locally with
/// the same rules as this PC (one real Freebuff window per account).
fn remote_profile_request(ctx: &Ctx, pc: &str, profile: &str, action: &str) -> Response {
    let now = store::now();
    sweep_profile_actions(ctx, now);
    let pc = pc.trim().to_lowercase();
    let profile = profile.trim().to_lowercase();
    let (pc_name, can_profiles, online, has_profile) = {
        let st = match ctx.state.lock() {
            Ok(g) => g,
            Err(_) => return Response::err(500, "state lock failed"),
        };
        let Some(p) = st.pcs.iter().find(|p| p.id == pc && p.remote) else {
            return Response::err(404, &format!("PC {} is not registered. Pair it first.", pc));
        };
        let has = profile == "*" || p.profiles.iter().any(|x| x.id == profile);
        (p.name.clone(), p.can_profiles(), p.online(now), has)
    };
    if !online {
        return Response::err(
            409,
            &format!("{} is offline. Start its Bufferx agent, then try again.", pc_name),
        );
    }
    if !can_profiles {
        return Response::err(
            409,
            &format!("{} runs an old Bufferx agent and cannot control accounts yet. Run the join script there again to update it.", pc_name),
        );
    }
    if !has_profile {
        return Response::err(
            404,
            &format!("{} was not found on {}. Refresh and try again.", profile, pc_name),
        );
    }
    let label = match action {
        "start" => "Start",
        "stop" => "Stop",
        "restart" => "Restart",
        "focus" => "Open window",
        "start-all" => "Start all",
        "stop-all" => "Stop all",
        _ => "Action",
    };
    let who = if profile == "*" {
        String::new()
    } else {
        format!(" {}", profile)
    };
    let mut q = match ctx.profile_actions.lock() {
        Ok(g) => g,
        Err(_) => return Response::err(500, "action queue lock failed"),
    };
    if q.iter()
        .any(|a| a.pc == pc && a.profile == profile && a.action == action)
    {
        return Response::json(json!({
            "ok": true,
            "queued": true,
            "message": format!("{}{} is already queued for {}.", label, who, pc_name)
        }));
    }
    while q.len() >= 100 {
        let Some(pos) = q
            .iter()
            .enumerate()
            .min_by_key(|(_, a)| (a.created, a.id))
            .map(|(i, _)| i)
        else {
            break;
        };
        q.remove(pos);
    }
    let id = PROFILE_ACTION_SEQ.fetch_add(1, Ordering::Relaxed);
    q.push(ProfileAction {
        id,
        pc: pc.clone(),
        profile: profile.clone(),
        action: action.to_string(),
        created: now,
    });
    Response::json(json!({
        "ok": true,
        "queued": true,
        "message": format!("{}{} sent to {}.", label, who, pc_name)
    }))
}

fn handle_profile_start(req: &Request, ctx: &Ctx, _signin: bool) -> Response {
    let v = match json_body(&req.body) {
        Ok(v) => v,
        Err(e) => return Response::err(400, &e),
    };
    let id = v.get("id").and_then(Value::as_str).unwrap_or("").trim();
    let pc = v.get("pc").and_then(Value::as_str).unwrap_or("").trim();
    if !pc.is_empty() && pc != ctx.local_id {
        return remote_profile_request(ctx, pc, id, "start");
    }
    match start_profile(id) {
        Ok(msg) => Response::json(json!({"ok": true, "message": msg})),
        Err(e) => Response::err(500, &e),
    }
}

fn handle_profile_stop(req: &Request, ctx: &Ctx) -> Response {
    let v = match json_body(&req.body) {
        Ok(v) => v,
        Err(e) => return Response::err(400, &e),
    };
    let id = v.get("id").and_then(Value::as_str).unwrap_or("").trim();
    if id.is_empty() {
        return Response::err(400, "id is required");
    }
    let pc = v.get("pc").and_then(Value::as_str).unwrap_or("").trim();
    if !pc.is_empty() && pc != ctx.local_id {
        return remote_profile_request(ctx, pc, id, "stop");
    }
    match launch::stop(id) {
        Ok(msg) => Response::json(json!({"ok": true, "message": format!("{}: {}", id, msg)})),
        Err(e) => Response::err(500, &e),
    }
}

fn handle_profile_restart(req: &Request, ctx: &Ctx) -> Response {
    let v = match json_body(&req.body) {
        Ok(v) => v,
        Err(e) => return Response::err(400, &e),
    };
    let id = v.get("id").and_then(Value::as_str).unwrap_or("").trim();
    if id.is_empty() {
        return Response::err(400, "id is required");
    }
    let pc = v.get("pc").and_then(Value::as_str).unwrap_or("").trim();
    if !pc.is_empty() && pc != ctx.local_id {
        return remote_profile_request(ctx, pc, id, "restart");
    }
    if let Err(e) = launch::stop(id) {
        return Response::err(500, &e);
    }
    match start_profile(id) {
        Ok(msg) => {
            audit::log(
                AuditKind::Restart,
                "panel",
                AuditResult::Ok,
                &format!("profile {} restarted", id),
            );
            Response::json(json!({"ok": true, "message": msg}))
        }
        Err(e) => Response::err(500, &e),
    }
}

fn handle_recap() -> Response {
    let r = recap::current();
    let mut v = serde_json::to_value(&r).unwrap_or_else(|_| json!({}));
    if let Some(o) = v.as_object_mut() {
        o.insert("ok".into(), json!(true));
    }
    Response::json(v)
}

fn handle_recap_note(req: &Request) -> Response {
    let v = match json_body(&req.body) {
        Ok(v) => v,
        Err(e) => return Response::err(400, &e),
    };
    let text = v.get("text").and_then(Value::as_str).unwrap_or("");
    let tag = v.get("tag").and_then(Value::as_str).unwrap_or("");
    match recap::add_note(text, tag) {
        Ok(note) => Response::json(json!({"ok": true, "note": note, "message": "Note saved"})),
        Err(e) => Response::err(400, &e),
    }
}

fn handle_recap_export(req: &Request) -> Response {
    let format = query_param(&req.query, "format").unwrap_or_else(|| "md".to_string());
    let r = recap::current();
    let (format, ext, content) = match format.as_str() {
        "html" => ("html", "html", recap::to_html(&r)),
        "md" | "markdown" => ("md", "md", recap::to_markdown(&r)),
        _ => return Response::err(400, "format must be md or html"),
    };
    let filename = format!("bufferx-recap-{}.{}", r.date, ext);
    Response::json(json!({
        "ok": true,
        "format": format,
        "filename": filename,
        "content": content
    }))
}

fn handle_pc_list(ctx: &Ctx) -> Response {
    let now = store::now();
    let maps = files::load_all();
    let records = crate::live_copy::load_all();
    let st = match ctx.state.lock() {
        Ok(g) => g,
        Err(_) => return Response::err(500, "state lock failed"),
    };
    let list = pc_registry::build_list(&st, &maps, &records, &ctx.local_id, now);
    drop(st);
    let mut v = serde_json::to_value(&list).unwrap_or_else(|_| json!({}));
    if let Some(o) = v.as_object_mut() {
        o.insert("ok".into(), json!(true));
    }
    Response::json(v)
}

fn handle_copies(req: &Request) -> Response {
    let key = query_param(&req.query, "project").unwrap_or_default();
    let d = discover::run();
    let local = files::local_pc_id();
    let maps = files::load_all();
    let mut inv = copies::inventory(&d.projects, &maps, &local);
    let k = key.trim();
    if !k.is_empty() {
        let norm = |s: &str| {
            s.replace('\\', "/")
                .trim_end_matches('/')
                .to_ascii_lowercase()
        };
        let nk = norm(k);
        inv.retain(|p| {
            p.name.to_ascii_lowercase() == nk
                || (!p.project_id.is_empty() && p.project_id.to_ascii_lowercase() == nk)
                || norm(&p.path) == nk
        });
    }
    Response::json(json!({
        "ok": true,
        "local_pc": local,
        "projects": inv,
        "warnings": d.warnings,
    }))
}

fn handle_live_copy_get(req: &Request) -> Response {
    let key = query_param(&req.query, "project").unwrap_or_default();
    let key = key.trim();
    let now = store::now();
    let records = crate::live_copy::load_all();
    if key.is_empty() {
        let rows: Vec<Value> = records
            .iter()
            .map(|r| crate::live_copy::record_json(r, now))
            .collect();
        return Response::json(json!({
            "ok": true,
            "now": now,
            "records": rows,
        }));
    }
    match crate::live_copy::find_record(&records, key) {
        Some(rec) => Response::json(json!({
            "ok": true,
            "now": now,
            "record": crate::live_copy::record_json(rec, now),
        })),
        None => Response::err(404, &format!("no live copy record for {}", key)),
    }
}

fn live_copy_error_status(err: &str) -> u16 {
    if err.contains("project not found") {
        404
    } else if err.contains("locked by")
        || err.contains("Only the home copy is writable")
        || err.contains("Cannot move the live copy")
        || err.contains("Cannot move home here")
    {
        409
    } else {
        400
    }
}

fn handle_live_copy_post(req: &Request, ctx: &Ctx) -> Response {
    let v = match json_body(&req.body) {
        Ok(v) => v,
        Err(e) => return Response::err(400, &e),
    };
    let action = v
        .get("action")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    if action.is_empty() {
        return Response::err(400, "action is required: create, open, home, move-home, add-copy, lock, release, synced or writable");
    }
    let key = v.get("project").and_then(Value::as_str).unwrap_or("").trim();
    if key.is_empty() {
        return Response::err(400, "project is required");
    }
    let d = discover::run();
    let p = match find_policy_project(&d.projects, key) {
        Ok(p) => p,
        Err(e) => return Response::err(404, &e),
    };
    let now = store::now();
    let dir = crate::live_copy::records_dir();
    let records = crate::live_copy::load_all_at(&dir);
    let pid = p.id.clone().unwrap_or_default();
    let mut rec = match crate::live_copy::find_record_for(&records, &pid, &p.name, &p.path) {
        Some(r) => r.clone(),
        None => {
            let local = if d.pc.name.trim().is_empty() {
                files::local_pc_id()
            } else {
                d.pc.name.clone()
            };
            let home_pc = if p.home_pc.trim().is_empty() {
                local
            } else {
                p.home_pc.clone()
            };
            match crate::live_copy::create_or_load_at(&dir, &pid, &p.name, &home_pc, &p.path, now) {
                Ok(r) => r,
                Err(e) => return Response::err(500, &e),
            }
        }
    };

    let text_field = |name: &str| -> Option<String> {
        v.get(name)
            .and_then(Value::as_str)
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
    };

    if action == "open" {
        let pc = text_field("pc").unwrap_or_else(|| rec.home_pc.clone());
        let path = text_field("path").unwrap_or_else(|| rec.home_path.clone());
        let actor = text_field("holder").unwrap_or_default();
        let read_only = v.get("read_only").and_then(Value::as_bool).unwrap_or(false);
        let decision = crate::copy_archive::open_copy(&rec, &pc, &path, &actor, read_only, now);
        let allowed = decision.allowed;
        let read_only_out = decision.read_only;
        let message = decision.message.clone();
        let mut resp = Response::json(json!({
            "ok": allowed,
            "action": action,
            "allowed": allowed,
            "read_only": read_only_out,
            "open": decision,
            "message": message,
            "now": now,
            "record": crate::live_copy::record_json(&rec, now),
        }));
        if !allowed {
            resp.status = 409;
        }
        return resp;
    }

    let message = match action.as_str() {
        "create" => format!("live copy record ready for {}", rec.project),
        "move-home" | "move_home" | "move-home-here" => {
            let (Some(pc), Some(path)) = (text_field("pc"), text_field("path")) else {
                return Response::err(400, "pc and path are required to move home here");
            };
            match crate::copy_archive::move_home_here_at(&dir, &mut rec, &pc, &path, now) {
                Ok(out) => out.message,
                Err(e) => return Response::err(live_copy_error_status(&e), &e),
            }
        }
        "home" => {
            let pc = text_field("pc").unwrap_or_else(|| rec.home_pc.clone());
            let path = text_field("path").or_else(|| {
                if pc.eq_ignore_ascii_case(&rec.home_pc) && !rec.home_path.is_empty() {
                    Some(rec.home_path.clone())
                } else {
                    rec.copies
                        .iter()
                        .find(|c| c.pc.eq_ignore_ascii_case(&pc) && !c.path.is_empty())
                        .map(|c| c.path.clone())
                }
            });
            let Some(path) = path else {
                return Response::err(400, &format!("no known path for {} on {}; pass path", rec.project, pc));
            };
            if let Err(e) = crate::live_copy::set_home_at(&dir, &mut rec, &pc, &path, now) {
                return Response::err(live_copy_error_status(&e), &e);
            }
            format!("home copy of {} set to {} ({})", rec.project, rec.home_pc, rec.home_path)
        }
        "add-copy" => {
            let (Some(pc), Some(path)) = (text_field("pc"), text_field("path")) else {
                return Response::err(400, "pc and path are required");
            };
            if let Err(e) = crate::live_copy::add_copy_at(&dir, &mut rec, &pc, &path, now) {
                return Response::err(live_copy_error_status(&e), &e);
            }
            format!("recorded {} copy of {} at {}", pc, rec.project, path)
        }
        "lock" => {
            let Some(holder) = text_field("holder") else {
                return Response::err(400, "holder is required");
            };
            let pc = text_field("pc").unwrap_or_else(|| rec.home_pc.clone());
            let kind = text_field("kind").unwrap_or_else(|| "writer".to_string());
            let ttl = v.get("ttl").and_then(Value::as_u64).unwrap_or(0);
            match crate::live_copy::acquire_lock_at(&dir, &mut rec, &holder, &kind, &pc, now, ttl) {
                Ok(lock) => format!(
                    "{} now holds the writer lock on {} until {} ({})",
                    lock.holder, rec.project, lock.expires_at, lock.kind
                ),
                Err(e) => return Response::err(live_copy_error_status(&e), &e),
            }
        }
        "release" => {
            let Some(holder) = text_field("holder") else {
                return Response::err(400, "holder is required");
            };
            match crate::live_copy::release_lock_at(&dir, &mut rec, &holder, now) {
                Ok(true) => format!("{} released the writer lock on {}", holder, rec.project),
                Ok(false) => format!("no active writer lock on {}", rec.project),
                Err(e) => return Response::err(live_copy_error_status(&e), &e),
            }
        }
        "synced" => {
            let at = v.get("at").and_then(Value::as_u64).unwrap_or(now);
            if let Err(e) = crate::live_copy::mark_synced_at(&dir, &mut rec, at, now) {
                return Response::err(live_copy_error_status(&e), &e);
            }
            format!("{} last synced at {}", rec.project, at)
        }
        "writable" | "check" | "open" => {
            let pc = text_field("pc").unwrap_or_else(|| rec.home_pc.clone());
            let path = text_field("path").unwrap_or_else(|| rec.home_path.clone());
            let actor = text_field("holder").unwrap_or_default();
            let local_name = if d.pc.name.trim().is_empty() {
                ctx.local_name.clone()
            } else {
                d.pc.name.clone()
            };
            let local_id = files::local_pc_id();
            let home_online = {
                match ctx.state.lock() {
                    Ok(st) => crate::copy_guard::pc_is_online(
                        &rec.home_pc,
                        &st,
                        &local_name,
                        &local_id,
                        now,
                    ),
                    Err(_) => crate::live_copy::same_pc(&rec.home_pc, &local_name)
                        || crate::live_copy::same_pc(&rec.home_pc, &local_id),
                }
            };
            if action == "open" {
                let open = crate::copy_guard::check_open(
                    &rec, &pc, &path, &actor, now, home_online,
                );
                return Response::json(json!({
                    "ok": true,
                    "action": action,
                    "message": open.guard.message,
                    "open": open,
                    "guard": open.guard,
                    "now": now,
                    "record": crate::live_copy::record_json(&rec, now),
                }));
            }
            let guard = crate::copy_guard::check_write(
                &rec, &pc, &path, &actor, now, home_online,
            );
            if !guard.allowed {
                return Response::err(409, &copy_guard_error_text(&guard));
            }
            format!("{} ({}) is writable", rec.project, path)
        }
        _ => {
            return Response::err(
                400,
                "unknown action: use create, open, home, move-home, add-copy, lock, release, synced or writable",
            )
        }
    };

    Response::json(json!({
        "ok": true,
        "action": action,
        "message": message,
        "now": now,
        "record": crate::live_copy::record_json(&rec, now),
    }))
}

fn copy_guard_error_text(g: &crate::copy_guard::GuardCheck) -> String {
    let mut s = g.message.clone();
    for (i, o) in g.options.iter().enumerate() {
        s.push_str(&format!("\n{}. {}", i + 1, o));
    }
    s
}

fn copy_guard_blocked_response(g: crate::copy_guard::GuardCheck, status: u16) -> Response {
    let body = json!({
        "ok": false,
        "error": copy_guard_error_text(&g),
        "guard": g,
    });
    Response::bytes(
        status,
        "application/json; charset=utf-8",
        serde_json::to_vec(&body).unwrap_or_default(),
    )
}

fn copy_transfer_guard(
    ctx: &Ctx,
    project: &str,
    path: &str,
    actor: &str,
    now: u64,
) -> crate::copy_guard::GuardCheck {
    let records = crate::live_copy::load_all();
    let rec = crate::live_copy::find_record_for(&records, "", project, path);
    let home_online = match rec {
        Some(r) => match ctx.state.lock() {
            Ok(st) => crate::copy_guard::pc_is_online(
                &r.home_pc,
                &st,
                &ctx.local_name,
                &ctx.local_id,
                now,
            ),
            Err(_) => false,
        },
        None => true,
    };
    crate::copy_guard::check_transfer(rec, actor, now, home_online)
}

fn handle_copy_guard(ctx: &Ctx, req: &Request) -> Response {
    let key = query_param(&req.query, "project").unwrap_or_default();
    let key = key.trim();
    if key.is_empty() {
        return Response::err(400, "project is required");
    }
    let action = query_param(&req.query, "action")
        .unwrap_or_else(|| "write".into())
        .trim()
        .to_ascii_lowercase();
    let holder = query_param(&req.query, "holder").unwrap_or_default();
    let now = store::now();
    let d = discover::run();
    let p = match find_policy_project(&d.projects, key) {
        Ok(p) => p,
        Err(e) => return Response::err(404, &e),
    };
    let local_id = files::local_pc_id();
    let local_name = if !ctx.local_name.trim().is_empty() {
        ctx.local_name.clone()
    } else if !d.pc.name.trim().is_empty() {
        d.pc.name.clone()
    } else {
        local_id.clone()
    };
    let records = crate::live_copy::load_all();
    let pid = p.id.clone().unwrap_or_default();
    let rec = match crate::live_copy::find_record_for(&records, &pid, &p.name, &p.path) {
        Some(r) => r.clone(),
        None => {
            let home_pc = if p.home_pc.trim().is_empty() {
                local_name.clone()
            } else {
                p.home_pc.clone()
            };
            crate::live_copy::new_record(&pid, &p.name, &home_pc, &p.path, now)
        }
    };
    let home_online = match ctx.state.lock() {
        Ok(st) => crate::copy_guard::pc_is_online(
            &rec.home_pc,
            &st,
            &local_name,
            &local_id,
            now,
        ),
        Err(_) => crate::live_copy::same_pc(&rec.home_pc, &local_name)
            || crate::live_copy::same_pc(&rec.home_pc, &local_id),
    };
    let pc = query_param(&req.query, "pc")
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| rec.home_pc.clone());
    let path = query_param(&req.query, "path")
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| {
            if crate::live_copy::same_pc(&pc, &rec.home_pc) {
                rec.home_path.clone()
            } else {
                rec.copies
                    .iter()
                    .find(|c| crate::live_copy::same_pc(&c.pc, &pc) && !c.path.is_empty())
                    .map(|c| c.path.clone())
                    .unwrap_or_else(|| rec.home_path.clone())
            }
        });
    match action.as_str() {
        "open" => {
            let open = crate::copy_guard::check_open(&rec, &pc, &path, &holder, now, home_online);
            Response::json(json!({
                "ok": true,
                "action": "open",
                "message": open.guard.message,
                "open": open,
                "guard": open.guard,
                "now": now,
                "record": crate::live_copy::record_json(&rec, now),
            }))
        }
        "transfer" => {
            let g = crate::copy_guard::check_transfer(Some(&rec), &holder, now, home_online);
            if g.allowed {
                Response::json(json!({"ok": true, "action": "transfer", "allowed": true, "message": g.message, "guard": g}))
            } else {
                copy_guard_blocked_response(g, 409)
            }
        }
        "write" | "writable" => {
            let g = crate::copy_guard::check_write(&rec, &pc, &path, &holder, now, home_online);
            if g.allowed {
                Response::json(json!({"ok": true, "action": "write", "allowed": true, "message": g.message, "guard": g}))
            } else {
                copy_guard_blocked_response(g, 409)
            }
        }
        other => Response::err(
            400,
            &format!("unknown guard action: {} (use open, write or transfer)", other),
        ),
    }
}

fn local_edit_error_status(err: &str) -> u16 {
    if err.contains("not found") || err.contains("project not found") {
        404
    } else if err.contains("already checked out")
        || err.contains("locked by")
        || err.contains("offline")
        || err.contains("differs from the home copy")
        || err.contains("held by")
        || err.contains("no longer active")
        || err.contains("changed since checkout")
        || err.contains("Home copy changed")
        || err.contains("Sync back before run")
    {
        409
    } else {
        400
    }
}

fn handle_local_edit_get(req: &Request) -> Response {
    let key = query_param(&req.query, "project").unwrap_or_default();
    let key = key.trim();
    if key.is_empty() {
        return Response::err(400, "project is required");
    }
    let d = discover::run();
    let p = match find_policy_project(&d.projects, key) {
        Ok(p) => p,
        Err(e) => return Response::err(404, &e),
    };
    let pid = p.id.clone().unwrap_or_default();
    let edit_dir = crate::local_edit::edits_dir();
    match crate::local_edit::load_at(&edit_dir, &pid, &p.name) {
        Ok(Some(rec)) => {
            let j = crate::local_edit::record_json(&rec);
            let run_allowed = j["run_allowed"].clone();
            Response::json(json!({
                "ok": true,
                "run_allowed": run_allowed,
                "record": j,
            }))
        }
        Ok(None) => Response::json(json!({
            "ok": true,
            "run_allowed": true,
            "record": Value::Null,
            "message": format!("No local edit checkout for {}; run is allowed.", p.name),
        })),
        Err(e) => Response::err(500, &e),
    }
}

fn handle_local_edit_post(req: &Request, ctx: &Ctx) -> Response {
    let v = match json_body(&req.body) {
        Ok(v) => v,
        Err(e) => return Response::err(400, &e),
    };
    let action = v
        .get("action")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    if action.is_empty() {
        return Response::err(
            400,
            "action is required: status, checkout, sync, cancel or run-check",
        );
    }
    let key = v.get("project").and_then(Value::as_str).unwrap_or("").trim();
    if key.is_empty() {
        return Response::err(400, "project is required");
    }
    let d = discover::run();
    let p = match find_policy_project(&d.projects, key) {
        Ok(p) => p,
        Err(e) => return Response::err(404, &e),
    };
    let text = |name: &str| -> String {
        v.get(name)
            .and_then(Value::as_str)
            .map(|s| s.trim().to_string())
            .unwrap_or_default()
    };
    let now = store::now();
    let edit_dir = crate::local_edit::edits_dir();
    let live_dir = crate::live_copy::records_dir();
    let pid = p.id.clone().unwrap_or_default();
    let local_id = files::local_pc_id();
    let local_name = if !ctx.local_name.trim().is_empty() {
        ctx.local_name.clone()
    } else if !d.pc.name.trim().is_empty() {
        d.pc.name.clone()
    } else {
        local_id.clone()
    };
    let records = crate::live_copy::load_all_at(&live_dir);
    let mut live_record = match crate::live_copy::find_record_for(&records, &pid, &p.name, &p.path) {
        Some(r) => r.clone(),
        None => {
            let home_pc = if p.home_pc.trim().is_empty() {
                local_name.clone()
            } else {
                p.home_pc.clone()
            };
            crate::live_copy::new_record(&pid, &p.name, &home_pc, &p.path, now)
        }
    };

    match action.as_str() {
        "status" | "show" => match crate::local_edit::load_at(&edit_dir, &pid, &p.name) {
            Ok(Some(rec)) => {
                let j = crate::local_edit::record_json(&rec);
                let run_allowed = j["run_allowed"].clone();
                Response::json(json!({
                    "ok": true,
                    "action": "status",
                    "run_allowed": run_allowed,
                    "record": j,
                }))
            }
            Ok(None) => Response::json(json!({
                "ok": true,
                "action": "status",
                "run_allowed": true,
                "record": Value::Null,
                "message": format!("No local edit checkout for {}; run is allowed.", p.name),
            })),
            Err(e) => Response::err(500, &e),
        },
        "checkout" => {
            let holder = text("holder");
            let checkout_pc = text("checkout_pc");
            let checkout_path = text("checkout_path");
            if holder.is_empty() || checkout_pc.is_empty() || checkout_path.is_empty() {
                return Response::err(400, "holder, checkout_pc and checkout_path are required");
            }
            let ttl = v.get("ttl").and_then(Value::as_u64).unwrap_or(0);
            let home_online = match ctx.state.lock() {
                Ok(st) => crate::copy_guard::pc_is_online(
                    &live_record.home_pc,
                    &st,
                    &local_name,
                    &local_id,
                    now,
                ),
                Err(_) => {
                    crate::live_copy::same_pc(&live_record.home_pc, &local_name)
                        || crate::live_copy::same_pc(&live_record.home_pc, &local_id)
                }
            };
            match crate::local_edit::checkout_at(
                &edit_dir,
                &live_dir,
                &mut live_record,
                &holder,
                &checkout_pc,
                &checkout_path,
                now,
                ttl,
                home_online,
            ) {
                Ok(rec) => {
                    let j = crate::local_edit::record_json(&rec);
                    Response::json(json!({
                        "ok": true,
                        "action": "checkout",
                        "run_allowed": false,
                        "record": j,
                    }))
                }
                Err(e) => Response::err(local_edit_error_status(&e), &e),
            }
        }
        "sync" => {
            let holder = text("holder");
            if holder.is_empty() {
                return Response::err(400, "holder is required");
            }
            match crate::local_edit::sync_at(&edit_dir, &live_dir, &mut live_record, &holder, now) {
                Ok(out) => {
                    let record_json = crate::local_edit::record_json(&out.record);
                    Response::json(json!({
                        "ok": true,
                        "action": "sync",
                        "run_allowed": true,
                        "outcome": out,
                        "record": record_json,
                    }))
                }
                Err(e) => Response::err(local_edit_error_status(&e), &e),
            }
        }
        "cancel" => {
            let holder = text("holder");
            if holder.is_empty() {
                return Response::err(400, "holder is required");
            }
            match crate::local_edit::cancel_at(&edit_dir, &live_dir, &mut live_record, &holder, now) {
                Ok(rec) => Response::json(json!({
                    "ok": true,
                    "action": "cancel",
                    "run_allowed": true,
                    "record": crate::local_edit::record_json(&rec),
                })),
                Err(e) => Response::err(local_edit_error_status(&e), &e),
            }
        }
        "run-check" | "runcheck" => match crate::local_edit::check_run_at(&edit_dir, &pid, &p.name) {
            Ok(()) => Response::json(json!({
                "ok": true,
                "action": "run-check",
                "run_allowed": true,
            })),
            Err(e) => Response::err(409, &e),
        },
        other => Response::err(
            400,
            &format!("unknown local edit action: {} (use status, checkout, sync, cancel or run-check)", other),
        ),
    }
}

fn handle_transfer_plan(ctx: &Ctx, req: &Request) -> Response {
    let key = query_param(&req.query, "project").unwrap_or_default();
    let key = key.trim();
    if key.is_empty() {
        return Response::err(400, "project is required");
    }
    let from = query_param(&req.query, "from");
    let to = query_param(&req.query, "to");
    let mode = query_param(&req.query, "mode").unwrap_or_else(|| "copy".into());
    let d = discover::run();
    let local_id = files::local_pc_id();
    let local_name = ctx.local_name.clone();
    let state = ctx
        .state
        .lock()
        .ok()
        .map(|g| g.clone())
        .unwrap_or_else(|| jobs::load_state(&local_name));
    match transfer_plan::plan_from_discovery(
        &d,
        &state,
        &local_name,
        &local_id,
        key,
        from.as_deref(),
        to.as_deref(),
        &mode,
    ) {
        Ok(plan) => Response::json(json!({"ok": true, "plan": plan})),
        Err(e) => Response::err(404, &e),
    }
}

fn transfer_source_list_json() -> Result<Value, String> {
    let records = transfer_source::load_all()?;
    let rows: Vec<Value> = records.iter().map(transfer_source::record_json).collect();
    Ok(json!({
        "ok": true,
        "records": rows,
        "modes": [
            transfer_source::explain_mode("move"),
            transfer_source::explain_mode("copy")
        ],
        "protected_excludes": transfer_source::protected_excludes(),
    }))
}

fn handle_transfer_source_get() -> Response {
    match transfer_source_list_json() {
        Ok(v) => Response::json(v),
        Err(e) => Response::err(500, &e),
    }
}

fn handle_transfer_source_post(req: &Request) -> Response {
    let v = match json_body(&req.body) {
        Ok(v) => v,
        Err(e) => return Response::err(400, &e),
    };
    let action = v
        .get("action")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    let text = |name: &str| -> String {
        v.get(name)
            .and_then(Value::as_str)
            .map(|s| s.trim().to_string())
            .unwrap_or_default()
    };
    match action.as_str() {
        "list" => match transfer_source_list_json() {
            Ok(out) => Response::json(out),
            Err(e) => Response::err(500, &e),
        },
        "explain" => {
            let mode = if text("mode").is_empty() {
                "move".to_string()
            } else {
                text("mode")
            };
            Response::json(json!({
                "ok": true,
                "explanation": transfer_source::explain_mode(&mode),
            }))
        }
        "keep" => {
            let project = text("project");
            let source = text("source");
            let target = text("target");
            if project.is_empty() || source.is_empty() || target.is_empty() {
                return Response::err(400, "project, source and target are required");
            }
            let mode = if text("mode").is_empty() {
                "copy".to_string()
            } else {
                text("mode")
            };
            let method = if text("method").is_empty() {
                "local-transfer".to_string()
            } else {
                text("method")
            };
            let report = transfer_verify::verify(
                std::path::Path::new(&source),
                std::path::Path::new(&target),
                &project,
            );
            let now = store::now();
            match transfer_source::record_verified(
                &project,
                &text("from_pc"),
                &text("to_pc"),
                std::path::Path::new(&source),
                std::path::Path::new(&target),
                &mode,
                &method,
                &report,
                now,
            ) {
                Ok(rec) => Response::json(json!({
                    "ok": true,
                    "record": transfer_source::record_json(&rec),
                    "report": report,
                    "message": rec.kept_note,
                })),
                Err(e) => {
                    let mut resp = Response::json(json!({
                        "ok": false,
                        "error": e,
                        "report": report,
                    }));
                    resp.status = 409;
                    resp
                }
            }
        }
        "delete-source" => {
            let id = text("id");
            if id.is_empty() {
                return Response::err(400, "id is required");
            }
            let confirmed = v
                .get("confirm_source_delete")
                .and_then(Value::as_bool)
                .or_else(|| v.get("human_confirmed").and_then(Value::as_bool))
                .or_else(|| v.get("confirm").and_then(Value::as_bool))
                .unwrap_or(false);
            let now = store::now();
            match transfer_source::delete_source_after_approval(&id, confirmed, now) {
                Ok(rep) => {
                    audit::log(
                        AuditKind::Delete,
                        "panel",
                        AuditResult::Ok,
                        &format!("transfer {} source files deleted: {}", rep.id, rep.deleted_files),
                    );
                    Response::json(json!({"ok": true, "report": rep, "message": rep.message}))
                }
                Err(e) => {
                    let status = if e.contains("not found") {
                        404
                    } else if e.contains("explicit yes") {
                        400
                    } else {
                        409
                    };
                    Response::err(status, &e)
                }
            }
        }
        "rollback" => {
            let id = text("id");
            if id.is_empty() {
                return Response::err(400, "id is required");
            }
            let now = store::now();
            match transfer_source::rollback(&id, now) {
                Ok(rep) => Response::json(json!({"ok": true, "report": rep, "message": rep.message})),
                Err(e) => {
                    let status = if e.contains("not found") { 404 } else { 409 };
                    Response::err(status, &e)
                }
            }
        }
        _ => Response::err(
            400,
            "unknown action: use list, explain, keep, delete-source or rollback",
        ),
    }
}

fn handle_transfer_speed() -> Response {
    let status = transfer_speed::load_status();
    Response::json(json!({"ok": true, "speed": status}))
}

fn handle_where(ctx: &Ctx) -> Response {
    let d = discover::run();
    let now = store::now();
    let base = {
        let guard = ctx.state.lock().ok();
        where_engine::candidates(&d, guard.as_ref().map(|g| &**g), now)
    };
    let projects: Vec<Value> = d
        .projects
        .iter()
        .map(|p| {
            let mut cands = base.clone();
            where_engine::apply_project(&mut cands, p);
            let mut suggestions = serde_json::Map::new();
            for action in needs::ACTIONS {
                let decision = where_engine::suggest(p, action, &cands);
                if let Ok(v) = serde_json::to_value(decision) {
                    suggestions.insert(action.to_string(), v);
                }
            }
            json!({
                "name": p.name,
                "path": p.path,
                "id": p.id,
                "home_pc": p.home_pc,
                "policy": p.policy,
                "needs": p.needs,
                "suggestions": suggestions,
            })
        })
        .collect();
    Response::json(json!({
        "ok": true,
        "projects": projects,
        "candidates": base,
        "warnings": d.warnings,
    }))
}

fn handle_route(ctx: &Ctx, req: &Request) -> Response {
    let task_key = query_param(&req.query, "task").unwrap_or_default();
    let project_key = query_param(&req.query, "project").unwrap_or_default();
    if task_key.trim().is_empty() && project_key.trim().is_empty() {
        return Response::err(400, "task or project is required");
    }
    let d = discover::run();
    let tstore = tasks::load_store();
    let guard = ctx.state.lock().ok();
    let st_ref = guard.as_ref().map(|g| &**g);
    let route = if !task_key.trim().is_empty() {
        match tasks::find_task(&tstore, &task_key) {
            Some(t) => match router::route_task(&d, st_ref, &tstore.tasks, t) {
                Ok(r) => r,
                Err(e) => return Response::err(400, &e),
            },
            None => return Response::err(404, &format!("no such task: {}", task_key)),
        }
    } else {
        let p = match tasks::resolve_project(&d, &project_key) {
            Ok(p) => p,
            Err(e) => return Response::err(400, &e),
        };
        let account = query_param(&req.query, "account").unwrap_or_default();
        let action = query_param(&req.query, "action").unwrap_or_else(|| "start".to_string());
        let action = match router::check_action(&action) {
            Ok(a) => a,
            Err(e) => return Response::err(400, &e),
        };
        router::route_project(&d, st_ref, &tstore.tasks, &p, &account, &action, None)
    };
    Response::json(json!({"ok": true, "route": route}))
}

fn handle_waiting(ctx: &Ctx) -> Response {
    let d = discover::run();
    let now = store::now();
    let list = {
        let guard = ctx.state.lock().ok();
        let st_ref = guard.as_ref().map(|g| &**g);
        waiting_list::build_for(&d, st_ref, now)
    };
    Response::json(json!({"ok": true, "waiting": list}))
}

fn handle_task_list() -> Response {
    let list = tasks::load_all();
    Response::json(json!({"ok": true, "count": list.len(), "tasks": list}))
}

fn handle_task_create(req: &Request, ctx: &Ctx) -> Response {
    let v = match json_body(&req.body) {
        Ok(v) => v,
        Err(e) => return Response::err(400, &e),
    };
    if let Err(e) = tasks::check_task_json(&v) {
        return Response::err(400, &e);
    }
    let project_key = v
        .get("project")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    if project_key.is_empty() {
        return Response::err(400, "project is required");
    }
    let input = tasks::CreateInput {
        project: project_key.clone(),
        account: v.get("account").and_then(Value::as_str).unwrap_or("").to_string(),
        action: v
            .get("action")
            .and_then(Value::as_str)
            .unwrap_or("start")
            .to_string(),
        note: v.get("note").and_then(Value::as_str).unwrap_or("").to_string(),
    };
    let d = discover::run();
    let now = store::now();
    let p = match tasks::resolve_project(&d, &project_key) {
        Ok(p) => p,
        Err(e) => return Response::err(400, &e),
    };
    let mut tstore = tasks::load_store();
    let route = {
        let guard = ctx.state.lock().ok();
        let st_ref = guard.as_ref().map(|g| &**g);
        router::route_project(&d, st_ref, &tstore.tasks, &p, &input.account, &input.action, None)
    };
    let decision = route.to_decision();
    let task = match tasks::add_routed_task(&mut tstore, &input, &p, &route, now) {
        Ok(t) => t,
        Err(e) => return Response::err(400, &e),
    };
    if let Err(e) = tasks::save_store(&tstore) {
        return Response::err(500, &e);
    }
    Response::json(json!({
        "ok": true,
        "message": format!("{} created", task.id),
        "task": task,
        "where": decision,
        "route": route
    }))
}

fn handle_task_start(req: &Request, ctx: &Ctx) -> Response {
    let v = match json_body(&req.body) {
        Ok(v) => v,
        Err(e) => return Response::err(400, &e),
    };
    if v.get("confirm_human").and_then(Value::as_bool) != Some(true) {
        return Response::err(400, "Tasks must be started by a human. Confirm in the panel first.");
    }
    let id = v
        .get("id")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    if id.is_empty() {
        return Response::err(400, "id is required");
    }
    let pc_key = v
        .get("pc")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from);
    let job = v
        .get("job")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from);
    let d = discover::run();
    let now = store::now();
    let guard = ctx.state.lock().ok();
    let st_ref = guard.as_ref().map(|g| &**g);
    let cands = where_engine::candidates(&d, st_ref, now);
    let mut tstore = tasks::load_store();
    let existing = match tasks::find_task(&tstore, &id) {
        Some(t) => t.clone(),
        None => return Response::err(404, &format!("no such task: {}", id)),
    };
    let route_opt = router::route_task(&d, st_ref, &tstore.tasks, &existing).ok();
    let chosen = match &pc_key {
        Some(key) => match tasks::match_pc(&cands, key) {
            Some(v) => {
                if let Some(rt) = &route_opt {
                    match rt.candidates.iter().find(|c| c.pc.eq_ignore_ascii_case(&v.0)) {
                        Some(r) if r.ok => {}
                        Some(r) => {
                            return Response::err(
                                400,
                                &format!(
                                    "PC {} cannot run task {}: {}",
                                    key,
                                    existing.id,
                                    r.missing.join(", ")
                                ),
                            );
                        }
                        None => {
                            return Response::err(
                                400,
                                &format!("PC {} is not a candidate for task {}", key, existing.id),
                            );
                        }
                    }
                }
                Some(v)
            }
            None => {
                let known: Vec<String> = cands.iter().map(|c| c.pc.clone()).collect();
                return Response::err(
                    400,
                    &format!("unknown PC: {} (known PCs: {})", key, known.join(", ")),
                );
            }
        },
        None => match &route_opt {
            Some(rt) => match &rt.choice {
                Some(pc) => Some((
                    pc.clone(),
                    rt.pc_name
                        .clone()
                        .filter(|n| !n.trim().is_empty())
                        .unwrap_or_else(|| pc.clone()),
                )),
                None => {
                    if let Some(w) = &rt.waiting {
                        return Response::err(409, &format!("task {} waits: {}", existing.id, w.reason));
                    }
                    return Response::err(
                        400,
                        &format!("no PC can run task {}: {}", existing.id, rt.missing.join(", ")),
                    );
                }
            },
            None => None,
        },
    };
    if let Some(j) = &job {
        let ok = st_ref.map(|st| tasks::job_exists(st, j)).unwrap_or(false);
        if !ok {
            return Response::err(400, &format!("no such job: {} (queue a job first)", j));
        }
    }
    drop(guard);
    let log_link = job
        .as_ref()
        .map(|j| format!("panel Work tab · job {}", j.to_ascii_uppercase()));
    let task = match tasks::start_task(&mut tstore, &id, true, chosen, job, log_link, now) {
        Ok(t) => t,
        Err(e) => return Response::err(400, &e),
    };
    if let Err(e) = tasks::save_store(&tstore) {
        return Response::err(500, &e);
    }
    Response::json(json!({
        "ok": true,
        "message": format!("{} started by human", task.id),
        "task": task
    }))
}

fn handle_task_cancel(req: &Request) -> Response {
    let v = match json_body(&req.body) {
        Ok(v) => v,
        Err(e) => return Response::err(400, &e),
    };
    let id = v
        .get("id")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    if id.is_empty() {
        return Response::err(400, "id is required");
    }
    let mut tstore = tasks::load_store();
    let task = match tasks::cancel_task(&mut tstore, &id, store::now()) {
        Ok(t) => t,
        Err(e) => return Response::err(400, &e),
    };
    if let Err(e) = tasks::save_store(&tstore) {
        return Response::err(500, &e);
    }
    Response::json(json!({
        "ok": true,
        "message": format!("{} cancelled", task.id),
        "task": task
    }))
}

fn norm_policy_key(s: &str) -> String {
    s.replace('\\', "/")
        .trim_end_matches('/')
        .to_ascii_lowercase()
}

/// Find one discovered project by path, project id or unique name.
fn find_policy_project<'a>(
    projects: &'a [discover::ProjectInfo],
    key: &str,
) -> Result<&'a discover::ProjectInfo, String> {
    let k = key.trim();
    if k.is_empty() {
        return Err("project is required".to_string());
    }
    let nk = norm_policy_key(k);
    if let Some(p) = projects.iter().find(|p| norm_policy_key(&p.path) == nk) {
        return Ok(p);
    }
    if let Some(p) = projects
        .iter()
        .find(|p| p.id.as_deref().map(|id| id.eq_ignore_ascii_case(k)).unwrap_or(false))
    {
        return Ok(p);
    }
    let by_name: Vec<&discover::ProjectInfo> = projects
        .iter()
        .filter(|p| p.name.eq_ignore_ascii_case(k))
        .collect();
    match by_name.len() {
        1 => Ok(by_name[0]),
        0 => Err(format!(
            "project not found: {} (run fbx discover or refresh the panel)",
            k
        )),
        n => Err(format!(
            "project name {} matches {} projects; use the full path or project id",
            k, n
        )),
    }
}

fn handle_policy_get(req: &Request) -> Response {
    let key = query_param(&req.query, "project").unwrap_or_default();
    let d = discover::run();
    let p = match find_policy_project(&d.projects, &key) {
        Ok(p) => p,
        Err(e) => {
            let status = if key.trim().is_empty() { 400 } else { 404 };
            return Response::err(status, &e);
        }
    };
    let file = match crate::policy::load(&p.path) {
        Ok(v) => v,
        Err(e) => return Response::err(400, &e),
    };
    let effective = crate::policy::effective(
        file.as_ref(),
        p.account_id.as_deref(),
        p.api_host.as_deref(),
    );
    let mut account_ids: Vec<(String, Vec<String>)> = d
        .accounts
        .iter()
        .map(|a| (a.id.clone(), a.profiles.clone()))
        .collect();
    let mut extra: Vec<String> = Vec::new();
    if let Some(aid) = p.account_id.as_deref() {
        extra.push(aid.to_string());
    }
    for a in &effective.allowed_accounts {
        extra.push(a.clone());
    }
    for a in &p.allowed_accounts {
        extra.push(a.clone());
    }
    for aid in extra {
        let t = aid.trim();
        if !t.is_empty() && !account_ids.iter().any(|(id, _)| id == t) {
            account_ids.push((t.to_string(), Vec::new()));
        }
    }
    let accounts: Vec<Value> = account_ids
        .iter()
        .map(|(id, profiles)| {
            let short: String = id.chars().take(8).collect();
            json!({
                "id": id,
                "short": short,
                "profiles": profiles,
            })
        })
        .collect();
    Response::json(json!({
        "ok": true,
        "project": {
            "name": p.name,
            "path": p.path,
            "id": p.id,
            "account_id": p.account_id,
            "api_host": p.api_host,
            "policy_file": p.policy_file,
            "policy_error": p.policy_error,
            "allowed_accounts": p.allowed_accounts,
            "exists": p.exists,
            "home_pc": p.home_pc,
        },
        "file": file,
        "effective": effective,
        "policy_path": crate::policy::file_path(&p.path),
        "accounts": accounts,
        "warning": "Saving writes .freebuff/fbx-policy.json for this project and an audit line. A blocked account will not start until this policy allows it."
    }))
}

/// Validate the JSON body for a policy change from the panel dialog.
fn policy_request(v: &Value) -> Result<(String, crate::policy::Kind, Vec<String>), String> {
    let project = v
        .get("project")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    if project.is_empty() {
        return Err("project is required".to_string());
    }
    let raw_kind = v
        .get("policy")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    let kind = crate::policy::parse_kind(raw_kind)?;
    let mut raw_accounts: Vec<String> = Vec::new();
    if let Some(arr) = v.get("allowed_accounts").and_then(Value::as_array) {
        for item in arr {
            if let Some(s) = item.as_str() {
                raw_accounts.push(s.to_string());
            }
        }
    }
    let accounts = crate::policy::parse_accounts(&raw_accounts);
    if kind == crate::policy::Kind::Exclusive && accounts.len() != 1 {
        return Err("exclusive policy needs exactly one account id".to_string());
    }
    Ok((project, kind, accounts))
}

fn handle_policy_set(req: &Request) -> Response {
    let v = match json_body(&req.body) {
        Ok(v) => v,
        Err(e) => return Response::err(400, &e),
    };
    let (key, kind, accounts) = match policy_request(&v) {
        Ok(x) => x,
        Err(e) => return Response::err(400, &e),
    };
    let d = discover::run();
    let p = match find_policy_project(&d.projects, &key) {
        Ok(p) => p,
        Err(e) => return Response::err(404, &e),
    };
    if !p.exists {
        return Response::err(400, "project folder is missing on disk");
    }
    let pol = match crate::policy::set_policy(&p.path, kind, &accounts, "panel") {
        Ok(pol) => pol,
        Err(e) => return Response::err(400, &e),
    };
    Response::json(json!({
        "ok": true,
        "policy": pol,
        "policy_path": crate::policy::file_path(&p.path),
        "message": format!("Saved {} policy for {}; audit line written", pol.policy.as_str(), p.name)
    }))
}

fn handle_migrate(ctx: &Ctx) -> Response {
    let (pcs_total, pcs_online) = match ctx.state.lock() {
        Ok(st) => {
            let now = store::now();
            (st.pcs.len(), st.pcs.iter().filter(|p| p.online(now)).count())
        }
        Err(_) => (0, 0),
    };
    let lan_enabled = lan_base(ctx).is_some();
    let plan = migrate::plan(pcs_total, pcs_online, lan_enabled);
    let mut v = serde_json::to_value(&plan).unwrap_or_else(|_| json!({}));
    if let Some(o) = v.as_object_mut() {
        o.insert("ok".into(), json!(true));
    }
    Response::json(v)
}

static START_ALL_LOCK: Mutex<()> = Mutex::new(());

/// Start every stopped local profile in order under the batch lock.
/// Returns (total profiles, started ids, failed (id, error)).
fn run_start_all_local() -> (usize, Vec<String>, Vec<(String, String)>) {
    let _batch = START_ALL_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let profiles = store::list().unwrap_or_default();
    let total = profiles.len();
    let running_ids: Vec<String> = launch::running().into_iter().map(|(id, _)| id).collect();
    let mut started: Vec<String> = Vec::new();
    let mut failed: Vec<(String, String)> = Vec::new();
    for p in profiles {
        if running_ids.iter().any(|id| id == &p.id) {
            continue;
        }
        match start_profile(&p.id) {
            Ok(_) => started.push(p.id),
            Err(e) => failed.push((p.id, e)),
        }
    }
    (total, started, failed)
}

/// Stop every running local profile. Returns (stopped ids, failed (id, error)).
fn run_stop_all_local() -> (Vec<String>, Vec<(String, String)>) {
    let mut stopped: Vec<String> = Vec::new();
    let mut failed: Vec<(String, String)> = Vec::new();
    for (id, _rs) in launch::running() {
        match launch::stop(&id) {
            Ok(_) => stopped.push(id),
            Err(e) => failed.push((id, e)),
        }
    }
    (stopped, failed)
}

/// One plain message for a local or remote batch action. Failed profiles are
/// named so the result is useful without opening a log.
fn batch_message(verb_past: &str, starting: bool, done: &[String], failed: &[(String, String)]) -> String {
    let empty_msg = if starting {
        "All profiles are already running."
    } else {
        "No profiles are running."
    };
    let mut msg = if done.is_empty() && failed.is_empty() {
        empty_msg.to_string()
    } else if failed.is_empty() {
        format!("{} {} profile(s).", verb_past, done.len())
    } else if done.is_empty() {
        format!(
            "{} profile(s) failed to {}.",
            failed.len(),
            if starting { "start" } else { "stop" }
        )
    } else {
        format!("{} {} profile(s); {} failed.", verb_past, done.len(), failed.len())
    };
    if !failed.is_empty() {
        let parts: Vec<String> = failed
            .iter()
            .take(3)
            .map(|(id, err)| {
                let short: String = err.chars().take(80).collect();
                format!("{} ({})", id, short)
            })
            .collect();
        msg.push_str(&format!(" Failed: {}", parts.join("; ")));
        if failed.len() > 3 {
            msg.push_str(&format!("; +{} more", failed.len() - 3));
        }
    }
    msg
}

fn handle_profiles_start_all(req: &Request, ctx: &Ctx) -> Response {
    let body = json_body(&req.body).unwrap_or_else(|_| json!({}));
    let pc = body.get("pc").and_then(Value::as_str).unwrap_or("").trim();
    if !pc.is_empty() && pc != ctx.local_id {
        return remote_profile_request(ctx, pc, "*", "start-all");
    }
    // Serialize batch starts so two clicks cannot both pass the copy-cap check
    // before the first launch records its process.
    let (total, started, failed) = run_start_all_local();
    if total == 0 {
        return Response::json(json!({
            "ok": true,
            "started": [],
            "failed": [],
            "message": "No profiles yet."
        }));
    }
    let message = batch_message("Opened", true, &started, &failed);
    let failed_json: Vec<Value> = failed
        .iter()
        .map(|(id, error)| json!({"id": id, "error": error}))
        .collect();
    Response::json(json!({
        "ok": true,
        "started": started,
        "failed": failed_json,
        "message": message
    }))
}

fn handle_profiles_stop_all(req: &Request, ctx: &Ctx) -> Response {
    let body = json_body(&req.body).unwrap_or_else(|_| json!({}));
    let pc = body.get("pc").and_then(Value::as_str).unwrap_or("").trim();
    if !pc.is_empty() && pc != ctx.local_id {
        return remote_profile_request(ctx, pc, "*", "stop-all");
    }
    let (stopped, failed) = run_stop_all_local();
    let message = batch_message("Stopped", false, &stopped, &failed);
    audit::log(
        AuditKind::StopAll,
        "panel",
        if failed.is_empty() { AuditResult::Ok } else { AuditResult::Error },
        &format!(
            "stopped {} profile(s), {} failed: {}",
            stopped.len(),
            failed.len(),
            stopped.join(", ")
        ),
    );
    let failed_json: Vec<Value> = failed
        .iter()
        .map(|(id, error)| json!({"id": id, "error": error}))
        .collect();
    Response::json(json!({
        "ok": true,
        "stopped": stopped,
        "failed": failed_json,
        "message": message
    }))
}

fn handle_profile_open(req: &Request) -> Response {
    let v = match json_body(&req.body) {
        Ok(v) => v,
        Err(e) => return Response::err(400, &e),
    };
    let id = v.get("id").and_then(Value::as_str).unwrap_or("");
    let dir = store::dir(id);
    if !dir.is_dir() {
        return Response::err(404, "profile folder not found");
    }
    #[cfg(windows)]
    let r = std::process::Command::new("explorer").arg(&dir).spawn();
    #[cfg(not(windows))]
    let r = std::process::Command::new("xdg-open").arg(&dir).spawn();
    match r {
        Ok(_) => Response::json(json!({"ok": true, "message": format!("opened {}", dir.display())})),
        Err(e) => Response::err(500, &format!("cannot open folder: {}", e)),
    }
}

fn handle_profile_focus(req: &Request, ctx: &Ctx) -> Response {
    let v = match json_body(&req.body) {
        Ok(v) => v,
        Err(e) => return Response::err(400, &e),
    };
    let id = v.get("id").and_then(Value::as_str).unwrap_or("").trim();
    if id.is_empty() {
        return Response::err(400, "id is required");
    }
    let pc = v.get("pc").and_then(Value::as_str).unwrap_or("").trim();
    if !pc.is_empty() && pc != ctx.local_id {
        return remote_profile_request(ctx, pc, id, "focus");
    }
    if !store::dir(id).is_dir() {
        return Response::err(404, "profile folder not found");
    }
    let running = launch::running().into_iter().find(|(pid_id, _)| pid_id == id);
    let Some((_, rs)) = running else {
        return Response::err(409, "That profile is not running. Start it first.");
    };
    if proc::focus(rs.pid) {
        return Response::json(json!({"ok": true, "message": format!("{}: brought its window to the front", id)}));
    }
    if cfg!(windows) {
        Response::err(
            409,
            "No visible window found for that profile yet. Wait for it to finish loading, then try again.",
        )
    } else {
        Response::err(409, "Bringing a window to the front is not available on this PC yet. Use the taskbar.")
    }
}

fn handle_files_scan(req: &Request, ctx: &Ctx) -> Response {
    let v = json_body(&req.body).unwrap_or_else(|_| json!({}));
    let mut roots: Vec<String> = Vec::new();
    if let Some(arr) = v.get("roots").and_then(Value::as_array) {
        for x in arr {
            if let Some(s) = x.as_str() {
                roots.push(s.trim().to_string());
            }
        }
    }
    // This endpoint scans the coordinator PC only. Agents push their own maps
    // through /api/agent/files, so a client cannot label a local scan as another PC.
    let pc_id = ctx.local_id.clone();
    match files::scan_for_pc(&pc_id, &roots) {
        Ok(map) => {
            let files_n = map.files.len();
            let roots_n = map.roots.len();
            if let Err(e) = files::save_pc_map(&pc_id, &map) {
                return Response::err(500, &format!("cannot save map: {}", e));
            }
            Response::json(json!({
                "ok": true,
                "message": format!("scanned {} file(s) in {} folder(s)", files_n, roots_n),
                "files": files_n,
                "roots": roots_n
            }))
        }
        Err(e) => Response::err(400, &e),
    }
}

// ---------------------------------------------------------------------------
// Jobs

fn handle_job_add(req: &Request, ctx: &Ctx) -> Response {
    let v = match json_body(&req.body) {
        Ok(v) => v,
        Err(e) => return Response::err(400, &e),
    };
    if v.get("confirm_human").and_then(Value::as_bool) != Some(true) {
        return Response::err(400, "Jobs must be started by a human. Confirm in the panel first.");
    }
    let command = v.get("command").and_then(Value::as_str).unwrap_or("").trim().to_string();
    if command.is_empty() {
        return Response::err(400, "command is required");
    }
    let mut title = v.get("title").and_then(Value::as_str).unwrap_or("").trim().to_string();
    if title.is_empty() {
        let mut t: String = command.chars().take(48).collect();
        if command.chars().count() > 48 {
            t.push('…');
        }
        title = t;
    }
    let mut target = v.get("target").and_then(Value::as_str).unwrap_or("auto").trim().to_string();
    let mut require: Vec<String> = Vec::new();
    if let Some(arr) = v.get("require").and_then(Value::as_array) {
        for x in arr {
            if let Some(s) = x.as_str() {
                require.extend(jobs::parse_tags(s));
            }
        }
    } else if let Some(s) = v.get("require").and_then(Value::as_str) {
        require.extend(jobs::parse_tags(s));
    }
    let root = v
        .get("root")
        .and_then(Value::as_str)
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let project = v
        .get("project")
        .and_then(Value::as_str)
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let send_files = v.get("send_files").and_then(Value::as_bool).unwrap_or(false);
    let timeout_secs = v.get("timeout_secs").and_then(Value::as_u64);
    if send_files && root.is_none() {
        return Response::err(400, "Send files needs a project folder");
    }
    if let Some(r) = &root {
        let local = Path::new(r).is_dir();
        if send_files && !local {
            return Response::err(
                400,
                "Send files needs the project on this PC. Run the job on the PC that holds it without send files.",
            );
        }
        if !send_files {
            let mut pcs = files::pcs_with_root(r);
            if local && !pcs.iter().any(|p| p == &ctx.local_id) {
                pcs.push(ctx.local_id.clone());
            }
            if target == "auto" {
                if local {
                    target = ctx.local_id.clone();
                } else if let Some(first) = pcs.first() {
                    target = first.clone();
                } else {
                    return Response::err(
                        400,
                        "project folder not found on this PC or any mapped PC. Scan files on the PC that holds it first.",
                    );
                }
            } else if !pcs.iter().any(|p| p == &target) {
                return Response::err(
                    400,
                    &format!(
                        "folder is not mapped on {}. Scan files there first, or run on the PC that holds it.",
                        target
                    ),
                );
            }
        }
    }
    if target != "auto" {
        let exists = match ctx.state.lock() {
            Ok(st) => st.pcs.iter().any(|p| p.id == target),
            Err(_) => false,
        };
        if !exists {
            return Response::err(400, &format!("unknown PC: {}", target));
        }
    }
    let job = match ctx.state.lock() {
        Ok(mut st) => {
            let job = jobs::new_job(
                &mut st,
                &title,
                &command,
                &target,
                require,
                project,
                root,
                send_files,
                timeout_secs,
            );
            jobs::save_state(&st);
            job
        }
        Err(_) => return Response::err(500, "state lock failed"),
    };
    metrics::record_event(metrics::Event {
        ts: store::now(),
        kind: "job_submitted".into(),
        profile: None,
        pc: None,
        job: Some(job.id.clone()),
        title: Some(job.title.clone()),
        duration_secs: None,
        detail: Some(format!("target {}", job.target)),
    });
    let mut audit_ev = audit::local(
        AuditKind::JobStart,
        "panel",
        AuditResult::Ok,
        &format!("job {} queued on {}: {}", job.id, job.target, job.title),
    );
    audit_ev.job_id = Some(job.id.clone());
    audit_ev.project_id = job.project.clone();
    audit::record(&audit_ev);
    Response::json(json!({"ok": true, "id": job.id, "message": format!("queued {}: {}", job.id, job.title)}))
}

fn handle_job_action(req: &Request, ctx: &Ctx, action: &str) -> Response {
    let v = match json_body(&req.body) {
        Ok(v) => v,
        Err(e) => return Response::err(400, &e),
    };
    let id = v.get("id").and_then(Value::as_str).unwrap_or("");
    if id.is_empty() {
        return Response::err(400, "id is required");
    }
    let mut st = match ctx.state.lock() {
        Ok(g) => g,
        Err(_) => return Response::err(500, "state lock failed"),
    };
    let res: Result<String, String> = match action {
        "cancel" => jobs::cancel_job(&mut st, id).map(|j| format!("canceled {}", j.id)),
        "apply" => jobs::apply_returned(&mut st, id).map(|n| format!("applied {} file(s)", n)),
        "discard" => jobs::discard_returned(&mut st, id).map(|_| "discarded returned files".to_string()),
        _ => Err("unknown action".into()),
    };
    if res.is_ok() {
        jobs::save_state(&st);
    }
    let kind = match action {
        "cancel" => AuditKind::JobCancel,
        "apply" => AuditKind::Apply,
        "discard" => AuditKind::Discard,
        _ => AuditKind::JobCancel,
    };
    let (result, detail) = match &res {
        Ok(msg) => (AuditResult::Ok, msg.clone()),
        Err(e) => (AuditResult::Error, e.clone()),
    };
    let mut audit_ev = audit::local(kind, "panel", result, &format!("job {}: {}", id, detail));
    audit_ev.job_id = Some(id.to_string());
    audit::record(&audit_ev);
    match res {
        Ok(msg) => Response::json(json!({"ok": true, "message": msg})),
        Err(e) => Response::err(409, &e),
    }
}

// ---------------------------------------------------------------------------
// Agents

#[derive(Deserialize, Default)]
struct RegisterSpec {
    #[serde(default)]
    os: String,
    #[serde(default)]
    arch: String,
    #[serde(default)]
    cpu: String,
    #[serde(default)]
    ram_gb: f64,
}

#[derive(Deserialize)]
struct RegisterReq {
    id: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    os: String,
    #[serde(default)]
    arch: String,
    #[serde(default)]
    cpu: String,
    #[serde(default)]
    ram_gb: f64,
    #[serde(default)]
    spec: Option<RegisterSpec>,
    #[serde(default)]
    tags: Vec<String>,
    #[serde(default)]
    tools: Vec<String>,
    #[serde(default)]
    capacity: Option<jobs::PcCapacity>,
    #[serde(default)]
    version: String,
    #[serde(default)]
    stats: pcstats::PcStats,
    #[serde(default)]
    caps: Vec<String>,
    #[serde(default)]
    profiles: Vec<RemoteProfile>,
    #[serde(default)]
    probe: Option<crate::probe::ProbeReport>,
    /// True only on the first register of a new agent process. A re-register
    /// after a network blip must not requeue the job that is still running.
    #[serde(default)]
    fresh: bool,
}

/// Apply the reported machine spec. Top-level fields keep old agents working;
/// the `spec` object wins when it has a value.
fn apply_register_spec(pc: &mut PcInfo, r: &RegisterReq) {
    pc.os = r.os.clone();
    pc.arch = r.arch.clone();
    pc.cpu = r.cpu.clone();
    pc.ram_gb = r.ram_gb;
    if let Some(s) = &r.spec {
        if !s.os.trim().is_empty() {
            pc.os = s.os.trim().to_string();
        }
        if !s.arch.trim().is_empty() {
            pc.arch = s.arch.trim().to_string();
        }
        if !s.cpu.trim().is_empty() {
            pc.cpu = s.cpu.trim().to_string();
        }
        if s.ram_gb.is_finite() && s.ram_gb > 0.0 {
            pc.ram_gb = s.ram_gb;
        }
    }
}

/// Merge reported tools into both the PC tags and its stats tool list.
fn merge_register_tools(pc: &mut PcInfo, tools: &[String]) {
    for t in jobs::clean_tools(tools) {
        if !pc.tags.iter().any(|x| x.eq_ignore_ascii_case(&t)) {
            pc.tags.push(t.clone());
        }
        if !pc.stats.tools.iter().any(|x| x.eq_ignore_ascii_case(&t)) {
            pc.stats.tools.push(t);
        }
    }
}

fn register_capacity(r: &RegisterReq) -> jobs::PcCapacity {
    jobs::clean_capacity(r.capacity.as_ref().unwrap_or(&jobs::PcCapacity::default()))
}

fn agent_pair_check(req: &Request, ctx: &Ctx, id: &str) -> Result<(), Response> {
    let got = req.headers.get("x-fbx-pair-token").map(String::as_str).unwrap_or("");
    let store = match ctx.pairing.lock() {
        Ok(g) => g,
        Err(_) => return Err(Response::err(500, "pairing lock failed")),
    };
    pairing::verify(&store, id, got).map_err(|e| Response::err(401, e.message()))
}

fn pairing_view(store: &pairing::PairingStore, now: u64) -> Value {
    let paired: Vec<Value> = store
        .paired
        .iter()
        .map(|p| {
            json!({
                "id": p.id,
                "name": p.name,
                "paired_at": p.paired_at,
                "paired_text": audit::format_time(p.paired_at)
            })
        })
        .collect();
    let join_tokens: Vec<Value> = store
        .join_tokens
        .iter()
        .filter(|t| t.used_by.is_none() && t.expires > now)
        .map(|t| {
            json!({
                "created": t.created,
                "expires": t.expires,
                "expires_in": t.expires.saturating_sub(now)
            })
        })
        .collect();
    json!({
        "ok": true,
        "now": now,
        "paired": paired,
        "paired_count": store.paired.len(),
        "join_tokens": join_tokens,
        "join_tokens_count": store.join_tokens.iter().filter(|t| t.used_by.is_none() && t.expires > now).count(),
        "revoked_count": store.revoked.len()
    })
}

fn handle_pair_list(ctx: &Ctx) -> Response {
    let now = store::now();
    let store = match ctx.pairing.lock() {
        Ok(g) => g,
        Err(_) => return Response::err(500, "pairing lock failed"),
    };
    let mut v = pairing_view(&store, now);
    if let Some(o) = v.as_object_mut() {
        o.insert("local_pc".into(), json!(ctx.local_id));
    }
    Response::json(v)
}

fn handle_pair_token(req: &Request, ctx: &Ctx) -> Response {
    let ttl = if req.body.is_empty() {
        0
    } else {
        match json_body(&req.body) {
            Ok(v) => v.get("ttl_secs").and_then(Value::as_u64).unwrap_or(0),
            Err(e) => return Response::err(400, &e),
        }
    };
    let now = store::now();
    let mut store = match ctx.pairing.lock() {
        Ok(g) => g,
        Err(_) => return Response::err(500, "pairing lock failed"),
    };
    let (token, expires) = pairing::create_join_token(&mut store, now, ttl);
    if let Err(e) = pairing::save(&mut store, now) {
        return Response::err(500, &e);
    }
    let base = lan_base(ctx).unwrap_or_else(|| format!("http://127.0.0.1:{}", ctx.port));
    Response::json(json!({
        "ok": true,
        "token": token,
        "expires": expires,
        "expires_in": expires.saturating_sub(now),
        "paired_at": now,
        "command": format!("fbx agent --coord {} --join-token {}", base, token)
    }))
}

fn handle_pair_revoke(req: &Request, ctx: &Ctx) -> Response {
    let v = match json_body(&req.body) {
        Ok(v) => v,
        Err(e) => return Response::err(400, &e),
    };
    let pc = v
        .get("pc")
        .or_else(|| v.get("id"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_lowercase();
    if pc.is_empty() {
        return Response::err(400, "pc is required");
    }
    let now = store::now();
    let mut store = match ctx.pairing.lock() {
        Ok(g) => g,
        Err(_) => return Response::err(500, "pairing lock failed"),
    };
    let name = match pairing::revoke(&mut store, &pc, now) {
        Ok(name) => name,
        Err(pairing::PairError::Unpaired) => return Response::err(404, &format!("PC {} is not paired", pc)),
        Err(e) => return Response::err(400, e.message()),
    };
    if let Err(e) = pairing::save(&mut store, now) {
        return Response::err(500, &e);
    }
    drop(store);
    let mut st = match ctx.state.lock() {
        Ok(g) => g,
        Err(_) => return Response::err(500, "state lock failed"),
    };
    // A running job goes back to the queue (or fails after its retry), then
    // the PC drops from coordinator state and from the live PC list.
    drop_revoked_pc(&mut st, &pc, now);
    jobs::save_state(&st);
    drop(st);
    let _ = files::remove_remote_map(&pc);
    if let Ok(mut q) = ctx.profile_actions.lock() {
        q.retain(|a| a.pc != pc);
    }
    let mut ev = audit::local(
        AuditKind::Revoke,
        &pc,
        AuditResult::Ok,
        &format!("PC {} ({}) pairing revoked; old token refused", name, pc),
    );
    ev.pc = Some(pc.clone());
    audit::record(&ev);
    Response::json(json!({
        "ok": true,
        "pc": pc,
        "name": name,
        "revoked": true,
        "message": format!("PC {} revoked and dropped from the PC list", pc)
    }))
}

/// Drop a revoked PC from coordinator state after requeuing its running job.
fn drop_revoked_pc(st: &mut CoordState, pc: &str, now: u64) {
    jobs::requeue_pc_job(st, pc, now);
    st.pcs.retain(|p| p.id != pc);
}

fn handle_agent_pair(req: &Request, ctx: &Ctx) -> Response {
    let v = match json_body(&req.body) {
        Ok(v) => v,
        Err(e) => return Response::err(400, &e),
    };
    let id = v.get("id").and_then(Value::as_str).unwrap_or("").trim().to_lowercase();
    if !pairing::valid_pc_id(&id) {
        return Response::err(400, pairing::PairError::BadId.message());
    }
    if id == ctx.local_id {
        return Response::err(400, "this PC is the panel/coordinator and already runs jobs locally. Run the agent on another PC (or pass a different --id only for a test).");
    }
    let join_token = v.get("join_token").and_then(Value::as_str).unwrap_or("");
    let name = v.get("name").and_then(Value::as_str).unwrap_or("");
    let now = store::now();
    let mut store = match ctx.pairing.lock() {
        Ok(g) => g,
        Err(_) => return Response::err(500, "pairing lock failed"),
    };
    let pc_token = match pairing::pair_with_join_token(&mut store, join_token, &id, name, now) {
        Ok(t) => t,
        Err(pairing::PairError::BadId) => return Response::err(400, pairing::PairError::BadId.message()),
        Err(e) => return Response::err(401, e.message()),
    };
    if let Err(e) = pairing::save(&mut store, now) {
        return Response::err(500, &e);
    }
    drop(store);
    let mut ev = audit::local(
        AuditKind::Pair,
        &id,
        AuditResult::Ok,
        &format!("PC {} paired with a one-time join token", id),
    );
    ev.pc = Some(id.clone());
    audit::record(&ev);
    Response::json(json!({
        "ok": true,
        "pc_id": id,
        "pc_token": pc_token,
        "paired_at": now
    }))
}

fn handle_agent_register(req: &Request, ctx: &Ctx) -> Response {
    let r: RegisterReq = match serde_json::from_slice(&req.body) {
        Ok(v) => v,
        Err(e) => return Response::err(400, &format!("bad register body: {}", e)),
    };
    let id = r.id.trim().to_lowercase();
    if id.is_empty() || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
        return Response::err(400, "agent id must be letters, digits, dash or underscore");
    }
    if id == ctx.local_id {
        return Response::err(400, "this PC is the panel/coordinator and already runs jobs locally. Run the agent on another PC (or pass a different --id only for a test).");
    }
    if let Err(resp) = agent_pair_check(req, ctx, &id) {
        return resp;
    }
    let now = store::now();
    let display_name = if r.name.trim().is_empty() { id.clone() } else { r.name.trim().to_string() };
    let peer = req.peer.clone();
    let mut st = match ctx.state.lock() {
        Ok(g) => g,
        Err(_) => return Response::err(500, "state lock failed"),
    };
    let is_new = !st.pcs.iter().any(|p| p.id == id);
    if r.fresh {
        jobs::requeue_pc_job(&mut st, &id, now);
    }
    if let Some(pc) = st.pcs.iter_mut().find(|p| p.id == id) {
        pc.name = if r.name.trim().is_empty() { id.clone() } else { r.name.trim().to_string() };
        pc.os = r.os.clone();
        pc.arch = r.arch.clone();
        pc.cpu = r.cpu.clone();
        pc.ram_gb = r.ram_gb;
        pc.tags = r.tags.iter().map(|t| t.trim().to_lowercase()).filter(|t| !t.is_empty()).collect();
        pc.version = r.version.clone();
        pc.stats = r.stats.clone();
        apply_register_spec(pc, &r);
        merge_register_tools(pc, &r.tools);
        pc.capacity = register_capacity(&r);
        pc.caps = jobs::clean_caps(&r.caps);
        pc.profiles = jobs::clean_profiles(r.profiles.clone());
        if r.probe.is_some() {
            pc.probe = r.probe.clone();
        }
        if !req.peer.is_empty() {
            pc.ip = req.peer.clone();
        }
        pc.remote = true;
        pc.last_seen = now;
        if pc.registered == 0 {
            pc.registered = now;
        }
    } else {
        let mut pc = PcInfo {
            id: id.clone(),
            name: if r.name.trim().is_empty() { id.clone() } else { r.name.trim().to_string() },
            os: r.os.clone(),
            arch: r.arch.clone(),
            cpu: r.cpu.clone(),
            ram_gb: r.ram_gb,
            tags: r.tags.iter().map(|t| t.trim().to_lowercase()).filter(|t| !t.is_empty()).collect(),
            version: r.version.clone(),
            ip: req.peer.clone(),
            remote: true,
            registered: now,
            last_seen: now,
            current_job: None,
            jobs_done: 0,
            jobs_failed: 0,
            avg_secs: None,
            stats: r.stats.clone(),
            caps: jobs::clean_caps(&r.caps),
            profiles: jobs::clean_profiles(r.profiles.clone()),
            probe: r.probe.clone(),
            capacity: register_capacity(&r),
        };
        apply_register_spec(&mut pc, &r);
        merge_register_tools(&mut pc, &r.tools);
        st.pcs.push(pc);
    }
    jobs::save_state(&st);
    drop(st);
    if is_new {
        let mut ev = audit::local(
            AuditKind::Pair,
            &id,
            AuditResult::Ok,
            &format!("PC {} paired from {}", display_name, peer),
        );
        ev.pc = Some(id.clone());
        audit::record(&ev);
    }
    Response::json(json!({"ok": true, "pc_id": id, "poll_ms": 700}))
}

fn handle_agent_heartbeat(req: &Request, ctx: &Ctx) -> Response {
    let v = match json_body(&req.body) {
        Ok(v) => v,
        Err(e) => return Response::err(400, &e),
    };
    let id = v.get("id").and_then(Value::as_str).unwrap_or("").to_lowercase();
    if id.is_empty() {
        return Response::err(400, "id is required");
    }
    if let Err(resp) = agent_pair_check(req, ctx, &id) {
        return resp;
    }
    let now = store::now();
    let mut st = match ctx.state.lock() {
        Ok(g) => g,
        Err(_) => return Response::err(500, "state lock failed"),
    };
    let Some(pc) = st.pcs.iter_mut().find(|p| p.id == id) else {
        return Response::err(400, "agent is not registered");
    };
    pc.last_seen = now;
    if !req.peer.is_empty() {
        pc.ip = req.peer.clone();
    }
    if let Some(sv) = v.get("stats") {
        if let Ok(stats) = serde_json::from_value::<pcstats::PcStats>(sv.clone()) {
            for t in &stats.tools {
                let t = t.trim().to_lowercase();
                if !t.is_empty() && !pc.tags.iter().any(|x| x.eq_ignore_ascii_case(&t)) {
                    pc.tags.push(t);
                }
            }
            pc.stats = stats;
        }
    }
    if let Some(pv) = v.get("profiles") {
        if let Ok(list) = serde_json::from_value::<Vec<RemoteProfile>>(pv.clone()) {
            pc.profiles = jobs::clean_profiles(list);
        }
    }
    if let Some(pv) = v.get("probe") {
        if let Ok(report) = serde_json::from_value::<crate::probe::ProbeReport>(pv.clone()) {
            pc.probe = Some(report);
        }
    }
    if let Some(cv) = v.get("capacity") {
        if let Ok(cap) = serde_json::from_value::<jobs::PcCapacity>(cv.clone()) {
            pc.capacity = jobs::clean_capacity(&cap);
        }
    }
    Response::json(json!({"ok": true, "pc_id": id}))
}

#[derive(Deserialize)]
struct ProfileResultReq {
    id: String,
    #[serde(default)]
    profile: String,
    #[serde(default)]
    action: String,
    #[serde(default)]
    ok: bool,
    #[serde(default)]
    message: String,
    #[serde(default)]
    profiles: Option<Vec<RemoteProfile>>,
}

fn handle_agent_profile_result(req: &Request, ctx: &Ctx) -> Response {
    let r: ProfileResultReq = match serde_json::from_slice(&req.body) {
        Ok(v) => v,
        Err(e) => return Response::err(400, &format!("bad profile result body: {}", e)),
    };
    let id = r.id.trim().to_lowercase();
    if let Err(resp) = agent_pair_check(req, ctx, &id) {
        return resp;
    }
    let now = store::now();
    let mut st = match ctx.state.lock() {
        Ok(g) => g,
        Err(_) => return Response::err(500, "state lock failed"),
    };
    let Some(pc) = st.pcs.iter_mut().find(|p| p.id == id && p.remote) else {
        return Response::err(400, "agent is not registered");
    };
    if let Some(list) = r.profiles {
        pc.profiles = jobs::clean_profiles(list);
    }
    pc.last_seen = now;
    let profile_ids: Vec<String> = pc.profiles.iter().map(|p| p.id.clone()).collect();
    jobs::save_state(&st);
    if let Ok(mut notes) = ctx.profile_notes.lock() {
        store_profile_result_note(&mut notes, now, &id, &r.profile, &profile_ids, r.ok, &r.message);
    }
    if r.ok {
        println!("agent {} profile {} {}: {}", id, r.profile, r.action, r.message.trim());
    } else {
        eprintln!("agent {} profile {} {} failed: {}", id, r.profile, r.action, r.message.trim());
    }
    Response::json(json!({"ok": true}))
}

fn handle_agent_poll(req: &Request, ctx: &Ctx) -> Response {
    let v = match json_body(&req.body) {
        Ok(v) => v,
        Err(e) => return Response::err(400, &e),
    };
    let id = v.get("id").and_then(Value::as_str).unwrap_or("").to_lowercase();
    if id.is_empty() {
        return Response::err(400, "id is required");
    }
    if let Err(resp) = agent_pair_check(req, ctx, &id) {
        return resp;
    }
    let now = store::now();
    let mut st = match ctx.state.lock() {
        Ok(g) => g,
        Err(_) => return Response::err(500, "state lock failed"),
    };
    let Some(pc_idx) = st.pcs.iter().position(|p| p.id == id) else {
        return Response::err(400, "agent is not registered");
    };
    st.pcs[pc_idx].last_seen = now;
    if !req.peer.is_empty() {
        st.pcs[pc_idx].ip = req.peer.clone();
    }
    // Profile actions are small and quick; deliver them before claiming a job
    // so a queue of long jobs cannot starve Stop or Start from the panel.
    if let Some(resp) = take_profile_action(ctx, &id, now) {
        return resp;
    }
    if st.pcs[pc_idx].current_job.is_some() {
        return next_agent_payload(ctx, &id);
    }
    let mut tries = 0;
    while tries < 8 {
        tries += 1;
        let job = match jobs::claim_job(&mut st, &id, now) {
            Some(j) => j,
            None => {
                return next_agent_payload(ctx, &id);
            }
        };
        match jobs::packet_for(&job) {
            Ok(packet) => {
                jobs::save_state(&st);
                return Response::json(serde_json::to_value(packet).unwrap_or_else(|_| json!({})));
            }
            Err(e) => {
                let _ = jobs::complete_job(
                    &mut st,
                    &job.id,
                    None,
                    &format!("cannot prepare job: {}", e),
                    Some(e),
                    false,
                    0.0,
                    None,
                    now,
                );
                jobs::save_state(&st);
                if st.pcs[pc_idx].current_job.is_some() {
                    break;
                }
            }
        }
    }
    next_agent_payload(ctx, &id)
}

fn take_profile_action(ctx: &Ctx, id: &str, now: u64) -> Option<Response> {
    if let Ok(mut q) = ctx.profile_actions.lock() {
        q.retain(|a| now.saturating_sub(a.created) < 300);
        if let Some(pos) = q.iter().position(|a| a.pc == id) {
            let act = q.remove(pos);
            return Some(Response::json(json!({
                "profile_action": {
                    "id": act.id,
                    "profile": act.profile,
                    "action": act.action
                }
            })));
        }
    }
    None
}

/// One pending item for an idle agent: profile action, clipboard delivery,
/// clipboard request, file push, file pull, or 204.
fn next_agent_payload(ctx: &Ctx, id: &str) -> Response {
    let now = store::now();
    if let Some(resp) = take_profile_action(ctx, id, now) {
        return resp;
    }
    if let Ok(mut q) = ctx.clipboard.lock() {
        if let Some(pos) = q.iter().position(|c| c.target == id) {
            let item = q.remove(pos);
            return Response::json(json!({"clipboard": {"id": item.id, "text": item.text}}));
        }
    }
    if let Ok(mut reqs) = ctx.clip_requests.lock() {
        reqs.retain(|r| now.saturating_sub(r.created) < 600);
        // Keep the request until the agent posts its data, so a lost reply can
        // be answered on the next poll. The data handler removes it.
        if let Some(req) = reqs.iter().find(|r| r.from == id) {
            return Response::json(json!({"clipboard_get": {"id": req.id, "to": req.to}}));
        }
    }
    if let Ok(mut ts) = ctx.transfers.lock() {
        let mut changed = false;
        for t in ts.items.iter_mut() {
            if (t.status == "sending" || t.status == "reading")
                && now.saturating_sub(t.updated) > 120
            {
                t.status = "queued".into();
                t.updated = now;
                changed = true;
            }
        }
        if let Some(pos) = ts
            .items
            .iter()
            .position(|t| t.phase == "push" && t.status == "queued" && t.to == id)
        {
            let tid = ts.items[pos].id.clone();
            let name = ts.items[pos].name.clone();
            match transfers::read_data(&tid) {
                Ok(data) => {
                    let bytes = data.len() as u64;
                    ts.items[pos].status = "sending".into();
                    ts.items[pos].updated = now;
                    ts.items[pos].bytes = bytes;
                    let b64 = jobs::b64_encode(&data);
                    transfers::save_state(&ts);
                    return Response::json(json!({
                        "transfer": {"id": tid, "name": name, "bytes": bytes, "data": b64}
                    }));
                }
                Err(e) => {
                    ts.items[pos].status = "failed".into();
                    ts.items[pos].updated = now;
                    ts.items[pos].ended = Some(now);
                    ts.items[pos].error = e;
                    changed = true;
                }
            }
        }
        if let Some(pos) = ts
            .items
            .iter()
            .position(|t| t.phase == "pull" && t.status == "queued" && t.from == id)
        {
            let tid = ts.items[pos].id.clone();
            let path = ts.items[pos].path.clone();
            ts.items[pos].status = "reading".into();
            ts.items[pos].updated = now;
            transfers::save_state(&ts);
            return Response::json(json!({"transfer_pull": {"id": tid, "path": path}}));
        }
        if changed {
            transfers::save_state(&ts);
        }
    }
    if let Ok(mut ds) = ctx.direct.lock() {
        let pos = ds.items.iter().position(|o| {
            o.to == id && (o.status == "queued" || o.status == "running")
        });
        if let Some(pos) = pos {
            let offer = {
                let o = &mut ds.items[pos];
                o.status = "running".into();
                o.updated = now;
                o.clone()
            };
            direct_transfer::save_offers(&direct_transfer::transfer_dir(), &ds);
            return Response::json(json!({
                "direct_pull": {
                    "id": offer.id,
                    "project": offer.project,
                    "name": offer.name,
                    "bytes": offer.bytes,
                    "sha256": offer.sha256,
                    "from": offer.from
                }
            }));
        }
    }
    Response { status: 204, content_type: "application/json".into(), body: Vec::new() }
}

fn handle_agent_result(req: &Request, ctx: &Ctx) -> Response {
    let r: AgentResult = match serde_json::from_slice(&req.body) {
        Ok(v) => v,
        Err(e) => return Response::err(400, &format!("bad result body: {}", e)),
    };
    if let Err(resp) = agent_pair_check(req, ctx, r.pc.trim()) {
        return resp;
    }
    let now = store::now();
    let mut st = match ctx.state.lock() {
        Ok(g) => g,
        Err(_) => return Response::err(500, "state lock failed"),
    };
    let (running, job_pc) = match st.jobs.iter().find(|j| j.id == r.job_id) {
        Some(j) => (j.status == "running", j.pc.clone().unwrap_or_default()),
        None => return Response::err(409, &format!("unknown job: {}", r.job_id)),
    };
    if !running || (!r.pc.is_empty() && r.pc != job_pc && r.pc != "") {
        return Response::err(409, "job is not running on this PC");
    }
    match jobs::complete_job(
        &mut st,
        &r.job_id,
        r.exit_code,
        &r.output,
        r.error,
        r.timed_out,
        r.duration_secs,
        r.files,
        now,
    ) {
        Ok(job) => {
            jobs::save_state(&st);
            let ok = job.status == "done";
            let actor = if r.pc.trim().is_empty() {
                job_pc.clone()
            } else {
                r.pc.trim().to_lowercase()
            };
            let mut ev = audit::local(
                if ok { AuditKind::JobDone } else { AuditKind::JobFail },
                &actor,
                if ok { AuditResult::Ok } else { AuditResult::Error },
                &format!("job {} {} on {}: {}", job.id, job.status, job.target, job.title),
            );
            if !job_pc.is_empty() {
                ev.pc = Some(job_pc.clone());
            }
            ev.job_id = Some(job.id.clone());
            ev.project_id = job.project.clone();
            audit::record(&ev);
            Response::json(json!({"ok": true, "job_id": job.id, "status": job.status}))
        }
        Err(e) => Response::err(409, &e),
    }
}

fn handle_agent_files(req: &Request, ctx: &Ctx) -> Response {
    let map: files::FileMap = match serde_json::from_slice(&req.body) {
        Ok(m) => m,
        Err(e) => return Response::err(400, &format!("bad file map: {}", e)),
    };
    if map.pc.trim().is_empty() {
        return Response::err(400, "file map needs a pc id");
    }
    if map.pc == ctx.local_id {
        return Response::err(400, "the coordinator PC maps itself; an agent cannot overwrite it");
    }
    if let Err(resp) = agent_pair_check(req, ctx, &map.pc) {
        return resp;
    }
    let known = match ctx.state.lock() {
        Ok(st) => st.pcs.iter().any(|p| p.id == map.pc),
        Err(_) => false,
    };
    if !known {
        return Response::err(400, "agent is not registered; register before sending a file map");
    }
    match files::save_pc_map(&map.pc, &map) {
        Ok(_) => Response::json(json!({"ok": true, "files": map.files.len(), "roots": map.roots.len()})),
        Err(e) => Response::err(500, &e),
    }
}

// ---------------------------------------------------------------------------
// Network view and clipboard send

fn handle_network(_req: &Request, ctx: &Ctx, scan: bool) -> Response {
    let (local, mut devices, scanned_at, scan_ms, scanned) = if scan {
        let (local, devices, ms) = network::scan_lan_ports(Some(ctx.port));
        let t = network::now();
        if let Ok(mut c) = ctx.network.lock() {
            c.local = Some(local.clone());
            c.local_at = t;
            c.devices = devices.clone();
            c.scanned_at = t;
            c.scan_ms = ms;
            c.scanned = true;
            c.passive_at = t;
        }
        (local, devices, t, ms, true)
    } else {
        let now = network::now();
        let (local_cached, devices_cached) = match ctx.network.lock() {
            Ok(c) => {
                let l = if cache_fresh(now, c.local_at, PASSIVE_NETWORK_TTL_SECS) {
                    c.local.clone()
                } else {
                    None
                };
                let d = if c.scanned {
                    Some((c.devices.clone(), c.scanned_at, c.scan_ms, true))
                } else if cache_fresh(now, c.passive_at, PASSIVE_NETWORK_TTL_SECS) {
                    Some((c.devices.clone(), c.passive_at, 0, false))
                } else {
                    None
                };
                (l, d)
            }
            Err(_) => (None, None),
        };
        match (local_cached, devices_cached) {
            (Some(l), Some((d, t, ms, s))) => (l, d, t, ms, s),
            (Some(_), None) => {
                let (l, d) = network::passive_snapshot();
                let t = network::now();
                if let Ok(mut c) = ctx.network.lock() {
                    c.local = Some(l.clone());
                    c.local_at = t;
                    c.devices = d.clone();
                    c.passive_at = t;
                }
                (l, d, t, 0, false)
            }
            (None, Some((d, t, ms, s))) => {
                let l = network::local_net();
                if let Ok(mut c) = ctx.network.lock() {
                    c.local = Some(l.clone());
                    c.local_at = now;
                }
                (l, d, t, ms, s)
            }
            (None, None) => {
                let (l, d) = network::passive_snapshot();
                let t = network::now();
                if let Ok(mut c) = ctx.network.lock() {
                    c.local = Some(l.clone());
                    c.local_at = t;
                    c.devices = d.clone();
                    c.passive_at = t;
                }
                (l, d, t, 0, false)
            }
        }
    };

    let (mut pcs, agent_online, agent_total, online_pcs) = match ctx.state.lock() {
        Ok(st) => {
            let now = store::now();
            let pcs: Vec<Value> = st.pcs.iter().map(|p| pc_json(p, &st, now, &ctx.local_id)).collect();
            let agent_online = st.pcs.iter().filter(|p| p.remote && p.online(now)).count();
            let agent_total = st.pcs.iter().filter(|p| p.remote).count();
            let online_pcs = st.pcs.iter().filter(|p| p.online(now)).count();
            (pcs, agent_online, agent_total, online_pcs)
        }
        Err(_) => (Vec::new(), 0, 0, 0),
    };
    let clip_statuses = ctx.clip_status.lock().map(|m| m.clone()).unwrap_or_default();
    for pc in pcs.iter_mut() {
        let id = pc.get("id").and_then(Value::as_str).unwrap_or("").to_string();
        let status = clip_statuses.get(&id).map(|s| {
            json!({
                "ok": s.ok,
                "error": s.error,
                "chars": s.chars,
                "at": s.at,
                "id": s.id,
                "direction": s.direction
            })
        });
        if let Some(obj) = pc.as_object_mut() {
            obj.insert("clipboard".into(), status.unwrap_or(Value::Null));
        }
    }

    // Merge Bufferx PCs into the device list so they show up even before ARP
    // has learned their MAC address.
    for pc in &pcs {
        let ip = pc.get("ip").and_then(Value::as_str).unwrap_or("");
        if ip.is_empty() {
            continue;
        }
        let id = pc.get("id").and_then(Value::as_str).unwrap_or("").to_string();
        let name = pc.get("name").and_then(Value::as_str).unwrap_or("").to_string();
        let local = pc.get("local").and_then(Value::as_bool).unwrap_or(false);
        if let Some(d) = devices.iter_mut().find(|d| d.ip == ip) {
            d.pc_id = Some(id);
            d.pc_name = Some(name);
            d.kind = "computer".into();
            d.kind_label = if local { "This PC".into() } else { "Bufferx PC".into() };
            d.bufferx_panel = true;
            if local {
                d.is_local = true;
            }
        } else {
            devices.push(network::Device {
                ip: ip.to_string(),
                mac: String::new(),
                vendor: "Bufferx".into(),
                kind: "computer".into(),
                kind_label: if local { "This PC".into() } else { "Bufferx PC".into() },
                state: "agent".into(),
                is_gateway: false,
                is_local: local,
                bufferx_panel: true,
                pc_id: Some(id),
                pc_name: Some(name),
            });
        }
    }
    network::sort_devices(&mut devices);
    let total = devices.len();
    let phones = devices.iter().filter(|d| d.kind == "phone").count();
    let private_macs = devices.iter().filter(|d| d.kind == "private").count();
    let computers = devices.iter().filter(|d| d.kind == "computer" && d.pc_id.is_none()).count();
    let routers = devices.iter().filter(|d| d.kind == "router").count();
    let unknown = devices.iter().filter(|d| d.kind == "unknown").count();
    let panels = devices
        .iter()
        .filter(|d| d.bufferx_panel && d.pc_id.is_none())
        .count();

    Response::json(json!({
        "ok": true,
        "local_id": ctx.local_id,
        "info": {
            "hostname": local.hostname,
            "local_ip": local.local_ip,
            "prefix": local.prefix,
            "subnet": local.subnet,
            "gateway": local.gateway,
            "interface": local.interface,
            "scanned_at": scanned_at,
            "scan_ms": scan_ms,
            "scanned": scanned,
            "counts": {
                "devices": total,
                "phones": phones,
                "private": private_macs,
                "computers": computers,
                "routers": routers,
                "unknown": unknown,
                "agents_online": agent_online,
                "agents_total": agent_total,
                "pcs_online": online_pcs,
                "panels_found": panels
            }
        },
        "join": join_info(ctx),
        "devices": devices,
        "pcs": pcs,
        "transfers": transfer_list_json(ctx)
    }))
}

fn handle_network_probe(req: &Request) -> Response {
    let v = match json_body(&req.body) {
        Ok(v) => v,
        Err(e) => return Response::err(400, &e),
    };
    let ip = v.get("ip").and_then(Value::as_str).unwrap_or("").trim();
    if ip.is_empty() {
        return Response::err(400, "ip is required");
    }
    let r = network::probe(ip);
    let mut out = serde_json::to_value(&r).unwrap_or_else(|_| json!({}));
    if let Some(o) = out.as_object_mut() {
        o.insert("ok".into(), json!(true));
    }
    Response::json(out)
}

#[derive(Deserialize)]
struct ClipTransferReq {
    #[serde(default)]
    from: Option<String>,
    #[serde(default)]
    to: Option<String>,
    #[serde(default)]
    target: Option<String>,
    #[serde(default)]
    text: Option<String>,
}

/// (name, remote, online, can_transfer) for one PC.
fn pc_lookup(ctx: &Ctx, id: &str, now: u64) -> Result<Option<(String, bool, bool, bool)>, String> {
    let st = ctx.state.lock().map_err(|_| "state lock failed".to_string())?;
    Ok(st
        .pcs
        .iter()
        .find(|p| p.id == id)
        .map(|p| (p.name.clone(), p.remote, p.online(now), p.can_transfer())))
}

fn old_agent_msg(name: &str) -> String {
    format!(
        "{} runs an old Bufferx agent and cannot send or receive files or copy its clipboard. On that PC, open the Pair a PC link and run the join script again to update it.",
        name
    )
}

fn handle_clipboard_transfer(req: &Request, ctx: &Ctx) -> Response {
    let r: ClipTransferReq = match serde_json::from_slice(&req.body) {
        Ok(v) => v,
        Err(e) => return Response::err(400, &format!("bad clipboard body: {}", e)),
    };
    let from = r
        .from
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&ctx.local_id)
        .to_lowercase();
    let to = r
        .to
        .or(r.target)
        .unwrap_or_default()
        .trim()
        .to_lowercase();
    if to.is_empty() {
        return Response::err(400, "to PC is required");
    }
    if from == to {
        return Response::err(400, "Choose two different PCs.");
    }
    let now = store::now();
    let from_info = match pc_lookup(ctx, &from, now) {
        Ok(Some(v)) => v,
        Ok(None) => return Response::err(404, &format!("unknown PC: {}", from)),
        Err(e) => return Response::err(500, &e),
    };
    let to_info = match pc_lookup(ctx, &to, now) {
        Ok(Some(v)) => v,
        Ok(None) => return Response::err(404, &format!("unknown PC: {}", to)),
        Err(e) => return Response::err(500, &e),
    };
    let (from_name, from_remote, from_online, from_new) = from_info;
    let (to_name, to_remote, to_online, _to_new) = to_info;
    if from_remote && !from_online {
        return Response::err(
            409,
            &format!("{} is offline. Open the Pair a PC link on that PC and start the join script, then try again.", from_name),
        );
    }
    if to_remote && !to_online {
        return Response::err(
            409,
            &format!("{} is offline. Open the Pair a PC link on that PC and start the join script, then try again.", to_name),
        );
    }
    if from_remote && !from_new {
        return Response::err(409, &old_agent_msg(&from_name));
    }
    if from == ctx.local_id {
        let text = match r.text {
            Some(t) => t,
            None => match clipboard::get_text() {
                Ok(t) => t,
                Err(e) => return Response::err(500, &format!("Cannot read this PC's clipboard: {}", e)),
            },
        };
        if text.is_empty() {
            return Response::err(400, "This PC's clipboard is empty. Copy some text first.");
        }
        if text.len() > clipboard::MAX_CLIP_BYTES {
            return Response::err(
                400,
                &format!(
                    "Clipboard text is too large ({} KB). Limit is {} KB.",
                    text.len() / 1024,
                    clipboard::MAX_CLIP_BYTES / 1024
                ),
            );
        }
        let chars = text.chars().count();
        let clip_id = CLIP_SEQ.fetch_add(1, Ordering::Relaxed);
        match ctx.clipboard.lock() {
            Ok(mut q) => {
                q.retain(|c| now.saturating_sub(c.created) < 600);
                q.push(ClipItem {
                    id: clip_id,
                    target: to.clone(),
                    text,
                    created: now,
                });
            }
            Err(_) => return Response::err(500, "clipboard queue lock failed"),
        }
        return Response::json(json!({
            "ok": true,
            "from": from,
            "to": to,
            "chars": chars,
            "id": clip_id,
            "message": format!("Clipboard queued for {}. It arrives on the next agent poll.", to_name)
        }));
    }
    let cid = CLIP_SEQ.fetch_add(1, Ordering::Relaxed);
    match ctx.clip_requests.lock() {
        Ok(mut q) => {
            q.retain(|c| now.saturating_sub(c.created) < 600);
            q.push(ClipRequest {
                id: cid,
                from: from.clone(),
                to: to.clone(),
                created: now,
            });
        }
        Err(_) => return Response::err(500, "clipboard request lock failed"),
    }
    let message = if to == ctx.local_id {
        format!(
            "Asked {} for its clipboard. It will be copied to this PC on the next poll.",
            from_name
        )
    } else {
        format!(
            "Asked {} for its clipboard. It will be sent to {} on the next poll.",
            from_name, to_name
        )
    };
    Response::json(json!({"ok": true, "id": cid, "from": from, "to": to, "message": message}))
}

#[derive(Deserialize)]
struct ClipResultReq {
    #[serde(default)]
    id: u64,
    pc: String,
    ok: bool,
    #[serde(default)]
    error: String,
    #[serde(default)]
    chars: usize,
}

fn handle_agent_clipboard_result(req: &Request, ctx: &Ctx) -> Response {
    let r: ClipResultReq = match serde_json::from_slice(&req.body) {
        Ok(v) => v,
        Err(e) => return Response::err(400, &format!("bad clipboard result: {}", e)),
    };
    let pc = r.pc.trim().to_lowercase();
    if pc.is_empty() {
        return Response::err(400, "pc is required");
    }
    if let Err(resp) = agent_pair_check(req, ctx, &pc) {
        return resp;
    }
    let known = match ctx.state.lock() {
        Ok(st) => st.pcs.iter().any(|p| p.id == pc),
        Err(_) => false,
    };
    if !known {
        return Response::err(400, "agent is not registered");
    }
    let now = store::now();
    let status = ClipStatus {
        ok: r.ok,
        error: r.error.chars().take(400).collect(),
        chars: r.chars,
        at: now,
        id: r.id,
        direction: "to".into(),
    };
    match ctx.clip_status.lock() {
        Ok(mut m) => {
            m.retain(|_, s| now.saturating_sub(s.at) < 3600);
            m.insert(pc, status);
        }
        Err(_) => return Response::err(500, "clipboard status lock failed"),
    }
    Response::json(json!({"ok": true}))
}

#[derive(Deserialize)]
struct ClipDataReq {
    #[serde(default)]
    id: u64,
    pc: String,
    ok: bool,
    #[serde(default)]
    text: String,
    #[serde(default)]
    error: String,
}

fn set_clip_status(ctx: &Ctx, key: &str, status: ClipStatus) -> bool {
    match ctx.clip_status.lock() {
        Ok(mut m) => {
            let now = status.at;
            m.retain(|_, s| now.saturating_sub(s.at) < 3600);
            m.insert(key.to_string(), status);
            true
        }
        Err(_) => false,
    }
}

/// A remote agent answered a clipboard_get request.
fn handle_agent_clipboard_data(req: &Request, ctx: &Ctx) -> Response {
    let r: ClipDataReq = match serde_json::from_slice(&req.body) {
        Ok(v) => v,
        Err(e) => return Response::err(400, &format!("bad clipboard data: {}", e)),
    };
    let pc = r.pc.trim().to_lowercase();
    if pc.is_empty() {
        return Response::err(400, "pc is required");
    }
    if let Err(resp) = agent_pair_check(req, ctx, &pc) {
        return resp;
    }
    let known = match ctx.state.lock() {
        Ok(st) => st.pcs.iter().any(|p| p.id == pc),
        Err(_) => false,
    };
    if !known {
        return Response::err(400, "agent is not registered");
    }
    let req_item = match ctx.clip_requests.lock() {
        Ok(mut q) => {
            let pos = q.iter().position(|c| c.id == r.id && c.from == pc);
            pos.map(|i| q.remove(i))
        }
        Err(_) => return Response::err(500, "clipboard request lock failed"),
    };
    let Some(req_item) = req_item else {
        // A retry after a lost reply must not fail when the status was saved.
        let done = ctx
            .clip_status
            .lock()
            .map(|m| m.get(&pc).map(|s| s.id == r.id && s.at > 0).unwrap_or(false))
            .unwrap_or(false);
        if done {
            return Response::json(json!({"ok": true}));
        }
        return Response::err(409, "clipboard request expired or unknown");
    };
    let now = store::now();
    let fail = |msg: String| -> Response {
        let status = ClipStatus {
            ok: false,
            error: msg.chars().take(400).collect(),
            chars: 0,
            at: now,
            id: r.id,
            direction: "from".into(),
        };
        set_clip_status(ctx, &pc, status);
        Response::json(json!({"ok": true}))
    };
    if !r.ok {
        let msg = if r.error.trim().is_empty() {
            "could not read the remote clipboard".to_string()
        } else {
            r.error.clone()
        };
        return fail(msg);
    }
    if r.text.is_empty() {
        return fail("that PC's clipboard is empty".into());
    }
    if r.text.len() > clipboard::MAX_CLIP_BYTES {
        return fail(format!(
            "clipboard text is too large ({} KB). Limit is {} KB.",
            r.text.len() / 1024,
            clipboard::MAX_CLIP_BYTES / 1024
        ));
    }
    let chars = r.text.chars().count();
    if req_item.to == ctx.local_id {
        match clipboard::set_text(&r.text) {
            Ok(_) => {
                let status = ClipStatus {
                    ok: true,
                    error: String::new(),
                    chars,
                    at: now,
                    id: r.id,
                    direction: "from".into(),
                };
                set_clip_status(ctx, &pc, status);
                Response::json(json!({"ok": true, "delivered": true}))
            }
            Err(e) => fail(format!("Cannot set this PC's clipboard: {}", e)),
        }
    } else {
        let target_ok = match pc_lookup(ctx, &req_item.to, now) {
            Ok(Some(_)) => true,
            _ => false,
        };
        if !target_ok {
            return fail(format!("target PC {} is gone", req_item.to));
        }
        let clip_id = CLIP_SEQ.fetch_add(1, Ordering::Relaxed);
        match ctx.clipboard.lock() {
            Ok(mut q) => {
                q.retain(|c| now.saturating_sub(c.created) < 600);
                q.push(ClipItem {
                    id: clip_id,
                    target: req_item.to,
                    text: r.text,
                    created: now,
                });
            }
            Err(_) => return Response::err(500, "clipboard queue lock failed"),
        }
        Response::json(json!({"ok": true, "queued": true, "chars": chars}))
    }
}

// ---------------------------------------------------------------------------
// File transfers

#[derive(Deserialize)]
struct TransferAddReq {
    #[serde(default)]
    from: Option<String>,
    #[serde(default)]
    to: Option<String>,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    data: Option<String>,
    #[serde(default)]
    path: Option<String>,
}

fn transfer_json(t: &transfers::Transfer, local_id: &str) -> Value {
    json!({
        "id": t.id,
        "from": t.from,
        "to": t.to,
        "phase": t.phase,
        "name": t.name,
        "bytes": t.bytes,
        "status": t.status,
        "created": t.created,
        "updated": t.updated,
        "ended": t.ended,
        "error": t.error,
        "saved_path": t.saved_path,
        "can_download": t.status == "done" && t.to == local_id && t.saved_path.is_some()
    })
}

fn transfer_list_json(ctx: &Ctx) -> Value {
    let mut items: Vec<transfers::Transfer> = match ctx.transfers.lock() {
        Ok(ts) => ts.items.clone(),
        Err(_) => Vec::new(),
    };
    items.sort_by(|a, b| b.created.cmp(&a.created));
    Value::Array(
        items
            .into_iter()
            .take(30)
            .map(|t| transfer_json(&t, &ctx.local_id))
            .collect(),
    )
}

fn handle_transfer_add(req: &Request, ctx: &Ctx) -> Response {
    let r: TransferAddReq = match serde_json::from_slice(&req.body) {
        Ok(v) => v,
        Err(e) => return Response::err(400, &format!("bad transfer body: {}", e)),
    };
    let from = r
        .from
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&ctx.local_id)
        .to_lowercase();
    let to = r.to.unwrap_or_default().trim().to_lowercase();
    if to.is_empty() {
        return Response::err(400, "to PC is required");
    }
    if from == to {
        return Response::err(400, "Choose two different PCs.");
    }
    let now = store::now();
    let from_info = match pc_lookup(ctx, &from, now) {
        Ok(Some(v)) => v,
        Ok(None) => return Response::err(404, &format!("unknown PC: {}", from)),
        Err(e) => return Response::err(500, &e),
    };
    let to_info = match pc_lookup(ctx, &to, now) {
        Ok(Some(v)) => v,
        Ok(None) => return Response::err(404, &format!("unknown PC: {}", to)),
        Err(e) => return Response::err(500, &e),
    };
    let (from_name, from_remote, from_online, from_new) = from_info;
    let (to_name, to_remote, to_online, to_new) = to_info;
    if from_remote && !from_online {
        return Response::err(409, &format!("{} is offline. Start its agent, then try again.", from_name));
    }
    if to_remote && !to_online {
        return Response::err(409, &format!("{} is offline. Start its agent, then try again.", to_name));
    }
    if from_remote && !from_new {
        return Response::err(409, &old_agent_msg(&from_name));
    }
    if to_remote && !to_new {
        return Response::err(409, &old_agent_msg(&to_name));
    }
    if from == ctx.local_id {
        let raw_name = r.name.as_deref().unwrap_or("file").trim();
        let name = transfers::safe_name(raw_name);
        let b64 = match r.data {
            Some(d) => d,
            None => return Response::err(400, "Choose a file to send."),
        };
        let bytes = match jobs::b64_decode(&b64) {
            Ok(b) => b,
            Err(_) => return Response::err(400, "File data is not valid base64."),
        };
        if bytes.len() as u64 > transfers::MAX_BYTES {
            return Response::err(
                400,
                &format!(
                    "File is too large ({} MB). Limit is {} MB.",
                    bytes.len() / (1024 * 1024),
                    transfers::MAX_BYTES / (1024 * 1024)
                ),
            );
        }
        let mut ts = match ctx.transfers.lock() {
            Ok(ts) => ts,
            Err(_) => return Response::err(500, "transfer lock failed"),
        };
        let item = transfers::new_transfer(&mut ts, &from, &to, "push", &name, "", bytes.len() as u64, now);
        if let Err(e) = transfers::save_data(&item.id, &bytes) {
            ts.items.retain(|t| t.id != item.id);
            return Response::err(500, &e);
        }
        transfers::prune(&mut ts);
        transfers::save_state(&ts);
        audit::log(
            AuditKind::TransferSend,
            "panel",
            AuditResult::Ok,
            &format!(
                "file {} ({} bytes) from {} to {}",
                name,
                bytes.len(),
                from,
                to
            ),
        );
        let view = transfer_json(&item, &ctx.local_id);
        return Response::json(json!({
            "ok": true,
            "transfer": view,
            "message": format!("Queued {} ({} KB) for {}. It saves in Downloads/Bufferx there.", name, (bytes.len() as u64 + 1023) / 1024, to_name)
        }));
    }
    let path = r.path.unwrap_or_default().trim().to_string();
    if path.is_empty() {
        return Response::err(400, "Type the full path of the file on that PC.");
    }
    let fallback = path.rsplit(['/', '\\']).next().unwrap_or("file");
    let raw_name = r.name.as_deref().map(str::trim).filter(|s| !s.is_empty()).unwrap_or(fallback);
    let name = transfers::safe_name(raw_name);
    let mut ts = match ctx.transfers.lock() {
        Ok(ts) => ts,
        Err(_) => return Response::err(500, "transfer lock failed"),
    };
    let item = transfers::new_transfer(&mut ts, &from, &to, "pull", &name, &path, 0, now);
    transfers::prune(&mut ts);
    transfers::save_state(&ts);
    audit::log(
        AuditKind::TransferSend,
        "panel",
        AuditResult::Ok,
        &format!("requested file {} from {} to {} (pull/relay)", name, from, to),
    );
    let view = transfer_json(&item, &ctx.local_id);
    let message = if to == ctx.local_id {
        format!("Fetching {} from {}. It appears here when {} sends it.", name, from_name, from_name)
    } else {
        format!("Relaying {} from {} to {}.", name, from_name, to_name)
    };
    Response::json(json!({"ok": true, "transfer": view, "message": message}))
}

fn handle_transfer_clear(ctx: &Ctx) -> Response {
    let mut ts = match ctx.transfers.lock() {
        Ok(ts) => ts,
        Err(_) => return Response::err(500, "transfer lock failed"),
    };
    let n = transfers::clear_finished(&mut ts);
    transfers::save_state(&ts);
    if n > 0 {
        audit::log(
            AuditKind::Delete,
            "panel",
            AuditResult::Ok,
            &format!("cleared {} finished transfer(s)", n),
        );
    }
    Response::json(json!({"ok": true, "cleared": n, "message": format!("Cleared {} finished transfer(s).", n)}))
}

fn handle_transfer_download(req: &Request, ctx: &Ctx) -> Response {
    let id = query_param(&req.query, "id").unwrap_or_default();
    if id.trim().is_empty() {
        return Response::err(400, "id is required");
    }
    let item = match ctx.transfers.lock() {
        Ok(ts) => ts.items.iter().find(|t| t.id == id.trim()).cloned(),
        Err(_) => None,
    };
    let Some(t) = item else {
        return Response::err(404, "transfer not found");
    };
    if t.status != "done" || t.to != ctx.local_id {
        return Response::err(409, "that transfer is not ready to download");
    }
    let Some(sp) = t.saved_path.as_deref() else {
        return Response::err(404, "no saved file for that transfer");
    };
    // Resolve links and `..` before the inbox check, so a tampered saved path
    // can never read outside the inbox folder.
    let inbox = match fs::canonicalize(transfers::inbox_dir()) {
        Ok(p) => p,
        Err(_) => return Response::err(404, "the panel inbox does not exist"),
    };
    let path = match fs::canonicalize(sp) {
        Ok(p) => p,
        Err(e) => return Response::err(404, &format!("file is no longer in the inbox: {}", e)),
    };
    if !path.starts_with(&inbox) || path == inbox {
        return Response::err(403, "that file is not in the panel inbox");
    }
    match fs::read(&path) {
        Ok(data) if data.len() as u64 <= transfers::MAX_BYTES => {
            Response::bytes(200, "application/octet-stream", data)
        }
        Ok(_) => Response::err(400, "file is too large"),
        Err(e) => Response::err(404, &format!("file is no longer in the inbox: {}", e)),
    }
}

#[derive(Deserialize)]
struct TransferResultReq {
    pc: String,
    id: String,
    ok: bool,
    #[serde(default)]
    saved_path: String,
    #[serde(default)]
    error: String,
}

fn handle_agent_transfer_result(req: &Request, ctx: &Ctx) -> Response {
    let r: TransferResultReq = match serde_json::from_slice(&req.body) {
        Ok(v) => v,
        Err(e) => return Response::err(400, &format!("bad transfer result: {}", e)),
    };
    let pc = r.pc.trim().to_lowercase();
    if pc.is_empty() {
        return Response::err(400, "pc is required");
    }
    if let Err(resp) = agent_pair_check(req, ctx, &pc) {
        return resp;
    }
    let known = match ctx.state.lock() {
        Ok(st) => st.pcs.iter().any(|p| p.id == pc),
        Err(_) => false,
    };
    if !known {
        return Response::err(400, "agent is not registered");
    }
    let now = store::now();
    let mut ts = match ctx.transfers.lock() {
        Ok(ts) => ts,
        Err(_) => return Response::err(500, "transfer lock failed"),
    };
    let Some(pos) = ts
        .items
        .iter()
        .position(|t| t.id == r.id && t.phase == "push" && t.to == pc)
    else {
        // Retry after a lost reply: already applied is success.
        if ts
            .items
            .iter()
            .any(|t| t.id == r.id && t.phase == "push" && t.to == pc && t.status == "done")
        {
            return Response::json(json!({"ok": true}));
        }
        return Response::err(409, "transfer not found for this PC");
    };
    let t_name = ts.items[pos].name.clone();
    let t_from = ts.items[pos].from.clone();
    let t_to = ts.items[pos].to.clone();
    ts.items[pos].updated = now;
    ts.items[pos].ended = Some(now);
    if r.ok {
        ts.items[pos].status = "done".into();
        ts.items[pos].error.clear();
        let sp = r.saved_path.trim();
        ts.items[pos].saved_path = if sp.is_empty() { None } else { Some(sp.to_string()) };
    } else {
        ts.items[pos].status = "failed".into();
        ts.items[pos].error = if r.error.trim().is_empty() {
            "the other PC could not save the file".into()
        } else {
            r.error.chars().take(400).collect()
        };
    }
    let saved_path = ts.items[pos].saved_path.clone().unwrap_or_default();
    transfers::remove_payload(&r.id);
    transfers::prune(&mut ts);
    transfers::save_state(&ts);
    let mut ev = audit::local(
        AuditKind::TransferRecv,
        &pc,
        if r.ok { AuditResult::Ok } else { AuditResult::Error },
        &if r.ok {
            format!("file {} from {} to {} received (saved {})", t_name, t_from, t_to, saved_path)
        } else {
            format!("file {} from {} to {} failed: {}", t_name, t_from, t_to, r.error)
        },
    );
    ev.pc = Some(pc.clone());
    audit::record(&ev);
    Response::json(json!({"ok": true}))
}

#[derive(Deserialize)]
struct TransferDataReq {
    pc: String,
    id: String,
    ok: bool,
    #[serde(default)]
    data: String,
    #[serde(default)]
    error: String,
}

fn handle_agent_transfer_data(req: &Request, ctx: &Ctx) -> Response {
    let r: TransferDataReq = match serde_json::from_slice(&req.body) {
        Ok(v) => v,
        Err(e) => return Response::err(400, &format!("bad transfer data: {}", e)),
    };
    let pc = r.pc.trim().to_lowercase();
    if pc.is_empty() {
        return Response::err(400, "pc is required");
    }
    if let Err(resp) = agent_pair_check(req, ctx, &pc) {
        return resp;
    }
    let known = match ctx.state.lock() {
        Ok(st) => st.pcs.iter().any(|p| p.id == pc),
        Err(_) => false,
    };
    if !known {
        return Response::err(400, "agent is not registered");
    }
    let now = store::now();
    let mut ts = match ctx.transfers.lock() {
        Ok(ts) => ts,
        Err(_) => return Response::err(500, "transfer lock failed"),
    };
    let Some(pos) = ts
        .items
        .iter()
        .position(|t| t.id == r.id && t.phase == "pull" && t.from == pc)
    else {
        // Retry after a lost reply: a relay already moved to the push stage is done.
        if ts
            .items
            .iter()
            .any(|t| t.id == r.id && t.phase == "push" && t.from == pc)
        {
            return Response::json(json!({"ok": true}));
        }
        return Response::err(409, "transfer request not found for this PC");
    };
    let fail = |ts: &mut transfers::TransferState, msg: String| {
        ts.items[pos].status = "failed".into();
        ts.items[pos].error = msg.chars().take(400).collect();
        ts.items[pos].ended = Some(now);
        ts.items[pos].updated = now;
        transfers::prune(ts);
        transfers::save_state(ts);
    };
    if !r.ok {
        let msg = if r.error.trim().is_empty() {
            "could not read the file on that PC".to_string()
        } else {
            r.error.clone()
        };
        let mut ev = audit::local(
            AuditKind::TransferRecv,
            &pc,
            AuditResult::Error,
            &format!("file transfer from {} failed: {}", pc, msg),
        );
        ev.pc = Some(pc.clone());
        audit::record(&ev);
        fail(&mut ts, msg);
        return Response::json(json!({"ok": true}));
    }
    let bytes = match jobs::b64_decode(&r.data) {
        Ok(b) => b,
        Err(_) => {
            fail(&mut ts, "file data was not valid base64".into());
            return Response::json(json!({"ok": true}));
        }
    };
    if bytes.len() as u64 > transfers::MAX_BYTES {
        fail(
            &mut ts,
            format!(
                "File is too large ({} MB). Limit is {} MB.",
                bytes.len() / (1024 * 1024),
                transfers::MAX_BYTES / (1024 * 1024)
            ),
        );
        return Response::json(json!({"ok": true}));
    }
    let to = ts.items[pos].to.clone();
    let name = ts.items[pos].name.clone();
    ts.items[pos].bytes = bytes.len() as u64;
    ts.items[pos].updated = now;
    if to == ctx.local_id {
        match transfers::save_inbox(&r.id, &name, &bytes) {
            Ok(path) => {
                ts.items[pos].status = "done".into();
                ts.items[pos].ended = Some(now);
                ts.items[pos].error.clear();
                ts.items[pos].saved_path = Some(path.display().to_string());
                let mut ev = audit::local(
                    AuditKind::TransferRecv,
                    &pc,
                    AuditResult::Ok,
                    &format!(
                        "file {} from {} received (saved {})",
                        name,
                        pc,
                        path.display()
                    ),
                );
                ev.pc = Some(pc.clone());
                audit::record(&ev);
            }
            Err(e) => fail(&mut ts, e),
        }
    } else {
        match transfers::save_data(&r.id, &bytes) {
            Ok(_) => {
                ts.items[pos].phase = "push".into();
                ts.items[pos].status = "queued".into();
                ts.items[pos].path.clear();
                ts.items[pos].error.clear();
                let mut ev = audit::local(
                    AuditKind::TransferRecv,
                    &pc,
                    AuditResult::Ok,
                    &format!(
                        "file {} ({} bytes) from {} relayed to {}",
                        name,
                        bytes.len(),
                        pc,
                        to
                    ),
                );
                ev.pc = Some(pc.clone());
                audit::record(&ev);
            }
            Err(e) => fail(&mut ts, e),
        }
    }
    transfers::prune(&mut ts);
    transfers::save_state(&ts);
    Response::json(json!({"ok": true}))
}

// ---------------------------------------------------------------------------
// Direct PC-to-PC transfer (chunks over LAN or tailnet, no phone relay)

fn direct_offer_json(o: &direct_transfer::DirectOffer, local_id: &str) -> Value {
    json!({
        "id": o.id,
        "project": o.project,
        "name": o.name,
        "bytes": o.bytes,
        "sha256": o.sha256,
        "from": o.from,
        "to": o.to,
        "direction": if o.from == local_id { "send" } else { "receive" },
        "status": o.status,
        "offset": o.offset,
        "percent": direct_transfer::progress_percent(o.offset, o.bytes),
        "progress": direct_transfer::progress_line(o.offset, o.bytes),
        "created": o.created,
        "updated": o.updated,
        "error": o.error,
        "saved_path": o.saved_path
    })
}

#[derive(Deserialize)]
struct DirectSendReq {
    #[serde(default)]
    project: String,
    path: String,
    to: String,
    #[serde(default)]
    name: String,
}

fn handle_direct_send(req: &Request, ctx: &Ctx) -> Response {
    let r: DirectSendReq = match serde_json::from_slice(&req.body) {
        Ok(v) => v,
        Err(e) => return Response::err(400, &format!("bad direct transfer body: {}", e)),
    };
    let to = r.to.trim().to_lowercase();
    if to.is_empty() {
        return Response::err(400, "to PC is required");
    }
    let project = r.project.trim().to_string();
    if project.is_empty() {
        return Response::err(400, "project is required");
    }
    if project.chars().count() > 120 {
        return Response::err(400, "project name is too long");
    }
    let raw_path = r.path.trim();
    if raw_path.is_empty() {
        return Response::err(400, "file path on this PC is required");
    }
    let now = store::now();
    let (to_name, to_remote, to_online, to_new) = match pc_lookup(ctx, &to, now) {
        Ok(Some(v)) => v,
        Ok(None) => return Response::err(404, &format!("unknown PC: {}", to)),
        Err(e) => return Response::err(500, &e),
    };
    if !to_remote {
        return Response::err(
            400,
            "Choose a paired PC as the target; direct transfer sends from this PC to another PC.",
        );
    }
    if !to_online {
        return Response::err(
            409,
            &format!("{} is offline. Start its agent, then try again.", to_name),
        );
    }
    if !to_new {
        return Response::err(409, &old_agent_msg(&to_name));
    }
    let can_direct = match ctx.state.lock() {
        Ok(st) => st.pcs.iter().any(|p| p.id == to && p.can_direct()),
        Err(_) => false,
    };
    if !can_direct {
        return Response::err(
            409,
            &format!(
                "{} runs an old Bufferx agent and cannot receive direct transfers. On that PC, run the join script again to update the agent.",
                to_name
            ),
        );
    }
    let expanded = direct_transfer::expand_home(raw_path);
    let path = if expanded.is_absolute() {
        expanded
    } else {
        std::env::current_dir()
            .unwrap_or_else(|_| std::path::PathBuf::from("."))
            .join(expanded)
    };
    let meta = match fs::metadata(&path) {
        Ok(m) => m,
        Err(e) => return Response::err(400, &format!("cannot read {}: {}", path.display(), e)),
    };
    if !meta.is_file() {
        return Response::err(400, &format!("not a file: {}", path.display()));
    }
    let raw_name = if r.name.trim().is_empty() {
        path.file_name()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| "file".into())
    } else {
        r.name.trim().to_string()
    };
    let name = transfers::safe_name(&raw_name);
    if let Some(why) = direct_transfer::forbidden_source(&path, &name) {
        return Response::err(400, &format!("refused: {}.", why));
    }
    let guard = copy_transfer_guard(ctx, &project, &path.display().to_string(), "direct", now);
    if !guard.allowed {
        return copy_guard_blocked_response(guard, 409);
    }
    let (sha256, bytes) = match direct_transfer::sha256_file(&path) {
        Ok(v) => v,
        Err(e) => return Response::err(500, &e),
    };
    let dir = direct_transfer::transfer_dir();
    let mut ds = match ctx.direct.lock() {
        Ok(g) => g,
        Err(_) => return Response::err(500, "direct transfer lock failed"),
    };
    let offer = direct_transfer::new_offer(
        &mut ds,
        &project,
        &name,
        &path.display().to_string(),
        bytes,
        &sha256,
        &ctx.local_id,
        &to,
        now,
    );
    direct_transfer::save_offers(&dir, &ds);
    let how = if is_loopback(&ctx.opts.bind) {
        "loopback HTTP"
    } else {
        "LAN/tailnet HTTP"
    };
    audit::log(
        AuditKind::TransferSend,
        "panel",
        AuditResult::Ok,
        &format!(
            "direct transfer {} queued: {} ({}) from {} to {} over {}",
            offer.id,
            offer.name,
            direct_transfer::human_bytes(bytes),
            offer.from,
            offer.to,
            how
        ),
    );
    Response::json(json!({
        "ok": true,
        "offer": direct_offer_json(&offer, &ctx.local_id),
        "message": format!(
            "Queued direct transfer {}: {} ({}) to {}. The PC pulls it over HTTP; no phone or browser carries the file.",
            offer.id,
            offer.name,
            direct_transfer::human_bytes(bytes),
            to_name
        )
    }))
}

fn handle_direct_list(ctx: &Ctx) -> Response {
    let mut items: Vec<direct_transfer::DirectOffer> = match ctx.direct.lock() {
        Ok(ds) => ds.items.clone(),
        Err(_) => Vec::new(),
    };
    items.sort_by(|a, b| b.created.cmp(&a.created));
    Response::json(json!({
        "ok": true,
        "now": store::now(),
        "items": items
            .iter()
            .take(50)
            .map(|o| direct_offer_json(o, &ctx.local_id))
            .collect::<Vec<Value>>()
    }))
}

#[derive(Deserialize)]
struct DirectActionReq {
    id: String,
}

fn handle_direct_action(req: &Request, ctx: &Ctx, action: &str) -> Response {
    let r: DirectActionReq = match serde_json::from_slice(&req.body) {
        Ok(v) => v,
        Err(e) => return Response::err(400, &format!("bad direct transfer body: {}", e)),
    };
    let id = r.id.trim();
    if id.is_empty() {
        return Response::err(400, "id is required");
    }
    let now = store::now();
    let dir = direct_transfer::transfer_dir();
    let mut ds = match ctx.direct.lock() {
        Ok(g) => g,
        Err(_) => return Response::err(500, "direct transfer lock failed"),
    };
    let result = if action == "stop" {
        direct_transfer::stop_offer(&mut ds, id, now)
    } else {
        direct_transfer::resume_offer(&mut ds, id, now)
    };
    match result {
        Ok(offer) => {
            direct_transfer::save_offers(&dir, &ds);
            if action == "stop" {
                audit::log(
                    AuditKind::Stop,
                    "panel",
                    AuditResult::Ok,
                    &format!(
                        "direct transfer {} stopped at {} ({})",
                        offer.id,
                        direct_transfer::progress_line(offer.offset, offer.bytes),
                        offer.name
                    ),
                );
            } else {
                audit::log(
                    AuditKind::TransferSend,
                    "panel",
                    AuditResult::Ok,
                    &format!(
                        "direct transfer {} resumed from {} ({})",
                        offer.id,
                        direct_transfer::progress_line(offer.offset, offer.bytes),
                        offer.name
                    ),
                );
            }
            let msg = if action == "stop" {
                format!(
                    "Direct transfer {} is stopping; the partial file stays on the target PC for resume.",
                    offer.id
                )
            } else {
                format!(
                    "Direct transfer {} is queued again; it resumes from {}.",
                    offer.id,
                    direct_transfer::progress_line(offer.offset, offer.bytes)
                )
            };
            Response::json(json!({"ok": true, "offer": direct_offer_json(&offer, &ctx.local_id), "message": msg}))
        }
        Err(e) => {
            let status = if e.starts_with("unknown") { 404 } else { 409 };
            Response::err(status, &e)
        }
    }
}

fn handle_direct_status(req: &Request, ctx: &Ctx) -> Response {
    let id = query_param(&req.query, "id").unwrap_or_default();
    if id.trim().is_empty() {
        return Response::err(400, "id is required");
    }
    let ds = match ctx.direct.lock() {
        Ok(g) => g,
        Err(_) => return Response::err(500, "direct transfer lock failed"),
    };
    match direct_transfer::find_offer(&ds, id.trim()) {
        Some(o) => Response::json(json!({
            "ok": true,
            "id": o.id,
            "status": o.status,
            "offset": o.offset,
            "bytes": o.bytes
        })),
        None => Response::err(404, &format!("unknown direct transfer: {}", id.trim())),
    }
}

fn handle_direct_chunk(req: &Request, ctx: &Ctx) -> Response {
    let id = query_param(&req.query, "id").unwrap_or_default();
    if id.trim().is_empty() {
        return Response::err(400, "id is required");
    }
    let offset = match query_param(&req.query, "offset") {
        Some(v) => v.trim().parse::<u64>().unwrap_or(u64::MAX),
        None => 0,
    };
    let len = query_param(&req.query, "len")
        .and_then(|v| v.trim().parse::<usize>().ok())
        .unwrap_or(direct_transfer::CHUNK_BYTES)
        .clamp(1, direct_transfer::CHUNK_BYTES);
    let offer = {
        let ds = match ctx.direct.lock() {
            Ok(g) => g,
            Err(_) => return Response::err(500, "direct transfer lock failed"),
        };
        match direct_transfer::find_offer(&ds, id.trim()) {
            Some(o) => o.clone(),
            None => return Response::err(404, &format!("unknown direct transfer: {}", id.trim())),
        }
    };
    match offer.status.as_str() {
        "stopped" => return Response::err(409, "transfer is stopped; resume it first"),
        "done" | "failed" => {
            return Response::err(409, &format!("transfer is already {}", offer.status))
        }
        _ => {}
    }
    let guard = copy_transfer_guard(ctx, &offer.project, &offer.path, "direct", store::now());
    if !guard.allowed {
        return copy_guard_blocked_response(guard, 409);
    }
    if offset > offer.bytes {
        return Response::err(400, "offset is past the end of the file");
    }
    match direct_transfer::read_chunk(std::path::Path::new(&offer.path), offset, len) {
        Ok(bytes) => Response::bytes(200, "application/octet-stream", bytes),
        Err(e) => Response::err(400, &e),
    }
}

#[derive(Deserialize)]
struct DirectProgressReq {
    pc: String,
    id: String,
    status: String,
    #[serde(default)]
    received: u64,
    #[serde(default)]
    saved_path: String,
    #[serde(default)]
    error: String,
}

fn handle_agent_direct_progress(req: &Request, ctx: &Ctx) -> Response {
    let r: DirectProgressReq = match serde_json::from_slice(&req.body) {
        Ok(v) => v,
        Err(e) => return Response::err(400, &format!("bad direct transfer progress: {}", e)),
    };
    let pc = r.pc.trim().to_lowercase();
    if pc.is_empty() {
        return Response::err(400, "pc is required");
    }
    if let Err(resp) = agent_pair_check(req, ctx, &pc) {
        return resp;
    }
    let known = match ctx.state.lock() {
        Ok(st) => st.pcs.iter().any(|p| p.id == pc),
        Err(_) => false,
    };
    if !known {
        return Response::err(400, "agent is not registered");
    }
    let now = store::now();
    let dir = direct_transfer::transfer_dir();
    let mut ds = match ctx.direct.lock() {
        Ok(g) => g,
        Err(_) => return Response::err(500, "direct transfer lock failed"),
    };
    let saved_path = r.saved_path.trim().to_string();
    let result = direct_transfer::apply_progress(
        &mut ds,
        r.id.trim(),
        &pc,
        r.status.trim(),
        r.received,
        &saved_path,
        r.error.trim(),
        now,
    );
    match result {
        Ok(offer) => {
            direct_transfer::save_offers(&dir, &ds);
            if offer.status == "done" {
                let mut ev = audit::local(
                    AuditKind::TransferRecv,
                    &pc,
                    AuditResult::Ok,
                    &format!(
                        "direct file {} ({}) from {} received (saved {})",
                        offer.name,
                        direct_transfer::human_bytes(offer.bytes),
                        offer.from,
                        offer.saved_path
                    ),
                );
                ev.pc = Some(pc.clone());
                audit::record(&ev);
            }
            Response::json(json!({"ok": true, "offer": direct_offer_json(&offer, &ctx.local_id)}))
        }
        Err(e) => {
            let status = if e.starts_with("unknown") { 404 } else { 409 };
            Response::err(status, &e)
        }
    }
}

// ---------------------------------------------------------------------------
// Dashboard state

/// Snapshot of this PC's local profiles for the panel PC. State only: no login
/// tokens, no passwords, no file bodies. Agents send this on register and on
/// every heartbeat so one panel can show accounts from all paired PCs.
pub fn local_profile_snapshots() -> Vec<RemoteProfile> {
    let now = store::now();
    let profiles = store::list().unwrap_or_default();
    let running_map: BTreeMap<String, store::RunState> = launch::running().into_iter().collect();
    let live: Vec<(String, u64)> = running_map
        .iter()
        .map(|(id, rs)| (id.clone(), rs.started))
        .collect();
    let insights = metrics::insights(now, &live);
    let mut out: Vec<RemoteProfile> = Vec::new();
    for (idx, p) in profiles.iter().enumerate() {
        let rs = running_map.get(&p.id);
        let running = rs.is_some();
        let pid = rs.map(|r| r.pid);
        let port = rs.and_then(|r| r.port);
        let started = rs.map(|r| r.started);
        let mem_bytes = match (running, pid) {
            (true, Some(pid)) => proc::tree_memory(pid),
            _ => 0,
        };
        let account_ids = profile_account_ids(&p.id);
        let signed_in = !account_ids.is_empty();
        let tail80 = launch::tail(&p.id, 80);
        let (_log_bytes, _log_modified, recent_errors, last_line) = profile_log_info(&p.id, &tail80);
        let (health, health_text) = if running {
            if port.is_some() {
                ("good", "Running")
            } else {
                ("warn", "Running, waiting for ready line")
            }
        } else if recent_errors > 0 && p.last_started > 0 {
            ("warn", "Stopped after errors in its log")
        } else {
            ("idle", "Stopped")
        };
        let pm = insights.profiles.get(&p.id);
        let last_used = pm
            .and_then(|m| m.last_used)
            .or(if p.last_started > 0 { Some(p.last_started) } else { None });
        out.push(RemoteProfile {
            id: p.id.clone(),
            label: if p.label.trim().is_empty() {
                p.id.clone()
            } else {
                p.label.clone()
            },
            email: p.email.clone(),
            person: p.person.clone(),
            note: p.note.clone(),
            dir: store::dir(&p.id).display().to_string(),
            running,
            signed_in,
            health: health.to_string(),
            health_text: health_text.to_string(),
            pid,
            port,
            started,
            last_started: p.last_started,
            mem_bytes,
            recent_errors,
            last_line: jobs::output_tail(&last_line, 240),
            log_tail: last_lines(&tail80, 10),
            color_index: idx,
            session_secs_today: pm.map(|m| m.session_secs_today).unwrap_or(0),
            sessions: pm.map(|m| m.sessions).unwrap_or(0),
            last_used,
            account_ids,
        });
    }
    out
}

/// Run one profile action on this PC. Used by an agent when the panel PC sends
/// a start, stop, restart, focus or batch request.
pub fn local_profile_action(action: &str, profile: &str) -> Result<String, String> {
    let action = action.trim();
    let profile = profile.trim().to_lowercase();
    if action == "start-all" {
        let (total, started, failed) = run_start_all_local();
        if total == 0 {
            return Ok("No profiles yet.".into());
        }
        return Ok(batch_message("Opened", true, &started, &failed));
    }
    if action == "stop-all" {
        let (stopped, failed) = run_stop_all_local();
        let msg = batch_message("Stopped", false, &stopped, &failed);
        audit::log(
            AuditKind::StopAll,
            "agent",
            if failed.is_empty() { AuditResult::Ok } else { AuditResult::Error },
            &format!(
                "stopped {} profile(s), {} failed: {}",
                stopped.len(),
                failed.len(),
                stopped.join(", ")
            ),
        );
        return Ok(msg);
    }
    if profile.is_empty() || !store::valid_id(&profile) {
        return Err("profile id is missing or not valid".into());
    }
    if !store::exists(&profile) {
        return Err(format!("profile {} was not found on this PC", profile));
    }
    match action {
        "start" => start_profile(&profile),
        "stop" => launch::stop(&profile).map(|m| format!("{}: {}", profile, m)),
        "restart" => {
            launch::stop(&profile)?;
            start_profile(&profile)
        }
        "focus" => {
            let running = launch::running().into_iter().find(|(pid_id, _)| pid_id == &profile);
            let Some((_, rs)) = running else {
                return Err("That profile is not running. Start it first.".into());
            };
            if proc::focus(rs.pid) {
                Ok(format!("{}: brought its window to the front", profile))
            } else if cfg!(windows) {
                Err("No visible window found for that profile yet. Wait for it to finish loading, then try again.".into())
            } else {
                Err("Bringing a window to the front is not available on this PC yet. Use the taskbar.".into())
            }
        }
        _ => Err("unknown profile action".into()),
    }
}

fn profile_account_ids(id: &str) -> Vec<String> {
    let path = store::state_file(id);
    let text = match fs::read_to_string(path) {
        Ok(t) => t,
        Err(_) => return Vec::new(),
    };
    let v: Value = match serde_json::from_str(&text) {
        Ok(v) => v,
        Err(_) => return Vec::new(),
    };
    let mut out: Vec<String> = Vec::new();
    if let Some(projects) = v.get("projects").and_then(|p| p.as_object()) {
        for rec in projects.values() {
            if let Some(a) = rec.get("accountId").and_then(|x| x.as_str()) {
                let short: String = a.chars().take(8).collect();
                let label = if a.len() > 8 { format!("{}…", short) } else { short };
                if !out.contains(&label) {
                    out.push(label);
                }
            }
        }
    }
    out
}

fn profile_log_info(id: &str, tail: &str) -> (u64, u64, u64, String) {
    let path = store::log_path(id);
    let meta = match fs::metadata(&path) {
        Ok(m) => m,
        Err(_) => return (0, 0, 0, String::new()),
    };
    let modified = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let errors = tail
        .lines()
        .filter(|l| {
            let s = l.to_lowercase();
            s.contains("error") || s.contains("fatal") || s.contains("exception")
        })
        .count() as u64;
    let last_line = tail.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("").trim().to_string();
    (meta.len(), modified, errors, last_line)
}

fn last_lines(text: &str, n: usize) -> String {
    let lines: Vec<&str> = text.lines().collect();
    let skip = lines.len().saturating_sub(n);
    lines[skip..].join("\n")
}

fn secs_of_day(now: u64) -> u64 {
    now % 86_400
}

fn job_json(st: &CoordState, j: &Job, now: u64) -> Value {
    let wait: Option<WaitInfo> = if j.status == "queued" {
        Some(jobs::wait_info(st, j, now))
    } else {
        None
    };
    let elapsed = if j.status == "running" {
        j.started.map(|s| now.saturating_sub(s))
    } else {
        None
    };
    json!({
        "id": j.id,
        "title": j.title,
        "command": j.command,
        "target": j.target,
        "require": j.require,
        "project": j.project,
        "root": j.root,
        "send_files": j.send_files,
        "status": j.status,
        "created": j.created,
        "started": j.started,
        "ended": j.ended,
        "pc": j.pc,
        "exit_code": j.exit_code,
        "output": jobs::output_tail(&j.output, 1600),
        "error": j.error,
        "duration_secs": j.duration_secs,
        "attempts": j.attempts,
        "returned_paths": j.returned_paths,
        "apply_state": j.apply_state,
        "wait": wait,
        "elapsed_secs": elapsed
    })
}

static LOCAL_STATS: Mutex<Option<pcstats::Sampler>> = Mutex::new(None);

fn local_stats() -> pcstats::PcStats {
    let mut guard = LOCAL_STATS.lock().unwrap_or_else(|e| e.into_inner());
    if guard.is_none() {
        *guard = Some(pcstats::Sampler::new());
    }
    guard.as_mut().map(|s| s.sample()).unwrap_or_default()
}

fn pc_json(pc: &PcInfo, st: &CoordState, now: u64, local_id: &str) -> Value {
    let current_title = pc.current_job.as_ref().and_then(|jid| {
        st.jobs.iter().find(|j| &j.id == jid).map(|j| j.title.clone())
    });
    let stats = if pc.id == local_id { local_stats() } else { pc.stats.clone() };
    let stats_updated = stats.updated;
    json!({
        "stats": stats,
        "stats_updated": stats_updated,
        "id": pc.id,
        "name": pc.name,
        "os": pc.os,
        "arch": pc.arch,
        "cpu": pc.cpu,
        "ram_gb": pc.ram_gb,
        "capacity": pc.capacity,
        "tags": pc.tags,
        "version": pc.version,
        "caps": pc.caps,
        "can_transfer": pc.can_transfer(),
        "can_profiles": pc.can_profiles(),
        "profile_count": pc.profiles.len(),
        "ip": pc.ip,
        "remote": pc.remote,
        "local": pc.id == local_id,
        "online": pc.online(now),
        "registered": pc.registered,
        "last_seen": pc.last_seen,
        "current_job": pc.current_job,
        "current_title": current_title,
        "jobs_done": pc.jobs_done,
        "jobs_failed": pc.jobs_failed,
        "avg_secs": pc.avg_secs
    })
}

fn build_state(ctx: &Ctx) -> Result<Value, String> {
    let now = store::now();
    sweep_profile_actions(ctx, now);

    // ---- profiles
    let profiles = store::list().unwrap_or_default();
    let running_map: BTreeMap<String, store::RunState> = launch::running().into_iter().collect();
    let live: Vec<(String, u64)> = running_map
        .iter()
        .map(|(id, rs)| (id.clone(), rs.started))
        .collect();
    let insights = metrics::insights(now, &live);
    let exe_ok = launch::exe().is_ok();

    let mut profiles_json: Vec<Value> = Vec::new();
    let mut attention: Vec<Value> = Vec::new();
    if !exe_ok {
        attention.push(json!({
            "kind": "error",
            "title": "Freebuff app not found",
            "detail": "Set FREEBUFF_EXE to the full path of Freebuff.exe. Sign in and start need it."
        }));
    }
    let mut signed_in_count = 0u64;
    for (idx, p) in profiles.iter().enumerate() {
        let rs = running_map.get(&p.id);
        let running = rs.is_some();
        let pid = rs.map(|r| r.pid);
        let port = rs.and_then(|r| r.port);
        let started = rs.map(|r| r.started);
        let uptime_secs = started.map(|s| now.saturating_sub(s));
        let mem = match (running, pid) {
            (true, Some(pid)) => proc::tree_memory(pid),
            _ => 0,
        };
        let account_ids = profile_account_ids(&p.id);
        let signed_in = !account_ids.is_empty();
        if signed_in {
            signed_in_count += 1;
        }
        let tail80 = launch::tail(&p.id, 80);
        let (log_bytes, log_modified, recent_errors, last_line) = profile_log_info(&p.id, &tail80);
        let log_age_secs = if log_modified > 0 { Some(now.saturating_sub(log_modified)) } else { None };
        let (health, health_text) = if running {
            if port.is_some() {
                ("good", "Running")
            } else {
                ("warn", "Running, waiting for ready line")
            }
        } else if recent_errors > 0 && p.last_started > 0 && log_age_secs.unwrap_or(0) < 3600 {
            ("warn", "Stopped after errors in its log")
        } else {
            ("idle", "Stopped")
        };
        if health == "warn" {
            attention.push(json!({
                "kind": "warn",
                "profile_id": p.id,
                "title": format!("{} needs a look", if p.label.is_empty() { &p.id } else { &p.label }),
                "detail": health_text
            }));
        }
        if !signed_in && !running {
            attention.push(json!({
                "kind": "info",
                "profile_id": p.id,
                "title": format!("{} is not signed in", if p.label.is_empty() { &p.id } else { &p.label }),
                "detail": "Start it and sign in once in the real Freebuff window. Bufferx never stores the password."
            }));
        }
        if !running {
            if let Err(reason) = crate::policy::check_profile_start(p) {
                attention.push(json!({
                    "kind": "warn",
                    "profile_id": p.id,
                    "title": format!("{} is blocked", if p.label.is_empty() { &p.id } else { &p.label }),
                    "detail": reason
                }));
            }
        }
        let pm = insights.profiles.get(&p.id);
        let sessions = pm.map(|m| m.sessions).unwrap_or(0);
        let session_secs_total = pm.map(|m| m.session_secs_total).unwrap_or(0);
        let session_secs_today = pm.map(|m| m.session_secs_today).unwrap_or(0);
        let session_secs_7d = pm.map(|m| m.session_secs_7d).unwrap_or(0);
        let daily_secs = pm.map(|m| m.daily_secs.clone()).unwrap_or_else(|| vec![0; metrics::WINDOW_DAYS]);
        let avg_start_secs = pm.and_then(|m| m.avg_start_secs);
        let last_used = pm.and_then(|m| m.last_used).or(if p.last_started > 0 { Some(p.last_started) } else { None });
        let display = if p.label.trim().is_empty() { p.id.clone() } else { p.label.clone() };
        profiles_json.push(json!({
            "id": p.id,
            "label": display,
            "email": p.email,
            "person": p.person,
            "note": p.note,
            "dir": store::dir(&p.id).display().to_string(),
            "created": p.created,
            "last_started": p.last_started,
            "running": running,
            "state": if running { "running" } else { "stopped" },
            "pid": pid,
            "port": port,
            "started": started,
            "uptime_secs": uptime_secs,
            "mem_bytes": mem,
            "signed_in": signed_in,
            "account_ids": account_ids,
            "health": health,
            "health_text": health_text,
            "log_bytes": log_bytes,
            "log_age_secs": log_age_secs,
            "recent_errors": recent_errors,
            "last_line": jobs::output_tail(&last_line, 240),
            "log_tail": last_lines(&tail80, 10),
            "color_index": idx,
            "sessions": sessions,
            "session_secs_total": session_secs_total,
            "session_secs_today": session_secs_today,
            "session_secs_7d": session_secs_7d,
            "daily_secs": daily_secs,
            "avg_start_secs": avg_start_secs,
            "last_used": last_used
        }));
    }

    if running_map.len() >= max_copies() {
        attention.push(json!({
            "kind": "warn",
            "title": format!("Copy cap reached ({})", max_copies()),
            "detail": "Stop one profile before starting another, or raise FBX_MAX."
        }));
    }

    // ---- coordinator state
    let profile_notes: BTreeMap<String, ProfileNote> = ctx
        .profile_notes
        .lock()
        .map(|m| m.clone())
        .unwrap_or_default();
    let pending_actions: Vec<(String, String, String)> = ctx
        .profile_actions
        .lock()
        .map(|q| {
            q.iter()
                .filter(|a| now.saturating_sub(a.created) < 300)
                .map(|a| (a.pc.clone(), a.profile.clone(), a.action.clone()))
                .collect()
        })
        .unwrap_or_default();
    let registry_maps = files::load_all();
    let live_records = crate::live_copy::load_all();
    let (jobs_json, pcs_json, queue_info, outcomes, online_pcs, offline_remote, remote_profiles_json, pc_totals) = {
        let mut st = ctx.state.lock().map_err(|_| "state lock failed".to_string())?;
        let before = st.updated;
        jobs::requeue_stale(&mut st, now);
        if st.updated != before {
            jobs::save_state(&st);
        }
        let jobs_view: Vec<Value> = st.jobs.iter().rev().take(60).map(|j| job_json(&st, j, now)).collect();
        let registry = pc_registry::build_list(&st, &registry_maps, &live_records, &ctx.local_id, now);
        let mut pcs_view: Vec<Value> = Vec::new();
        for entry in &registry.pcs {
            let mut row = match st.pcs.iter().find(|p| p.id.eq_ignore_ascii_case(&entry.id)) {
                Some(p) => pc_json(p, &st, now, &ctx.local_id),
                None => json!({
                    "stats": pcstats::PcStats::default(),
                    "stats_updated": 0,
                    "id": entry.id,
                    "name": entry.name,
                    "os": entry.os,
                    "arch": entry.arch,
                    "cpu": "",
                    "ram_gb": 0.0,
                    "capacity": jobs::PcCapacity::default(),
                    "tags": entry.tags,
                    "version": entry.version,
                    "caps": Vec::<String>::new(),
                    "can_transfer": true,
                    "can_profiles": true,
                    "profile_count": 0,
                    "ip": entry.ip,
                    "remote": entry.remote,
                    "local": entry.local,
                    "online": entry.online,
                    "registered": 0,
                    "last_seen": entry.last_seen,
                    "current_job": Value::Null,
                    "current_title": "",
                    "jobs_done": 0,
                    "jobs_failed": 0,
                    "avg_secs": Value::Null
                }),
            };
            if let Some(obj) = row.as_object_mut() {
                obj.insert("state".into(), json!(entry.state));
                obj.insert("state_text".into(), json!(entry.state_text));
                obj.insert("map_only".into(), json!(entry.map_only));
                obj.insert("copies".into(), json!(entry.copies));
                obj.insert("copies_count".into(), json!(entry.copies_count));
                obj.insert("copies_bytes".into(), json!(entry.copies_bytes));
                obj.insert("last_sync".into(), json!(entry.last_sync));
            }
            pcs_view.push(row);
        }
        let pc_totals = serde_json::to_value(&registry.totals).unwrap_or_else(|_| json!({}));
        let mut remote_profiles: Vec<Value> = Vec::new();
        for pc in st.pcs.iter().filter(|p| p.remote && p.can_profiles()) {
            let pc_online = pc.online(now);
            for rp in &pc.profiles {
                let key = format!("{}::{}", pc.id, rp.id);
                let batch_key = format!("{}::*", pc.id);
                let own_note = profile_notes.get(&key);
                let batch_note = profile_notes.get(&batch_key);
                let note = match (own_note, batch_note) {
                    (Some(n), Some(b)) => Some(if n.at >= b.at { n } else { b }),
                    (Some(n), None) => Some(n),
                    (None, Some(b)) => Some(b),
                    (None, None) => None,
                };
                let pending_action = pending_actions
                    .iter()
                    .find(|(apc, aprof, _)| apc == &pc.id && (aprof == &rp.id || aprof == "*"))
                    .map(|(_, _, a)| a.clone());
                let display = if rp.label.trim().is_empty() {
                    rp.id.as_str()
                } else {
                    rp.label.as_str()
                };
                if rp.health == "warn" {
                    attention.push(json!({
                        "kind": "warn",
                        "profile_id": rp.id,
                        "profile_key": key,
                        "pc": pc.id,
                        "title": format!("{} on {} needs a look", display, pc.name),
                        "detail": rp.health_text
                    }));
                } else if !rp.signed_in && !rp.running {
                    attention.push(json!({
                        "kind": "info",
                        "profile_id": rp.id,
                        "profile_key": key,
                        "pc": pc.id,
                        "title": format!("{} on {} is not signed in", display, pc.name),
                        "detail": "Start it there and sign in once in the real Freebuff window. Bufferx never stores the password."
                    }));
                }
                remote_profiles.push(json!({
                    "id": rp.id,
                    "label": if rp.label.trim().is_empty() { rp.id.clone() } else { rp.label.clone() },
                    "remote": true,
                    "pc": pc.id,
                    "pc_name": pc.name,
                    "online": pc_online,
                    "key": key,
                    "email": rp.email,
                    "person": rp.person,
                    "note": rp.note,
                    "dir": rp.dir,
                    "running": rp.running,
                    "state": if rp.running { "running" } else { "stopped" },
                    "pid": rp.pid,
                    "port": rp.port,
                    "started": rp.started,
                    "uptime_secs": rp.started.map(|s| now.saturating_sub(s)),
                    "mem_bytes": rp.mem_bytes,
                    "signed_in": rp.signed_in,
                    "account_ids": rp.account_ids,
                    "health": rp.health,
                    "health_text": rp.health_text,
                    "recent_errors": rp.recent_errors,
                    "last_line": rp.last_line,
                    "log_tail": rp.log_tail,
                    "color_index": rp.color_index,
                    "sessions": rp.sessions,
                    "session_secs_total": 0,
                    "session_secs_today": rp.session_secs_today,
                    "session_secs_7d": 0,
                    "daily_secs": Vec::<u64>::new(),
                    "avg_start_secs": Value::Null,
                    "last_used": rp.last_used,
                    "last_started": rp.last_started,
                    "last_action_ok": note.map(|n| n.ok),
                    "last_action_msg": note.map(|n| n.message.clone()),
                    "last_action_at": note.map(|n| n.at),
                    "pending_action": pending_action
                }));
            }
        }
        let queued: Vec<&Job> = st.jobs.iter().filter(|j| j.status == "queued").collect();
        let (next_eta, next_basis, next_id) = match queued.first() {
            Some(j) => {
                let w = jobs::wait_info(&st, j, now);
                (w.estimate_secs, Some(w.basis), Some(j.id.clone()))
            }
            None => (None, None, None),
        };
        let mut done = 0u64;
        let mut failed = 0u64;
        let mut running = 0u64;
        let mut queued_n = 0u64;
        let mut canceled = 0u64;
        for j in &st.jobs {
            match j.status.as_str() {
                "done" => done += 1,
                "failed" => failed += 1,
                "running" => running += 1,
                "queued" => queued_n += 1,
                "canceled" => canceled += 1,
                _ => {}
            }
        }
        for j in st.jobs.iter().filter(|j| j.status == "failed").take(1) {
            attention.push(json!({
                "kind": "error",
                "title": format!("Job {} failed", j.id),
                "detail": j.error.clone().unwrap_or_else(|| j.title.clone())
            }));
        }
        let online_pcs = st.pcs.iter().filter(|p| p.online(now)).count();
        let offline_remote: Vec<(String, String, u64)> = st
            .pcs
            .iter()
            .filter(|p| p.remote && !p.online(now))
            .map(|p| (p.name.clone(), p.id.clone(), p.last_seen))
            .collect();
        (
            jobs_view,
            pcs_view,
            json!({
                "queued": queued_n,
                "running": running,
                "next_eta_secs": next_eta,
                "next_basis": next_basis,
                "next_id": next_id
            }),
            json!({"done": done, "failed": failed, "running": running, "queued": queued_n, "canceled": canceled}),
            online_pcs,
            offline_remote,
            remote_profiles,
            pc_totals,
        )
    };

    for (name, _id, last_seen) in offline_remote {
        attention.push(json!({
            "kind": "warn",
            "title": format!("{} is offline", name),
            "detail": format!("Last seen {}s ago. Start fbx agent there to send work again.", now.saturating_sub(last_seen))
        }));
    }
    if queue_info["queued"].as_u64().unwrap_or(0) > 0 {
        attention.push(json!({
            "kind": "info",
            "title": format!("{} job(s) waiting", queue_info["queued"]),
            "detail": queue_info["next_basis"].as_str().unwrap_or("").to_string()
        }));
    }

    // ---- files
    let fsum = files::summary();
    if fsum.generated > 0 && now.saturating_sub(fsum.generated) > 7 * 86400 {
        attention.push(json!({
            "kind": "warn",
            "title": "File map is stale",
            "detail": "Run fbx files scan on this PC, or restart the agent with --scan, to refresh the map."
        }));
    }
    let roots_json: Vec<Value> = fsum
        .roots
        .iter()
        .map(|r| {
            json!({
                "pc": r.pc, "project": r.project, "root": r.root,
                "files": r.files, "bytes": r.bytes, "truncated": r.truncated, "scanned": r.scanned
            })
        })
        .collect();
    let ext_json: Vec<Value> = fsum
        .extensions
        .iter()
        .map(|(ext, n)| json!({"ext": ext, "files": n}))
        .collect();

    // ---- charts data
    let daily_json: Vec<Value> = insights
        .daily
        .iter()
        .map(|d| {
            json!({
                "day": d.day, "ts": d.ts, "session_secs": d.session_secs, "sessions": d.sessions,
                "launches": d.launches, "jobs_done": d.jobs_done, "jobs_failed": d.jobs_failed
            })
        })
        .collect();
    let mut account_share: Vec<(String, String, u64)> = profiles
        .iter()
        .map(|p| {
            let secs = insights
                .profiles
                .get(&p.id)
                .map(|m| m.daily_secs.iter().sum::<u64>())
                .unwrap_or(0);
            (
                p.id.clone(),
                if p.label.trim().is_empty() { p.id.clone() } else { p.label.clone() },
                secs,
            )
        })
        .collect();
    account_share.sort_by(|a, b| b.2.cmp(&a.2));
    let share_json: Vec<Value> = account_share
        .iter()
        .map(|(id, label, secs)| json!({"id": id, "label": label, "secs": secs}))
        .collect();

    let loopback = is_loopback(&ctx.opts.bind);
    let ip_for_agent = if loopback {
        String::new()
    } else {
        lan_ip().unwrap_or_else(|| ctx.opts.bind.clone())
    };
    let url_for_agent = if loopback {
        String::new()
    } else {
        format!("http://{}:{}", ip_for_agent, ctx.port)
    };

    // Clean up: some jobs older than 60 are not shown; totals still in insights.
    Ok(json!({
        "ok": true,
        "now": now,
        "secs_of_day": secs_of_day(now),
        "meta": {
            "app": "Bufferx",
            "version": env!("CARGO_PKG_VERSION"),
            "token_required": !ctx.opts.token.is_empty(),
            "loopback": loopback,
            "url_for_agent": url_for_agent,
            "local_pc_id": ctx.local_id,
            "local_name": ctx.local_name,
            "local_tags": ctx.local_tags,
            "freebuff_exe_ok": exe_ok,
            "max_copies": max_copies(),
            "window_days": metrics::WINDOW_DAYS
        },
        "machine": {
            "name": ctx.machine.name, "os": ctx.machine.os, "arch": ctx.machine.arch,
            "cpu": ctx.machine.cpu, "ram_gb": ctx.machine.ram_gb, "user": ctx.machine.user
        },
        "profiles": profiles_json,
        "remote_profiles": remote_profiles_json,
        "signed_in_count": signed_in_count,
        "insights": {
            "tracking_since": insights.tracking_since,
            "total_sessions": insights.total_sessions,
            "total_session_secs": insights.total_session_secs,
            "today_session_secs": insights.today_session_secs,
            "week_session_secs": insights.week_session_secs,
            "launches": insights.launches,
            "ready": insights.ready,
            "failures": insights.failures,
            "avg_start_secs": insights.avg_start_secs,
            "success_rate": insights.success_rate,
            "jobs_done": insights.jobs_done,
            "jobs_failed": insights.jobs_failed,
            "jobs_avg_secs": insights.jobs_avg_secs,
            "streak_days": insights.streak_days,
            "active_days": insights.active_days,
            "daily": daily_json,
            "account_share": share_json
        },
        "queue": queue_info,
        "outcomes": outcomes,
        "jobs": jobs_json,
        "tasks": tasks::load_all(),
        "pcs": pcs_json,
        "online_pcs": online_pcs,
        "pc_totals": pc_totals,
        "filemap": {
            "generated": fsum.generated,
            "maps": fsum.maps,
            "pcs": fsum.pcs,
            "total_files": fsum.total_files,
            "total_bytes": fsum.total_bytes,
            "truncated_roots": fsum.truncated_roots,
            "roots": roots_json,
            "extensions": ext_json
        },
        "attention": attention
    }))
}

// ---------------------------------------------------------------------------
// Tiny HTTP client (used by the CLI and the agent)

pub fn http_json(method: &str, url: &str, body: Option<&Value>, token: Option<&str>) -> Result<(u16, Value), String> {
    http_json_with_pair(method, url, body, token, None)
}

fn http_json_with_pair(
    method: &str,
    url: &str,
    body: Option<&Value>,
    token: Option<&str>,
    pair_token: Option<&str>,
) -> Result<(u16, Value), String> {
    let rest = url
        .strip_prefix("http://")
        .ok_or_else(|| "only http:// URLs are supported".to_string())?;
    let (hostport, path) = match rest.find('/') {
        Some(i) => (&rest[..i], &rest[i..]),
        None => (rest, "/"),
    };
    let addr = if hostport.contains(':') {
        hostport.to_string()
    } else {
        format!("{}:80", hostport)
    };
    let mut stream = TcpStream::connect(&addr).map_err(|e| format!("cannot reach {}: {}", addr, e))?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(180)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(30)));
    let payload = body.map(|v| serde_json::to_string(v).unwrap_or_default()).unwrap_or_default();
    let mut req = format!(
        "{} {} HTTP/1.1\r\nHost: {}\r\nAccept: application/json\r\nConnection: close\r\nContent-Length: {}\r\n",
        method,
        path,
        hostport,
        payload.len()
    );
    if body.is_some() {
        req.push_str("Content-Type: application/json\r\n");
    }
    if let Some(t) = token {
        if !t.is_empty() {
            req.push_str(&format!("X-FBX-Token: {}\r\n", t));
        }
    }
    if let Some(t) = pair_token {
        if !t.is_empty() {
            req.push_str(&format!("X-FBX-Pair-Token: {}\r\n", t));
        }
    }
    req.push_str("\r\n");
    req.push_str(&payload);
    stream.write_all(req.as_bytes()).map_err(|e| e.to_string())?;
    let mut raw: Vec<u8> = Vec::new();
    stream.read_to_end(&mut raw).map_err(|e| e.to_string())?;
    let split = find_bytes(&raw, b"\r\n\r\n").ok_or_else(|| "bad HTTP response".to_string())?;
    let head = String::from_utf8_lossy(&raw[..split]).to_string();
    let status: u16 = head
        .lines()
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    let body_bytes = &raw[split + 4..];
    if status == 204 || body_bytes.is_empty() {
        return Ok((status, Value::Null));
    }
    let v = serde_json::from_slice::<Value>(body_bytes).unwrap_or(Value::Null);
    Ok((status, v))
}

pub fn http_post(url: &str, body: &Value, token: Option<&str>) -> Result<(u16, Value), String> {
    http_json("POST", url, Some(body), token)
}

/// Agent call with both the panel token and this PC's pairing token.
pub fn http_post_pair(
    url: &str,
    body: &Value,
    token: Option<&str>,
    pair_token: Option<&str>,
) -> Result<(u16, Value), String> {
    http_json_with_pair("POST", url, Some(body), token, pair_token)
}

pub fn http_get(url: &str, token: Option<&str>) -> Result<(u16, Value), String> {
    http_json("GET", url, None, token)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn register_stores_spec_tools_and_capacity() {
        let body = json!({
            "id": "agent1",
            "name": "Agent One",
            "spec": {"os": "linux", "arch": "aarch64", "cpu": "ARM CPU", "ram_gb": 32.0},
            "os": "old-os",
            "arch": "old-arch",
            "cpu": "Old CPU",
            "ram_gb": 1.0,
            "tools": ["Git", "rust", "git", "bad tool!"],
            "capacity": {"max_copies": 6, "disk_floor_gb": 10.0, "mem_warn_gb": 3.0},
            "tags": ["hub"]
        });
        let r: RegisterReq = serde_json::from_value(body).unwrap();
        let mut pc: PcInfo = serde_json::from_value(json!({"id": "agent1", "name": "Agent One"})).unwrap();
        pc.tags = r.tags.clone();
        pc.stats = r.stats.clone();
        apply_register_spec(&mut pc, &r);
        merge_register_tools(&mut pc, &r.tools);
        pc.capacity = register_capacity(&r);
        assert_eq!(pc.os, "linux");
        assert_eq!(pc.arch, "aarch64");
        assert_eq!(pc.cpu, "ARM CPU");
        assert_eq!(pc.ram_gb, 32.0);
        assert_eq!(pc.tags, vec!["hub".to_string(), "git".to_string(), "rust".to_string()]);
        assert_eq!(pc.stats.tools, vec!["git".to_string(), "rust".to_string()]);
        assert_eq!(pc.capacity.max_copies, 6);
        assert_eq!(pc.capacity.disk_floor_gb, 10.0);
        assert_eq!(pc.capacity.mem_warn_gb, 3.0);
        let st = crate::jobs::CoordState {
            version: 1,
            local_pc: "local".into(),
            next_job: 1,
            jobs: Vec::new(),
            pcs: Vec::new(),
            updated: 0,
        };
        let state = pc_json(&pc, &st, 10, "local");
        assert_eq!(state["capacity"]["max_copies"], 6);
        // Old agents without spec/capacity keep their top-level fields and defaults.
        let old: RegisterReq = serde_json::from_value(json!({
            "id": "old", "os": "windows", "cpu": "Old", "ram_gb": 8.0
        }))
        .unwrap();
        let mut opc: PcInfo = serde_json::from_value(json!({"id": "old", "name": "Old"})).unwrap();
        apply_register_spec(&mut opc, &old);
        opc.capacity = register_capacity(&old);
        assert_eq!(opc.os, "windows");
        assert_eq!(opc.cpu, "Old");
        assert_eq!(opc.capacity.max_copies, jobs::PcCapacity::default().max_copies);
    }

    #[test]
    fn revoked_pc_drops_from_state_and_job_requeues() {
        let job: Job = serde_json::from_value(json!({
            "id": "J001", "title": "t", "command": "echo hi", "status": "running",
            "created": 100, "pc": "pc1", "started": 110
        }))
        .unwrap();
        let mut remote: PcInfo = serde_json::from_value(json!({
            "id": "pc1", "name": "PC One", "remote": true, "last_seen": 120, "current_job": "J001"
        }))
        .unwrap();
        remote.remote = true;
        let local = jobs::local_pc("local", "Local PC", vec![], "CPU", 16.0);
        let mut st = CoordState {
            version: 1,
            local_pc: "local".into(),
            next_job: 2,
            jobs: vec![job],
            pcs: vec![local, remote],
            updated: 0,
        };
        drop_revoked_pc(&mut st, "pc1", 200);
        assert!(!st.pcs.iter().any(|p| p.id == "pc1"));
        assert!(st.pcs.iter().any(|p| p.id == "local"));
        assert_eq!(st.jobs[0].status, "queued");
        assert_eq!(st.jobs[0].pc, None);
    }

    #[test]
    fn lan_base_and_url_encoding() {
        assert_eq!(lan_base_for("127.0.0.1", 8788, Some("10.0.0.168".into())), None);
        assert_eq!(
            lan_base_for("0.0.0.0", 8788, Some("10.0.0.168".into())).as_deref(),
            Some("http://10.0.0.168:8788")
        );
        assert_eq!(lan_base_for("0.0.0.0", 8788, None), None);
        assert_eq!(lan_base_for("192.168.1.5", 8790, None).as_deref(), Some("http://192.168.1.5:8790"));
        assert_eq!(url_encode_component("a b&c"), "a%20b%26c");
        assert_eq!(html_escape("<a & \"b\">"), "&lt;a &amp; &quot;b&quot;&gt;");
    }

    #[test]
    fn join_token_rules() {
        assert!(!token_matches("", None, None));
        assert!(!token_matches("", Some(""), Some("")));
        assert!(token_matches("abc123", Some("abc123"), None));
        assert!(token_matches("abc123", None, Some("abc123")));
        assert!(!token_matches("abc123", Some("wrong"), Some("wrong")));
        assert!(!token_matches("abc123", None, None));
        assert!(secure_eq("abc123", "abc123"));
        assert!(!secure_eq("abc123", "abc124"));
        assert!(!secure_eq("abc123", "abc"));
        assert_eq!(join_link("http://10.0.0.168:8788", "a b"), "http://10.0.0.168:8788/join?token=a%20b");
    }

    #[test]
    fn short_join_code_and_link() {
        let code = random_join_code();
        assert_eq!(code.len(), 8);
        assert!(code.chars().all(|c| c.is_ascii_digit()));
        assert_eq!(
            short_join_link("http://10.0.0.168:8788", "12345678"),
            "http://10.0.0.168:8788/j/12345678"
        );
        assert!(join_code_ok("12345678", "12345678"));
        assert!(!join_code_ok("12345678", "12345679"));
        assert!(!join_code_ok("", ""));
    }

    #[test]
    fn join_code_rotates_when_due() {
        let mut jc = JoinCode {
            code: "12345678".to_string(),
            expires: 100,
        };
        assert_eq!(rotate_join_code_if_due(&mut jc, 99), None);
        assert_eq!(jc.code, "12345678");
        let fresh = rotate_join_code_if_due(&mut jc, 100).expect("code should rotate");
        assert_eq!(fresh.len(), 8);
        assert!(fresh.chars().all(|c| c.is_ascii_digit()));
        assert_eq!(jc.expires, 100 + JOIN_CODE_TTL_SECS);
    }

    #[test]
    fn post_guard_requires_json_and_same_origin() {
        let make = |method: &str, ct: Option<&str>, host: Option<&str>, origin: Option<&str>| {
            let mut headers = BTreeMap::new();
            if let Some(v) = ct {
                headers.insert("content-type".to_string(), v.to_string());
            }
            if let Some(v) = host {
                headers.insert("host".to_string(), v.to_string());
            }
            if let Some(v) = origin {
                headers.insert("origin".to_string(), v.to_string());
            }
            Request {
                method: method.to_string(),
                path: "/api/jobs".to_string(),
                query: String::new(),
                headers,
                body: Vec::new(),
                peer: "127.0.0.1".to_string(),
            }
        };
        assert!(post_guard(&make("GET", None, Some("127.0.0.1:8787"), None)).is_none());
        assert!(post_guard(&make("POST", Some("application/json"), Some("127.0.0.1:8787"), None)).is_none());
        assert!(post_guard(&make(
            "POST",
            Some("application/json; charset=utf-8"),
            Some("192.168.1.20:8788"),
            Some("http://192.168.1.20:8788")
        ))
        .is_none());
        assert_eq!(post_guard(&make("POST", None, Some("127.0.0.1:8787"), None)).unwrap().status, 415);
        assert_eq!(
            post_guard(&make("POST", Some("text/plain"), Some("127.0.0.1:8787"), Some("http://evil.example")))
                .unwrap()
                .status,
            415
        );
        assert_eq!(
            post_guard(&make("POST", Some("application/json"), Some("127.0.0.1:8787"), Some("http://evil.example")))
                .unwrap()
                .status,
            403
        );
        assert_eq!(
            post_guard(&make("POST", Some("application/json"), None, Some("http://127.0.0.1:8787")))
                .unwrap()
                .status,
            403
        );
        assert_eq!(
            post_guard(&make("POST", Some("application/json"), Some("127.0.0.1:8787"), Some("null")))
                .unwrap()
                .status,
            403
        );
    }

    #[test]
    fn windows_join_script_is_complete() {
        let s = windows_join_script("http://10.0.0.168:8788", "abc123", "join-xyz").unwrap();
        assert!(s.contains("curl.exe -fsSL"));
        assert!(s.contains("http://10.0.0.168:8788/join/fbx.exe?token=abc123"));
        assert!(s.contains("agent --coord \"%FBX_URL%\" --token \"%FBX_TOKEN%\" --join-token \"%FBX_JOIN_TOKEN%\""));
        assert!(s.contains("set \"FBX_JOIN_TOKEN=join-xyz\""));
        assert!(s.contains("no profiles folder here"));
        assert!(s.contains("\r\n"));
        assert!(windows_join_script("http://10.0.0.168:8788", "bad\"token", "join-xyz").is_err());
    }

    #[test]
    fn cache_fresh_uses_timestamp_and_ttl() {
        assert!(!cache_fresh(100, 0, 15));
        assert!(cache_fresh(100, 86, 15));
        assert!(!cache_fresh(100, 85, 15));
        assert!(cache_fresh(10, 20, 15));
    }

    #[test]
    fn hub_install_script_is_complete() {
        let s = hub_install_script("http://10.0.0.168:8788", "abc123", "join-xyz");
        assert!(s.starts_with("#!/bin/sh"));
        assert!(s.contains("JOIN_TOKEN='join-xyz'"));
        assert!(s.contains("--join-token \"$JOIN_TOKEN\""));
        assert!(s.contains("curl -fsSL \"$BASE/join/fbx-linux?token=$TOKEN\""));
        assert!(s.contains("~/.local/bin") || s.contains("$HOME/.local/bin"));
        assert!(s.contains("systemctl --user enable fbx-agent.service"));
        assert!(s.contains("systemctl --user restart fbx-agent.service"));
        assert!(s.contains("Environment=PATH="));
        assert!(s.contains("--tags hub"));
        assert!(s.contains("WAYLAND_DISPLAY"));
        assert!(s.contains("XDG_RUNTIME_DIR"));
        assert!(!s.contains("sudo"));
        assert!(s.contains("http://10.0.0.168:8788"));
    }

    #[test]
    fn batch_message_names_failed_profiles() {
        let msg = batch_message(
            "Opened",
            true,
            &["a".into()],
            &[("b".into(), "app not found".into())],
        );
        assert!(msg.starts_with("Opened 1 profile(s); 1 failed."));
        assert!(msg.contains("b (app not found)"));
        assert_eq!(batch_message("Stopped", false, &[], &[]), "No profiles are running.");
        assert_eq!(
            batch_message("Opened", true, &[], &[]),
            "All profiles are already running."
        );
    }

    #[test]
    fn policy_request_parses_and_validates() {
        use serde_json::json;
        let (project, kind, accounts) = policy_request(&json!({
            "project": "  C:\\work\\demo  ",
            "policy": "shared",
            "allowed_accounts": [" acct-a ", "acct-b,acct-c", "acct-a"]
        }))
        .unwrap();
        assert_eq!(project, "C:\\work\\demo");
        assert_eq!(kind, crate::policy::Kind::Shared);
        assert_eq!(accounts, vec!["acct-a", "acct-b", "acct-c"]);

        let (_, _, all) = policy_request(&json!({
            "project": "p",
            "policy": "shared",
            "allowed_accounts": []
        }))
        .unwrap();
        assert!(all.is_empty());

        let (_, kind, one) = policy_request(&json!({
            "project": "p",
            "policy": "exclusive",
            "allowed_accounts": ["acct-a"]
        }))
        .unwrap();
        assert_eq!(kind, crate::policy::Kind::Exclusive);
        assert_eq!(one, vec!["acct-a"]);

        assert!(policy_request(&json!({"policy": "shared"})).is_err());
        assert!(policy_request(&json!({"project": "p"})).is_err());
        assert!(policy_request(&json!({"project": "p", "policy": "sometimes"})).is_err());
        assert!(policy_request(&json!({
            "project": "p",
            "policy": "exclusive",
            "allowed_accounts": ["acct-a", "acct-b"]
        }))
        .is_err());
        assert!(policy_request(&json!({
            "project": "p",
            "policy": "exclusive",
            "allowed_accounts": []
        }))
        .is_err());
    }

    #[test]
    fn profile_notes_cover_batch_results_and_expiry_keys() {
        let mut notes: BTreeMap<String, ProfileNote> = BTreeMap::new();
        store_profile_result_note(
            &mut notes,
            100,
            "rpc1",
            "*",
            &["rp1".into(), "rp2".into()],
            true,
            "Stopped 1 profile(s). Failed: rp2 (not running)",
        );
        for key in ["rpc1::rp1", "rpc1::rp2", "rpc1::*"] {
            let n = notes.get(key).expect("note exists");
            assert!(n.ok);
            assert!(n.message.contains("Failed: rp2"));
            assert_eq!(n.at, 100);
        }
        store_profile_result_note(&mut notes, 101, "rpc1", "rp1", &[], false, "nope");
        assert!(!notes.get("rpc1::rp1").unwrap().ok);
        assert!(notes.get("rpc1::rp2").unwrap().ok);
        for i in 0..120 {
            put_profile_note(
                &mut notes,
                format!("pc::p{}", i),
                ProfileNote { ok: true, message: String::new(), at: 200 + i },
            );
        }
        assert_eq!(notes.len(), 100);
    }
}
