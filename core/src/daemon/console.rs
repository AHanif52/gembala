//! FR-127, SEC-46 (TECH 72): `gembala` typed in an ssh session on a host lists its panes and opens one. Off until a
//! paired app turns it on; every connection proves the person with a six-word code the app showed once. The host keeps
//! only a salted hash. A console connection has its own short method list and never gets the app's broadcasts.

use super::*;
use sha2::Sha256;

const WORDS: &str = include_str!("../words.txt");
const TRIES: u32 = 5;
const LOCK: Duration = Duration::from_secs(600);
/// 66 bits of code need little stretching; this is against a leaked file. A debug build hashes ~50x slower.
const ROUNDS: u32 = if cfg!(debug_assertions) { 1_000 } else { 600_000 };

#[derive(Default)]
pub struct Console {
    /// `console.json` as read at start or written by `console.enable`; `None` = off. A file that differs later was
    /// changed by something else: nobody gets in until the app sets a new code (SEC-46 (8)).
    text: Option<String>,
    fails: u32,
    locked: Option<std::time::Instant>,
    sessions: Vec<Session>,
}

type Size = (u16, u16);

struct Session {
    id: u64,
    from: String,
    since: i64,
    /// the pane on its screen, the size it had before, and the size this session gave it
    pane: Option<(u64, Size, Size)>,
    /// whoever typed last decides the pane's size (TECH 72.3); false = that was the app
    sizes: bool,
    stream: UnixStream,
    /// kicked or the code went away: requests still in the socket's buffer get nothing
    ended: bool,
}

impl Session {
    fn end(&mut self) {
        self.ended = true;
        let _ = self.stream.shutdown(std::net::Shutdown::Both);
    }
}

fn path() -> PathBuf {
    config::path().with_file_name("console.json")
}

pub fn load() -> Console {
    Console { text: fs::read_to_string(path()).ok(), ..Default::default() }
}

fn pbkdf2(code: &str, salt: &[u8], rounds: u32) -> [u8; 32] {
    use hmac::{Hmac, KeyInit, Mac};
    let key = Hmac::<Sha256>::new_from_slice(code.as_bytes()).expect("any key length");
    let prf = |data: &[&[u8]]| -> [u8; 32] {
        let mut m = key.clone();
        data.iter().for_each(|d| m.update(d));
        m.finalize().into_bytes().into()
    };
    let mut u = prf(&[salt, &1u32.to_be_bytes()]);
    let mut out = u;
    for _ in 1..rounds {
        u = prf(&[&u]);
        out.iter_mut().zip(u).for_each(|(o, x)| *o ^= x);
    }
    out
}

/// What was typed, in the form the code was made in: lowercase words with one space between them.
fn normal(code: &str) -> String {
    code.split(|c: char| !c.is_ascii_alphabetic()).filter(|w| !w.is_empty()).map(str::to_ascii_lowercase).collect::<Vec<_>>().join(" ")
}

fn matches(text: &str, code: &str) -> bool {
    let v: Value = serde_json::from_str(text).unwrap_or(Value::Null);
    let get = |k: &str| v[k].as_str().and_then(|s| B64.decode(s).ok()).unwrap_or_default();
    let (salt, hash) = (get("salt"), get("hash"));
    salt.len() == 16 && hash.len() == 32 && ct_eq(&pbkdf2(&normal(code), &salt, ROUNDS), &hash)
}

fn random<const N: usize>() -> Result<[u8; N], &'static str> {
    let mut b = [0u8; N];
    File::open("/dev/urandom").and_then(|mut f| f.read_exact(&mut b)).map_err(|_| "io")?;
    Ok(b)
}

fn new_code() -> Result<String, &'static str> {
    let words: Vec<&str> = WORDS.lines().collect();
    // 2048 words: the low 11 bits of each pair of bytes, no bias
    Ok(random::<12>()?.chunks(2).map(|b| words[usize::from(u16::from_le_bytes([b[0], b[1]])) % words.len()]).collect::<Vec<_>>().join(" "))
}

