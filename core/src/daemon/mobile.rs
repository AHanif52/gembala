//! FR-123, SEC-45: the door for Gembala Mobile. Off by default. The daemon listens on loopback only and the user's
//! Tailscale forwards the tailnet to it (`tailscale.rs`); being on the tailnet, or being a local process, gets nobody in.
//! A phone is let in by its own key (Noise IK, crate `link`), registered after a one-time code from the UI channel and
//! four words the user compares on both screens. What a phone may do is the fixed list in `request`, nothing else.

use super::*;
use crate::tailscale;
use gembala_link as link;
use std::collections::VecDeque;
use std::os::unix::fs::OpenOptionsExt;
use std::net::{Ipv4Addr, Shutdown, TcpListener, TcpStream};
use std::sync::atomic::AtomicBool;
use std::time::Instant;

const PORTS: std::ops::Range<u16> = 47600..47650;
const CODE_TTL: Duration = Duration::from_secs(300);
const CODE_TRIES: u32 = 5;
const PHONES_MAX: usize = 8;
/// TECH 85.1: connections not signed in yet, pairing included; the oldest goes when one more comes, so a local process
/// can't pile up threads and can't use up the phones' places
const GUESTS_MAX: usize = 16;
/// connections per phone, the oldest goes: the app and its notices take two, and one left behind by a changed network
/// stays until it is quiet too long
const PER_PHONE: usize = 4;
/// how long a connection may keep the handshake waiting
const HANDSHAKE: Duration = Duration::from_secs(3);
/// TECH 85.3: agents opened from phones and still there, on a desktop machine; on a host the RAM guard decides
const STARTED_MAX: usize = 4;
/// phones taken off for not being seen that the settings still name
const DROPPED_MAX: usize = 5;
const REQ_MAX: usize = 32 * 1024;
/// a phone pings every 15 seconds; quiet this long = gone
const QUIET: Duration = Duration::from_secs(45);
const TICK: Duration = Duration::from_millis(500);
const LOG_MAX: usize = 60;
/// TECH 87.3: photos per message, bytes per photo after the phone made it smaller, and how long the next part may take
const PHOTOS_MAX: usize = 4;
const PHOTO_MAX: usize = 2 << 20;
const PHOTO_WAIT: Duration = Duration::from_secs(60);
/// TECH 79.8: what a phone may ask to be told about
const NOTICES: [&str; 4] = ["blocked", "ask", "done", "limit"];
/// a connection that only waits for notices pings every 4 minutes
const NOTICE_QUIET: Duration = Duration::from_secs(600);
/// how long the bot waits for a phone to say the notice is on its screen
pub(super) const NOTICE_HOLD: Duration = Duration::from_secs(10);
static NOTICE_N: AtomicU64 = AtomicU64::new(0);
/// notices a phone has shown; panes whose "needs you" notice is still up
static NOTICE_OK: Mutex<Vec<u64>> = Mutex::new(Vec::new());
static NOTICE_UP: Mutex<Vec<u64>> = Mutex::new(Vec::new());

#[derive(Clone, Debug, PartialEq)]
struct Phone {
    id: String,
    name: String,
    /// static public key, base64url
    key: String,
    since: u64,
    seen: u64,
    /// TECH 85.5: false = this phone only looks; the switch for all phones stays the upper bound
    write: bool,
}

type Out = Arc<Mutex<(link::Tx, TcpStream)>>;

struct Pending {
    conn: u64,
    key: String,
    name: String,
    words: [&'static str; 4],
    mac: bool,
    phone: bool,
    out: Out,
}

struct Live {
    conn: u64,
    phone: String,
    sock: TcpStream,
    out: Out,
    /// TECH 79.8: the kinds of notice this connection asked for in hello
    notify: Vec<&'static str>,
}

/// TECH 87.3: a photo on its way from a phone, in the paste folder. Its file goes with it unless a message used it.
struct Photo {
    phone: String,
    conn: u64,
    /// the phone's own number for it: worth nothing for another phone
    id: u64,
    path: PathBuf,
    /// `None` = all of it is here
    file: Option<fs::File>,
    next: u64,
    size: usize,
    at: Instant,
    used: bool,
}

impl Drop for Photo {
    fn drop(&mut self) {
        if !self.used {
            let _ = fs::remove_file(&self.path);
        }
    }
}

#[derive(Default)]
pub(super) struct Door {
    on: bool,
    /// "Boleh jawab izin dari HP": off = phones only look
    write: bool,
    port: u16,
    /// this machine's static private key, base64url
    key: String,
    phones: Vec<Phone>,
    /// what this daemon last wrote; a file that says something else closes the door (SEC-45 (4))
    saved: String,
    open: Option<Arc<AtomicBool>>,
    /// TECH 79.6: shut from the machine itself (`gembala tutup-hp`): when, and from where by the command's own word
    closed: Option<(u64, String)>,
    /// phones taken off for not being seen (name, last seen, when), newest last
    dropped: Vec<(String, u64, u64)>,
    /// of those, the ones the app has not been told about
    untold: Vec<String>,
    busy: bool,
    error: &'static str,
    invite: Option<(String, Instant, u32)>,
    pending: Option<Pending>,
    live: Vec<Live>,
    /// connections that are not in `live`, oldest first
    guests: Vec<(u64, TcpStream)>,
    /// panes opened by `start`
    started: Vec<u64>,
    /// what was said per pane while the door is on, for the phone's chat: RAM only (SEC-13), never a transcript (SEC-15)
    log: HashMap<u64, VecDeque<Value>>,
    /// the same for panes asleep on a host, by history key: pen A313 shows it, and a woken pane gets it back
    slept: HashMap<String, VecDeque<Value>>,
    /// not in a message yet
    photos: Vec<Photo>,
}

fn dropped(l: &[(String, u64, u64)]) -> Value {
    l.iter().map(|(name, seen, at)| json!({"name": name, "seen": seen, "at": at})).collect()
}

fn file() -> PathBuf {
    config::path().with_file_name("mobile.json")
}

impl Door {
    fn load(text: &str) -> Door {
        let v: Value = serde_json::from_str(text).unwrap_or(Value::Null);
        let s = |v: &Value| v.as_str().unwrap_or_default().to_string();
        let phones = v["phones"].as_array().into_iter().flatten()
            .map(|p| Phone { id: s(&p["id"]), name: s(&p["name"]), key: s(&p["key"]), since: p["since"].as_u64().unwrap_or(0), seen: p["seen"].as_u64().unwrap_or(0), write: p["write"] != false })
            .filter(|p| !p.id.is_empty() && link::decode(&p.key).is_some())
            .take(PHONES_MAX).collect();
        let key = Some(s(&v["key"])).filter(|k| link::decode(k).is_some()).unwrap_or_default();
        let closed = v["closed"]["at"].as_u64().map(|at| (at, clean_from(v["closed"]["from"].as_str().unwrap_or_default())));
        let dropped = v["dropped"].as_array().into_iter().flatten().map(|p| (s(&p["name"]), p["seen"].as_u64().unwrap_or(0), p["at"].as_u64().unwrap_or(0))).take(DROPPED_MAX).collect();
        Door { on: v["on"] == true && !key.is_empty(), write: v["write"] != false, port: v["port"].as_u64().and_then(|p| u16::try_from(p).ok()).unwrap_or(0), key, phones, closed, dropped, saved: text.into(), ..Default::default() }
    }

    fn save(&mut self) -> Result<(), &'static str> {
        let phones: Vec<Value> = self.phones.iter().map(|p| json!({"id": p.id, "name": p.name, "key": p.key, "since": p.since, "seen": p.seen, "write": p.write})).collect();
        let mut v = json!({"on": self.on, "write": self.write, "port": self.port, "key": self.key, "phones": phones});
        if let Some((at, from)) = &self.closed {
            v["closed"] = json!({"at": at, "from": from});
        }
        if !self.dropped.is_empty() {
            v["dropped"] = dropped(&self.dropped);
        }
        let text = format!("{v:#}\n");
        config::write_atomic(&file(), text.as_bytes()).map_err(|_| "io")?;
        self.saved = text;
        Ok(())
    }

    /// Phones out, nobody new in; the settings stay
    fn shut(&mut self) {
        if let Some(stop) = self.open.take() {
            stop.store(true, Ordering::Relaxed);
            // wakes the blocked `accept`
            let _ = TcpStream::connect((Ipv4Addr::LOCALHOST, self.port));
        }
        self.live.drain(..).for_each(|l| drop(l.sock.shutdown(Shutdown::Both)));
        self.guests.drain(..).for_each(|g| drop(g.1.shutdown(Shutdown::Both)));
        if let Some(p) = self.pending.take() {
            p.close();
        }
        self.invite = None;
        self.photos.clear();
    }

    fn admit(&mut self, conn: u64, sock: TcpStream) {
        // the phone that is pairing has shown the code: it is not the one to go
        let pairing = self.pending.as_ref().map(|p| p.conn);
        if self.guests.len() >= GUESTS_MAX && let Some(i) = self.guests.iter().position(|g| Some(g.0) != pairing) {
            let _ = self.guests.remove(i).1.shutdown(Shutdown::Both);
        }
        self.guests.push((conn, sock));
    }

    fn sign_in(&mut self, l: Live) {
        self.guests.retain(|g| g.0 != l.conn);
        if self.live.iter().filter(|o| o.phone == l.phone).count() >= PER_PHONE && let Some(i) = self.live.iter().position(|o| o.phone == l.phone) {
            let _ = self.live.remove(i).sock.shutdown(Shutdown::Both);
        }
        self.live.push(l);
    }

