use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use super::protocol::Surface;
use crate::state::{Area, Store};

const CODE_TTL_SECS: u64 = 600;
const STORE_FILE: &str = "pairing.json";
const LOCK_FILE: &str = "pairing.lock";
const SYSTEM_ENTROPY: &str = "/dev/urandom";
static TMP_COUNTER: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct PendingCode {
    code: String,
    expires_at: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ActiveToken {
    token: String,
    surface: Surface,
    created_at: u64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct PairingState {
    pending_codes: Vec<PendingCode>,
    tokens: Vec<ActiveToken>,
}

struct GhostPairing;

impl Area for GhostPairing {
    const DIR: &'static str = "ghost";
    const WHAT: &'static str = "ghost pairing store";
}

#[derive(Clone, Debug)]
enum Backing {
    Memory(PairingState),
    File(PathBuf),
}

#[derive(Clone, Debug)]
pub struct PairingStore {
    backing: Backing,
    entropy: PathBuf,
}

struct HeldLock(File);

impl Drop for HeldLock {
    fn drop(&mut self) {
        let _ = self.0.unlock();
    }
}

impl PairingStore {
    pub fn in_memory() -> Self {
        Self {
            backing: Backing::Memory(PairingState::default()),
            entropy: PathBuf::from(SYSTEM_ENTROPY),
        }
    }

    pub fn open(state_dir: &Path) -> io::Result<Self> {
        let store = Store::<GhostPairing>::open(state_dir).map_err(|e| io::Error::other(e.0))?;
        let dir = store.dir().to_path_buf();
        read_state(&dir)?;
        Ok(Self {
            backing: Backing::File(dir),
            entropy: PathBuf::from(SYSTEM_ENTROPY),
        })
    }

    pub fn with_entropy_source(mut self, source: PathBuf) -> Self {
        self.entropy = source;
        self
    }

    pub fn issue_code(&mut self) -> io::Result<String> {
        let raw = random_hex(&self.entropy, 6)?;
        let code = format!(
            "GW-{}-{}-{}",
            raw[0..4].to_ascii_uppercase(),
            raw[4..8].to_ascii_uppercase(),
            raw[8..12].to_ascii_uppercase(),
        );
        let now = now_secs();
        self.transact(|state| {
            state.pending_codes.retain(|c| c.expires_at > now);
            state.pending_codes.push(PendingCode {
                code: code.clone(),
                expires_at: now.saturating_add(CODE_TTL_SECS),
            });
            Ok((code.clone(), true))
        })
    }

    pub fn exchange_code(&mut self, code: &str, surface: Surface) -> io::Result<Option<String>> {
        let token = format!("tok_{}", random_hex(&self.entropy, 16)?);
        let now = now_secs();
        self.transact(|state| {
            let before = state.pending_codes.len();
            state.pending_codes.retain(|c| c.expires_at > now);
            let pruned = state.pending_codes.len() < before;
            let mut matched = None;
            for (i, entry) in state.pending_codes.iter().enumerate() {
                if ct_eq(entry.code.as_bytes(), code.as_bytes()) && matched.is_none() {
                    matched = Some(i);
                }
            }
            let Some(idx) = matched else {
                return Ok((None, pruned));
            };
            state.pending_codes.remove(idx);
            state.tokens.push(ActiveToken {
                token: token.clone(),
                surface,
                created_at: now,
            });
            Ok((Some(token.clone()), true))
        })
    }

    pub fn verify_token(&mut self, candidate: &str) -> bool {
        let check = |state: &PairingState| {
            let mut ok = false;
            for entry in &state.tokens {
                if ct_eq(entry.token.as_bytes(), candidate.as_bytes()) {
                    ok = true;
                }
            }
            ok
        };
        match &self.backing {
            Backing::Memory(state) => check(state),
            Backing::File(dir) => {
                let Ok(_lock) = lock(dir, false) else {
                    return false;
                };
                match read_state(dir) {
                    Ok(Some(state)) => check(&state),
                    Ok(None) | Err(_) => false,
                }
            }
        }
    }

    pub fn revoke_token(&mut self, candidate: &str) -> io::Result<bool> {
        self.transact(|state| {
            let before = state.tokens.len();
            state
                .tokens
                .retain(|entry| !ct_eq(entry.token.as_bytes(), candidate.as_bytes()));
            let removed = state.tokens.len() < before;
            Ok((removed, removed))
        })
    }

    fn transact<T>(
        &mut self,
        change: impl FnOnce(&mut PairingState) -> io::Result<(T, bool)>,
    ) -> io::Result<T> {
        match &mut self.backing {
            Backing::Memory(state) => change(state).map(|(out, _)| out),
            Backing::File(dir) => {
                let _lock = lock(dir, true)?;
                let mut state = read_state(dir)?.unwrap_or_default();
                let (out, changed) = change(&mut state)?;
                if changed {
                    write_state(dir, &state)?;
                }
                Ok(out)
            }
        }
    }
}

pub fn ct_eq(a: &[u8], b: &[u8]) -> bool {
    let max_len = a.len().max(b.len());
    let mut diff: u8 = if a.len() == b.len() { 0 } else { 1 };
    for i in 0..max_len {
        let x = a.get(i).copied().unwrap_or(0);
        let y = b.get(i).copied().unwrap_or(0);
        diff |= x ^ y;
    }
    diff == 0
}

fn private_file(path: &Path, dir: &Path) -> io::Result<bool> {
    let meta = match fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(e),
    };
    let refuse = |why: &str| {
        Err(io::Error::other(format!(
            "{} {why}; the ghost pairing store must be a private regular file",
            path.display()
        )))
    };
    if !meta.file_type().is_file() {
        return refuse("is not a regular file");
    }
    if meta.permissions().mode() & 0o077 != 0 {
        return refuse("is open to other users");
    }
    if meta.uid() != fs::metadata(dir)?.uid() {
        return refuse("has a different owner from its directory");
    }
    Ok(true)
}

fn lock(dir: &Path, exclusive: bool) -> io::Result<HeldLock> {
    let path = dir.join(LOCK_FILE);
    let existed = private_file(&path, dir)?;
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .open(&path)?;
    if !existed {
        private_file(&path, dir)?;
    }
    if exclusive {
        file.lock()?;
    } else {
        file.lock_shared()?;
    }
    Ok(HeldLock(file))
}

fn read_state(dir: &Path) -> io::Result<Option<PairingState>> {
    let path = dir.join(STORE_FILE);
    if !private_file(&path, dir)? {
        return Ok(None);
    }
    let text = fs::read_to_string(&path)?;
    serde_json::from_str(&text)
        .map(Some)
        .map_err(|e| io::Error::other(format!("{} cannot be read: {e}", path.display())))
}

fn write_state(dir: &Path, state: &PairingState) -> io::Result<()> {
    let path = dir.join(STORE_FILE);
    let tmp = dir.join(format!(
        "{STORE_FILE}.tmp.{}.{}",
        std::process::id(),
        TMP_COUNTER.fetch_add(1, Ordering::Relaxed)
    ));
    let json = serde_json::to_vec_pretty(state).map_err(io::Error::other)?;
    let written = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&tmp)
        .and_then(|mut f| {
            f.write_all(&json)?;
            f.sync_all()
        })
        .and_then(|()| fs::rename(&tmp, &path))
        .and_then(|()| File::open(dir)?.sync_all());
    if written.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    written
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn random_hex(source: &Path, num_bytes: usize) -> io::Result<String> {
    let mut buf = vec![0u8; num_bytes];
    File::open(source)
        .and_then(|mut f| f.read_exact(&mut buf))
        .map_err(|e| io::Error::other(format!("no secure random source: {e}")))?;
    Ok(buf.iter().map(|b| format!("{b:02x}")).collect())
}