fn fp(text: &str) -> String {
    use sha2::Digest;
    Sha256::digest(text.as_bytes()).iter().map(|b| format!("{b:02x}")).collect()
}

fn status(c: &Console) -> Value {
    json!({
        "on": c.text.is_some(),
        "fp": c.text.as_deref().map(fp),
        "locked": c.locked.is_some_and(|t| t.elapsed() < LOCK),
        "sessions": c.sessions.iter().filter(|s| !s.ended).map(|s| json!({"id": s.id, "from": s.from, "since": s.since, "pane": s.pane.map(|p| p.0),
            "size": s.pane.filter(|_| s.sizes).map(|p| json!({"rows": p.2.0, "cols": p.2.1}))})).collect::<Vec<_>>(),
    })
}

fn changed(st: &State) {
    let ev = line(json!({"event": "console.changed", "params": status(&st.console.lock().unwrap())}));
    ui_broadcast(st, &ev);
}

fn log(st: &State, kind: &str, from: &str) {
    if let Some(a) = &st.audit {
        let m = bus::Msg {
            id: String::new(), from: 0, from_name: format!("ssh {from}"), to: 0, to_name: "console".into(), body: String::new(), reply_to: None,
            hop: 0, is_reply: false, at: std::time::SystemTime::now(), tag: bus::Tag::default(),
        };
        a.write(kind, &m, None);
    }
}

/// The app's side: `console.status`, `console.enable {lang}` (also "new code": the old one and every session end),
/// `console.disable`, `console.kick {id}`.
pub fn ui(st: &State, m: &str, p: &Value) -> Res {
    if !st.headless {
        return Err("not_headless");
    }
    let mut out = json!({});
    match m {
        "console.status" => return Ok(status(&st.console.lock().unwrap())),
        "console.enable" => {
            let (code, salt) = (new_code()?, random::<16>()?);
            let lang = if p["lang"] == "id" { "id" } else { "en" };
            // the name this host has in the app; a cloud machine's own name is often a random id
            let name: String = p["name"].as_str().unwrap_or_default().chars().filter(|c| !c.is_control()).take(64).collect();
            let text = json!({"salt": B64.encode(salt), "hash": B64.encode(pbkdf2(&code, &salt, ROUNDS)), "lang": lang, "name": name}).to_string();
            let mut c = st.console.lock().unwrap();
            config::write_atomic(&path(), text.as_bytes()).map_err(|_| "io")?;
            c.sessions.iter_mut().for_each(Session::end);
            (c.text, c.fails, c.locked) = (Some(text), 0, None);
            out["code"] = json!(code);
        }
        "console.disable" => {
            let mut c = st.console.lock().unwrap();
            c.text = None;
            c.sessions.iter_mut().for_each(Session::end);
            if let Err(e) = fs::remove_file(path()) && e.kind() != io::ErrorKind::NotFound {
                return Err("io");
            }
        }
        "console.kick" => {
            let mut c = st.console.lock().unwrap();
            c.sessions.iter_mut().find(|s| Some(s.id) == p["id"].as_u64()).ok_or("not_found")?.end();
        }
        _ => return Err("unknown_method"),
    }
    out["status"] = status(&st.console.lock().unwrap());
    changed(st);
    Ok(out)
}

/// One open console; dropping it (ssh gone, kicked, quit) gives the pane its size back and leaves the pane running.
pub struct Guard(Arc<State>, u64);

impl Drop for Guard {
    fn drop(&mut self) {
        leave(&self.0, self.1);
        self.0.console.lock().unwrap().sessions.retain(|s| s.id != self.1);
        self.0.ui_clients.fetch_sub(1, Ordering::Relaxed);
        changed(&self.0);
    }
}