    /// TECH 85.5: phones not seen for `days` go. One in `live` is being seen now, and its date says so: a connection that
    /// stays up for months must not look old to the daemon that starts next. One that never came counts from the day
    /// it was paired; one without any date stays, there is nothing to judge it by.
    fn drop_stale(&mut self, now: u64, days: u64, live: &[String]) -> bool {
        self.phones.iter_mut().filter(|p| live.contains(&p.id)).for_each(|p| p.seen = now);
        if days == 0 {
            return false;
        }
        let old = |p: &Phone| {
            let last = p.seen.max(p.since);
            last != 0 && now.saturating_sub(last) > days * 86400
        };
        let (gone, kept): (Vec<Phone>, Vec<Phone>) = self.phones.drain(..).partition(old);
        self.phones = kept;
        self.photos.retain(|f| !gone.iter().any(|p| p.id == f.phone));
        self.untold.extend(gone.iter().map(|p| p.name.clone()));
        self.dropped.extend(gone.iter().map(|p| (p.name.clone(), p.seen, now)));
        let over = self.dropped.len().saturating_sub(DROPPED_MAX);
        self.dropped.drain(..over);
        !gone.is_empty()
    }

    /// The switch for all phones and this one's own
    fn may_write(&self, conn: u64) -> bool {
        self.write && self.live.iter().find(|l| l.conn == conn).is_some_and(|l| self.phones.iter().any(|p| p.id == l.phone && p.write))
    }

    fn drop_phone(&mut self, id: &str) {
        self.photos.retain(|f| f.phone != id);
        self.live.retain(|l| {
            let mine = l.phone == id;
            if mine {
                let _ = l.sock.shutdown(Shutdown::Both);
            }
            !mine
        });
    }

    /// The list on disk is not the one this daemon wrote: closed until the user turns it on again from the app
    fn check_file(&mut self) -> bool {
        if self.open.is_some() && fs::read_to_string(file()).ok().as_deref() != Some(&self.saved) {
            self.shut();
            self.error = "mobile_changed";
            return false;
        }
        self.open.is_some()
    }

    fn note(&mut self, pane: u64, who: &str, text: &str) -> &mut Value {
        let q = self.log.entry(pane).or_default();
        if q.len() >= LOG_MAX {
            q.pop_front();
        }
        // `n` counts the pane's lines from the first one: `state` carries the newest, so a line is news by itself
        // ponytail: a log emptied (door shut, pane closed) starts at 1 again, so one line after that can carry the number
        // the phone saw last; a counter kept beside the log if that ever shows
        let n = q.back().and_then(|r| r["n"].as_u64()).unwrap_or(0) + 1;
        q.push_back(json!({"who": who, "text": text, "at": history::now(), "n": n}));
        q.back_mut().unwrap()
    }

    /// One part of a photo. The right is checked under the same lock as the write, so a phone taken off in between
    /// leaves nothing behind.
    fn photo(&mut self, conn: u64, dir: &Path, p: &Value) -> Result<(), &'static str> {
        if !self.may_write(conn) {
            return Err("view_only");
        }
        let phone = self.live.iter().find(|l| l.conn == conn).ok_or("offline")?.phone.clone();
        let (Some(id), Some(part)) = (p["id"].as_u64(), p["part"].as_u64()) else { return Err("bad_params") };
        // one unfinished photo per connection: a part out of its order, or of another photo, ends it
        self.photos.retain(|f| f.file.is_none() || f.conn != conn || (part > 0 && f.id == id && f.next == part));
        let data = p["data"].as_str().and_then(|t| B64.decode(t).ok()).ok_or("bad_params")?;
        let mut f = if part == 0 {
            if !data.starts_with(&[0xff, 0xd8, 0xff]) {
                return Err("photo_type");
            }
            // the same number again is the phone's second try; photos it never used make room, oldest first
            self.photos.retain(|f| f.phone != phone || f.id != id);
            while self.photos.iter().filter(|f| f.phone == phone && f.file.is_none()).count() >= PHOTOS_MAX {
                let i = self.photos.iter().position(|f| f.phone == phone && f.file.is_none()).unwrap();
                self.photos.remove(i);
            }
            crate::rundir::ensure_private_dir(dir).map_err(|_| "io")?;
            let path = dir.join(format!("{}.jpg", &new_secret().map_err(|_| "io")?[..24]));
            let file = fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&path).map_err(|_| "io")?;
            Photo { phone, conn, id, path, file: Some(file), next: 0, size: 0, at: Instant::now(), used: false }
        } else {
            let i = self.photos.iter().position(|f| f.conn == conn && f.id == id && f.file.is_some()).ok_or("photo_gone")?;
            self.photos.remove(i)
        };
        // from here an error drops `f`, and its file with it
        f.size += data.len();
        if f.size > PHOTO_MAX {
            return Err("photo_big");
        }
        f.file.as_mut().ok_or("io")?.write_all(&data).map_err(|_| "io")?;
        f.next += 1;
        f.at = Instant::now();
        if p["last"] == true {
            f.file = None;
        }
        self.photos.push(f);
        Ok(())
    }

    /// The photos a message names, taken off the list: whatever becomes of the message, they are not offered again
    fn take_photos(&mut self, conn: u64, ids: &Value) -> Result<Vec<Photo>, &'static str> {
        let ids: Vec<u64> = ids.as_array().into_iter().flatten().filter_map(Value::as_u64).collect();
        if ids.len() > PHOTOS_MAX {
            return Err("photo_many");
        }
        let phone = self.live.iter().find(|l| l.conn == conn).ok_or("offline")?.phone.clone();
        let mut out = vec![];
        for id in ids {
            let i = self.photos.iter().position(|f| f.phone == phone && f.id == id && f.file.is_none()).ok_or("photo_gone")?;
            out.push(self.photos.remove(i));
        }
        Ok(out)
    }

    /// TECH 87.4: what the agent's own hook says it was asked. A phone's message comes by here too and is there already.
    fn prompt(&mut self, pane: u64, text: &str, telegram: Option<&str>) {
        let flat = |t: &str| t.split_whitespace().collect::<Vec<_>>().join(" ");
        let text = text.strip_prefix("[Gembala · from user]\n").unwrap_or(text).trim();
        // other agents' messages and the agent's own notices to itself are not the user's words
        if self.open.is_none() || self.phones.is_empty() || text.is_empty() || text.starts_with("[Gembala · ") || text.starts_with("<task-notification>") {
            return;
        }
        let t = flat(text);
        // with photos the words are followed by the files, or by what the agent made of them ("[Image #1]"); the words
        // alone are not enough, a photo without any would match everything
        let same = |r: &Value| {
            let own = flat(r["text"].as_str().unwrap_or_default());
            match r["photos"].as_u64() {
                None => own == t,
                Some(_) => t.strip_prefix(&own).is_some_and(|rest| rest.contains("[Image") || r["files"].as_array().into_iter().flatten().filter_map(Value::as_str).any(|f| rest.contains(f))),
            }
        };
        if let Some(r) = self.log.entry(pane).or_default().iter_mut().find(|r| r["who"] == "me" && r["from"].is_null() && r["heard"].is_null() && same(r)) {
            r["heard"] = json!(true);
            return;
        }
        let from = if telegram.is_some_and(|m| t.starts_with(&flat(m))) { "telegram" } else { "mac" };
        let text: String = text.chars().take(4000).collect();
        self.note(pane, "me", &git::redact(&telegram::mask_secrets(&text)))["from"] = json!(from);
    }
}

impl Pending {
    fn close(self) {
        // the socket goes first: a writer stuck on a dead phone lets go of the lock then
        if let Ok(g) = self.out.lock() {
            let _ = g.1.shutdown(Shutdown::Both);
        }
    }
}

fn push(out: &Out, v: &Value) -> io::Result<()> {
    let mut g = out.lock().unwrap();
    let (tx, sock) = &mut *g;
    tx.send(sock, &v.to_string())
}

/// At the daemon's start, before the door opens, then daily
pub(super) fn sweep(st: &State) {
    let days = stale_days(st);
    let mut d = st.mobile.lock().unwrap();
    // a list changed from outside is not written over: the door closes on it as always
    d.check_file();
    if d.error == "mobile_changed" {
        return;
    }
    let live: Vec<String> = d.live.iter().map(|l| l.phone.clone()).collect();
    let gone = d.drop_stale(history::now(), days, &live);
    if gone || !live.is_empty() {
        let _ = d.save();
    }
    drop(d);
    if gone {
        changed(st);
    }
}

/// A minute after each sweep, so the app that started the daemon is there to hear it
pub(super) fn tell_dropped(st: &State) {
    let names = std::mem::take(&mut st.mobile.lock().unwrap().untold);
    if !names.is_empty() {
        ui_broadcast(st, &line(json!({"event": "mobile.dropped", "params": {"names": names}})));
    }
}

fn stale_days(st: &State) -> u64 {
    st.config.lock().unwrap()["values"]["mobile"]["stale_days"].as_u64().unwrap_or(90)
}

/// one string of 0 and 1 per row, drawn by the UI
pub(super) fn qr_rows(url: &str) -> Vec<String> {
    let qr = qrcodegen::QrCode::encode_text(url, qrcodegen::QrCodeEcc::Medium).ok();
    qr.iter().flat_map(|q| (0..q.size()).map(|y| (0..q.size()).map(|x| if q.get_module(x, y) { '1' } else { '0' }).collect())).collect()
}

