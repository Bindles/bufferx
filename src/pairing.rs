//! Join tokens and PC pairing for the coordinator.
//!
//! The panel token gates every `/api/*` call. On top of that, each worker PC
//! must pair itself with a one-time join token before it can register,
//! heartbeat, poll or send results. The coordinator stores only the SHA-256
//! hash of each join token and each PC token. A revoked PC loses its pairing
//! at once and its old token is refused until it pairs again with a new join
//! token.

use crate::archive_transfer::sha256_hex;
use crate::store;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

pub const SCHEMA: u32 = 1;
/// A new join token is valid for 10 minutes unless given a shorter TTL.
pub const JOIN_TTL_SECS: u64 = 600;
const MAX_JOIN_TOKENS: usize = 32;
const MAX_REVOKED: usize = 128;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct JoinToken {
    pub token_hash: String,
    pub created: u64,
    pub expires: u64,
    #[serde(default)]
    pub used_by: Option<String>,
    #[serde(default)]
    pub used_at: Option<u64>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct PairedPc {
    pub id: String,
    pub name: String,
    pub token_hash: String,
    pub paired_at: u64,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct RevokedPc {
    pub id: String,
    pub token_hash: String,
    pub revoked_at: u64,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct PairingStore {
    #[serde(default = "default_schema")]
    pub schema: u32,
    #[serde(default)]
    pub join_tokens: Vec<JoinToken>,
    #[serde(default)]
    pub paired: Vec<PairedPc>,
    #[serde(default)]
    pub revoked: Vec<RevokedPc>,
    #[serde(default)]
    pub updated: u64,
}

fn default_schema() -> u32 {
    SCHEMA
}

impl Default for PairingStore {
    fn default() -> Self {
        PairingStore {
            schema: SCHEMA,
            join_tokens: Vec::new(),
            paired: Vec::new(),
            revoked: Vec::new(),
            updated: 0,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum PairError {
    Unpaired,
    Revoked,
    WrongToken,
    Used,
    Expired,
    UnknownJoin,
    BadId,
}

impl PairError {
    pub fn message(&self) -> &'static str {
        match self {
            PairError::Unpaired => {
                "this PC is not paired. On the panel PC run `fbx pair token`, then start the agent with `--join-token <token>` (or open a fresh Pair a PC link)."
            }
            PairError::Revoked => {
                "this PC's pairing was revoked on the panel. Pair again with a fresh join token (`fbx pair token`)."
            }
            PairError::WrongToken => {
                "wrong pairing token for this PC. Pair again with a fresh join token (`fbx pair token`)."
            }
            PairError::Used => {
                "this join token was already used. Create a new one on the panel with `fbx pair token`."
            }
            PairError::Expired => {
                "this join token expired. Create a new one on the panel with `fbx pair token`."
            }
            PairError::UnknownJoin => {
                "wrong join token. Create a new one on the panel with `fbx pair token`."
            }
            PairError::BadId => "agent id must use letters, digits, dash or underscore",
        }
    }
}

pub fn store_path() -> PathBuf {
    if let Ok(p) = std::env::var("FBX_PAIRING_FILE") {
        if !p.trim().is_empty() {
            return PathBuf::from(p);
        }
    }
    store::config_dir().join("pairing.json")
}

pub fn agent_token_path(id: &str) -> PathBuf {
    if let Ok(d) = std::env::var("FBX_AGENT_PAIR_DIR") {
        if !d.trim().is_empty() {
            return PathBuf::from(d).join(format!("agent-pair-{}.json", safe_id(id)));
        }
    }
    store::config_dir().join(format!("agent-pair-{}.json", safe_id(id)))
}

fn safe_id(s: &str) -> String {
    let mut out = String::new();
    for c in s.trim().to_lowercase().chars() {
        if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
            out.push(c);
        } else if !out.ends_with('-') {
            out.push('-');
        }
    }
    let out = out.trim_matches('-').to_string();
    if out.is_empty() {
        "pc".into()
    } else {
        out
    }
}

pub fn valid_pc_id(id: &str) -> bool {
    let id = id.trim();
    !id.is_empty()
        && id.len() <= 64
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

pub fn hash_token(token: &str) -> String {
    sha256_hex(token.trim().as_bytes())
}

/// Compare two strings without an early exit on the first different byte.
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

fn random_secret() -> String {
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
        use std::io::Read;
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

pub fn load_from(path: &Path) -> PairingStore {
    let mut store = fs::read_to_string(path)
        .ok()
        .and_then(|t| serde_json::from_str::<PairingStore>(&t).ok())
        .unwrap_or_default();
    if store.schema == 0 {
        store.schema = SCHEMA;
    }
    store
}

pub fn save_to(path: &Path, store: &mut PairingStore, now: u64) -> Result<(), String> {
    store.schema = SCHEMA;
    store.updated = now;
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("cannot create {}: {}", parent.display(), e))?;
        }
    }
    let text = serde_json::to_string_pretty(store).map_err(|e| format!("cannot encode pairing: {}", e))?;
    let tmp = path.with_extension(format!("json.tmp{}", std::process::id()));
    fs::write(&tmp, text).map_err(|e| format!("cannot write {}: {}", tmp.display(), e))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&tmp, fs::Permissions::from_mode(0o600));
    }
    if fs::rename(&tmp, path).is_err() {
        let _ = fs::remove_file(path);
        fs::rename(&tmp, path).map_err(|e| format!("cannot save {}: {}", path.display(), e))?;
    }
    Ok(())
}

pub fn load() -> PairingStore {
    load_from(&store_path())
}

pub fn save(store: &mut PairingStore, now: u64) -> Result<(), String> {
    save_to(&store_path(), store, now)
}

fn prune(store: &mut PairingStore, now: u64) {
    store.join_tokens.retain(|t| t.expires > now);
    while store.join_tokens.len() > MAX_JOIN_TOKENS {
        let pos = store
            .join_tokens
            .iter()
            .position(|t| t.used_by.is_some())
            .unwrap_or(0);
        store.join_tokens.remove(pos);
    }
    if store.revoked.len() > MAX_REVOKED {
        let drop = store.revoked.len() - MAX_REVOKED;
        store.revoked.drain(0..drop);
    }
}

/// Create a one-time join token. The plaintext is returned once and only its
/// hash is stored.
pub fn create_join_token(store: &mut PairingStore, now: u64, ttl_secs: u64) -> (String, u64) {
    prune(store, now);
    let ttl = if ttl_secs == 0 { JOIN_TTL_SECS } else { ttl_secs.min(3600) };
    let expires = now.saturating_add(ttl);
    let token = format!("join-{}", random_secret());
    store.join_tokens.push(JoinToken {
        token_hash: hash_token(&token),
        created: now,
        expires,
        used_by: None,
        used_at: None,
    });
    (token, expires)
}

/// Pair a PC with a join token. Returns the PC's own token (plaintext, shown
/// once) and stores only its hash. Pairing again replaces the old PC token.
pub fn pair_with_join_token(
    store: &mut PairingStore,
    join_token: &str,
    pc_id: &str,
    name: &str,
    now: u64,
) -> Result<String, PairError> {
    let id = pc_id.trim().to_lowercase();
    if !valid_pc_id(&id) {
        return Err(PairError::BadId);
    }
    let hash = hash_token(join_token);
    if join_token.trim().is_empty() {
        return Err(PairError::UnknownJoin);
    }
    let idx = store
        .join_tokens
        .iter()
        .position(|t| secure_eq(&t.token_hash, &hash))
        .ok_or(PairError::UnknownJoin)?;
    if store.join_tokens[idx].used_by.is_some() {
        return Err(PairError::Used);
    }
    if store.join_tokens[idx].expires <= now {
        return Err(PairError::Expired);
    }
    store.join_tokens[idx].used_by = Some(id.clone());
    store.join_tokens[idx].used_at = Some(now);
    let pc_token = format!("pc-{}", random_secret());
    let token_hash = hash_token(&pc_token);
    let display = {
        let n = name.trim();
        if n.is_empty() {
            id.clone()
        } else {
            n.chars().take(80).collect()
        }
    };
    store.paired.retain(|p| p.id != id);
    store.paired.push(PairedPc {
        id,
        name: display,
        token_hash,
        paired_at: now,
    });
    prune(store, now);
    Ok(pc_token)
}

/// Check that a PC is paired and presents its own token.
pub fn verify(store: &PairingStore, pc_id: &str, token: &str) -> Result<(), PairError> {
    let id = pc_id.trim().to_lowercase();
    let token = token.trim();
    let hash = hash_token(token);
    if let Some(entry) = store.paired.iter().find(|p| p.id == id) {
        if !token.is_empty() && secure_eq(&entry.token_hash, &hash) {
            return Ok(());
        }
        let was_revoked = store
            .revoked
            .iter()
            .any(|r| r.id == id || secure_eq(&r.token_hash, &hash));
        return Err(if was_revoked {
            PairError::Revoked
        } else {
            PairError::WrongToken
        });
    }
    let was_revoked = store
        .revoked
        .iter()
        .any(|r| r.id == id || (!token.is_empty() && secure_eq(&r.token_hash, &hash)));
    Err(if was_revoked {
        PairError::Revoked
    } else {
        PairError::Unpaired
    })
}

/// Remove a PC's pairing and remember its old token so it is refused at once.
pub fn revoke(store: &mut PairingStore, pc_id: &str, now: u64) -> Result<String, PairError> {
    let id = pc_id.trim().to_lowercase();
    let idx = store
        .paired
        .iter()
        .position(|p| p.id == id)
        .ok_or(PairError::Unpaired)?;
    let entry = store.paired.remove(idx);
    store.revoked.push(RevokedPc {
        id: entry.id.clone(),
        token_hash: entry.token_hash,
        revoked_at: now,
    });
    prune(store, now);
    Ok(entry.name)
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
struct AgentCredential {
    #[serde(default)]
    coord: String,
    #[serde(default)]
    id: String,
    #[serde(default)]
    token: String,
}

/// Save this PC's pairing token for one coordinator so an agent restart can
/// reuse it without a new join link. Never log or print this token.
pub fn save_agent_token_to(path: &Path, coord: &str, id: &str, token: &str) -> Result<(), String> {
    let cred = AgentCredential {
        coord: coord.trim().trim_end_matches('/').to_string(),
        id: id.trim().to_lowercase(),
        token: token.trim().to_string(),
    };
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("cannot create {}: {}", parent.display(), e))?;
        }
    }
    let text = serde_json::to_string_pretty(&cred).map_err(|e| e.to_string())?;
    fs::write(path, text).map_err(|e| format!("cannot save pairing file {}: {}", path.display(), e))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o600));
    }
    Ok(())
}

