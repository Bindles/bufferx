//! Direct PC-to-PC file transfer over HTTP (home LAN or tailnet).
//!
//! Source PC serves byte chunks from one offered file. Target PC pulls chunks
//! straight from the source PC with the shared panel token and writes a
//! `.part` file. File bytes never pass through a phone or the panel browser.
//! The partial file offset makes the transfer resumable. A stop on the panel
//! (or a local stop file) ends the pull and keeps the partial file so a
//! resume continues from the same offset.
//!
//! Offer state lives under `<config_dir>/direct-transfers/offers.json`
//! (override `FBX_DIRECT_DIR`). Target partial files and their state live in
//! the target PC's Downloads/Bufferx folder and the same state folder.

use crate::store;
use crate::transfers;
use serde::{Deserialize, Serialize};
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::time::Duration;

pub const SCHEMA: u32 = 1;
/// Size of one direct-transfer chunk. Smaller chunks let stop and progress
/// react quickly without adding much HTTP overhead.
pub const CHUNK_BYTES: usize = 256 * 1024;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct DirectOffer {
    pub schema: u32,
    pub id: String,
    pub project: String,
    pub name: String,
    /// Source file path on the source PC. Never sent to the target PC.
    pub path: String,
    pub bytes: u64,
    pub sha256: String,
    pub from: String,
    pub to: String,
    /// queued, running, stopped, done, failed
    pub status: String,
    #[serde(default)]
    pub offset: u64,
    pub created: u64,
    pub updated: u64,
    #[serde(default)]
    pub error: String,
    #[serde(default)]
    pub saved_path: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct OfferState {
    #[serde(default)]
    pub next: u64,
    #[serde(default)]
    pub items: Vec<DirectOffer>,
}

/// State kept on the target PC while a direct transfer is in flight or paused.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct IncomingState {
    pub schema: u32,
    pub id: String,
    pub project: String,
    pub name: String,
    pub total: u64,
    pub sha256: String,
    pub part_path: String,
    pub offset: u64,
    /// receiving, stopped, failed
    pub status: String,
    pub updated: u64,
}

/// Small payload queued to the target agent in its poll reply.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct DirectPull {
    pub id: String,
    #[serde(default)]
    pub project: String,
    pub name: String,
    pub bytes: u64,
    pub sha256: String,
    #[serde(default)]
    pub from: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct PullOutcome {
    pub status: String,
    pub received: u64,
    pub total: u64,
    #[serde(default)]
    pub saved_path: String,
    #[serde(default)]
    pub error: String,
}

pub fn transfer_dir() -> PathBuf {
    if let Ok(v) = std::env::var("FBX_DIRECT_DIR") {
        let t = v.trim();
        if !t.is_empty() {
            return PathBuf::from(t);
        }
    }
    store::config_dir().join("direct-transfers")
}

pub fn offers_path(dir: &Path) -> PathBuf {
    dir.join("offers.json")
}

pub fn incoming_dir(dir: &Path) -> PathBuf {
    dir.join("incoming")
}

fn safe_id(id: &str) -> String {
    let out: String = id
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .collect();
    if out.is_empty() {
        "direct".into()
    } else {
        out
    }
}

pub fn incoming_state_path(dir: &Path, id: &str) -> PathBuf {
    incoming_dir(dir).join(format!("{}.json", safe_id(id)))
}

pub fn stop_flag_path(dir: &Path, id: &str) -> PathBuf {
    dir.join(format!("stop-{}.flag", safe_id(id)))
}

pub fn request_local_stop(dir: &Path, id: &str) -> Result<(), String> {
    fs::create_dir_all(dir).map_err(|e| format!("cannot create state folder: {}", e))?;
    fs::write(stop_flag_path(dir, id), b"stop").map_err(|e| format!("cannot write stop flag: {}", e))
}

pub fn clear_local_stop(dir: &Path, id: &str) {
    let _ = fs::remove_file(stop_flag_path(dir, id));
}

pub fn load_offers(dir: &Path) -> OfferState {
    let mut st = fs::read_to_string(offers_path(dir))
        .ok()
        .and_then(|t| serde_json::from_str::<OfferState>(&t).ok())
        .unwrap_or_default();
    if st.next == 0 {
        st.next = 1;
    }
    st
}

pub fn save_offers(dir: &Path, state: &OfferState) {
    if fs::create_dir_all(dir).is_err() {
        return;
    }
    let path = offers_path(dir);
    if let Ok(text) = serde_json::to_string_pretty(state) {
        let tmp = path.with_extension(format!("json.tmp{}", std::process::id()));
        if fs::write(&tmp, &text).is_ok() && fs::rename(&tmp, &path).is_err() {
            let _ = fs::remove_file(&path);
            let _ = fs::rename(&tmp, &path);
        }
    }
}

pub fn load_incoming(dir: &Path, id: &str) -> Option<IncomingState> {
    let path = incoming_state_path(dir, id);
    let text = fs::read_to_string(path).ok()?;
    serde_json::from_str::<IncomingState>(&text).ok()
}