fn status(st: &State) -> Value {
    let stale = stale_days(st);
    let here: Vec<u64> = st.panes.lock().unwrap().keys().copied().collect();
    let mut d = st.mobile.lock().unwrap();
    d.check_file();
    let invite = d.invite.as_ref().filter(|(_, at, _)| at.elapsed() < CODE_TTL).map(|(url, at, _)| {
        json!({"url": url, "qr": qr_rows(url), "secs": (CODE_TTL - at.elapsed()).as_secs()})
    });
    json!({
        "on": d.on, "open": d.open.is_some(), "busy": d.busy, "write": d.write, "port": d.port,
        "error": (!d.error.is_empty()).then_some(d.error),
        "closed": d.closed.as_ref().map(|(at, from)| json!({"at": at, "from": from})),
        // `key` is the phone's public key: the app hands it to another machine (`mobile.enroll`, TECH 79.7)
        "phones": d.phones.iter().map(|p| json!({"id": p.id, "name": p.name, "key": p.key, "since": p.since, "seen": p.seen, "write": p.write, "online": d.live.iter().any(|l| l.phone == p.id)})).collect::<Vec<_>>(),
        // a host has its own limit by RAM (TECH 79.15)
        "started": (!st.headless).then(|| json!({"n": d.started.iter().filter(|p| here.contains(p)).count(), "max": STARTED_MAX})),
        "stale_days": stale, "dropped": dropped(&d.dropped),
        "invite": invite,
        "pending": d.pending.as_ref().map(|p| json!({"name": p.name, "words": p.words, "mac": p.mac, "phone": p.phone})),
    })
}

fn changed(st: &State) {
    let ev = line(json!({"event": "mobile.changed", "params": status(st)}));
    ui_broadcast(st, &ev);
}

/// The door is on: the daemon stays up for the phone even with no app window and idle panes
pub(super) fn wanted(st: &State) -> bool {
    st.mobile.lock().unwrap().open.is_some()
}

pub(super) fn start_saved(st: &Arc<State>) {
    let Ok(text) = fs::read_to_string(file()) else { return };
    *st.mobile.lock().unwrap() = Door::load(&text);
    sweep(st);
    if st.mobile.lock().unwrap().on
        && let Err(e) = open(st)
    {
        st.mobile.lock().unwrap().error = e;
    }
}

/// Bind and accept; the port stays the same for good, phones have it stored
fn open(st: &Arc<State>) -> Result<(), &'static str> {
    let mut d = st.mobile.lock().unwrap();
    if d.open.is_some() {
        return Ok(());
    }
    let l = if d.port != 0 {
        TcpListener::bind((Ipv4Addr::LOCALHOST, d.port)).map_err(|_| "mobile_port")?
    } else {
        let l = PORTS.filter(|p| !tailscale::taken(*p)).find_map(|p| TcpListener::bind((Ipv4Addr::LOCALHOST, p)).ok()).ok_or("mobile_port")?;
        d.port = l.local_addr().map_err(|_| "mobile_port")?.port();
        l
    };
    // written before it counts as open: `check_file` compares the two under this same lock
    d.save()?;
    let stop = Arc::new(AtomicBool::new(false));
    d.open = Some(stop.clone());
    d.error = "";
    drop(d);
    let st = st.clone();
    thread::spawn(move || {
        for s in l.incoming() {
            if stop.load(Ordering::Relaxed) {
                return;
            }
            let Ok(s) = s else { continue };
            let Ok(copy) = s.try_clone() else { continue };
            let conn = NEXT_CONN.fetch_add(1, Ordering::Relaxed);
            {
                let mut d = st.mobile.lock().unwrap();
                // shut since the check above: nobody is left waiting behind a closed door
                if stop.load(Ordering::Relaxed) {
                    return;
                }
                d.admit(conn, copy);
            }
            let st = st.clone();
            thread::spawn(move || {
                let _ = session(&st, conn, s);
                let gone = {
                    let mut d = st.mobile.lock().unwrap();
                    let n = d.live.len();
                    d.live.retain(|l| l.conn != conn);
                    d.guests.retain(|g| g.0 != conn);
                    d.photos.retain(|f| f.conn != conn || f.file.is_none());
                    let waiting = d.pending.as_ref().is_some_and(|p| p.conn == conn);
                    if waiting {
                        d.pending = None;
                    }
                    waiting || d.live.len() != n
                };
                if gone {
                    changed(&st);
                }
            });
        }
    });
    Ok(())
}

/// UI channel only (SEC-20). Work that runs the Tailscale CLI goes to a thread: requests on a UI connection run in order,
/// and typing in a pane must not wait for it. The result comes as `mobile.changed` / `tailscale.changed`.
pub(super) fn method(st: &Arc<State>, m: &str, p: &Value) -> Res {
    match m {
        "tailscale.check" => {
            // FR-124 (4): the status goes out at once, the latency (up to 3 s later) as a second event, unless a
            // newer check (window focus back and forth) answered meanwhile: an old ping never covers newer status
            static CHECKS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
            let n = CHECKS.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
            let st = st.clone();
            let ping = p["ping"] == true;
            thread::spawn(move || {
                let mut v = tailscale::status();
                let port = st.mobile.lock().unwrap().port;
                v["serve"] = json!(port != 0 && v["state"] == "on" && tailscale::served(port));
                ui_broadcast(&st, &line(json!({"event": "tailscale.changed", "params": v})));
                if ping && v["state"] == "on" {
                    tailscale::ping_peers(&mut v);
                    if CHECKS.load(std::sync::atomic::Ordering::Relaxed) == n {
                        ui_broadcast(&st, &line(json!({"event": "tailscale.changed", "params": v})));
                    }
                }
            });
            return Ok(json!({}));
        }
        "tailscale.open" => {
            tailscale::open_app();
            return Ok(json!({}));
        }
        "mobile.status" => {}
        "mobile.on" => {
            let on = p["on"].as_bool().ok_or("bad_params")?;
            {
                let mut d = st.mobile.lock().unwrap();
                if d.busy {
                    return Err("busy");
                }
                d.busy = true;
                d.error = "";
                if on {
                    // opened again from a paired app: the note about the shutting goes
                    d.closed = None;
                }
                if !on {
                    d.shut();
                }
            }
            let st = st.clone();
            thread::spawn(move || {
                let r = if on { turn_on(&st) } else { turn_off(&st) };
                let mut d = st.mobile.lock().unwrap();
                d.busy = false;
                d.error = r.err().unwrap_or("");
                drop(d);
                changed(&st);
            });
        }
        "mobile.write" => {
            let mut d = st.mobile.lock().unwrap();
            let on = p["on"].as_bool().ok_or("bad_params")?;
            match &p["phone"] {
                Value::Null => d.write = on,
                id => d.phones.iter_mut().find(|q| *id == q.id.as_str()).ok_or("mobile_gone")?.write = on,
            }
            d.save()?;
        }
        "mobile.invite" => {
            // the address is asked once more now: it is what the phone will call
            {
                let mut d = st.mobile.lock().unwrap();
                if !d.check_file() {
                    return Err("mobile_off");
                }
                if d.phones.len() >= PHONES_MAX {
                    return Err("mobile_full");
                }
                if let Some(p) = d.pending.take() {
                    p.close();
                }
            }
            let st = st.clone();
            thread::spawn(move || {
                let ip = tailscale::ip();
                let mut d = st.mobile.lock().unwrap();
                match ip.ok_or("ts_off").and_then(|ip| invite(&d, ip)) {
                    Ok(url) => (d.invite, d.error) = (Some((url, Instant::now(), 0)), ""),
                    Err(e) => d.error = e,
                }
                drop(d);
                changed(&st);
            });
            return Ok(json!({}));
        }
        "mobile.cancel" => {
            let mut d = st.mobile.lock().unwrap();
            d.invite = None;
            if let Some(p) = d.pending.take() {
                p.close();
            }
        }
        "mobile.approve" => {
            let mut d = st.mobile.lock().unwrap();
            // the words the user looked at, so an approval never lands on another phone that came in meanwhile
            let w = d.pending.as_mut().filter(|q| json!(q.words) == p["words"]).ok_or("mobile_gone")?;
            w.mac = true;
            settle(&mut d)?;
        }
        // TECH 79.7, SEC-45 (10): one scan for every machine. The app asks each machine for its card (an invitation
        // without a code), registers the phone's public key there, and sends the cards to the phone through the
        // machine it is already paired with. All three are the UI channel's only.
        "mobile.card" => {
            if !st.mobile.lock().unwrap().check_file() {
                return Err("mobile_off");
            }
            let st = st.clone();
            thread::spawn(move || {
                let ip = tailscale::ip();
                let d = st.mobile.lock().unwrap();
                let v = match ip.ok_or("ts_off").and_then(|ip| invite(&d, ip)) {
                    Ok(url) => link::Invite::parse(&url).map_or(json!({"error": "io"}), |i| json!({"host": i.host, "port": i.port, "key": link::encode(&i.key), "name": i.name})),
                    Err(e) => json!({"error": e}),
                };
                drop(d);
                ui_broadcast(&st, &line(json!({"event": "mobile.card", "params": v})));
            });
            return Ok(json!({}));
        }
        "mobile.enroll" => {
            let key = p["key"].as_str().filter(|k| link::decode(k).is_some_and(|b| b.len() == 32)).ok_or("bad_params")?;
            let mut d = st.mobile.lock().unwrap();
            if !d.check_file() {
                return Err("mobile_off");
            }
            // the same phone again is not listed twice
            if !d.phones.iter().any(|q| q.key == key) {
                if d.phones.len() >= PHONES_MAX {
                    return Err("mobile_full");
                }
                let (name, write) = (clean_name(&p["name"]), d.write);
                d.phones.push(Phone { id: new_secret().map_err(|_| "io")?[..16].to_string(), name: name.clone(), key: key.into(), since: history::now(), seen: 0, write });
                d.save()?;
                if let Some(a) = &st.audit {
                    let m = bus::Msg { id: String::new(), from: 0, from_name: "ui".into(), to: 0, to_name: format!("mobile:{name}"), body: key.into(), reply_to: None, hop: 0, is_reply: false, at: std::time::SystemTime::now(), tag: Default::default() };
                    a.write("mobile_enroll", &m, None);
                }
            }
        }
        "mobile.machines" => {
            let id = p["phone"].as_str().ok_or("bad_params")?;
            let cards: Vec<Value> = p["cards"].as_array().ok_or("bad_params")?.iter().take(16)
                .filter(|c| c["host"].as_str().is_some_and(|h| h.len() <= 253) && c["port"].as_u64().is_some_and(|n| n != 0 && n <= 65535) && c["key"].as_str().and_then(link::decode).is_some())
                // a machine's name keeps the invitation's length (64), not a phone name's
                .map(|c| json!({"host": c["host"], "port": c["port"], "key": c["key"], "name": c["name"].as_str().unwrap_or_default().chars().filter(|c| !c.is_control()).take(64).collect::<String>()}))
                .collect();
            let outs: Vec<Out> = st.mobile.lock().unwrap().live.iter().filter(|l| l.phone == id).map(|l| l.out.clone()).collect();
            // 0 = that phone is not connected now: the app sends again when it is
            let sent = outs.iter().filter(|o| push(o, &json!({"event": "machines", "params": {"cards": cards}})).is_ok()).count();
            return Ok(json!({"sent": sent}));
        }
        "mobile.remove" => {
            let id = p["id"].as_str().ok_or("bad_params")?;
            let mut d = st.mobile.lock().unwrap();
            let i = d.phones.iter().position(|q| q.id == id).ok_or("mobile_gone")?;
            d.phones.remove(i);
            d.drop_phone(id);
            d.save()?;
        }
        _ => return Err("unknown_method"),
    }
    changed(st);
    Ok(status(st))
}

