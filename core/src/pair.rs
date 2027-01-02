//! FR-114, SEC-44: Macs paired with a headless daemon over SSH. Only public keys live here; each private key stays in
//! its Mac's Keychain, so reading `pairs.json` is not enough to pass the challenge.

use base64::{Engine, engine::general_purpose::STANDARD as B64};
use ed25519_dalek::{Signature, VerifyingKey};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::fs;
use std::io;
use std::os::fd::AsRawFd;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq)]
pub struct Pair {
    pub id: String,
    pub name: String,
    /// Ed25519 public key, standard base64 of 32 bytes
    pub key: String,
    pub since: u64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Pairs {
    pub active: Vec<Pair>,
    pub pending: Vec<Pair>,
}

pub fn path() -> PathBuf {
    crate::config::path().with_file_name("pairs.json")
}

fn parse(v: &Value) -> Vec<Pair> {
    v.as_array()
        .into_iter()
        .flatten()
        .filter_map(|p| {
            let key = p["key"].as_str()?.to_string();
            vk(&key)?;
            Some(Pair {
                id: valid_id(p["id"].as_str()?)?.to_string(),
                name: p["name"].as_str().unwrap_or("").chars().take(64).collect(),
                key,
                since: p["since"].as_u64().unwrap_or(0),
            })
        })
        .collect()
}

fn dump(ps: &[Pair]) -> Value {
    ps.iter().map(|p| json!({"id": p.id, "name": p.name, "key": p.key, "since": p.since})).collect()
}

/// A broken or missing file = no pairs (the next `pair` is then trusted on first use, BRD SEC-44 (2)).
pub fn load(path: &Path) -> Pairs {
    let v: Value = fs::read_to_string(path).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or(Value::Null);
    Pairs { active: parse(&v["active"]), pending: parse(&v["pending"]) }
}

pub fn save(path: &Path, ps: &Pairs) -> io::Result<()> {
    let v = json!({"active": dump(&ps.active), "pending": dump(&ps.pending)});
    crate::config::write_atomic(path, format!("{v:#}\n").as_bytes())
}

/// `pair` (CLI over ssh) and the daemon's approve/remove change the same file: one at a time.
pub fn locked<T>(path: &Path, f: impl FnOnce() -> io::Result<T>) -> io::Result<T> {
    if let Some(dir) = path.parent() {
        // a fresh host account may have no ~/.config yet
        if let Some(up) = dir.parent() {
            fs::create_dir_all(up)?;
        }
        crate::rundir::ensure_private_dir(dir)?;
    }
    let lock = fs::OpenOptions::new().create(true).truncate(false).write(true).open(path.with_extension("lock"))?;
    if unsafe { libc::flock(lock.as_raw_fd(), libc::LOCK_EX) } != 0 {
        return Err(io::Error::last_os_error());
    }
    f() // the lock goes with `lock`
}

fn valid_id(id: &str) -> Option<&str> {
    (id.len() == 16 && id.bytes().all(|b| b.is_ascii_hexdigit())).then_some(id)
}

fn vk(key: &str) -> Option<VerifyingKey> {
    let b: [u8; 32] = B64.decode(key).ok()?.try_into().ok()?;
    VerifyingKey::from_bytes(&b).ok()
}

/// A pair request from stdin (`{"pub","name","id"}`), checked before it touches the file.
pub fn request(line: &str, now: u64) -> Result<Pair, &'static str> {
    let v: Value = serde_json::from_str(line.trim()).map_err(|_| "bad_json")?;
    let key = v["pub"].as_str().ok_or("bad_params")?;
    vk(key).ok_or("bad_key")?;
    let id = valid_id(v["id"].as_str().ok_or("bad_params")?).ok_or("bad_id")?;
    let name = v["name"].as_str().unwrap_or("").chars().filter(|c| !c.is_control()).take(64).collect();
    Ok(Pair { id: id.into(), name, key: key.into(), since: now })
}

/// First pair of a host is trusted; later ones wait for approval from a paired UI. The same id or key again replaces
/// its old entry in the same list (a Mac pairing again after losing its Keychain item).
pub fn add(ps: &mut Pairs, p: Pair) -> &'static str {
    let same = |q: &Pair| q.id == p.id || q.key == p.key;
    if ps.active.iter().any(|q| q.id == p.id && q.key == p.key) {
        return "paired";
    }
    ps.pending.retain(|q| !same(q));
    if ps.active.is_empty() {
        ps.active.push(p);
        "paired"
    } else {
        ps.pending.push(p);
        "pending"
    }
}

/// Fingerprint of the active list: the app warns when it differs from the one it saw last (SEC-44 (3)).
pub fn fingerprint(active: &[Pair]) -> String {
    let mut lines: Vec<String> = active.iter().map(|p| format!("{} {}\n", p.id, p.key)).collect();
    lines.sort();
    Sha256::digest(lines.concat().as_bytes()).iter().map(|b| format!("{b:02x}")).collect()
}

/// The bytes the app signs (TECH 62.3).
pub fn payload(nonce: &str, boot: &str, host: &str) -> String {
    format!("gembala-pair-v1\n{nonce}\n{boot}\n{host}")
}

pub fn verify(p: &Pair, nonce: &str, boot: &str, host: &str, sig: &str) -> bool {
    let (Some(k), Ok(s)) = (vk(&p.key), B64.decode(sig)) else { return false };
    let Ok(s) = <[u8; 64]>::try_from(s) else { return false };
    k.verify_strict(payload(nonce, boot, host).as_bytes(), &Signature::from_bytes(&s)).is_ok()
}