pub fn save_incoming(dir: &Path, st: &IncomingState) -> Result<(), String> {
    fs::create_dir_all(incoming_dir(dir)).map_err(|e| format!("cannot create incoming folder: {}", e))?;
    let path = incoming_state_path(dir, &st.id);
    let text = serde_json::to_string_pretty(st).map_err(|e| format!("cannot encode incoming state: {}", e))?;
    let tmp = path.with_extension(format!("json.tmp{}", std::process::id()));
    fs::write(&tmp, text).map_err(|e| format!("cannot save incoming state: {}", e))?;
    if fs::rename(&tmp, &path).is_err() {
        let _ = fs::remove_file(&path);
        fs::rename(&tmp, &path).map_err(|e| format!("cannot save incoming state: {}", e))?;
    }
    Ok(())
}

pub fn remove_incoming(dir: &Path, id: &str) {
    let _ = fs::remove_file(incoming_state_path(dir, id));
}

/// Create a new queued offer. `state.next` keeps ids unique.
#[allow(clippy::too_many_arguments)]
pub fn new_offer(
    state: &mut OfferState,
    project: &str,
    name: &str,
    path: &str,
    bytes: u64,
    sha256: &str,
    from: &str,
    to: &str,
    now: u64,
) -> DirectOffer {
    let n = state.next.max(1);
    state.next = n + 1;
    let offer = DirectOffer {
        schema: SCHEMA,
        id: format!("D{:03}", n),
        project: project.to_string(),
        name: transfers::safe_name(name),
        path: path.to_string(),
        bytes,
        sha256: sha256.to_ascii_lowercase(),
        from: from.to_string(),
        to: to.to_string(),
        status: "queued".into(),
        offset: 0,
        created: now,
        updated: now,
        error: String::new(),
        saved_path: String::new(),
    };
    state.items.push(offer.clone());
    offer
}

pub fn find_offer<'a>(state: &'a OfferState, id: &str) -> Option<&'a DirectOffer> {
    state.items.iter().find(|o| o.id == id.trim())
}

/// Stop an open offer. A finished offer cannot be stopped. The partial file
/// on the target PC stays so a later resume can continue.
pub fn stop_offer(state: &mut OfferState, id: &str, now: u64) -> Result<DirectOffer, String> {
    let Some(o) = state.items.iter_mut().find(|o| o.id == id.trim()) else {
        return Err(format!("unknown direct transfer: {}", id));
    };
    if o.status == "done" || o.status == "failed" {
        return Err(format!("{} is already {}", o.id, o.status));
    }
    if o.status != "stopped" {
        o.status = "stopped".into();
        o.updated = now;
    }
    Ok(o.clone())
}

/// Queue a stopped or failed offer again. The target resumes from its part
/// file offset, so no bytes already received are sent again.
pub fn resume_offer(state: &mut OfferState, id: &str, now: u64) -> Result<DirectOffer, String> {
    let Some(o) = state.items.iter_mut().find(|o| o.id == id.trim()) else {
        return Err(format!("unknown direct transfer: {}", id));
    };
    if o.status == "done" {
        return Err(format!("{} is already done", o.id));
    }
    if o.status == "running" || o.status == "queued" {
        return Ok(o.clone());
    }
    o.status = "queued".into();
    o.error.clear();
    o.updated = now;
    Ok(o.clone())
}

/// Apply a progress report from the target PC. Returns the updated offer.
pub fn apply_progress(
    state: &mut OfferState,
    id: &str,
    pc: &str,
    status: &str,
    received: u64,
    saved_path: &str,
    error: &str,
    now: u64,
) -> Result<DirectOffer, String> {
    let Some(o) = state.items.iter_mut().find(|o| o.id == id.trim()) else {
        return Err(format!("unknown direct transfer: {}", id));
    };
    if o.to != pc {
        return Err(format!("{} belongs to {}, not {}", o.id, o.to, pc));
    }
    if o.status == "done" {
        return Ok(o.clone());
    }
    match status {
        "running" => {
            // A stop is sticky: late running reports must not restart a stopped card.
            if o.status != "stopped" {
                o.status = "running".into();
                o.offset = received.min(o.bytes);
                o.error.clear();
            }
        }
        "stopped" => {
            o.status = "stopped".into();
            o.offset = received.min(o.bytes);
        }
        "failed" => {
            o.status = "failed".into();
            o.offset = received.min(o.bytes);
            o.error = error.chars().take(400).collect();
        }
        "done" => {
            o.status = "done".into();
            o.offset = o.bytes;
            o.error.clear();
            o.saved_path = saved_path.chars().take(500).collect();
        }
        other => return Err(format!("unknown direct transfer status: {}", other)),
    }
    o.updated = now;
    Ok(o.clone())
}

/// Relative offset checks for one chunk.
pub fn validate_offset(offset: u64, total: u64) -> Result<(), String> {
    if offset > total {
        Err(format!(
            "offset {} is past the end of the file ({} bytes)",
            offset, total
        ))
    } else {
        Ok(())
    }
}

pub fn next_chunk_len(offset: u64, total: u64, chunk: usize) -> usize {
    if chunk == 0 || offset >= total {
        return 0;
    }
    let left = total.saturating_sub(offset);
    left.min(chunk as u64) as usize
}