fn turn_on(st: &Arc<State>) -> Result<(), &'static str> {
    match tailscale::status()["state"].as_str() {
        Some("on") => {}
        Some("missing") => return Err("ts_missing"),
        Some("login") => return Err("ts_login"),
        _ => return Err("ts_off"),
    }
    {
        let mut d = st.mobile.lock().unwrap();
        if d.key.is_empty() {
            d.key = link::encode(&link::keypair().map_err(|_| "io")?.0);
            d.write = true;
        }
    }
    open(st)?;
    let port = st.mobile.lock().unwrap().port;
    let served = tailscale::serve(port);
    let mut d = st.mobile.lock().unwrap();
    if let Err(e) = served {
        d.shut();
        return Err(e);
    }
    d.on = true;
    d.save()
}

fn turn_off(st: &State) -> Result<(), &'static str> {
    let port = st.mobile.lock().unwrap().port;
    if port != 0 {
        tailscale::unserve(port);
    }
    let mut d = st.mobile.lock().unwrap();
    d.on = false;
    d.log.clear();
    d.slept.clear();
    d.save()
}

/// FR-48: the door, its keys and its Tailscale entry go with Gembala's data
pub(super) fn reset(st: &State) {
    let port = {
        let mut d = st.mobile.lock().unwrap();
        d.shut();
        std::mem::take(&mut d.port)
    };
    if port != 0 {
        tailscale::unserve(port);
    }
    let _ = fs::remove_file(file());
}

fn invite(d: &Door, host: String) -> Result<String, &'static str> {
    let key = link::decode(&d.key).and_then(|k| link::public(&k)).ok_or("io")?;
    let name = host_name().trim_end_matches(".local").to_string();
    Ok(link::Invite { host, port: d.port, key, code: new_secret().map_err(|_| "io")?[..32].to_string(), name }.url())
}

/// Both the user at the machine and the phone said the words match: the phone is registered
fn settle(d: &mut Door) -> Result<(), &'static str> {
    if !d.pending.as_ref().is_some_and(|p| p.mac && p.phone) {
        return Ok(());
    }
    let Some(p) = d.pending.take() else { return Ok(()) };
    // the same phone again keeps what it may do
    let write = d.phones.iter().find(|q| q.key == p.key).map_or(d.write, |q| q.write);
    let phone = Phone { id: new_secret().map_err(|_| "io")?[..16].to_string(), name: p.name.clone(), key: p.key.clone(), since: history::now(), seen: history::now(), write };
    // the same phone pairing again replaces its old entry
    if let Some(old) = d.phones.iter().position(|q| q.key == phone.key) {
        let old = d.phones.remove(old);
        d.drop_phone(&old.id);
    }
    d.phones.push(phone);
    let saved = d.save();
    let _ = push(&p.out, &json!({"event": "paired", "params": {"ok": saved.is_ok()}}));
    p.close();
    saved
}

/// What a command said about where it ran (`SSH_CONNECTION`): anyone can set it, so it is shown as a claim only
pub(crate) fn clean_from(s: &str) -> String {
    s.chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | ':' | '-')).take(64).collect()
}

/// TECH 79.6, SEC-45 (9): `gembala tutup-hp` on the machine. Phones are out first, then the Tailscale forward goes.
/// It only takes access away, so it needs no proof beyond reaching the UI channel; opening again is the paired app's.
pub(super) fn close_from(st: &State, from: &str) -> Res {
    let (was, phones) = {
        let mut d = st.mobile.lock().unwrap();
        let was = d.open.is_some() || d.on;
        d.shut();
        d.error = "";
        (was, d.phones.len())
    };
    let off = turn_off(st);
    {
        let mut d = st.mobile.lock().unwrap();
        d.closed = Some((history::now(), clean_from(from)));
        d.save()?;
    }
    if let Some(a) = &st.audit {
        let m = bus::Msg { id: String::new(), from: 0, from_name: format!("cli {}", clean_from(from)), to: 0, to_name: "mobile".into(), body: String::new(), reply_to: None, hop: 0, is_reply: false, at: std::time::SystemTime::now(), tag: Default::default() };
        a.write("mobile_closed", &m, None);
    }
    changed(st);
    off?;
    Ok(json!({"was_on": was, "phones": phones}))
}

fn clean_name(v: &Value) -> String {
    let n: String = v.as_str().unwrap_or_default().chars().filter(|c| !c.is_control()).take(40).collect();
    if n.trim().is_empty() { "HP".into() } else { n.trim().into() }
}