/// SEC-46 (2)(4)(5): the code, five tries per host, never from inside a pane. No answer names a pane.
pub fn hello(st: &Arc<State>, id: u64, in_pane: bool, s: &UnixStream, p: &Value) -> Result<(Guard, Value), &'static str> {
    if !st.headless {
        return Err("not_headless");
    }
    if in_pane {
        return Err("in_pane");
    }
    let from: String = p["from"].as_str().unwrap_or_default().chars().filter(|c| c.is_ascii_graphic()).take(64).collect();
    let text = {
        let mut c = st.console.lock().unwrap();
        let text = c.text.clone().ok_or("console_off")?;
        if fs::read_to_string(path()).ok().as_ref() != Some(&text) {
            return Err("console_changed");
        }
        match c.locked {
            Some(t) if t.elapsed() < LOCK => return Err("console_locked"),
            Some(_) => (c.fails, c.locked) = (0, None),
            None => {}
        }
        if p["code"].as_str().is_none() {
            return Err("code_required");
        }
        // counted before the slow hash, so tries side by side don't get past the limit
        c.fails += 1;
        if c.fails > TRIES {
            c.locked = Some(std::time::Instant::now());
            return Err("console_locked");
        }
        text
    };
    if !matches(&text, p["code"].as_str().unwrap_or_default()) {
        let mut c = st.console.lock().unwrap();
        let lock = c.fails >= TRIES;
        if lock {
            c.locked = Some(std::time::Instant::now());
        }
        drop(c);
        log(st, "console_wrong_code", &from);
        if lock {
            changed(st);
        }
        return Err(if lock { "console_locked" } else { "bad_code" });
    }
    let mut c = st.console.lock().unwrap();
    if c.text.as_ref() != Some(&text) {
        return Err("console_changed"); // turned off or a new code while this one was hashed
    }
    c.fails = 0;
    c.sessions.push(Session { id, from: from.clone(), since: unix_now(), pane: None, sizes: false, stream: s.try_clone().map_err(|_| "io")?, ended: false });
    drop(c);
    st.ui_clients.fetch_add(1, Ordering::Relaxed);
    let guard = Guard(st.clone(), id);
    log(st, "console_open", &from);
    changed(st);
    let saved: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
    let host = saved["name"].as_str().filter(|n| !n.is_empty()).map_or_else(host_name, String::from);
    Ok((guard, json!({"proto": PROTO, "host": host, "lang": saved["lang"]})))
}

fn list(st: &State) -> Value {
    let mut panes: Vec<Value> = st
        .panes
        .lock()
        .unwrap()
        .iter()
        .filter(|(_, p)| p.terminal().is_ok() && !p.closing.load(Ordering::Relaxed))
        .map(|(id, p)| {
            let agent = p.agent_name();
            let (rows, cols) = p.terminal().map_or((0, 0), |t| t.view.lock().unwrap().0.size());
            json!({"pane": id, "rows": rows, "cols": cols, "name": *p.name.lock().unwrap(), "agent": agent, "status": if agent.is_some() { *p.status.lock().unwrap() } else { "" },
                   "cwd": p.cwd().map(|c| c.to_string_lossy().into_owned())})
        })
        .collect();
    panes.sort_by_key(|p| p["pane"].as_u64());
    let asleep = st.asleep.lock().unwrap();
    panes.extend(asleep.iter().map(|r| json!({"key": r["key"], "name": r["name"], "agent": r["agent"], "status": r["state"], "cwd": r["cwd"]})));
    json!({"panes": panes, "ram": hoststats::mem().map(|(t, a)| json!({"total": t, "available": a}))})
}

/// a pane on somebody's ssh screen
pub fn shows(st: &State, pane: u64) -> bool {
    st.console.lock().unwrap().sessions.iter().any(|s| s.pane.is_some_and(|x| x.0 == pane))
}