/// Read one chunk from a source file at `offset`.
pub fn read_chunk(path: &Path, offset: u64, chunk: usize) -> Result<Vec<u8>, String> {
    let meta = fs::metadata(path).map_err(|e| format!("cannot read {}: {}", path.display(), e))?;
    if !meta.is_file() {
        return Err(format!("not a file: {}", path.display()));
    }
    let total = meta.len();
    validate_offset(offset, total)?;
    let len = next_chunk_len(offset, total, chunk);
    if len == 0 {
        return Ok(Vec::new());
    }
    let mut f = File::open(path).map_err(|e| format!("cannot open {}: {}", path.display(), e))?;
    f.seek(SeekFrom::Start(offset))
        .map_err(|e| format!("cannot seek {}: {}", path.display(), e))?;
    let mut buf = vec![0u8; len];
    f.read_exact(&mut buf)
        .map_err(|e| format!("short read at offset {}: {}", offset, e))?;
    Ok(buf)
}

/// Current offset of a partial file. A part larger than the source is an error.
pub fn resume_offset(part: &Path, total: u64) -> Result<u64, String> {
    match fs::metadata(part) {
        Ok(m) => {
            if m.len() > total {
                Err(format!(
                    "partial file is larger than the source ({} > {} bytes)",
                    m.len(),
                    total
                ))
            } else {
                Ok(m.len())
            }
        }
        Err(_) => Ok(0),
    }
}

/// Append one chunk to a partial file only at the exact current end offset.
/// This refuses out-of-order writes so a corrupt or overlapping chunk can
/// never overwrite bytes already received.
pub fn append_chunk(part: &Path, offset: u64, chunk: &[u8]) -> Result<u64, String> {
    if chunk.is_empty() {
        return Ok(offset);
    }
    if let Some(parent) = part.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("cannot create {}: {}", parent.display(), e))?;
    }
    let cur = fs::metadata(part).map(|m| m.len()).unwrap_or(0);
    if cur != offset {
        return Err(format!(
            "partial file is at {} bytes, expected offset {}; refusing out-of-order write",
            cur, offset
        ));
    }
    let mut f = OpenOptions::new()
        .create(true)
        .append(true)
        .open(part)
        .map_err(|e| format!("cannot open {}: {}", part.display(), e))?;
    f.write_all(chunk)
        .map_err(|e| format!("cannot write {}: {}", part.display(), e))?;
    f.flush()
        .map_err(|e| format!("cannot flush {}: {}", part.display(), e))?;
    Ok(offset + chunk.len() as u64)
}

pub fn progress_percent(offset: u64, total: u64) -> u64 {
    if total == 0 {
        100
    } else {
        offset.min(total).saturating_mul(100) / total
    }
}

pub fn human_bytes(n: u64) -> String {
    if n >= 1024 * 1024 * 1024 {
        format!("{:.2} GB", n as f64 / (1024.0 * 1024.0 * 1024.0))
    } else if n >= 1024 * 1024 {
        format!("{:.1} MB", n as f64 / (1024.0 * 1024.0))
    } else if n >= 1024 {
        format!("{:.1} KB", n as f64 / 1024.0)
    } else {
        format!("{} B", n)
    }
}

pub fn progress_line(offset: u64, total: u64) -> String {
    format!(
        "{}% ({}/{})",
        progress_percent(offset, total),
        human_bytes(offset),
        human_bytes(total)
    )
}

pub fn part_path_for(dest_dir: &Path, id: &str, name: &str) -> PathBuf {
    dest_dir.join(format!(".fbx-direct-{}-{}.part", safe_id(id), transfers::safe_name(name)))
}