fn session(st: &Arc<State>, conn: u64, sock: TcpStream) -> io::Result<()> {
    sock.set_nodelay(true)?;
    sock.set_read_timeout(Some(HANDSHAKE))?;
    sock.set_write_timeout(Some(Duration::from_secs(10)))?;
    let private = {
        let mut d = st.mobile.lock().unwrap();
        if !d.check_file() {
            return Ok(());
        }
        link::decode(&d.key).unwrap_or_default()
    };
    let mut r = sock.try_clone()?;
    let l = link::accept(&mut r, &private)?;
    let (mut rx, key, words) = (l.rx, link::encode(&l.peer), l.words);
    // the first message proves the peer really holds its key (see `link::accept`); nothing is answered before it
    let first: Value = serde_json::from_str(&rx.recv(&mut r, 4096)?)?;
    let out: Out = Arc::new(Mutex::new((l.tx, sock.try_clone()?)));
    let p = &first["params"];
    match first["method"].as_str() {
        Some("pair") => {
            let fine = {
                let mut d = st.mobile.lock().unwrap();
                let ok = match &mut d.invite {
                    Some((url, at, tries)) if at.elapsed() < CODE_TTL && *tries < CODE_TRIES => {
                        *tries += 1;
                        link::Invite::parse(url).is_some_and(|i| ct_eq(i.code.as_bytes(), p["code"].as_str().unwrap_or_default().as_bytes()))
                    }
                    _ => false,
                };
                if ok && d.pending.is_none() {
                    // one use: the code is gone once a phone has shown it
                    d.invite = None;
                    d.pending = Some(Pending { conn, key, name: clean_name(&p["name"]), words, mac: false, phone: false, out: out.clone() });
                    true
                } else {
                    false
                }
            };
            changed(st);
            if !fine {
                return push(&out, &json!({"error": "bad_code"}));
            }
            push(&out, &json!({"event": "words", "params": {"machine": host_name().trim_end_matches(".local")}}))?;
            sock.set_read_timeout(Some(CODE_TTL))?;
            loop {
                let v: Value = serde_json::from_str(&rx.recv(&mut r, 4096)?)?;
                if v["method"] != "confirm" {
                    return Ok(()); // "cancel" or anything else: the pending pair goes with the connection
                }
                {
                    let mut d = st.mobile.lock().unwrap();
                    let Some(q) = d.pending.as_mut().filter(|q| q.conn == conn) else { return Ok(()) };
                    q.phone = true;
                    let _ = settle(&mut d);
                }
                changed(st);
            }
        }
        Some("hello") => {
            let name = {
                let mut d = st.mobile.lock().unwrap();
                let Some(i) = d.phones.iter().position(|q| q.key == key) else {
                    drop(d);
                    return push(&out, &json!({"error": "not_paired"}));
                };
                d.phones[i].seen = history::now();
                let (id, name) = (d.phones[i].id.clone(), d.phones[i].name.clone());
                let _ = d.save();
                let notify = NOTICES.into_iter().filter(|k| p["notify"].as_array().is_some_and(|a| a.iter().any(|x| x == k))).collect();
                // the door was shut, or this guest had to go, while it said hello
                if !d.guests.iter().any(|g| g.0 == conn) {
                    return Ok(());
                }
                d.sign_in(Live { conn, phone: id, sock: sock.try_clone()?, out: out.clone(), notify });
                name
            };
            changed(st);
            if p["proto"] != 1 {
                // TECH 79.4: with the version this machine speaks, so the phone can say which side to update
                return push(&out, &json!({"error": "version_mismatch", "proto": 1}));
            }
            // TECH 79.8: the phone's background connection wants notices only: no pane list, no screens, a long quiet
            let only = p["only"] == "notices";
            sock.set_read_timeout(Some(if only { NOTICE_QUIET } else { QUIET }))?;
            let id_l = p["lang"] != "en";
            let watch = Arc::new(AtomicU64::new(0));
            if !only {
                let (st2, out2, watch2) = (st.clone(), out.clone(), watch.clone());
                thread::spawn(move || feed(&st2, conn, &out2, &watch2, id_l));
            }
            loop {
                let v: Value = serde_json::from_str(&rx.recv(&mut r, REQ_MAX)?)?;
                // a revoked phone's last bytes may still sit in the buffer
                if !signed_in(st, conn) {
                    return Ok(());
                }
                let m = v["method"].as_str().unwrap_or_default();
                if m == "notice_ok" {
                    let mut ok = NOTICE_OK.lock().unwrap();
                    // ponytail: bounded by dropping the oldest; the bot asks within 10 seconds
                    if ok.len() >= 256 {
                        ok.remove(0);
                    }
                    ok.extend(v["params"]["n"].as_u64());
                    continue;
                }
                let res = if m == "watch" {
                    watch.store(v["params"]["pane"].as_u64().unwrap_or(0), Ordering::Relaxed);
                    Ok(json!({}))
                } else {
                    request(st, conn, &name, m, &v["params"])
                };
                push(&out, &match res {
                    Ok(x) => json!({"id": v["id"], "result": x}),
                    // an older phone ignores `detail` and shows its own sentence
                    Err(e) if e.starts_with("ram_") && (m == "start" || m == "wake") => json!({"id": v["id"], "error": e, "detail": ram_detail(st)}),
                    Err("phone_limit") => json!({"id": v["id"], "error": "phone_limit", "detail": {"limit": STARTED_MAX}}),
                    Err(e) => json!({"id": v["id"], "error": e}),
                })?;
            }
        }
        _ => Ok(()),
    }
}

fn signed_in(st: &State, conn: u64) -> bool {
    st.mobile.lock().unwrap().live.iter().any(|l| l.conn == conn)
}

/// Pushes the pane list and the watched pane's screen when they changed.
// ponytail: compares once per tick per phone; an event queue if many phones ever stay connected
fn feed(st: &State, conn: u64, out: &Out, watch: &AtomicU64, id_l: bool) {
    let (mut last, mut last_screen) = (Value::Null, (0, String::new()));
    let mut n = 0u32;
    while signed_in(st, conn) {
        st.mobile.lock().unwrap().photos.retain(|f| f.file.is_none() || f.at.elapsed() < PHOTO_WAIT);
        let mut ok = true;
        if n.is_multiple_of(2) {
            let now = state(st, conn, id_l);
            // `at` counts back from now and can wobble by a second
            let mut key = now.clone();
            key["panes"].as_array_mut().into_iter().flatten().for_each(|p| p["at"] = Value::Null);
            if key != last {
                ok = push(out, &json!({"event": "state", "params": now})).is_ok();
                last = key;
            }
        }
        let id = watch.load(Ordering::Relaxed);
        if id != 0 && ok {
            let text = screen(st, id).unwrap_or_default();
            if (id, &text) != (last_screen.0, &last_screen.1) {
                ok = push(out, &json!({"event": "screen", "params": {"pane": id, "text": text}})).is_ok();
                last_screen = (id, text);
            }
        }
        if !ok {
            // a phone that stopped reading: its reader ends too
            st.mobile.lock().unwrap().live.iter().filter(|l| l.conn == conn).for_each(|l| drop(l.sock.shutdown(Shutdown::Both)));
            return;
        }
        n += 1;
        thread::sleep(TICK);
    }
}

fn screen(st: &State, id: u64) -> Result<String, &'static str> {
    let pane = st.pane(&json!({"pane": id}))?;
    let text = pane.terminal()?.view.lock().unwrap().0.text();
    Ok(git::redact(&telegram::mask_secrets(text.trim_end())))
}

fn state(st: &State, conn: u64, id_l: bool) -> Value {
    let mut panes: Vec<(u64, Arc<Pane>)> = st.panes.lock().unwrap().iter().map(|(id, p)| (*id, p.clone())).collect();
    panes.sort_by_key(|(id, _)| *id);
    // a shell with an agent laid over it is one pane to the user
    let under: Vec<u64> = panes.iter().filter_map(|(_, p)| p.under.as_ref().map(|u| u.0)).collect();
    let titles = telegram::tab_titles();
    // the newest chat line per pane: a prompt that comes in while the agent keeps working changes nothing else here
    let said: HashMap<u64, u64> = st.mobile.lock().unwrap().log.iter().map(|(id, q)| (*id, q.back().and_then(|r| r["n"].as_u64()).unwrap_or(0))).collect();
    let rows: Vec<Value> = panes.iter().filter(|(id, _)| !under.contains(id)).map(|(id, p)| {
        let agent = p.agent_name();
        let status = *p.status.lock().unwrap();
        let name = p.name.lock().unwrap().clone();
        let title = telegram::label(&p.title.lock().unwrap(), agent.as_deref().unwrap_or("shell")).filter(|_| agent.is_some()).or_else(|| titles.get(id).cloned()).unwrap_or_else(|| name.clone());
        let last = p.last_preview.lock().unwrap().as_deref().map(|t| git::redact(&telegram::mask_secrets(t)));
        json!({
            "id": id, "name": name, "title": title, "ws": *p.workspace.lock().unwrap(), "agent": agent, "status": status,
            "seq": p.status_seq.load(Ordering::Relaxed), "at": history::now().saturating_sub(p.status_at.lock().unwrap().elapsed().as_secs()),
            "last": last, "structured": p.terminal().is_err(), "said": said.get(id).copied().unwrap_or(0),
            "dialog": if status == "blocked" { dialog(st, *id, p, id_l) } else { Value::Null },
        })
    }).collect();
    // TECH 74.9, pen 167: a host's panes asleep (FR-125) are listed too; they have no id until they wake
    let rows: Vec<Value> = rows.into_iter().chain(st.asleep.lock().unwrap().iter().map(|r| json!({
        "key": r["key"], "name": r["name"], "title": r["name"], "ws": r["workspace"],
        "agent": if r["agent"] == "shell" { Value::Null } else { r["agent"].clone() }, "status": "asleep", "at": r["since"],
    }))).collect();
    let (write, mut names) = (st.mobile.lock().unwrap().may_write(conn), telegram::ws_names());
    // TECH 74.14: on a headless daemon without a layout, panes made under the Mac's workspace ids group under its own
    let mut rows = rows;
    if let Some(d) = local_workspaces(st).into_iter().find(|w| w["default"] == true) {
        rows.iter_mut().filter(|r| !r["ws"].as_str().is_some_and(|w| names.contains_key(w))).for_each(|r| r["ws"] = json!(HEADLESS_WS));
        names.insert(HEADLESS_WS.into(), d["name"].as_str().unwrap_or_default().into());
    }
    json!({"machine": host_name().trim_end_matches(".local"), "boot": st.boot, "write": write, "names": names, "panes": rows})
}

/// The same reader as the app's permission bar and the bot, so the buttons can't differ
fn dialog(st: &State, id: u64, pane: &Pane, id_l: bool) -> Value {
    let Ok(t) = pane.terminal() else { return Value::Null };
    let seq = pane.status_seq.load(Ordering::Relaxed);
    let reason = pane.claude.lock().unwrap().reason.clone();
    let text = t.view.lock().unwrap().0.text();
    let mut v = telegram::dialog_view(&pane.agent_name().unwrap_or_default(), &text, &reason, id_l);
    v["password"] = json!(pty::busy(&t.master, t.sid).is_some() && pty::wants_password(&t.master));
    if pane.status_seq.load(Ordering::Relaxed) != seq || st.harness.lock().unwrap().is_locked(id) {
        v["options"] = json!([]);
    }
    v
}

