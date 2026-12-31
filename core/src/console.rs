//! FR-127 (TECH 72): `gembala` with no arguments in a terminal on a host. Lists the panes, opens one, `Ctrl+]` goes back.
//! The pane is drawn through a terminal emulator (`vt100`) instead of passing its bytes on: clipboard and notification
//! sequences (SEC-14) never reach this terminal, and the last row stays ours.

use base64::{Engine, engine::general_purpose::STANDARD as B64};
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, IsTerminal, Read, Write};
use std::num::NonZeroU16;
use std::os::unix::net::UnixStream;
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::time::{Duration, Instant};

/// alternate screen off, cursor on, mouse, paste and focus modes off, keypad normal, colours and scroll region reset
const RESTORE: &str = "\x1b[?1000l\x1b[?1002l\x1b[?1003l\x1b[?1005l\x1b[?1006l\x1b[?2004l\x1b[?1004l\x1b[?1l\x1b>\x1b[r\x1b[0m\x1b[0 q\x1b[?25h\x1b[?1049l";
const BACK: u8 = 0x1d; // Ctrl+]

static STOP: AtomicBool = AtomicBool::new(false);

extern "C" fn on_signal(_: libc::c_int) {
    STOP.store(true, Ordering::Relaxed);
}

static SAVED: std::sync::OnceLock<libc::termios> = std::sync::OnceLock::new();

/// Killed while the code is typed: the echo comes back first. Only async-signal-safe calls.
extern "C" fn on_signal_code(_: libc::c_int) {
    if let Some(t) = SAVED.get() {
        unsafe { libc::tcsetattr(0, libc::TCSAFLUSH, t) };
    }
    unsafe { libc::_exit(130) };
}

fn signals(f: extern "C" fn(libc::c_int)) {
    for sig in [libc::SIGTERM, libc::SIGHUP, libc::SIGINT, libc::SIGQUIT] {
        unsafe { libc::signal(sig, f as libc::sighandler_t) };
    }
}

/// The terminal's own settings, put back on drop.
struct Tty(libc::termios);

impl Tty {
    fn get() -> Option<Tty> {
        let mut t: libc::termios = unsafe { std::mem::zeroed() };
        (unsafe { libc::tcgetattr(0, &mut t) } == 0).then_some(Tty(t))
    }

    fn set(&self, change: impl Fn(&mut libc::termios)) {
        let mut t = self.0;
        change(&mut t);
        unsafe { libc::tcsetattr(0, libc::TCSAFLUSH, &t) };
    }
}

impl Drop for Tty {
    fn drop(&mut self) {
        unsafe { libc::tcsetattr(0, libc::TCSAFLUSH, &self.0) };
    }
}

struct Full(Tty);

impl Drop for Full {
    fn drop(&mut self) {
        out(RESTORE);
    }
}

fn out(s: &str) {
    let mut o = std::io::stdout().lock();
    let _ = o.write_all(s.as_bytes()).and_then(|_| o.flush());
}

fn term_size() -> (u16, u16) {
    let mut w: libc::winsize = unsafe { std::mem::zeroed() };
    unsafe { libc::ioctl(1, libc::TIOCGWINSZ, &mut w) };
    (if w.ws_row < 3 { 24 } else { w.ws_row }, if w.ws_col < 10 { 80 } else { w.ws_col })
}

/// text from a pane or a file name on our own rows: no control characters, cut to the width
fn clip(s: &str, n: usize) -> String {
    let s: String = s.chars().filter(|c| !c.is_control()).collect();
    if s.chars().count() <= n { s } else { s.chars().take(n.saturating_sub(1)).chain(['…']).collect() }
}

enum In {
    Key(Vec<u8>),
    Msg(Value),
    Gone,
}

struct Conn {
    s: UnixStream,
    rx: Receiver<In>,
    /// keys and events that came while a call waited for its answer
    held: std::collections::VecDeque<In>,
    id: u64,
}

