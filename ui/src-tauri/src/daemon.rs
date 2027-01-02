//! UI channel client (TECH section 8, T1): secret from the login store (macOS Keychain, Linux Secret Service); when the
//! daemon isn't running, the UI launches it and receives the secret through `hand.sock` (a pipe in the fallback).

use base64::{Engine, engine::general_purpose::STANDARD};
use ed25519_dalek::{Signer, SigningKey};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::os::unix::net::UnixStream;
#[cfg(target_os = "macos")]
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex};
use std::thread;

pub const KC_SERVICE: &str = "dev.gembala.app";

/// A login-store lookup: the item, or nothing there, or there but unreadable. The last two both read as "no value",
/// but only `Absent` may be replaced: a denied or failed read (`Locked`) must not overwrite an item that exists, or a
/// user who refuses the password dialog would silently get a fresh item each time (SEC-44).
enum Got {
    Found(String),
    Absent,
    Locked,
}

/// macOS Keychain: the only "not there" is `errSecItemNotFound`; a refused dialog is `errSecAuthFailed` and any other
/// status (no interaction allowed, …) is also a read that failed, not an absence.
#[cfg(target_os = "macos")]
fn secret_lookup(account: &str) -> Got {
    const ITEM_NOT_FOUND: i32 = -25300; // errSecItemNotFound
    match security_framework::passwords::get_generic_password(KC_SERVICE, account) {
        Ok(bytes) => String::from_utf8(bytes).map_or(Got::Locked, Got::Found),
        Err(e) if e.code() == ITEM_NOT_FOUND => Got::Absent,
        Err(_) => Got::Locked,
    }
}

/// Secret Service: `NoEntry` is the only absence; any other error is a store that wouldn't answer.
#[cfg(not(target_os = "macos"))]
fn secret_lookup(account: &str) -> Got {
    match keyring::Entry::new(KC_SERVICE, account).and_then(|e| e.get_password()) {
        Ok(s) => Got::Found(s),
        Err(keyring::Error::NoEntry) => Got::Absent,
        Err(_) => Got::Locked,
    }
}

/// SEC-20: the UI channel secret in the login store, same service/account words on every system. A read that failed
/// reads the same as no value; callers that must tell them apart use `secret_lookup`.
fn secret_get(account: &str) -> Option<String> {
    match secret_lookup(account) {
        Got::Found(s) => Some(s),
        Got::Absent | Got::Locked => None,
    }
}

#[cfg(target_os = "macos")]
fn secret_set(account: &str, secret: &str) -> Result<(), String> {
    security_framework::passwords::set_generic_password(KC_SERVICE, account, secret.as_bytes()).map_err(|e| e.to_string())
}

#[cfg(not(target_os = "macos"))]
fn secret_set(account: &str, secret: &str) -> Result<(), String> {
    keyring::Entry::new(KC_SERVICE, account).map_err(|e| e.to_string())?.set_password(secret).map_err(|e| e.to_string())
}

/// FR-48: forget this app's item (Settings > Security > "Forget secret").
pub fn secret_forget(account: &str) {
    #[cfg(target_os = "macos")]
    let _ = security_framework::passwords::delete_generic_password(KC_SERVICE, account);
    #[cfg(not(target_os = "macos"))]
    if let Ok(e) = keyring::Entry::new(KC_SERVICE, account) {
        let _ = e.delete_credential();
    }
}

pub struct Client {
    /// Daemon disconnected = false; the caller makes a new client (criterion 17: the daemon is launched again).
    pub alive: Arc<std::sync::atomic::AtomicBool>,
    /// SEC-20: the daemon recognizes this UI from its code signature (the secret isn't used)
    pub signed: bool,
    /// FR-114 / SEC-44: SHA-256 fingerprint of the remote host's active pair list (`None` for local).
    pub pairs_fp: Option<String>,
    /// FR-114: captured SSH stderr for diagnostics/dialogs (empty for local).
    pub stderr: Arc<Mutex<String>>,
    w: Mutex<Box<dyn Write + Send>>,
    pending: Arc<Mutex<HashMap<u64, Sender<Value>>>>,
    next: Mutex<u64>,
    child: Mutex<Option<Child>>,
}

fn err(msg: impl Into<String>) -> io::Error {
    io::Error::other(msg.into())
}

/// Linux SEC-20 lapis 1: connect to the abstract UI socket named in `<rundir>/ui.addr` (0600). A kernel without a
/// Landlock scope has no such file, and the daemon then listens on the path socket.
#[cfg(target_os = "linux")]
fn abstract_connect(name: &str) -> io::Result<UnixStream> {
    use std::os::fd::FromRawFd;
    let bytes = name.as_bytes();
    let mut sa: libc::sockaddr_un = unsafe { std::mem::zeroed() };
    if bytes.is_empty() || bytes.len() + 1 >= sa.sun_path.len() {
        return Err(err("abstract name"));
    }
    sa.sun_family = libc::AF_UNIX as libc::sa_family_t;
    for (i, b) in bytes.iter().enumerate() {
        sa.sun_path[i + 1] = *b as libc::c_char;
    }
    let len = (std::mem::size_of::<libc::sa_family_t>() + 1 + bytes.len()) as libc::socklen_t;
    let fd = unsafe { libc::socket(libc::AF_UNIX, libc::SOCK_STREAM | libc::SOCK_CLOEXEC, 0) };
    if fd == -1 {
        return Err(io::Error::last_os_error());
    }
    if unsafe { libc::connect(fd, (&raw const sa).cast(), len) } == -1 {
        let e = io::Error::last_os_error();
        unsafe { libc::close(fd) };
        return Err(e);
    }
    Ok(unsafe { UnixStream::from_raw_fd(fd) })
}

/// UI channel of the daemon in `dir`: the abstract socket the run folder names (Linux lapis 1), else the path socket.
fn ui_stream(dir: &std::path::Path) -> io::Result<UnixStream> {
    #[cfg(target_os = "linux")]
    if let Ok(s) = std::fs::read_to_string(dir.join("ui.addr")) {
        let name = s.trim();
        if !name.is_empty() && !name.contains('/') && let Ok(s) = abstract_connect(name) {
            return Ok(s);
        }
    }
    UnixStream::connect(dir.join("ui.sock"))
}

/// Same folder as the daemon's `core::os::runtime_dir`: `$TMPDIR/gembala` on macOS, `$XDG_RUNTIME_DIR/gembala` on Linux.
pub fn rundir() -> PathBuf {
    // tests and demo daemons only: a release build ignores it (core `rundir_override`)
    if cfg!(debug_assertions) && let Some(p) = std::env::var_os("GEMBALA_RUNDIR") {
        return p.into();
    }
    // macOS TMPDIR is already per user; the /tmp fallback is still checked by the daemon's `ensure_private_dir`
    let base = |k: &str| std::env::var_os(k).filter(|x| !x.is_empty()).map(PathBuf::from);
    #[cfg(target_os = "linux")]
    if let Some(d) = base("XDG_RUNTIME_DIR") {
        return d.join("gembala");
    }
    base("TMPDIR").unwrap_or_else(|| "/tmp".into()).join("gembala")
}

pub type OnEvent = Arc<dyn Fn(Value) + Send + Sync>;

/// Connect to the daemon; launch it if it isn't there. `on_event` receives daemon events.
pub fn connect(on_event: OnEvent) -> io::Result<Client> {
    connect_try(on_event, true)
}