/// SEC-45 (5): everything a phone can ask. Not here = refused; a new UI method never becomes a phone right by accident.
fn request(st: &Arc<State>, conn: u64, phone: &str, m: &str, p: &Value) -> Res {
    let id = p["pane"].as_u64().unwrap_or(0);
    // `ui_method` with peer 0: only methods without a polkit check are called here
    let ui = |m: &str, p: Value| ui_method(st, 0, m, &p);
    match m {
        "ping" => return Ok(json!({})),
        "chat" if p["key"].is_string() => {
            let d = st.mobile.lock().unwrap();
            return Ok(json!(d.slept.get(p["key"].as_str().unwrap_or_default()).cloned().unwrap_or_default()));
        }
        "chat" => return chat(st, id),
        "diff" => return ui("git.diff", json!({"pane": id})),
        "turns" => return ui("git.turns", json!({"pane": id})),
        "turn_diff" => return ui("git.turn_diff", json!({"pane": id, "i": p["i"]})),
        "turn_preview" => return ui("git.turn_preview", json!({"pane": id, "i": p["i"]})),
        "options" => return options(st),
        // FR-123 (pen 150, 167): RAM, disk, CPU counters and each pane's RAM, the same read the app's System page uses
        "stats" => return ui("host.stats", json!({})),
        "photo" => {
            let dir = paste(st).ok_or("io")?;
            return st.mobile.lock().unwrap().photo(conn, &dir, p).map(|()| json!({}));
        }
        "send" | "key" | "answer" | "turn_restore" | "start" | "wake" => {}
        _ => return Err("not_allowed"),
    }
    if !st.mobile.lock().unwrap().may_write(conn) {
        return Err("view_only");
    }
    if m == "start" {
        return start(st, phone, p);
    }
    if m == "wake" {
        return wake(st, phone, p);
    }
    let pane = st.pane(p)?;
    if st.harness.lock().unwrap().is_locked(id) {
        return Err("driver_locked");
    }
    match m {
        "send" => {
            let text = p["text"].as_str().ok_or("bad_params")?;
            // refused or failed from here on = their files go; the phone still has the photos
            let mut photos = st.mobile.lock().unwrap().take_photos(conn, &p["photos"])?;
            let full = std::iter::once(text.trim().to_string()).chain(photos.iter().map(|f| f.path.to_string_lossy().into_owned())).filter(|t| !t.is_empty()).collect::<Vec<_>>().join(" ");
            let text = if photos.is_empty() { text } else { &full };
            let mut waiting = false;
            if pane.terminal().is_err() {
                let body = msg::sanitize(text)?;
                structured::run(st, &json!({"pane": id, "requestId": new_secret().map_err(|_| "io")?, "prompt": body.trim()}))?;
                photos.iter_mut().for_each(|f| f.used = true);
            } else {
                let bytes = telegram::typed_code(&pane, text)?;
                if photos.is_empty() {
                    write_unblocked(st, id, &pane, &bytes)?;
                } else {
                    // as for a file from Telegram: the agent looks at the path first, an Enter right behind it gets lost
                    write_unblocked(st, id, &pane, bytes.strip_suffix(b"\r").unwrap_or(&bytes))?;
                    photos.iter_mut().for_each(|f| f.used = true);
                    thread::sleep(Duration::from_millis(1500));
                }
                {
                    let mut d = st.mobile.lock().unwrap();
                    let row = d.note(id, "me", p["text"].as_str().unwrap_or_default().trim());
                    if !photos.is_empty() {
                        row["photos"] = json!(photos.len());
                        row["files"] = photos.iter().filter_map(|f| f.path.file_name()?.to_str()).collect();
                    }
                }
                if !photos.is_empty() {
                    // a permission dialog that came up meanwhile gets no Enter: the words wait in the agent's box. Not an
                    // error, a second try would type them twice.
                    match write_unblocked(st, id, &pane, b"\r") {
                        Err("blocked") => waiting = true,
                        r => r?,
                    }
                }
            }
            audit(st, phone, &pane, "mobile", text);
            Ok(if waiting { json!({"waiting": true}) } else { json!({}) })
        }
        "key" => {
            let key = p["key"].as_str().ok_or("bad_params")?;
            let bytes: &[u8] = match key {
                "esc" => b"\x1b",
                "tab" => b"\t",
                "enter" => b"\r",
                "up" => b"\x1b[A",
                "down" => b"\x1b[B",
                "1" => b"1",
                "2" => b"2",
                "3" => b"3",
                _ => return Err("bad_params"),
            };
            // the same refusals as text: shell pane, password prompt, permission dialog (that one goes through `answer`)
            telegram::typed_code(&pane, "x")?;
            write_unblocked(st, id, &pane, bytes)?;
            audit(st, phone, &pane, "mobile_key", key);
            Ok(json!({}))
        }
        "answer" => {
            let r = ui("pane.answer", json!({"pane": id, "key": p["key"], "text": p["text"], "seq": p["seq"]}))?;
            if r["sent"] == true {
                audit(st, phone, &pane, "mobile_answer", p["key"].as_str().or(p["text"].as_str()).unwrap_or_default());
            }
            Ok(r)
        }
        // the list may have moved since the phone read it: the turn must still be the one the user saw
        _ => {
            let turns = ui("git.turns", json!({"pane": id}))?;
            if !turns.as_array().into_iter().flatten().any(|t| t["i"] == p["i"] && t["start"] == p["start"] && !p["start"].is_null()) {
                return Err("no_such_turn");
            }
            let r = ui("git.turn_restore", json!({"pane": id, "i": p["i"]}))?;
            audit(st, phone, &pane, "mobile_restore", &p["i"].to_string());
            Ok(r)
        }
    }
}

/// The folder pasted images and files from Telegram go to (SEC-34)
fn paste(st: &State) -> Option<PathBuf> {
    Some(Path::new(&st.pane_sock).parent()?.join("paste"))
}

/// SEC-34: 24 hours and a file in the paste folder goes. The app does this when it opens; a host has no app.
pub(super) fn sweep_paste(st: &State) {
    st.mobile.lock().unwrap().photos.retain(|f| f.file.is_none() || f.at.elapsed() < PHOTO_WAIT);
    for e in paste(st).and_then(|d| fs::read_dir(d).ok()).into_iter().flatten().flatten() {
        let old = e.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|d| d.as_secs() > 24 * 3600);
        if old {
            let _ = fs::remove_file(e.path());
        }
    }
}

/// The agent's prompt hook, before the status changes: the phone reads the chat again on that change
pub(super) fn on_prompt(st: &State, id: u64, pane: &Pane, texts: &Value) {
    let telegram = pane.tg_text.lock().unwrap().clone();
    for t in texts.as_array().into_iter().flatten().filter_map(Value::as_str) {
        st.mobile.lock().unwrap().prompt(id, t, telegram.as_deref());
    }
}