impl Conn {
    fn send(&mut self, method: &str, params: Value) -> u64 {
        self.id += 1;
        let _ = writeln!(self.s, "{}", json!({"id": self.id, "method": method, "params": params}));
        self.id
    }

    fn call(&mut self, method: &str, params: Value) -> Result<Value, String> {
        let id = self.send(method, params);
        let end = Instant::now() + Duration::from_secs(20);
        while !STOP.load(Ordering::Relaxed) {
            match self.rx.recv_timeout(Duration::from_millis(200)) {
                Ok(In::Msg(v)) if v["id"] == id => return v.get("result").cloned().ok_or_else(|| v["error"]["code"].as_str().unwrap_or("io").to_string()),
                Ok(In::Gone) | Err(RecvTimeoutError::Disconnected) => break,
                Ok(x) => self.held.push_back(x),
                Err(_) if Instant::now() > end => return Err("timeout".into()),
                Err(_) => {}
            }
        }
        Err("gone".into())
    }

    /// `None` = nothing for `wait`
    fn next(&mut self, wait: Duration) -> Option<In> {
        if let Some(x) = self.held.pop_front() {
            return Some(x);
        }
        match self.rx.recv_timeout(wait) {
            Ok(x) => Some(x),
            Err(RecvTimeoutError::Timeout) => None,
            Err(RecvTimeoutError::Disconnected) => Some(In::Gone),
        }
    }
}

/// One hello per connection: the daemon closes it after a refusal.
fn hello(code: Option<&str>) -> Result<(UnixStream, Value), String> {
    let dir = crate::daemon::default_dir();
    let mut s = crate::ipc::ui_stream(&dir).map_err(|_| "no_daemon".to_string())?;
    let from = std::env::var("SSH_CONNECTION").ok().and_then(|c| c.split(' ').next().map(String::from)).unwrap_or_default();
    let mut l = String::new();
    writeln!(s, "{}", json!({"id": 0, "method": "hello", "params": {"proto": crate::daemon::PROTO, "client": "console", "code": code, "from": from}}))
        .and_then(|_| {
            // byte by byte: nothing after this line may be lost in a buffer
            let mut b = [0u8; 1];
            while s.read(&mut b)? == 1 && b[0] != b'\n' {
                l.push(b[0] as char);
            }
            Ok(())
        })
        .map_err(|_| "io".to_string())?;
    let v: Value = serde_json::from_str(&l).map_err(|_| "io".to_string())?;
    v.get("result").cloned().map(|r| (s, r)).ok_or_else(|| v["error"]["code"].as_str().unwrap_or("io").to_string())
}

fn say(e: &str) -> String {
    match e {
        "console_off" => "Opening panes over ssh is off. Turn it on in the Gembala app: Settings > SSH Hosts.\nBuka pane lewat ssh lagi mati. Nyalain di app Gembala: Pengaturan > Host SSH.",
        "console_changed" => "The saved code was changed outside Gembala, so nobody can get in. Make a new code in the app.\nKode di host ini berubah dari luar Gembala. Bikin kode baru di app.",
        "console_locked" => "Too many wrong codes. Try again in 10 minutes.\nKode salah terlalu sering. Coba lagi 10 menit lagi.",
        "in_pane" => "This doesn't work inside a Gembala pane.\nNggak bisa dipakai dari dalam pane Gembala.",
        "no_daemon" => "Gembala isn't running on this host.\nGembala lagi nggak jalan di host ini.",
        _ => return format!("gembala: {e}"),
    }
    .into()
}