fn connect_try(on_event: OnEvent, retry: bool) -> io::Result<Client> {
    let dir = rundir();
    // one secret per run folder: dev, tests, and the installed app don't overwrite each other
    let account = format!("ui-secret:{}", dir.display());
    // Debug builds only (measuring tools, tests): secret from env, no Keychain. Release builds don't have
    // this path, because SEC-20 forbids the UI channel secret in the environment.
    #[cfg(debug_assertions)]
    let dev = std::env::var("GEMBALA_DEV_SECRET").ok();
    #[cfg(not(debug_assertions))]
    let dev: Option<String> = None;
    if let (Some(secret), Ok(s)) = (&dev, ui_stream(&dir)) {
        return Client::open(s, secret, on_event);
    }
    // socket first: the Keychain is only touched when needed. Keychain items of a self-signed app are tied to the build's cdhash,
    // so reading/writing an old build's item brings up a macOS permission dialog on every update.
    let Ok(s) = ui_stream(&dir) else {
        let secret = spawn_daemon()?;
        let c = Client::open(ui_stream(&dir)?, &secret, on_event)?;
        // SEC-20: the daemon recognizes the UI from its signature = no Keychain needed. Build without a certificate:
        // the secret is stored for reconnecting; a failed save doesn't fail this session.
        // Measuring/test tools (debug build + GEMBALA_DEV_SECRET) don't write to the user's Keychain.
        if !c.signed
            && dev.is_none()
            && let Err(e) = secret_set(&account, &secret)
        {
            eprintln!("simpan rahasia: {e}");
        }
        return Ok(c);
    };
    // a daemon stopping on its own (FR-20: no UI, panes idle) closes the socket in the middle of hello:
    // wait for it to exit, then connect or launch a new daemon
    let closing = |e: &io::Error| matches!(e.kind(), io::ErrorKind::BrokenPipe | io::ErrorKind::ConnectionReset | io::ErrorKind::UnexpectedEof);
    // SEC-20: no secret first (a macOS app build is recognized by its signature); Linux answers `unauthorized` and the
    // secret from the login store below follows — it is the proof on both of Linux's paths (TECH 21.8)
    match Client::open(s, "", on_event.clone()) {
        Ok(c) => return Ok(c),
        Err(e) if closing(&e) && retry => {
            thread::sleep(std::time::Duration::from_millis(500));
            return connect_try(on_event, false);
        }
        Err(e) if closing(&e) => return Err(e),
        #[cfg(target_os = "linux")]
        Err(e) if e.kind() == io::ErrorKind::PermissionDenied => return Err(e),
        Err(_) => {} // rejected: try the secret from the Keychain
    }
    let s = ui_stream(&dir)?;
    match secret_get(&account) {
        // ponytail: daemon alive but the Keychain secret is stale/missing; automatic reset in FR-49 (Phase 1)
        Some(secret) => match Client::open(s, &secret, on_event.clone()) {
            Err(e) if retry && closing(&e) => {
                thread::sleep(std::time::Duration::from_millis(500));
                connect_try(on_event, false)
            }
            r => r.map_err(|e| err(format!("{e}; stop the old daemon with: pkill -f 'gembala daemon'"))),
        },
        None => Err(err("the daemon is running but its secret isn't in the login store; stop it with: pkill -f 'gembala daemon'")),
    }
}

/// Daemon binary: helper app inside the bundle (release), or `gembala` next to the app binary (dev: `target/debug`).
pub fn daemon_exe() -> Option<PathBuf> {
    let me = std::env::current_exe().ok()?;
    let helper = me.parent()?.parent()?.join("Helpers/Gembala Daemon.app/Contents/MacOS/gembala");
    Some(if helper.exists() { helper } else { me.with_file_name("gembala") })
}

/// FR-20: macOS launches the daemon helper through LaunchServices (`open`), because processes started by the app
/// (setsid, double-fork, disclaim, even a `launchctl bootstrap` job) land in the app's coalition and loginwindow stops
/// them when the app closes, pane shells and agents included (tested 2 Nov 2026). Linux has no coalition: `setsid` plus a
/// direct spawn is enough (the app's systemd scope stays alive while the daemon lives). Both hand the secret over
/// `hand.sock` in the run folder (`0700`), and the UI only accepts it from this install's daemon binary.
fn spawn_daemon() -> io::Result<String> {
    use std::os::unix::fs::DirBuilderExt;
    let exe = daemon_exe().ok_or_else(|| err("path app tidak terbaca"))?;
    let dir = rundir();
    std::fs::DirBuilder::new().recursive(true).mode(0o700).create(&dir)?;
    let hand = dir.join("hand.sock");
    let _ = std::fs::remove_file(&hand);
    let l = std::os::unix::net::UnixListener::bind(&hand)?;
    // the previous daemon log is kept one generation for diagnosis
    let log = dir.join("daemon.log");
    let _ = std::fs::rename(&log, dir.join("daemon.log.1"));
    #[cfg(target_os = "macos")]
    {
        let helper = exe.ancestors().nth(3).filter(|p| p.extension().is_some_and(|e| e == "app")).map(|p| p.to_path_buf());
        match helper {
            Some(app) => spawn_open(&app, &exe, &hand, &log, l).or_else(|e| {
                eprintln!("helper daemon: {e}; daemon dijalankan langsung");
                spawn_child(&exe)
            }),
            None => spawn_child(&exe),
        }
    }
    #[cfg(not(target_os = "macos"))]
    accept_hand(&exe, &hand, l, detach(&exe, &hand, &log))
}

/// macOS: `open -g -n` puts the daemon in its own app instance, never in the UI's coalition.
#[cfg(target_os = "macos")]
fn spawn_open(app: &std::path::Path, exe: &std::path::Path, hand: &std::path::Path, log: &std::path::Path, l: std::os::unix::net::UnixListener) -> io::Result<String> {
    let mut c = Command::new("/usr/bin/open");
    c.args(["-g", "-n", "--stderr"]).arg(log);
    // the app environment is passed on as when the daemon was the app's child (panes inherit it)
    for (k, v) in std::env::vars_os() {
        let (Some(k), Some(v)) = (k.to_str(), v.to_str()) else { continue };
        if !k.starts_with("XPC_") && !k.starts_with("__CF") {
            c.arg("--env").arg(format!("{k}={v}"));
        }
    }
    c.arg(app).args(["--args", "daemon", "--secret-sock"]).arg(hand);
    let out = c.output()?;
    if !out.status.success() {
        return Err(err(format!("open: {}", String::from_utf8_lossy(&out.stderr).trim())));
    }
    accept_hand(exe, hand, l, Ok(()))
}