fn layout() -> Value {
    fs::read_to_string(config::layout_path()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

/// Installed agents that have their own built-in profile (`claude`, `codex`, …)
fn agents(st: &Arc<State>) -> Vec<(String, String, String)> {
    let found = ui_method(st, 0, "agents.detect", &json!({})).unwrap_or_default();
    let profs = st.profiles.lock().unwrap();
    found.as_array().into_iter().flatten().filter(|a| a["installed"] == true).filter_map(|a| {
        let pr = profs.iter().find(|x| a["agent"] == x.id.as_str() && x.agent == x.id)?;
        Some((pr.id.clone(), a["name"].as_str()?.to_string(), pr.permission.clone()))
    }).collect()
}

/// TECH 74.14: the workspace a headless daemon gives the phone when it has no layout (only the desktop app writes one)
const HEADLESS_WS: &str = "headless";

/// This machine's own workspaces (an SSH host's belong to that host's daemon). A headless daemon without any gets one
/// named after the host, in ~/gembala; it lives here only, the layout is not written.
fn local_workspaces(st: &State) -> Vec<Value> {
    let l = layout();
    let ws: Vec<Value> = l["workspaces"].as_array().into_iter().flatten().filter(|w| w["host"].is_null()).cloned().collect();
    if ws.is_empty() && st.headless {
        return vec![json!({"id": HEADLESS_WS, "name": host_name().trim_end_matches(".local"), "default": true})];
    }
    ws
}

/// TECH 74.14: ~/gembala is made 0700 the first time an agent starts there. Something else already at that path (a
/// file, a symlink, followed nowhere) is refused; a folder already there is used as it is. Not a sandbox: the agent
/// still runs as this user.
fn gembala_dir() -> Result<String, &'static str> {
    use std::os::unix::fs::DirBuilderExt;
    let home = std::env::var("HOME").unwrap_or_default();
    if !home.starts_with('/') {
        return Err("ws_folder");
    }
    let dir = Path::new(&home).join("gembala");
    match fs::symlink_metadata(&dir) {
        Ok(m) if m.is_dir() => {}
        Err(e) if e.kind() == io::ErrorKind::NotFound => fs::DirBuilder::new().mode(0o700).create(&dir).map_err(|_| "ws_folder")?,
        _ => return Err("ws_folder"),
    }
    Ok(dir.to_string_lossy().into_owned())
}

/// FR-123 (8): what "Obrolan baru" may pick from.
fn options(st: &Arc<State>) -> Res {
    let home = std::env::var("HOME").unwrap_or_default();
    // TECH 79.14: the folder is shown, never sent back (`start` still takes only ws, agent, text)
    let ws: Vec<Value> = local_workspaces(st).iter().map(|w| {
        let root = if w["default"] == true { "~/gembala".to_string() } else { tilde(w["root"].as_str().unwrap_or("~"), &home) };
        json!({"id": w["id"], "name": w["name"], "color": w["color"], "root": root, "default": w["default"] == true})
    }).collect();
    let mut v = json!({"workspaces": ws, "agents": agents(st).into_iter().map(|(id, name, perm)| json!({"id": id, "name": name, "permission": perm})).collect::<Vec<_>>()});
    // only a host whose memory can be read says how many agents fit; the refusal itself stays `hoststats::guard`
    if let Some((total, _)) = hoststats::mem().filter(|_| st.headless) {
        let (suggested, max) = hoststats::limits(total);
        v["room"] = json!({"running": hoststats::running(st), "suggested": suggested, "max": max});
    }
    Ok(v)
}

/// A folder as the phone shows it: the home prefix becomes `~`, so the machine's user name isn't sent along
fn tilde(root: &str, home: &str) -> String {
    match root.strip_prefix(home).filter(|_| home.starts_with('/')) {
        Some(rest) if rest.is_empty() || rest.starts_with('/') => format!("~{rest}"),
        _ => root.to_string(),
    }
}

/// TECH 79.15: who holds the memory, for a `wake` or `start` refused for RAM: the three largest agents on this machine
fn ram_detail(st: &State) -> Option<Value> {
    let s = hoststats::stats(st).ok()?;
    let rows = s["panes"].as_array()?.iter().filter_map(|r| {
        let pane = st.pane(&json!({"pane": r["pane"]})).ok()?;
        Some((pane.agent_name()?, r["rss"].as_u64()?))
    }).collect();
    Some(json!({"ram": {"total": s["ram"]["total"], "available": s["ram"]["available"], "panes": biggest(rows)}}))
}

fn biggest(mut rows: Vec<(String, u64)>) -> Vec<Value> {
    rows.sort_by_key(|r| std::cmp::Reverse(r.1));
    rows.into_iter().take(3).map(|(name, rss)| json!({"name": name, "rss": rss})).collect()
}

/// SEC-45 (5): the phone names a workspace, an agent, and the first message. Folder, command, account, and permission
/// mode are this machine's own; a request carrying anything else is refused, not trimmed.
fn start(st: &Arc<State>, phone: &str, p: &Value) -> Res {
    if p.as_object().is_none_or(|o| o.keys().any(|k| !["ws", "agent", "text"].contains(&k.as_str()))) {
        return Err("not_allowed");
    }
    let (ws, agent) = (p["ws"].as_str().ok_or("bad_params")?, p["agent"].as_str().ok_or("bad_params")?);
    let text = msg::sanitize(p["text"].as_str().ok_or("bad_params")?)?;
    if text.trim().is_empty() || text.chars().count() > 4000 {
        return Err("bad_text");
    }
    let wss = local_workspaces(st);
    let w = wss.iter().find(|w| w["id"] == ws).ok_or("no_such_ws")?;
    if !agents(st).iter().any(|a| a.0 == agent) {
        return Err("no_such_profile");
    }
    // held until the pane is counted, so two phones at once can't both take the last place
    static ONE: Mutex<()> = Mutex::new(());
    let one = ONE.lock().unwrap();
    let here: Vec<u64> = st.panes.lock().unwrap().keys().copied().collect();
    let n = {
        let mut d = st.mobile.lock().unwrap();
        d.started.retain(|p| here.contains(p));
        d.started.len()
    };
    if !st.headless && n >= STARTED_MAX {
        return Err("phone_limit");
    }
    // the same launch as the app's own new tab (`createPane` in +page.svelte): Claude gets its session id from outside
    let session = (agent == "claude").then(new_secret).transpose().map_err(|_| "io")?
        .map(|h| format!("{}-{}-4{}-a{}-{}", &h[..8], &h[8..12], &h[13..16], &h[17..20], &h[20..32]));
    let root = if w["default"] == true { gembala_dir()? } else { w["root"].as_str().filter(|r| r.starts_with(['/', '~'])).unwrap_or("~").to_string() };
    let r = create_pane(st, &json!({"profile": agent, "workspace": ws, "cwd": root, "account": w["accounts"][agent], "brief": w["brief"], "session": session}), &[])?;
    let id = r["pane"].as_u64().ok_or("io")?;
    st.mobile.lock().unwrap().started.push(id);
    drop(one);
    changed(st);
    let pane = st.pane(&json!({"pane": id}))?;
    queue_user(st, id, &pane, text.trim().to_string())?;
    st.mobile.lock().unwrap().note(id, "me", text.trim());
    audit(st, phone, &pane, "mobile_start", text.trim());
    // the app gives it a tab; with no window open it finds the pane in `pane.list` at its next start
    ui_broadcast(st, &line(json!({"event": "mobile.opened", "params": {"pane": id, "workspace": ws, "agent": agent, "name": r["name"], "hist": r["hist"], "session": session, "account": w["accounts"][agent]}})));
    Ok(json!({"pane": id}))
}

/// TECH 74.9, pen 174: a message to a pane asleep on a host wakes it (the RAM guard as for `host.wake`) and waits in
/// its queue. A shell can't be woken from here: the phone doesn't type to shells.
fn wake(st: &Arc<State>, phone: &str, p: &Value) -> Res {
    if p.as_object().is_none_or(|o| o.keys().any(|k| !["key", "text"].contains(&k.as_str()))) {
        return Err("not_allowed");
    }
    let key = p["key"].as_str().ok_or("bad_params")?;
    let text = msg::sanitize(p["text"].as_str().ok_or("bad_params")?)?;
    if text.trim().is_empty() || text.chars().count() > 4000 {
        return Err("bad_text");
    }
    let shell = st.asleep.lock().unwrap().iter().find(|r| r["key"] == key).ok_or("no_such_pane")?["agent"] == "shell";
    if shell {
        return Err("shell");
    }
    let id = hostpanes::wake(st, key, &Value::Null)?["pane"].as_u64().ok_or("no_such_pane")?;
    let pane = st.pane(&json!({"pane": id}))?;
    queue_user(st, id, &pane, text.trim().to_string())?;
    st.mobile.lock().unwrap().note(id, "me", text.trim());
    audit(st, phone, &pane, "mobile_wake", text.trim());
    Ok(json!({"pane": id}))
}

/// Check and write under the status lock: a permission dialog that comes up in between never gets the Enter
fn write_unblocked(st: &State, id: u64, pane: &Pane, data: &[u8]) -> Result<(), &'static str> {
    {
        let status = pane.status.lock().unwrap();
        if *status == "blocked" {
            return Err("blocked");
        }
        (&pane.terminal()?.master).write_all(data).map_err(|_| "io")?;
    }
    *pane.typed_at.lock().unwrap() = Some(Instant::now());
    set_status(st, id, pane, "idle", Some("done"));
    Ok(())
}

fn chat(st: &State, id: u64) -> Res {
    let pane = st.pane(&json!({"pane": id}))?;
    if pane.terminal().is_err() {
        return structured::chat(&pane);
    }
    let mut rows: Vec<Value> = st.mobile.lock().unwrap().log.get(&id).into_iter().flatten().cloned().collect();
    // the door was opened after this answer: still show the latest one
    if rows.is_empty()
        && let Some(t) = pane.last_msg.lock().unwrap().as_deref()
    {
        rows.push(json!({"who": "agent", "text": git::redact(&telegram::mask_secrets(t)), "at": null}));
    }
    Ok(json!(rows))
}

/// `status_changed`: the agent's last answer of a finished turn (its own stop hook) goes into the phone's chat
pub(super) fn on_status(st: &State, id: u64, pane: &Pane, status: &str) {
    if status != "done" {
        return;
    }
    let Some(t) = pane.last_msg.lock().unwrap().clone() else { return };
    let mut d = st.mobile.lock().unwrap();
    if d.open.is_some() {
        let t = git::redact(&telegram::mask_secrets(&t));
        if d.log.get(&id).and_then(|q| q.back()).is_none_or(|b| b["text"] != t.as_str()) {
            d.note(id, "agent", &t);
        }
    }
}

/// TECH 79.8, FR-123 (14): the phone makes its own notice from what the bot would have sent. Returns the notice's
/// number when a connected phone asked for this kind: the bot then holds its message until `acked` says no phone
/// showed it. Nothing goes out while the user is at the Mac, as with the bot.
pub(super) fn notice(st: &State, id: u64, pane: &Pane, status: &str) -> Option<u64> {
    if status != "blocked" {
        notice_gone(st, id);
    }
    pane.agent_name()?;
    let (kind, text) = match status {
        "blocked" => {
            let d = dialog(st, id, pane, true);
            let asks = d["asks"] == true;
            let text = if asks { &d["question"] } else { &d["ask"] };
            (if asks { "ask" } else { "blocked" }, text.as_str().unwrap_or_default().to_string())
        }
        // a turn cut off by the usage limit ends as "done" too (one hook says both): `notice_limit` has told that
        "done" if !pane.claude.lock().unwrap().shell && pane.limit.lock().unwrap().is_none() => ("done", pane.last_preview.lock().unwrap().clone().unwrap_or_default()),
        _ => return None,
    };
    let n = tell(st, id, pane, kind, &text, Value::Null)?;
    if status == "blocked" {
        NOTICE_UP.lock().unwrap().push(id);
    }
    Some(n)
}

/// FR-123 (14): the agent hit its usage limit (FR-93). The phone writes the reset time in its own clock.
pub(super) fn notice_limit(st: &State, id: u64, pane: &Pane, reset_at: Option<i64>) {
    tell(st, id, pane, "limit", "", json!(reset_at));
}