/// `None` = not the place for it, the caller prints the usage text.
pub fn run() -> Option<ExitCode> {
    if !std::io::stdin().is_terminal() || !std::io::stdout().is_terminal() {
        return None;
    }
    let mut first = hello(None).err().unwrap_or_default();
    // a restarted host with the feature on: its daemon starts now. Without the file nobody asked for a daemon here.
    if first == "no_daemon" && crate::config::path().with_file_name("console.json").exists() && crate::start_headless(&crate::daemon::default_dir()).is_ok() {
        first = hello(None).err().unwrap_or_default();
    }
    match first.as_str() {
        "code_required" => {}
        // a Mac, a Linux desktop, or a daemon older than this
        "not_headless" | "unauthorized" => return None,
        "no_daemon" if cfg!(target_os = "macos") => return None,
        e => {
            eprintln!("{}", say(e));
            return Some(ExitCode::FAILURE);
        }
    }
    let tty = Tty::get()?;
    let _ = SAVED.set(tty.0);
    signals(on_signal_code);
    let (s, who) = loop {
        eprint!("Code / Kode: ");
        tty.set(|t| t.c_lflag &= !libc::ECHO);
        let mut code = String::new();
        let n = std::io::stdin().lock().take(256).read_line(&mut code);
        tty.set(|_| ());
        eprintln!();
        if n.unwrap_or(0) == 0 || code.trim().is_empty() {
            return Some(ExitCode::FAILURE);
        }
        match hello(Some(&code)) {
            Ok(x) => break x,
            Err(e) if e == "bad_code" => eprintln!("Wrong code. / Kode salah."),
            Err(e) => {
                eprintln!("{}", say(&e));
                return Some(ExitCode::FAILURE);
            }
        }
    };
    signals(on_signal);
    // the release build aborts on panic, no Drop runs
    let saved = tty.0;
    let old = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |i| {
        out(RESTORE);
        unsafe { libc::tcsetattr(0, libc::TCSAFLUSH, &saved) };
        old(i);
    }));
    let (tx, rx) = channel();
    let (r, keys) = (BufReader::new(s.try_clone().ok()?), tx.clone());
    std::thread::spawn(move || {
        for l in r.lines().map_while(Result::ok) {
            if let Ok(v) = serde_json::from_str(&l) && tx.send(In::Msg(v)).is_err() {
                return;
            }
        }
        let _ = tx.send(In::Gone);
    });
    std::thread::spawn(move || {
        let mut b = [0u8; 4096];
        while let Ok(n) = std::io::stdin().read(&mut b) {
            if keys.send(if n == 0 { In::Gone } else { In::Key(b[..n].to_vec()) }).is_err() || n == 0 {
                return;
            }
        }
        let _ = keys.send(In::Gone);
    });
    let id = who["lang"] == "id";
    let mut c = Conn { s, rx, held: Default::default(), id: 0 };
    let gone = {
        let full = Full(tty);
        full.0.set(|t| unsafe { libc::cfmakeraw(t) });
        out("\x1b[?1049h");
        lists(&mut c, who["host"].as_str().unwrap_or("?"), id)
    };
    if gone && !STOP.load(Ordering::Relaxed) {
        eprintln!("{}", if id { "Sesi ini diputus. Pane-nya tetap jalan." } else { "This session was closed. The panes keep running." });
    }
    Some(ExitCode::SUCCESS)
}

fn word(status: &str, id: bool) -> &'static str {
    match (status, id) {
        ("working", true) => "kerja",
        ("working", _) => "working",
        ("blocked", true) => "butuh lu",
        ("blocked", _) => "needs you",
        ("done", true) => "selesai",
        ("done", _) => "done",
        ("idle", true) => "diam",
        ("idle", _) => "idle",
        ("tidur", true) => "tidur",
        ("tidur", _) => "asleep",
        ("keputus", true) => "keputus di tengah kerja",
        ("keputus", _) => "cut off mid-turn",
        _ => "",
    }
}