/// Linux: direct spawn in its own session, stderr into the daemon log; the app doesn't wait for it.
#[cfg(not(target_os = "macos"))]
fn detach(exe: &std::path::Path, hand: &std::path::Path, log: &std::path::Path) -> io::Result<()> {
    use std::os::unix::process::CommandExt;
    let mut c = Command::new(exe);
    c.args(["daemon", "--secret-sock"]).arg(hand).stdin(Stdio::null()).stdout(Stdio::null());
    c.stderr(Stdio::from(std::fs::OpenOptions::new().append(true).create(true).open(log)?));
    unsafe {
        c.pre_exec(|| {
            libc::setsid();
            Ok(())
        });
    }
    let mut child = c.spawn().map_err(|e| err(format!("jalankan {}: {e}", exe.display())))?;
    // the daemon lives until it's stopped on purpose; reap it so the app doesn't keep a zombie
    thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

/// Secret through `hand.sock`: the daemon only writes when the socket owner is this install's `gembala-ui`, and the UI
/// only accepts it from this install's daemon binary (`peer_path`).
fn accept_hand(exe: &std::path::Path, hand: &std::path::Path, l: std::os::unix::net::UnixListener, launched: io::Result<()>) -> io::Result<String> {
    use std::time::{Duration, Instant};
    launched?;
    l.set_nonblocking(true)?;
    let deadline = Instant::now() + Duration::from_secs(10);
    let s = loop {
        match l.accept() {
            Ok((s, _)) => break s,
            Err(e) if e.kind() == io::ErrorKind::WouldBlock && Instant::now() < deadline => thread::sleep(Duration::from_millis(50)),
            Err(e) => return Err(err(format!("the daemon didn't hand over its secret: {e}"))),
        }
    };
    let _ = std::fs::remove_file(hand);
    s.set_nonblocking(false)?;
    s.set_read_timeout(Some(Duration::from_secs(5)))?;
    if peer_path(&s) != exe.canonicalize().ok() {
        return Err(err("serah-terima rahasia dari proses selain daemon Gembala"));
    }
    let mut secret = String::new();
    BufReader::new(s).read_line(&mut secret)?;
    let secret = secret.trim().to_string();
    if secret.is_empty() {
        return Err(err("daemon gagal start (daemon lain masih jalan?)"));
    }
    Ok(secret)
}

/// Binary path of the process at the other end of the socket.
#[cfg(target_os = "macos")]
fn peer_path(s: &UnixStream) -> Option<PathBuf> {
    use std::os::fd::AsRawFd;
    use std::os::unix::ffi::OsStrExt;
    let mut pid: libc::pid_t = 0;
    let mut len = std::mem::size_of::<libc::pid_t>() as libc::socklen_t;
    if unsafe { libc::getsockopt(s.as_raw_fd(), libc::SOL_LOCAL, libc::LOCAL_PEERPID, (&raw mut pid).cast(), &mut len) } != 0 {
        return None;
    }
    let mut buf = [0u8; 4 * libc::MAXPATHLEN as usize];
    let n = unsafe { libc::proc_pidpath(pid, buf.as_mut_ptr().cast(), buf.len() as u32) };
    let p = PathBuf::from(std::ffi::OsStr::from_bytes(&buf[..usize::try_from(n).ok().filter(|&n| n > 0)?]));
    p.canonicalize().ok()
}

/// Linux: `SO_PEERCRED` carries the pid; `/proc/<pid>/exe` its binary.
#[cfg(target_os = "linux")]
fn peer_path(s: &UnixStream) -> Option<PathBuf> {
    use std::os::fd::AsRawFd;
    let mut c: libc::ucred = unsafe { std::mem::zeroed() };
    let mut len = std::mem::size_of::<libc::ucred>() as libc::socklen_t;
    if unsafe { libc::getsockopt(s.as_raw_fd(), libc::SOL_SOCKET, libc::SO_PEERCRED, (&raw mut c).cast(), &mut len) } != 0 {
        return None;
    }
    std::fs::read_link(format!("/proc/{}/exe", c.pid)).ok().and_then(|p| p.canonicalize().ok())
}

/// SEC-42: the server end of `ui.sock` must be this install's daemon before hello (an agent can replace the socket or
/// `ui.addr`, and hello carries the secret on Linux). Linux: the peer's binary path. macOS: a signed UI demands the daemon
/// helper's identifier and the UI's own certificate from the live process (a path breaks when an update moved the old
/// bundle while its daemon kept running); an unsigned build (dev) falls back to the path.
fn verify_daemon(s: &UnixStream, exe: Option<&std::path::Path>) -> io::Result<()> {
    #[cfg(target_os = "macos")]
    let by_code = own_leaf().map(|leaf| peer_code_ok(s, &format!(r#"identifier "dev.gembala.app.daemon" and certificate leaf = H"{leaf}""#)));
    #[cfg(not(target_os = "macos"))]
    let by_code: Option<bool> = None;
    let ok = by_code.unwrap_or_else(|| {
        let expected = exe.and_then(|p| p.canonicalize().ok());
        expected.is_some() && peer_path(s) == expected
    });
    if ok { Ok(()) } else { Err(io::Error::new(io::ErrorKind::PermissionDenied, "UI connection refused: server is not this install's Gembala daemon")) }
}

/// Certificate leaf hash of this UI's own signature (`None` = unsigned or ad-hoc build).
#[cfg(target_os = "macos")]
fn own_leaf() -> Option<String> {
    let out = Command::new("/usr/bin/codesign").args(["-d", "-r-"]).arg(std::env::current_exe().ok()?).output().ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    let at = text.find("certificate leaf = H\"")? + "certificate leaf = H\"".len();
    let hash = text.get(at..at + 40)?;
    hash.bytes().all(|b| b.is_ascii_hexdigit()).then(|| hash.to_string())
}

/// The process at the other end (audit token at connect, immune to exec and PID reuse) satisfies `requirement`.
#[cfg(target_os = "macos")]
fn peer_code_ok(s: &UnixStream, requirement: &str) -> bool {
    use core_foundation::base::TCFType;
    use core_foundation::data::CFData;
    use security_framework::os::macos::code_signing::{Flags, GuestAttributes, SecCode, SecRequirement};
    use std::os::fd::AsRawFd;
    let mut token = [0u8; 32];
    let mut len = token.len() as libc::socklen_t;
    if unsafe { libc::getsockopt(s.as_raw_fd(), libc::SOL_LOCAL, libc::LOCAL_PEERTOKEN, token.as_mut_ptr().cast(), &mut len) } != 0 || len as usize != token.len() {
        return false;
    }
    let data = CFData::from_buffer(&token);
    let mut attrs = GuestAttributes::new();
    attrs.set_audit_token(data.as_concrete_TypeRef());
    let Ok(req) = requirement.parse::<SecRequirement>() else { return false };
    SecCode::copy_guest_with_attribues(None, &attrs, Flags::NONE).is_ok_and(|code| code.check_validity(Flags::NONE, &req).is_ok())
}

/// Old way (macOS without a helper): a direct child of the app, secret through descriptor 3.
#[cfg(target_os = "macos")]
fn spawn_child(exe: &std::path::Path) -> io::Result<String> {
    use std::os::fd::{FromRawFd, OwnedFd};
    let mut fds = [0; 2];
    if unsafe { libc::pipe(fds.as_mut_ptr()) } == -1 {
        return Err(io::Error::last_os_error());
    }
    let (r, w) = unsafe { (OwnedFd::from_raw_fd(fds[0]), OwnedFd::from_raw_fd(fds[1])) };
    for fd in fds {
        unsafe { libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC) };
    }
    let wfd = fds[1];
    let mut c = Command::new(exe);
    c.args(["daemon", "--secret-fd", "3"]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    unsafe {
        c.pre_exec(move || {
            libc::setsid();
            if libc::dup2(wfd, 3) == -1 { Err(io::Error::last_os_error()) } else { Ok(()) }
        });
    }
    c.spawn().map_err(|e| err(format!("jalankan {}: {e}", exe.display())))?;
    drop(c);
    drop(w);
    let mut secret = String::new();
    BufReader::new(std::fs::File::from(r)).read_line(&mut secret)?;
    let secret = secret.trim().to_string();
    if secret.is_empty() {
        return Err(err("daemon gagal start (daemon lain masih jalan?)"));
    }
    Ok(secret)
}

/// FR-114: reject empty, reserved `"local"`, leading `-` (SSH option injection), or whitespace/control chars.
pub(crate) fn host_name_ok(name: &str) -> bool {
    !name.is_empty() && name != "local" && !name.starts_with('-') && !name.chars().any(|c| c.is_whitespace() || c.is_control())
}

/// FR-114: remote `gembala` binary path; defaults to `"gembala"`, custom paths must be absolute and shell-safe.
pub(crate) fn remote_bin(bin: Option<&str>) -> io::Result<&str> {
    let Some(b) = bin.filter(|s| !s.is_empty() && *s != "gembala") else {
        return Ok("gembala");
    };
    if b.starts_with('/') && b.bytes().all(|c| c.is_ascii_alphanumeric() || b"/._-+@:".contains(&c)) {
        Ok(b)
    } else {
        Err(err("invalid_bin"))
    }
}

const HOST_CHECK_SCRIPT: &str = r#"g=$(command -v gembala 2>/dev/null || true)
if [ -z "$g" ]; then
  for p in "$HOME/.local/bin/gembala" /usr/local/bin/gembala; do
    if [ -x "$p" ]; then g=$p; break; fi
  done
fi
v=""
if [ -n "$g" ]; then
  v=$("$g" --version 2>/dev/null | head -n 1 || true)
fi
l=$(loginctl show-user "${USER:-$(id -un)}" -p Linger --value 2>/dev/null | head -n 1 || true)
case "$l" in yes|no) ;; *) l=unknown ;; esac
o=$(uname -s 2>/dev/null || true)
a=$(uname -m 2>/dev/null || true)
w=false
if [ -z "$g" ] || [ "$g" = "$HOME/.local/bin/gembala" ]; then w=true; fi
esc() { printf '%s' "$1" | sed 's/\\/\\\\/g; s/"/\\"/g' | tr -d '\r\n'; }
printf '{"ssh":true,"gembala":"%s","version":"%s","linger":"%s","os":"%s","arch":"%s","own":%s}\n' "$(esc "$g")" "$(esc "$v")" "$l" "$(esc "$o")" "$(esc "$a")" "$w"
"#;

fn parse_host_check(stdout: &[u8]) -> io::Result<Value> {
    let text = String::from_utf8_lossy(stdout);
    let v = text
        .lines()
        .rev()
        .find_map(|l| serde_json::from_str::<Value>(l.trim()).ok().filter(|v| v.get("ssh").and_then(Value::as_bool) == Some(true)))
        .ok_or_else(|| err("invalid_host_check"))?;
    let linger = match v["linger"].as_str() {
        Some("yes") => "yes",
        Some("no") => "no",
        _ => "unknown",
    };
    Ok(json!({
        "ssh": true,
        "gembala": v["gembala"].as_str().unwrap_or(""),
        "version": v["version"].as_str().unwrap_or(""),
        "linger": linger,
        "os": v["os"].as_str().unwrap_or(""),
        "arch": v["arch"].as_str().unwrap_or(""),
        "own": v["own"] == true,
        // FR-114 (TECH 62.7): "" = this app can put its own version there, else why not
        "install": crate::hostbin::possible(v["os"].as_str().unwrap_or(""), v["arch"].as_str().unwrap_or(""), v["own"] == true).err().unwrap_or(""),
    }))
}

/// An unreachable host: ssh itself waits for the system's TCP limit, over a minute.
const CONNECT_TIMEOUT: &str = "ConnectTimeout=15";
/// A host that is reached but never finishes the login (Tailscale SSH waiting for a browser login) or never answers.
const ANSWER_TIME: std::time::Duration = std::time::Duration::from_secs(30);

/// Ends the ssh process `pid` unless the returned sender is dropped in time; what ssh printed until then becomes the
/// error the user sees. Drop it before the process is waited for elsewhere, its pid is free after that.
fn stop_after(pid: u32, time: std::time::Duration) -> Sender<()> {
    let (tx, rx) = channel();
    thread::spawn(move || {
        if rx.recv_timeout(time) == Err(std::sync::mpsc::RecvTimeoutError::Timeout) {
            unsafe { libc::kill(pid as i32, libc::SIGTERM) };
        }
    });
    tx
}

/// FR-114: probe SSH reachability, remote `gembala` path/version, systemd linger, and OS in one round trip.
pub fn check_host(name: &str) -> io::Result<Value> {
    if !host_name_ok(name) {
        return Err(err("invalid_host"));
    }
    let mut child = Command::new("/usr/bin/ssh")
        .args(["-T", "-o", "BatchMode=yes", "-o", CONNECT_TIMEOUT, "--", name, "sh", "-s"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin.write_all(HOST_CHECK_SCRIPT.as_bytes())?;
    }
    let answered = stop_after(child.id(), ANSWER_TIME);
    let out = child.wait_with_output()?;
    drop(answered);
    if !out.status.success() {
        let cap = out.stderr.len().min(16 * 1024);
        let stderr = String::from_utf8_lossy(&out.stderr[..cap]).trim().to_string();
        return Err(err(if stderr.is_empty() { format!("ssh exited with {}", out.status) } else { stderr }));
    }
    parse_host_check(&out.stdout)
}

/// FR-114 (pen 87): the hosts `~/.ssh/config` names, for the "add a machine" list.
pub fn ssh_hosts() -> Vec<Value> {
    let text = std::env::var_os("HOME").and_then(|h| std::fs::read_to_string(std::path::Path::new(&h).join(".ssh/config")).ok());
    parse_ssh_hosts(&text.unwrap_or_default())
}

// ponytail: no `Include` and no `Match`; a host only named there can still be typed, ssh itself knows it
fn parse_ssh_hosts(text: &str) -> Vec<Value> {
    let mut out: Vec<Value> = Vec::new();
    let mut from = 0; // the entries of the block being read
    for line in text.lines() {
        let line = line.trim();
        let Some((key, val)) = line.split_once(|c: char| c.is_whitespace() || c == '=') else { continue };
        let val = val.trim_start_matches(|c: char| c.is_whitespace() || c == '=').trim_matches('"');
        let field = match key.to_ascii_lowercase().as_str() {
            "host" => {
                from = out.len();
                for name in val.split_whitespace().map(|n| n.trim_matches('"')).filter(|n| host_name_ok(n) && !n.contains(['*', '?', '!'])) {
                    if out.len() < 200 && !out.iter().any(|h| h["name"] == name) {
                        out.push(json!({"name": name, "user": "", "addr": "", "via": ""}));
                    }
                }
                continue;
            }
            "match" => {
                from = out.len();
                continue;
            }
            "hostname" => "addr",
            "user" => "user",
            "proxyjump" => "via",
            _ => continue,
        };
        // like ssh: the first value given counts
        for h in out[from..].iter_mut().filter(|h| h[field] == "") {
            h[field] = json!(val);
        }
    }
    out
}

/// FR-114 / SEC-44: forget this host's pairing key and id from the login store.
pub fn forget_host(name: &str) -> io::Result<()> {
    if !host_name_ok(name) {
        return Err(err("invalid_host"));
    }
    secret_forget(&format!("pair:{name}"));
    secret_forget(&format!("pair-id:{name}"));
    PAIRS.lock().unwrap().get_or_insert_default().remove(name);
    LOCKED.lock().unwrap().get_or_insert_default().remove(name);
    Ok(())
}

fn random_bytes<const N: usize>() -> io::Result<[u8; N]> {
    let mut buf = [0u8; N];
    std::fs::File::open("/dev/urandom")?.read_exact(&mut buf)?;
    Ok(buf)
}

fn decode_pair_key(b64: &str) -> io::Result<SigningKey> {
    let raw = STANDARD.decode(b64.trim()).map_err(|_| err("invalid_pair_key"))?;
    let seed: [u8; 32] = raw.try_into().map_err(|_| err("invalid_pair_key"))?;
    Ok(SigningKey::from_bytes(&seed))
}

/// A host's pair id and key as read from the login store, kept for this run. Every read of a Keychain item made by an
/// older build brings up a macOS password dialog (a self-signed app's items are tied to the build), so a host is read
/// once per run, not at every reconnect.
static PAIRS: Mutex<Option<HashMap<String, (String, SigningKey)>>> = Mutex::new(None);

/// SEC-44: hosts whose login-store read was refused this run (the user dismissed the dialog, no interaction allowed). A
/// reconnect retries on a timer, so without this each retry would read the Keychain again and raise the dialog again.
/// A read is tried again only on a user action (`clear_pair_lock`, from a manual reconnect), or a fresh run.
static LOCKED: Mutex<Option<HashSet<String>>> = Mutex::new(None);

/// Read the login store, but remember a host whose read was refused so a reconnect doesn't ask the store (and the user)
/// again. `Absent`/`Found` pass through `item_or_locked`; only a refusal is recorded.
fn read_or_lock(host: &str, account: &str) -> io::Result<Option<String>> {
    match item_or_locked(secret_lookup(account)) {
        Err(e) => {
            LOCKED.lock().unwrap().get_or_insert_default().insert(host.to_string());
            Err(e)
        }
        ok => ok,
    }
}

/// SEC-44: let the next `pair_of` read the login store again — a user asked for the reconnect, so the dialog is wanted.
pub(crate) fn clear_pair_lock(host: &str) {
    LOCKED.lock().unwrap().get_or_insert_default().remove(host);
}

fn pair_id_ok(s: &str) -> bool {
    s.len() == 16 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

/// The one item a host has now: `<16-hex id>:<base64 seed>`. The older form is the seed alone, its id in `pair-id:<host>`.
fn parse_pair(item: &str) -> Option<(String, SigningKey)> {
    let (id, b64) = item.trim().split_once(':')?;
    Some((id.to_string(), decode_pair_key(b64).ok()?)).filter(|(id, _)| pair_id_ok(id))
}

/// A login-store read as `pair_of` needs it: the value if present, `None` if genuinely absent (an item may then be
/// made), or the `pair_locked` error if the store holds it but wouldn't answer — the caller must not replace it.
fn item_or_locked(got: Got) -> io::Result<Option<String>> {
    match got {
        Got::Found(s) => Ok(Some(s)),
        Got::Absent => Ok(None),
        Got::Locked => Err(err("pair_locked")),
    }
}

/// SEC-44: per-host pair id and Ed25519 private key in the login store, one item (one dialog after an update, where
/// two items meant two). `create` = make what is missing on first use. An older pairing's two items are joined into
/// the one the first time they are read; the old id item is left for `forget_host`.
fn pair_of(host: &str, create: bool) -> io::Result<Option<(String, SigningKey)>> {
    let mut all = PAIRS.lock().unwrap();
    if let Some(p) = all.get_or_insert_default().get(host) {
        return Ok(Some(p.clone()));
    }
    // SEC-44: a read refused earlier this run stays refused without asking the store (and the user) again until a manual
    // reconnect clears it; the reconnect timer would otherwise raise the password dialog on every retry
    if LOCKED.lock().unwrap().get_or_insert_default().contains(host) {
        return Err(err("pair_locked"));
    }
    let account = format!("pair:{host}");
    // SEC-44: a store that has the item but won't hand it over (the user refused the dialog, no interaction allowed) is
    // never treated as "nothing here" — that would make and save a fresh key under the host the user is still paired to
    let item = read_or_lock(host, &account)?;
    let mut found = item.as_deref().and_then(parse_pair);
    if found.is_none() {
        let key = item.as_deref().map(decode_pair_key).transpose()?; // the older form: the seed alone
        // the older pairing keeps its id in a second item; a refused read there must not invent one either
        let id = match key.as_ref() {
            None => None,
            Some(_) => read_or_lock(host, &format!("pair-id:{host}"))?.filter(|s| pair_id_ok(s)),
        };
        if !create && (key.is_none() || id.is_none()) {
            return Ok(None);
        }
        let made = key.is_none() || id.is_none();
        let key = match key {
            Some(k) => k,
            None => SigningKey::from_bytes(&random_bytes::<32>()?),
        };
        let id = match id {
            Some(i) => i,
            None => random_bytes::<8>()?.iter().map(|b| format!("{b:02x}")).collect(),
        };
        let saved = secret_set(&account, &format!("{id}:{}", STANDARD.encode(key.to_bytes())));
        // new material that can't be stored is an error; joining an old pairing's items may be refused and still work
        if made {
            saved.map_err(err)?;
        }
        found = Some((id, key));
    }
    if let Some(p) = &found {
        all.get_or_insert_default().insert(host.to_string(), p.clone());
    }
    Ok(found)
}

/// SEC-44: read an existing 16-hex pair id from the login store without creating one.
pub(crate) fn existing_pair_id(host: &str) -> Option<String> {
    pair_of(host, false).ok().flatten().map(|(id, _)| id)
}

/// SEC-44: exact UTF-8 payload signed in the challenge-response handshake (TECH 62.3).
fn pair_payload(nonce: &str, boot: &str, host: &str) -> String {
    format!("gembala-pair-v1\n{nonce}\n{boot}\n{host}")
}

fn machine_name() -> String {
    #[cfg(target_os = "macos")]
    if let Ok(out) = Command::new("/usr/sbin/scutil").args(["--get", "ComputerName"]).output()
        && out.status.success()
    {
        let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if !s.is_empty() {
            return s;
        }
    }
    if let Ok(out) = Command::new("hostname").output()
        && out.status.success()
    {
        let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if !s.is_empty() {
            return s;
        }
    }
    "gembala".into()
}

/// `{"status", "active": [{"name", "since"}]}`. `active` (TECH 79.5) names the Macs a waiting one needs approval from; it
/// comes from the host, so only a short name and a number are kept, and a host older than this sends none.
fn parse_pair_response(stdout: &[u8]) -> io::Result<Value> {
    let text = String::from_utf8_lossy(stdout);
    let first = text.lines().next().unwrap_or("");
    let v: Value = serde_json::from_str(first).map_err(|_| err("invalid_pair_response"))?;
    if let Some(status) = v["status"].as_str() {
        let active: Vec<Value> = v["active"].as_array().into_iter().flatten().take(16)
            .map(|p| json!({"name": p["name"].as_str().unwrap_or("").chars().filter(|c| !c.is_control()).take(64).collect::<String>(), "since": p["since"].as_u64().unwrap_or(0)}))
            .collect();
        return Ok(json!({"status": if status == "pending" { "pending" } else { "paired" }, "active": active}));
    }
    if let Some(code) = v["error"].as_str() {
        return Err(err(code));
    }
    Err(err("missing_pair_status"))
}

/// FR-114 / SEC-44: register this Mac's public key on `name` via `ssh -T <name> <bin> pair`.
/// Returns `{"status": "paired" | "pending", "active": […]}`. Private key never leaves the login store / memory.
pub fn pair_host(name: &str, bin: Option<&str>) -> io::Result<Value> {
    if !host_name_ok(name) {
        return Err(err("invalid_host"));
    }
    // SEC-44: pairing is a user action; a read refused earlier this run must not make this button fail with pair_locked
    clear_pair_lock(name);
    let bin = remote_bin(bin)?;
    let (id, key) = pair_of(name, true)?.ok_or_else(|| err("invalid_pair_key"))?;
    let pub_b64 = STANDARD.encode(key.verifying_key().to_bytes());
    let req = json!({"pub": pub_b64, "name": machine_name(), "id": id});
    let mut child = Command::new("/usr/bin/ssh")
        .args(["-T", "--", name, bin, "pair"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    if let Some(mut stdin) = child.stdin.take() {
        writeln!(stdin, "{req}")?;
    }
    let out = child.wait_with_output()?;
    if !out.status.success() {
        if let Err(e) = parse_pair_response(&out.stdout)
            && !matches!(e.to_string().as_str(), "invalid_pair_response" | "missing_pair_status")
        {
            return Err(e);
        }
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
        if stderr.contains("usage: gembala") && !stderr.contains("gembala pair") {
            return Err(err("host_outdated"));
        }
        return Err(err(if stderr.is_empty() { format!("ssh exited with {}", out.status) } else { stderr }));
    }
    parse_pair_response(&out.stdout)
}

fn drain_stderr<R: Read>(mut r: R, buf: &Mutex<String>) {
    const MAX: usize = 16 * 1024;
    let mut tmp = [0u8; 1024];
    loop {
        match r.read(&mut tmp) {
            Ok(0) | Err(_) => break,
            Ok(n) => {
                let mut s = buf.lock().unwrap();
                if s.len() < MAX {
                    let take = (MAX - s.len()).min(n);
                    s.push_str(&String::from_utf8_lossy(&tmp[..take]));
                }
            }
        }
    }
}

/// FR-114 / SEC-44: connect to a remote host's daemon over `ssh -T ... <bin> bridge`.
pub fn connect_host(name: &str, on_event: OnEvent, interactive: bool, bin: Option<&str>) -> io::Result<Client> {
    if !host_name_ok(name) {
        return Err(err("invalid_host"));
    }
    let bin = remote_bin(bin)?;
    let (id, key) = pair_of(name, true)?.ok_or_else(|| err("invalid_pair_key"))?;
    let batch = if interactive { "BatchMode=no" } else { "BatchMode=yes" };
    let mut child = Command::new("/usr/bin/ssh")
        .args(["-T", "-o", "ServerAliveInterval=15", "-o", "ServerAliveCountMax=2", "-o", CONNECT_TIMEOUT, "-o", batch, "--", name, bin, "bridge"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let stdin = child.stdin.take().ok_or_else(|| err("ssh stdin unavailable"))?;
    let stdout = child.stdout.take().ok_or_else(|| err("ssh stdout unavailable"))?;
    let stderr = Arc::new(Mutex::new(String::new()));
    let stderr_t = child.stderr.take().map(|pipe| {
        let buf = stderr.clone();
        thread::spawn(move || drain_stderr(pipe, &buf))
    });
    // interactive: the user may be typing a password, so only they give up
    let answered = (!interactive).then(|| stop_after(child.id(), ANSWER_TIME));
    let opened = Client::open_host(stdout, Box::new(stdin), &id, &key, on_event, stderr.clone());
    drop(answered);
    match opened {
        Ok(c) => {
            *c.child.lock().unwrap() = Some(child);
            Ok(c)
        }
        Err(e) => {
            let io_drop = matches!(e.kind(), io::ErrorKind::UnexpectedEof | io::ErrorKind::BrokenPipe);
            if io_drop {
                let deadline = std::time::Instant::now() + std::time::Duration::from_millis(500);
                while std::time::Instant::now() < deadline {
                    if child.try_wait().ok().flatten().is_some() {
                        break;
                    }
                    thread::sleep(std::time::Duration::from_millis(20));
                }
            }
            if child.try_wait().ok().flatten().is_none() {
                let _ = child.kill();
                let _ = child.wait();
            }
            if let Some(t) = stderr_t {
                let _ = t.join();
            }
            let detail = stderr.lock().unwrap().trim().to_string();
            if io_drop && !detail.is_empty() {
                Err(err(detail))
            } else {
                Err(e)
            }
        }
    }
}

fn spawn_reader<R: Read + Send + 'static>(
    r: BufReader<R>,
    on_event: OnEvent,
    pending: Arc<Mutex<HashMap<u64, Sender<Value>>>>,
    alive: Arc<std::sync::atomic::AtomicBool>,
) {
    thread::spawn(move || {
        for l in r.lines() {
            let Ok(v) = serde_json::from_str::<Value>(&l.unwrap_or_default()) else { break };
            match v["id"].as_u64() {
                Some(id) => {
                    if let Some(tx) = pending.lock().unwrap().remove(&id) {
                        let _ = tx.send(v);
                    }
                }
                None => on_event(v),
            }
        }
        // calls still waiting are cancelled, not left hanging forever
        alive.store(false, std::sync::atomic::Ordering::Relaxed);
        pending.lock().unwrap().clear();
        on_event(json!({"event": "daemon.lost"}));
    });
}

impl Client {
    fn open(s: UnixStream, secret: &str, on_event: OnEvent) -> io::Result<Client> {
        Self::open_with(s, secret, on_event, daemon_exe().as_deref())
    }

    fn open_with(s: UnixStream, secret: &str, on_event: OnEvent, daemon: Option<&std::path::Path>) -> io::Result<Client> {
        verify_daemon(&s, daemon)?;
        let mut r = BufReader::new(s.try_clone()?);
        let mut w: Box<dyn Write + Send> = Box::new(s);
        let hello = json!({"id": 0, "method": "hello", "params": {"proto": 1, "client": "ui", "secret": secret}});
        writeln!(w, "{hello}")?;
        let mut l = String::new();
        if r.read_line(&mut l)? == 0 {
            return Err(io::ErrorKind::UnexpectedEof.into()); // the daemon closes the socket before answering
        }
        let v: Value = serde_json::from_str(&l).unwrap_or(Value::Null);
        if v.get("result").is_none() {
            return Err(err(format!("hello rejected: {}", v["error"]["code"])));
        }
        let pending: Arc<Mutex<HashMap<u64, Sender<Value>>>> = Arc::default();
        let alive = Arc::new(std::sync::atomic::AtomicBool::new(true));
        spawn_reader(r, on_event, pending.clone(), alive.clone());
        let signed = v["result"]["signed"].as_bool() == Some(true);
        Ok(Client { alive, signed, pairs_fp: None, stderr: Arc::default(), w: Mutex::new(w), pending, next: Mutex::new(1), child: Mutex::new(None) })
    }

    /// FR-114 / SEC-44: challenge-response handshake over an arbitrary read/write pipe (`ssh ... gembala bridge`).
    fn open_host<R: Read + Send + 'static>(
        r: R,
        mut w: Box<dyn Write + Send>,
        pair_id: &str,
        key: &SigningKey,
        on_event: OnEvent,
        stderr: Arc<Mutex<String>>,
    ) -> io::Result<Client> {
        let mut r = BufReader::new(r);
        let chal = json!({"id": 0, "method": "pair.challenge", "params": {"id": pair_id}});
        writeln!(w, "{chal}").and_then(|()| w.flush())?;
        let mut l = String::new();
        if r.read_line(&mut l)? == 0 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        let v: Value = serde_json::from_str(&l).map_err(|_| err("bad_challenge"))?;
        let Some(res) = v.get("result") else {
            let code = v["error"]["code"].as_str().unwrap_or("error");
            return Err(err(if code == "hello_required" { "host_outdated" } else { code }));
        };
        let (Some(nonce), Some(boot), Some(host), Some(pairs_fp)) =
            (res["nonce"].as_str(), res["boot"].as_str(), res["host"].as_str(), res["pairs_fp"].as_str())
        else {
            return Err(err("bad_challenge"));
        };
        let sig = key.sign(pair_payload(nonce, boot, host).as_bytes());
        let hello = json!({
            "id": 1,
            "method": "hello",
            "params": {"proto": 1, "client": "ui", "pair": {"id": pair_id, "sig": STANDARD.encode(sig.to_bytes())}}
        });
        writeln!(w, "{hello}").and_then(|()| w.flush())?;
        l.clear();
        if r.read_line(&mut l)? == 0 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        let v: Value = serde_json::from_str(&l).map_err(|_| err("bad_hello"))?;
        if v.get("result").is_none() {
            return Err(err(v["error"]["code"].as_str().unwrap_or("error")));
        }
        let pending: Arc<Mutex<HashMap<u64, Sender<Value>>>> = Arc::default();
        let alive = Arc::new(std::sync::atomic::AtomicBool::new(true));
        spawn_reader(r, on_event, pending.clone(), alive.clone());
        let signed = v["result"]["signed"].as_bool() == Some(true);
        Ok(Client { alive, signed, pairs_fp: Some(pairs_fp.to_string()), stderr, w: Mutex::new(w), pending, next: Mutex::new(1), child: Mutex::new(None) })
    }

    pub fn call(&self, method: &str, params: Value) -> Result<Value, String> {
        let id = {
            let mut n = self.next.lock().unwrap();
            *n += 1;
            *n
        };
        let (tx, rx) = channel();
        self.pending.lock().unwrap().insert(id, tx);
        let req = json!({"id": id, "method": method, "params": params});
        {
            let mut w = self.w.lock().unwrap();
            writeln!(w, "{req}").and_then(|()| w.flush()).map_err(|e| e.to_string())?;
        }
        let v = rx.recv().map_err(|_| "daemon putus".to_string())?;
        match v.get("result") {
            Some(r) => Ok(r.clone()),
            None => Err(v["error"]["code"].as_str().unwrap_or("error").to_string()),
        }
    }

    /// Tear down a remote SSH bridge client and cancel any in-flight calls.
    pub fn close(&self) {
        self.alive.store(false, std::sync::atomic::Ordering::Relaxed);
        self.pending.lock().unwrap().clear();
        if let Some(mut c) = self.child.lock().unwrap().take() {
            let _ = c.kill();
            let _ = c.wait();
        }
    }

    #[cfg(test)]
    pub(crate) fn dummy_for_test(alive: bool) -> Client {
        Client {
            alive: Arc::new(std::sync::atomic::AtomicBool::new(alive)),
            signed: false,
            pairs_fp: None,
            stderr: Arc::default(),
            w: Mutex::new(Box::new(io::sink())),
            pending: Arc::default(),
            next: Mutex::new(1),
            child: Mutex::new(None),
        }
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        if let Some(mut c) = self.child.get_mut().unwrap().take() {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::{Signature, Verifier};

    #[test]
    fn ssh_config_names_the_hosts() {
        let l = parse_ssh_hosts("# mine\nHost devbox dev2\n  HostName 10.0.4.12\n  User aufa\n  ProxyJump bastion\n  User other\nHost *\n  User all\nHost=nas\nHostname = nas.local\nHost -oProxyCommand=x web-?\n");
        assert_eq!(l.iter().map(|h| h["name"].as_str().unwrap()).collect::<Vec<_>>(), ["devbox", "dev2", "nas"]);
        assert_eq!(l[1], json!({"name": "dev2", "user": "aufa", "addr": "10.0.4.12", "via": "bastion"}));
        assert_eq!(l[2]["addr"], "nas.local");
    }

    /// SEC-44: a store that has the pair item but won't hand it over is a locked read, never an empty slot, so
    /// `pair_of` refuses instead of making a replacement key under a host the user is still paired to.
    #[test]
    fn a_refused_pair_read_is_not_an_empty_slot() {
        assert_eq!(item_or_locked(Got::Found("v".into())).unwrap().as_deref(), Some("v"));
        assert_eq!(item_or_locked(Got::Absent).unwrap(), None);
        let e = item_or_locked(Got::Locked).unwrap_err();
        assert_eq!(e.to_string(), "pair_locked");
    }

    #[test]
    fn a_refused_read_is_remembered_until_a_user_retry() {
        // SEC-44: once a host's read is refused, pair_of short-circuits without touching the store (so the reconnect
        // timer can't re-raise the dialog), until a user-driven retry clears it.
        let host = "sec44-lock-host-test";
        LOCKED.lock().unwrap().get_or_insert_default().insert(host.to_string());
        assert_eq!(pair_of(host, false).unwrap_err().to_string(), "pair_locked");
        assert_eq!(pair_of(host, true).unwrap_err().to_string(), "pair_locked"); // even create stays refused
        clear_pair_lock(host);
        assert!(!LOCKED.lock().unwrap().get_or_insert_default().contains(host));
    }

    #[test]
    fn daemon_peer_checked_before_secret() {
        let (a, mut b) = UnixStream::pair().unwrap();
        let me = std::env::current_exe().unwrap();
        assert!(verify_daemon(&a, Some(&me)).is_ok());
        assert!(verify_daemon(&a, None).is_err());
        assert!(verify_daemon(&a, Some(std::path::Path::new("/missing/gembala"))).is_err());
        let e = Client::open(a, "must-not-leak", Arc::new(|_| {})).err().unwrap();
        assert!(e.to_string().contains("server is not this install's Gembala daemon"), "{e}");
        let _ = b.set_read_timeout(Some(std::time::Duration::from_secs(1))); // macOS refuses it on a socket the peer closed
        let mut bytes = Vec::new();
        let _ = std::io::Read::read_to_end(&mut b, &mut bytes); // macOS may report a reset instead of EOF
        assert!(bytes.is_empty(), "hello sent to an untrusted server");
    }

    /// A stopping daemon closes the socket before answering hello: the error must be the kind that triggers a reconnect.
    #[test]
    #[cfg(target_os = "macos")]
    fn hello_putus_bisa_diulang() {
        // this test process stands in for the daemon, so it is the binary the path check expects
        let (a, b) = UnixStream::pair().unwrap();
        let t = thread::spawn(move || {
            let mut l = String::new();
            let _ = BufReader::new(&b).read_line(&mut l); // accept hello, then close without answering
        });
        let e = Client::open_with(a, "x", Arc::new(|_| {}), std::env::current_exe().ok().as_deref()).err().unwrap();
        t.join().unwrap();
        assert!(matches!(e.kind(), io::ErrorKind::BrokenPipe | io::ErrorKind::ConnectionReset | io::ErrorKind::UnexpectedEof), "{e:?}");
    }

    /// The code check takes the live peer's signature: this process satisfies its own cdhash, not another one.
    #[cfg(target_os = "macos")]
    #[test]
    fn peer_code_ok_membandingkan_tanda_tangan() {
        let (a, _b) = UnixStream::pair().unwrap();
        let out = Command::new("/usr/bin/codesign").args(["-d", "-vvv"]).arg(std::env::current_exe().unwrap()).output().unwrap();
        let text = String::from_utf8_lossy(&out.stderr);
        let hash = text.lines().find_map(|l| l.strip_prefix("CDHash=")).expect("test binary has a cdhash");
        assert!(peer_code_ok(&a, &format!(r#"cdhash H"{hash}""#)));
        assert!(!peer_code_ok(&a, r#"cdhash H"0000000000000000000000000000000000000000""#));
        assert!(!peer_code_ok(&a, "bukan requirement"));
    }

    /// SEC-44: signed payload format and Ed25519 verification round-trip.
    #[test]
    fn pair_payload_dan_tanda_tangan() {
        let seed = [7u8; 32];
        let key = decode_pair_key(&STANDARD.encode(seed)).unwrap();
        assert!(decode_pair_key("not-base64!").is_err());
        assert!(decode_pair_key(&STANDARD.encode([1u8; 16])).is_err());
        // one item per host: id and seed together; the older seed-only form and a bad id are not that form
        let b64 = STANDARD.encode(seed);
        let (id, k) = parse_pair(&format!("00aa11bb22cc33dd:{b64}\n")).unwrap();
        assert_eq!((id.as_str(), k.to_bytes()), ("00aa11bb22cc33dd", seed));
        assert!(parse_pair(&b64).is_none());
        assert!(parse_pair(&format!("zz:{b64}")).is_none());
        assert!(parse_pair("00aa11bb22cc33dd:not-base64!").is_none());

        let payload = pair_payload("YWJjMTIz==", "boot-1234", "devbox-id");
        assert_eq!(payload, "gembala-pair-v1\nYWJjMTIz==\nboot-1234\ndevbox-id");

        let sig = key.sign(payload.as_bytes());
        assert_eq!(sig.to_bytes().len(), 64);
        assert!(key.verifying_key().verify(payload.as_bytes(), &sig).is_ok());
        assert!(key.verifying_key().verify(b"gembala-pair-v1\nYWJjMTIz==\nother-boot\ndevbox-id", &sig).is_err());
    }

    /// FR-114 / SEC-44: Client over unidirectional pipes completes challenge-response, exposes pairs_fp, and serves calls + events.
    #[test]
    fn host_handshake_dan_call_lewat_pipa() {
        let (c2s_r, c2s_w) = io::pipe().unwrap();
        let (s2c_r, mut s2c_w) = io::pipe().unwrap();
        let key = SigningKey::from_bytes(&[42u8; 32]);
        let vk = key.verifying_key();

        let server = thread::spawn(move || {
            let mut r = BufReader::new(c2s_r);
            let mut l = String::new();
            // (a) pair.challenge
            r.read_line(&mut l).unwrap();
            let req: Value = serde_json::from_str(&l).unwrap();
            assert_eq!(req, json!({"id": 0, "method": "pair.challenge", "params": {"id": "0123456789abcdef"}}));

            // (b) challenge result
            let nonce = "dGVzdC1ub25jZS0zMmJ5dGVzAAAAAAAAAAAAAAAAAAA=";
            let boot = "aabbccdd11223344";
            let host = "daemon-host-1";
            let fp = "deadbeef01234567";
            writeln!(s2c_w, "{}", json!({"id": 0, "result": {"nonce": nonce, "boot": boot, "host": host, "pairs_fp": fp}})).unwrap();

            // (d) hello with signature
            l.clear();
            r.read_line(&mut l).unwrap();
            let hello: Value = serde_json::from_str(&l).unwrap();
            assert_eq!(hello["id"], 1);
            assert_eq!(hello["method"], "hello");
            assert_eq!(hello["params"]["proto"], 1);
            assert_eq!(hello["params"]["client"], "ui");
            assert_eq!(hello["params"]["pair"]["id"], "0123456789abcdef");
            let sig_bytes: [u8; 64] = STANDARD.decode(hello["params"]["pair"]["sig"].as_str().unwrap()).unwrap().try_into().unwrap();
            let sig = Signature::from_bytes(&sig_bytes);
            let expected = format!("gembala-pair-v1\n{nonce}\n{boot}\n{host}");
            assert!(vk.verify(expected.as_bytes(), &sig).is_ok());

            // (e) hello result
            writeln!(s2c_w, "{}", json!({"id": 1, "result": {"proto": 1, "boot": boot, "signed": false}})).unwrap();

            // push one event and answer one normal RPC call
            writeln!(s2c_w, "{}", json!({"event": "pane.output", "pane": 7})).unwrap();
            l.clear();
            r.read_line(&mut l).unwrap();
            let call: Value = serde_json::from_str(&l).unwrap();
            assert_eq!(call["method"], "pane.list");
            writeln!(s2c_w, "{}", json!({"id": call["id"], "result": [7]})).unwrap();
        });

        let events = Arc::new(Mutex::new(Vec::<Value>::new()));
        let ev2 = events.clone();
        let client = Client::open_host(s2c_r, Box::new(c2s_w), "0123456789abcdef", &key, Arc::new(move |v| ev2.lock().unwrap().push(v)), Arc::default()).unwrap();
        assert_eq!(client.pairs_fp.as_deref(), Some("deadbeef01234567"));
        assert_eq!(client.call("pane.list", json!({})).unwrap(), json!([7]));
        server.join().unwrap();
        // wait for the reader's last event: `alive` turns false just before it
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(1);
        while !events.lock().unwrap().iter().any(|e| e["event"] == "daemon.lost") && std::time::Instant::now() < deadline {
            thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(!client.alive.load(std::sync::atomic::Ordering::Relaxed));
        let got = events.lock().unwrap();
        assert!(got.iter().any(|e| e["event"] == "pane.output" && e["pane"] == 7), "{got:?}");
        assert!(got.iter().any(|e| e["event"] == "daemon.lost"), "{got:?}");
    }

    /// FR-114 / SEC-44: rejected hello returns Err with the daemon error code.
    #[test]
    fn host_handshake_hello_gagal() {
        let (c2s_r, c2s_w) = io::pipe().unwrap();
        let (s2c_r, mut s2c_w) = io::pipe().unwrap();
        let key = SigningKey::from_bytes(&[9u8; 32]);

        let server = thread::spawn(move || {
            let mut r = BufReader::new(c2s_r);
            let mut l = String::new();
            r.read_line(&mut l).unwrap();
            writeln!(s2c_w, "{}", json!({"id": 0, "result": {"nonce": "bm9uY2U=", "boot": "b1", "host": "h1", "pairs_fp": "ff"}})).unwrap();
            l.clear();
            r.read_line(&mut l).unwrap();
            writeln!(s2c_w, "{}", json!({"id": 1, "error": {"code": "unauthorized"}})).unwrap();
        });

        let err = Client::open_host(s2c_r, Box::new(c2s_w), "abcdef0123456789", &key, Arc::new(|_| {}), Arc::default()).err().unwrap();
        server.join().unwrap();
        assert_eq!(err.to_string(), "unauthorized");
    }

    /// FR-114: pre-FR-114 host replies `hello_required` to `pair.challenge` → mapped to `host_outdated`.
    #[test]
    fn host_handshake_host_lama_jadi_host_outdated() {
        let (c2s_r, c2s_w) = io::pipe().unwrap();
        let (s2c_r, mut s2c_w) = io::pipe().unwrap();
        let key = SigningKey::from_bytes(&[9u8; 32]);

        let server = thread::spawn(move || {
            let mut r = BufReader::new(c2s_r);
            let mut l = String::new();
            r.read_line(&mut l).unwrap();
            writeln!(s2c_w, "{}", json!({"id": 0, "error": {"code": "hello_required"}})).unwrap();
        });

        let err = Client::open_host(s2c_r, Box::new(c2s_w), "abcdef0123456789", &key, Arc::new(|_| {}), Arc::default()).err().unwrap();
        server.join().unwrap();
        assert_eq!(err.to_string(), "host_outdated");
    }

    #[test]
    fn host_name_dan_pair_response() {
        assert!(host_name_ok("devbox"));
        assert!(host_name_ok("user@10.0.0.2"));
        for bad in ["", "local", "-oProxyCommand=id", "dev box", "dev\nbox"] {
            assert!(!host_name_ok(bad), "{bad}");
        }
        assert_eq!(parse_pair_response(b"{\"status\":\"paired\"}\n").unwrap(), json!({"status": "paired", "active": []}));
        assert_eq!(parse_pair_response(b"{\"status\":\"pending\"}\n").unwrap(), json!({"status": "pending", "active": []}));
        // TECH 79.5: who the waiting Mac needs approval from; anything else the host adds is dropped
        let r = parse_pair_response(br#"{"status":"pending","active":[{"name":"MacBook\u0007 lama","since":1798400000,"key":"AAAA","id":"00000000000000a1"},{"since":"x"}]}"#).unwrap();
        assert_eq!(r, json!({"status": "pending", "active": [{"name": "MacBook lama", "since": 1798400000u64}, {"name": "", "since": 0}]}));
        assert_eq!(parse_pair_response(b"{\"error\":\"bad_key\"}\n").err().unwrap().to_string(), "bad_key");
        assert_eq!(parse_pair_response(b"{\"error\":\"bad_id\"}\n").err().unwrap().to_string(), "bad_id");
        assert!(parse_pair_response(b"not-json").is_err());
        assert!(parse_pair_response(b"{\"ok\":true}").is_err());
    }

    #[test]
    fn ssh_that_never_answers_is_stopped() {
        use std::time::Duration;
        let run = || Command::new("/bin/sleep").arg("5").spawn().unwrap();
        let mut hung = run();
        let _limit = stop_after(hung.id(), Duration::from_millis(50));
        assert!(!hung.wait().unwrap().success());
        let mut fine = run();
        drop(stop_after(fine.id(), Duration::from_millis(50)));
        thread::sleep(Duration::from_millis(300));
        assert!(fine.try_wait().unwrap().is_none(), "answered in time: left alone");
        let _ = fine.kill();
        let _ = fine.wait();
    }

    #[test]
    fn host_check_parse_dan_validasi_bin() {
        assert_eq!(remote_bin(None).unwrap(), "gembala");
        assert_eq!(remote_bin(Some("")).unwrap(), "gembala");
        assert_eq!(remote_bin(Some("gembala")).unwrap(), "gembala");
        assert_eq!(remote_bin(Some("/home/u/.local/bin/gembala")).unwrap(), "/home/u/.local/bin/gembala");
        for bad in ["relative/gembala", "/bin/gembala;id", "/bin/gem bala", "/bin/gembala\nid", "-oProxy=x"] {
            assert!(remote_bin(Some(bad)).is_err(), "{bad}");
        }

        let raw = b"Welcome banner\n{\"ssh\":true,\"gembala\":\"/usr/local/bin/gembala\",\"version\":\"gembala 0.1.18\",\"linger\":\"yes\",\"os\":\"Linux\"}\n";
        let got = parse_host_check(raw).unwrap();
        // a check without `arch`: nothing is installed on a guess
        assert_eq!(got, json!({"ssh": true, "gembala": "/usr/local/bin/gembala", "version": "gembala 0.1.18", "linger": "yes", "os": "Linux", "arch": "", "own": false, "install": "host_arch"}));

        let weird = parse_host_check(b"{\"ssh\":true,\"linger\":\"weird\"}\n").unwrap();
        assert_eq!(weird["linger"], "unknown");
        assert_eq!(weird["gembala"], "");
        assert!(parse_host_check(b"not json").is_err());
        assert!(parse_host_check(b"{\"ssh\":false}").is_err());

        // run the actual POSIX check script against local /bin/sh to verify it emits valid JSON
        let mut child = Command::new("/bin/sh").arg("-s").stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
        child.stdin.take().unwrap().write_all(HOST_CHECK_SCRIPT.as_bytes()).unwrap();
        let out = child.wait_with_output().unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        let parsed = parse_host_check(&out.stdout).unwrap();
        assert_eq!(parsed["ssh"], true);
        assert!(!parsed["os"].as_str().unwrap().is_empty());
    }
}