/// One notice to every phone that asked for `kind`, while the user is away from this machine
fn tell(st: &State, id: u64, pane: &Pane, kind: &str, text: &str, reset_at: Value) -> Option<u64> {
    let outs: Vec<Out> = st.mobile.lock().unwrap().live.iter().filter(|l| l.notify.contains(&kind)).map(|l| l.out.clone()).collect();
    if outs.is_empty() || !telegram::away_now(st) {
        return None;
    }
    let n = NOTICE_N.fetch_add(1, Ordering::Relaxed) + 1;
    let name = telegram::label(&pane.title.lock().unwrap(), &pane.agent_name().unwrap_or_default()).unwrap_or_else(|| pane.name.lock().unwrap().clone());
    let text: String = git::redact(&telegram::mask_secrets(text)).chars().take(200).collect();
    let v = json!({"event": "notice", "params": {"n": n, "kind": kind, "pane": id, "name": name, "text": text, "reset_at": reset_at}});
    // off this thread: a phone that stopped reading must not hold a status change
    thread::spawn(move || outs.iter().for_each(|o| drop(push(o, &v))));
    Some(n)
}

/// Answered somewhere else, or the pane is gone: the "needs you" notice on the phone goes
fn notice_gone(st: &State, id: u64) {
    let mut up = NOTICE_UP.lock().unwrap();
    if let Some(i) = up.iter().position(|p| *p == id) {
        up.remove(i);
        let outs: Vec<Out> = st.mobile.lock().unwrap().live.iter().filter(|l| !l.notify.is_empty()).map(|l| l.out.clone()).collect();
        thread::spawn(move || outs.iter().for_each(|o| drop(push(o, &json!({"event": "notice_gone", "params": {"pane": id}})))));
    }
}

/// Waits up to `within` for a phone to say notice `n` is on its screen
pub(super) fn acked(n: u64, within: Duration) -> bool {
    let t0 = Instant::now();
    loop {
        if NOTICE_OK.lock().unwrap().contains(&n) {
            return true;
        }
        if t0.elapsed() >= within {
            return false;
        }
        thread::sleep(Duration::from_millis(200));
    }
}

pub(super) fn forget(st: &State, id: u64) {
    notice_gone(st, id);
    let mut d = st.mobile.lock().unwrap();
    d.log.remove(&id);
    let before = d.started.len();
    d.started.retain(|p| *p != id);
    let counted = d.started.len() != before;
    drop(d);
    if counted {
        changed(st);
    }
}

/// FR-125: a pane goes to sleep; what was said in it stays readable, in RAM as before
pub(super) fn slept(st: &State, id: u64, key: &str) {
    if !st.mobile.lock().unwrap().on {
        return;
    }
    let Ok(Value::Array(rows)) = chat(st, id) else { return };
    st.mobile.lock().unwrap().slept.insert(key.into(), rows.into());
}

/// The sleeper is awake as pane `id`, or gone for good (`None`)
pub(super) fn woke(st: &State, key: &str, id: Option<u64>) {
    let mut d = st.mobile.lock().unwrap();
    if let (Some(mut rows), Some(id)) = (d.slept.remove(key), id) {
        // the new pane may have said something already: that comes after
        rows.extend(d.log.remove(&id).unwrap_or_default());
        d.log.insert(id, rows);
    }
}

/// SEC-45 (7): who did it is the phone's name
fn audit(st: &State, phone: &str, pane: &Pane, kind: &str, body: &str) {
    if let Some(a) = &st.audit {
        let m = bus::Msg { id: String::new(), from: 0, from_name: format!("mobile:{phone}"), to: 0, to_name: pane.name.lock().unwrap().clone(), body: body.into(), reply_to: None, hop: 0, is_reply: false, at: std::time::SystemTime::now(), tag: Default::default() };
        a.write(kind, &m, None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_typed_at_the_computer_reach_the_chat_once() {
        let mut d = Door { open: Some(Arc::new(AtomicBool::new(false))), ..Default::default() };
        d.prompt(1, "tanpa HP", None);
        assert!(d.log.is_empty(), "no phone, nothing kept");
        d.phones.push(Phone { id: "a".into(), name: "a".into(), key: "a".into(), since: 1, seen: 1, write: true });
        d.note(1, "me", "jalanin\ntesnya");
        d.note(1, "me", "ini layarnya")["photos"] = json!(2);
        d.prompt(1, "jalanin tesnya", None); // the phone's own, back through the hook
        d.prompt(1, "[Gembala · from user]\nini layarnya [Image #1] [Image #2]", None);
        d.prompt(1, "jalanin tesnya", None); // the same words again, typed this time
        d.prompt(1, "dari tele", Some("dari tele"));
        d.prompt(1, "[Gembala · from codex-1 · msg_1]\nhalo", None);
        d.prompt(1, "<task-notification>x", None);
        let got: Vec<_> = d.log[&1].clone().into_iter().map(|r| (r["text"].as_str().unwrap().to_string(), r["from"].as_str().map(String::from))).collect();
        let got: Vec<_> = got.iter().map(|(t, f)| (t.as_str(), f.as_deref())).collect();
        // a photo without words, not heard yet: what is typed next is not taken for it
        *d.note(2, "me", "") = json!({"who": "me", "text": "", "photos": 1, "files": ["ab12.jpg"]});
        d.prompt(2, "lanjut", None);
        d.prompt(2, "/tmp/paste/ab12.jpg", None);
        assert_eq!(d.log[&2].iter().map(|r| (r["text"].as_str().unwrap(), r["heard"] == true)).collect::<Vec<_>>(), [("", true), ("lanjut", false)]);
        assert_eq!(got, [("jalanin\ntesnya", None), ("ini layarnya", None), ("jalanin tesnya", Some("mac")), ("dari tele", Some("telegram"))]);
        d.open = None;
        d.prompt(3, "pintu tutup", None);
        assert!(!d.log.contains_key(&3));
    }

    #[test]
    fn door_file_round_trip() {
        let (k, _) = link::keypair().unwrap();
        let text = json!({"on": true, "write": false, "port": 47600, "key": link::encode(&k), "phones": [
            {"id": "a", "name": "Pixel", "key": link::encode(&[9; 32]), "since": 1, "seen": 2},
            {"id": "b", "name": "broken key", "key": "??"}]}).to_string();
        let d = Door::load(&text);
        assert!(d.on && !d.write && d.port == 47600 && d.phones.len() == 1 && d.phones[0].name == "Pixel");
        // a list from before TECH 85.5 has no right per phone: as it was
        assert!(d.phones[0].write);
        // no key of our own = nothing a phone could trust: stays off
        assert!(!Door::load(r#"{"on":true}"#).on && !Door::load("junk").on);
    }

    /// TECH 85.5
    #[test]
    fn phones_not_seen_for_long_are_dropped() {
        const DAY: u64 = 86400;
        let now = 1000 * DAY;
        let phone = |id: &str, since: u64, seen: u64| Phone { id: id.into(), name: id.into(), key: String::new(), since: now - since * DAY, seen: if seen == 0 { 0 } else { now - seen * DAY }, write: true };
        let all = || Door { phones: vec![phone("91", 200, 91), phone("89", 200, 89), phone("baru", 10, 0), phone("tak-pernah", 91, 0)], ..Default::default() };
        let left = |d: &Door| d.phones.iter().map(|p| p.id.clone()).collect::<Vec<_>>();
        let mut d = all();
        assert!(d.drop_stale(now, 90, &[]) && left(&d) == ["89", "baru"] && d.untold == ["91", "tak-pernah"]);
        assert_eq!(d.dropped[0], ("91".into(), now - 91 * DAY, now));
        assert!(!d.drop_stale(now, 90, &[]), "nothing left to drop");
        let mut d = all();
        assert!(!d.drop_stale(now, 0, &[]) && d.phones.len() == 4, "0 = never");
        // connected all along, then the daemon starts again with nobody connected yet
        let mut d = all();
        assert!(d.drop_stale(now, 90, &["91".into()]) && left(&d) == ["91", "89", "baru"]);
        assert!(!d.drop_stale(now + 60, 90, &[]) && left(&d) == ["91", "89", "baru"]);
    }

    #[test]
    fn names_from_the_phone_are_cleaned() {
        assert_eq!(clean_name(&json!("  Pixel\n\u{1b}[31m 8 ")), "Pixel[31m 8");
        assert_eq!((clean_name(&json!(" ")), clean_name(&Value::Null)), ("HP".into(), "HP".into()));
    }
    /// TECH 79.8: the bot's message is dropped only for a notice a phone said it showed
    #[test]
    fn a_notice_counts_as_shown_only_when_a_phone_said_so() {
        NOTICE_OK.lock().unwrap().push(7_000_001);
        assert!(acked(7_000_001, Duration::ZERO));
        let t0 = Instant::now();
        assert!(!acked(7_000_002, Duration::from_millis(300)));
        assert!(t0.elapsed() >= Duration::from_millis(300));
    }

    /// TECH 79.14, 79.15: what the phone is shown about a folder and about who holds the memory
    #[test]
    fn the_phone_sees_folders_without_the_user_name_and_the_three_largest_agents() {
        assert_eq!(tilde("/home/budi/kerja/api", "/home/budi"), "~/kerja/api");
        assert_eq!((tilde("/home/budi", "/home/budi"), tilde("/home/budiman/x", "/home/budi")), ("~".into(), "/home/budiman/x".into()));
        assert_eq!((tilde("/srv/app", "/home/budi"), tilde("/srv/app", "")), ("/srv/app".into(), "/srv/app".into()));
        let rows = vec![("a".to_string(), 10), ("b".into(), 40), ("c".into(), 30), ("d".into(), 20)];
        assert_eq!(json!(biggest(rows)), json!([{"name": "b", "rss": 40}, {"name": "c", "rss": 30}, {"name": "d", "rss": 20}]));
    }
}