fn draw(v: &Value, host: &str, sel: usize, note: &str, id: bool) {
    let (rows, cols) = term_size();
    let w = usize::from(cols);
    let gb = |k: &str| v["ram"][k].as_f64().unwrap_or(0.0) / 1_073_741_824.0;
    let mut s = String::from("\x1b[?25l\x1b[0m\x1b[H\x1b[2J");
    let ram = if v["ram"].is_null() { String::new() } else {
        let (used, total) = (format!("{:.1}", (gb("total") - gb("available")).max(0.0)), format!("{:.0}", gb("total").round().max(1.0)));
        if id { format!("   RAM {} dari {total} GB", used.replace('.', ",")) } else { format!("   RAM {used} of {total} GB") }
    };
    s += &format!("\x1b[1m{}\x1b[0m\r\n\r\n", clip(&format!("{host}{ram}"), w));
    let list = v["panes"].as_array().map(Vec::as_slice).unwrap_or_default();
    if list.is_empty() {
        s += if id { "Belum ada pane di host ini.\r\n" } else { "No panes on this host.\r\n" };
    }
    // the chosen row stays in view on a short terminal
    let room = usize::from(rows).saturating_sub(5).max(1);
    let from = (sel + 1).saturating_sub(room);
    for (i, p) in list.iter().enumerate().skip(from).take(room) {
        let n = if i < 9 { (i + 1).to_string() } else { " ".into() };
        let text = |k: &str| p[k].as_str().unwrap_or("").to_string();
        let row = format!("{n}  {:<20}  {:<24}  {}", clip(&text("name"), 20), word(&text("status"), id), text("cwd"));
        s += &format!("{}{}\x1b[0m\r\n", if i == sel { "\x1b[7m" } else { "" }, clip(&row, w));
    }
    let help = if id { "angka/panah + Enter: buka   q: keluar" } else { "number/arrows + Enter: open   q: quit" };
    s += &format!("\x1b[{};1H{}", rows - 1, clip(note, w));
    s += &format!("\x1b[{rows};1H\x1b[2m{}\x1b[0m", clip(help, w));
    out(&s);
}

/// The pane list. True = the daemon closed the connection, false = the user left.
fn lists(c: &mut Conn, host: &str, id: bool) -> bool {
    let (mut sel, mut note) = (0usize, String::new());
    let (mut v, mut at) = (Value::Null, None::<Instant>);
    let mut size = term_size();
    let mut dirty = true;
    // a sleeper the RAM guard warned about: the same choice again starts it anyway
    let mut warned: Option<String> = None;
    loop {
        if at.is_none_or(|t| t.elapsed() > Duration::from_secs(2)) {
            match c.call("console.list", json!({})) {
                Ok(x) => {
                    dirty |= x != v;
                    v = x;
                }
                Err(_) => return true,
            }
            at = Some(Instant::now());
        }
        let n = v["panes"].as_array().map_or(0, Vec::len);
        sel = sel.min(n.saturating_sub(1));
        if term_size() != size {
            size = term_size();
            dirty = true;
        }
        if std::mem::take(&mut dirty) {
            draw(&v, host, sel, &note, id);
        }
        if STOP.load(Ordering::Relaxed) {
            return false;
        }
        let key = match c.next(Duration::from_millis(300)) {
            Some(In::Key(k)) => k,
            Some(In::Gone) => return true,
            _ => continue,
        };
        dirty = true;
        let open = match key.as_slice() {
            b"q" | b"\x03" | b"\x04" => return false,
            b"\x1b[A" | b"\x1bOA" | b"k" => {
                sel = sel.saturating_sub(1);
                continue;
            }
            b"\x1b[B" | b"\x1bOB" | b"j" => {
                sel += 1;
                continue;
            }
            b"\r" | b"\n" if n > 0 => sel,
            [d @ b'1'..=b'9'] if usize::from(d - b'1') < n => usize::from(d - b'1'),
            _ => continue,
        };
        sel = open;
        let mut p = v["panes"][open].clone();
        note.clear();
        if let Some(key) = p["key"].as_str().map(String::from) {
            let over = warned.take().as_deref() == Some(key.as_str());
            match c.call("host.wake", json!({"key": key, "over": over})) {
                Ok(r) => p["pane"] = r["pane"].clone(),
                Err(e) => {
                    note = match (e.as_str(), id) {
                        ("ram_tight", true) => "RAM host udah mepet. Pilih lagi buat tetap nyalain.",
                        ("ram_tight", _) => "The host is low on RAM. Choose it again to start it anyway.",
                        ("ram_full", true) => "RAM host udah penuh sama agent. Tidurin satu dulu dari app.",
                        ("ram_full", _) => "The host's RAM is full of agents. Put one to sleep in the app first.",
                        ("no_session", true) => "Id sesinya nggak kecatat. Bangunin dari app buat mulai sesi baru.",
                        ("no_session", _) => "Its session id was never recorded. Wake it in the app to start a new session.",
                        _ => &e,
                    }
                    .into();
                    if e == "ram_tight" {
                        warned = Some(key);
                    }
                    if e == "gone" {
                        return true;
                    }
                    continue;
                }
            }
        }
        warned = None;
        match pane(c, &p, host, id) {
            Left::Back => {}
            Left::Ended => note = if id { "Pane itu udah ditutup." } else { "That pane was closed." }.into(),
            Left::Gone => return true,
            Left::Quit => return false,
        }
        at = None;
    }
}