pub fn public(ps: &Pairs) -> Value {
    let row = |p: &Pair| json!({"id": p.id, "name": p.name, "since": p.since});
    json!({
        "active": ps.active.iter().map(row).collect::<Vec<_>>(),
        "pending": ps.pending.iter().map(row).collect::<Vec<_>>(),
        "fp": fingerprint(&ps.active),
    })
}

/// What `pair` tells a Mac that is left waiting: who this host trusts, by name and date only. Neither a key nor an id
/// leaves the host this way (TECH 79.5, pen 242).
pub fn trusted(ps: &Pairs) -> Value {
    ps.active.iter().map(|p| json!({"name": p.name, "since": p.since})).collect()
}

/// `pairs reset` (SEC-44 (8)): nobody is trusted and nobody waits; the next `pair` is trusted on first use again.
/// Returns how many entries were dropped. A running daemon keeps its list until it restarts, so the caller stops it.
pub fn reset(path: &Path) -> io::Result<usize> {
    let ps = load(path);
    save(path, &Pairs::default())?;
    Ok(ps.active.len() + ps.pending.len())
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::{Signer, SigningKey};

    fn key(seed: u8) -> (SigningKey, String) {
        let sk = SigningKey::from_bytes(&[seed; 32]);
        let pk = B64.encode(sk.verifying_key().to_bytes());
        (sk, pk)
    }

    fn pair(seed: u8, id: &str) -> Pair {
        Pair { id: id.into(), name: "Mac".into(), key: key(seed).1, since: 1 }
    }

    #[test]
    fn first_pair_trusted_then_pending() {
        let mut ps = Pairs::default();
        assert_eq!(add(&mut ps, pair(1, "00000000000000a1")), "paired");
        assert_eq!(add(&mut ps, pair(2, "00000000000000b2")), "pending");
        assert_eq!(ps.active.len(), 1);
        assert_eq!(ps.pending.len(), 1);
        // the paired Mac pairing again changes nothing
        assert_eq!(add(&mut ps, pair(1, "00000000000000a1")), "paired");
        assert_eq!(ps.pending.len(), 1);
    }

    #[test]
    fn signature_checks_nonce_boot_and_host() {
        let (sk, _) = key(7);
        let p = pair(7, "00000000000000c3");
        let sig = B64.encode(sk.sign(payload("bm9uY2U=", "boot1", "devbox").as_bytes()).to_bytes());
        assert!(verify(&p, "bm9uY2U=", "boot1", "devbox", &sig));
        assert!(!verify(&p, "bm9uY2V4", "boot1", "devbox", &sig));
        assert!(!verify(&p, "bm9uY2U=", "boot2", "devbox", &sig));
        assert!(!verify(&p, "bm9uY2U=", "boot1", "other", &sig));
        assert!(!verify(&pair(8, "00000000000000c3"), "bm9uY2U=", "boot1", "devbox", &sig));
        assert!(!verify(&p, "bm9uY2U=", "boot1", "devbox", "not base64!"));
    }

    #[test]
    fn request_rejects_bad_input() {
        let (_, pk) = key(3);
        assert!(request(&format!(r#"{{"pub":"{pk}","name":"Mac\u0007 aufa","id":"0123456789abcdef"}}"#), 5).is_ok_and(|p| p.name == "Mac aufa"));
        assert_eq!(request(r#"{"pub":"AAAA","id":"0123456789abcdef"}"#, 5), Err("bad_key"));
        assert_eq!(request(&format!(r#"{{"pub":"{pk}","id":"../x"}}"#), 5), Err("bad_id"));
        assert_eq!(request("nope", 5), Err("bad_json"));
    }

    #[test]
    fn file_round_trip_drops_invalid_entries() {
        let dir = std::env::temp_dir().join(format!("gbl-pair-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let f = dir.join("cfg/pairs.json");
        let mut ps = Pairs::default();
        add(&mut ps, pair(1, "00000000000000a1"));
        add(&mut ps, pair(2, "00000000000000b2"));
        locked(&f, || save(&f, &ps)).unwrap();
        assert_eq!(load(&f), ps);
        fs::write(&f, r#"{"active":[{"id":"zz","key":"AAAA"}],"pending":"x"}"#).unwrap();
        assert_eq!(load(&f), Pairs::default());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn reset_drops_everyone_and_trusted_names_no_key() {
        let dir = std::env::temp_dir().join(format!("gbl-pair-reset-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let f = dir.join("cfg/pairs.json");
        let mut ps = Pairs::default();
        add(&mut ps, pair(1, "00000000000000a1"));
        add(&mut ps, pair(2, "00000000000000b2"));
        // the Mac left waiting learns a name and a date, nothing it could sign or address with
        assert_eq!(trusted(&ps), json!([{"name": "Mac", "since": 1}]));
        locked(&f, || save(&f, &ps)).unwrap();
        assert_eq!(locked(&f, || reset(&f)).unwrap(), 2);
        assert_eq!(load(&f), Pairs::default());
        // and the first Mac to pair afterwards is trusted again
        let mut after = load(&f);
        assert_eq!(add(&mut after, pair(3, "00000000000000c3")), "paired");
        assert_eq!(locked(&f, || reset(&f)).unwrap(), 0);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn fingerprint_ignores_order_and_name() {
        let (a, b) = (pair(1, "00000000000000a1"), pair(2, "00000000000000b2"));
        let mut b2 = b.clone();
        b2.name = "lain".into();
        assert_eq!(fingerprint(&[a.clone(), b]), fingerprint(&[b2, a.clone()]));
        assert_ne!(fingerprint(std::slice::from_ref(&a)), fingerprint(&[a, pair(3, "00000000000000c3")]));
    }
}