pub fn load_agent_token_from(path: &Path, coord: &str, id: &str) -> Option<String> {
    let text = fs::read_to_string(path).ok()?;
    let cred: AgentCredential = serde_json::from_str(&text).ok()?;
    let want_coord = coord.trim().trim_end_matches('/');
    if cred.coord == want_coord
        && cred.id == id.trim().to_lowercase()
        && !cred.token.trim().is_empty()
    {
        Some(cred.token.trim().to_string())
    } else {
        None
    }
}

pub fn save_agent_token(coord: &str, id: &str, token: &str) -> Result<(), String> {
    save_agent_token_to(&agent_token_path(id), coord, id, token)
}

pub fn load_agent_token(coord: &str, id: &str) -> Option<String> {
    load_agent_token_from(&agent_token_path(id), coord, id)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_file(tag: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        std::env::temp_dir().join(format!(
            "fbx-pair-{}-{}-{}.json",
            tag,
            std::process::id(),
            nanos
        ))
    }

    #[test]
    fn tokens_are_hashed_and_one_time() {
        let mut store = PairingStore::default();
        let (join, expires) = create_join_token(&mut store, 100, 600);
        assert_eq!(expires, 700);
        assert!(join.starts_with("join-"));
        assert_eq!(store.join_tokens.len(), 1);
        assert!(!store.join_tokens[0].token_hash.contains(&join));
        assert_eq!(store.join_tokens[0].token_hash, hash_token(&join));
        assert_eq!(pair_with_join_token(&mut store, "join-wrong", "pc1", "PC One", 110), Err(PairError::UnknownJoin));
        let pc_token = pair_with_join_token(&mut store, &join, "PC1", "PC One", 110).unwrap();
        assert!(pc_token.starts_with("pc-"));
        assert_ne!(pc_token, join);
        assert!(!store.paired[0].token_hash.contains(&pc_token));
        assert_eq!(store.paired[0].id, "pc1");
        assert_eq!(store.paired[0].name, "PC One");
        assert!(verify(&store, "pc1", &pc_token).is_ok());
        assert_eq!(verify(&store, "pc1", "pc-wrong"), Err(PairError::WrongToken));
        assert_eq!(verify(&store, "pc2", &pc_token), Err(PairError::Unpaired));
        assert_eq!(verify(&store, "pc1", ""), Err(PairError::WrongToken));
        // The same join token cannot pair a second PC or re-pair the first.
        assert_eq!(
            pair_with_join_token(&mut store, &join, "pc2", "PC Two", 120),
            Err(PairError::Used)
        );
        let (join2, _) = create_join_token(&mut store, 120, 600);
        assert_eq!(
            pair_with_join_token(&mut store, &join2, "pc2", "PC Two", 121).is_ok(),
            true
        );
        assert_eq!(pair_with_join_token(&mut store, " ", "pc3", "PC Three", 122), Err(PairError::UnknownJoin));
        assert_eq!(pair_with_join_token(&mut store, &join2, "bad id!", "PC", 123), Err(PairError::BadId));
    }

    #[test]
    fn expired_join_token_is_refused() {
        let mut store = PairingStore::default();
        let (join, _) = create_join_token(&mut store, 100, 60);
        assert_eq!(
            pair_with_join_token(&mut store, &join, "pc1", "PC One", 160),
            Err(PairError::Expired)
        );
        assert_eq!(
            pair_with_join_token(&mut store, "", "bad id!", "PC One", 100),
            Err(PairError::BadId)
        );
    }

    #[test]
    fn revoke_refuses_old_token_and_new_join_repairs() {
        let mut store = PairingStore::default();
        let (join, _) = create_join_token(&mut store, 100, 600);
        let pc_token = pair_with_join_token(&mut store, &join, "pc1", "PC One", 110).unwrap();
        assert_eq!(revoke(&mut store, "pc1", 200).unwrap(), "PC One");
        assert!(store.paired.is_empty());
        assert_eq!(verify(&store, "pc1", &pc_token), Err(PairError::Revoked));
        assert_eq!(verify(&store, "pc1", "pc-other"), Err(PairError::Revoked));
        assert_eq!(revoke(&mut store, "pc1", 210), Err(PairError::Unpaired));
        let (join2, _) = create_join_token(&mut store, 220, 600);
        let pc_token2 = pair_with_join_token(&mut store, &join2, "pc1", "PC One", 221).unwrap();
        assert!(verify(&store, "pc1", &pc_token2).is_ok());
        // The revoked token stays refused even after a fresh pairing.
        assert_eq!(verify(&store, "pc1", &pc_token), Err(PairError::Revoked));
    }

    #[test]
    fn store_and_agent_credential_round_trip() {
        let path = temp_file("store");
        let mut store = PairingStore::default();
        let (join, _) = create_join_token(&mut store, 100, 600);
        let pc_token = pair_with_join_token(&mut store, &join, "pc1", "PC One", 110).unwrap();
        save_to(&path, &mut store, 111).unwrap();
        let loaded = load_from(&path);
        assert_eq!(loaded.paired.len(), 1);
        assert!(verify(&loaded, "pc1", &pc_token).is_ok());
        let _ = fs::remove_file(&path);

        let cred_path = temp_file("cred");
        save_agent_token_to(&cred_path, "http://10.0.0.2:8788/", "PC1", &pc_token).unwrap();
        assert_eq!(
            load_agent_token_from(&cred_path, "http://10.0.0.2:8788", "pc1"),
            Some(pc_token)
        );
        assert_eq!(
            load_agent_token_from(&cred_path, "http://10.0.0.9:8788", "pc1"),
            None
        );
        assert_eq!(
            load_agent_token_from(&cred_path, "http://10.0.0.2:8788", "pc2"),
            None
        );
        let _ = fs::remove_file(&cred_path);
    }
}