enum Left {
    Back,
    Ended,
    Gone,
    Quit,
}

type Term = vt100::Parser;

fn nz(n: u16) -> NonZeroU16 {
    NonZeroU16::new(n).unwrap_or(NonZeroU16::MIN)
}

/// Our size to the pane, its history into a fresh emulator (each part at the size it was written in).
fn attach(c: &mut Conn, pane: &Value, rows: u16, cols: u16) -> Result<Term, String> {
    // events of an earlier attach are in the snapshot already
    c.held.retain(|x| !matches!(x, In::Msg(_)));
    let a = c.call("pane.attach", json!({"pane": pane, "rows": rows, "cols": cols}))?;
    c.held.retain(|x| !matches!(x, In::Msg(_)));
    let mut t = Term::new(nz(rows), nz(cols), 0);
    let data = |v: &Value| v.as_str().and_then(|d| B64.decode(d).ok()).unwrap_or_default();
    for s in a["segments"].as_array().into_iter().flatten() {
        t.set_size(nz(s["rows"].as_u64().unwrap_or(24) as u16), nz(s["cols"].as_u64().unwrap_or(80) as u16));
        t.process(&data(&s["data"]));
    }
    t.set_size(nz(rows), nz(cols));
    t.process(&data(&a["snapshot"]));
    Ok(t)
}