/// Expand a leading `~` to the user's home folder.
pub fn expand_home(path: &str) -> PathBuf {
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

/// Return a short refusal reason when a path must never leave this PC.
pub fn forbidden_source(path: &Path, name: &str) -> Option<String> {
    let lower = name.to_lowercase();
    if crate::jobs::is_secret_file(&lower)
        || crate::transfer_source::excluded_reason(&lower).is_some()
        || lower == "panel_token"
        || lower.ends_with("_token")
        || lower.ends_with(".log")
        || matches!(
            lower.as_str(),
            "join-link.txt" | "join-long-link.txt" | "panel-link.txt"
        )
    {
        return Some("secrets, logs, profiles and token files cannot be sent".into());
    }
    for comp in path.components() {
        let name = comp.as_os_str().to_string_lossy();
        if name.eq_ignore_ascii_case("profiles")
            || crate::transfer_source::is_login_dir(&name)
            || name.eq_ignore_ascii_case("secrets")
        {
            return Some("profiles, login and secret folders cannot be sent".into());
        }
    }
    let cfg = store::config_dir();
    if path.starts_with(&cfg) && path != cfg {
        return Some("Bufferx data folder files cannot be sent".into());
    }
    None
}

// ---------------------------------------------------------------------------
// SHA-256 streaming helper

pub struct Sha256 {
    h: [u32; 8],
    buf: [u8; 64],
    buf_len: usize,
    total: u64,
}

impl Sha256 {
    pub fn new() -> Self {
        Self {
            h: [
                0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
                0x5be0cd19,
            ],
            buf: [0u8; 64],
            buf_len: 0,
            total: 0,
        }
    }

    fn compress(h: &mut [u32; 8], block: &[u8; 64]) {
        const K: [u32; 64] = [
            0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
            0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
            0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
            0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
            0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
            0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
            0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
            0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
            0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
            0xc67178f2,
        ];
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                block[i * 4],
                block[i * 4 + 1],
                block[i * 4 + 2],
                block[i * 4 + 3],
            ]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let mut a = h[0];
        let mut b = h[1];
        let mut c = h[2];
        let mut d = h[3];
        let mut e = h[4];
        let mut f = h[5];
        let mut g = h[6];
        let mut hh = h[7];
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let t1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }

    pub fn update(&mut self, mut data: &[u8]) {
        self.total = self.total.wrapping_add(data.len() as u64);
        if self.buf_len > 0 {
            let take = (64 - self.buf_len).min(data.len());
            self.buf[self.buf_len..self.buf_len + take].copy_from_slice(&data[..take]);
            self.buf_len += take;
            data = &data[take..];
            if self.buf_len == 64 {
                let block = self.buf;
                Self::compress(&mut self.h, &block);
                self.buf_len = 0;
            }
        }
        while data.len() >= 64 {
            let mut block = [0u8; 64];
            block.copy_from_slice(&data[..64]);
            Self::compress(&mut self.h, &block);
            data = &data[64..];
        }
        if !data.is_empty() {
            self.buf[..data.len()].copy_from_slice(data);
            self.buf_len = data.len();
        }
    }

    pub fn finish(mut self) -> String {
        let bit_len = self.total.wrapping_mul(8);
        self.buf[self.buf_len] = 0x80;
        self.buf_len += 1;
        if self.buf_len > 56 {
            for b in self.buf.iter_mut().take(64).skip(self.buf_len) {
                *b = 0;
            }
            let block = self.buf;
            Self::compress(&mut self.h, &block);
            self.buf_len = 0;
        }
        for b in self.buf.iter_mut().take(56).skip(self.buf_len) {
            *b = 0;
        }
        self.buf[56..64].copy_from_slice(&bit_len.to_be_bytes());
        let block = self.buf;
        Self::compress(&mut self.h, &block);
        let mut out = String::with_capacity(64);
        for word in self.h {
            out.push_str(&format!("{:08x}", word));
        }
        out
    }
}

impl Default for Sha256 {
    fn default() -> Self {
        Self::new()
    }
}

pub fn sha256_hex(data: &[u8]) -> String {
    let mut s = Sha256::new();
    s.update(data);
    s.finish()
}

/// Stream a file through SHA-256 and return (hex, bytes).
pub fn sha256_file(path: &Path) -> Result<(String, u64), String> {
    let mut f = File::open(path).map_err(|e| format!("cannot open {}: {}", path.display(), e))?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    let mut total = 0u64;
    loop {
        let n = f
            .read(&mut buf)
            .map_err(|e| format!("cannot read {}: {}", path.display(), e))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
        total += n as u64;
    }
    Ok((hasher.finish(), total))
}

// ---------------------------------------------------------------------------
// HTTP chunk client

fn find_bytes(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).position(|w| w == needle)
}

fn http_get_raw(url: &str, token: &str) -> Result<(u16, Vec<u8>), String> {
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
    let mut stream =
        TcpStream::connect(&addr).map_err(|e| format!("cannot reach {}: {}", addr, e))?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(120)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(30)));
    let req = format!(
        "GET {} HTTP/1.1\r\nHost: {}\r\nConnection: close\r\nX-FBX-Token: {}\r\n\r\n",
        path, hostport, token
    );
    stream
        .write_all(req.as_bytes())
        .map_err(|e| format!("cannot send request: {}", e))?;
    let mut raw: Vec<u8> = Vec::new();
    stream
        .read_to_end(&mut raw)
        .map_err(|e| format!("cannot read response: {}", e))?;
    let split = find_bytes(&raw, b"\r\n\r\n").ok_or_else(|| "bad HTTP response".to_string())?;
    let head = String::from_utf8_lossy(&raw[..split]).to_string();
    let status: u16 = head
        .lines()
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    Ok((status, raw[split + 4..].to_vec()))
}

/// Ask the source PC for the current offer status.
pub fn fetch_status(base: &str, token: &str, id: &str) -> Result<String, String> {
    let url = format!(
        "{}/api/direct/status?id={}",
        base.trim_end_matches('/'),
        encode_query(id)
    );
    let (status, body) = http_get_raw(&url, token)?;
    if status == 401 {
        return Err("the source PC refused the token".into());
    }
    if status != 200 {
        return Err(format!(
            "status check failed ({}): {}",
            status,
            String::from_utf8_lossy(&body)
        ));
    }
    let v: serde_json::Value =
        serde_json::from_slice(&body).map_err(|e| format!("bad status reply: {}", e))?;
    Ok(v.get("status")
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .to_string())
}