/// Stop showing a pane: its output no longer comes here, and it gets its old size back unless something else (the
/// app) changed the size meanwhile.
fn leave(st: &State, id: u64) {
    let had = st.console.lock().unwrap().sessions.iter_mut().find(|s| s.id == id).and_then(|s| s.pane.take());
    let Some((pane, old, mine)) = had else { return };
    let Some(pane) = st.panes.lock().unwrap().get(&pane).cloned() else { return };
    let Ok(t) = pane.terminal() else { return };
    let mut v = t.view.lock().unwrap();
    v.1.retain(|s| s.conn != id);
    if v.0.size() == mine && pty::resize(&t.master, old.0, old.1).is_ok() {
        v.0.resize(old.0, old.1);
    }
}

/// The whole list of what a console may do; `None` = `pane.attach`, answered by the caller, which owns the stream.
pub fn method(st: &Arc<State>, id: u64, m: &str, p: &Value) -> Option<Res> {
    if !st.console.lock().unwrap().sessions.iter().any(|s| s.id == id && !s.ended) {
        return Some(Err("not_allowed"));
    }
    Some(match m {
        "console.list" => Ok(list(st)),
        "console.leave" => {
            leave(st, id);
            changed(st);
            Ok(json!({}))
        }
        "host.wake" => hostpanes::method(st, m, &json!({"key": p["key"], "over": p["over"]})),
        "pane.write" => ui_method(st, 0, m, &json!({"pane": p["pane"], "data": p["data"]})),
        "pane.resize" => size(st, id, p),
        "pane.attach" => {
            leave(st, id);
            match size(st, id, p) {
                Ok(_) => return None,
                Err(e) => Err(e),
            }
        }
        _ => Err("not_allowed"),
    })
}

fn size(st: &Arc<State>, id: u64, p: &Value) -> Res {
    let pane = st.pane(p)?;
    let old = pane.terminal()?.view.lock().unwrap().0.size();
    let r = ui_method(st, 0, "pane.resize", &json!({"pane": p["pane"], "rows": p["rows"], "cols": p["cols"]}))?;
    let mine = (dim(&p["rows"], 1), dim(&p["cols"], 1));
    if let Some(s) = st.console.lock().unwrap().sessions.iter_mut().find(|s| s.id == id) {
        let old = s.pane.map_or(old, |x| x.1);
        s.pane = Some((p["pane"].as_u64().unwrap_or_default(), old, mine));
        s.sizes = true;
    }
    changed(st);
    Ok(r)
}

/// The user typed in the app into a pane a console sized: the app takes the size back (it resizes on this event).
pub fn typed(st: &State, p: &Value) {
    let Some(pane) = p["pane"].as_u64() else { return };
    let mut c = st.console.lock().unwrap();
    if !c.sessions.iter().any(|s| s.sizes && s.pane.is_some_and(|x| x.0 == pane)) {
        return;
    }
    let data = p["data"].as_str().and_then(|d| B64.decode(d).ok()).unwrap_or_default();
    if !by_hand(&data) {
        return;
    }
    c.sessions.iter_mut().filter(|s| s.pane.is_some_and(|x| x.0 == pane)).for_each(|s| s.sizes = false);
    drop(c);
    changed(st);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pbkdf2_known_answer() {
        // PBKDF2-HMAC-SHA256, "password"/"salt" (RFC 7914 style vectors, 1 and 4096 rounds)
        let hex = |b: [u8; 32]| b.iter().map(|x| format!("{x:02x}")).collect::<String>();
        assert_eq!(hex(pbkdf2("password", b"salt", 1)), "120fb6cffcf8b32c43e7225256c4f837a86548c92ccc35480805987cb70be17b");
        assert_eq!(hex(pbkdf2("password", b"salt", 4096)), "c5e478d59288c841aa530db6845c4c8d962893a001ce4e11a4963873aa98134a");
    }

    #[test]
    fn code_is_six_known_words() {
        assert_eq!(WORDS.lines().count(), 2048);
        let code = new_code().unwrap();
        assert_eq!(code.split(' ').count(), 6);
        assert!(code.split(' ').all(|w| WORDS.lines().any(|x| x == w)));
        assert_ne!(code, new_code().unwrap());
        assert_eq!(normal("  Abandon-ability\table \n"), "abandon ability able");
    }
}