fn pane(c: &mut Conn, p: &Value, host: &str, id: bool) -> Left {
    let fail = |e: String| if e == "gone" { Left::Gone } else { Left::Ended };
    let which = p["pane"].clone();
    let mut size = term_size();
    let mut t = match attach(c, &which, size.0 - 1, size.1) {
        Ok(t) => t,
        Err(e) => return fail(e),
    };
    let mut shown: Option<vt100::Screen> = None;
    let mut back: Option<Instant> = None;
    // our size is the pane's until someone types in the app; then the next key here takes it back
    let mut p = p.clone();
    let mut asked = (0u64, Instant::now());
    let back_text = if id { "Ctrl+] balik ke daftar" } else { "Ctrl+] back to the list" };
    // the folder too: a shell pane has no prompt text of its own (the app's editor shows it, FR-59)
    let bar = |(rows, cols): (u16, u16), p: &Value| {
        let w = usize::from(cols);
        let text = |k: &str| p[k].as_str().unwrap_or("");
        let left: Vec<String> = [text("name"), word(text("status"), id), host, text("cwd")].iter().filter(|x| !x.is_empty()).map(|x| clip(x, 40)).collect();
        // cut on the left part, so the way back is always readable
        let left = clip(&format!(" {}", left.join(" · ")), w.saturating_sub(back_text.chars().count() + 3));
        let text = clip(&format!("{left}   {back_text}"), w);
        format!("\x1b7\x1b[{rows};1H\x1b[0;7m{text:<w$}\x1b[0m\x1b8")
    };
    let left = loop {
        if STOP.load(Ordering::Relaxed) {
            break Left::Quit;
        }
        if back.is_some_and(|b| b.elapsed() > Duration::from_millis(350)) {
            break Left::Back;
        }
        if term_size() != size {
            size = term_size();
            match attach(c, &which, size.0 - 1, size.1) {
                Ok(x) => (t, shown) = (x, None),
                Err(e) => return fail(e),
            }
        }
        if asked.0 == 0 && asked.1.elapsed() > Duration::from_secs(1) {
            asked = (c.send("console.list", json!({})), Instant::now());
        }
        // everything that is already here goes into one redraw
        let mut wait = if shown.is_none() { Duration::ZERO } else { Duration::from_millis(100) };
        let until = Instant::now() + Duration::from_millis(30);
        let mut over = None;
        while let Some(x) = c.next(wait) {
            wait = Duration::ZERO;
            match x {
                In::Gone => over = Some(Left::Gone),
                In::Msg(v) if v["params"]["pane"] == which => match v["event"].as_str() {
                    Some("pane.output") => t.process(&v["params"]["data"].as_str().and_then(|d| B64.decode(d).ok()).unwrap_or_default()),
                    Some("pane.exit") => over = Some(Left::Ended),
                    // this terminal was too slow and lost output: start from the pane's history again
                    Some("pane.lag") => match attach(c, &which, size.0 - 1, size.1) {
                        Ok(x) => (t, shown) = (x, None),
                        Err(e) => return fail(e),
                    },
                    _ => {}
                },
                In::Msg(v) if asked.0 != 0 && v["id"] == asked.0 => {
                    asked = (0, Instant::now());
                    if let Some(x) = v["result"]["panes"].as_array().and_then(|l| l.iter().find(|x| x["pane"] == which))
                        && *x != p
                    {
                        p = x.clone();
                        out(&bar(size, &p));
                    }
                }
                In::Msg(_) => {}
                In::Key(k) => {
                    let size_of = |k: &str| p[k].as_u64().unwrap_or(0);
                    if size_of("rows") != 0 && (size_of("rows"), size_of("cols")) != (u64::from(size.0 - 1), u64::from(size.1)) {
                        match attach(c, &which, size.0 - 1, size.1) {
                            Ok(x) => (t, shown) = (x, None),
                            Err(e) => return fail(e),
                        }
                        (p["rows"], p["cols"], asked.0) = (json!(size.0 - 1), json!(size.1), 0);
                    }
                    let mut send = Vec::with_capacity(k.len());
                    for b in k {
                        if b != BACK {
                            send.push(b);
                        } else if back.take().is_some() {
                            send.push(b); // twice = the key itself, for the program in the pane
                        } else {
                            back = Some(Instant::now());
                        }
                    }
                    if !send.is_empty() {
                        c.send("pane.write", json!({"pane": which, "data": B64.encode(send)}));
                    }
                }
            }
            if over.is_some() || Instant::now() > until {
                break;
            }
        }
        if let Some(x) = over {
            break x;
        }
        let now = t.screen().clone();
        match &shown {
            None => out(&format!("\x1b[0m{}{}{}", now.contents_formatted(), now.input_mode_formatted(), bar(size, &p))),
            Some(old) => {
                let d = now.contents_diff(old) + &now.input_mode_diff(old);
                if !d.is_empty() {
                    out(&d);
                }
            }
        }
        shown = Some(now);
    };
    // the list needs plain keys again
    out("\x1b[?1000l\x1b[?1002l\x1b[?1003l\x1b[?1005l\x1b[?1006l\x1b[?2004l\x1b[?1l\x1b>\x1b[0m\x1b[0 q");
    if matches!(left, Left::Back | Left::Ended) && c.call("console.leave", json!({})).is_err() {
        return Left::Gone;
    }
    left
}