/// Pull one chunk of bytes from the source PC over the direct HTTP path.
pub fn fetch_chunk(
    base: &str,
    token: &str,
    id: &str,
    offset: u64,
    chunk: usize,
) -> Result<Vec<u8>, String> {
    let url = format!(
        "{}/api/direct/chunk?id={}&offset={}&len={}",
        base.trim_end_matches('/'),
        encode_query(id),
        offset,
        chunk
    );
    let (status, body) = http_get_raw(&url, token)?;
    if status == 401 {
        return Err("the source PC refused the token".into());
    }
    if status != 200 {
        return Err(format!(
            "chunk refused ({}): {}",
            status,
            String::from_utf8_lossy(&body)
        ));
    }
    Ok(body)
}

fn encode_query(s: &str) -> String {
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

pub struct PullOptions<'a> {
    pub base: &'a str,
    pub token: &'a str,
    /// State folder (direct-transfer state and incoming json).
    pub dir: &'a Path,
    /// Folder where the finished file and its `.part` file go.
    pub dest_dir: &'a Path,
    /// Optional local stop flag file. The coordinator stop status is always checked.
    pub local_stop: Option<&'a Path>,
    pub chunk_bytes: usize,
}

fn pull_inner(
    opts: &PullOptions,
    pull: &DirectPull,
    on_progress: &mut dyn FnMut(u64, u64),
) -> Result<PullOutcome, String> {
    let total = pull.bytes;
    let id = pull.id.trim();
    if id.is_empty() || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
        return Err("direct transfer id is not valid".into());
    }
    let part_path = part_path_for(opts.dest_dir, id, &pull.name);
    let existing = load_incoming(opts.dir, id);
    if let Some(st) = &existing {
        if st.total != total || st.sha256 != pull.sha256.to_ascii_lowercase() || st.name != pull.name {
            return Err(
                "partial transfer state does not match this file; remove the old partial file or start a new transfer"
                    .into(),
            );
        }
    }
    if let Some(parent) = part_path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("cannot create {}: {}", parent.display(), e))?;
    }
    let mut offset = resume_offset(&part_path, total)?;
    if offset == 0 && !part_path.exists() {
        File::create(&part_path).map_err(|e| format!("cannot create {}: {}", part_path.display(), e))?;
    }
    let mut st = IncomingState {
        schema: SCHEMA,
        id: id.to_string(),
        project: pull.project.clone(),
        name: pull.name.clone(),
        total,
        sha256: pull.sha256.to_ascii_lowercase(),
        part_path: part_path.display().to_string(),
        offset,
        status: "receiving".into(),
        updated: store::now(),
    };
    save_incoming(opts.dir, &st)?;

    while offset < total {
        if opts.local_stop.map(|p| p.exists()).unwrap_or(false) {
            st.offset = offset;
            st.status = "stopped".into();
            st.updated = store::now();
            save_incoming(opts.dir, &st)?;
            return Ok(PullOutcome {
                status: "stopped".into(),
                received: offset,
                total,
                saved_path: String::new(),
                error: String::new(),
            });
        }
        let remote_status = fetch_status(opts.base, opts.token, id)?;
        match remote_status.as_str() {
            "stopped" => {
                st.offset = offset;
                st.status = "stopped".into();
                st.updated = store::now();
                save_incoming(opts.dir, &st)?;
                return Ok(PullOutcome {
                    status: "stopped".into(),
                    received: offset,
                    total,
                    saved_path: String::new(),
                    error: String::new(),
                });
            }
            "queued" | "running" => {}
            "failed" => return Err("the transfer is marked failed on the source PC".into()),
            "done" => return Err("the transfer is already marked done on the source PC".into()),
            other => return Err(format!("unexpected transfer status: {}", other)),
        }
        let want = next_chunk_len(offset, total, opts.chunk_bytes.max(1));
        let chunk = fetch_chunk(opts.base, opts.token, id, offset, want)?;
        if chunk.is_empty() {
            return Err(format!("source returned an empty chunk at offset {}", offset));
        }
        let left = total.saturating_sub(offset) as usize;
        if chunk.len() > left {
            return Err(format!(
                "source sent {} bytes at offset {} but only {} remain",
                chunk.len(),
                offset,
                left
            ));
        }
        offset = append_chunk(&part_path, offset, &chunk)?;
        st.offset = offset;
        st.status = "receiving".into();
        st.updated = store::now();
        save_incoming(opts.dir, &st)?;
        on_progress(offset, total);
    }

    let (got_sha, got_len) = sha256_file(&part_path)?;
    if got_len != total || !got_sha.eq_ignore_ascii_case(&pull.sha256) {
        let _ = fs::remove_file(&part_path);
        remove_incoming(opts.dir, id);
        return Err(format!(
            "checksum mismatch after transfer ({} bytes, sha256 {}); partial file removed",
            got_len, got_sha
        ));
    }
    fs::create_dir_all(opts.dest_dir)
        .map_err(|e| format!("cannot create {}: {}", opts.dest_dir.display(), e))?;
    let final_path = transfers::unique_path(opts.dest_dir, &pull.name);
    if fs::rename(&part_path, &final_path).is_err() {
        fs::copy(&part_path, &final_path)
            .map_err(|e| format!("cannot save {}: {}", final_path.display(), e))?;
        let _ = fs::remove_file(&part_path);
    }
    remove_incoming(opts.dir, id);
    Ok(PullOutcome {
        status: "done".into(),
        received: total,
        total,
        saved_path: final_path.display().to_string(),
        error: String::new(),
    })
}

/// Pull a direct transfer to its end, resume point or stop. This never returns
/// an error string: failures come back as a `failed` outcome with the bytes
/// received so far, so the caller can report them and keep a resume point.
pub fn pull_direct(
    opts: &PullOptions,
    pull: &DirectPull,
    on_progress: &mut dyn FnMut(u64, u64),
) -> PullOutcome {
    match pull_inner(opts, pull, on_progress) {
        Ok(o) => o,
        Err(e) => {
            let received = match load_incoming(opts.dir, &pull.id) {
                Some(mut st) => {
                    let at = st.offset;
                    st.status = "failed".into();
                    st.updated = store::now();
                    let _ = save_incoming(opts.dir, &st);
                    at
                }
                None => 0,
            };
            PullOutcome {
                status: "failed".into(),
                received,
                total: pull.bytes,
                saved_path: String::new(),
                error: e,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;
    use std::thread;

    fn tmp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "fbx-direct-{}-{}-{}",
            tag,
            std::process::id(),
            store::now()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn sha256_matches_known_vectors_and_streams() {
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        let long = vec![b'a'; 1000];
        assert_eq!(sha256_hex(&long), crate::archive_transfer::sha256_hex(&long));
        let mut s = Sha256::new();
        for part in long.chunks(7) {
            s.update(part);
        }
        assert_eq!(s.finish(), crate::archive_transfer::sha256_hex(&long));
        let dir = tmp_dir("sha");
        let f = dir.join("data.bin");
        fs::write(&f, &long).unwrap();
        let (hex, len) = sha256_file(&f).unwrap();
        assert_eq!(len, 1000);
        assert_eq!(hex, crate::archive_transfer::sha256_hex(&long));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn chunk_reads_and_append_refuse_bad_offsets() {
        let dir = tmp_dir("chunks");
        let src = dir.join("src.bin");
        let data: Vec<u8> = (0..=255u8).cycle().take(700).collect();
        fs::write(&src, &data).unwrap();
        assert_eq!(read_chunk(&src, 0, 256).unwrap(), data[..256]);
        assert_eq!(read_chunk(&src, 500, 256).unwrap(), data[500..]);
        assert!(read_chunk(&src, 700, 256).unwrap().is_empty());
        assert!(read_chunk(&src, 701, 256).is_err());
        assert!(validate_offset(701, 700).is_err());
        assert_eq!(next_chunk_len(650, 700, 256), 50);
        assert_eq!(next_chunk_len(700, 700, 256), 0);

        let part = dir.join("dest.part");
        assert_eq!(resume_offset(&part, 700).unwrap(), 0);
        assert_eq!(append_chunk(&part, 0, &data[..100]).unwrap(), 100);
        assert!(append_chunk(&part, 0, &data[100..200]).is_err());
        assert_eq!(append_chunk(&part, 100, &data[100..]).unwrap(), 700);
        assert_eq!(resume_offset(&part, 700).unwrap(), 700);
        assert!(resume_offset(&part, 699).is_err());
        assert_eq!(fs::read(&part).unwrap(), data);
        assert_eq!(progress_percent(350, 700), 50);
        assert_eq!(progress_percent(0, 0), 100);
        assert_eq!(progress_percent(800, 700), 100);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn offer_state_flows_stop_resume_and_progress() {
        let mut st = OfferState::default();
        let a = new_offer(&mut st, "proj", "../x.txt", "/tmp/x.txt", 10, "AABB", "main", "second", 100);
        assert_eq!(a.id, "D001");
        assert_eq!(a.name, "x.txt");
        assert_eq!(a.status, "queued");
        let b = new_offer(&mut st, "proj", "y.txt", "/tmp/y.txt", 5, "ccdd", "main", "second", 101);
        assert_eq!(b.id, "D002");

        let stopped = stop_offer(&mut st, "D001", 110).unwrap();
        assert_eq!(stopped.status, "stopped");
        // A late running report does not wake a stopped card.
        let stuck = apply_progress(&mut st, "D001", "second", "running", 4, "", "", 111).unwrap();
        assert_eq!(stuck.status, "stopped");
        let wrong_pc = apply_progress(&mut st, "D001", "other", "running", 4, "", "", 112);
        assert!(wrong_pc.is_err());
        let resumed = resume_offer(&mut st, "D001", 113).unwrap();
        assert_eq!(resumed.status, "queued");
        let run = apply_progress(&mut st, "D001", "second", "running", 6, "", "", 114).unwrap();
        assert_eq!(run.status, "running");
        assert_eq!(run.offset, 6);
        let fail = apply_progress(&mut st, "D001", "second", "failed", 6, "", "network down", 115).unwrap();
        assert_eq!(fail.status, "failed");
        assert_eq!(fail.error, "network down");
        let resumed = resume_offer(&mut st, "D001", 116).unwrap();
        assert_eq!(resumed.status, "queued");
        assert!(resumed.error.is_empty());
        let done = apply_progress(&mut st, "D001", "second", "done", 10, "C:/out/x.txt", "", 117).unwrap();
        assert_eq!(done.status, "done");
        assert_eq!(done.offset, 10);
        assert_eq!(done.saved_path, "C:/out/x.txt");
        assert!(stop_offer(&mut st, "D001", 118).is_err());
        assert!(resume_offer(&mut st, "D001", 118).is_err());
        assert!(stop_offer(&mut st, "D999", 118).is_err());
    }

    #[test]
    fn forbidden_sources_are_refused() {
        let p = PathBuf::from("/home/me/project/notes.txt");
        assert!(forbidden_source(&p, "notes.txt").is_none());
        assert!(forbidden_source(&PathBuf::from("/home/me/profiles/a/big.bin"), "big.bin").is_some());
        assert!(forbidden_source(&PathBuf::from("/home/me/panel_token"), "panel_token").is_some());
        assert!(forbidden_source(&PathBuf::from("/home/me/.env"), ".env").is_some());
        assert!(forbidden_source(&PathBuf::from("/home/me/id_rsa"), "id_rsa").is_some());
        assert!(forbidden_source(&PathBuf::from("/home/me/log.txt"), "log.txt").is_none());
        assert!(forbidden_source(&PathBuf::from("/home/me/run.log"), "run.log").is_some());
    }

    /// Tiny loopback HTTP server for the direct-transfer protocol. It serves
    /// `/api/direct/status` and `/api/direct/chunk` from in-memory bytes.
    fn mock_source(
        token: &'static str,
        data: &'static [u8],
        stopped: Arc<AtomicBool>,
        seen_requests: Arc<std::sync::Mutex<Vec<(u64, usize)>>>,
    ) -> (String, Arc<AtomicBool>) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let addr = listener.local_addr().unwrap();
        let shutdown = Arc::new(AtomicBool::new(false));
        let sd = shutdown.clone();
        thread::spawn(move || {
            while !sd.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        let mut buf = [0u8; 4096];
                        let n = stream.read(&mut buf).unwrap_or(0);
                        let req = String::from_utf8_lossy(&buf[..n]).to_string();
                        let line = req.lines().next().unwrap_or("");
                        let path = line.split_whitespace().nth(1).unwrap_or("").to_string();
                        let has_token = req
                            .lines()
                            .any(|l| l.to_ascii_lowercase().starts_with("x-fbx-token:")
                                && l.split(':').nth(1).map(str::trim) == Some(token));
                        let (status, body, ctype) = if !has_token {
                            (401, b"{\"ok\":false,\"error\":\"bad token\"}".to_vec(), "application/json")
                        } else if path.starts_with("/api/direct/status") {
                            let st = if stopped.load(Ordering::Relaxed) { "stopped" } else { "running" };
                            (200, format!("{{\"ok\":true,\"status\":\"{}\"}}", st).into_bytes(), "application/json")
                        } else if let Some(rest) = path.strip_prefix("/api/direct/chunk?id=") {
                            let (id, qs) = rest.split_once('&').unwrap_or((rest, ""));
                            let offset: u64 = qs
                                .split('&')
                                .find_map(|p| p.strip_prefix("offset="))
                                .and_then(|v| v.parse().ok())
                                .unwrap_or(0);
                            let len: usize = qs
                                .split('&')
                                .find_map(|p| p.strip_prefix("len="))
                                .and_then(|v| v.parse().ok())
                                .unwrap_or(0);
                            if id.is_empty() {
                                (404, b"{\"ok\":false,\"error\":\"bad id\"}".to_vec(), "application/json")
                            } else {
                                seen_requests.lock().unwrap().push((offset, len));
                                let start = (offset as usize).min(data.len());
                                let end = (start + len).min(data.len());
                                (200, data[start..end].to_vec(), "application/octet-stream")
                            }
                        } else {
                            (404, b"{\"ok\":false,\"error\":\"not found\"}".to_vec(), "application/json")
                        };
                        let head = format!(
                            "HTTP/1.1 {} OK\r\nContent-Type: {}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                            status,
                            ctype,
                            body.len()
                        );
                        let _ = stream.write_all(head.as_bytes());
                        let _ = stream.write_all(&body);
                        let _ = stream.flush();
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(2));
                    }
                    Err(_) => break,
                }
            }
        });
        (format!("http://{}", addr), shutdown)
    }

    fn pull(id: &str, data: &'static [u8]) -> DirectPull {
        DirectPull {
            id: id.into(),
            project: "proj".into(),
            name: "big.bin".into(),
            bytes: data.len() as u64,
            sha256: crate::archive_transfer::sha256_hex(data),
            from: "main".into(),
        }
    }

    #[test]
    fn pull_downloads_streams_progress_and_resumes_after_stop() {
        static DATA: &[u8] = b"0123456789abcdefghijklmnopqrstuvwxyz-direct-transfer-payload-0123456789";
        let dir = tmp_dir("state");
        let dest = tmp_dir("dest");
        let stopped = Arc::new(AtomicBool::new(false));
        let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let (base_shutdown, shutdown) = {
            let (base, sd) = mock_source("tok", DATA, stopped.clone(), seen.clone());
            (base, sd)
        };
        let _ = base_shutdown;
        let p = pull("D001", DATA);

        // Stop midway: the first pull stops after 2 chunks and keeps the part.
        let mut calls = 0u64;
        let mut first_progress: Vec<u64> = Vec::new();
        // Use a small chunk size and stop from a progress callback after two chunks.
        let mut stop_after = |got: u64, _total: u64| {
            calls += 1;
            first_progress.push(got);
            if calls >= 2 {
                stopped.store(true, Ordering::Relaxed);
            }
        };
        let opts = PullOptions {
            base: &base_shutdown,
            token: "tok",
            dir: &dir,
            dest_dir: &dest,
            local_stop: None,
            chunk_bytes: 20,
        };
        // Status is checked before each chunk, so the stop seen after chunk 2
        // ends the pull at offset 40.
        let out = pull_direct(&opts, &p, &mut stop_after);
        assert_eq!(out.status, "stopped");
        assert_eq!(out.received, 40);
        assert!(out.saved_path.is_empty());
        let part = part_path_for(&dest, "D001", "big.bin");
        assert_eq!(fs::metadata(&part).unwrap().len(), 40);
        let st = load_incoming(&dir, "D001").unwrap();
        assert_eq!(st.offset, 40);
        assert_eq!(st.status, "stopped");
        assert_eq!(first_progress, vec![20, 40]);
        assert!(!dest.join("big.bin").exists());

        // Resume: only the rest of the file is requested and the result verifies.
        stopped.store(false, Ordering::Relaxed);
        seen.lock().unwrap().clear();
        let mut progress = Vec::new();
        let mut collect = |got: u64, _total: u64| progress.push(got);
        let opts = PullOptions {
            base: &base_shutdown,
            token: "tok",
            dir: &dir,
            dest_dir: &dest,
            local_stop: None,
            chunk_bytes: 20,
        };
        let out = pull_direct(&opts, &p, &mut collect);
        assert_eq!(out.status, "done", "error: {}", out.error);
        assert_eq!(out.received, DATA.len() as u64);
        let final_path = PathBuf::from(&out.saved_path);
        assert_eq!(fs::read(&final_path).unwrap(), DATA);
        assert_eq!(progress.first().copied(), Some(60));
        assert_eq!(progress.last().copied(), Some(DATA.len() as u64));
        let seen_list = seen.lock().unwrap().clone();
        assert!(seen_list.iter().all(|(off, _)| *off >= 40));
        assert!(!part.exists());
        assert!(load_incoming(&dir, "D001").is_none());

        // A second pull with the same name makes a safe copy, not an overwrite.
        let out2 = pull_direct(&opts, &p, &mut |_, _| {});
        assert_eq!(out2.status, "done", "error: {}", out2.error);
        let copy_path = PathBuf::from(&out2.saved_path);
        assert_ne!(copy_path, final_path);
        assert_eq!(fs::read(&copy_path).unwrap(), DATA);

        shutdown.store(true, Ordering::Relaxed);
        let _ = fs::remove_dir_all(&dir);
        let _ = fs::remove_dir_all(&dest);
    }

    #[test]
    fn pull_refuses_bad_token_and_checksum_mismatch() {
        static DATA: &[u8] = b"checksum test payload 1234567890 abcdefghijklmnopqrstuvwxyz";
        let dir = tmp_dir("bad");
        let dest = tmp_dir("bad-dest");
        let stopped = Arc::new(AtomicBool::new(false));
        let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let (base, shutdown) = mock_source("tok", DATA, stopped, seen);
        let mut p = pull("D009", DATA);
        let opts = PullOptions {
            base: &base,
            token: "wrong",
            dir: &dir,
            dest_dir: &dest,
            local_stop: None,
            chunk_bytes: 16,
        };
        let out = pull_direct(&opts, &p, &mut |_, _| {});
        assert_eq!(out.status, "failed");
        assert!(out.error.contains("token"), "{}", out.error);

        p.sha256 = "0".repeat(64);
        let opts = PullOptions {
            base: &base,
            token: "tok",
            dir: &dir,
            dest_dir: &dest,
            local_stop: None,
            chunk_bytes: 16,
        };
        // Existing partial state from the bad token round has the original hash;
        // clear it to start clean with the wrong expected hash.
        remove_incoming(&dir, &p.id);
        let part = part_path_for(&dest, &p.id, &p.name);
        let _ = fs::remove_file(&part);
        let out = pull_direct(&opts, &p, &mut |_, _| {});
        assert_eq!(out.status, "failed");
        assert!(out.error.contains("checksum mismatch"), "{}", out.error);
        assert!(!part.exists());
        assert!(!dest.join(&p.name).exists());

        // Local stop flag stops before any chunk is read.
        let p_ok = DirectPull {
            sha256: crate::archive_transfer::sha256_hex(DATA),
            ..p
        };
        request_local_stop(&dir, "D010").unwrap();
        let opts = PullOptions {
            base: &base,
            token: "tok",
            dir: &dir,
            dest_dir: &dest,
            local_stop: Some(&stop_flag_path(&dir, "D010")),
            chunk_bytes: 16,
        };
        let out = pull_direct(&opts, &p_ok, &mut |_, _| {});
        assert_eq!(out.status, "stopped");
        assert_eq!(out.received, 0);
        clear_local_stop(&dir, "D010");
        shutdown.store(true, Ordering::Relaxed);
        let _ = fs::remove_dir_all(&dir);
        let _ = fs::remove_dir_all(&dest);
    }
}
