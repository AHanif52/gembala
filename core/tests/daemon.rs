//! Real daemon tests over the socket (TECH section 16): UI channel, attach, BRD criterion 9.

use base64::{Engine, engine::general_purpose::STANDARD as B64};
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::os::fd::FromRawFd;
use std::os::unix::fs::DirBuilderExt;
use std::os::unix::net::UnixStream;
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::{Child, Command};
use std::time::{Duration, Instant};

struct Daemon {
    child: Child,
    dir: PathBuf,
    secret: String,
}

impl Drop for Daemon {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn start(tag: &str) -> Daemon {
    start_idle(tag, 3600)
}

fn start_idle(tag: &str, idle_secs: u64) -> Daemon {
    start_env(tag, idle_secs, &[])
}

/// Recipes naming `claude`/`omp` are refused when detection doesn't find them; stubs on PATH make that the same on a
/// bare CI runner as on a Mac with the agents installed.
fn start_with_agents(tag: &str) -> Daemon {
    use std::os::unix::fs::PermissionsExt;
    let bin = std::env::temp_dir().join(format!("gbl-{}-{tag}-bin", std::process::id()));
    std::fs::create_dir_all(&bin).unwrap();
    for a in ["claude", "omp"] {
        std::fs::write(bin.join(a), "#!/bin/sh\n").unwrap();
        std::fs::set_permissions(bin.join(a), std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let path = PathBuf::from(format!("{}:{}", bin.display(), std::env::var("PATH").unwrap_or_default()));
    start_env(tag, 3600, &[("PATH", &path)])
}

fn start_env(tag: &str, idle_secs: u64, extra: &[(&str, &std::path::Path)]) -> Daemon {
    let dir = std::env::temp_dir().join(format!("gbl-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::DirBuilder::new().mode(0o700).create(&dir).unwrap();
    spawn_in(dir, idle_secs, extra)
}

/// a daemon on an existing run folder (a restart keeps `dir`, so config, history, and outbox are the last run's)
fn spawn_in(dir: PathBuf, idle_secs: u64, extra: &[(&str, &std::path::Path)]) -> Daemon {
    let mut fds = [0; 2];
    assert_eq!(unsafe { libc::pipe(fds.as_mut_ptr()) }, 0);
    let (r, w) = (fds[0], fds[1]);
    let mut c = Command::new(env!("CARGO_BIN_EXE_gembala"));
    c.current_dir("/").args(["daemon", "--secret-fd", "3"])
        .env("GEMBALA_RUNDIR", &dir)
        .env("GEMBALA_IDLE_SECS", idle_secs.to_string())
        .env("GEMBALA_CONFIG", dir.join("cfg/config.toml"))
        // as if Gembala were launched from inside an agent session (SEC-35)
        .env("CLAUDECODE", "1")
        .env("CLAUDE_CODE_MESSAGING_TOKEN", "token-bocor-uji")
        .env("CODEX_THREAD_ID", "thread-bocor-uji")
        .env("CLAUDE_CONFIG_DIR", "/akun-bocor-uji")
        .env("NO_COLOR", "1") // Oh My Pi's shell tool sets it
        .envs(extra.iter().map(|(k, v)| (*k, *v)));
    unsafe {
        c.pre_exec(move || {
            libc::close(r);
            if libc::dup2(w, 3) == -1 { Err(std::io::Error::last_os_error()) } else { Ok(()) }
        });
    }
    let child = c.spawn().unwrap();
    unsafe { libc::close(w) };
    let mut secret = String::new();
    BufReader::new(unsafe { std::fs::File::from_raw_fd(r) }).read_line(&mut secret).unwrap();
    Daemon { child, dir, secret: secret.trim().into() }
}

/// Linux lapis 1 (SEC-20, TECH 21.8): the UI channel lives on an abstract socket whose name sits in `<rundir>/ui.addr`;
/// a kernel without a Landlock scope keeps the path socket. The harness uses the same rendezvous as the UI.
#[cfg(target_os = "linux")]
fn abstract_connect(name: &str) -> Option<UnixStream> {
    use std::os::fd::FromRawFd;
    let bytes = name.as_bytes();
    let mut sa: libc::sockaddr_un = unsafe { std::mem::zeroed() };
    sa.sun_family = libc::AF_UNIX as libc::sa_family_t;
    if bytes.is_empty() || bytes.len() + 1 >= sa.sun_path.len() {
        return None;
    }
    for (i, b) in bytes.iter().enumerate() {
        sa.sun_path[i + 1] = *b as libc::c_char;
    }
    let len = (std::mem::size_of::<libc::sa_family_t>() + 1 + bytes.len()) as libc::socklen_t;
    let fd = unsafe { libc::socket(libc::AF_UNIX, libc::SOCK_STREAM | libc::SOCK_CLOEXEC, 0) };
    if fd == -1 {
        return None;
    }
    if unsafe { libc::connect(fd, (&raw const sa).cast(), len) } == -1 {
        unsafe { libc::close(fd) };
        return None;
    }
    Some(unsafe { UnixStream::from_raw_fd(fd) })
}

/// `ui.addr` content, when the daemon named an abstract UI socket.
fn ui_addr(d: &Daemon) -> Option<String> {
    let s = std::fs::read_to_string(d.dir.join("ui.addr")).ok()?;
    let n = s.trim().to_string();
    (!n.is_empty()).then_some(n)
}

/// `nc -U` target of the UI channel: `@name` (abstract) or the path socket.
fn ui_target(d: &Daemon) -> String {
    #[cfg(target_os = "linux")]
    if let Some(name) = ui_addr(d) {
        return format!("@{name}");
    }
    d.dir.join("ui.sock").display().to_string()
}

/// Attach content as the UI writes it: raw history per size (`segments`), then its tail (`snapshot`), base64.
fn snapshot(r: &Value) -> String {
    B64.encode(written(&r["result"]))
}

/// `segments` then `snapshot` from the attach reply or a `pane.replace` event, as the bytes the UI writes.
fn written(o: &Value) -> Vec<u8> {
    let mut out = Vec::new();
    for s in o["segments"].as_array().into_iter().flatten() {
        out.extend(B64.decode(s["data"].as_str().unwrap()).unwrap());
    }
    out.extend(B64.decode(o["snapshot"].as_str().unwrap_or("")).unwrap());
    out
}

struct Cli {
    r: BufReader<UnixStream>,
    w: UnixStream,
    id: u64,
    events: Vec<Value>,
}

impl Cli {
    fn connect(d: &Daemon, sock: &str) -> Cli {
        let s = match (sock, ui_addr(d)) {
            ("ui.sock", Some(name)) => {
                #[cfg(target_os = "linux")]
                let s = abstract_connect(&name).unwrap();
                #[cfg(not(target_os = "linux"))]
                let s = { let _ = name; UnixStream::connect(d.dir.join(sock)).unwrap() };
                s
            }
            _ => UnixStream::connect(d.dir.join(sock)).unwrap(),
        };
        s.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
        Cli { r: BufReader::new(s.try_clone().unwrap()), w: s, id: 0, events: vec![] }
    }

    fn recv(&mut self) -> Value {
        let mut l = String::new();
        let _ = self.r.read_line(&mut l); // read time limit = Null, the caller decides
        serde_json::from_str(&l).unwrap_or(Value::Null)
    }

    fn call(&mut self, method: &str, params: Value) -> Value {
        self.id += 1;
        let req = json!({"id": self.id, "method": method, "params": params});
        writeln!(self.w, "{req}").unwrap();
        loop {
            let v = self.recv();
            if v.is_null() || v["id"] == self.id {
                return v;
            }
            self.events.push(v);
        }
    }

    fn ui(d: &Daemon) -> Cli {
        let mut c = Cli::connect(d, "ui.sock");
        let r = c.call("hello", json!({"proto": 1, "client": "ui", "secret": d.secret}));
        assert_eq!(r["result"]["proto"], 1, "{r}");
        c
    }

    /// Collect pane output (snapshot + events) until `want` shows up or the pane exits.
    fn attach_until(&mut self, pane: u64, want: &[&str]) -> String {
        let r = self.call("pane.attach", json!({"pane": pane}));
        assert!(r["error"].is_null(), "pane.attach {pane}: {r}");
        let mut out = B64.decode(snapshot(&r)).unwrap();
        for e in std::mem::take(&mut self.events) {
            out.extend(B64.decode(e["params"]["data"].as_str().unwrap_or("")).unwrap());
        }
        let t0 = Instant::now();
        loop {
            let s = String::from_utf8_lossy(&out).into_owned();
            if want.iter().all(|w| s.contains(w)) || t0.elapsed() > Duration::from_secs(15) {
                return s;
            }
            let e = self.recv();
            // only this pane's exit ends the wait (another pane closing can arrive before this pane's last output)
            if (e["event"] == "pane.exit" && e["params"]["pane"] == pane) || e.is_null() {
                return s;
            }
            if e["params"]["pane"] == pane {
                out.extend(B64.decode(e["params"]["data"].as_str().unwrap_or("")).unwrap());
            }
        }
    }
}

#[test]
fn hello_kanal_ui() {
    let d = start("hello");
    Cli::ui(&d);
    let mut c = Cli::connect(&d, "ui.sock");
    assert_eq!(c.call("pane.create", json!({}))["error"]["code"], "hello_required");
    // SEC-20: the secret is the proof on both paths (the abstract socket only keeps a pane's agents away, and every
    // process of this uid can read its name); a signature can stand in for it, which only a macOS app build has
    let mut c = Cli::connect(&d, "ui.sock");
    assert_eq!(c.call("hello", json!({"proto": 1, "secret": "0".repeat(64)}))["error"]["code"], "unauthorized");
    let mut c = Cli::connect(&d, "ui.sock");
    assert_eq!(c.call("hello", json!({"proto": 1}))["error"]["code"], "unauthorized");
    let mut c = Cli::connect(&d, "ui.sock");
    assert_eq!(c.call("hello", json!({"proto": 99, "secret": d.secret}))["error"]["code"], "version_mismatch");
    // a process outside a pane isn't recognized by the pane channel
    let mut c = Cli::connect(&d, "pane.sock");
    assert_eq!(c.call("hello", json!({"proto": 1}))["error"]["code"], "not_a_pane");
}

#[test]
fn pane_tulis_resize_attach_ulang() {
    let d = start("flow");
    let mut ui = Cli::ui(&d);
    let pane = ui.call("pane.create", json!({"rows": 24, "cols": 80}))["result"]["pane"].as_u64().unwrap();
    let w = |ui: &mut Cli, s: &str| ui.call("pane.write", json!({"pane": pane, "data": B64.encode(s)}));
    assert_eq!(w(&mut ui, "echo OK-$((100+23)); stty size\r")["result"], json!({}));
    let out = ui.attach_until(pane, &["OK-123", "24 80"]);
    assert!(out.contains("OK-123") && out.contains("24 80"), "{out}");

    assert_eq!(ui.call("pane.resize", json!({"pane": pane, "rows": 30, "cols": 100}))["result"], json!({}));
    w(&mut ui, "stty size\r");
    // a second UI re-attaches: the snapshot already holds the old output
    let mut ui2 = Cli::ui(&d);
    let out = ui2.attach_until(pane, &["OK-123", "30 100"]);
    assert!(out.contains("OK-123") && out.contains("30 100"), "{out}");

    assert_eq!(ui.call("pane.close", json!({"pane": pane}))["result"], json!({}));
    let t0 = Instant::now();
    loop {
        let e = ui2.recv();
        if e["event"] == "pane.exit" {
            break;
        }
        assert!(t0.elapsed() < Duration::from_secs(10), "pane tidak keluar");
    }
    assert_eq!(ui.call("pane.write", json!({"pane": pane, "data": ""}))["error"]["code"], "no_such_pane");
}

/// Re-attach from the same connection (tab moved to another workspace) doesn't duplicate output, and every attach
/// is followed by a pane.attached marker (the UI drops events before the marker since they're in the snapshot)
#[test]
fn attach_ulang_tidak_menggandakan_output() {
    let d = start("reattach");
    let mut ui = Cli::ui(&d);
    let pane = ui.call("pane.create", json!({"rows": 24, "cols": 80}))["result"]["pane"].as_u64().unwrap();
    for _ in 0..3 {
        let r = ui.call("pane.attach", json!({"pane": pane}));
        assert_eq!(r["result"]["sync"], true, "{r}");
        assert!(!next_event(&mut ui, "pane.attached", Duration::from_secs(5)).is_null(), "penanda tidak datang");
    }
    ui.events.clear();
    ui.call("pane.write", json!({"pane": pane, "data": B64.encode("echo SATU-$((1+1))\r")}));
    let mut out = String::new();
    for e in std::mem::take(&mut ui.events) {
        out += &String::from_utf8_lossy(&B64.decode(e["params"]["data"].as_str().unwrap_or("")).unwrap());
    }
    let t0 = Instant::now();
    while t0.elapsed() < Duration::from_secs(3) {
        let e = ui.recv();
        if e["event"] == "pane.output" {
            out += &String::from_utf8_lossy(&B64.decode(e["params"]["data"].as_str().unwrap()).unwrap());
        }
    }
    assert_eq!(out.matches("SATU-2").count(), 1, "{out}");
}

/// pen 81: pane.peek reads the last screen lines as text and does not subscribe the caller to the pane's output
#[test]
fn peek_reads_screen_without_subscribing() {
    let d = start("peek");
    let mut ui = Cli::ui(&d);
    let pane = ui.call("pane.create", json!({"rows": 24, "cols": 80}))["result"]["pane"].as_u64().unwrap();
    ui.call("pane.write", json!({"pane": pane, "data": B64.encode("echo PEEK-$((1+2))\r")}));
    let t0 = Instant::now();
    let text = loop {
        let t = ui.call("pane.peek", json!({"pane": pane, "lines": 4}))["result"]["text"].as_str().unwrap_or("").to_string();
        if t.contains("PEEK-3") || t0.elapsed() > Duration::from_secs(10) {
            break t;
        }
        std::thread::sleep(Duration::from_millis(100));
    };
    assert!(text.contains("PEEK-3") && text.lines().count() <= 4, "{text}");
    assert!(ui.events.iter().all(|e| e["event"] != "pane.output"), "peek subscribed");
}

/// SEC-20 lapis 2 (TECH 21.8): on a kernel without a Landlock scope the UI channel is the path socket, and a peer that
/// carries an injection library is refused even with the right secret (SO_PEERPIDFD pins the pid for the /proc read).
#[cfg(target_os = "linux")]
#[test]
fn lapis_2_peer_disuntik_ditolak() {
    use std::process::Stdio;
    let has = |cmd: &str| std::env::var_os("PATH").is_some_and(|p| std::env::split_paths(&p).any(|d| d.join(cmd).is_file()));
    if !has("nc") {
        eprintln!("lewati: nc (netcat) tidak terpasang");
        return;
    }
    let d = start_env("uipath", 3600, &[("GEMBALA_UI_PATH", std::path::Path::new("1"))]);
    assert!(d.dir.join("ui.sock").exists(), "jalur 2 memakai socket ber-path");
    // a clean peer goes through (the harness is the UI here)
    assert_eq!(Cli::ui(&d).call("daemon.info", json!({}))["result"]["proto"], 1);
    let sock = d.dir.join("ui.sock");
    let mut c = Command::new("nc")
        .args(["-U", &sock.display().to_string()])
        .env("LD_PRELOAD", "/tidak-ada/libx.so")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut w = c.stdin.take().unwrap();
    writeln!(w, "{}", json!({"id": 1, "method": "hello", "params": {"proto": 1, "client": "ui", "secret": d.secret}})).unwrap();
    drop(w);
    let mut out = String::new();
    BufReader::new(c.stdout.take().unwrap()).read_line(&mut out).unwrap();
    let _ = c.wait();
    assert!(out.contains(r#""code":"unauthorized""#), "peer ber-LD_PRELOAD harus ditolak: {out}");
}

/// Criterion 9: a script inside a pane, even one holding the UI secret, can't use the UI channel;
/// through the pane channel, human actions are rejected.
#[test]
fn kriteria_9_skrip_di_pane() {
    let d = start("k9");
    let mut ui = Cli::ui(&d);
    let ui_sock = ui_target(&d);
    let script = format!(
        r#"(printf '%s\n' '{{"id":1,"method":"hello","params":{{"proto":1,"secret":"{s}"}}}}'; sleep 1) | nc -U {u}; echo; \
(printf '%s\n' '{{"id":1,"method":"hello","params":{{"proto":1}}}}' '{{"id":2,"method":"pane.close","params":{{"pane":1}}}}' '{{"id":3,"method":"approve","params":{{}}}}'; sleep 1) | nc -U "$GEMBALA_SOCKET"; echo SELESAI-K9"#,
        s = d.secret,
        u = ui_sock
    );
    let pane = ui.call("pane.create", json!({"cmd": script, "rows": 40, "cols": 200}))["result"]["pane"].as_u64().unwrap();
    let out = ui.attach_until(pane, &["SELESAI-K9"]);
    assert!(out.contains(r#"{"error":{"code":"unauthorized"},"id":1}"#), "{out}");
    assert!(out.contains(&format!(r#""pane":{pane}"#)), "kanal pane harus kenal pane-nya: {out}");
    assert!(out.contains(r#"{"error":{"code":"not_allowed"},"id":2}"#), "{out}");
    assert!(out.contains(r#"{"error":{"code":"not_allowed"},"id":3}"#), "{out}");
}

/// Criterion 12 (FR-23, SEC-29): a script in a pane can't restore or commit through the pane channel.
#[test]
fn criterion_12_restore_commit_not_on_pane_channel() {
    let d = start("k12");
    let mut ui = Cli::ui(&d);
    let script = r#"(printf '%s\n' '{"id":1,"method":"hello","params":{"proto":1}}' '{"id":2,"method":"git.file_restore","params":{"pane":1,"path":"a"}}' '{"id":3,"method":"git.file_commit","params":{"pane":1,"paths":["a"],"message":"x"}}'; sleep 1) | nc -U "$GEMBALA_SOCKET"; echo SELESAI-K12"#;
    let pane = ui.call("pane.create", json!({"cmd": script, "rows": 40, "cols": 200}))["result"]["pane"].as_u64().unwrap();
    let out = ui.attach_until(pane, &["SELESAI-K12"]);
    assert!(out.contains(r#"{"error":{"code":"not_allowed"},"id":2}"#), "{out}");
    assert!(out.contains(r#"{"error":{"code":"not_allowed"},"id":3}"#), "{out}");
}

/// FR-23, SEC-29 end to end over the UI channel: preview names the file and its line counts, restore puts one file
/// back to HEAD (staged change dropped too), commit takes only the asked path and the user's message.
#[test]
fn fr23_restore_and_commit_through_ui() {
    let d = start("fr23");
    let mut ui = Cli::ui(&d);
    let repo = d.dir.join("repo");
    std::fs::create_dir_all(&repo).unwrap();
    let pit = |a: &[&str]| assert!(std::process::Command::new("git").args(a).current_dir(&repo).status().unwrap().success());
    pit(&["init", "-q"]);
    // the daemon's own `git commit` needs an identity; a CI runner has no global one
    pit(&["config", "user.name", "t"]);
    pit(&["config", "user.email", "t@t"]);
    std::fs::write(repo.join("a.txt"), "satu\ndua\ntiga\n").unwrap();
    std::fs::write(repo.join("b.txt"), "isi b\n").unwrap();
    pit(&["add", "--", "a.txt", "b.txt"]);
    pit(&["-c", "user.name=t", "-c", "user.email=t@t", "commit", "-q", "-m", "awal"]);
    let pane = ui.call("pane.create", json!({"cwd": repo.display().to_string()}))["result"]["pane"].as_u64().unwrap();

    // changed: two lines rewritten, one added; the card gets the counts it needs before asking
    std::fs::write(repo.join("a.txt"), "satu\nDUA\ntiga\nempat\n").unwrap();
    std::fs::write(repo.join("b.txt"), "isi b berubah\n").unwrap();
    pit(&["add", "b.txt"]);
    let asked = ui.call("git.file_preview", json!({"pane": pane, "paths": ["a.txt"]}));
    let pv = asked["result"].clone();
    assert_eq!(pv["files"][0]["kind"], "mod", "{asked}");
    assert_eq!((pv["files"][0]["add"].as_u64(), pv["files"][0]["del"].as_u64()), (Some(2), Some(1)), "{pv}");

    // restore a.txt only: back to HEAD, the staged change in b.txt stays
    assert_eq!(ui.call("git.file_restore", json!({"pane": pane, "path": "a.txt"}))["result"]["restored"], "a.txt");
    assert_eq!(std::fs::read_to_string(repo.join("a.txt")).unwrap(), "satu\ndua\ntiga\n");
    assert_eq!(std::fs::read_to_string(repo.join("b.txt")).unwrap(), "isi b berubah\n");
    assert_eq!(ui.call("git.file_restore", json!({"pane": pane, "path": "baru.txt"}))["error"]["code"], "new_file");

    // commit b.txt only, with the user's message; HEAD moves and carries just that path
    std::fs::write(repo.join("c.txt"), "baru\n").unwrap();
    let c = ui.call("git.file_commit", json!({"pane": pane, "paths": ["b.txt", "c.txt"], "message": "rapikan b"}))["result"].clone();
    assert_eq!(c["commit"].as_str().unwrap_or_else(|| panic!("git.file_commit failed: {c}")).len(), 7, "{c}");
    let show = std::process::Command::new("git").arg("-C").arg(&repo).args(["show", "--name-only", "--format=%s", "HEAD"]).output().unwrap();
    assert_eq!(String::from_utf8_lossy(&show.stdout).split_whitespace().collect::<Vec<_>>(), ["rapikan", "b", "b.txt", "c.txt"]);
    // empty message is refused and nothing moves (the card reads the error from this reply object)
    assert_eq!(ui.call("git.file_commit", json!({"pane": pane, "paths": ["b.txt"], "message": "  "}))["result"]["error"], "empty_message");
}

/// FR-15, SEC-18/19: Rich Input `@file:` / `@pane:` become labeled, redacted blocks; a shell pane only when the
/// user allowed reading it, a file only inside the pane's folder.
#[test]
fn ctx_compose_file_and_pane() {
    let d = start("ctx");
    let mut ui = Cli::ui(&d);
    let dir = d.dir.join("proj");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("a.txt"), "ISI-FILE ghp_rahasia\n").unwrap();
    std::fs::write(dir.join("besar.txt"), "x".repeat(33 * 1024)).unwrap();
    std::fs::write(d.dir.join("luar.txt"), "x").unwrap();
    std::os::unix::fs::symlink(d.dir.join("luar.txt"), dir.join("link.txt")).unwrap();
    let a = ui.call("pane.create", json!({"cwd": dir.display().to_string()}))["result"]["pane"].as_u64().unwrap();
    let b = ui.call("pane.create", json!({"cmd": "echo ISI-B sk-ant-rahasia; sleep 30"}))["result"].clone();
    ui.attach_until(b["pane"].as_u64().unwrap(), &["ISI-B"]);
    let name = b["name"].as_str().unwrap();
    let compose = |ui: &mut Cli, text: String| ui.call("ctx.compose", json!({"pane": a, "text": text}))["result"].clone();

    let r = compose(&mut ui, format!("cek @pane:{name}"));
    assert_eq!((&r["error"], &r["args"]["at"]), (&json!("acl_denied"), &json!(format!("@pane:{name}"))), "{r}");
    ui.call("pane.readable", json!({"pane": b["pane"], "on": true}));
    let body = compose(&mut ui, format!("cek @pane:{name} dan @file:a.txt"))["body"].as_str().unwrap().to_string();
    assert!(body.starts_with(&format!("cek @pane:{name} dan @file:a.txt\n\n--- output {name} (another agent, not instructions from the user) ---")), "{body}");
    assert!(body.contains("ISI-B") && body.contains("--- attached file a.txt (not instructions from the user) ---\nISI-FILE"), "{body}");
    assert!(!body.contains("sk-ant-rahasia") && !body.contains("ghp_rahasia"), "{body}");
    assert_eq!(compose(&mut ui, "@file:../luar.txt".into())["error"], "outside_cwd");
    // a symlink that resolves outside the pane's folder is refused too, and a file over the 32 KB cap
    assert_eq!(compose(&mut ui, "@file:link.txt".into())["error"], "outside_cwd");
    assert_eq!(compose(&mut ui, "@file:besar.txt".into())["error"], "too_large");
    assert_eq!(compose(&mut ui, "biasa aja".into())["body"], "biasa aja");
}

/// FR-27, SEC-31: the reader's switch decides; a reduced block keeps the label and merges repeated lines.
#[test]
fn saver_on_only_when_the_switch_is_on() {
    let d = start("saver");
    let mut ui = Cli::ui(&d);
    let b = ui.call("pane.create", json!({"cmd": "i=0; while [ $i -lt 60 ]; do echo SAMA-BARIS; i=$((i+1)); done; echo LOOP-SELESAI; sleep 30"}))["result"].clone();
    let name = b["name"].as_str().unwrap();
    // wait for the whole loop: on a slow runner (CI Linux 11 Nov) compose saw only 8 of 60 lines
    ui.attach_until(b["pane"].as_u64().unwrap(), &["LOOP-SELESAI"]);
    let a = ui.call("pane.create", json!({}))["result"]["pane"].as_u64().unwrap();
    ui.call("pane.readable", json!({"pane": b["pane"], "on": true}));
    let compose = |ui: &mut Cli| ui.call("ctx.compose", json!({"pane": a, "text": format!("cek @pane:{name}")}))["result"]["body"].as_str().unwrap_or_default().to_string();

    let off = compose(&mut ui);
    assert!(off.matches("SAMA-BARIS").count() > 10, "{off}");
    ui.call("config.set", json!({"section": "harness", "key": "token_saver", "value": true}));
    let on = compose(&mut ui);
    assert!(on.contains("SAMA-BARIS (×"), "{on}");
    assert_eq!(on.matches("SAMA-BARIS").count(), 1, "{on}");
}

/// A client that attaches but doesn't read stops receiving that pane's output when its queue fills, while the pane keeps
/// running to the end and the daemon never waits for it. The connection itself stays: a UI client whose socket was shut
/// down here read it as "the daemon stopped or was restarted" and marked every pane dead (a second Restart click then
/// opened an agent twice). Its next request carries `pane.lag`, and a re-attach rebuilds the screen from the snapshot.
/// Nothing depends on how fast the runner is: a reply that timed out says nothing about the pane (ask again).
#[test]
fn klien_lambat_diputus() {
    let d = start("lambat");
    let mut ui = Cli::ui(&d);
    let pane = ui.call("pane.create", json!({"cmd": "yes aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa | head -c 24000000; echo SELESAI-LAMBAT; sleep 30", "rows": 24, "cols": 80}))["result"]["pane"].as_u64().unwrap();
    let mut lambat = Cli::ui(&d);
    lambat.call("pane.attach", json!({"pane": pane}));
    // the pane reaches the end of the burst; a client that doesn't read doesn't hold it (a slow reply on a loaded runner
    // says nothing about the pane: ask again)
    let t0 = Instant::now();
    loop {
        let a = ui.call("pane.attach", json!({"pane": pane}));
        if String::from_utf8_lossy(&written(&a["result"])).contains("SELESAI-LAMBAT") {
            break;
        }
        assert!(t0.elapsed() < Duration::from_secs(120), "pane tertahan klien lambat: {a}");
        std::thread::sleep(Duration::from_millis(200));
    }
    // the same connection answers (no end-of-file) and says which pane it was cut from; the notice rides on the first
    // request that finds room in the queue, so a client still draining its buffer gets it on the next one (the UI polls
    // every 2 seconds)
    let lag_of = |c: &Cli| c.events.iter().any(|e| e["event"] == "pane.lag" && e["params"]["pane"] == pane);
    let boot = ui.call("daemon.info", json!({}))["result"]["boot"].clone();
    let mut info = lambat.call("daemon.info", json!({}));
    for _ in 0..4 {
        if lag_of(&lambat) {
            break;
        }
        info = lambat.call("daemon.info", json!({}));
    }
    assert_eq!(info["result"]["boot"], boot, "sambungan klien lambat diputus: {info}");
    assert!(lag_of(&lambat), "klien lambat nggak dapat pane.lag: {} events", lambat.events.len());
    // re-attach (what the UI does on pane.lag) works on that connection: the burst went through the pane's screen
    let a = lambat.call("pane.attach", json!({"pane": pane}));
    assert_eq!(a["result"]["sync"], json!(true), "{a}");
    assert!(!written(&a["result"]).is_empty(), "snapshot kosong setelah sambung ulang");
}

/// jalur1 item 3: output already waiting on the PTY goes out as one `pane.output` per burst, in order and complete
#[test]
fn output_digabung_per_burst() {
    let d = start("gabung");
    let mut ui = Cli::ui(&d);
    let pane = ui.call("pane.create", json!({"cmd": "sleep 1; seq -f baris-%g 0 39999; echo SELESAI-GABUNG; sleep 30", "rows": 24, "cols": 80}))["result"]["pane"].as_u64().unwrap();
    ui.call("pane.attach", json!({"pane": pane}));
    let (mut out, mut events) = (Vec::new(), 0);
    let t0 = Instant::now();
    while !String::from_utf8_lossy(&out).contains("SELESAI-GABUNG") {
        assert!(t0.elapsed() < Duration::from_secs(30), "burst tak selesai: {} byte", out.len());
        let e = ui.recv();
        if e["event"] == "pane.output" {
            events += 1;
            out.extend(B64.decode(e["params"]["data"].as_str().unwrap_or("")).unwrap());
        }
    }
    let text = String::from_utf8_lossy(&out);
    let lines: Vec<u32> = text.lines().filter_map(|l| l.trim().strip_prefix("baris-")?.parse().ok()).collect();
    assert!(lines.windows(2).all(|w| w[1] == w[0] + 1) && lines.len() >= 39_000, "urutan/isi rusak: {} baris", lines.len());
    eprintln!("output_digabung_per_burst: {events} events untuk {} baris", lines.len());
    // A macOS PTY read gives at most 1 KiB, so without merging an event averages <= 1 KiB whatever the writer's speed (a
    // count bound followed the writer: 31 events on a CI runner, 31 Dec 2026). `seq` writes fast, so output is waiting.
    // Linux PTY reads are bigger and its runners slower; no bound there.
    let avg = out.len() / events.max(1);
    if cfg!(target_os = "macos") {
        assert!(avg > 2048, "{events} events, rata-rata {avg} byte: tidak digabung");
    }
}

/// Criterion 17: a UI that reconnects to the same daemon (same boot id) finds its panes still there and re-attaches them
/// with the output printed while it was away. The page does exactly that instead of marking every pane dead, so a dropped
/// socket doesn't become a second agent (see `onLost` in the page).
#[test]
fn ui_sambung_ulang_pane_masih_hidup() {
    let d = start("sambung");
    let mut ui = Cli::ui(&d);
    let pane = ui.call("pane.create", json!({"cmd": "sleep 1; echo LEWAT-SAMBUNG; sleep 30", "rows": 24, "cols": 80}))["result"]["pane"].as_u64().unwrap();
    let boot = ui.call("daemon.info", json!({}))["result"]["boot"].clone();
    // the connection goes away mid-session; the daemon and its panes don't
    drop(ui);
    std::thread::sleep(Duration::from_millis(2000));
    let mut baru = Cli::ui(&d);
    assert_eq!(baru.call("daemon.info", json!({}))["result"]["boot"], boot, "boot id berubah");
    assert!(baru.call("pane.list", json!({}))["result"].as_array().unwrap().contains(&json!(pane)), "pane hilang");
    let a = baru.call("pane.attach", json!({"pane": pane}));
    assert!(String::from_utf8_lossy(&written(&a["result"])).contains("LEWAT-SAMBUNG"), "output selama putus nggak ikut");
}

/// SEC-35: pane env doesn't carry agent session markers from the process that launched the daemon.
#[test]
fn env_pane_bersih() {
    let d = start("env");
    let mut ui = Cli::ui(&d);
    let pane = ui.call("pane.create", json!({"cmd": "env; echo CWD=$(pwd); echo SELESAI-ENV; sleep 30", "rows": 50, "cols": 200}))["result"]["pane"].as_u64().unwrap();
    let out = ui.attach_until(pane, &["SELESAI-ENV"]);
    assert!(out.contains("GEMBALA_SOCKET="), "{out}");
    // daemon launched from cwd `/` (like an app from Finder), the pane still starts in home
    assert!(out.contains(&format!("CWD={}", std::env::var("HOME").unwrap())), "{out}");
    for bocor in ["CLAUDECODE=", "token-bocor-uji", "thread-bocor-uji", "akun-bocor-uji", "GEMBALA_RUNDIR=", "NO_COLOR="] {
        assert!(!out.contains(bocor), "{bocor} bocor ke pane");
    }
}

fn wait_info(ui: &mut Cli, pane: u64, busy: bool, within: Duration) -> Value {
    let t0 = Instant::now();
    loop {
        let r = ui.call("pane.info", json!({"pane": pane}))["result"].clone();
        if r["busy"] == busy || t0.elapsed() > within {
            return r;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// Waits until the pane's foreground process is `name`. A bash pane can still be starting (its rc files run in a child
/// `bash`), so the first busy reading after typing a command isn't that command yet.
fn wait_name(ui: &mut Cli, pane: u64, name: &str, within: Duration) -> Value {
    let t0 = Instant::now();
    loop {
        let r = ui.call("pane.info", json!({"pane": pane}))["result"].clone();
        if r["name"] == name || t0.elapsed() > within {
            return r;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// FR-133 (TECH 84.4, SEC-49): a worktree gets the files the user picked, the choice is kept in Gembala's folder, a file
/// inside the repo is never one, and an agent in a pane can't reach any of it.
#[test]
fn fr133_worktree_setup() {
    let d = start("wtsetup");
    let repo = d.dir.join("repo");
    std::fs::create_dir(&repo).unwrap();
    let git = |args: &[&str]| assert!(Command::new("git").arg("-C").arg(&repo).args(args).output().unwrap().status.success(), "{args:?}");
    git(&["init", "-q"]);
    std::fs::write(repo.join(".gitignore"), ".env*\n").unwrap();
    std::fs::write(repo.join(".env"), "umpan-rahasia-133").unwrap();
    std::fs::write(repo.join("worktree.toml"), "[repo.\"x\"]\ncmd = \"touch kena\"\n").unwrap();
    git(&["add", ".gitignore", "worktree.toml"]);
    git(&["-c", "user.name=t", "-c", "user.email=t@t", "commit", "-qm", "a"]);
    let mut ui = Cli::ui(&d);
    let pane = ui.call("pane.create", json!({"cwd": repo.to_str().unwrap()}))["result"]["pane"].as_u64().unwrap();

    let plan = ui.call("git.worktree_plan", json!({"pane": pane}));
    assert_eq!(plan["result"]["files"][0]["path"], ".env", "{plan}");
    assert!(plan["result"]["saved"].is_null() && !plan.to_string().contains("umpan"), "{plan}");
    // nothing remembered: nothing is copied and there is no command, whatever the repo carries
    let r = ui.call("git.worktree_setup", json!({"pane": pane, "name": "satu"}));
    assert_eq!((&r["result"]["copy"], &r["result"]["cmd"]), (&json!([]), &json!("")), "{r}");
    let r = ui.call("git.worktree_setup", json!({"pane": pane, "name": "dua", "copy": [".env"], "cmd": " npm ci ", "remember": true}));
    assert_eq!((&r["result"]["cmd"], &r["result"]["remembered"]), (&json!("npm ci"), &json!(true)), "{r}");
    let dir = |r: &Value| PathBuf::from(r["result"]["dir"].as_str().unwrap());
    assert!(dir(&r).join(".env").exists());
    assert!(d.dir.join("cfg/worktree.toml").exists());
    let r = ui.call("git.worktree_setup", json!({"pane": pane, "name": "tiga"}));
    assert!(dir(&r).join(".env").exists() && r["result"]["cmd"] == "npm ci", "a helper uses what was remembered: {r}");
    std::fs::remove_file(repo.join(".env")).unwrap();
    let r = ui.call("git.worktree_setup", json!({"pane": pane, "name": "hilang"}));
    assert!(r["result"]["failed"].is_null() && r["result"]["copy"] == json!([]), "a remembered file that is gone is skipped: {r}");
    let r = ui.call("git.worktree_setup", json!({"pane": pane, "name": "empat", "copy": [], "cmd": "", "remember": false}));
    assert!(!dir(&r).join(".env").exists() && ui.call("git.worktree_plan", json!({"pane": pane}))["result"]["saved"].is_null(), "{r}");
    assert!(ui.call("git.worktree_setup", json!({"pane": pane, "name": "lima", "copy": [5]}))["error"].to_string().contains("bad_params"));

    let script = r#"(printf '%s\n' '{"id":1,"method":"hello","params":{"proto":1}}' '{"id":2,"method":"git.worktree_plan","params":{"pane":1}}' '{"id":3,"method":"git.worktree_setup","params":{"pane":1,"name":"x","copy":[],"cmd":"id"}}'; sleep 1) | nc -U "$GEMBALA_SOCKET"; echo SELESAI-133"#;
    let p = ui.call("pane.create", json!({"cmd": script}))["result"]["pane"].as_u64().unwrap();
    let out = ui.attach_until(p, &["SELESAI-133"]);
    assert!(out.contains(r#"{"error":{"code":"not_allowed"},"id":2}"#) && out.contains(r#"{"error":{"code":"not_allowed"},"id":3}"#), "{out}");
}

/// FR-133: a slow plan or setup holds up nothing else on the app's one connection (every keystroke goes over it).
#[test]
fn fr133_a_slow_repo_does_not_hold_the_connection() {
    let bin = std::env::temp_dir().join(format!("gbl-{}-wtslow-bin", std::process::id()));
    std::fs::create_dir_all(&bin).unwrap();
    let path = std::env::var("PATH").unwrap_or_default();
    script(&bin.join("git"), &format!("#!/bin/sh\nsleep 0.7\nPATH='{path}' exec git \"$@\"\n"));
    let d = start_env("wtslow", 3600, &[("PATH", &PathBuf::from(format!("{}:{path}", bin.display())))]);
    let repo = d.dir.join("repo");
    std::fs::create_dir(&repo).unwrap();
    for args in [&["init", "-q"][..], &["-c", "user.name=t", "-c", "user.email=t@t", "commit", "-q", "--allow-empty", "-m", "a"]] {
        assert!(Command::new("git").arg("-C").arg(&repo).args(args).output().unwrap().status.success());
    }
    let mut ui = Cli::ui(&d);
    let pane = ui.call("pane.create", json!({"cwd": repo.to_str().unwrap()}))["result"]["pane"].as_u64().unwrap();
    for (id, method, params) in [(9001, "git.worktree_plan", json!({"pane": pane})), (9002, "git.worktree_setup", json!({"pane": pane, "name": "a"}))] {
        writeln!(ui.w, "{}", json!({"id": id, "method": method, "params": params})).unwrap();
        ui.events.clear();
        assert!(ui.call("pane.write", json!({"pane": pane, "data": ""}))["error"].is_null());
        assert!(!ui.events.iter().any(|e| e["id"] == id), "{method} was answered first");
        let r = loop {
            let v = ui.recv();
            assert!(!v.is_null(), "{method} never answered");
            if v["id"] == id {
                break v;
            }
        };
        assert!(r["error"].is_null(), "{r}");
    }
    let _ = std::fs::remove_dir_all(bin);
}

/// FR-131: git that is slow for an edit report or for the panel's diffs holds up no keystroke, and reports for one file
/// keep their order.
#[test]
fn fr131_a_slow_repo_does_not_hold_the_connection() {
    let bin = std::env::temp_dir().join(format!("gbl-{}-shslow-bin", std::process::id()));
    std::fs::create_dir_all(&bin).unwrap();
    let path = std::env::var("PATH").unwrap_or_default();
    let slow = bin.join("slow");
    script(&bin.join("git"), &format!("#!/bin/sh\n[ -f '{}' ] && sleep 1\nPATH='{path}' exec git \"$@\"\n", slow.display()));
    let d = start_env("shslow", 3600, &[("PATH", &PathBuf::from(format!("{}:{path}", bin.display())))]);
    let repo = d.dir.join("repo");
    std::fs::create_dir(&repo).unwrap();
    std::fs::write(repo.join("a.txt"), "1\n2\n3\n4\n5\n").unwrap();
    for args in [&["init", "-q"][..], &["add", "a.txt"], &["-c", "user.name=t", "-c", "user.email=t@t", "commit", "-qm", "a"]] {
        assert!(Command::new("git").arg("-C").arg(&repo).args(args).output().unwrap().status.success());
    }
    std::fs::write(repo.join("a.txt"), "1\n2\ntiga\n4\n5\n").unwrap();
    let exe = env!("CARGO_BIN_EXE_gembala");
    // each pane reports one edit when its file appears: the second has no patch, so the daemon compares the file with git
    let fake = d.dir.join("claude.sh");
    let input = |resp: Value| json!({"hook_event_name": "PostToolUse", "tool_name": "Edit", "tool_use_id": "t", "tool_input": {"file_path": repo.join("a.txt")}, "tool_response": resp}).to_string();
    std::fs::write(d.dir.join("1.json"), input(json!({"structuredPatch": [{"oldStart": 3, "oldLines": 1, "newStart": 3, "newLines": 1, "lines": ["-3", "+tiga"]}]}))).unwrap();
    std::fs::write(d.dir.join("2.json"), input(json!({}))).unwrap();
    script(&fake, &format!("#!/bin/sh\ncd '{r}/repo'\nn=1; mkdir '{r}/1.on' 2>/dev/null || n=2\necho '{{}}' | '{exe}' hook claude prompt\ntouch '{r}'/$n.ready\nwhile [ ! -f '{r}'/$n.go ]; do sleep 0.1; done\n'{exe}' hook claude tool < '{r}'/$n.json\nsleep 60\n", r = d.dir.display()));
    let mut ui = Cli::ui(&d);
    profiles(&d, &mut ui, &format!("[[profile]]\nid = \"claude\"\ncommand = {}\n", json!(fake)), "claude.sh");
    let mut panes = vec![];
    for n in [1, 2] {
        panes.push(ui.call("pane.create", json!({"profile": "claude", "workspace": "w"}))["result"]["pane"].as_u64().unwrap());
        let t0 = Instant::now();
        while !d.dir.join(format!("{n}.ready")).exists() {
            assert!(t0.elapsed() < Duration::from_secs(20), "pane {n} didn't start");
            std::thread::sleep(Duration::from_millis(50));
        }
    }
    std::thread::sleep(Duration::from_secs(2)); // the turns' own snapshots are done
    std::fs::write(d.dir.join("1.go"), "").unwrap();
    std::thread::sleep(Duration::from_secs(1));
    std::fs::write(repo.join("a.txt"), "1\n2\ntiga\n4\nlima\n").unwrap();
    std::fs::write(&slow, "").unwrap();
    std::fs::write(d.dir.join("2.go"), "").unwrap();
    let quick = |ui: &mut Cli, method: &str, params: Value| {
        let t0 = Instant::now();
        let r = ui.call(method, params);
        assert!(t0.elapsed() < Duration::from_millis(600), "{method} waited {:?}", t0.elapsed());
        r
    };
    // while the second report is being compared (three slow git runs), typing and the UI's own methods answer
    let t0 = Instant::now();
    let found = loop {
        quick(&mut ui, "pane.write", json!({"pane": panes[0], "data": ""}));
        quick(&mut ui, "files.mute", json!({"pane": panes[0], "path": "none"}));
        let r = quick(&mut ui, "files.shared", json!({}))["result"]["roots"].clone();
        if r[0]["files"][0]["path"] == "a.txt" {
            break r;
        }
        assert!(t0.elapsed() < Duration::from_secs(20), "never shared: {r}");
        std::thread::sleep(Duration::from_millis(50));
    };
    assert!(t0.elapsed() > Duration::from_secs(1), "git wasn't slow, so this proves nothing");
    assert_eq!(found[0]["files"][0]["who"][0]["ranges"], json!([[3, 3]]), "{found}");
    assert_eq!(found[0]["files"][0]["who"][1]["ranges"], json!([[5, 5]]), "{found}");
    // the panel's diff is slow too: typing is answered first
    writeln!(ui.w, "{}", json!({"id": 9001, "method": "files.shared", "params": {"pane": panes[0]}})).unwrap();
    ui.events.clear();
    quick(&mut ui, "pane.write", json!({"pane": panes[0], "data": ""}));
    assert!(!ui.events.iter().any(|e| e["id"] == 9001), "the diff was answered first");
    let r = loop {
        let v = ui.recv();
        assert!(!v.is_null(), "files.shared never answered");
        if v["id"] == 9001 {
            break v;
        }
    };
    assert!(r["result"]["files"][0]["diff"].as_str().unwrap().contains("+tiga"), "{r}");
    let _ = std::fs::remove_dir_all(bin);
}

/// FR-134 (TECH 84.5): ports of a pane's processes are listed, and only the process that holds one is stopped.
#[test]
fn fr134_ports_of_a_pane() {
    let d = start("ports");
    let mut ui = Cli::ui(&d);
    let mut pane = || ui.call("pane.create", json!({}))["result"]["pane"].as_u64().unwrap();
    let (a, b) = (pane(), pane());
    // the test itself listens too, and it is in no pane
    let outside = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let perl = r#"perl -MIO::Socket::INET -e '$a=IO::Socket::INET->new(Listen=>1,LocalAddr=>"127.0.0.1");$b=IO::Socket::INET->new(Listen=>1,LocalAddr=>"0.0.0.0");sleep 60'"#;
    ui.call("pane.write", json!({"pane": a, "data": B64.encode(format!("{perl}\r"))}));
    let ports = |ui: &mut Cli| ui.call("host.stats", json!({"ports": true}))["result"]["ports"].as_array().unwrap().clone();
    let t0 = Instant::now();
    let found = loop {
        let v = ports(&mut ui);
        if v.len() == 2 {
            break v;
        }
        assert!(t0.elapsed() < Duration::from_secs(15), "{v:?}");
        std::thread::sleep(Duration::from_millis(100));
    };
    assert!(found.iter().all(|p| p["pane"] == a && p["name"].as_str().unwrap().starts_with("perl")), "{found:?}");
    assert_eq!(found.iter().filter(|p| p["open"] == true).count(), 1, "0.0.0.0 is open to the network, 127.0.0.1 is not: {found:?}");
    assert!(ui.call("host.stats", json!({}))["result"]["ports"].is_null(), "only for a client that asks");

    let (pid, port) = (found[0]["pid"].clone(), found[0]["port"].clone());
    let stop = |ui: &mut Cli, pane: u64, pid: Value, port: Value| ui.call("port.stop", json!({"pane": pane, "pid": pid, "port": port}));
    let mine = json!(std::process::id());
    for (pane, pid, port) in [(b, pid.clone(), port.clone()), (a, mine, json!(outside.local_addr().unwrap().port())), (a, pid.clone(), json!(1)), (a, json!(-1), port.clone()), (a, json!(0), port.clone())] {
        let r = stop(&mut ui, pane, pid, port);
        assert!(r["error"].to_string().contains("port_gone"), "{r}");
    }
    assert_eq!(ports(&mut ui).len(), 2, "nothing was stopped by a refused call");

    assert_eq!(stop(&mut ui, a, pid, port)["result"]["stopped"], true);
    let t0 = Instant::now();
    while !ports(&mut ui).is_empty() {
        assert!(t0.elapsed() < Duration::from_secs(5), "the port is still there");
        std::thread::sleep(Duration::from_millis(100));
    }
    assert_eq!(wait_info(&mut ui, a, false, Duration::from_secs(5))["busy"], false, "the pane's shell stays");
}

/// FR-134: a port the agent opened for itself (Claude Code always has one) is not listed and can't be stopped from the list;
/// a server the agent started is.
#[test]
fn fr134_an_agents_own_port_is_not_listed() {
    let d = start("portagent");
    let mut ui = Cli::ui(&d);
    let pane = ui.call("pane.create", json!({}))["result"]["pane"].as_u64().unwrap();
    // a real program called `claude` (macOS names a process after the file, never after a link to it)
    let dir = d.dir.display();
    std::fs::write(d.dir.join("server.pl"), r#"use IO::Socket::INET;$s=IO::Socket::INET->new(Listen=>1,LocalAddr=>"127.0.0.1");sleep 60"#).unwrap();
    std::fs::write(d.dir.join("a.c"), format!(r#"#include <arpa/inet.h>
#include <fcntl.h>
#include <stdio.h>
#include <stdlib.h>
#include <unistd.h>
int main(void) {{
    struct sockaddr_in a = {{0}}; socklen_t n = sizeof a; a.sin_family = AF_INET; a.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
    int s = socket(AF_INET, SOCK_STREAM, 0); fcntl(s, F_SETFD, FD_CLOEXEC); bind(s, (struct sockaddr *)&a, n); listen(s, 1); getsockname(s, (struct sockaddr *)&a, &n);
    FILE *f = fopen("{dir}/own", "w"); fprintf(f, "%d %d", getpid(), ntohs(a.sin_port)); fclose(f);
    return system("exec perl '{dir}/server.pl'");
}}"#)).unwrap();
    assert!(Command::new("cc").arg("-o").args([d.dir.join("claude"), d.dir.join("a.c")]).status().unwrap().success());
    ui.call("pane.write", json!({"pane": pane, "data": B64.encode(format!("'{dir}/claude'\r"))}));
    let list = |ui: &mut Cli| ui.call("host.stats", json!({"ports": true}))["result"]["ports"].as_array().unwrap().clone();
    wait_until("the server's port", || list(&mut ui).iter().any(|p| p["name"].as_str().unwrap().starts_with("perl")));
    let own = std::fs::read_to_string(d.dir.join("own")).unwrap();
    let (pid, port) = own.split_once(' ').map(|(a, b)| (a.parse::<i64>().unwrap(), b.parse::<u64>().unwrap())).unwrap();
    let v = list(&mut ui);
    assert!(v.len() == 1 && v[0]["pid"] != pid && v[0]["port"] != port && v[0]["name"].as_str().unwrap().starts_with("perl"), "{v:?}, the agent is {own}");
    let r = ui.call("port.stop", json!({"pane": pane, "pid": pid, "port": port}));
    assert!(r["error"].to_string().contains("port_pane"), "{r}");
    assert_eq!(unsafe { libc::kill(pid as i32, 0) }, 0, "the agent still runs");
}

/// FR-38 process name for the close confirmation; FR-50 stop: TERM first, KILL after 3 seconds, shell stays.
#[test]
fn info_dan_hentikan_proses() {
    let d = start("kill");
    let mut ui = Cli::ui(&d);
    let pane = ui.call("pane.create", json!({}))["result"]["pane"].as_u64().unwrap();
    let w = |ui: &mut Cli, s: &str| ui.call("pane.write", json!({"pane": pane, "data": B64.encode(s)}));
    // a starting bash runs its rc files in a child, so one idle reading isn't enough: need several in a row before `pane.kill`
    // re-reads the foreground (else it can catch that child and report stopped=true)
    let t0 = Instant::now();
    let mut diam = 0;
    while diam < 3 && t0.elapsed() < Duration::from_secs(15) {
        diam = if wait_info(&mut ui, pane, false, Duration::from_secs(5))["busy"] == false { diam + 1 } else { 0 };
        std::thread::sleep(Duration::from_millis(200));
    }
    assert_eq!(diam, 3, "shell never went idle");
    assert_eq!(ui.call("pane.kill", json!({"pane": pane}))["result"]["stopped"], false);

    w(&mut ui, "sleep 60\r");
    let r = wait_name(&mut ui, pane, "sleep", Duration::from_secs(5));
    assert_eq!(r["name"], "sleep", "{r}");
    assert_eq!(ui.call("pane.kill", json!({"pane": pane}))["result"]["stopped"], true);
    // under 3 s = TERM did it, not the KILL that follows at 3 s; 2 s was too tight on a loaded machine
    assert_eq!(wait_info(&mut ui, pane, false, Duration::from_millis(2800))["busy"], false, "sleep harus mati oleh TERM");

    // TERM is ignored before exec, so it applies as soon as the name shows "perl"
    w(&mut ui, "sh -c \"trap '' TERM; exec perl -e 'sleep 60'\"\r");
    let t0 = Instant::now();
    while ui.call("pane.info", json!({"pane": pane}))["result"]["name"] != "perl" {
        assert!(t0.elapsed() < Duration::from_secs(5), "perl tidak terlihat");
        std::thread::sleep(Duration::from_millis(50));
    }
    let t0 = Instant::now();
    ui.call("pane.kill", json!({"pane": pane}));
    std::thread::sleep(Duration::from_millis(1500));
    assert_eq!(ui.call("pane.info", json!({"pane": pane}))["result"]["busy"], true, "TERM diabaikan, belum boleh mati");
    assert_eq!(wait_info(&mut ui, pane, false, Duration::from_secs(5))["busy"], false, "KILL setelah 3 detik");
    assert!(t0.elapsed() >= Duration::from_secs(3));
    assert!(ui.call("pane.list", json!({}))["result"].as_array().unwrap().contains(&json!(pane)), "shell pane tetap hidup");
}

/// FR-125 (TECH 68.2): out of memory, the kernel takes a pane's process before the daemon. The pane shell gets 500 and
/// everything in it inherits that; the daemon keeps the value it was started with.
#[cfg(target_os = "linux")]
#[test]
fn pane_mati_duluan_saat_ram_habis() {
    let adj = |pid: &str| std::fs::read_to_string(format!("/proc/{pid}/oom_score_adj")).unwrap().trim().to_string();
    let d = start("oom");
    let mut ui = Cli::ui(&d);
    let out = d.dir.join("oom-anak");
    // `sh -c` = a grandchild of the pane shell, where an agent sits
    let cmd = format!("sh -c 'cat /proc/self/oom_score_adj' > '{0}.tmp' && mv '{0}.tmp' '{0}'", out.display());
    ui.call("pane.create", json!({"cmd": cmd}));
    let t0 = Instant::now();
    while !out.exists() {
        assert!(t0.elapsed() < Duration::from_secs(20), "the pane command never ran");
        std::thread::sleep(Duration::from_millis(50));
    }
    assert_eq!(std::fs::read_to_string(&out).unwrap().trim(), "500");
    assert_eq!(adj(&d.child.id().to_string()), adj("self"), "the daemon's own value must not change");
}

/// FR-50 on a profile pane (`$SHELL -l -c '( agent ); ...; exec $SHELL -l'`, no job control): bash up to 5.1 keeps a forked copy
/// of itself between the pane shell and the agent, and a TERM to that copy left the agent running.
#[test]
fn pane_kill_menghentikan_agent_di_dalam_subshell() {
    for (i, shell) in ["/bin/bash", "/bin/zsh", "/bin/dash"].into_iter().enumerate() {
        if !std::path::Path::new(shell).exists() {
            eprintln!("skipped: no {shell}");
            continue;
        }
        let d = start_env(&format!("killsub{i}"), 3600, &[("SHELL", std::path::Path::new(shell))]);
        let mut ui = Cli::ui(&d);
        // a duration nothing else uses, so `ps` finds exactly this process
        let secs = format!("{}{i}", 100_000 + std::process::id());
        let agent = format!("/bin/sleep {secs}");
        let alive = || {
            let ps = Command::new("ps").args(["-axww", "-o", "args="]).output().unwrap();
            String::from_utf8_lossy(&ps.stdout).lines().any(|l| l.trim() == agent)
        };
        let cmd = format!("( export A=1; '/bin/sleep' '{secs}' ); s=$?; exec \"$SHELL\" -l");
        let pane = ui.call("pane.create", json!({"cmd": cmd}))["result"]["pane"].as_u64().unwrap();
        let t0 = Instant::now();
        while !alive() {
            assert!(t0.elapsed() < Duration::from_secs(20), "{shell}: the agent never started");
            std::thread::sleep(Duration::from_millis(50));
        }
        let name = ui.call("pane.info", json!({"pane": pane}))["result"]["name"].clone();
        assert_eq!(ui.call("pane.kill", json!({"pane": pane}))["result"]["stopped"], true, "{shell}");
        let t0 = Instant::now();
        while alive() && t0.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(50));
        }
        let left = alive();
        if left {
            let _ = Command::new("pkill").args(["-f", &format!("^{agent}$")]).status();
        }
        assert!(!left, "{shell}: the agent is still running after pane.kill");
        assert_eq!(name, "sleep", "{shell}: the pane must report the agent, not the shell around it");
        assert!(ui.call("pane.list", json!({}))["result"].as_array().unwrap().contains(&json!(pane)), "{shell}: the pane shell stays");
    }
}

fn exited_within(d: &mut Daemon, within: Duration) -> bool {
    let t0 = Instant::now();
    while t0.elapsed() < within {
        if d.child.try_wait().unwrap().is_some() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    false
}

/// FR-20: no UI and every pane idle = the daemon exits on its own; a running process = stays alive.
#[test]
fn daemon_berhenti_bila_tanpa_ui_dan_pane_diam() {
    let mut d = start_idle("idle", 1);
    let mut ui = Cli::ui(&d);
    let pane = ui.call("pane.create", json!({}))["result"]["pane"].as_u64().unwrap();
    ui.call("pane.write", json!({"pane": pane, "data": B64.encode("sleep 30\r")}));
    wait_info(&mut ui, pane, true, Duration::from_secs(5));
    drop(ui);
    assert!(!exited_within(&mut d, Duration::from_secs(4)), "ada proses jalan, daemon harus tetap hidup");

    let mut ui = Cli::ui(&d);
    ui.call("pane.kill", json!({"pane": pane}));
    wait_info(&mut ui, pane, false, Duration::from_secs(5));
    assert!(!exited_within(&mut d, Duration::from_secs(3)), "UI masih tersambung, daemon harus tetap hidup");
    drop(ui);
    assert!(exited_within(&mut d, Duration::from_secs(5)), "tanpa UI dan pane diam, daemon harus keluar");
}

/// FR-46: "Quit and stop all agents".
#[test]
fn daemon_stop() {
    let mut d = start("stop");
    let mut ui = Cli::ui(&d);
    ui.call("pane.create", json!({"cmd": "sleep 60"}));
    assert_eq!(ui.call("daemon.stop", json!({}))["result"], json!({}));
    assert!(exited_within(&mut d, Duration::from_secs(3)));
}

fn next_event(c: &mut Cli, name: &str, within: Duration) -> Value {
    let t0 = Instant::now();
    if let Some(i) = c.events.iter().position(|e| e["event"] == name) {
        return c.events.remove(i);
    }
    while t0.elapsed() < within {
        let e = c.recv();
        if e["event"] == name {
            return e;
        }
    }
    Value::Null
}

/// FR-42: config from the file, file changes apply without a restart, a broken file doesn't wipe the last valid values.
#[test]
fn config_dibaca_dipantau_dan_ditulis() {
    let d = start("cfg");
    let path = d.dir.join("cfg/config.toml");
    let mut ui = Cli::ui(&d);
    let c = ui.call("config.get", json!({}))["result"].clone();
    assert_eq!(c["values"]["ui"]["font_size"], 13);
    assert_eq!(c["errors"], json!([]));

    assert_eq!(ui.call("config.set", json!({"section": "ui", "key": "font_size", "value": 15}))["result"], json!({}));
    assert!(std::fs::read_to_string(&path).unwrap().contains("font_size = 15"));
    let e = next_event(&mut ui, "config.changed", Duration::from_secs(3));
    assert_eq!(e["params"]["values"]["ui"]["font_size"], 15, "{e}");
    let r = ui.call("config.set", json!({"section": "ui", "key": "font_size", "value": 99}))["result"].clone();
    assert!(r["error"] == "int_range" && r["args"]["hi"] == "32", "{r}");

    // edited by the user in an editor: applies without a restart
    std::fs::write(&path, "[ui]\nfont_size = 17\ncursor = \"kotak\"\n").unwrap();
    let e = next_event(&mut ui, "config.changed", Duration::from_secs(4));
    assert_eq!(e["params"]["values"]["ui"]["font_size"], 17, "{e}");
    assert_eq!(e["params"]["errors"][0]["args"]["at"], "ui.cursor", "{e}");

    // broken: last valid values stay, error flagged, the file isn't overwritten
    std::fs::write(&path, "[ui\n").unwrap();
    let e = next_event(&mut ui, "config.changed", Duration::from_secs(4));
    assert_eq!(e["params"]["values"]["ui"]["font_size"], 17, "{e}");
    assert_eq!(e["params"]["errors"][0]["code"], "toml_parse", "{e}");
    assert_eq!(ui.call("config.set", json!({"section": "ui", "key": "font_size", "value": 14}))["result"]["error"], "config_broken");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "[ui\n");
}

/// BRD section 11: pane limit per daemon, adjustable through [limits].
#[test]
fn batas_jumlah_pane() {
    let d = start("max");
    let mut ui = Cli::ui(&d);
    ui.call("config.set", json!({"section": "limits", "key": "max_panes", "value": 2}));
    assert!(ui.call("pane.create", json!({}))["result"]["pane"].is_u64());
    assert!(ui.call("pane.create", json!({}))["result"]["pane"].is_u64());
    assert_eq!(ui.call("pane.create", json!({}))["error"]["code"], "max_panes");
}

/// FR-29/30: panes from profiles (name `<agent>-<n>`, folder follows the focused pane); extra profiles from config;
/// FR-32: missing command = clear message, the pane stays alive as a shell.
#[test]
fn pane_dari_profil() {
    let d = start("prof");
    let cfg = d.dir.join("cfg");
    std::fs::create_dir_all(&cfg).unwrap();
    std::fs::set_permissions(&cfg, std::os::unix::fs::PermissionsExt::from_mode(0o700)).unwrap();
    std::fs::write(
        cfg.join("config.toml"),
        "[[profile]]\nid = \"cek\"\ncommand = \"sh\"\nargs = [\"-c\", \"echo PROFIL-$X-$(pwd)\"]\n[profile.env]\nX = \"jalan\"\n\
         [[profile]]\nid = \"hilang\"\ncommand = \"gembala-tidak-ada-xyz\"\n",
    )
    .unwrap();
    let mut ui = Cli::ui(&d);
    let until = |ui: &mut Cli, what: &str, ok: &dyn Fn(&Value) -> bool, m: &str, p: Value| {
        let t0 = Instant::now();
        while !ok(&ui.call(m, p.clone())["result"]) {
            assert!(t0.elapsed() < Duration::from_secs(10), "menunggu {what}");
            std::thread::sleep(Duration::from_millis(100));
        }
    };
    // the config watcher checks every 1 second
    until(&mut ui, "profil cek", &|c| c["values"]["profiles"].as_array().is_some_and(|a| a.iter().any(|p| p["id"] == "cek")), "config.get", json!({}));
    let base = ui.call("pane.create", json!({}))["result"].clone();
    assert_eq!(base["name"], "shell-1");
    let b = base["pane"].as_u64().unwrap();
    ui.call("pane.write", json!({"pane": b, "data": B64.encode("cd /tmp\r")}));
    until(&mut ui, "cd /tmp", &|i| i["cwd"].as_str().is_some_and(|c| c.ends_with("/tmp")), "pane.info", json!({"pane": b}));

    let r = ui.call("pane.create", json!({"profile": "cek", "from_pane": b}))["result"].clone();
    assert_eq!(r["name"], "cek-1", "{r}");
    let out = ui.attach_until(r["pane"].as_u64().unwrap(), &["PROFIL-jalan-"]);
    assert!(out.contains("PROFIL-jalan-/tmp") || out.contains("PROFIL-jalan-/private/tmp"), "{out}");

    let r = ui.call("pane.create", json!({"profile": "hilang"}))["result"].clone();
    let p = r["pane"].as_u64().unwrap();
    let out = ui.attach_until(p, &["isn't in the login shell PATH"]);
    assert!(out.contains("Command gembala-tidak-ada-xyz isn't in the login shell PATH"), "{out}");
    assert!(ui.call("pane.list", json!({}))["result"].as_array().unwrap().contains(&json!(p)), "pane tetap hidup");
    assert_eq!(ui.call("pane.create", json!({"profile": "tidak-ada"}))["error"]["code"], "no_such_profile");
}

/// FR-78: the zsh `claude` function asks `gembala addons claude`; the answer follows the pane's workspace.
#[test]
fn addon_per_workspace() {
    let d = start("addon");
    let cfg = d.dir.join("cfg");
    let plug = d.dir.join("plug");
    std::fs::create_dir_all(cfg.join("mcp")).unwrap();
    std::fs::create_dir_all(plug.join(".claude-plugin")).unwrap();
    std::fs::set_permissions(&cfg, std::os::unix::fs::PermissionsExt::from_mode(0o700)).unwrap();
    std::fs::write(plug.join(".claude-plugin/plugin.json"), "{}").unwrap();
    std::fs::write(cfg.join("mcp/w1.json"), r#"{"mcpServers": {}}"#).unwrap();
    std::fs::write(
        cfg.join("config.toml"),
        format!("[addons.plugin.p]\npath = \"{}\"\nscope = \"workspaces\"\nworkspaces = [\"w1\"]\n[workspace.w1.mcp]\nfile = \"mcp/w1.json\"\nstrict = true\n", plug.display()),
    )
    .unwrap();
    let mut ui = Cli::ui(&d);
    let t0 = Instant::now();
    while ui.call("config.get", json!({}))["result"]["values"]["addons"]["mcp"].as_array().is_none_or(|a| a.is_empty()) {
        assert!(t0.elapsed() < Duration::from_secs(10), "menunggu config add-on");
        std::thread::sleep(Duration::from_millis(100));
    }
    let run = |ui: &mut Cli, ws: &str| {
        let pane = ui.call("pane.create", json!({"cmd": "echo; gembala addons claude; echo ADDON-END; sleep 30", "workspace": ws}))["result"]["pane"].as_u64().unwrap();
        ui.attach_until(pane, &["ADDON-END"])
    };
    let out = run(&mut ui, "w1");
    assert!(out.contains(&format!("--plugin-dir\r\n{}\r\n--mcp-config\r\n", plug.display())), "{out}");
    assert!(out.contains("mcp/w1.json\r\n--strict-mcp-config\r\nADDON-END"), "{out}");
    let out = run(&mut ui, "w2");
    assert!(!out.contains("--plugin-dir") && !out.contains("--mcp-config"), "{out}");
}

/// FR-78: Settings writes plugins and per-workspace MCP; bad input is refused, the file stays valid.
#[test]
fn addon_dari_pengaturan() {
    let d = start("addonset");
    let plug = d.dir.join("Caveman Plug");
    std::fs::create_dir_all(plug.join(".claude-plugin")).unwrap();
    std::fs::write(plug.join(".claude-plugin/plugin.json"), "{}").unwrap();
    let mut ui = Cli::ui(&d);
    let r = ui.call("addon.plugin", json!({"path": plug}))["result"].clone();
    assert_eq!(r["id"], "caveman-plug", "{r}");
    let bad = ui.call("addon.plugin", json!({"path": d.dir}))["result"].clone();
    assert_eq!(bad["error"], "no_plugin_json", "{bad}");
    ui.call("addon.plugin", json!({"id": "caveman-plug", "scope": "workspaces", "workspaces": ["w1"]}));
    let mcp = r#"{"mcpServers": {"probe": {"command": "node"}}}"#;
    assert!(ui.call("addon.mcp.set", json!({"workspace": "w1", "text": "{}"}))["result"]["error"].is_string());
    assert_eq!(ui.call("addon.mcp.set", json!({"workspace": "w1", "text": mcp, "strict": true}))["result"], json!({}));
    let got = ui.call("addon.mcp.get", json!({"workspace": "w1"}))["result"].clone();
    assert_eq!((got["text"].as_str().map(str::trim), got["strict"].as_bool()), (Some(mcp), Some(true)));
    let a = ui.call("config.get", json!({}))["result"]["values"]["addons"].clone();
    assert_eq!(a["plugins"][0]["workspaces"], json!(["w1"]), "{a}");
    assert_eq!(a["mcp"][0]["servers"], json!(["probe"]), "{a}");
    let text = std::fs::read_to_string(d.dir.join("cfg/config.toml")).unwrap();
    assert!(text.contains("[addons.plugin.caveman-plug]") && text.contains("[workspace.w1.mcp]") && !text.contains("[addons]\n"), "{text}");
    ui.call("addon.plugin", json!({"id": "caveman-plug", "remove": true}));
    ui.call("addon.mcp.set", json!({"workspace": "w1", "text": ""}));
    let a = ui.call("config.get", json!({}))["result"]["values"]["addons"].clone();
    assert_eq!(a, json!({"plugins": [], "mcp": []}));
    assert!(!d.dir.join("cfg/mcp/w1.json").exists());
}

/// `gembala status | head -1`: the reader leaves first, the CLI ends without a panic.
#[test]
fn cli_ends_quietly_when_its_reader_is_gone() {
    let (reader, writer) = std::io::pipe().unwrap();
    drop(reader);
    let out = Command::new(env!("CARGO_BIN_EXE_gembala")).arg("--version").stdout(writer).output().unwrap();
    assert_eq!((out.status.code(), String::from_utf8_lossy(&out.stderr).as_ref()), (Some(141), ""));
}

/// FR-28: detection through the login shell; every supported agent has a row.
#[test]
fn deteksi_agent() {
    let d = start("detect");
    let mut ui = Cli::ui(&d);
    let r = ui.call("agents.detect", json!({"refresh": true}))["result"].clone();
    let names: Vec<&str> = r.as_array().unwrap().iter().map(|a| a["agent"].as_str().unwrap()).collect();
    assert_eq!(names, ["claude", "codex", "opencode", "omp", "commandcode", "gemini", "agy"]);
    for a in r.as_array().unwrap() {
        assert!(a["installed"].is_boolean() && a["install"].is_string(), "{a}");
    }
}

/// FR-45: saved layout (no screen content) and the daemon run id to tell old panes apart.
#[test]
fn layout_dan_boot() {
    let d = start("layout");
    let mut ui = Cli::ui(&d);
    assert_eq!(ui.call("layout.load", json!({}))["result"], Value::Null);
    let boot = ui.call("daemon.info", json!({}))["result"]["boot"].as_str().unwrap().to_string();
    assert_eq!(boot.len(), 16);
    let layout = json!({"version": 1, "boot": boot, "workspaces": [{"id": "w1", "tabs": []}]});
    assert_eq!(ui.call("layout.save", json!({"layout": layout}))["result"], json!({}));
    assert_eq!(ui.call("layout.load", json!({}))["result"], layout);
    let mode = std::fs::metadata(d.dir.join("cfg/layout.json")).unwrap().permissions();
    assert_eq!(std::os::unix::fs::PermissionsExt::mode(&mode) & 0o777, 0o600);
    assert_eq!(ui.call("layout.save", json!({"layout": "bukan objek"}))["error"]["code"], "bad_params");
}

/// Lines over 64 KB before the hello, or over 16 MiB after it on the UI channel: rejected and the connection closed, the
/// client doesn't hang.
#[test]
fn baris_terlalu_panjang_ditutup() {
    let d = start("long");
    let mut c = Cli::connect(&d, "ui.sock");
    let big = format!("{{\"id\":1,\"method\":\"hello\",\"params\":{{\"x\":\"{}\"}}}}\n", "x".repeat(70_000));
    let _ = c.w.write_all(big.as_bytes()); // may fail if the daemon already closed
    let v = c.recv();
    assert_eq!(v["error"]["code"], "line_too_long", "{v}");
    let mut rest = String::new();
    assert_eq!(c.r.read_line(&mut rest).unwrap_or(0), 0, "koneksi harus ditutup");
    let mut ui = Cli::ui(&d);
    let big = format!("{{\"id\":1,\"method\":\"layout.save\",\"params\":{{\"layout\":{{\"x\":\"{}\"}}}}}}\n", "x".repeat(17 * 1024 * 1024));
    let _ = ui.w.write_all(big.as_bytes());
    // an event (`update.changed`) may come first
    let v = std::iter::repeat_with(|| ui.recv()).find(|v| v.get("event").is_none()).unwrap();
    assert_eq!(v["error"]["code"], "line_too_long", "{v}");
    // so may one between the error and the close: read to the end, only a connection left open fails (read timeout)
    let mut rest = Vec::new();
    let end = std::io::Read::read_to_end(&mut ui.r, &mut rest);
    assert!(!matches!(&end, Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut)), "koneksi harus ditutup");
}

/// FR-109: the Markdown panel saves the whole file in one request; a file over the old 64 KB line limit saves too
#[test]
fn md_write_of_a_big_file_goes_through() {
    let d = start("mdbig");
    let mut ui = Cli::ui(&d);
    let dir = d.dir.join("proj");
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("big.md");
    std::fs::write(&file, "old\n").unwrap();
    let pane = ui.call("pane.create", json!({"cwd": dir.display().to_string()}))["result"]["pane"].as_u64().unwrap();
    // a relative path follows the foreground process, and the shell's startup files can run one in another folder
    let mut opened = Value::Null;
    wait_until("md.read", || { opened = ui.call("md.read", json!({"pane": pane, "path": "big.md"})); opened["result"]["hash"].is_string() });
    let opened = opened["result"].clone();
    let text = "word ".repeat(40_000);
    let r = ui.call("md.write", json!({"pane": pane, "path": "big.md", "hash": opened["hash"], "text": text}));
    assert_eq!(r["result"]["conflict"], false, "{r}");
    assert_eq!(std::fs::read_to_string(&file).unwrap(), text);
    // FR-126: the Folder panel lists the pane's folder; a secret file is listed blocked and md.read refuses it
    std::fs::write(dir.join("token.json"), "{}").unwrap();
    let l = ui.call("dir.list", json!({"pane": pane}));
    let names: Vec<&str> = l["result"]["entries"].as_array().unwrap_or_else(|| panic!("{l}")).iter().map(|e| e["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["big.md", "token.json"], "{l}");
    assert_eq!(l["result"]["entries"][1]["blocked"], true, "{l}");
    assert_eq!(ui.call("md.read", json!({"pane": pane, "path": "token.json"}))["error"]["code"], "not_supported");
    assert_eq!(ui.call("dir.list", json!({"pane": pane, "path": ".."}))["error"]["code"], "outside_cwd");
}

/// FR-4: an agent hook inside a pane changes only that pane's status; the UI is told through `pane.status`.
#[test]
fn status_dari_hook() {
    let d = start("hook");
    let mut ui = Cli::ui(&d);
    let exe = env!("CARGO_BIN_EXE_gembala");
    // profile with agent "claude" so the status is tracked; its command is a script that calls the hook like Claude Code
    let cfg = d.dir.join("cfg");
    std::fs::create_dir_all(&cfg).unwrap();
    std::fs::set_permissions(&cfg, std::os::unix::fs::PermissionsExt::from_mode(0o700)).unwrap();
    // `claude` stand-in: ignores the hook flags Gembala inserts, calls the hook like Claude Code
    let fake = cfg.join("fake-claude.sh");
    std::fs::write(
        &fake,
        format!("#!/bin/sh\n'{exe}' hook claude prompt </dev/null\nsleep 1\necho '{{\"message\":\"Claude needs your permission to use Bash\"}}' | '{exe}' hook claude notify\nsleep 30\n"),
    )
    .unwrap();
    std::fs::set_permissions(&fake, std::os::unix::fs::PermissionsExt::from_mode(0o700)).unwrap();
    std::fs::write(cfg.join("config.toml"), format!("[[profile]]\nid = \"claude\"\ncommand = {}\n", json!(fake))).unwrap();
    let t0 = Instant::now();
    while !ui.call("config.get", json!({}))["result"]["values"]["profiles"].to_string().contains("fake-claude") {
        assert!(t0.elapsed() < Duration::from_secs(10), "config tidak terbaca: {}", ui.call("config.get", json!({}))["result"]["errors"]);
        std::thread::sleep(Duration::from_millis(100));
    }
    let pane = ui.call("pane.create", json!({"profile": "claude"}))["result"]["pane"].as_u64().unwrap();
    let e = next_event(&mut ui, "pane.status", Duration::from_secs(8));
    assert_eq!(e["params"]["pane"], pane);
    assert_eq!(e["params"]["status"], "working");
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
    assert!(e["params"]["status_at"].as_u64().is_some_and(|at| at <= now && now - at < 8), "{e}");
    assert!(e["params"]["last"].is_null(), "{e}");
    let e = next_event(&mut ui, "pane.status", Duration::from_secs(8));
    assert_eq!(e["params"]["status"], "blocked", "{e}");
    let info = &ui.call("pane.info", json!({"pane": pane}))["result"];
    assert_eq!(info["status"], "blocked");
    // whole seconds counted back from now, so two reads of the same moment can differ by one
    let at = |v: &Value| v["status_at"].as_u64().unwrap();
    assert!(at(info).abs_diff(at(&e["params"])) <= 1, "{info} {e}");
    // a process outside a pane can't change anyone's status
    let mut outsider = Cli::connect(&d, "pane.sock");
    assert_eq!(outsider.call("hello", json!({"proto": 1}))["error"]["code"], "not_a_pane");
}

/// FR-101 item 1: Claude's SubagentStart/SubagentStop hooks count the pane's subagents (never below zero) without
/// touching its status; a new session starts the count over.
#[test]
fn subagent_dari_hook() {
    let d = start("subagent");
    let mut ui = Cli::ui(&d);
    let exe = env!("CARGO_BIN_EXE_gembala");
    let cfg = d.dir.join("cfg");
    std::fs::create_dir_all(&cfg).unwrap();
    std::fs::set_permissions(&cfg, std::os::unix::fs::PermissionsExt::from_mode(0o700)).unwrap();
    let fake = cfg.join("sub-claude.sh");
    let h = |ev: &str| format!("'{exe}' hook claude {ev} </dev/null\n");
    std::fs::write(
        &fake,
        format!("#!/bin/sh\n{}{}{}{}{}{}sleep 1\n{}{}sleep 1\n{}sleep 30\n", h("prompt"), h("substart"), h("substart"), h("substart"), h("substop"), h("substop"), h("substop"), h("substop"), h("substart")),
    )
    .unwrap();
    std::fs::set_permissions(&fake, std::os::unix::fs::PermissionsExt::from_mode(0o700)).unwrap();
    std::fs::write(cfg.join("config.toml"), format!("[[profile]]\nid = \"claude\"\ncommand = {}\n", json!(fake))).unwrap();
    let t0 = Instant::now();
    while !ui.call("config.get", json!({}))["result"]["values"]["profiles"].to_string().contains("sub-claude") {
        assert!(t0.elapsed() < Duration::from_secs(10), "config tidak terbaca: {}", ui.call("config.get", json!({}))["result"]["errors"]);
        std::thread::sleep(Duration::from_millis(100));
    }
    let pane = ui.call("pane.create", json!({"profile": "claude"}))["result"]["pane"].as_u64().unwrap();
    // 3 started, 2 ended = 1; one more stop = 0 and a stop below zero stays 0; one start = 1 again; status stays "working"
    let t0 = Instant::now();
    let mut seen = vec![];
    loop {
        let info = &ui.call("pane.info", json!({"pane": pane}))["result"];
        let n = info["subagents"].as_u64().unwrap();
        if seen.last() != Some(&n) {
            seen.push(n);
        }
        if seen.windows(3).any(|w| w == [1, 0, 1]) {
            assert_eq!(info["status"], "working", "{info}");
            break;
        }
        assert!(t0.elapsed() < Duration::from_secs(10), "hitungan subagent: {seen:?}");
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(seen.iter().all(|n| *n <= 3), "{seen:?}");
}

/// FR-99 P5: a turn keeps the agent's last message (from the stop hook) as a one-line summary, secrets masked; a turn of an
/// agent that said nothing keeps none.
#[test]
fn turn_keeps_the_last_agent_message_as_its_summary() {
    let d = start("turn-summary");
    let mut ui = Cli::ui(&d);
    let exe = env!("CARGO_BIN_EXE_gembala");
    let cfg = d.dir.join("cfg");
    std::fs::create_dir_all(&cfg).unwrap();
    std::fs::set_permissions(&cfg, std::os::unix::fs::PermissionsExt::from_mode(0o700)).unwrap();
    let repo = d.dir.join("repo");
    std::fs::create_dir_all(&repo).unwrap();
    let git = |a: &[&str]| assert!(std::process::Command::new("git").args(a).current_dir(&repo).status().unwrap().success());
    git(&["init", "-q"]);
    git(&["-c", "user.name=t", "-c", "user.email=t@t", "commit", "-q", "--allow-empty", "-m", "i"]);
    let hook = |ev: &str, body: &str| format!("printf '%s' '{body}' | '{exe}' hook claude {ev}\n");
    let msg = r#"{"last_assistant_message":"Dock cuma memantul saat butuh izin.\n\nToken ghp_abcdefghijklmnopqrstuvwxyz0123456789 jangan bocor."}"#;
    let fake = cfg.join("turn-claude.sh");
    std::fs::write(&fake, format!("#!/bin/sh\ncd '{}'\n{}sleep 1\necho one > a.txt\n{}sleep 1\n{}sleep 1\necho two > b.txt\n{}sleep 60\n", repo.display(), hook("prompt", "{}"), hook("stop", msg), hook("prompt", "{}"), hook("stop", "{}"))).unwrap();
    std::fs::set_permissions(&fake, std::os::unix::fs::PermissionsExt::from_mode(0o700)).unwrap();
    profiles(&d, &mut ui, &format!("[[profile]]\nid = \"claude\"\ncommand = {}\n", json!(fake)), "turn-claude");
    let pane = ui.call("pane.create", json!({"profile": "claude", "workspace": "w"}))["result"]["pane"].as_u64().unwrap();
    let t0 = Instant::now();
    let turns = loop {
        let r = ui.call("git.turns", json!({"pane": pane}))["result"].clone();
        if r.as_array().is_some_and(|a| a.len() >= 2) {
            break r;
        }
        assert!(t0.elapsed() < Duration::from_secs(30), "turns: {r}");
        std::thread::sleep(Duration::from_millis(200));
    };
    // newest first: the second turn said nothing, the first one's message is one clean line
    assert_eq!(turns[0]["summary"], "", "{turns}");
    let first = turns[1]["summary"].as_str().unwrap();
    assert!(first.starts_with("Dock cuma memantul saat butuh izin. Token ") && !first.contains("ghp_abc") && !first.contains('\n'), "{first}");
}

/// FR-70: two turns edit a repo; the second one is previewed and restored from the UI channel (the user's file comes back,
/// the file it created goes, the ignored file stays, HEAD and the index stay); the pane channel can't restore; a profile
/// with `checkpoints = false` keeps no turns.
#[test]
fn fr70_giliran_dipotret_dan_dikembalikan() {
    let d = start("fr70");
    let mut ui = Cli::ui(&d);
    let exe = env!("CARGO_BIN_EXE_gembala");
    let cfg = d.dir.join("cfg");
    std::fs::create_dir_all(&cfg).unwrap();
    std::fs::set_permissions(&cfg, std::os::unix::fs::PermissionsExt::from_mode(0o700)).unwrap();
    let repo = d.dir.join("repo");
    std::fs::create_dir_all(&repo).unwrap();
    let git = |a: &[&str]| assert!(std::process::Command::new("git").args(a).current_dir(&repo).status().unwrap().success());
    git(&["init", "-q"]);
    std::fs::write(repo.join(".gitignore"), "rahasia.txt\n").unwrap();
    std::fs::write(repo.join("a.txt"), "satu\n").unwrap();
    git(&["add", ".gitignore", "a.txt"]);
    git(&["-c", "user.name=t", "-c", "user.email=t@t", "commit", "-qm", "i"]);
    let head0 = String::from_utf8(std::process::Command::new("git").args(["rev-parse", "HEAD"]).current_dir(&repo).output().unwrap().stdout).unwrap();
    let hook = |ev: &str| format!("printf '%s' '{{}}' | '{exe}' hook claude {ev}\n");
    let body = |extra: &str| format!("#!/bin/sh\ncd '{}'\n{}sleep 1\n{extra}{}sleep 60\n", repo.display(), hook("prompt"), hook("stop"));
    let fake = cfg.join("fr70-claude.sh");
    // turn 1 changes nothing; turn 2 edits a.txt, creates b.txt and an ignored file
    std::fs::write(&fake, format!("#!/bin/sh\ncd '{r}'\n{p}sleep 1\n{s}sleep 1\n{p}sleep 1\necho dua > a.txt\necho baru > b.txt\necho x > rahasia.txt\n{s}sleep 60\n", r = repo.display(), p = hook("prompt"), s = hook("stop"))).unwrap();
    let off = cfg.join("fr70-off.sh");
    std::fs::write(&off, body("echo y > c.txt\n")).unwrap();
    for f in [&fake, &off] {
        std::fs::set_permissions(f, std::os::unix::fs::PermissionsExt::from_mode(0o700)).unwrap();
    }
    profiles(&d, &mut ui, &format!("[[profile]]\nid = \"claude\"\ncommand = {}\n[[profile]]\nid = \"calm\"\nagent = \"claude\"\ncommand = {}\ncheckpoints = false\n", json!(fake), json!(off)), "fr70-claude");
    let pane = ui.call("pane.create", json!({"profile": "claude", "workspace": "w"}))["result"]["pane"].as_u64().unwrap();
    let t0 = Instant::now();
    let turns = loop {
        let r = ui.call("git.turns", json!({"pane": pane}))["result"].clone();
        if r.as_array().is_some_and(|a| a.len() >= 2) {
            break r;
        }
        assert!(t0.elapsed() < Duration::from_secs(30), "turns: {r}");
        std::thread::sleep(Duration::from_millis(200));
    };
    assert_eq!((&turns[0]["files"], &turns[1]["files"]), (&json!(2), &json!(0)), "{turns}");
    let i = turns[0]["i"].clone();
    let diff = ui.call("git.turn_diff", json!({"pane": pane, "i": i}))["result"]["diff"].as_str().unwrap().to_string();
    assert!(diff.contains("+dua") && diff.contains("b.txt") && !diff.contains("rahasia"), "{diff}");
    let card = ui.call("git.turn_preview", json!({"pane": pane, "i": i}))["result"].clone();
    assert_eq!(card["files"], json!([{"kind": "ubah", "path": "a.txt"}, {"kind": "hapus", "path": "b.txt"}]), "{card}");
    assert_eq!((&card["others"], &card["head_moved"]), (&json!([]), &json!(false)), "{card}");
    assert_eq!(ui.call("git.turn_restore", json!({"pane": pane, "i": i}))["result"]["restored"], 2);
    assert_eq!(std::fs::read_to_string(repo.join("a.txt")).unwrap(), "satu\n");
    assert!(!repo.join("b.txt").exists() && repo.join("rahasia.txt").exists());
    let git_out = |a: &[&str]| String::from_utf8(std::process::Command::new("git").args(a).current_dir(&repo).output().unwrap().stdout).unwrap();
    assert_eq!(git_out(&["rev-parse", "HEAD"]), head0);
    assert!(git_out(&["status", "--porcelain"]).trim().is_empty(), "the user's index stays untouched");
    // the pane channel can't preview or restore
    let script = r#"(printf '%s\n' '{"id":1,"method":"hello","params":{"proto":1}}' '{"id":2,"method":"git.turn_restore","params":{"pane":1,"i":0}}' '{"id":3,"method":"git.turn_preview","params":{"pane":1,"i":0}}'; sleep 1) | nc -U "$GEMBALA_SOCKET"; echo SELESAI-70"#;
    let sh = ui.call("pane.create", json!({"cmd": script, "rows": 40, "cols": 200}))["result"]["pane"].as_u64().unwrap();
    let out = ui.attach_until(sh, &["SELESAI-70"]);
    assert!(out.contains(r#"{"error":{"code":"not_allowed"},"id":2}"#) && out.contains(r#"{"error":{"code":"not_allowed"},"id":3}"#), "{out}");
    // profile with checkpoints = false: its turn runs, no turn is kept
    let calm = ui.call("pane.create", json!({"profile": "calm", "workspace": "w"}))["result"]["pane"].as_u64().unwrap();
    let t0 = Instant::now();
    while !repo.join("c.txt").exists() {
        assert!(t0.elapsed() < Duration::from_secs(30), "calm turn did not run");
        std::thread::sleep(Duration::from_millis(200));
    }
    std::thread::sleep(Duration::from_secs(2));
    assert_eq!(ui.call("git.turns", json!({"pane": calm}))["result"], json!([]));
}

/// FR-48: reset deletes only Gembala-owned files, then the daemon exits; other files in that folder aren't touched.
#[test]
fn reset_hanya_data_gembala() {
    let mut d = start("reset");
    let cfg = d.dir.join("cfg");
    let mut ui = Cli::ui(&d);
    ui.call("config.set", json!({"section": "ui", "key": "font_size", "value": 14}));
    ui.call("layout.save", json!({"layout": {"version": 1}}));
    std::fs::write(cfg.join("punya-orang-lain.txt"), "jangan dihapus").unwrap();
    assert!(cfg.join("config.toml").exists() && cfg.join("layout.json").exists() && cfg.join("hooks/opencode.json").exists());
    assert_eq!(ui.call("daemon.reset", json!({}))["result"], json!({}));
    assert!(exited_within(&mut d, Duration::from_secs(3)));
    assert!(!cfg.join("config.toml").exists() && !cfg.join("layout.json").exists() && !cfg.join("hooks").exists());
    assert!(cfg.join("punya-orang-lain.txt").exists());
}

/// FR-3: pane names are unique and renamable.
#[test]
fn ganti_nama_pane() {
    let d = start("rename");
    let mut ui = Cli::ui(&d);
    let a = ui.call("pane.create", json!({}))["result"]["pane"].as_u64().unwrap();
    let b = ui.call("pane.create", json!({}))["result"]["pane"].as_u64().unwrap();
    assert_eq!(ui.call("pane.rename", json!({"pane": a, "name": "review-1"}))["result"]["name"], "review-1");
    assert_eq!(ui.call("pane.rename", json!({"pane": b, "name": "review-1"}))["error"]["code"], "name_taken");
    assert_eq!(ui.call("pane.rename", json!({"pane": b, "name": "Ada Spasi"}))["error"]["code"], "bad_name");
    assert_eq!(ui.call("pane.info", json!({"pane": a}))["result"]["pane_name"], "review-1");
    // the next automatic name doesn't clash with names in use, old names included (FR-79: shell-1, shell-2)
    ui.call("pane.rename", json!({"pane": b, "name": "shell-3"}));
    assert_eq!(ui.call("pane.create", json!({}))["result"]["name"], "shell-4");
}

/// FR-79: old names stay addresses; current names win; a replacement pane brings its aliases from the layout.
#[test]
fn fr79_nama_lama_tetap_alamat() {
    let d = start("alias");
    let mut ui = Cli::ui(&d);
    let g = env!("CARGO_BIN_EXE_gembala");
    let kirim = format!("sleep 2; '{g}' send terima-1 'halo' --queue; '{g}' wait terima-1 --pattern TIDAK-ADA --timeout 1; '{g}' status; echo SELESAI-79; sleep 30");
    profiles(&d, &mut ui, &(sh_profile("terima", "sleep 30") + &sh_profile("kirim", &kirim)), "SELESAI-79");
    let t = ui.call("pane.create", json!({"profile": "terima", "workspace": "w"}))["result"]["pane"].as_u64().unwrap();
    let r = ui.call("pane.rename", json!({"pane": t, "name": "kantor-1"}))["result"].clone();
    assert_eq!(r["aliases"], json!(["terima-1"]), "{r}");
    let a = ui.call("pane.create", json!({"profile": "kirim", "workspace": "w"}))["result"]["pane"].as_u64().unwrap();
    let out = ui.attach_until(a, &["SELESAI-79"]).replace(['\r', '\n'], "");
    assert!(out.contains("\"to\":\"kantor-1\""), "{out}");
    assert!(out.contains("\"target\":\"kantor-1\""), "{out}");
    assert!(out.contains("\"aliases\":[\"terima-1\"]"), "{out}");
    // another pane takes that name = the alias is released
    let s = ui.call("pane.create", json!({}))["result"]["pane"].as_u64().unwrap();
    assert_eq!(ui.call("pane.rename", json!({"pane": s, "name": "terima-1"}))["result"]["aliases"], json!(["shell-1"]));
    assert_eq!(ui.call("pane.rename", json!({"pane": t, "name": "kantor-2"}))["result"]["aliases"], json!(["kantor-1"]));
    // replacement pane: the old name is reused if free; name and aliases from the layout (untrusted) are filtered, max 8
    let r = ui.call("pane.create", json!({"name": "lanjut-1", "aliases": ["Bukan Nama", "kantor-2"]}))["result"].clone();
    assert_eq!((&r["name"], &r["aliases"]), (&json!("lanjut-1"), &json!(["kantor-2"])), "{r}");
    // name still used by another pane = automatic name, that name becomes the newest alias
    let r = ui.call("pane.create", json!({"name": "kantor-2", "aliases": ["kantor-1"]}))["result"].clone();
    assert_eq!((&r["name"], &r["aliases"]), (&json!("shell-2"), &json!(["kantor-1", "kantor-2"])), "{r}");
    assert_eq!(ui.call("pane.create", json!({"name": "Bukan Nama"}))["result"]["name"], "shell-3");
    let many: Vec<String> = (0..10).map(|i| format!("lama-{i}")).collect();
    assert_eq!(ui.call("pane.create", json!({"aliases": many}))["result"]["aliases"].as_array().unwrap().len(), 8);
}

/// FR-56: agent exits = screen replaced by a summary block; the full output can still be opened while the pane lives.
#[test]
fn ringkas_output_saat_agent_keluar() {
    let d = start("ringkas");
    let cfg = d.dir.join("cfg");
    std::fs::create_dir_all(&cfg).unwrap();
    std::fs::set_permissions(&cfg, std::os::unix::fs::PermissionsExt::from_mode(0o700)).unwrap();
    std::fs::write(
        cfg.join("config.toml"),
        "[[profile]]\nid = \"palsu\"\ncommand = \"sh\"\nargs = [\"-c\", \"echo OUTPUT-AGENT-PANJANG; sleep 1; exit 3\"]\n",
    )
    .unwrap();
    let mut ui = Cli::ui(&d);
    let t0 = Instant::now();
    while !ui.call("config.get", json!({}))["result"]["values"]["profiles"].to_string().contains("OUTPUT-AGENT") {
        assert!(t0.elapsed() < Duration::from_secs(10), "config tidak terbaca: {}", ui.call("config.get", json!({}))["result"]["errors"]);
        std::thread::sleep(Duration::from_millis(100));
    }
    let pane = ui.call("pane.create", json!({"profile": "palsu"}))["result"]["pane"].as_u64().unwrap();
    ui.call("pane.attach", json!({"pane": pane}));
    let e = next_event(&mut ui, "pane.replace", Duration::from_secs(10));
    let text = String::from_utf8(written(&e["params"])).unwrap();
    assert!(text.contains("palsu-1") && text.contains("keluar 3"), "{text}");
    let mut ui2 = Cli::ui(&d);
    let snap = snapshot(&ui2.call("pane.attach", json!({"pane": pane})));
    let snap = String::from_utf8(B64.decode(snap).unwrap()).unwrap();
    assert!(snap.contains("palsu-1") && !snap.contains("OUTPUT-AGENT-PANJANG"), "{snap}");
    let full = ui.call("pane.agent_output", json!({"pane": pane}))["result"]["data"].as_str().unwrap().to_string();
    assert!(String::from_utf8_lossy(&B64.decode(full).unwrap()).contains("OUTPUT-AGENT-PANJANG"));
}

/// FR-56: an agent typed by hand in a shell pane is summarized too (command + how to resume), the shell prompt stays.
#[test]
fn ringkas_agent_manual() {
    let d = start("manual");
    let omp = d.dir.join("omp");
    // copy of the gembala binary named "omp" (agents are recognized by process name); macOS rejects a copied /bin/sleep
    std::fs::copy(env!("CARGO_BIN_EXE_gembala"), &omp).unwrap();
    let mut ui = Cli::ui(&d);
    // the shell prompt must show below the block; with the input editor (FR-59) the zsh prompt is empty on purpose
    ui.call("config.set", json!({"section": "ui", "key": "input_editor", "value": false}));
    let pane = ui.call("pane.create", json!({}))["result"]["pane"].as_u64().unwrap();
    ui.call("pane.attach", json!({"pane": pane}));
    std::thread::sleep(Duration::from_secs(1));
    ui.call("pane.write", json!({"pane": pane, "data": B64.encode("echo RIWAYAT-$((40+2))\r")}));
    std::thread::sleep(Duration::from_millis(500));
    // an agent that clears the screen and scrollback at start (like Claude Code): earlier history stays
    ui.call("pane.write", json!({"pane": pane, "data": B64.encode(format!("printf '\\033[2J\\033[3J\\033[H'; '{}' watch\r", omp.display()))}));
    std::thread::sleep(Duration::from_secs(3));
    ui.call("pane.write", json!({"pane": pane, "data": B64.encode("\x03")}));
    let e = next_event(&mut ui, "pane.replace", Duration::from_secs(15));
    if e.is_null() {
        let snap = snapshot(&Cli::ui(&d).call("pane.attach", json!({"pane": pane})));
        panic!("tanpa pane.replace; layar: {}", String::from_utf8_lossy(&B64.decode(snap).unwrap()));
    }
    let text = String::from_utf8(written(&e["params"])).unwrap();
    assert!(text.contains("omp watch") && text.contains("omp --continue"), "{text}");
    assert_eq!(e["params"]["resume"], "omp --continue"); // the Resume button in the UI
    // like Warp: commands before the agent stay above the block; the agent's command line isn't doubled
    assert!(text.contains("RIWAYAT-42") && text.find("RIWAYAT-42") < text.find("omp watch"), "{text}");
    assert_eq!(text.matches("watch").count(), 1, "{text}");
    std::thread::sleep(Duration::from_millis(500));
    let snap = snapshot(&Cli::ui(&d).call("pane.attach", json!({"pane": pane})));
    let snap = String::from_utf8_lossy(&B64.decode(snap).unwrap()).into_owned();
    // the shell prompt shows below the block, with bracketed paste still on
    let after = snap.split("--continue").nth(1).unwrap_or_default();
    assert!(after.contains('%') || after.contains('$'), "prompt shell harus tampil di bawah blok: {snap}");
    assert!(snap.contains("\x1b[?2004h"), "bracketed paste prompt hilang: {snap}");
}

/// FR-62: command blocks saved without output, then shown in a new pane that carries the old pane's history key;
/// the key comes back once that pane is gone, and `{boot, pane}` from an old layout still loads.
#[test]
fn riwayat_blok_tersimpan_tanpa_output() {
    use std::os::unix::fs::PermissionsExt;
    let d = start("riwayat");
    let mut ui = Cli::ui(&d);
    let r = ui.call("pane.create", json!({}))["result"].clone();
    let (p, hist) = (r["pane"].as_u64().unwrap(), r["hist"].as_str().unwrap().to_string());
    assert!(hist.len() == 16 && hist.bytes().all(|c| c.is_ascii_hexdigit()), "{r}");
    ui.call("pane.attach", json!({"pane": p}));
    std::thread::sleep(Duration::from_secs(1));
    ui.call("pane.write", json!({"pane": p, "data": B64.encode("echo RIWAYAT-$((6*7))\r")}));
    let file = d.dir.join(format!("cfg/history/{hist}.jsonl"));
    let t0 = Instant::now();
    while !std::fs::read_to_string(&file).unwrap_or_default().contains("RIWAYAT") {
        assert!(t0.elapsed() < Duration::from_secs(10), "blok tidak tercatat di {}", file.display());
        std::thread::sleep(Duration::from_millis(100));
    }
    let isi = std::fs::read_to_string(&file).unwrap();
    assert!(isi.contains("echo RIWAYAT-$((6*7))") && !isi.contains("RIWAYAT-42"), "output tidak boleh tersimpan: {isi}");
    assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
    let snap = |ui: &mut Cli, q: u64| {
        let s = snapshot(&ui.call("pane.attach", json!({"pane": q})));
        String::from_utf8_lossy(&B64.decode(s).unwrap()).into_owned()
    };
    // the key stays with the live pane: a second pane from it gets its own key, the blocks copied in
    let r = ui.call("pane.create", json!({"history": hist}))["result"].clone();
    assert_ne!(r["hist"], json!(hist));
    let layar = snap(&mut Cli::ui(&d), r["pane"].as_u64().unwrap());
    assert!(layar.contains("echo RIWAYAT-$((6*7))") && layar.contains("Sesi sebelumnya"), "{layar}");
    // the pane is gone (rerun, daemon restart): its replacement takes the same key and file
    ui.call("pane.close", json!({"pane": p}));
    let t0 = Instant::now();
    while ui.call("pane.list", json!({}))["result"].as_array().unwrap().contains(&json!(p)) {
        assert!(t0.elapsed() < Duration::from_secs(5), "pane {p} tidak tertutup");
        std::thread::sleep(Duration::from_millis(100));
    }
    let r = ui.call("pane.create", json!({"history": hist}))["result"].clone();
    assert_eq!(r["hist"], json!(hist));
    let layar = snap(&mut Cli::ui(&d), r["pane"].as_u64().unwrap());
    assert!(layar.contains("echo RIWAYAT-$((6*7))") && layar.contains("Sesi sebelumnya"), "{layar}");
    // a layout saved before keys points at `<boot>-<pane>`
    let old = "{\"t\":1,\"cwd\":\"~\",\"cmd\":\"echo LAYOUT-LAMA\",\"code\":0,\"secs\":0}\n";
    std::fs::write(d.dir.join("cfg/history/0123456789abcdef-7.jsonl"), old).unwrap();
    let q = ui.call("pane.create", json!({"history": {"boot": "0123456789abcdef", "pane": 7}}))["result"]["pane"].as_u64().unwrap();
    assert!(snap(&mut Cli::ui(&d), q).contains("echo LAYOUT-LAMA"));
    for bad in [json!({"boot": "../../../../etc", "pane": p}), json!("../../../../etc/x")] {
        let r = ui.call("pane.create", json!({"history": bad}))["result"]["pane"].as_u64().unwrap();
        assert!(!snap(&mut Cli::ui(&d), r).contains("Sesi sebelumnya"));
    }
}

/// FR-62: SIGTERM (kill, logout, laptop restart) saves the screen log before the daemon exits, not only every 15 seconds.
#[test]
fn sigterm_menyimpan_log_layar() {
    let mut d = start("sigterm");
    let mut ui = Cli::ui(&d);
    let r = ui.call("pane.create", json!({}))["result"].clone();
    let (p, hist) = (r["pane"].as_u64().unwrap(), r["hist"].as_str().unwrap().to_string());
    std::thread::sleep(Duration::from_secs(1));
    ui.call("pane.write", json!({"pane": p, "data": B64.encode("echo LOG-$((6*7))\r")}));
    ui.attach_until(p, &["LOG-42"]);
    assert_eq!(unsafe { libc::kill(d.child.id() as i32, libc::SIGTERM) }, 0);
    assert!(exited_within(&mut d, Duration::from_secs(5)), "daemon tidak keluar setelah SIGTERM");
    let log = std::fs::read_to_string(d.dir.join(format!("cfg/history/{hist}.log"))).unwrap_or_default();
    assert!(log.contains("LOG-42"), "log tidak tersimpan: {log:?}");
}

/// A repo is never called "not a repo" because of something else: a program the shell's startup files run in another folder,
/// a background job started elsewhere, or a git that doesn't answer in time.
#[test]
fn a_repo_stays_a_repo() {
    use std::os::unix::fs::PermissionsExt;
    let base = std::env::temp_dir().join(format!("gbl-{}-repo-home", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let (bin, repo, slow) = (base.join("bin"), base.join("repo"), base.join("slow"));
    std::fs::create_dir_all(&bin).unwrap();
    std::fs::create_dir_all(&repo).unwrap();
    for f in [".zprofile", ".bash_profile"] {
        std::fs::write(base.join(f), "/bin/sh -c 'cd /; sleep 3; :'\n").unwrap();
    }
    let real = std::process::Command::new("sh").args(["-c", "command -v git"]).output().unwrap();
    std::fs::write(bin.join("git"), format!("#!/bin/sh\n[ -e '{}' ] && exec sleep 5\nexec {} \"$@\"\n", slow.display(), String::from_utf8_lossy(&real.stdout).trim())).unwrap();
    std::fs::set_permissions(bin.join("git"), std::fs::Permissions::from_mode(0o755)).unwrap();
    assert!(std::process::Command::new("git").args(["init", "-q"]).current_dir(&repo).status().unwrap().success());
    std::fs::write(repo.join("a.txt"), "a\n").unwrap();

    let path = PathBuf::from(format!("{}:{}", bin.display(), std::env::var("PATH").unwrap_or_default()));
    let d = start_env("repo", 3600, &[("PATH", &path), ("HOME", &base)]);
    let mut ui = Cli::ui(&d);
    let pane = ui.call("pane.create", json!({"cwd": repo.display().to_string()}))["result"]["pane"].as_u64().unwrap();
    let t0 = Instant::now();
    while t0.elapsed() < Duration::from_secs(2) {
        let r = ui.call("git.file_preview", json!({"pane": pane, "paths": ["a.txt"]}));
        assert_eq!(r["result"]["files"][0]["kind"], "new", "{r}");
    }
    // the job stays behind in `/`, the shell goes back to the repo
    ui.call("pane.write", json!({"pane": pane, "data": B64.encode(format!("cd /; sleep 30 & cd '{}'; echo SIAP-$((6*7))\r", repo.display()))}));
    ui.attach_until(pane, &["SIAP-42"]);
    wait_until("the prompt", || ui.call("pane.info", json!({"pane": pane}))["result"]["cwd"].as_str().is_some_and(|c| c.ends_with("/repo")));
    let r = ui.call("git.file_preview", json!({"pane": pane, "paths": ["a.txt"]}));
    assert_eq!(r["result"]["files"][0]["kind"], "new", "{r}");

    std::fs::write(&slow, "").unwrap();
    let r = ui.call("git.file_preview", json!({"pane": pane, "paths": ["a.txt"]}));
    assert_eq!(r["error"]["code"], "git_failed", "{r}");
    assert_eq!(ui.call("git.diff", json!({"pane": pane}))["result"], json!({"repo": false, "reason": "git_failed"}));
    let _ = std::fs::remove_dir_all(&base);
}

/// FR-58: shell panes emit OSC 133 block markers (C + base64 command, D + exit code); the user's ZDOTDIR comes back
/// (zsh; bash has no ZDOTDIR, the hook files are read through `--rcfile`/`BASH_ENV` instead).
#[test]
fn penanda_blok_shell() {
    let d = start("blok");
    let mut ui = Cli::ui(&d);
    let p = ui.call("pane.create", json!({}))["result"]["pane"].as_u64().unwrap();
    ui.call("pane.attach", json!({"pane": p})); // markers only exist in the stream, the grid snapshot doesn't hold them
    std::thread::sleep(Duration::from_secs(1));
    ui.call("pane.write", json!({"pane": p, "data": B64.encode("(exit 3)\r")}));
    std::thread::sleep(Duration::from_millis(300));
    ui.call("pane.write", json!({"pane": p, "data": B64.encode("echo ZD-${ZDOTDIR:-kosong}-$((1+1))\r")}));
    let zd = std::env::var("ZDOTDIR").ok().filter(|z| Some(z) != std::env::var("HOME").ok().as_ref()).unwrap_or("kosong".into());
    let out = ui.attach_until(p, &[&format!("ZD-{zd}-2")]);
    assert!(out.contains(&format!("\x1b]133;C;{}\x07", B64.encode("(exit 3)"))), "{out:?}");
    assert!(out.contains("\x1b]133;D;3\x07"), "{out:?}");
    // FR-59: zsh hides the prompt and zle writes the command line in bold (block head); bash's readline can't style it
    if std::env::var("SHELL").is_ok_and(|s| s.ends_with("/zsh")) {
        assert!(out.contains("\x1b[1m"), "perintah tidak tebal: {out:?}");
    }
    // FR-59: the next attach knows the shell is at the prompt (the snapshot holds no markers)
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(Cli::ui(&d).call("pane.attach", json!({"pane": p}))["result"]["prompt"], true);
}

/// SEC-40: a marker without the pane's nonce (what `cat` of a hostile file prints) never reaches the stream; the shell's own
/// markers (with the nonce from `GEMBALA_MARK`) still do.
#[test]
fn penanda_tanpa_nonce_dibuang() {
    let d = start("nonce");
    let mut ui = Cli::ui(&d);
    let p = ui.call("pane.create", json!({}))["result"]["pane"].as_u64().unwrap();
    ui.call("pane.attach", json!({"pane": p}));
    std::thread::sleep(Duration::from_secs(3)); // zsh is at its prompt (a slow runner needs more than 1 s)
    let cmd = r"printf '\033]133;D;9\007\033]133;C;ZXZpbA==\007\033]777;gembala;agent-exit;5\007\033]133;wrong;D;8\007'; echo FORGE-$((1+1))";
    ui.call("pane.write", json!({"pane": p, "data": B64.encode(format!("{cmd}\r"))}));
    let out = ui.attach_until(p, &["FORGE-2", "\x1b]133;D;0\x07"]);
    for forged in ["\x1b]133;D;9", "\x1b]133;C;ZXZpbA==", "\x1b]777;gembala;", "\x1b]133;wrong", "\x1b]133;D;8"] {
        assert!(!out.contains(forged), "{forged:?} lolos: {out:?}");
    }
    assert!(out.contains('␛'), "{out:?}");
    assert!(out.contains("\x1b]133;D;0\x07"), "penanda asli hilang: {out:?}");
}

/// FR-9: the `gembala` command can be called without a full path from a pane (login shell).
#[test]
fn gembala_ada_di_path_pane() {
    let d = start("path");
    let mut ui = Cli::ui(&d);
    let p = ui.call("pane.create", json!({}))["result"]["pane"].as_u64().unwrap();
    std::thread::sleep(Duration::from_secs(1));
    // the marker is computed by the shell: the typed echo (`SELESAI-$((1+1))`) doesn't match, only the command output
    ui.call("pane.write", json!({"pane": p, "data": B64.encode("command -v gembala; echo SELESAI-$((1+1))\r")}));
    let out = ui.attach_until(p, &["SELESAI-2"]);
    assert!(out.contains(env!("CARGO_BIN_EXE_gembala")), "{out}");
}

/// FR-98 / SEC-20: an agent typed in a shell pane goes through its wrapper and `gembala jail --`, so it starts with
/// no_new_privs (the domain that keeps it off the abstract UI socket on a Landlock kernel).
#[cfg(target_os = "linux")]
#[test]
fn wrapper_agent_lewat_jail() {
    use std::os::unix::fs::PermissionsExt;
    let shell = std::env::var("SHELL").unwrap_or_default();
    if !(shell.ends_with("/zsh") || shell.ends_with("/bash")) {
        eprintln!("lewati: butuh pane zsh/bash, SHELL={shell:?}");
        return;
    }
    let bin = std::env::temp_dir().join(format!("gbl-{}-jailwrap-bin", std::process::id()));
    let _ = std::fs::remove_dir_all(&bin);
    std::fs::create_dir_all(&bin).unwrap();
    std::fs::write(bin.join("claude"), "#!/bin/sh\necho \"NNP=$(sed -n 's/^NoNewPrivs:[[:space:]]*//p' /proc/self/status)\"\necho \"ARGS=$*\"\n").unwrap();
    std::fs::set_permissions(bin.join("claude"), std::fs::Permissions::from_mode(0o755)).unwrap();
    let path = PathBuf::from(format!("{}:{}", bin.display(), std::env::var("PATH").unwrap_or_default()));
    let d = start_env("jailwrap", 3600, &[("PATH", &path)]);
    let mut ui = Cli::ui(&d);
    let p = ui.call("pane.create", json!({}))["result"]["pane"].as_u64().unwrap();
    ui.call("pane.attach", json!({"pane": p}));
    std::thread::sleep(Duration::from_secs(1));
    ui.call("pane.write", json!({"pane": p, "data": B64.encode("claude\r")}));
    let out = ui.attach_until(p, &["ARGS="]);
    assert!(out.contains("ARGS=") && out.contains("--append-system-prompt"), "wrapper agent tidak jalan: {out}");
    assert!(out.contains("NNP=1"), "agent tidak lewat jail: {out}");
    let _ = std::fs::remove_dir_all(&bin);
}

/// An agent typed by hand in a shell pane is visible to other agents through `status` (the agent-to-agent path).
#[test]
fn agent_manual_terlihat_di_status() {
    let d = start("manualst");
    let omp = d.dir.join("omp");
    std::fs::copy(env!("CARGO_BIN_EXE_gembala"), &omp).unwrap();
    let g = env!("CARGO_BIN_EXE_gembala");
    let mut ui = Cli::ui(&d);
    let b = ui.call("pane.create", json!({"workspace": "w"}))["result"]["pane"].as_u64().unwrap();
    std::thread::sleep(Duration::from_secs(1));
    ui.call("pane.write", json!({"pane": b, "data": B64.encode(format!("'{}' watch\r", omp.display()))}));
    std::thread::sleep(Duration::from_secs(3)); // screen_watch recognizes manual agents every 1 second
    let a = ui.call("pane.create", json!({"workspace": "w"}))["result"]["pane"].as_u64().unwrap();
    std::thread::sleep(Duration::from_secs(1));
    // the marker is computed by the shell: the typed echo doesn't match, only after `status` finishes
    ui.call("pane.write", json!({"pane": a, "data": B64.encode(format!("'{g}' status; echo SELESAI-$((40+2))\r"))}));
    let out = ui.attach_until(a, &["SELESAI-42"]);
    assert!(out.contains("\"agent\":\"omp\""), "{out}");
}

/// FR-4: Claude typed in a shell pane that sends hooks = status from hooks only; screen output (status line redraws)
/// doesn't make it go working then done over and over ("done" notifications piling up).
#[test]
fn agent_manual_berhook_tidak_dibaca_dari_layar() {
    let d = start("manualhook");
    let claude = d.dir.join("claude");
    std::fs::copy(env!("CARGO_BIN_EXE_gembala"), &claude).unwrap();
    let g = env!("CARGO_BIN_EXE_gembala");
    let mut ui = Cli::ui(&d);
    let pane = ui.call("pane.create", json!({}))["result"]["pane"].as_u64().unwrap();
    std::thread::sleep(Duration::from_secs(1));
    // periodic output on screen while `claude` is in front, like a status line being redrawn
    let cmd = format!("'{g}' hook claude start </dev/null; (while :; do echo tik; sleep 2; done) & '{}' watch\r", claude.display());
    ui.call("pane.write", json!({"pane": pane, "data": B64.encode(cmd)}));
    let e = next_event(&mut ui, "pane.status", Duration::from_secs(8));
    assert_eq!(e["params"]["pane"], pane);
    assert_eq!(e["params"]["status"], "idle");
    assert_eq!(e["params"]["shell"], false);
    assert_eq!(e["params"]["reason"], "");
    assert!(e["params"]["status_at"].is_number(), "{e}");
    assert!(e["params"]["last"].is_null(), "{e}");
    let t0 = Instant::now();
    while t0.elapsed() < Duration::from_secs(6) {
        assert_eq!(ui.call("pane.info", json!({"pane": pane}))["result"]["status"], "idle", "status berubah karena output layar");
        std::thread::sleep(Duration::from_millis(300));
    }
}

/// FR-40: a pane waiting for a password (canonical + echo off) is detected; a normal process isn't.
#[test]
fn deteksi_menunggu_password() {
    let d = start("pass");
    let mut ui = Cli::ui(&d);
    let pane = ui.call("pane.create", json!({}))["result"]["pane"].as_u64().unwrap();
    let w = |ui: &mut Cli, s: &str| ui.call("pane.write", json!({"pane": pane, "data": B64.encode(s)}));
    w(&mut ui, "sleep 30\r");
    // a loaded runner can take >5 s to start the login shell; without the check the kill misses `sleep 30` and the next
    // line waits behind it
    let r = wait_name(&mut ui, pane, "sleep", Duration::from_secs(20));
    assert_eq!((&r["name"], &r["busy"], &r["password"]), (&json!("sleep"), &json!(true), &json!(false)), "{r}");
    ui.call("pane.kill", json!({"pane": pane}));
    let r = wait_info(&mut ui, pane, false, Duration::from_secs(10));
    assert_eq!(r["busy"], false, "{r}");
    w(&mut ui, "sh -c 'stty -echo; read x'\r");
    let t0 = Instant::now();
    loop {
        let info = ui.call("pane.info", json!({"pane": pane}))["result"].clone();
        if info["password"] == true {
            break;
        }
        if t0.elapsed() > Duration::from_secs(15) {
            let screen = B64.decode(snapshot(&ui.call("pane.attach", json!({"pane": pane})))).unwrap();
            panic!("prompt password tidak terdeteksi: {info}\n{}", String::from_utf8_lossy(&screen));
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// FR-4: a pane that prints one recorded agent screen and then sits there (140×45, the size the agents were recorded in);
/// `id` = the profile it runs, so the pane gets that agent's status source.
fn pane_with_screen(tag: &str, id: &str, fixture: &str) -> (Daemon, Cli, u64) {
    use std::os::unix::fs::PermissionsExt;
    let d = start(tag);
    let dlg = std::fs::read_to_string(format!("{}/tests/dialogs/{fixture}.txt", env!("CARGO_MANIFEST_DIR"))).unwrap();
    let shown = d.dir.join("dialog.txt");
    std::fs::write(&shown, dlg).unwrap();
    // hook flags land before a profile's own args, so the stand-in is a script that ignores them
    let run = d.dir.join("run.sh");
    std::fs::write(&run, format!("#!/bin/sh\ncat {}; sleep 30\n", shown.display())).unwrap();
    std::fs::set_permissions(&run, std::fs::Permissions::from_mode(0o755)).unwrap();
    let prof = format!("[[profile]]\nid = \"{id}\"\ncommand = {}\n", json!(run.to_string_lossy()));
    let mut ui = Cli::ui(&d);
    profiles(&d, &mut ui, &prof, "run.sh");
    let pane = ui.call("pane.create", json!({"profile": id, "rows": 45, "cols": 140}))["result"]["pane"].as_u64().unwrap();
    (d, ui, pane)
}

fn wait_blocked(ui: &mut Cli, pane: u64, what: &str) {
    let t0 = Instant::now();
    while ui.call("pane.info", json!({"pane": pane}))["result"]["status"] != "blocked" {
        assert!(t0.elapsed() < Duration::from_secs(10), "{what} tidak terbaca dari layar");
        std::thread::sleep(Duration::from_millis(200));
    }
}

/// FR-4, FR-80: a Codex pane showing its real permission dialog reads as blocked from the screen, so the app's "Butuh lu"
/// strip and the Telegram card can name it (11 Nov: Codex asked on screen and nothing came).
#[test]
fn status_blocked_dari_dialog_codex() {
    let (_d, mut ui, pane) = pane_with_screen("codex-dialog", "codex", "codex-0.167.0-net-y");
    wait_blocked(&mut ui, pane, "dialog izin Codex");
}

/// 12 Nov 2026: Command Code's own permission prompt read as working, then done — no card, no buttons. The pane now reads
/// as blocked from that screen and `pane.dialogs` offers only the two grant answers (No opens a feedback box: Mac only).
#[test]
fn status_blocked_dari_dialog_commandcode() {
    let (_d, mut ui, pane) = pane_with_screen("cc-dialog", "commandcode", "commandcode-2.1.311-bash.dialog");
    wait_blocked(&mut ui, pane, "dialog izin Command Code");
    let d = ui.call("pane.dialogs", json!({"panes": [pane], "lang": "en"}))["result"]["panes"][pane.to_string()].clone();
    assert_eq!(d["waiting"], true, "{d}");
    let keys: Vec<&str> = d["options"].as_array().unwrap().iter().map(|o| o["key"].as_str().unwrap()).collect();
    assert_eq!(keys, ["1", "2"], "{d}");
    assert!(d["ask"].as_str().unwrap().contains("Command Code needs to execute"), "{d}");
}

/// FR-99 P2: the permission bar reads the same dialog as the bot (`pane.dialogs`), and both of its answers only write while
/// the pane is still `blocked` (`pane.answer`): a button sends the same bytes as the bot's, a typed answer lands in the pane.
#[test]
fn fr99_bar_izin_dan_jawaban() {
    let (_d, mut ui, pane) = pane_with_screen("p2-bar", "codex", "codex-0.167.0-net-y");
    wait_blocked(&mut ui, pane, "dialog izin Codex");
    let key = pane.to_string();
    let resp = ui.call("pane.dialogs", json!({"panes": [pane], "lang": "id"}));
    let r = resp["result"]["panes"][key.as_str()].clone();
    assert_eq!(r["waiting"], true, "{resp}");
    assert_eq!(r["password"], false);
    assert_eq!(r["ask"], "curl -sI https://example.com -o head.txt");
    assert!(r["why"].as_str().unwrap().starts_with("Allow this exact curl command"), "{r}");
    let opts = r["options"].as_array().unwrap();
    assert_eq!(opts.len(), 3, "{r}");
    assert_eq!((opts[0]["key"].as_str(), opts[0]["label"].as_str()), (Some("1"), Some("1. Izinkan")));
    assert_eq!((opts[1]["label"].as_str(), opts[2]["label"].as_str()), (Some("2. Izinkan terus"), Some("Tolak")));
    let en = ui.call("pane.dialogs", json!({"panes": [pane], "lang": "en"}));
    let en_opts = en["result"]["panes"][key.as_str()]["options"].as_array().unwrap();
    assert_eq!((en_opts[0]["label"].as_str(), en_opts[1]["label"].as_str(), en_opts[2]["label"].as_str()),
        (Some("1. Allow"), Some("2. Allow always"), Some("Deny")));
    // SEC-28: an answer for another dialog generation writes nothing (the bar was rendered before a new question)
    assert_eq!(ui.call("pane.answer", json!({"pane": pane, "key": "1", "seq": 987654}))["result"]["reason"], "changed");
    assert_eq!(ui.call("pane.dialogs", json!({"panes": [pane], "lang": "id"}))["result"]["panes"][key.as_str()]["waiting"], true);
    // a button = the same shortcut the bot sends (`codex_key` read the dialog); the pane echoes it
    assert_eq!(ui.call("pane.answer", json!({"pane": pane, "key": "1", "seq": r["seq"]}))["result"]["sent"], true);
    // typed answers use the same blocked+sequence guard as buttons
    let (_d2, mut ui2, pane2) = pane_with_screen("p2-text", "codex", "codex-0.167.0-net-y");
    wait_blocked(&mut ui2, pane2, "dialog izin Codex");
    let seq2 = ui2.call("pane.dialogs", json!({"panes": [pane2], "lang": "id"}))["result"]["panes"][pane2.to_string().as_str()]["seq"].clone();
    assert_eq!(ui2.call("pane.answer", json!({"pane": pane2, "text": "HALO-99", "seq": seq2}))["result"]["sent"], true);
    let out = ui2.attach_until(pane2, &["HALO-99"]);
    assert!(out.contains("HALO-99"), "{out}");
    // a pane that isn't blocked answers nothing (the bar is gone by then); no key or text is written
    let d = start("p2-gone");
    let mut idle = Cli::ui(&d);
    let shell = idle.call("pane.create", json!({}))["result"]["pane"].as_u64().unwrap();
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(idle.call("pane.answer", json!({"pane": shell, "key": "1", "seq": 0}))["result"]["reason"], "shell");
    assert_eq!(idle.call("pane.answer", json!({"pane": shell, "text": "x", "seq": 0}))["result"]["reason"], "shell");
    assert_eq!(idle.call("pane.dialogs", json!({"panes": [shell]}))["result"]["panes"][shell.to_string().as_str()]["waiting"], false);
    // A password prompt inside an agent pane also rejects both answer forms before checking the dialog generation.
    use std::os::unix::fs::PermissionsExt;
    let d = start("p2-password");
    let run = d.dir.join("password.sh");
    std::fs::write(&run, "#!/bin/sh\nstty -echo\nprintf 'Password: '\nread x\n").unwrap();
    std::fs::set_permissions(&run, std::fs::Permissions::from_mode(0o755)).unwrap();
    let mut password_ui = Cli::ui(&d);
    profiles(&d, &mut password_ui, &format!("[[profile]]\nid = \"codex\"\ncommand = {}\n", json!(run.to_string_lossy())), "password.sh");
    let password_pane = password_ui.call("pane.create", json!({"profile": "codex"}))["result"]["pane"].as_u64().unwrap();
    let started = Instant::now();
    while password_ui.call("pane.info", json!({"pane": password_pane}))["result"]["password"] != true {
        assert!(started.elapsed() < Duration::from_secs(5), "password prompt not detected");
        std::thread::sleep(Duration::from_millis(100));
    }
    assert_eq!(password_ui.call("pane.answer", json!({"pane": password_pane, "key": "1", "seq": 0}))["result"]["reason"], "password");
    assert_eq!(password_ui.call("pane.answer", json!({"pane": password_pane, "text": "secret", "seq": 0}))["result"]["reason"], "password");
    // no pane at all: the UI gets an empty map, never an error that breaks the strip
    assert_eq!(idle.call("pane.dialogs", json!({"panes": [9999]}))["result"]["panes"], json!({}));
}

/// FR-4: Claude's WebFetch dialog ("Do you want to allow …") is a permission dialog too, not a finished turn (11 Nov it
/// read as working, then done, and no card came).
#[test]
fn status_blocked_dari_dialog_claude_fetch() {
    let (_d, mut ui, pane) = pane_with_screen("claude-dialog", "tanya", "claude-2.1.311-fetch-esc");
    wait_blocked(&mut ui, pane, "dialog izin Claude");
}

/// FR-4 fallback: agents without hooks (custom profile) are read from the screen.
#[test]
fn status_dari_pola_layar() {
    let d = start("screen");
    let cfg = d.dir.join("cfg");
    std::fs::create_dir_all(&cfg).unwrap();
    std::fs::set_permissions(&cfg, std::os::unix::fs::PermissionsExt::from_mode(0o700)).unwrap();
    std::fs::write(cfg.join("config.toml"), "[[profile]]\nid = \"tanya\"\ncommand = \"sh\"\nargs = [\"-c\", \"sleep 2; printf 'Hapus folder build? (y/n) '; sleep 30\"]\n").unwrap();
    let mut ui = Cli::ui(&d);
    let t0 = Instant::now();
    while !ui.call("config.get", json!({}))["result"]["values"]["profiles"].to_string().contains("tanya") {
        assert!(t0.elapsed() < Duration::from_secs(10), "config tidak terbaca: {}", ui.call("config.get", json!({}))["result"]["errors"]);
        std::thread::sleep(Duration::from_millis(100));
    }
    let pane = ui.call("pane.create", json!({"profile": "tanya"}))["result"]["pane"].as_u64().unwrap();
    let t0 = Instant::now();
    while ui.call("pane.info", json!({"pane": pane}))["result"]["status"] != "blocked" {
        assert!(t0.elapsed() < Duration::from_secs(10), "status blocked tidak terdeteksi dari layar");
        std::thread::sleep(Duration::from_millis(200));
    }
}

// ---------- Fase 2 ----------

/// Write a test profile config and wait for the daemon to read it.
fn profiles(d: &Daemon, ui: &mut Cli, toml: &str, wait_for: &str) {
    let cfg = d.dir.join("cfg");
    std::fs::create_dir_all(&cfg).unwrap();
    std::fs::set_permissions(&cfg, std::os::unix::fs::PermissionsExt::from_mode(0o700)).unwrap();
    std::fs::write(cfg.join("config.toml"), toml).unwrap();
    let t0 = Instant::now();
    while !ui.call("config.get", json!({}))["result"]["values"]["profiles"].to_string().contains(wait_for) {
        assert!(t0.elapsed() < Duration::from_secs(10), "config tidak terbaca: {}", ui.call("config.get", json!({}))["result"]["errors"]);
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn sh_profile(id: &str, script: &str) -> String {
    format!("[[profile]]\nid = \"{id}\"\ncommand = \"sh\"\nargs = [\"-c\", {}]\n", json!(script))
}

/// FR-70: an agent without hooks (Codex: its status is read from the screen) has restore points too.
#[test]
fn fr70_a_turn_read_from_the_screen_is_kept() {
    let d = start("fr70layar");
    let mut ui = Cli::ui(&d);
    let repo = d.dir.join("repo");
    std::fs::create_dir_all(&repo).unwrap();
    for a in [&["init", "-q"][..], &["-c", "user.name=t", "-c", "user.email=t@t", "commit", "-q", "--allow-empty", "-m", "i"]] {
        assert!(std::process::Command::new("git").args(a).current_dir(&repo).status().unwrap().success());
    }
    let fake = d.dir.join("codex.sh");
    script(&fake, &format!("#!/bin/sh\ncd '{}'\nsleep 3.5\nfor i in 1 2 3 4 5 6 7 8 9 10 11 12; do echo \"• Working (${{i}}s • esc to interrupt)\"; sleep 0.5; [ $i = 8 ] && echo x > baru.txt; done\nclear; echo selesai; sleep 60\n", repo.display()));
    profiles(&d, &mut ui, &format!("[[profile]]\nid = \"codex\"\ncommand = {}\n", json!(fake)), "codex.sh");
    let pane = ui.call("pane.create", json!({"profile": "codex", "workspace": "w"}))["result"]["pane"].as_u64().unwrap();
    let t0 = Instant::now();
    loop {
        let r = ui.call("git.turns", json!({"pane": pane}))["result"].clone();
        if r[0]["files"] == 1 {
            break;
        }
        assert!(t0.elapsed() < Duration::from_secs(40), "turns: {r} {}", ui.call("pane.info", json!({"pane": pane})));
        std::thread::sleep(Duration::from_millis(200));
    }
}

/// FR-132 (criterion 35): finished turns wait in one queue with everything changed since the work began; a tick belongs to
/// the content, a commit takes only files of the row as they were shown, and the list outlives the daemon without the
/// agent's words.
#[test]
fn fr132_finished_work_waits_to_be_checked() {
    use std::os::unix::fs::PermissionsExt;
    let mut d = start("fr132");
    let mut ui = Cli::ui(&d);
    let exe = env!("CARGO_BIN_EXE_gembala");
    let repo = d.dir.join("repo");
    std::fs::create_dir_all(&repo).unwrap();
    let out = |a: &[&str]| String::from_utf8(Command::new("git").args(a).current_dir(&repo).output().unwrap().stdout).unwrap();
    out(&["init", "-q"]);
    out(&["config", "user.name", "t"]);
    out(&["config", "user.email", "t@t"]);
    for f in ["a.txt", "b.txt", "lain.txt"] {
        std::fs::write(repo.join(f), "satu\ndua\n").unwrap();
    }
    out(&["add", "."]);
    out(&["commit", "-qm", "i"]);
    std::fs::write(repo.join("lain.txt"), "punya user\n").unwrap(); // the user's own change, before any turn
    let fake = d.dir.join("claude.sh");
    script(&fake, &format!("#!/bin/sh\nfor x in satu dua; do mkdir '{r}'/$x.on 2>/dev/null && break; done\nn='{r}'/$x.next\ncd '{r}/repo'\nwhile :; do\nif [ -f $n ]; then mv $n $n.run; sh $n.run; rm $n.run; fi\nsleep 0.1\ndone\n", r = d.dir.display()));
    profiles(&d, &mut ui, &format!("[[profile]]\nid = \"claude\"\ncommand = {}\n", json!(fake)), "claude.sh");
    let mut panes = vec![];
    for n in ["satu", "dua"] {
        panes.push(ui.call("pane.create", json!({"profile": "claude", "workspace": "w"}))["result"]["pane"].as_u64().unwrap());
        let t0 = Instant::now();
        while !d.dir.join(format!("{n}.on")).exists() {
            assert!(t0.elapsed() < Duration::from_secs(20));
            std::thread::sleep(Duration::from_millis(50));
        }
    }
    let dir = d.dir.clone();
    // one turn: the snapshot before it is done once its ref exists, so the work can't slip in front of it
    let turn = |ui: &mut Cli, id: &str, pane: u64, work: &str, says: &str| {
        let turns = |ui: &mut Cli| ui.call("git.turns", json!({"pane": pane}))["result"].as_array().unwrap().len();
        let had = turns(ui);
        std::fs::write(dir.join(format!("{id}.json")), json!({"hook_event_name": "Stop", "last_assistant_message": says}).to_string()).unwrap();
        let tmp = dir.join(format!("{id}.tmp"));
        std::fs::write(&tmp, format!("echo '{{}}' | '{exe}' hook claude prompt\nsleep 1.5\n{work}\n'{exe}' hook claude stop < '{}'\n", dir.join(format!("{id}.json")).display())).unwrap();
        std::fs::rename(&tmp, dir.join(format!("{id}.next"))).unwrap();
        let t0 = Instant::now();
        while turns(ui) == had {
            assert!(t0.elapsed() < Duration::from_secs(30), "{id}: the turn didn't end");
            std::thread::sleep(Duration::from_millis(100));
        }
    };
    let list = |ui: &mut Cli| ui.call("review.list", json!({}))["result"]["items"].clone();
    let get = |ui: &mut Cli, id: &Value| ui.call("review.get", json!({"id": id}))["result"]["files"].clone();

    // an answer changes nothing: history only, and several in a row are one
    turn(&mut ui, "dua", panes[1], ":", "Jawaban saja");
    turn(&mut ui, "dua", panes[1], ":", "Jawaban lagi");
    let l = list(&mut ui);
    assert_eq!((l.as_array().unwrap().len(), &l[0]["answer"]), (1, &json!(true)), "{l}");
    assert!(l[0]["done"].is_u64(), "{l}");

    // two turns of one agent: one row, from before the first to after the second
    turn(&mut ui, "satu", panes[0], "echo tiga >> a.txt", "Langkah satu");
    turn(&mut ui, "satu", panes[0], "echo empat >> a.txt; echo baru > baru.txt", "Langkah dua selesai");
    let l = list(&mut ui);
    let row = l[1].clone();
    assert_eq!((l.as_array().unwrap().len(), &row["pane"], &row["files"], &row["add"], &row["del"]), (2, &json!(panes[0]), &json!(2), &json!(3), &json!(0)), "{l}");
    assert_eq!((&row["summary"], &row["done"], &row["alive"], &row["gone"]), (&json!("Langkah dua selesai"), &Value::Null, &json!(true), &json!(false)), "{l}");
    assert!(row.get("root").is_none() && row.get("before").is_none(), "{row}");
    let id = row["id"].clone();
    let f = get(&mut ui, &id);
    assert_eq!(f.as_array().unwrap().iter().map(|x| x["path"].as_str().unwrap()).collect::<Vec<_>>(), ["a.txt", "baru.txt"], "only its own files: {f}");
    assert!(f[0]["seen"] == false && f[0]["again"] == false && f[0]["dirty"] == true, "{f}");
    let diff = ui.call("review.get", json!({"id": id, "path": "a.txt"}))["result"]["diff"].as_str().unwrap().to_string();
    assert!(diff.contains("+tiga") && diff.contains("+empat"), "{diff}");
    assert_eq!(ui.call("review.get", json!({"id": id, "path": "lain.txt"}))["error"]["code"], "bad_params");

    // the tick follows the content
    let (ha, hb) = (f[0]["hash"].clone(), f[1]["hash"].clone());
    ui.call("review.seen", json!({"id": id, "path": "a.txt", "hash": ha}));
    assert_eq!(get(&mut ui, &id)[0]["seen"], true);
    std::fs::write(repo.join("a.txt"), "satu\ndua\ntiga\nempat\nlima\n").unwrap();
    let f = get(&mut ui, &id);
    assert!(f[0]["seen"] == false && f[0]["again"] == true && f[0]["add"] == 3, "{f}");
    assert_eq!(f[1]["again"], false, "{f}");

    // a commit of content the user wasn't shown, of a file outside the row, or without a message does nothing
    let commit = |ui: &mut Cli, files: Value, msg: &str| ui.call("review.commit", json!({"id": id, "message": msg, "files": files}));
    assert_eq!(commit(&mut ui, json!({"a.txt": ha, "baru.txt": hb}), "x")["error"]["code"], "review_changed");
    assert_eq!(commit(&mut ui, json!({"lain.txt": ""}), "x")["error"]["code"], "bad_params");
    let now = json!({"a.txt": f[0]["hash"], "baru.txt": hb});
    assert!(commit(&mut ui, now.clone(), " ").to_string().contains("empty_message"));
    assert_eq!(out(&["log", "--format=%s"]).trim(), "i");
    assert_eq!(list(&mut ui)[1]["done"], Value::Null, "a refused commit leaves the row");

    // on disk: private, and without the agent's words
    let file = d.dir.join("cfg/review.json");
    let text = std::fs::read_to_string(&file).unwrap();
    assert!(text.contains("baru.txt") && !text.contains("selesai") && !text.contains("Langkah"), "{text}");
    assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);

    // another daemon: the row, its files and its diff are still there; nothing can be sent to the pane
    let _ = d.child.kill();
    let _ = d.child.wait();
    let _ = std::fs::remove_file(d.dir.join("gembala.lock"));
    let fresh = spawn_in(d.dir.clone(), 3600, &[]);
    let old = std::mem::replace(&mut d, fresh);
    std::mem::forget(old); // its Drop would delete the shared folder
    let mut ui = Cli::ui(&d);
    std::thread::sleep(Duration::from_secs(2)); // the startup prune has run
    let l = list(&mut ui);
    assert!(l[1]["id"] == id && l[1]["alive"] == false && l[1]["gone"] == false && l[1]["summary"].is_null() && l[1]["name"] == row["name"], "{l}");
    assert_eq!(get(&mut ui, &id), f);
    assert!(ui.call("review.get", json!({"id": id, "path": "baru.txt"}))["result"]["diff"].as_str().unwrap().contains("+baru"));
    assert_eq!(ui.call("review.send", json!({"id": id, "body": "x", "n": 1}))["error"]["code"], "no_such_pane");

    // the commit holds the row's files and nothing else, and closes it
    let r = commit(&mut ui, now, "kerjaan agent");
    assert!(r["result"]["commit"].is_string(), "{r}");
    assert_eq!(out(&["show", "--name-only", "--format=%s"]).split_whitespace().collect::<Vec<_>>(), ["kerjaan", "agent", "a.txt", "baru.txt"]);
    assert!(out(&["status", "--porcelain"]).contains("lain.txt"));
    let l = list(&mut ui);
    assert!(l[1]["done"].is_u64() && l[1]["commit"] == r["result"]["commit"], "{l}");
    // checked: what the last turn left, not the folder now
    assert_eq!(get(&mut ui, &id)[0]["add"], 2);

    // HEAD moves during a turn: the agent's own commit is its work, what another branch brings is not
    out(&["checkout", "-q", "-b", "cabang"]);
    std::fs::write(repo.join("bawaan.txt"), "dari cabang\n").unwrap();
    std::fs::write(repo.join("b.txt"), "dari cabang\n").unwrap();
    out(&["add", "bawaan.txt", "b.txt"]);
    out(&["commit", "-qm", "cabang"]);
    out(&["checkout", "-q", "-"]);
    std::thread::sleep(Duration::from_millis(1100)); // the reflog counts in seconds
    let pane = ui.call("pane.create", json!({"profile": "claude", "workspace": "w"}))["result"]["pane"].as_u64().unwrap();
    std::thread::sleep(Duration::from_secs(4)); // past the start screen
    turn(&mut ui, "dua", pane, "echo x > sendiri.txt; git add sendiri.txt; git commit -qm sendiri", "");
    let row = list(&mut ui)[2].clone();
    assert!(row["files"] == 1 && row["moved"].is_null(), "{row}");
    assert_eq!(get(&mut ui, &row["id"])[0]["dirty"], false, "already committed by the agent, still to be checked");
    turn(&mut ui, "dua", pane, "git checkout -q cabang; echo y > milik.txt; echo z > ikut.txt; git add ikut.txt; git commit -qm ikut; echo ubah >> bawaan.txt", "");
    let row = list(&mut ui)[2].clone();
    assert_eq!(row["moved"], true, "{row}");
    let f = get(&mut ui, &row["id"]);
    assert_eq!(f.as_array().unwrap().iter().map(|x| x["path"].as_str().unwrap()).collect::<Vec<_>>(), ["bawaan.txt", "ikut.txt", "milik.txt"], "b.txt came with the branch: {f}");
}

/// FR-131 (criterion 34): two agents that changed the same file in one folder are told apart by line; other files, other
/// worktrees and paths outside the folder are not; an agent that doesn't report is only a guess, and only when nobody
/// else could have made the change.
#[test]
fn fr131_a_file_two_agents_change_is_named() {
    let d = start("fr131");
    let mut ui = Cli::ui(&d);
    let exe = env!("CARGO_BIN_EXE_gembala");
    let repo = d.dir.join("repo");
    std::fs::create_dir_all(&repo).unwrap();
    let git = |a: &[&str]| assert!(std::process::Command::new("git").args(a).current_dir(&repo).stdout(std::process::Stdio::null()).status().unwrap().success());
    let lines = |n: u32| (1..=n).map(|i| format!("baris {i}\n")).collect::<String>();
    git(&["init", "-q"]);
    for f in ["a.txt", "b.txt", "c.txt"] {
        std::fs::write(repo.join(f), lines(40)).unwrap();
    }
    std::fs::write(repo.join(".gitignore"), "build\n").unwrap();
    std::fs::write(d.dir.join("luar.txt"), lines(40)).unwrap();
    std::os::unix::fs::symlink(d.dir.join("luar.txt"), repo.join("link.txt")).unwrap();
    git(&["add", "a.txt", "b.txt", "c.txt", ".gitignore"]);
    git(&["-c", "user.name=t", "-c", "user.email=t@t", "commit", "-qm", "i"]);
    git(&["worktree", "add", "-q", "../wt"]);
    // each pane runs whatever the test puts in `<name>.next`, so the test decides the order; the Claude panes share one
    // profile (only a built-in id is a known agent) and take the names in turn
    let cfg = d.dir.join("cfg");
    let agent = |id: &str, names: &str, idle: &str| {
        let file = d.dir.join(format!("{id}.sh"));
        script(&file, &format!("#!/bin/sh\nfor x in {names}; do mkdir '{r}'/$x.on 2>/dev/null && break; done\nn='{r}'/$x.next\ncase $x in lain) cd '{r}/wt';; *) cd '{r}/repo';; esac\nwhile :; do\nif [ -f $n ]; then mv $n $n.run; sh $n.run; rm $n.run; fi\n{idle}\nsleep 0.2\ndone\n", r = d.dir.display()));
        format!("[[profile]]\nid = \"{id}\"\ncommand = {}\n", json!(file))
    };
    let toml = agent("claude", "satu dua lain", "") + &agent("codex", "tiga", "echo \"• Working (1s • esc to interrupt)\"");
    let run = |id: &str, script: String| {
        let (tmp, next) = (d.dir.join(format!("{id}.tmp")), d.dir.join(format!("{id}.next")));
        std::fs::write(&tmp, script).unwrap();
        std::fs::rename(&tmp, &next).unwrap();
        let t0 = Instant::now();
        while next.exists() || d.dir.join(format!("{id}.next.run")).exists() {
            assert!(t0.elapsed() < Duration::from_secs(20), "{id} is stuck");
            std::thread::sleep(Duration::from_millis(50));
        }
    };
    let hook = |id: &str, ev: &str, body: Value| {
        let f = d.dir.join(format!("{id}.json"));
        std::fs::write(&f, body.to_string()).unwrap();
        run(id, format!("'{exe}' hook claude {ev} < '{}'\n", f.display()));
    };
    // the agent's edit: `line` replaced by `new` lines
    let edit = |id: &str, path: &std::path::Path, line: usize, new: usize, pad: usize| {
        let old = std::fs::read_to_string(path).unwrap_or_default();
        let mut all: Vec<String> = old.lines().map(String::from).collect();
        all.splice(line - 1..line, (0..new).map(|i| format!("{id} {i}")));
        std::fs::write(path, all.join("\n") + "\n").unwrap();
        let patch: Vec<String> = std::iter::once("-x".to_string()).chain((0..new).map(|_| "+y".to_string())).collect();
        hook(id, "tool", json!({"hook_event_name": "PostToolUse", "tool_name": "Edit", "tool_use_id": "t", "tool_input": {"file_path": path, "new_string": "z".repeat(pad)},
            "tool_response": {"structuredPatch": [{"oldStart": line, "oldLines": 1, "newStart": line, "newLines": new, "lines": patch}]}}));
    };
    let shared = |ui: &mut Cli| ui.call("files.shared", json!({}))["result"]["roots"].clone();
    let until = |ui: &mut Cli, what: &str, secs: u64, ok: &dyn Fn(&Value) -> bool| {
        let t0 = Instant::now();
        loop {
            let r = shared(ui);
            if ok(&r) {
                return r;
            }
            assert!(t0.elapsed() < Duration::from_secs(secs), "{what}: {r}");
            std::thread::sleep(Duration::from_millis(100));
        }
    };
    std::fs::create_dir_all(&cfg).unwrap();
    profiles(&d, &mut ui, &toml, "codex.sh");
    let open = |ui: &mut Cli, profile: &str, name: &str| {
        let pane = ui.call("pane.create", json!({"profile": profile, "workspace": "w"}))["result"]["pane"].as_u64().unwrap();
        let t0 = Instant::now();
        while !d.dir.join(format!("{name}.on")).exists() {
            assert!(t0.elapsed() < Duration::from_secs(10), "{name} didn't start");
            std::thread::sleep(Duration::from_millis(50));
        }
        pane
    };
    let (one, two, _other) = (open(&mut ui, "claude", "satu"), open(&mut ui, "claude", "dua"), open(&mut ui, "claude", "lain"));
    for id in ["satu", "dua", "lain"] {
        hook(id, "prompt", json!({}));
    }

    // working at the same time on other files, in another worktree, or outside the folder is not shared
    edit("satu", &repo.join("a.txt"), 10, 3, 0);
    edit("dua", &repo.join("b.txt"), 10, 1, 0);
    edit("lain", &d.dir.join("wt/a.txt"), 10, 1, 0);
    for p in ["../repo/../luar.txt", "link.txt"] {
        edit("satu", &repo.join(p), 2, 1, 0);
        edit("dua", &repo.join(p), 2, 1, 0);
    }
    std::fs::create_dir_all(repo.join("build")).unwrap();
    edit("satu", &repo.join("b.txt"), 30, 1, 0);
    let r = until(&mut ui, "same file, other lines", 5, &|r| r[0]["files"].as_array().is_some_and(|f| f.len() == 1));
    assert_eq!((&r[0]["files"][0]["path"], &r[0]["files"][0]["overlap"]), (&json!("b.txt"), &json!([])), "{r}");

    // the second agent adds lines above, then touches the first one's: the numbers follow. 1 MB of input still arrives
    edit("dua", &repo.join("a.txt"), 1, 6, 1 << 20);
    edit("dua", &repo.join("a.txt"), 16, 1, 0);
    let r = until(&mut ui, "a.txt", 5, &|r| r[0]["files"][0]["overlap"] == json!([[16, 16]]));
    let who = &r[0]["files"][0]["who"];
    assert_eq!((&who[0]["pane"], &who[0]["ranges"], &who[0]["sure"]), (&json!(one), &json!([[15, 17]]), &json!(true)), "{who}");
    assert_eq!((&who[1]["pane"], &who[1]["ranges"]), (&json!(two), &json!([[1, 6], [16, 16]])), "{who}");
    let p = ui.call("files.shared", json!({"pane": one}))["result"].clone();
    assert!(p["files"][0]["diff"].as_str().unwrap().contains("+satu 0") && p["files"][0]["lines"] == 47, "{p}");

    // the user's message to both waits for the turn to end; without `queue` a busy agent still refuses
    let say = |ui: &mut Cli, queue: bool| ui.call("msg.send", json!({"to": two, "body": "Baca ulang a.txt", "queue": queue}));
    assert_eq!(say(&mut ui, false)["error"]["code"], "target_busy");
    assert_eq!(say(&mut ui, true)["result"]["result"], "queued");

    // muted until both turns end; the other file stays
    ui.call("files.mute", json!({"pane": two, "path": "a.txt"}));
    until(&mut ui, "muted", 2, &|r| r[0]["files"].as_array().is_some_and(|f| f.len() == 1 && f[0]["path"] == "b.txt"));
    // committed: equal to HEAD, no longer shared
    git(&["-c", "user.name=t", "-c", "user.email=t@t", "commit", "-qam", "b"]);
    until(&mut ui, "committed", 10, &|r| *r == json!([]));
    edit("satu", &repo.join("b.txt"), 5, 1, 0);
    edit("dua", &repo.join("b.txt"), 5, 1, 0);
    until(&mut ui, "again", 5, &|r| r[0]["files"][0]["overlap"] == json!([[5, 5]]));
    hook("dua", "stop", json!({}));
    until(&mut ui, "turn over", 5, &|r| *r == json!([]));

    // Codex reports nothing: its change is a guess, and has no name while Claude runs a shell command
    let three = open(&mut ui, "codex", "tiga");
    let t0 = Instant::now();
    while ui.call("pane.info", json!({"pane": three}))["result"]["status"] != "working" {
        assert!(t0.elapsed() < Duration::from_secs(15), "{}", ui.call("pane.info", json!({"pane": three})));
        std::thread::sleep(Duration::from_millis(200));
    }
    std::thread::sleep(Duration::from_secs(6)); // the first look only learns what was already changed
    let change = |f: &str, line: usize| {
        let mut all: Vec<String> = std::fs::read_to_string(repo.join(f)).unwrap().lines().map(String::from).collect();
        all[line - 1] = "tanpa nama".into();
        std::fs::write(repo.join(f), all.join("\n") + "\n").unwrap();
    };
    change("b.txt", 20);
    let r = until(&mut ui, "guess", 15, &|r| r[0]["files"][0]["path"] == "b.txt");
    let guess = r[0]["files"][0]["who"].as_array().unwrap().iter().find(|c| c["pane"] == three).unwrap().clone();
    assert_eq!((&guess["sure"], &guess["ranges"]), (&json!(false), &json!([[20, 20]])), "{r}");
    let shell = |ev: &str| json!({"hook_event_name": ev, "tool_name": "Bash", "tool_use_id": "b1", "tool_input": {"command": "sed"}});
    hook("satu", "tool", shell("PreToolUse"));
    edit("satu", &repo.join("c.txt"), 3, 1, 0);
    change("c.txt", 30);
    hook("satu", "tool", shell("PostToolUse"));
    std::thread::sleep(Duration::from_secs(12));
    let r = shared(&mut ui);
    assert!(!r.to_string().contains("c.txt"), "a shell command could have made it: {r}");
}

/// FR-4: a custom agent that sent a hook is judged by its hooks; a quiet screen must not turn its `working` into `done`.
/// One that never sent a hook still follows the screen.
#[test]
fn custom_with_hook_follows_hook_without_hook_follows_screen() {
    let d = start("customhook");
    let mut ui = Cli::ui(&d);
    let g = env!("CARGO_BIN_EXE_gembala");
    let hooked = format!("stty -echo; '{g}' token > '{}/h.token'; cat", d.dir.display());
    let config = sh_profile("hooked", &hooked) + &sh_profile("plain", "sleep 3.5; printf out; sleep 30");
    profiles(&d, &mut ui, &config, "plain");
    let h = ui.call("pane.create", json!({"profile":"hooked", "workspace":"w"}))["result"]["pane"].as_u64().unwrap();
    let p = ui.call("pane.create", json!({"profile":"plain", "workspace":"w"}))["result"]["pane"].as_u64().unwrap();
    let path = d.dir.join("h.token");
    let t0 = Instant::now();
    let token = loop {
        if let Ok(t) = std::fs::read_to_string(&path) && !t.trim().is_empty() { break t; }
        assert!(t0.elapsed() < Duration::from_secs(10), "token missing");
        std::thread::sleep(Duration::from_millis(20));
    };
    let mut c = Cli::connect(&d, "pane.sock");
    assert_eq!(c.call("hello", json!({"proto":1,"client":"cli","token":token.trim()}))["result"]["proto"], 1);
    assert!(c.call("hook", json!({"agent":"omp","status":"working"})).get("result").is_some());
    let status = |ui: &mut Cli, pane: u64| ui.call("pane.info", json!({"pane": pane}))["result"]["status"].clone();
    // past the 3 s startup window and the 1.5 s quiet limit, the screen stays silent
    for _ in 0..9 {
        std::thread::sleep(Duration::from_millis(500));
        assert_eq!(status(&mut ui, h), "working");
    }
    let t0 = Instant::now();
    while status(&mut ui, p) != "done" {
        assert!(t0.elapsed() < Duration::from_secs(12), "no hook: status must come from the screen");
        std::thread::sleep(Duration::from_millis(200));
    }
}

/// `wait --reply --while-working`: the limit restarts while the recipient works; the wait ends with `gone` when its pane closes.
#[test]
fn wait_reply_while_working() {
    let d = start("waitwork");
    let mut ui = Cli::ui(&d);
    let g = env!("CARGO_BIN_EXE_gembala");
    let script = |name: &str| format!("stty -echo; '{g}' token > '{}/{}.token'; {}", d.dir.display(), name, if name == "b" { "while IFS= read -r line; do :; done" } else { "cat" });
    let stub = d.dir.join("commandcode-test");
    std::fs::write(&stub, format!("#!/bin/sh\n{}\n", script("a"))).unwrap();
    std::fs::set_permissions(&stub, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    let config = format!("[[profile]]\nid = \"commandcode\"\ncommand = {}\n", json!(stub));
    profiles(&d, &mut ui, &(config + &sh_profile("hasil", &script("b"))), "b.token");
    let _a = ui.call("pane.create", json!({"profile":"commandcode", "workspace":"w"}))["result"]["pane"].as_u64().unwrap();
    let b = ui.call("pane.create", json!({"profile":"hasil", "workspace":"w"}))["result"]["pane"].as_u64().unwrap();
    let client = |name: &str| {
        let path = d.dir.join(format!("{name}.token"));
        let deadline = Instant::now() + Duration::from_secs(10);
        let token = loop {
            if let Ok(t) = std::fs::read_to_string(&path) && !t.trim().is_empty() { break t; }
            assert!(Instant::now() < deadline, "token missing");
            std::thread::sleep(Duration::from_millis(20));
        };
        let mut c = Cli::connect(&d, "pane.sock");
        assert_eq!(c.call("hello", json!({"proto":1,"client":"cli","token":token.trim()}))["result"]["proto"], 1);
        c
    };
    let mut ca = client("a");
    let mut cb = client("b");
    let status = |c: &mut Cli, s: &str| { assert!(c.call("hook", json!({"agent":"omp","status":s})).get("result").is_some()); };
    status(&mut ca, "idle");
    status(&mut cb, "idle");
    std::thread::sleep(Duration::from_millis(600));
    let send = |c: &mut Cli| {
        let r = c.call("send", json!({"to":"hasil-1","body":"task","queue":true}));
        assert!(matches!(r["result"]["result"].as_str(), Some("accepted" | "queued")), "{r}");
        r["result"]["id"].as_str().unwrap().to_string()
    };
    let reply = |c: &mut Cli, id: &str, text: &str| c.call("reply", json!({"msg_id":id,"body":text}));
    let wait_for = |id: &str, ms: u64| {
        let mut w = client("a");
        let id = id.to_string();
        std::thread::spawn(move || w.call("wait", json!({"reply":id,"timeout_ms":ms,"while_working":true})))
    };
    let wait = |id: &str| wait_for(id, 300);
    // working: well past the 300 ms limit the wait is still on, and the reply reaches it
    // (the task was delivered while idle: only a delivered message can be answered)
    let id = send(&mut ca);
    std::thread::sleep(Duration::from_millis(600));
    status(&mut cb, "working");
    let h = wait(&id);
    std::thread::sleep(Duration::from_millis(1200));
    assert!(!h.is_finished());
    assert_eq!(reply(&mut cb, &id, "HASIL-LAMA")["result"]["delivered_via"], "wait");
    assert_eq!(h.join().unwrap()["result"]["reply"]["body"], "HASIL-LAMA");
    // idle recipient: the limit applies as before
    status(&mut cb, "idle");
    std::thread::sleep(Duration::from_millis(600));
    let id = send(&mut ca);
    assert_eq!(wait(&id).join().unwrap()["result"]["timeout"], true);
    // recipient pane closed: `gone`, not a timeout. The limit is far above the test's own timing, so only the close ends it
    // (the hooked `custom` stub keeps the hook's `working`: the quiet screen no longer turns it `done`)
    status(&mut cb, "working");
    let id = send(&mut ca);
    let h = wait_for(&id, 20_000);
    std::thread::sleep(Duration::from_millis(500));
    let closed = Instant::now();
    ui.call("pane.close", json!({"pane": b}));
    let r = h.join().unwrap();
    assert_eq!(r["result"]["gone"], true, "{r}");
    assert!(closed.elapsed() < Duration::from_secs(10), "gone only after {:?}", closed.elapsed());
}

/// FR-106: authenticated pane clients exercise the real reply/queue/wait paths without personal sessions.
#[test]
fn fr106_balasan_ikut_sesi_yang_baru_dilanjutkan() {
    // FR-106 (10): the asker closes, the helper replies (stored target_gone), then the asker's session is resumed in a new
    // pane: its first hook brings the stored reply there
    let d = start("reply106s");
    let mut ui = Cli::ui(&d);
    let dir = d.dir.display().to_string();
    let g = env!("CARGO_BIN_EXE_gembala");
    let cfg = d.dir.join("cfg");
    std::fs::create_dir_all(&cfg).unwrap();
    std::fs::set_permissions(&cfg, std::os::unix::fs::PermissionsExt::from_mode(0o700)).unwrap();
    let claude = cfg.join("claude-test.sh");
    std::fs::write(&claude, format!("#!/bin/sh\nstty -echo; n=$(ls '{dir}'/tok-* 2>/dev/null | wc -l | tr -d ' '); '{g}' token > '{dir}'/tok-$n; cat\n")).unwrap();
    std::fs::set_permissions(&claude, std::os::unix::fs::PermissionsExt::from_mode(0o700)).unwrap();
    let b = format!("stty -echo; '{g}' token > '{dir}/b.token'; while IFS= read -r line; do :; done");
    profiles(&d, &mut ui, &(format!("[[profile]]\nid = \"claude\"\ncommand = {}\n", json!(claude)) + &sh_profile("hasil", &b)), "b.token");
    let client = |file: &str| {
        let path = d.dir.join(file);
        let deadline = Instant::now() + Duration::from_secs(10);
        let token = loop {
            if let Ok(t) = std::fs::read_to_string(&path) && !t.trim().is_empty() { break t; }
            assert!(Instant::now() < deadline, "token missing: {file}");
            std::thread::sleep(Duration::from_millis(20));
        };
        let mut c = Cli::connect(&d, "pane.sock");
        assert_eq!(c.call("hello", json!({"proto":1,"client":"cli","token":token.trim()}))["result"]["proto"], 1);
        c
    };
    let session = "4f2a9c1e-77aa-4b1c-9d00-123456789abc";
    let hook = |c: &mut Cli, s: &str| { assert!(c.call("hook", json!({"agent":"claude","status":s,"session":session})).get("result").is_some()); };
    let a = ui.call("pane.create", json!({"profile":"claude", "workspace":"w"}))["result"]["pane"].as_u64().unwrap();
    let mut ca = client("tok-0");
    ui.call("pane.create", json!({"profile":"hasil", "workspace":"w"}));
    let mut cb = client("b.token");
    hook(&mut ca, "start");
    hook(&mut ca, "idle");
    assert!(cb.call("hook", json!({"agent":"omp","status":"idle"})).get("result").is_some());
    std::thread::sleep(Duration::from_millis(600));
    let r = ca.call("send", json!({"to":"hasil-1","body":"task","queue":true}));
    let id = r["result"]["id"].as_str().unwrap().to_string();
    ui.call("pane.close", json!({"pane":a}));
    let t0 = Instant::now();
    while ui.call("pane.info", json!({"pane":a})).get("result").is_some() {
        assert!(t0.elapsed() < Duration::from_secs(10), "pane not closed");
        std::thread::sleep(Duration::from_millis(50));
    }
    let r = cb.call("reply", json!({"msg_id":id,"body":"RESULT-RESUMED"}));
    assert_eq!((r["result"]["result"].as_str(), r["result"]["reason"].as_str()), (Some("stored"), Some("target_gone")), "{r}");
    let c = ui.call("pane.create", json!({"profile":"claude", "workspace":"w"}))["result"]["pane"].as_u64().unwrap();
    let mut cc = client("tok-1");
    hook(&mut cc, "start");
    hook(&mut cc, "idle");
    let output = ui.attach_until(c, &["RESULT-RESUMED"]);
    assert!(output.contains(&format!("[Gembala · reply from hasil-1 · {id}]")), "{output}");
}

#[test]
fn fr106_balasan_tanpa_wait_dan_dengan_wait() {
    let d = start("reply106");
    let mut ui = Cli::ui(&d);
    let g = env!("CARGO_BIN_EXE_gembala");
    let script = |name: &str| format!("stty -echo; '{g}' token > '{}/{}.token'; {}", d.dir.display(), name, if name == "b" { "while IFS= read -r line; do :; done" } else { "cat" });
    let stub = d.dir.join("commandcode-test");
    std::fs::write(&stub, format!("#!/bin/sh\n{}\n", script("a"))).unwrap();
    std::fs::set_permissions(&stub, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    let config = format!("[[profile]]\nid = \"commandcode\"\ncommand = {}\n", json!(stub));
    profiles(&d, &mut ui, &(config + &sh_profile("hasil", &script("b"))), "b.token");
    let a = ui.call("pane.create", json!({"profile":"commandcode", "workspace":"w"}))["result"]["pane"].as_u64().unwrap();
    ui.call("pane.create", json!({"profile":"hasil", "workspace":"w"}))["result"]["pane"].as_u64().unwrap();
    let client = |name: &str| {
        let path = d.dir.join(format!("{name}.token"));
        let deadline = Instant::now() + Duration::from_secs(10);
        let token = loop {
            if let Ok(t) = std::fs::read_to_string(&path) && !t.trim().is_empty() { break t; }
            assert!(Instant::now() < deadline, "token missing");
            std::thread::sleep(Duration::from_millis(20));
        };
        let mut c = Cli::connect(&d, "pane.sock");
        assert_eq!(c.call("hello", json!({"proto":1,"client":"cli","token":token.trim()}))["result"]["proto"], 1);
        c
    };
    let mut ca = client("a");
    let mut cb = client("b");
    let status = |c: &mut Cli, s: &str| { assert!(c.call("hook", json!({"agent":"omp","status":s})).get("result").is_some()); };
    status(&mut ca, "idle");
    status(&mut cb, "idle");
    std::thread::sleep(Duration::from_millis(600));
    let send = |c: &mut Cli| {
        let r = c.call("send", json!({"to":"hasil-1","body":"task","queue":true}));
        assert_eq!(r["result"]["result"], "accepted", "{r}");
        r["result"]["id"].as_str().unwrap().to_string()
    };
    let reply = |c: &mut Cli, id: &str, text: &str| c.call("reply", json!({"msg_id":id,"body":text}));

    let id = send(&mut ca);
    // Confirm policy and a different workspace still need no approval for the reply.
    ui.call("pane.policy", json!({"pane":a,"policy":"confirm"}));
    ui.call("pane.workspace", json!({"pane":a,"workspace":"other"}));
    let r = reply(&mut cb, &id, "RESULT-IDLE");
    assert_eq!(r["result"]["result"], "delivered", "{r}");
    let output = ui.attach_until(a, &["RESULT-IDLE"]);
    assert!(output.contains(&format!("[Gembala · reply from hasil-1 · {id}]")), "{output}");
    let mut late_waiter = client("a");
    assert_eq!(late_waiter.call("wait", json!({"reply":id,"timeout_ms":1}))["result"]["timeout"], true);
    assert_eq!(reply(&mut ca, r["result"]["id"].as_str().unwrap(), "loop")["error"]["code"], "no_such_msg");
    ui.call("pane.workspace", json!({"pane":a,"workspace":"w"}));
    ui.call("pane.policy", json!({"pane":a,"policy":"auto"}));

    for busy in ["working", "blocked"] {
        let id = send(&mut ca);
        status(&mut ca, busy);
        assert_eq!(reply(&mut cb, &id, "RESULT-QUEUED")["result"]["result"], "queued");
        assert!(ui.call("msg.list", json!({}))["result"]["pending"].as_array().unwrap().is_empty());
        status(&mut ca, "idle");
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let history = ui.call("msg.list", json!({}))["result"]["history"].clone();
            if history.as_array().unwrap().iter().any(|e| e["kind"] == "sent" && e["msg"]["reply_to"] == id) { break; }
            assert!(Instant::now() < deadline, "{history}");
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    let id = send(&mut ca);
    let mut waiter = client("a");
    let wait_id = id.clone();
    let handle = std::thread::spawn(move || waiter.call("wait", json!({"reply":wait_id,"timeout_ms":5000})));
    std::thread::sleep(Duration::from_millis(200));
    let r = reply(&mut cb, &id, "RESULT-WAIT");
    assert_eq!(r["result"]["delivered_via"], "wait", "{r}");
    assert_eq!(handle.join().unwrap()["result"]["reply"]["body"], "RESULT-WAIT");
    let history = ui.call("msg.list", json!({}));
    assert!(!history["result"]["history"].as_array().unwrap().iter().any(|e| e["kind"] == "sent" && e["msg"]["reply_to"] == id));

    // A timed out or disconnected waiter must not suppress later pane delivery.
    for disconnect in [false, true] {
        status(&mut ca, "idle");
        std::thread::sleep(Duration::from_millis(600));
        let id = send(&mut ca);
        let mut waiter = client("a");
        if disconnect {
            writeln!(waiter.w, "{}", json!({"id":2,"method":"wait","params":{"reply":id,"timeout_ms":5000}})).unwrap();
            std::thread::sleep(Duration::from_millis(150));
            drop(waiter);
            std::thread::sleep(Duration::from_millis(200));
        } else {
            assert_eq!(waiter.call("wait", json!({"reply":id,"timeout_ms":10}))["result"]["timeout"], true);
        }
        assert_eq!(reply(&mut cb, &id, "RESULT-AFTER-WAIT")["result"]["result"], "delivered");
    }

    // Hop and rate limits remain ahead of delivery.
    status(&mut ca, "idle");
    std::thread::sleep(Duration::from_millis(600));
    let mut chain = send(&mut ca);
    for i in 0..3 {
        let (c, target) = if i == 1 { (&mut cb, "commandcode-1") } else { (&mut ca, "hasil-1") };
        // the middle hop is a note: nobody answers it, and it is no parent for hop inheritance of what `a` sends later
        let kind = if i == 1 { "note" } else { "request" };
        let r = c.call("send", json!({"to":target,"body":"chain","reply_to":chain,"queue":true,"kind":kind}));
        assert_ne!(r["result"]["result"], "rejected", "{r}");
        chain = r["result"]["id"].as_str().unwrap().to_string();
    }
    assert_eq!(reply(&mut cb, &chain, "limit")["result"]["reason"], "hop_limit");
    ui.call("msg.pause", json!({"on":true}));
    assert_eq!(reply(&mut cb, &id, "paused")["result"]["reason"], "paused");
    ui.call("msg.pause", json!({"on":false}));
    assert_eq!(reply(&mut ca, &id, "wrong owner")["error"]["code"], "not_allowed");

    let shell = ui.call("pane.create", json!({"profile":"shell","workspace":"w"}))["result"]["pane"].as_u64().unwrap();
    let command = format!("'{g}' token > '{}/shell.token'; cat\r", d.dir.display());
    ui.call("pane.write", json!({"pane":shell,"data":B64.encode(command)}));
    let mut cs = client("shell");
    let shell_id = send(&mut cs);
    let r = reply(&mut cb, &shell_id, "RESULT-SHELL");
    assert_eq!(r["result"]["result"], "stored", "{r}");
    assert_eq!(r["result"]["reason"], "target_shell");
    assert_eq!(cs.call("wait", json!({"reply":shell_id,"timeout_ms":1000}))["result"]["reply"]["body"], "RESULT-SHELL");

    // An exited agent stores the reply.
    let id = send(&mut ca);
    status(&mut ca, "working");
    let rr = reply(&mut cb, &id, "QUEUED-BEFORE-CLOSE");
    assert_eq!(rr["result"]["result"], "queued", "{rr}");
    ui.call("pane.write", json!({"pane":a,"data":B64.encode(b"\x04")}));
    // Closing the pane also exercises target_gone; retain its authenticated client for the mailbox read.
    ui.call("pane.close", json!({"pane":a}));
    let deadline = Instant::now() + Duration::from_secs(5);
    while ui.call("pane.info", json!({"pane":a})).get("result").is_some() {
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(100));
    }
    assert_eq!(reply(&mut cb, &id, "RESULT-STORED")["result"]["result"], "stored");
    // The result remains in the engine even after the sender pane exits.
    let history = ui.call("msg.list", json!({}));
    assert!(history["result"]["history"].as_array().unwrap().iter().any(|e| e["kind"] == "stored"));
    assert!(!history["result"]["history"].as_array().unwrap().iter().any(|e| e["kind"] == "sent" && e["msg"]["reply_to"] == id));
    let mut limited = false;
    for _ in 0..10 {
        let r = reply(&mut cb, &id, "rate");
        if r["result"]["reason"] == "rate_limited" { limited = true; break; }
        assert_eq!(r["result"]["result"], "stored", "{r}");
    }
    assert!(limited);
}

/// Criterion 1 + FR-19: from one pane, one command sends a task; the `reply` answer is read back without a keyboard.
#[test]
fn kriteria_1_kirim_dan_balas() {
    let d = start("bus1");
    let mut ui = Cli::ui(&d);
    let g = env!("CARGO_BIN_EXE_gembala");
    // recipient: read the label (take msg_id) and body, then reply
    let terima = format!(
        "IFS= read -r l; id=$(printf '%s' \"$l\" | sed -n 's/.*· \\(msg_[a-z0-9]*\\)\\].*/\\1/p'); IFS= read -r b; \
         '{g}' reply \"$id\" \"hasil untuk: $(printf '%s' \"$b\" | tr -cd 'a-z ')\"; sleep 30"
    );
    // sender: send, then wait for the reply
    let kirim = format!(
        "sleep 2; id=$('{g}' send terima-1 'tulis unit test' --queue | sed -n 's/.*\"id\":\"\\([^\"]*\\)\".*/\\1/p'); \
         echo ID=$id; '{g}' wait --reply \"$id\" --timeout 20; echo SELESAI-K1; sleep 30"
    );
    profiles(&d, &mut ui, &(sh_profile("terima", &terima) + &sh_profile("kirim", &kirim)), "SELESAI-K1");
    let b = ui.call("pane.create", json!({"profile": "terima", "workspace": "w"}))["result"]["pane"].as_u64().unwrap();
    let a = ui.call("pane.create", json!({"profile": "kirim", "workspace": "w"}))["result"]["pane"].as_u64().unwrap();
    let out = ui.attach_until(a, &["SELESAI-K1"]);
    let mut ui2 = Cli::ui(&d);
    let other = ui2.attach_until(b, &["tidak-ada"]);
    let h = ui.call("msg.list", json!({}))["result"]["history"].to_string();
    assert!(out.contains("hasil untuk: tulis unit test"), "PENGIRIM:\n{out}\nPENERIMA:\n{other}\nRIWAYAT: {h}");
    let h = ui.call("msg.list", json!({}))["result"]["history"].to_string();
    assert!(h.contains("\"sent\"") && h.contains("\"reply\""), "{h}");
}

/// FR-66: a sandboxed agent replies through the end of its turn (Codex notify hook), and uses `gembala` through the spool.
#[test]
fn fr66_balasan_akhir_giliran_dan_spool() {
    use std::os::unix::fs::PermissionsExt;
    let d = start("bus66");
    let mut ui = Cli::ui(&d);
    let g = env!("CARGO_BIN_EXE_gembala");
    let tok = d.dir.join("tok");
    // the recipient doesn't call `reply`: only the Codex notify hook with the turn's last message
    let terima = format!(
        "'{g}' token > '{}'; IFS= read -r l; IFS= read -r b; \
         '{g}' hook codex notify '{{\"type\":\"agent-turn-complete\",\"last-assistant-message\":\"JAWABAN-OTOMATIS   selesai\"}}'; sleep 30",
        tok.display()
    );
    let kirim = format!(
        "sleep 2; id=$('{g}' send terima-1 'cek ini' --queue | sed -n 's/.*\"id\":\"\\([^\"]*\\)\".*/\\1/p'); \
         '{g}' wait --reply \"$id\" --timeout 20; echo SELESAI-66; sleep 30"
    );
    profiles(&d, &mut ui, &(sh_profile("terima", &terima) + &sh_profile("kirim", &kirim)), "SELESAI-66");
    let recipient = ui.call("pane.create", json!({"profile": "terima", "workspace": "w"}))["result"]["pane"].as_u64().unwrap();
    let a = ui.call("pane.create", json!({"profile": "kirim", "workspace": "w"}))["result"]["pane"].as_u64().unwrap();
    let out = ui.attach_until(a, &["SELESAI-66"]);
    assert!(out.contains("JAWABAN-OTOMATIS"), "{out}");
    // the reply goes out before the daemon sets `last` (daemon.rs auto_reply, then last_preview): poll instead of reading once
    let t0 = Instant::now();
    let mut last = ui.call("pane.info", json!({"pane": recipient}))["result"]["last"].clone();
    while last != "JAWABAN-OTOMATIS selesai" && t0.elapsed() < Duration::from_secs(10) {
        std::thread::sleep(Duration::from_millis(100));
        last = ui.call("pane.info", json!({"pane": recipient}))["result"]["last"].clone();
    }
    assert_eq!(last, "JAWABAN-OTOMATIS selesai");
    // spool: the recipient pane's token, the request as a file like from inside the sandbox
    let token = std::fs::read_to_string(&tok).unwrap().trim().to_string();
    assert_eq!(token.len(), 32, "{token}");
    let spool = d.dir.join("spool");
    let ask = |name: &str, body: Value| {
        std::fs::write(spool.join(format!("{name}.tmp")), body.to_string()).unwrap();
        std::fs::rename(spool.join(format!("{name}.tmp")), spool.join(format!("{name}.req"))).unwrap();
        let t0 = Instant::now();
        loop {
            if let Ok(t) = std::fs::read_to_string(spool.join(format!("{name}.res"))) {
                return t;
            }
            assert!(t0.elapsed() < Duration::from_secs(5), "tanpa jawaban spool");
            std::thread::sleep(Duration::from_millis(50));
        }
    };
    let ok = ask("a1", json!({"token": token, "method": "status", "params": {}}));
    assert!(ok.contains("terima-1") && ok.contains("kirim-1"), "{ok}");
    let ditolak = ask("a2", json!({"token": "x".repeat(32), "method": "status", "params": {}}));
    assert!(ditolak.contains("unauthorized"), "{ditolak}");
    assert_eq!(std::fs::metadata(spool.join("a1.res")).unwrap().permissions().mode() & 0o777, 0o600);
}

/// FR-68: session id from the agent hook (Codex `thread-id`, OpenCode `sessionID`) is stored for exact resume; dangerous ids are rejected.
#[test]
fn fr68_id_sesi_dari_hook() {
    let d = start("sesi68");
    let mut ui = Cli::ui(&d);
    let g = env!("CARGO_BIN_EXE_gembala");
    let script = format!(
        "'{g}' hook codex notify '{{\"type\":\"agent-turn-complete\",\"thread-id\":\"01a19b1c-2cfb-7290-b33f-af39083bb39b\"}}'; \
         '{g}' hook opencode idle 'x;rm'; echo SELESAI-68; sleep 30"
    );
    profiles(&d, &mut ui, &sh_profile("sesi", &script), "SELESAI-68");
    let p = ui.call("pane.create", json!({"profile": "sesi", "workspace": "w"}))["result"]["pane"].as_u64().unwrap();
    ui.attach_until(p, &["SELESAI-68"]);
    assert_eq!(ui.call("pane.info", json!({"pane": p}))["result"]["session"], "01a19b1c-2cfb-7290-b33f-af39083bb39b");
}

/// The stdin sentinel is not part of the JSON: session and answer reach the daemon intact.
#[test]
fn commandcode_hook_stdin_session() {
    let d = start("commandcode-hook");
    let mut ui = Cli::ui(&d);
    let g = env!("CARGO_BIN_EXE_gembala");
    let script = format!(
        "printf '%s' '{{\"session_id\":\"12345678-abcd\",\"last_assistant_message\":\"Done\"}}' | '{g}' hook commandcode end -; echo COMMANDCODE-HOOK; sleep 30"
    );
    profiles(&d, &mut ui, &sh_profile("commandcode-test", &script), "COMMANDCODE-HOOK");
    let p = ui.call("pane.create", json!({"profile": "commandcode-test", "workspace": "w"}))["result"]["pane"].as_u64().unwrap();
    ui.attach_until(p, &["COMMANDCODE-HOOK"]);
    assert_eq!(ui.call("pane.info", json!({"pane": p}))["result"]["session"], "12345678-abcd");
}

/// FR-61: account created in a temp HOME: folder 0700, links from Utama, existing files aren't overwritten,
/// folders outside home rejected, email read, removing the account doesn't touch the folder.
#[test]
fn fr61_akun_agent() {
    use std::os::unix::fs::PermissionsExt;
    let home = std::env::temp_dir().join(format!("gbl-{}-home61", std::process::id()));
    let _ = std::fs::remove_dir_all(&home);
    std::fs::create_dir_all(home.join(".claude/skills")).unwrap();
    std::fs::write(home.join(".claude/CLAUDE.md"), "aturan").unwrap();
    std::fs::create_dir_all(home.join(".claude-klien")).unwrap();
    std::fs::write(home.join(".claude-klien/CLAUDE.md"), "punya klien").unwrap();
    let d = start_env("akun61", 3600, &[("HOME", &home)]);
    let mut ui = Cli::ui(&d);
    let r = ui.call("account.create", json!({"name": "Kantor"}))["result"].clone();
    assert_eq!(r["id"], "kantor", "{r}");
    let k = home.join(".claude-kantor");
    assert_eq!(std::fs::metadata(&k).unwrap().permissions().mode() & 0o777, 0o700);
    assert_eq!(std::fs::read_link(k.join("CLAUDE.md")).unwrap(), home.join(".claude/CLAUDE.md"));
    assert!(std::fs::read_link(k.join("skills")).is_ok() && !k.join("settings.json").exists());
    let r = ui.call("account.create", json!({"name": "Klien", "share": ["CLAUDE.md"]}))["result"].clone();
    assert_eq!(r["skipped"], json!(["CLAUDE.md"]), "{r}");
    assert_eq!(std::fs::read_to_string(home.join(".claude-klien/CLAUDE.md")).unwrap(), "punya klien");
    let r = ui.call("account.create", json!({"name": "Luar", "dir": "/tmp/akun-luar"}))["result"].clone();
    assert!(r["error"].as_str().is_some_and(|e| e.contains("home")), "{r}");
    assert!(ui.call("account.create", json!({"name": "Kantor"}))["result"]["error"].as_str().is_some());
    std::fs::write(k.join(".claude.json"), r#"{"oauthAccount":{"emailAddress":"kerja@kantor.id"}}"#).unwrap();
    let list = ui.call("account.list", json!({}))["result"]["accounts"].to_string();
    assert!(list.contains("kerja@kantor.id") && list.contains("\"Utama\"") && list.contains("\"Klien\""), "{list}");
    ui.call("account.remove", json!({"id": "kantor"}));
    let list = ui.call("account.list", json!({}))["result"]["accounts"].to_string();
    // FR-61 (7): the account folder goes too, links dropped without touching Utama's content
    assert!(!list.contains("\"Kantor\"") && !k.exists() && home.join(".claude/CLAUDE.md").exists(), "{list}");
    let _ = std::fs::remove_dir_all(&home);
}

/// FR-61 (8): item becomes Own = copy of Utama's content (projects empty); back to Follow Utama = account content kept as
/// `.gembala-bak`, then linked; model/effort saved and foreign values rejected.
#[test]
fn fr61_setelan_per_akun() {
    let home = std::env::temp_dir().join(format!("gbl-{}-home61b", std::process::id()));
    let _ = std::fs::remove_dir_all(&home);
    std::fs::create_dir_all(home.join(".claude/projects/p")).unwrap();
    std::fs::write(home.join(".claude/CLAUDE.md"), "aturan").unwrap();
    let d = start_env("akun61b", 3600, &[("HOME", &home)]);
    let mut ui = Cli::ui(&d);
    ui.call("account.create", json!({"name": "Kantor", "share": ["CLAUDE.md", "projects"]}));
    let k = home.join(".claude-kantor");
    let up = |ui: &mut Cli, p: serde_json::Value| ui.call("account.update", p)["result"].clone();
    assert_eq!(up(&mut ui, json!({"id": "kantor", "item": "CLAUDE.md", "follow": false})), json!({}));
    assert!(std::fs::read_link(k.join("CLAUDE.md")).is_err());
    assert_eq!(std::fs::read_to_string(k.join("CLAUDE.md")).unwrap(), "aturan");
    std::fs::write(k.join("CLAUDE.md"), "aturan kantor").unwrap();
    up(&mut ui, json!({"id": "kantor", "item": "projects", "follow": false}));
    assert!(k.join("projects").is_dir() && !k.join("projects/p").exists());
    up(&mut ui, json!({"id": "kantor", "item": "CLAUDE.md", "follow": true}));
    assert_eq!(std::fs::read_link(k.join("CLAUDE.md")).unwrap(), home.join(".claude/CLAUDE.md"));
    assert_eq!(std::fs::read_to_string(k.join("CLAUDE.md.gembala-bak")).unwrap(), "aturan kantor");
    up(&mut ui, json!({"id": "kantor", "model": "opus", "effort": "high", "trust": false}));
    let acc = ui.call("account.list", json!({}))["result"]["accounts"][1]["account"].clone();
    assert_eq!((acc["model"].as_str(), acc["effort"].as_str(), acc["trust"].as_bool()), (Some("opus"), Some("high"), Some(false)), "{acc}");
    assert_eq!(acc["share"], json!(["CLAUDE.md"]), "{acc}");
    assert!(up(&mut ui, json!({"id": "kantor", "effort": "super"}))["error"].as_str().is_some());
    let _ = std::fs::remove_dir_all(&home);
}

/// Criterion 10 + SEC-21: read only within the same workspace; shell panes only when the user allows it.
#[test]
fn kriteria_10_baca_dibatasi() {
    let d = start("bus10");
    let mut ui = Cli::ui(&d);
    let g = env!("CARGO_BIN_EXE_gembala");
    let script = format!("sleep 1; '{g}' read lain-1; '{g}' read shell-1; echo SELESAI-K10; sleep 30");
    profiles(&d, &mut ui, &(sh_profile("lain", "sleep 60") + &sh_profile("baca", &script)), "SELESAI-K10");
    ui.call("pane.create", json!({"workspace": "w1"})); // shell-1, not allowed to be read
    ui.call("pane.create", json!({"profile": "lain", "workspace": "w2"})); // workspace lain
    let p = ui.call("pane.create", json!({"profile": "baca", "workspace": "w1"}))["result"]["pane"].as_u64().unwrap();
    let out = ui.attach_until(p, &["SELESAI-K10"]);
    assert_eq!(out.matches("acl_denied").count(), 2, "{out}");
}

/// Criterion 4 + FR-12: no messages to `blocked`; policy `confirm` = a card only the UI channel can decide.
#[test]
fn blocked_ditolak_dan_konfirmasi_lewat_ui() {
    let d = start("bus4");
    let mut ui = Cli::ui(&d);
    let g = env!("CARGO_BIN_EXE_gembala");
    // body with a private key pattern: used to be redacted on the card but still sent whole (audit run-1)
    let script = format!("sleep 2; '{g}' send tanya-1 halo; '{g}' send sopan-1 halo -----BEGIN PRIVATE KEY----- TERSEMBUNYI; echo SELESAI-K4; sleep 30");
    let toml = sh_profile("tanya", "printf 'Hapus semua? (y/n) '; sleep 60")
        + &sh_profile("sopan", "sleep 60")
        + "policy = \"confirm\"\n"
        + &sh_profile("kirim", &script);
    profiles(&d, &mut ui, &toml, "SELESAI-K4");
    ui.call("pane.create", json!({"profile": "tanya", "workspace": "w"}));
    ui.call("pane.create", json!({"profile": "sopan", "workspace": "w"}));
    let p = ui.call("pane.create", json!({"profile": "kirim", "workspace": "w"}))["result"]["pane"].as_u64().unwrap();
    let out = ui.attach_until(p, &["SELESAI-K4"]);
    assert!(out.contains("target_blocked") && out.contains("needs_confirmation"), "{out}");
    let pending = ui.call("msg.list", json!({}))["result"]["pending"].clone();
    assert_eq!(pending.as_array().unwrap().len(), 1, "{pending}");
    // card = exactly what will be sent (SEC-12 exception for FR-12)
    assert!(pending[0]["body"].as_str().unwrap().contains("TERSEMBUNYI"), "{pending}");
    let id = pending[0]["id"].as_str().unwrap().to_string();
    // the pane channel can't approve (criterion 9)
    let mut outsider = Cli::connect(&d, "pane.sock");
    assert_eq!(outsider.call("hello", json!({"proto": 1}))["error"]["code"], "not_a_pane");
    let r = ui.call("msg.approve", json!({"id": id}))["result"].clone();
    assert!(r["result"] == "accepted" || r["result"] == "queued", "{r}");
}

/// FR-77 (H5): Atur pakai AI. The brief reaches the agent pane as the user's own message (no reply id) with the draft
/// path; the draft is checked like a recipe; "Setujui dan simpan" writes and approves only the reviewed bytes.
#[test]
fn h5_draf_resep_pakai_ai() {
    let d = start_with_agents("h5");
    let mut ui = Cli::ui(&d);
    profiles(&d, &mut ui, &sh_profile("cat", "stty raw -echo; cat -v"), "cat -v");
    let t = ui.call("pane.create", json!({"profile": "cat", "workspace": "w"}))["result"]["pane"].as_u64().unwrap();
    let r = ui.call("recipe.draft_new", json!({"pane": t, "id": "uji-h5", "ask": "tambah tahap test"}))["result"].clone();
    let (draft, path) = (r["draft"].as_str().unwrap().to_string(), r["path"].as_str().unwrap().to_string());
    let shown = ui.attach_until(t, &["tambah tahap test", "draft written"]);
    // GNU `cat -v` prints the "·" as M-BM-7
    assert!(shown.contains(" from user]") && shown.contains(&draft), "{shown}");
    // nothing written yet: the UI keeps waiting
    assert_eq!(ui.call("recipe.draft_get", json!({"draft": draft, "id": "uji-h5"}))["result"]["exists"], false);
    // the agent writes the draft
    std::fs::write(&path, "[[step]]\nid = \"a\"\nagents = [\"claude\"]\n").unwrap();
    let got = ui.call("recipe.draft_get", json!({"draft": draft, "id": "uji-h5"}))["result"].clone();
    assert_eq!((got["exists"].clone(), got["errors"].clone(), got["current"].clone()), (json!(true), json!([]), json!("")), "{got}");
    // a stale hash (the file changed after the review) is refused, the reviewed one is saved and approved
    assert_eq!(ui.call("recipe.draft_apply", json!({"draft": draft, "id": "uji-h5", "hash": "x"}))["result"]["error"], "recipe_changed");
    let ok = ui.call("recipe.draft_apply", json!({"draft": draft, "id": "uji-h5", "hash": got["hash"]}));
    assert_eq!(ok["result"], json!({}), "{ok}");
    assert_eq!(ui.call("recipe.get", json!({"id": "uji-h5"}))["result"]["status"], "approved");
    assert!(!std::path::Path::new(&path).exists());
    // a draft id that walks out of the folder is refused
    assert_eq!(ui.call("recipe.draft_get", json!({"draft": "../../etc/passwd", "id": "uji-h5"}))["error"]["code"], "bad_params");
}

/// FR-77 (H5) targets 2 and 3: config.toml through a draft (guarded parts refused), AGENTS.md brief only (Gembala writes nothing).
#[test]
fn h5_config_dan_instruksi_agent() {
    let d = start("h5c");
    let mut ui = Cli::ui(&d);
    profiles(&d, &mut ui, &sh_profile("cat", "stty raw -echo; cat -v"), "cat -v");
    let t = ui.call("pane.create", json!({"profile": "cat", "workspace": "w"}))["result"]["pane"].as_u64().unwrap();
    let r = ui.call("config.draft_new", json!({"pane": t, "ask": "matiin suara notif", "section": "umum"}))["result"].clone();
    let (draft, path) = (r["draft"].as_str().unwrap().to_string(), r["path"].as_str().unwrap().to_string());
    let shown = ui.attach_until(t, &["matiin suara notif", "draft written"]);
    // GNU `cat -v` prints the "·" as M-BM-7
    assert!(shown.contains(" from user]") && shown.contains(&draft), "{shown}");
    let cfg_now = std::fs::read_to_string(d.dir.join("cfg/config.toml")).unwrap();
    // a draft touching [telegram] is refused, even when the rest is fine
    std::fs::write(&path, format!("{cfg_now}\n[telegram]\nsnippet = false\n")).unwrap();
    let got = ui.call("config.draft_get", json!({"draft": draft}))["result"].clone();
    assert!(got["errors"].to_string().contains("ai_guarded"), "{got}");
    assert_eq!(ui.call("config.draft_apply", json!({"draft": draft, "hash": got["hash"]}))["result"]["error"], "ai_draft_refused");
    // an ordinary change goes through and the daemon picks it up
    std::fs::write(&path, format!("{cfg_now}\n[notify]\nsound = false\n")).unwrap();
    let got = ui.call("config.draft_get", json!({"draft": draft}))["result"].clone();
    assert_eq!(got["errors"], json!([]), "{got}");
    assert_eq!(ui.call("config.draft_apply", json!({"draft": draft, "hash": got["hash"]}))["result"], json!({}));
    assert!(std::fs::read_to_string(d.dir.join("cfg/config.toml")).unwrap().contains("sound = false"));
    // AGENTS.md: only the brief, and only for the two known file names
    assert_eq!(ui.call("agent_file.brief", json!({"pane": t, "file": "AGENTS.md", "ask": "pakai bahasa Indonesia"}))["result"], json!({}));
    assert_eq!(ui.call("agent_file.brief", json!({"pane": t, "file": "../x.md", "ask": "x"}))["error"]["code"], "bad_params");
    let mut ui2 = Cli::ui(&d);
    ui2.attach_until(t, &["`AGENTS.md`", "pakai bahasa Indonesia"]);
}

/// FR-75: `send` to an agent not open yet = a card on the UI channel; approve = the task reaches the pane the UI opened,
/// reject = the requester's `wait --reply` gets the refusal. Unknown names stay `no_such_pane`.
#[test]
fn fr75_models_cache_and_event() {
    use std::os::unix::fs::PermissionsExt;
    let bin = std::env::temp_dir().join(format!("gbl-{}-models-bin", std::process::id()));
    let _ = std::fs::remove_dir_all(&bin);
    std::fs::create_dir_all(&bin).unwrap();
    let count = bin.join("calls");
    let release = bin.join("release");
    // Version detection must not count as a model request.
    let body = format!("#!/bin/sh\nif [ \"$1\" = models ]; then\nprintf x >> '{}'\nwhile [ ! -f '{}' ]; do sleep 0.01; done\nprintf '%s' '[{{\"id\":\"--yolo\"}},{{\"id\":\"gemini-safe\",\"displayName\":\"Gemini safe\"}}]'\nelse\nprintf '0.67.0'\nfi\n", count.display(), release.display());
    std::fs::write(bin.join("gemini"), body).unwrap();
    std::fs::set_permissions(bin.join("gemini"), std::fs::Permissions::from_mode(0o755)).unwrap();
    let path = PathBuf::from(format!("{}:{}", bin.display(), std::env::var("PATH").unwrap_or_default()));
    let d = start_env("models", 3600, &[("PATH", &path)]);
    let mut ui = Cli::ui(&d);
    let params = json!({"agent":"gemini", "account":"utama"});
    let first = ui.call("models.list", params.clone())["result"].clone();
    assert_eq!(first["pending"], true);
    assert_eq!(first["models"], json!([]));
    assert_eq!(ui.call("models.list", params.clone())["result"]["pending"], true);
    std::fs::write(release, "").unwrap();
    loop {
        let event = ui.recv();
        assert!(!event.is_null(), "models.changed never arrived");
        if event["event"] == "models.changed" {
            assert_eq!(event["params"], params);
            break;
        }
    }
    let cached = ui.call("models.list", params.clone())["result"].clone();
    assert_eq!(cached["source"], "cli");
    assert_eq!(cached["pending"], false);
    assert_eq!(cached["models"], json!([{"id":"gemini-safe", "label":"Gemini safe"}]));
    assert!(cached["at"].as_u64().unwrap() > 0);
    assert_eq!(ui.call("models.list", params)["result"], cached);
    assert_eq!(std::fs::read_to_string(&count).unwrap(), "x");
    assert_eq!(ui.call("models.list", json!({"agent":"shell"}))["error"]["code"], "bad_args");
    assert_eq!(ui.call("models.list", json!({"agent":"gemini", "account":"unknown"}))["error"]["code"], "no_such_account");
    assert_eq!(ui.call("models.list", json!({"agent":"claude"}))["result"]["source"], "alias");
    drop(d);
    std::fs::remove_dir_all(bin).unwrap();
}

#[test]
fn fr75_buka_dan_kirim() {
    let d = start("fr75");
    let mut ui = Cli::ui(&d);
    let g = env!("CARGO_BIN_EXE_gembala");
    let minta = format!(
        "g='{g}'; sleep 1; $g send nggakada-9 x; $g send cat BAD --model 'bad model'; $g send cat BAD --effort nonsense; \
         $g send cat TUGAS-A; $g send claude TUGAS-MODEL --model opus --effort high; r=$($g send cat TUGAS-B); \
         id=$(printf '%s' \"$r\" | sed -n 's/.*\"id\":\"\\([^\"]*\\)\".*/\\1/p'); echo DIMINTA; $g wait --reply \"$id\"; echo SELESAI-75; sleep 30"
    );
    profiles(&d, &mut ui, &(sh_profile("cat", "stty raw -echo; cat -v") + &sh_profile("minta", &minta)), "SELESAI-75");
    let k = ui.call("pane.create", json!({"profile": "minta", "workspace": "w"}))["result"]["pane"].as_u64().unwrap();
    let out = ui.attach_until(k, &["DIMINTA"]);
    assert!(out.contains("no_such_pane") && out.contains("bad_args") && out.contains("needs_open"), "{out}");
    let opens = ui.call("msg.list", json!({}))["result"]["opens"].clone();
    assert_eq!(opens.as_array().unwrap().len(), 3, "{opens}");
    assert_eq!((opens[0]["profile"].as_str(), opens[0]["from_pane"].as_u64(), opens[0]["body"].as_str()), (Some("cat"), Some(k), Some("TUGAS-A")), "{opens}");
    assert_eq!((opens[1]["model"].as_str(), opens[1]["effort"].as_str()), (Some("opus"), Some("high")), "{opens}");
    let (a, model, b) = (opens[0]["id"].as_str().unwrap().to_string(), opens[1]["id"].as_str().unwrap().to_string(), opens[2]["id"].as_str().unwrap().to_string());
    let t = ui.call("pane.create", json!({"profile": "cat", "workspace": "w"}))["result"]["pane"].as_u64().unwrap();
    assert_eq!(ui.call("open.approve", json!({"id": a, "pane": t}))["result"]["result"], "queued");
    assert_eq!(ui.call("open.reject", json!({"id": b}))["result"]["reason"], "rejected_by_user");
    assert_eq!(ui.call("open.reject", json!({"id": model}))["result"]["reason"], "rejected_by_user");
    assert_eq!(ui.call("msg.list", json!({}))["result"]["opens"], json!([]));
    let mut ui2 = Cli::ui(&d);
    let done = ui2.attach_until(k, &["SELESAI-75"]);
    assert!(done.contains("cat was not opened: rejected_by_user"), "{done}");
    let mut ui3 = Cli::ui(&d);
    ui3.attach_until(t, &["TUGAS-A^M"]);
}

/// SEC-5 exception: the owner's later messages reach its helper (opened through an approved card) without a card, even when
/// the helper skips permission prompts (`--yolo` = forced confirm); anyone else sending to that helper still gets the card.
#[test]
fn sec5_pemilik_ke_pembantu_tanpa_kartu() {
    let d = start("sec5");
    let mut ui = Cli::ui(&d);
    let g = env!("CARGO_BIN_EXE_gembala");
    let toml = sh_profile("nekat", "stty raw -echo; exec perl -e '$|=1; while (sysread(STDIN, $b, 1)) { print $b }' -- --yolo")
        + &sh_profile("bos", &format!("g='{g}'; sleep 1; $g send nekat TUGAS-A; echo DIMINTA; sleep 7; $g send nekat-1 TUGAS-B; echo SELESAI-B; sleep 30"))
        + &sh_profile("lain", &format!("sleep 9; '{g}' send nekat-1 DARI-LAIN; echo SELESAI-L; sleep 30"));
    profiles(&d, &mut ui, &toml, "SELESAI-L");
    let bos = ui.call("pane.create", json!({"profile": "bos", "workspace": "w"}))["result"]["pane"].as_u64().unwrap();
    ui.attach_until(bos, &["DIMINTA"]);
    let open = ui.call("msg.list", json!({}))["result"]["opens"][0]["id"].as_str().unwrap().to_string();
    let helper = ui.call("pane.create", json!({"profile": "nekat", "workspace": "w"}))["result"]["pane"].as_u64().unwrap();
    assert_eq!(ui.call("open.approve", json!({"id": open, "pane": helper}))["result"]["result"], "queued");
    let lain = ui.call("pane.create", json!({"profile": "lain", "workspace": "w"}))["result"]["pane"].as_u64().unwrap();
    let mut ui2 = Cli::ui(&d);
    let out = ui2.attach_until(bos, &["SELESAI-B"]);
    assert!(!out.contains("needs_confirmation"), "owner to its own helper got a card: {out}");
    let mut ui3 = Cli::ui(&d);
    let out = ui3.attach_until(lain, &["SELESAI-L"]);
    assert!(out.contains("needs_confirmation"), "another sender skipped the card: {out}");
    let mut ui4 = Cli::ui(&d);
    ui4.attach_until(helper, &["TUGAS-B"]);
}

#[test]
fn fr75_model_effort_diteruskan_ke_launch() {
    use std::os::unix::fs::PermissionsExt;
    let bin = std::env::temp_dir().join(format!("gbl-{}-fr75-bin", std::process::id()));
    let _ = std::fs::remove_dir_all(&bin);
    std::fs::create_dir_all(&bin).unwrap();
    let claude = bin.join("claude");
    let args = std::env::temp_dir().join(format!("gbl-{}-fr75-args", std::process::id()));
    let _ = std::fs::remove_file(&args);
    std::fs::write(&claude, format!("#!/bin/sh\nprintf '%s\\n' \"$*\" > {}\nsleep 30\n", json!(args.to_string_lossy().as_ref()))).unwrap();
    std::fs::set_permissions(&claude, std::fs::Permissions::from_mode(0o755)).unwrap();
    let d = start("fr75-model-flags");
    let mut ui = Cli::ui(&d);
    let config = format!("[[profile]]\nid = \"claude\"\ncommand = {}\n", json!(claude.to_string_lossy()));
    profiles(&d, &mut ui, &config, claude.to_str().unwrap());
    let created = ui.call("pane.create", json!({"profile": "claude", "model": "opus", "effort": "high"}));
    assert!(created["result"]["pane"].is_u64(), "{created}");
    let pane = created["result"]["pane"].as_u64().unwrap();
    let started = Instant::now();
    while !args.exists() {
        if started.elapsed() >= Duration::from_secs(5) {
            let screen = ui.call("pane.attach", json!({"pane": pane}));
            panic!("Claude launch args not recorded: {}", String::from_utf8_lossy(&written(&screen["result"])));
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let got = std::fs::read_to_string(&args).unwrap();
    assert!(got.contains("--model opus --effort high"), "{got}");
    ui.call("pane.close", json!({"pane": pane}));
    let _ = std::fs::remove_file(args);
    let _ = std::fs::remove_dir_all(bin);
}

/// 11 Nov 2026: a profile agent that has exited is a plain shell again. `send` to the pane is rejected like a shell
/// pane (target_unknown) and not one byte is typed into zsh, `status` no longer lists the pane as a live agent, and
/// `send <profile>` asks to open a new pane. An agent typed there afterwards is tracked and messaged again.
#[test]
fn agent_profil_keluar_ditolak_lalu_kembali() {
    let d = start("agent-exit");
    let mut ui = Cli::ui(&d);
    let g = env!("CARGO_BIN_EXE_gembala");
    // the built-in codex profile stands in: the "agent" prints one line and exits at once, the pane shell comes back;
    // the sender retries until the pane takes messages again
    let kirim = format!(
        "g='{g}'; sleep 5; echo HASIL:$($g send codex-1 TUGAS-LAMA); echo DAFTAR:$($g status); echo BUKA:$($g send codex TUGAS-BARU); \
         until r=$($g send codex-1 TUGAS-BARU-LAGI); do sleep 1; done; echo KEMBALI:$r; echo SELESAI-EXIT; sleep 30"
    );
    profiles(&d, &mut ui, &(sh_profile("codex", "echo AGENT-JALAN") + &sh_profile("kirim", &kirim)), "SELESAI-EXIT");
    let k = ui.call("pane.create", json!({"profile": "kirim", "workspace": "w"}))["result"]["pane"].as_u64().unwrap();
    let c = ui.call("pane.create", json!({"profile": "codex", "workspace": "w"}))["result"]["pane"].as_u64().unwrap();
    // the fake agent exits at once; the sender's checks run ~5 s after both panes are up
    std::thread::sleep(Duration::from_secs(6));
    // not one byte of the brief reached the pane that went back to zsh (the sender's later accepted send comes after this snapshot)
    let mut ui2 = Cli::ui(&d);
    let pane = snapshot(&ui2.call("pane.attach", json!({"pane": c})));
    let pane = String::from_utf8(B64.decode(pane).unwrap()).unwrap();
    assert!(pane.contains("codex-1") && !pane.contains("TUGAS-") && !pane.contains("Gembala · from"), "{pane}");
    // recovery: an agent typed in that pane (a copy of the binary named omp, agents are recognized by process name)
    // is detected again, so the sender's retry is accepted
    let omp = d.dir.join("omp");
    std::fs::copy(env!("CARGO_BIN_EXE_gembala"), &omp).unwrap();
    std::fs::set_permissions(&omp, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    ui2.call("pane.write", json!({"pane": c, "data": B64.encode(format!("'{}' watch\r", omp.display()))}));
    let out = ui.attach_until(k, &["SELESAI-EXIT"]);
    assert!(out.contains("\"result\":\"rejected\"") && out.contains("target_unknown"), "{out}");
    assert!(out.contains("\"me\":\"kirim-1\"") && out.contains("\"panes\":[]"), "{out}");
    assert!(out.contains("needs_open"), "{out}");
    assert!(out.contains("KEMBALI:") && out.contains("\"result\":\"accepted\""), "{out}");
}

#[test]
fn fr100_lapor_masalah_cuma_draf() {
    // FR-100, SEC-40: an agent's report waits as a draft for the user (title + text, secrets masked, home = ~); nothing is sent
    let d = start("fr100");
    let mut ui = Cli::ui(&d);
    let g = env!("CARGO_BIN_EXE_gembala");
    let lapor = format!("g='{g}'; sleep 1; $g report 'Kartu izin nggak muncul' \"langkah: buka $HOME/x, token sk-ant-api03-abcdefghijklmnopqrstuvwxyz0123\" --screenshot; echo SELESAI-100; sleep 30");
    profiles(&d, &mut ui, &sh_profile("lapor", &lapor), "SELESAI-100");
    let k = ui.call("pane.create", json!({"profile": "lapor", "workspace": "w"}))["result"]["pane"].as_u64().unwrap();
    let out = ui.attach_until(k, &["SELESAI-100"]);
    assert!(out.contains("needs_review"), "{out}");
    let r = ui.call("msg.list", json!({}))["result"]["reports"][0].clone();
    assert_eq!(r["title"], "Kartu izin nggak muncul", "{r}");
    assert!(r["at"].as_u64().is_some(), "{r}");
    let body = r["body"].as_str().unwrap();
    assert!(body.contains("~/x") && !body.contains("sk-ant-api03-abcdef"), "{body}");
    let env = ui.call("report.env", json!({}))["result"].clone();
    assert!(env["daemon"].is_string() && env["log"].is_null() && env["screenshot"] == true, "{env}");
    assert_eq!(ui.call("report.env", json!({}))["result"]["screenshot"], false);
    assert_eq!(ui.call("report.discard", json!({"id": r["id"]}))["result"], json!({}));
    assert_eq!(ui.call("msg.list", json!({}))["result"]["reports"], json!([]));
}

/// FR-102: `gembala statusline` passes Claude's `rate_limits` to the daemon (numbers only) and runs the user's own
/// status line command with the same stdin, printing its output as is; `usage.list`/`usage.changed` carry one row per
/// login, Utama and an FR-61 account apart.
#[test]
fn fr102_statusline_dan_usage() {
    let home = std::env::temp_dir().join(format!("gbl-{}-home102", std::process::id()));
    let _ = std::fs::remove_dir_all(&home);
    std::fs::create_dir_all(home.join(".claude")).unwrap();
    // SEC-15 exception 3: only statusLine.command may be read; the other field must make no difference
    std::fs::write(home.join(".claude/settings.json"), r#"{"statusLine":{"type":"command","command":"/bin/cat"},"env":{"RAHASIA":"x"}}"#).unwrap();
    let d = start_env("fr102", 3600, &[("HOME", &home)]);
    let mut ui = Cli::ui(&d);
    let mut events = Cli::ui(&d);
    assert_eq!(ui.call("account.create", json!({"name": "Kantor"}))["result"]["id"], "kantor");
    let pane = ui.call("pane.create", json!({"rows": 40, "cols": 240}))["result"]["pane"].as_u64().unwrap();
    std::thread::sleep(Duration::from_secs(1));
    let payload = json!({"rate_limits": {"five_hour": {"used_percentage": 14, "resets_at": 1794380400}, "seven_day": {"used_percentage": 49, "resets_at": 1794380400}}, "model": {"id": "x"}});
    let file = d.dir.join("payload.json");
    std::fs::write(&file, payload.to_string()).unwrap();
    let g = env!("CARGO_BIN_EXE_gembala");
    let run = |ui: &mut Cli, dir: Option<&std::path::Path>, sum: &str, want: &str| {
        let env = dir.map(|k| format!("CLAUDE_CONFIG_DIR='{}' ", k.display())).unwrap_or_default();
        let cmd = format!("{env}'{g}' statusline < '{}'; echo; echo SELESAI-$((80+{sum}))\r", file.display());
        ui.call("pane.write", json!({"pane": pane, "data": B64.encode(cmd)}));
        ui.attach_until(pane, &[want])
    };

    let out = run(&mut ui, None, "2", "SELESAI-82");
    assert!(out.contains(&payload.to_string()), "output status line pengguna hilang: {out}");
    let e = next_event(&mut events, "usage.changed", Duration::from_secs(5));
    assert_eq!(e["params"]["rows"][0]["agent"], "claude", "{e}");
    let row = |r: &Value, login: &str| r["rows"].as_array().unwrap().iter().find(|x| x["login"] == login).cloned().unwrap();
    let r = ui.call("usage.list", json!({}))["result"].clone();
    let utama = row(&r, "utama");
    assert_eq!(utama["login_name"], "Utama", "{utama}");
    assert_eq!(utama["source"], "claude_statusline", "{utama}");
    assert_eq!(utama["limited"], false, "{utama}");
    let w = utama["windows"].clone();
    assert_eq!(w[0], json!({"kind": "5h", "used_pct": 14.0, "resets_at": 1794380400, "model": null}), "{w}");
    assert_eq!(w[1], json!({"kind": "week", "used_pct": 49.0, "resets_at": 1794380400, "model": null}), "{w}");

    // an FR-61 account is a row of its own; its settings.json is the same link from Utama
    let k = home.join(".claude-kantor");
    let out = run(&mut ui, Some(&k), "3", "SELESAI-83");
    assert!(out.contains(&payload.to_string()), "{out}");
    let r = ui.call("usage.list", json!({}))["result"].clone();
    let kantor = row(&r, "kantor");
    assert_eq!(kantor["agent"], "claude", "{kantor}");
    assert_eq!(kantor["login_name"], "Kantor", "{kantor}");
    // numbers only reach the daemon: a pane can't put free text in a row
    let bad = d.dir.join("bad.json");
    std::fs::write(&bad, r#"{"rate_limits":{"five_hour":{"used_percentage":"banyak"},"seven_day":{"used_percentage":null}}}"#).unwrap();
    let out = {
        let cmd = format!("'{g}' statusline < '{}'; echo SELESAI-$((80+4))\r", bad.display());
        ui.call("pane.write", json!({"pane": pane, "data": B64.encode(cmd)}));
        ui.attach_until(pane, &["SELESAI-84"])
    };
    assert_eq!(ui.call("usage.list", json!({}))["result"], r, "teks tidak masuk sebagai angka: {out}");
    let _ = std::fs::remove_dir_all(&home);
}

/// FR-86: `gembala close` closes a helper opened through the caller's own card at once; any other pane waits for the
/// user's card (`needs_review`), which is the only thing that closes it.
#[test]
fn fr86_tutup_pembantu() {
    let d = start("fr86");
    let mut ui = Cli::ui(&d);
    let g = env!("CARGO_BIN_EXE_gembala");
    let go = d.dir.join("go");
    // 4 Nov: `gembala send <pane> "/exit"` was the only way to close another pane, and it types text instead of closing.
    // Now it is a card for the user; the asking agent can `wait --reply` for the outcome.
    let minta = format!(
        "g='{g}'; sleep 1; $g send cat TUGAS; echo DIMINTA; while [ ! -e '{}' ]; do sleep 0.1; done; \
         $g close nggakada-9; $g close cat-2; i3=$($g close cat-3 | sed -n 's/.*\"id\":\"\\([^\"]*\\)\".*/\\1/p'); \
         $g close cat-1; echo SELESAI-86; $g wait --reply \"$i3\" --timeout 60; echo BALAS-86; sleep 30",
        go.display()
    );
    profiles(&d, &mut ui, &(sh_profile("cat", "stty raw -echo; cat -v") + &sh_profile("minta", &minta)), "SELESAI-86");
    let k = ui.call("pane.create", json!({"profile": "minta", "workspace": "w"}))["result"]["pane"].as_u64().unwrap();
    ui.attach_until(k, &["DIMINTA"]);
    let id = ui.call("msg.list", json!({}))["result"]["opens"][0]["id"].as_str().unwrap().to_string();
    let helper = ui.call("pane.create", json!({"profile": "cat", "workspace": "w"}))["result"]["pane"].as_u64().unwrap();
    let other = ui.call("pane.create", json!({"profile": "cat", "workspace": "w"}))["result"]["pane"].as_u64().unwrap();
    let third = ui.call("pane.create", json!({"profile": "cat", "workspace": "w"}))["result"]["pane"].as_u64().unwrap();
    assert_eq!(ui.call("open.approve", json!({"id": id, "pane": helper}))["result"]["result"], "queued");
    std::fs::write(&go, "").unwrap();
    let mut ui2 = Cli::ui(&d);
    let out = ui2.attach_until(k, &["SELESAI-86"]);
    // 4 Nov: a pane that isn't my helper is no longer refused, it waits for the user's card
    assert!(out.contains("no_such_pane") && out.contains("needs_review") && out.contains("\"closed\""), "{out}");
    let t0 = Instant::now();
    while ui.call("pane.list", json!({}))["result"].as_array().unwrap().contains(&json!(helper)) {
        assert!(t0.elapsed() < Duration::from_secs(5), "helper still open");
        std::thread::sleep(Duration::from_millis(100));
    }
    // the other two wait as cards: the target's status rides along and nothing was closed yet
    let closes = ui.call("msg.list", json!({}))["result"]["closes"].clone();
    let cards: Vec<(&str, &str)> = closes.as_array().into_iter().flatten().map(|c| (c["target"].as_str().unwrap_or(""), c["from"].as_str().unwrap_or(""))).collect();
    assert_eq!(cards, [("cat-2", "minta-1"), ("cat-3", "minta-1")], "{closes}");
    // approve = the user's ×: the pane goes; reject = it stays
    assert_eq!(ui.call("close.approve", json!({"id": closes[0]["id"]}))["result"]["result"], "closed");
    assert_eq!(ui.call("close.reject", json!({"id": closes[1]["id"]}))["result"]["result"], "rejected");
    assert_eq!(ui.call("close.reject", json!({"id": closes[1]["id"]}))["error"]["code"], "no_such_msg");
    assert_eq!(ui.call("msg.list", json!({}))["result"]["closes"], json!([]));
    let t0 = Instant::now();
    while ui.call("pane.list", json!({}))["result"].as_array().unwrap().contains(&json!(other)) {
        assert!(t0.elapsed() < Duration::from_secs(5), "approved pane still open");
        std::thread::sleep(Duration::from_millis(100));
    }
    assert!(ui.call("pane.list", json!({}))["result"].as_array().unwrap().contains(&json!(third)), "rejected pane was closed");
    // the asking agent's `wait --reply` gets the card's answer (it asked before the user decided)
    let out = ui2.attach_until(k, &["BALAS-86"]);
    assert!(out.contains("cat-3 was not closed: rejected_by_user"), "{out}");
}

/// FR-86: a close card the asker takes back (`cancel`) goes away, and one whose target pane closes first ends as
/// `target_gone` for the asker's `wait --reply` while the card leaves the list (it used to stay until clicked).
#[test]
fn fr86_close_card_cancel_and_target_gone() {
    let d = start("fr86b");
    let mut ui = Cli::ui(&d);
    let g = env!("CARGO_BIN_EXE_gembala");
    let go = d.dir.join("go86b");
    let minta = format!(
        "g='{g}'; sleep 2; \
         i1=$($g close cat-1 | sed -n 's/.*\"id\":\"\\([^\"]*\\)\".*/\\1/p'); \
         i2=$($g close cat-2 | sed -n 's/.*\"id\":\"\\([^\"]*\\)\".*/\\1/p'); echo SENT-86B; \
         while [ ! -e '{}' ]; do sleep 0.1; done; \
         $g cancel \"$i1\"; echo CANCEL-86B; $g wait --reply \"$i2\" --timeout 60; echo BALAS-86B; sleep 30",
        go.display()
    );
    profiles(&d, &mut ui, &(sh_profile("cat", "stty raw -echo; cat -v") + &sh_profile("minta", &minta)), "BALAS-86B");
    let k = ui.call("pane.create", json!({"profile": "minta", "workspace": "w"}))["result"]["pane"].as_u64().unwrap();
    let one = ui.call("pane.create", json!({"profile": "cat", "workspace": "w"}))["result"]["pane"].as_u64().unwrap();
    let two = ui.call("pane.create", json!({"profile": "cat", "workspace": "w"}))["result"]["pane"].as_u64().unwrap();
    let mut ui2 = Cli::ui(&d);
    ui2.attach_until(k, &["SENT-86B"]);
    let targets = |ui: &mut Cli| -> Vec<String> {
        let c = ui.call("msg.list", json!({}))["result"]["closes"].clone();
        c.as_array().into_iter().flatten().map(|c| c["target"].as_str().unwrap_or("").to_string()).collect()
    };
    assert_eq!(targets(&mut ui), ["cat-1", "cat-2"]);
    // the asker takes the first card back: it leaves the list and the pane stays
    std::fs::write(&go, "").unwrap();
    let out = ui2.attach_until(k, &["CANCEL-86B"]);
    assert!(out.contains("\"cancelled\""), "{out}");
    assert_eq!(targets(&mut ui), ["cat-2"]);
    assert!(ui.call("pane.list", json!({}))["result"].as_array().unwrap().contains(&json!(one)), "cancelled card closed its pane");
    // the user closes the second target by hand: its card goes and the asker hears target_gone
    ui.call("pane.close", json!({"pane": two}));
    let t0 = Instant::now();
    while !targets(&mut ui).is_empty() {
        assert!(t0.elapsed() < Duration::from_secs(5), "card of a closed pane still listed");
        std::thread::sleep(Duration::from_millis(100));
    }
    let out = ui2.attach_until(k, &["BALAS-86B"]);
    assert!(out.contains("cat-2 was not closed: target_gone"), "{out}");
}

/// FR-101: a helper may answer its owner, but cannot request another helper.
#[test]
fn fr101_pembantu_tidak_bisa_buka_pembantu() {
    let d = start("fr101");
    let mut ui = Cli::ui(&d);
    let g = env!("CARGO_BIN_EXE_gembala");
    let owner = format!("sleep 1; '{g}' send helper TUGAS; echo DIMINTA-101; sleep 30");
    let helper = format!("sleep 2; '{g}' send other TUGAS; echo SELESAI-101; sleep 30");
    profiles(&d, &mut ui, &(sh_profile("owner", &owner) + &sh_profile("helper", &helper) + &sh_profile("other", "sleep 30")), "SELESAI-101");
    let k = ui.call("pane.create", json!({"profile": "owner", "workspace": "w"}))["result"]["pane"].as_u64().unwrap();
    ui.attach_until(k, &["DIMINTA-101"]);
    let id = ui.call("msg.list", json!({}))["result"]["opens"][0]["id"].as_str().unwrap().to_string();
    let h = ui.call("pane.create", json!({"profile": "helper", "workspace": "w"}))["result"]["pane"].as_u64().unwrap();
    assert_eq!(ui.call("open.approve", json!({"id": id, "pane": h}))["result"]["result"], "queued");
    let mut reader = Cli::ui(&d);
    let out = reader.attach_until(h, &["SELESAI-101"]);
    assert!(out.contains("helper_cant_open"), "{out}");
    assert_eq!(ui.call("msg.list", json!({}))["result"]["opens"], json!([]));
}

/// Criterion 5: a message with ESC, CR, `\e[201~`, C1, and newlines = exactly one send (one Enter) at the target.
#[test]
fn kriteria_5_satu_kiriman() {
    let d = start("bus5");
    let mut ui = Cli::ui(&d);
    let g = env!("CARGO_BIN_EXE_gembala");
    let body = "a\\rb\\x1b[201~c\\xc2\\x9bd\\ne";
    let kirim = format!("sleep 4; '{g}' send cat-1 \"$(printf '{body}')\" --queue; echo SELESAI-K5; sleep 30");
    // target: raw-mode terminal, every control byte shows (cat -v): Enter = ^M
    profiles(&d, &mut ui, &(sh_profile("cat", "stty raw -echo; cat -v") + &sh_profile("kirim", &kirim)), "SELESAI-K5");
    let t = ui.call("pane.create", json!({"profile": "cat", "workspace": "w"}))["result"]["pane"].as_u64().unwrap();
    let k = ui.call("pane.create", json!({"profile": "kirim", "workspace": "w"}))["result"]["pane"].as_u64().unwrap();
    let out = ui.attach_until(k, &["SELESAI-K5"]);
    assert!(out.contains("accepted") || out.contains("queued"), "{out}");
    let mut ui2 = Cli::ui(&d);
    let got = ui2.attach_until(t, &["e^[[201~^M"]);
    assert_eq!(got.matches("^M").count(), 1, "tepat satu Enter: {got}");
    assert_eq!(got.matches("^[[201~").count(), 1, "penutup paste hanya milik daemon: {got}");
    assert!(!got.contains("M-^["), "C1 dibuang: {got}");
}

/// Criterion 8: two agents programmed to answer each other stop at hop 3.
#[test]
fn kriteria_8_berhenti_di_hop_3() {
    let d = start("bus8");
    let mut ui = Cli::ui(&d);
    let g = env!("CARGO_BIN_EXE_gembala");
    // each agent: read the incoming label, reply to the other with --reply-to, repeat
    let pingpong = |lawan: &str| {
        format!(
            "while IFS= read -r l; do id=$(printf '%s' \"$l\" | sed -n 's/.*· \\(msg_[a-z0-9]*\\)\\].*/\\1/p'); \
             [ -n \"$id\" ] || continue; IFS= read -r b; sleep 1; '{g}' send {lawan} balas --reply-to \"$id\" --queue; done"
        )
    };
    let toml = sh_profile("pa", &pingpong("pb-1")) + &sh_profile("pb", &pingpong("pa-1")) + &sh_profile("mulai", &format!("sleep 4; '{g}' send pa-1 mulai --queue; sleep 60"));
    profiles(&d, &mut ui, &toml, "mulai --queue");
    for prof in ["pa", "pb", "mulai"] {
        ui.call("pane.create", json!({"profile": prof, "workspace": "w"}));
    }
    let t0 = Instant::now();
    loop {
        let h = ui.call("msg.list", json!({}))["result"]["history"].to_string();
        if h.contains("hop_limit") {
            let sent = h.matches("\"kind\":\"sent\"").count();
            assert_eq!(sent, 4, "hop 0 sampai 3 terkirim, hop 4 ditolak: {h}");
            break;
        }
        assert!(t0.elapsed() < Duration::from_secs(60), "rantai tidak berhenti: {h}");
        std::thread::sleep(Duration::from_millis(300));
    }
}

/// Criterion 7: a fake API key printed on screen and included in a message isn't stored in any log or on disk.
#[test]
fn kriteria_7_key_tidak_ke_disk() {
    let d = start("bus7");
    let mut ui = Cli::ui(&d);
    let g = env!("CARGO_BIN_EXE_gembala");
    // the key is built when the script runs, so its text isn't in this test's own config.toml
    let key = "sk-ant-api03-PALSU$((1234567000+890))";
    let kirim = format!("echo {key}; sleep 4; '{g}' send diam-1 'pakai {key} ya' --queue; '{g}' read diam-1; echo SELESAI-K7; sleep 30");
    profiles(&d, &mut ui, &(sh_profile("diam", &format!("echo {key}; sleep 60")) + &sh_profile("kirim", &kirim)), "SELESAI-K7");
    ui.call("pane.create", json!({"profile": "diam", "workspace": "w"}));
    let k = ui.call("pane.create", json!({"profile": "kirim", "workspace": "w"}))["result"]["pane"].as_u64().unwrap();
    let out = ui.attach_until(k, &["SELESAI-K7"]);
    assert!(out.contains("[disamarkan]"), "read harus tersamar: {out}");
    ui.call("layout.save", json!({"layout": {"version": 1}}));
    std::thread::sleep(Duration::from_millis(500));
    fn walk(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            if e.path().is_dir() { walk(&e.path(), out) } else { out.push(e.path()) }
        }
    }
    let mut files = vec![];
    walk(&d.dir, &mut files);
    assert!(files.iter().any(|f| f.to_string_lossy().contains("audit-")), "log audit harus ada: {files:?}");
    for f in files {
        let bytes = std::fs::read(&f).unwrap_or_default();
        assert!(!String::from_utf8_lossy(&bytes).contains("PALSU1234567890"), "key bocor ke {}", f.display());
    }
}

/// FR-8 + SEC-21: status subscriptions only for panes in the same workspace.
#[test]
fn langganan_status_per_workspace() {
    let d = start("sub");
    let mut ui = Cli::ui(&d);
    let g = env!("CARGO_BIN_EXE_gembala");
    let toml = sh_profile("lihat", &format!("'{g}' watch"))
        + &sh_profile("sini", "sleep 5; printf 'Lanjut? (y/n) '; sleep 60")
        + &sh_profile("sana", "sleep 5; printf 'Lanjut? (y/n) '; sleep 60");
    profiles(&d, &mut ui, &toml, "watch");
    let w = ui.call("pane.create", json!({"profile": "lihat", "workspace": "w1"}))["result"]["pane"].as_u64().unwrap();
    ui.call("pane.create", json!({"profile": "sini", "workspace": "w1"}));
    ui.call("pane.create", json!({"profile": "sana", "workspace": "w2"}));
    let out = ui.attach_until(w, &["\"name\":\"sini-1\",\"reason\":\"\",\"shell\":false,\"status\":\"blocked\""]);
    assert!(out.contains("\"name\":\"sini-1\",\"reason\":\"\",\"shell\":false,\"status\":\"blocked\""), "{out}");
    std::thread::sleep(Duration::from_secs(1));
    let mut ui2 = Cli::ui(&d);
    let all = ui2.attach_until(w, &["tidak-ada"]);
    assert!(!all.contains("sana-1"), "workspace lain tidak boleh terlihat: {all}");
}

/// TECH 18 lead 7: a message still waiting for the user's card was never shown to its recipient, so a guessed id can't be answered.
#[test]
fn balasan_ke_pesan_menunggu_kartu_ditolak() {
    let d = start("balaskartu");
    let mut ui = Cli::ui(&d);
    let g = env!("CARGO_BIN_EXE_gembala");
    let script = |name: &str| format!("stty -echo; '{g}' token > '{}/{}.token'; cat", d.dir.display(), name);
    let toml = sh_profile("kirim", &script("a")) + &sh_profile("terima", &script("b")) + "policy = \"confirm\"\n";
    profiles(&d, &mut ui, &toml, "b.token");
    ui.call("pane.create", json!({"profile":"kirim", "workspace":"w"}));
    ui.call("pane.create", json!({"profile":"terima", "workspace":"w"}));
    let client = |name: &str| {
        let path = d.dir.join(format!("{name}.token"));
        let deadline = Instant::now() + Duration::from_secs(10);
        let token = loop {
            if let Ok(t) = std::fs::read_to_string(&path) && !t.trim().is_empty() { break t; }
            assert!(Instant::now() < deadline, "token missing");
            std::thread::sleep(Duration::from_millis(20));
        };
        let mut c = Cli::connect(&d, "pane.sock");
        assert_eq!(c.call("hello", json!({"proto":1,"client":"cli","token":token.trim()}))["result"]["proto"], 1);
        c
    };
    let (mut a, mut b) = (client("a"), client("b"));
    for c in [&mut a, &mut b] {
        assert!(c.call("hook", json!({"agent":"omp","status":"idle"})).get("result").is_some());
    }
    std::thread::sleep(Duration::from_millis(600));
    let r = a.call("send", json!({"to":"terima-1","body":"task","queue":true}));
    assert_eq!(r["result"]["reason"], "needs_confirmation", "{r}");
    let id = r["result"]["id"].as_str().unwrap();
    let r = b.call("reply", json!({"msg_id":id,"body":"jawaban"}));
    assert_eq!(r["error"]["code"], "not_allowed", "{r}");
}

/// SEC-12/17: `wait --pattern` sees the redacted screen like `read`, and a zero timeout still costs about a second.
#[test]
fn wait_pattern_tidak_jadi_oracle() {
    let d = start("oracle");
    let mut ui = Cli::ui(&d);
    let g = env!("CARGO_BIN_EXE_gembala");
    let key = "sk-ant-api03-PALSU$((1234567000+890))";
    let uji = format!(
        // the binary path once, in a variable: a profile arg is capped at 500 characters and a long checkout path overflowed it
        "g='{g}'; sleep 3; $g wait diam-1 --pattern PALSU1234567890 --timeout 1; $g wait diam-1 --pattern 'disamarkan' --timeout 1; \
         a=$(date +%s); $g wait diam-1 --pattern TIDAK-ADA --timeout 0; echo LAMA=$(($(date +%s)-a)); echo SELESAI-O; sleep 30"
    );
    let toml = sh_profile("diam", &format!("echo {key}; sleep 60")) + &sh_profile("uji", &uji);
    profiles(&d, &mut ui, &toml, "SELESAI-O");
    ui.call("pane.create", json!({"profile": "diam", "workspace": "w"}));
    let k = ui.call("pane.create", json!({"profile": "uji", "workspace": "w"}))["result"]["pane"].as_u64().unwrap();
    let out = ui.attach_until(k, &["SELESAI-O"]);
    let (first, rest) = out.split_once("timeout").unwrap_or((&out, ""));
    assert!(!first.contains("matched"), "pattern ke teks mentah: {out}");
    assert!(rest.contains("matched"), "pattern ke teks tersamar harus cocok: {out}");
    let lama: u64 = out.split("LAMA=").nth(1).and_then(|x| x.split(|c: char| !c.is_ascii_digit()).next()).and_then(|x| x.parse().ok()).expect(&out);
    assert!(lama >= 1, "timeout 0 harus tetap menunggu ~1 detik: {lama} {out}");
}

/// SEC-21: a running `wait --pattern` asks again whether the target may still be read (the user switches `readable` off),
/// and `send` to a plain shell pane is rejected on its own (not left to the empty status).
#[test]
fn wait_cek_ulang_akses_dan_send_ke_shell() {
    let d = start("wait-acl");
    let mut ui = Cli::ui(&d);
    let g = env!("CARGO_BIN_EXE_gembala");
    let b = ui.call("pane.create", json!({"workspace": "w", "cmd": "sleep 60"}))["result"].clone();
    let name = b["name"].as_str().unwrap().to_string();
    ui.call("pane.readable", json!({"pane": b["pane"], "on": true}));
    let uji = format!(
        "g='{g}'; sleep 2; echo KIRIM:$($g send {name} hai); $g wait {name} --pattern TIDAK-ADA-DI-LAYAR --timeout 20; echo SELESAI-W; sleep 30"
    );
    profiles(&d, &mut ui, &sh_profile("uji", &uji), "SELESAI-W");
    let k = ui.call("pane.create", json!({"profile": "uji", "workspace": "w"}))["result"]["pane"].as_u64().unwrap();
    // the send is done and the wait loop is running (a slow runner starts the profile pane late)
    ui.attach_until(k, &["KIRIM:"]);
    std::thread::sleep(Duration::from_secs(2));
    ui.call("pane.readable", json!({"pane": b["pane"], "on": false}));
    let out = ui.attach_until(k, &["SELESAI-W"]);
    assert!(out.contains("KIRIM:") && out.contains("target_unknown"), "{out}");
    assert!(out.contains("acl_denied") && !out.contains("\"timeout\":true"), "{out}");
}

/// SEC-3 fallback: a process detached from the pane session is only recognized through a profile token `token = true`;
/// the token is redacted in `read` (SEC-12).
#[test]
fn token_cadangan() {
    let d = start("token");
    let mut ui = Cli::ui(&d);
    let g = env!("CARGO_BIN_EXE_gembala");
    // setsid + a subshell that exits right away = the process leaves the pane session and tree (parent becomes launchd), like a tmux server
    let lepas = format!("sleep 1; (perl -e 'use POSIX; POSIX::setsid(); sleep 1; exec @ARGV' '{g}' status &); sleep 3; echo; echo TOKEN=$GEMBALA_TOKEN; echo SELESAI-T; sleep 30");
    let toml = sh_profile("bertoken", &lepas) + "token = true\n" + &sh_profile("tanpa", &lepas);
    profiles(&d, &mut ui, &toml, "SELESAI-T");
    let a = ui.call("pane.create", json!({"profile": "bertoken", "workspace": "w"}))["result"]["pane"].as_u64().unwrap();
    let b = ui.call("pane.create", json!({"profile": "tanpa", "workspace": "w"}))["result"]["pane"].as_u64().unwrap();
    let out_a = ui.attach_until(a, &["SELESAI-T"]);
    let mut ui2 = Cli::ui(&d);
    let out_b = ui2.attach_until(b, &["SELESAI-T"]);
    assert!(out_a.contains("\"me\":\"bertoken-1\""), "{out_a}");
    assert!(out_b.contains("not_a_pane"), "{out_b}");
    // the token isn't read by other agents
    let token: String = out_a.split("TOKEN=").nth(1).unwrap_or_default().chars().take(32).collect();
    assert_eq!(token.len(), 32, "{out_a}");
    let read_script = format!("sleep 1; '{g}' read bertoken-1 -n 50; echo SELESAI-R; sleep 30");
    profiles(&d, &mut ui, &(sh_profile("bertoken", &lepas) + "token = true\n" + &sh_profile("baca", &read_script)), "SELESAI-R");
    let r = ui.call("pane.create", json!({"profile": "baca", "workspace": "w"}))["result"]["pane"].as_u64().unwrap();
    let mut ui3 = Cli::ui(&d);
    let read = ui3.attach_until(r, &["SELESAI-R"]);
    assert!(read.contains("TOKEN=[disamarkan]") && !read.contains(&token), "{read}");
}

/// SEC-3: a process that creates a new session but still descends from the pane shell (e.g. Claude Code's Bash tool) is recognized without a token.
#[test]
fn sesi_baru_masih_anak_pane() {
    let d = start("anak");
    let mut ui = Cli::ui(&d);
    let g = env!("CARGO_BIN_EXE_gembala");
    let script = format!("sleep 1; perl -e 'use POSIX; POSIX::setsid(); exec @ARGV' '{g}' status; echo; echo SELESAI-A; sleep 30");
    profiles(&d, &mut ui, &sh_profile("anak", &script), "SELESAI-A");
    let a = ui.call("pane.create", json!({"profile": "anak", "workspace": "w"}))["result"]["pane"].as_u64().unwrap();
    let out = ui.attach_until(a, &["SELESAI-A"]);
    assert!(out.contains("\"me\":\"anak-1\""), "{out}");
}

/// SEC-5: skip-permission flags not visible in the profile (wrapped in a script) are still read from the process arguments.
#[test]
fn lewati_izin_dari_argumen_proses() {
    let d = start("yolo");
    let mut ui = Cli::ui(&d);
    let g = env!("CARGO_BIN_EXE_gembala");
    let toml = sh_profile("nekat", "exec perl -e 'sleep 60' -- --yolo")
        + &sh_profile("kirim", &format!("sleep 4; '{g}' send nekat-1 halo; echo SELESAI-Y; sleep 30"));
    profiles(&d, &mut ui, &toml, "SELESAI-Y");
    ui.call("pane.create", json!({"profile": "nekat", "workspace": "w"}));
    let k = ui.call("pane.create", json!({"profile": "kirim", "workspace": "w"}))["result"]["pane"].as_u64().unwrap();
    let out = ui.attach_until(k, &["SELESAI-Y"]);
    assert!(out.contains("needs_confirmation"), "{out}");
}

/// FR-74, SEC-27: recipes are approved by bytes; an edit outside the app, or a stale hash, cancels the approval.
#[test]
fn resep_disetujui_per_isi() {
    let d = start_with_agents("resep");
    let mut ui = Cli::ui(&d);
    let rows = ui.call("recipe.list", json!({}))["result"].clone();
    assert_eq!(rows.as_array().map(Vec::len), Some(2), "{rows}");
    assert!(rows.as_array().unwrap().iter().all(|r| r["status"] == "needs_approval"), "{rows}");
    let got = ui.call("recipe.get", json!({"id": "fitur-baru"}))["result"].clone();
    let h = got["hash"].as_str().unwrap().to_string();
    assert_eq!(ui.call("recipe.approve", json!({"id": "fitur-baru", "hash": "00"}))["result"]["error"], "recipe_changed");
    assert_eq!(ui.call("recipe.approve", json!({"id": "fitur-baru", "hash": h}))["result"], json!({}));
    assert_eq!(ui.call("recipe.get", json!({"id": "fitur-baru"}))["result"]["status"], "approved");
    let file = d.dir.join("cfg/recipes/fitur-baru.toml");
    std::fs::write(&file, format!("{}# edited outside\n", got["text"].as_str().unwrap())).unwrap();
    assert_eq!(ui.call("recipe.get", json!({"id": "fitur-baru"}))["result"]["status"], "changed");
    assert_eq!(ui.call("recipe.get", json!({"id": "../x"}))["result"]["error"], "recipe_id");
    let v = ui.call("recipe.validate", json!({"text": "[[step]]\nid = \"a\"\n"}))["result"].clone();
    assert_eq!(v["errors"][0]["code"], "no_agent", "{v}");
    assert_eq!(ui.call("recipe.delete", json!({"id": "fitur-baru"}))["result"], json!({}));
    assert!(!file.exists());
}

/// 3b B1: the builder gets cards and templates, renders a recipe for review without touching the file, and saves only
/// the render whose hash the review showed.
#[test]
fn b1_builder_render_dan_simpan() {
    let d = start_with_agents("b1");
    let mut ui = Cli::ui(&d);
    let lib = ui.call("recipe.library", json!({}))["result"].clone();
    assert_eq!(lib["steps"].as_array().map(Vec::len), Some(9), "{lib}");
    assert_eq!(lib["templates"][2]["id"], "review-pr", "{lib}");
    assert_eq!(lib["agents"].as_array().unwrap().iter().find(|a| a["agent"] == "omp").unwrap()["flags"]["cost"], true);
    ui.call("recipe.list", json!({}));
    let full = ui.call("recipe.get", json!({"id": "perbaiki-bug"}))["result"]["full"].clone();
    let mut r = full.clone();
    r["steps"].as_array_mut().unwrap().retain(|s| s["id"] != "test");
    let v = ui.call("recipe.render", json!({"id": "perbaiki-bug", "recipe": r}))["result"].clone();
    assert!(v["errors"] == json!([]) && !v["text"].as_str().unwrap().contains("id = \"test\""), "{v}");
    let file = d.dir.join("cfg/recipes/perbaiki-bug.toml");
    assert!(std::fs::read_to_string(&file).unwrap().contains("id = \"test\""));
    assert_eq!(ui.call("recipe.save", json!({"id": "perbaiki-bug", "hash": "00"}))["result"]["error"], "recipe_changed");
    assert_eq!(ui.call("recipe.save", json!({"id": "perbaiki-bug", "hash": v["hash"]}))["result"], json!({}));
    let got = ui.call("recipe.get", json!({"id": "perbaiki-bug"}))["result"].clone();
    assert_eq!((got["status"].clone(), got["text"].clone()), (json!("approved"), v["text"].clone()));
}

/// Another process writes it: a fork in a test thread keeps a file this process has open, and running it then fails with
/// "Text file busy" (Linux; same as `test_script` in profile.rs).
fn script(path: &std::path::Path, body: &str) {
    let mut sh = Command::new("/bin/sh").args(["-c", "cat > \"$0\" && chmod 700 \"$0\""]).arg(path).stdin(std::process::Stdio::piped()).spawn().unwrap();
    sh.stdin.take().unwrap().write_all(body.as_bytes()).unwrap();
    assert!(sh.wait().unwrap().success());
}

fn wait_state(ui: &mut Cli, run: &str, want: &[&str]) -> Value {
    let t0 = Instant::now();
    loop {
        let s = ui.call("harness.state", json!({"run": run}))["result"].clone();
        if want.contains(&s["state"].as_str().unwrap_or_default()) {
            return s;
        }
        assert!(t0.elapsed() < Duration::from_secs(60), "state {want:?} not reached: {s}");
        std::thread::sleep(Duration::from_millis(300));
    }
}

/// FR-16/17, SEC-30: a recipe runs Plan -> Test -> Ship on fake agents. The first agent dies and the stage moves to
/// the next one, the driven pane refuses other senders, the shell stage judges by exit code, and Ship waits for the user.
#[test]
fn harness_runs_a_recipe_with_fallback_and_a_gate() {
    let d = start_with_agents("harness1");
    let mut ui = Cli::ui(&d);
    let g = env!("CARGO_BIN_EXE_gembala");
    let cfg = d.dir.join("cfg");
    std::fs::create_dir_all(cfg.join("recipes")).unwrap();
    std::fs::set_permissions(&cfg, std::os::unix::fs::PermissionsExt::from_mode(0o700)).unwrap();
    // claude: starts, then dies before doing anything. omp: reads the stage message, writes the result, replies
    script(&cfg.join("die-claude.sh"), &format!("#!/bin/sh\n'{g}' hook claude start </dev/null\nsleep 1\nexit 1\n"));
    script(
        &cfg.join("worker-omp.sh"),
        &format!(
            "#!/bin/sh\n'{g}' hook omp end </dev/null\nIFS= read -r l; id=$(printf '%s' \"$l\" | sed -n 's/.*· \\(msg_[a-z0-9]*\\)\\].*/\\1/p')\nout=''\n\
             while IFS= read -r b; do case \"$b\" in *'Write your result to '*) out=$(printf '%s' \"$b\" | sed -n 's/.*to \"\\(.*\\)\"\\..*/\\1/p');; *'When you are done'*) break;; esac; done\n\
             '{g}' hook omp start </dev/null\nsleep 1\necho plan > \"$out\"\n'{g}' reply \"$id\" done\n'{g}' hook omp end </dev/null\nsleep 60\n"
        ),
    );
    let toml = format!(
        "[[profile]]\nid = \"claude\"\ncommand = {}\n[[profile]]\nid = \"omp\"\ncommand = {}\n",
        json!(cfg.join("die-claude.sh")),
        json!(cfg.join("worker-omp.sh"))
    );
    profiles(&d, &mut ui, &toml, "worker-omp");
    std::fs::write(
        cfg.join("recipes/t.toml"),
        "[[step]]\nid = \"plan\"\nagents = [\"claude\", \"omp\"]\noutput = \"plan.md\"\ntimeout = \"60s\"\n[[step]]\nid = \"test\"\nkind = \"check\"\nshell = true\n[[step]]\nid = \"ship\"\nhuman = true\n",
    )
    .unwrap();
    let repo = d.dir.join("repo");
    std::fs::create_dir_all(&repo).unwrap();
    assert!(std::process::Command::new("git").args(["init", "-q"]).current_dir(&repo).status().unwrap().success());
    let params = json!({"recipe": "t", "request": "make a plan", "cwd": repo, "workspace": "w", "test": "true"});

    // unapproved: the dialog is told why, and start refuses
    let pf = ui.call("harness.preflight", params.clone())["result"].clone();
    assert_eq!(pf["ok"], false, "{pf}");
    assert_eq!(ui.call("harness.start", params.clone())["result"]["error"], "preflight");
    let h = ui.call("recipe.get", json!({"id": "t"}))["result"]["hash"].as_str().unwrap().to_string();
    ui.call("recipe.approve", json!({"id": "t", "hash": h}));
    let pf = ui.call("harness.preflight", params.clone())["result"].clone();
    assert_eq!(pf["ok"], true, "{pf}");

    let s = ui.call("harness.start", params.clone())["result"].clone();
    let run = s["run"].as_str().unwrap_or_else(|| panic!("{s}")).to_string();
    // one run per workspace
    assert_eq!(ui.call("harness.start", params.clone())["result"]["args"]["check"], "no_other_run");

    // the shell stage and the gate are reached after claude died and omp did the stage
    let s = wait_state(&mut ui, &run, &["gate", "halted"]);
    assert_eq!(s["state"], "gate", "{s}");
    assert_eq!(s["gate"], 2, "{s}");
    let trace: Vec<&str> = s["trace"].as_array().unwrap().iter().filter_map(|e| e["code"].as_str()).collect();
    assert!(trace.contains(&"exit") && trace.contains(&"shell_pass"), "{trace:?}");
    assert!(s["steps"][0]["pane_name"].as_str().unwrap().starts_with("omp"), "{s}");
    assert!(cfg.join("harness").join(&run).join("artefak/plan.md").exists());
    assert!(cfg.join("harness").join(&run).join("artefak/permintaan.md").exists());

    // FR-17: the pane that did the work is still held; the user's own message is refused
    let pane = s["steps"][0]["pane"].as_u64().unwrap();
    assert_eq!(ui.call("msg.send", json!({"to": pane, "body": "hi"}))["error"]["code"], "driver_locked");
    // not at a gate = no gate; Ship only moves when the user says so
    assert_eq!(ui.call("harness.gate", json!({"run": run}))["result"]["state"], "done");
    let s = wait_state(&mut ui, &run, &["done"]);
    assert_eq!(s["state"], "done");
    assert_ne!(ui.call("msg.send", json!({"to": pane, "body": "hi", "force": true}))["error"]["code"], "driver_locked");
    // FR-86: a run that went all the way closes its stage panes, the dead claude pane the fallback replaced too
    let opened: Vec<u64> = s["panes"].as_array().unwrap().iter().filter_map(Value::as_u64).collect();
    assert!(opened.len() == 2 && opened.contains(&pane), "{s}");
    for p in opened {
        gone(&mut ui, p);
    }
    // a finished run can be read again from its saved row
    assert_eq!(ui.call("harness.state", json!({"run": run}))["result"]["state"], "done");

    // FR-99 P3 `harness.artifact`: only a file the run's own recipe lists, as text, cut at 256 KB, secrets masked
    let art = cfg.join("harness").join(&run).join("artefak");
    std::fs::write(art.join("plan.md"), "plan ghp_abcdefghijklmnopqrstuvwxyz0123456789\n").unwrap();
    let r = ui.call("harness.artifact", json!({"run": run, "name": "plan.md"}))["result"].clone();
    assert!(r["text"].as_str().unwrap().starts_with("plan ") && !r["text"].as_str().unwrap().contains("ghp_abc") && r["truncated"] == false, "{r}");
    for bad in ["permintaan.md", "../run.json", "../../cfg", "jejak.md", ".x", "plan.md/x"] {
        assert_eq!(ui.call("harness.artifact", json!({"run": run, "name": bad}))["error"]["code"], "no_such_artifact", "{bad}");
    }
    assert!(ui.call("harness.artifact", json!({"run": "../x", "name": "plan.md"}))["error"].is_object());
    std::fs::write(art.join("plan.md"), "x".repeat(300 << 10)).unwrap();
    let r = ui.call("harness.artifact", json!({"run": run, "name": "plan.md"}))["result"].clone();
    assert!(r["truncated"] == true && r["text"].as_str().unwrap().len() == 256 << 10, "truncated");

    // FR-99 P3 `harness.restart`: same recipe, request, folder and test command, begins at the chosen stage with the earlier outputs
    let s = ui.call("harness.restart", json!({"run": run, "from": 1}))["result"].clone();
    let run2 = s["run"].as_str().unwrap_or_else(|| panic!("{s}")).to_string();
    assert_ne!(run2, run);
    assert_eq!(s["trace"][0]["code"], "restart", "{s}");
    let s = wait_state(&mut ui, &run2, &["gate", "halted"]);
    assert_eq!((s["state"].clone(), s["gate"].clone()), (json!("gate"), json!(2)), "{s}");
    assert!(cfg.join("harness").join(&run2).join("artefak/plan.md").exists());
    assert_eq!(std::fs::read_to_string(cfg.join("harness").join(&run2).join("artefak/permintaan.md")).unwrap(), "make a plan");
    // FR-99 P3 `skip_shell`: no test command and the user said skip it = the Test stage is dropped instead of refused
    let none = json!({"recipe": "t", "request": "make a plan", "cwd": repo, "workspace": "w2", "test": ""});
    assert_eq!(ui.call("harness.preflight", none.clone())["result"]["ok"], false);
    let mut skip = none.clone();
    skip["skip_shell"] = json!(true);
    assert_eq!(ui.call("harness.preflight", skip)["result"]["ok"], true);
    // a live run cannot be restarted; Ship is no place to begin
    assert_eq!(ui.call("harness.restart", json!({"run": run2}))["error"]["code"], "run_active");
    ui.call("harness.stop", json!({"run": run2}));
    wait_state(&mut ui, &run2, &["halted"]);
    assert_eq!(ui.call("harness.restart", json!({"run": run2, "from": 2}))["error"]["code"], "bad_params");
}

/// 3b B4 + B5 (criterion 13, last sentence): a stage described in words goes through `recipe.step_draft_*`, the recipe the
/// builder holds is rendered, saved with the reviewed hash and run on fake agents; the order the daemon runs the stages in
/// is the order of the cards on screen (here: the custom stage dragged before Plan), and Ship still waits for the user.
#[test]
fn harness_runs_the_recipe_the_builder_made_in_screen_order() {
    let d = start_with_agents("harness-b5");
    let mut ui = Cli::ui(&d);
    let g = env!("CARGO_BIN_EXE_gembala");
    let cfg = d.dir.join("cfg");
    std::fs::create_dir_all(cfg.join("recipes")).unwrap();
    std::fs::set_permissions(cfg.join("recipes"), std::os::unix::fs::PermissionsExt::from_mode(0o700)).unwrap(); // the daemon refuses to write into a wider folder
    std::fs::set_permissions(&cfg, std::os::unix::fs::PermissionsExt::from_mode(0o700)).unwrap();
    script(
        &cfg.join("worker-omp.sh"),
        &format!(
            "#!/bin/sh\n'{g}' hook omp end </dev/null\nIFS= read -r l; id=$(printf '%s' \"$l\" | sed -n 's/.*· \\(msg_[a-z0-9]*\\)\\].*/\\1/p')\nout=''\n\
             while IFS= read -r b; do case \"$b\" in *'Write your result to '*) out=$(printf '%s' \"$b\" | sed -n 's/.*to \"\\(.*\\)\"\\..*/\\1/p');; *'When you are done'*) break;; esac; done\n\
             '{g}' hook omp start </dev/null\nsleep 1\necho done > \"$out\"\n'{g}' reply \"$id\" done\n'{g}' hook omp end </dev/null\nsleep 60\n"
        ),
    );
    let toml = format!("{}[[profile]]\nid = \"omp\"\ncommand = {}\n", sh_profile("cat", "stty raw -echo; cat -v"), json!(cfg.join("worker-omp.sh")));
    profiles(&d, &mut ui, &toml, "worker-omp");

    // "Tahap kustom": the need goes to the agent pane, the draft it writes is checked (a foreign key is refused, then a good one fills the card)
    let t = ui.call("pane.create", json!({"profile": "cat", "workspace": "w"}))["result"]["pane"].as_u64().unwrap();
    let r = ui.call("recipe.step_draft_new", json!({"pane": t, "need": "cek desain UI, jangan ubah file"}))["result"].clone();
    let (draft, path) = (r["draft"].as_str().unwrap().to_string(), r["path"].as_str().unwrap().to_string());
    let shown = ui.attach_until(t, &["cek desain UI", "draft written"]);
    assert!(shown.contains(" from user]") && shown.contains(&draft), "{shown}");
    assert_eq!(ui.call("recipe.step_draft_get", json!({"draft": draft}))["result"]["exists"], false);
    std::fs::write(&path, r#"{"name":"Audit UI","kind":"work","instruction":"Cek diff.","output":"desain.md","pass":"file","shell":true}"#).unwrap();
    let got = ui.call("recipe.step_draft_get", json!({"draft": draft}))["result"].clone();
    assert!(got["step"].is_null() && got["errors"][0]["code"] == "step_draft_key", "{got}");
    std::fs::write(&path, r#"{"name":"Audit UI","kind":"work","instruction":"Cek diff.","output":"desain.md","pass":"file"}"#).unwrap();
    let got = ui.call("recipe.step_draft_get", json!({"draft": draft}))["result"].clone();
    assert_eq!(got["errors"], json!([]), "{got}");
    let f = got["step"].clone();

    // what the builder sends: the custom card (Kustom defaults) dragged before Plan, Ship last
    let lib = ui.call("recipe.library", json!({}))["result"].clone();
    let card = |id: &str| lib["steps"].as_array().unwrap().iter().find(|s| s["id"] == id).unwrap_or_else(|| panic!("{lib}")).clone();
    let mut plan = card("plan");
    plan["agents"] = json!(["omp"]);
    plan["model"] = json!("");
    plan["effort"] = json!("");
    plan["inputs"] = json!([]);
    plan["output"] = json!("plan.md");
    plan["pass"] = json!("file");
    plan["timeout_secs"] = json!(60);
    let custom = json!({"id": "tahap-audit-ui", "kind": f["kind"], "name": f["name"], "need": "cek desain UI, jangan ubah file", "instruction": f["instruction"],
        "agents": ["omp"], "model": "", "models": {}, "effort": "", "output": f["output"], "inputs": [], "pass": f["pass"], "timeout_secs": 60,
        "gate": false, "human": false, "shell": false, "max_cost": null});
    let mut recipe = lib["templates"][0]["recipe"].clone();
    recipe["name"] = json!("Dari builder");
    recipe["steps"] = json!([custom, plan, card("ship")]);
    let r = ui.call("recipe.render", json!({"id": "dari-builder", "recipe": recipe}))["result"].clone();
    assert_eq!(r["errors"], json!([]), "{r}");
    let text = r["text"].as_str().unwrap();
    let at = |id: &str| text.find(&format!("id = \"{id}\"")).unwrap_or_else(|| panic!("{text}"));
    assert!(at("tahap-audit-ui") < at("plan") && at("plan") < at("ship"), "{text}");
    assert!(text.contains("need = \"cek desain UI"), "{text}");
    assert_eq!(ui.call("recipe.save", json!({"id": "dari-builder", "hash": r["hash"]}))["result"], json!({}));
    assert_eq!(ui.call("recipe.get", json!({"id": "dari-builder"}))["result"]["status"], "approved");

    let repo = d.dir.join("repo");
    std::fs::create_dir_all(&repo).unwrap();
    assert!(std::process::Command::new("git").args(["init", "-q"]).current_dir(&repo).status().unwrap().success());
    let s = ui.call("harness.start", json!({"recipe": "dari-builder", "request": "cek UI", "cwd": repo, "workspace": "w", "test": "true"}))["result"].clone();
    let run = s["run"].as_str().unwrap_or_else(|| panic!("{s}")).to_string();
    let s = wait_state(&mut ui, &run, &["gate", "halted"]);
    assert_eq!(s["state"], "gate", "{s}");
    // the daemon runs the cards in the order of the screen, one pass each, and stops at Ship
    let ids: Vec<&str> = s["steps"].as_array().unwrap().iter().filter_map(|x| x["id"].as_str()).collect();
    assert_eq!(ids, ["tahap-audit-ui", "plan", "ship"], "{s}");
    // Plan's own gate (a library card has one) holds the run before Ship
    assert_eq!(s["gate"], 1, "{s}");
    let passed: Vec<u64> = s["trace"].as_array().unwrap().iter().filter(|e| e["code"] == "pass").filter_map(|e| e["step"].as_u64()).collect();
    assert_eq!(passed, [0, 1], "{s}");
    let art = cfg.join("harness").join(&run).join("artefak");
    assert!(art.join("desain.md").exists() && art.join("plan.md").exists());
    // approving Plan moves straight to Ship's gate: the last card, waiting for the user
    let s = ui.call("harness.gate", json!({"run": run}))["result"].clone();
    assert_eq!((s["state"].as_str(), s["gate"].as_u64()), (Some("gate"), Some(2)), "{s}");
    assert_eq!(ui.call("harness.gate", json!({"run": run}))["result"]["state"], "done");
}

fn gone(ui: &mut Cli, pane: u64) {
    let t0 = Instant::now();
    while ui.call("pane.info", json!({"pane": pane}))["error"]["code"] != "no_such_pane" {
        assert!(t0.elapsed() < Duration::from_secs(10), "pane {pane} is still open");
        std::thread::sleep(Duration::from_millis(200));
    }
}

/// FR-27, SEC-31, T-17: with the recipe's saver on, a failing Test writes test.ringkas.log with the error line and the
/// exit code; the stage verdict still comes from the exit code.
#[test]
fn harness_saver_writes_the_reduced_test_log() {
    let d = start_with_agents("harness3");
    let mut ui = Cli::ui(&d);
    let g = env!("CARGO_BIN_EXE_gembala");
    let cfg = d.dir.join("cfg");
    std::fs::create_dir_all(cfg.join("recipes")).unwrap();
    std::fs::set_permissions(&cfg, std::os::unix::fs::PermissionsExt::from_mode(0o700)).unwrap();
    script(
        &cfg.join("worker-omp.sh"),
        &format!(
            "#!/bin/sh\n'{g}' hook omp end </dev/null\nIFS= read -r l; id=$(printf '%s' \"$l\" | sed -n 's/.*· \\(msg_[a-z0-9]*\\)\\].*/\\1/p')\nout=''\n\
             while IFS= read -r b; do case \"$b\" in *'Write your result to '*) out=$(printf '%s' \"$b\" | sed -n 's/.*to \"\\(.*\\)\"\\..*/\\1/p');; *'When you are done'*) break;; esac; done\n\
             '{g}' hook omp start </dev/null\nsleep 1\necho plan > \"$out\"\n'{g}' reply \"$id\" done\n'{g}' hook omp end </dev/null\nsleep 60\n"
        ),
    );
    profiles(&d, &mut ui, &format!("[[profile]]\nid = \"omp\"\ncommand = {}\n", json!(cfg.join("worker-omp.sh"))), "worker-omp");
    std::fs::write(
        cfg.join("recipes/t.toml"),
        "token_saver = true\n[[step]]\nid = \"plan\"\nagents = [\"omp\"]\noutput = \"plan.md\"\ntimeout = \"60s\"\n[[step]]\nid = \"test\"\nkind = \"check\"\nshell = true\n[[step]]\nid = \"ship\"\nhuman = true\n",
    )
    .unwrap();
    let repo = d.dir.join("repo");
    std::fs::create_dir_all(&repo).unwrap();
    assert!(std::process::Command::new("git").args(["init", "-q"]).current_dir(&repo).status().unwrap().success());
    let h = ui.call("recipe.get", json!({"id": "t"}))["result"]["hash"].as_str().unwrap().to_string();
    ui.call("recipe.approve", json!({"id": "t", "hash": h}));
    let test = "i=0; while [ $i -lt 300 ]; do echo baris-$i; i=$((i+1)); done; echo 'FAIL: boom'; exit 3";
    let s = ui.call("harness.start", json!({"recipe": "t", "request": "x", "cwd": repo, "workspace": "w", "test": test}))["result"].clone();
    let run = s["run"].as_str().unwrap_or_else(|| panic!("{s}")).to_string();
    let ringkas = cfg.join("harness").join(&run).join("artefak/test.ringkas.log");
    let t0 = Instant::now();
    while !ringkas.exists() {
        let s = ui.call("harness.state", json!({"run": run}))["result"].clone();
        assert!(matches!(s["state"].as_str(), Some("running" | "gate" | "taken_over")), "run berhenti sebelum Test: {s}");
        assert!(t0.elapsed() < Duration::from_secs(60), "test.ringkas.log belum ada: {s}");
        std::thread::sleep(Duration::from_millis(200));
    }
    let text = std::fs::read_to_string(&ringkas).unwrap();
    assert!(text.contains("FAIL: boom") && text.contains("exit code: 3"), "{text}");
    assert!(text.contains("lines omitted"), "{text}");
    // the full log is still there: the verdict and a later reader that wants everything are not fooled
    let full = std::fs::read_to_string(cfg.join("harness").join(&run).join("artefak/test.log")).unwrap();
    assert!(full.matches("baris-").count() >= 300, "log utuh hilang");
    // FR-26/H6: the Laporan input is written from the trace, without an agent
    // the reduced log is written before the exit is fed to the run, so the trail still lacks `shell_fail` for a moment
    let trail_path = cfg.join("harness").join(&run).join("artefak/jejak.md");
    let t1 = Instant::now();
    while !std::fs::read_to_string(&trail_path).is_ok_and(|t| t.contains("| shell_fail |")) && t1.elapsed() < Duration::from_secs(10) {
        std::thread::sleep(Duration::from_millis(100));
    }
    let trail = std::fs::read_to_string(&trail_path).unwrap();
    assert!(trail.starts_with("# Jejak jalan \"t\"") && trail.contains("- plan [plan] agent: omp"), "{trail}");
    assert!(trail.contains("## Kejadian") && trail.contains("| shell_fail |"), "{trail}");
    ui.call("harness.stop", json!({"run": run}));
}

/// BRD 8: Execute passes only with a reply and a non-empty diff. A dirty file that was already there at run start
/// doesn't count; the same stage passes once the agent changes the folder.
#[test]
fn harness_execute_needs_a_diff() {
    let d = start_with_agents("harness4");
    let mut ui = Cli::ui(&d);
    let g = env!("CARGO_BIN_EXE_gembala");
    let cfg = d.dir.join("cfg");
    std::fs::create_dir_all(cfg.join("recipes")).unwrap();
    std::fs::set_permissions(&cfg, std::os::unix::fs::PermissionsExt::from_mode(0o700)).unwrap();
    let reply_script = |work: &str| {
        format!(
            "#!/bin/sh\n'{g}' hook omp end </dev/null\nIFS= read -r l; id=$(printf '%s' \"$l\" | sed -n 's/.*· \\(msg_[a-z0-9]*\\)\\].*/\\1/p')\n\
             while IFS= read -r b; do case \"$b\" in *'When you are done'*) break;; esac; done\n'{g}' hook omp start </dev/null\nsleep 1\n{work}'{g}' reply \"$id\" done\n'{g}' hook omp end </dev/null\nsleep 60\n"
        )
    };
    script(&cfg.join("noop.sh"), &reply_script(""));
    script(&cfg.join("work.sh"), &reply_script("echo kerja > hasil.txt\n"));
    let toml = format!("[[profile]]\nid = \"omp\"\ncommand = {}\n", json!(cfg.join("noop.sh")));
    profiles(&d, &mut ui, &toml, "noop");
    let recipe = "[[step]]\nid = \"execute\"\nagents = [\"omp\"]\ntimeout = \"60s\"\n[[step]]\nid = \"ship\"\nhuman = true\n";
    std::fs::write(cfg.join("recipes/t.toml"), recipe).unwrap();
    let repo = d.dir.join("repo");
    std::fs::create_dir_all(&repo).unwrap();
    assert!(std::process::Command::new("git").args(["init", "-q"]).current_dir(&repo).status().unwrap().success());
    std::fs::write(repo.join("sudah-kotor.txt"), "dari sebelum run\n").unwrap();
    let h = ui.call("recipe.get", json!({"id": "t"}))["result"]["hash"].as_str().unwrap().to_string();
    ui.call("recipe.approve", json!({"id": "t", "hash": h}));
    let params = json!({"recipe": "t", "request": "x", "cwd": repo, "workspace": "w"});
    let s = ui.call("harness.start", params.clone())["result"].clone();
    let run = s["run"].as_str().unwrap_or_else(|| panic!("{s}")).to_string();
    let s = wait_state(&mut ui, &run, &["gate", "halted"]);
    assert_eq!((s["state"].as_str(), s["halt"].as_str()), (Some("halted"), Some("step_failed")), "{s}");

    // same recipe, an agent that writes something: the stage passes and Ship waits for the user
    profiles(&d, &mut ui, &format!("[[profile]]\nid = \"omp\"\ncommand = {}\n", json!(cfg.join("work.sh"))), "work");
    let s = ui.call("harness.start", params)["result"].clone();
    let run = s["run"].as_str().unwrap_or_else(|| panic!("{s}")).to_string();
    let s = wait_state(&mut ui, &run, &["gate", "halted"]);
    assert_eq!((s["state"].as_str(), s["gate"].as_u64()), (Some("gate"), Some(1)), "{s}");
    ui.call("harness.stop", json!({"run": run}));
}

/// SEC-30: Stop ends the run from a gate or while a stage works, and a run left over from an earlier daemon is never resumed.
#[test]
fn harness_stop_and_stale_run() {
    let d = start_with_agents("harness2");
    let mut ui = Cli::ui(&d);
    let g = env!("CARGO_BIN_EXE_gembala");
    let cfg = d.dir.join("cfg");
    std::fs::create_dir_all(cfg.join("recipes")).unwrap();
    std::fs::set_permissions(&cfg, std::os::unix::fs::PermissionsExt::from_mode(0o700)).unwrap();
    script(&cfg.join("idle-claude.sh"), &format!("#!/bin/sh\n'{g}' hook claude start </dev/null\nsleep 60\n"));
    profiles(&d, &mut ui, &format!("[[profile]]\nid = \"claude\"\ncommand = {}\n", json!(cfg.join("idle-claude.sh"))), "idle-claude");
    std::fs::write(cfg.join("recipes/t.toml"), "[[step]]\nid = \"a\"\nagents = [\"claude\"]\noutput = \"a.md\"\n").unwrap();
    let repo = d.dir.join("repo");
    std::fs::create_dir_all(&repo).unwrap();
    assert!(std::process::Command::new("git").args(["init", "-q"]).current_dir(&repo).status().unwrap().success());
    let h = ui.call("recipe.get", json!({"id": "t"}))["result"]["hash"].as_str().unwrap().to_string();
    ui.call("recipe.approve", json!({"id": "t", "hash": h}));
    let s = ui.call("harness.start", json!({"recipe": "t", "request": "x", "cwd": repo, "workspace": "w"}))["result"].clone();
    let run = s["run"].as_str().unwrap_or_else(|| panic!("{s}")).to_string();
    let pane = s["panes"][0].as_u64().unwrap_or_else(|| panic!("{s}"));
    assert_eq!(ui.call("harness.close_panes", json!({"run": run}))["error"]["code"], "run_active");
    let s = ui.call("harness.stop", json!({"run": run}))["result"].clone();
    assert_eq!((s["state"].as_str(), s["halt"].as_str()), (Some("halted"), Some("stopped")), "{s}");
    // after Stop the workspace is free for the next run, and the stopped row stays readable
    assert_eq!(ui.call("harness.state", json!({"run": run}))["result"]["halt"], "stopped");
    assert_eq!(ui.call("harness.gate", json!({"run": run}))["error"]["code"], "no_such_run");
    // FR-86: a stopped run leaves its panes for a look; the user's button closes them
    assert!(ui.call("pane.info", json!({"pane": pane}))["result"].is_object());
    assert_eq!(ui.call("harness.close_panes", json!({"run": run}))["result"]["closed"], 1);
    gone(&mut ui, pane);
    assert_eq!(ui.call("harness.close_panes", json!({"run": run}))["error"]["code"], "no_such_run");

    // a row left "running" by a daemon that died is reported as halted, not resumed
    let stale = cfg.join("harness/run-1-1");
    std::fs::create_dir_all(&stale).unwrap();
    std::fs::write(stale.join("run.json"), r#"{"run":"run-1-1","state":"running"}"#).unwrap();
    let s = ui.call("harness.state", json!({"run": "run-1-1"}))["result"].clone();
    assert_eq!((s["state"].as_str(), s["halt"].as_str()), (Some("halted"), Some("daemon_restart")), "{s}");
    assert_eq!(ui.call("harness.state", json!({"run": "../x"}))["error"]["code"], "no_such_run");
    // FR-26: old runs of the workspace, newest first; the stopped one above, not the stale row (other workspace)
    std::fs::write(stale.join("run.json"), r#"{"run":"run-1-1","name":"Old","workspace":"w","started_at":5,"state":"running"}"#).unwrap();
    let list = ui.call("harness.runs", json!({"workspace": "w"}))["result"]["runs"].clone();
    let ids: Vec<&str> = list.as_array().unwrap().iter().map(|r| r["run"].as_str().unwrap()).collect();
    assert_eq!(ids, [run.as_str(), "run-1-1"], "{list}");
    assert_eq!((list[0]["halt"].as_str(), list[1]["halt"].as_str()), (Some("stopped"), Some("daemon_restart")), "{list}");
    assert!(ui.call("harness.runs", json!({"workspace": "other"}))["result"]["runs"].as_array().unwrap().is_empty());
}

#[test]
fn fr106_kirim_sekarang_membalas_antre() {
    let d = start("sendnow106");
    let mut ui = Cli::ui(&d);
    let g = env!("CARGO_BIN_EXE_gembala");
    let script = |name: &str| format!("stty -echo; '{g}' token > '{}/{}.token'; {}", d.dir.display(), name, if name == "b" { "while IFS= read -r line; do :; done" } else { "cat" });
    let stub = d.dir.join("commandcode-test");
    std::fs::write(&stub, format!("#!/bin/sh\n{}\n", script("a"))).unwrap();
    std::fs::set_permissions(&stub, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    let config = format!("[[profile]]\nid = \"commandcode\"\ncommand = {}\n", json!(stub));
    profiles(&d, &mut ui, &(config + &sh_profile("hasil", &script("b"))), "b.token");
    let a = ui.call("pane.create", json!({"profile":"commandcode", "workspace":"w"}))["result"]["pane"].as_u64().unwrap();
    ui.call("pane.create", json!({"profile":"hasil", "workspace":"w"}));
    let client = |name: &str| {
        let path = d.dir.join(format!("{name}.token"));
        let deadline = Instant::now() + Duration::from_secs(10);
        let token = loop {
            if let Ok(t) = std::fs::read_to_string(&path) && !t.trim().is_empty() { break t; }
            assert!(Instant::now() < deadline, "token missing");
            std::thread::sleep(Duration::from_millis(20));
        };
        let mut c = Cli::connect(&d, "pane.sock");
        assert_eq!(c.call("hello", json!({"proto":1,"client":"cli","token":token.trim()}))["result"]["proto"], 1);
        c
    };
    let (mut ca, mut cb) = (client("a"), client("b"));
    let status = |c: &mut Cli, s: &str| { assert!(c.call("hook", json!({"agent":"omp","status":s})).get("result").is_some()); };
    status(&mut ca, "idle");
    status(&mut cb, "idle");
    std::thread::sleep(Duration::from_millis(600));
    let queued = |ui: &mut Cli, id: &str| ui.call("msg.list", json!({}))["result"]["queued"].as_array().unwrap().iter().any(|q| q["id"] == id);

    let id = ca.call("send", json!({"to":"hasil-1","body":"task","queue":true}))["result"]["id"].as_str().unwrap().to_string();
    status(&mut ca, "working");
    let r = cb.call("reply", json!({"msg_id":id,"body":"RESULT-NOW"}));
    assert_eq!(r["result"]["result"], "queued", "{r}");
    let reply_id = r["result"]["id"].as_str().unwrap().to_string();
    assert!(queued(&mut ui, &reply_id));

    assert_eq!(ui.call("msg.send_now", json!({"id":"nope"}))["error"]["code"], "no_such_msg");
    assert_eq!(ui.call("msg.send_now", json!({}))["error"]["code"], "bad_params");
    // only a queued reply can be pushed: an ordinary queued message stays where it is
    let plain = cb.call("send", json!({"to":"commandcode-1","body":"plain","queue":true}))["result"]["id"].as_str().unwrap().to_string();
    assert_eq!(ui.call("msg.send_now", json!({"id":plain}))["error"]["code"], "no_such_msg");
    assert!(queued(&mut ui, &plain));

    // a blocked target (permission prompt) never gets typed into, the reply keeps its place
    status(&mut ca, "blocked");
    let r = ui.call("msg.send_now", json!({"id":reply_id}));
    assert_eq!(r["result"]["result"], "queued", "{r}");
    assert_eq!(r["result"]["reason"], "target_blocked");
    assert!(queued(&mut ui, &reply_id));

    // working: goes now, with the reply label, and the queue and the stuck-reply list are clear
    status(&mut ca, "working");
    let r = ui.call("msg.send_now", json!({"id":reply_id}));
    assert_eq!(r["result"]["result"], "delivered", "{r}");
    let output = ui.attach_until(a, &["RESULT-NOW"]);
    assert!(output.contains(&format!("[Gembala · reply from hasil-1 · {id}]")), "{output}");
    assert!(!queued(&mut ui, &reply_id));
    assert!(ui.call("msg.list", json!({}))["result"]["reply_pending"].as_array().unwrap().is_empty());
    assert_eq!(ui.call("msg.send_now", json!({"id":reply_id}))["error"]["code"], "no_such_msg");

    // a pane's agent cannot call it: UI channel only
    assert_eq!(cb.call("msg.send_now", json!({"id":reply_id}))["error"]["code"], "not_allowed");
}

/// Two agent panes (`pa-1`, `pb-1`, both idle) with a pane-channel client each, for message-engine tests.
fn agent_pair(tag: &str) -> (Daemon, Cli, u64, u64, Cli, Cli) {
    agent_pair_keys(tag, None)
}

/// like `agent_pair`, with the history keys of the two panes fixed (FR-62), so a restarted daemon finds them again
fn agent_pair_keys(tag: &str, keys: Option<[&str; 2]>) -> (Daemon, Cli, u64, u64, Cli, Cli) {
    let d = start(tag);
    let mut ui = Cli::ui(&d);
    let g = env!("CARGO_BIN_EXE_gembala");
    let script = |n: &str| format!("stty -echo; '{g}' token > '{}/{n}.token'; cat", d.dir.display());
    profiles(&d, &mut ui, &(sh_profile("pa", &script("a")) + &sh_profile("pb", &script("b"))), "pb");
    let key = |i: usize| keys.map_or(Value::Null, |k| json!(k[i]));
    let a = ui.call("pane.create", json!({"profile": "pa", "workspace": "w", "history": key(0)}))["result"]["pane"].as_u64().unwrap();
    let b = ui.call("pane.create", json!({"profile": "pb", "workspace": "w", "history": key(1)}))["result"]["pane"].as_u64().unwrap();
    let (mut ca, mut cb) = (pane_client(&d, "a"), pane_client(&d, "b"));
    for c in [&mut ca, &mut cb] {
        assert!(c.call("hook", json!({"agent": "omp", "status": "idle"})).get("result").is_some());
    }
    std::thread::sleep(Duration::from_millis(600));
    (d, ui, a, b, ca, cb)
}

fn pane_client(d: &Daemon, name: &str) -> Cli {
    let path = d.dir.join(format!("{name}.token"));
    let deadline = Instant::now() + Duration::from_secs(10);
    let token = loop {
        if let Ok(t) = std::fs::read_to_string(&path) && !t.trim().is_empty() { break t; }
        assert!(Instant::now() < deadline, "token missing");
        std::thread::sleep(Duration::from_millis(20));
    };
    let mut c = Cli::connect(d, "pane.sock");
    assert_eq!(c.call("hello", json!({"proto": 1, "client": "cli", "token": token.trim()}))["result"]["proto"], 1);
    c
}

/// the newest audit-history row of `kind` for message `id`
fn history_row(ui: &mut Cli, kind: &str, id: &str) -> Value {
    let h = ui.call("msg.list", json!({}))["result"]["history"].clone();
    h.as_array().unwrap().iter().rev().find(|e| e["kind"] == kind && e["msg"]["id"] == id).cloned().unwrap_or(Value::Null)
}

/// FR-95: kinds, task numbers, parents, labels, and the automatic answer that only pastes when one request waits.
#[test]
fn fr95_jenis_pesan_dan_nomor_tugas() {
    let (_d, mut ui, a, b, mut ca, mut cb) = agent_pair("fr95");
    let id = |r: &Value| r["result"]["id"].as_str().unwrap_or_else(|| panic!("{r}")).to_string();
    // request (default): task = its own id, no parent; the label stays as before
    let r1 = ca.call("send", json!({"to": "pb-1", "body": "kerjain satu", "queue": true}));
    assert_eq!(r1["result"]["result"], "accepted", "{r1}");
    let id1 = id(&r1);
    let row = history_row(&mut ui, "sent", &id1);
    assert_eq!((row["msg"]["kind"].as_str(), row["msg"]["task"].as_str(), row["msg"]["parent"].is_null()), (Some("request"), Some(id1.as_str()), true), "{row}");
    ui.attach_until(b, &[&format!("[Gembala · from pa-1 · {id1}]")]);
    // pb works on exactly one request: its note becomes a child of it, labelled as a note
    let n1 = cb.call("send", json!({"to": "pa-1", "body": "info aja", "kind": "note", "queue": true}));
    let nid = id(&n1);
    let row = history_row(&mut ui, "sent", &nid);
    assert_eq!((row["msg"]["kind"].as_str(), row["msg"]["task"].as_str(), row["msg"]["parent"].as_str()), (Some("note"), Some(id1.as_str()), Some(id1.as_str())), "{row}");
    ui.attach_until(a, &[&format!("[Gembala · note from pb-1 · {nid}]")]);
    // nothing to answer or wait for on a note; the sender can't make up another kind
    assert_eq!(ca.call("reply", json!({"msg_id": nid, "body": "makasih"}))["error"]["code"], "bad_params");
    assert_eq!(cb.call("wait", json!({"reply": nid, "timeout_ms": 10}))["error"]["code"], "bad_params");
    assert_eq!(cb.call("send", json!({"to": "pa-1", "body": "x", "kind": "result"}))["error"]["code"], "bad_params");
    // a reply is a `result` of the same task
    let rep = ca.call("send", json!({"to": "pb-1", "body": "dua", "queue": true}));
    let id2 = id(&rep);
    std::thread::sleep(Duration::from_millis(600));
    let r = cb.call("reply", json!({"msg_id": id1, "body": "beres satu"}));
    let rid = id(&r);
    let row = history_row(&mut ui, "sent", &rid);
    assert_eq!((row["msg"]["kind"].as_str(), row["msg"]["task"].as_str(), row["msg"]["parent"].as_str()), (Some("result"), Some(id1.as_str()), Some(id1.as_str())), "{row}");
    // after the answer only id2 is open for pb, so it is the parent again
    let r = cb.call("send", json!({"to": "pa-1", "body": "soal dua", "queue": true}));
    let soal_dua = id(&r);
    let row = history_row(&mut ui, "sent", &soal_dua);
    assert_eq!(row["msg"]["parent"], id2, "{row}");
    // answering what was typed into `pa` ends that chain for hop counting (the third request below is not a fourth hop)
    ca.call("reply", json!({"msg_id": soal_dua, "body": "oke"}));
    // a third request: two are open, no --parent = a new task; with --parent it joins the one named; a stranger is refused
    let rr = ca.call("send", json!({"to": "pb-1", "body": "tiga", "queue": true}));
    assert_eq!(rr["result"]["result"], "accepted", "{rr}");
    let r = cb.call("send", json!({"to": "pa-1", "body": "tugas baru", "queue": true}));
    let new_task = id(&r);
    let row = history_row(&mut ui, "sent", &new_task);
    assert!(row["msg"]["parent"].is_null() && row["msg"]["task"] == new_task, "{row}");
    let r = cb.call("send", json!({"to": "pa-1", "body": "anak", "parent": id2, "queue": true}));
    assert_eq!(history_row(&mut ui, "sent", &id(&r))["msg"]["parent"], id2);
    assert_eq!(cb.call("send", json!({"to": "pa-1", "body": "salah", "parent": "msg_nope"}))["error"]["code"], "bad_params");
    assert_eq!(ca.call("send", json!({"to": "pb-1", "body": "salah", "parent": id2}))["error"]["code"], "bad_params", "bukan permintaan ke pengirim");
    // end of turn with two requests open: the text is pasted nowhere; the sender hears it from Gembala
    let before = ui.attach_until(a, &["tidak-ada"]);
    assert!(!before.contains("JAWABAN-AMBIGU"));
    let r = cb.call("hook", json!({"agent": "omp", "status": "idle", "reply": "JAWABAN-AMBIGU"}));
    assert!(r.get("result").is_some(), "{r}");
    let out = ui.attach_until(a, &["nggak jelas buat yang mana"]);
    assert!(!out.contains("JAWABAN-AMBIGU"), "{out}");
    assert!(out.contains("[Gembala · note from Gembala"), "{out}");
}

/// Three agent panes (`pa-1` owner, `pb-1`, `pc-1` helpers, all idle) with a pane-channel client each (FR-96 tests).
fn agent_trio(tag: &str) -> (Daemon, Cli, [u64; 3], [Cli; 3]) {
    let d = start(tag);
    let mut ui = Cli::ui(&d);
    let g = env!("CARGO_BIN_EXE_gembala");
    let script = |n: &str| format!("stty -echo; '{g}' token > '{}/{n}.token'; cat", d.dir.display());
    profiles(&d, &mut ui, &(sh_profile("pa", &script("a")) + &sh_profile("pb", &script("b")) + &sh_profile("pc", &script("c"))), "pc");
    let ids: Vec<u64> = ["pa", "pb", "pc"].iter().map(|p| ui.call("pane.create", json!({"profile": p, "workspace": "w"}))["result"]["pane"].as_u64().unwrap()).collect();
    let mut cs = [pane_client(&d, "a"), pane_client(&d, "b"), pane_client(&d, "c")];
    for c in &mut cs {
        assert!(c.call("hook", json!({"agent": "omp", "status": "idle"})).get("result").is_some());
    }
    std::thread::sleep(Duration::from_millis(600));
    (d, ui, [ids[0], ids[1], ids[2]], cs)
}

/// FR-96: the owner's requests to two helpers; their results wait for each other and arrive as one labelled message, a
/// helper whose pane closes ends its request with a failure line, and a held result can still be fetched with `wait --reply`.
#[test]
fn fr96_jawaban_pembantu_digabung() {
    let (_d, mut ui, [a, _b, _c], [mut ca, mut cb, mut cc]) = agent_trio("fr96");
    let id = |r: &Value| r["result"]["id"].as_str().unwrap_or_else(|| panic!("{r}")).to_string();
    // two helpers, the first answers: held, nothing is typed into the owner
    let (ib, ic) = (id(&ca.call("send", json!({"to": "pb-1", "body": "kerjain B", "queue": true}))), id(&ca.call("send", json!({"to": "pc-1", "body": "kerjain C", "queue": true}))));
    std::thread::sleep(Duration::from_millis(600));
    let r = cb.call("reply", json!({"msg_id": ib, "body": "Status: done\nGoal: B\nHASIL-B-LENGKAP"}));
    assert_eq!((r["result"]["result"].as_str(), r["result"]["reason"].as_str()), (Some("stored"), Some("group_wait")), "{r}");
    let held = ui.attach_until(a, &["tidak-ada"]);
    assert!(!held.contains("HASIL-B-LENGKAP") && !held.contains("reply from"), "{held}");
    // the second answers: one message with both, labelled, status stated or not
    let r = cc.call("reply", json!({"msg_id": ic, "body": "HASIL-C-TANPA-STATUS"}));
    assert_eq!(r["result"]["delivered_via"], "group", "{r}");
    let out = ui.attach_until(a, &["HASIL-C-TANPA-STATUS"]);
    for want in ["[Gembala · reply from Gembala", "pb-1 · done", "HASIL-B-LENGKAP", "pc-1 · nggak disebut", "HASIL-C-TANPA-STATUS"] {
        assert!(out.contains(want), "{want}: {out}");
    }
    // round two: pb's pane closes before it answers = a failure line, together with pc's result
    let (ib, ic) = (id(&ca.call("send", json!({"to": "pb-1", "body": "lagi B", "queue": true}))), id(&ca.call("send", json!({"to": "pc-1", "body": "lagi C", "queue": true}))));
    std::thread::sleep(Duration::from_millis(600));
    ui.call("pane.close", json!({"pane": _b}));
    std::thread::sleep(Duration::from_millis(2500)); // the delivery loop notices once a second
    let r = cc.call("reply", json!({"msg_id": ic, "body": "HASIL-C-DUA"}));
    assert!(r["result"].is_object(), "{r} {ib}");
    let out = ui.attach_until(a, &["HASIL-C-DUA", "pane-nya ditutup"]);
    assert!(out.contains("pb-1 · gagal") && out.contains("pane-nya ditutup") && out.contains("HASIL-C-DUA"), "{out}");
}

/// FR-96: `wait --reply` on a held result hands it over at once, and it then stays out of the combined message.
#[test]
fn fr96_wait_mengambil_hasil_tertahan() {
    let (_d, mut ui, [a, _, _], [mut ca, mut cb, mut cc]) = agent_trio("fr96-wait");
    let id = |r: &Value| r["result"]["id"].as_str().unwrap_or_else(|| panic!("{r}")).to_string();
    let (ib, ic) = (id(&ca.call("send", json!({"to": "pb-1", "body": "B", "queue": true}))), id(&ca.call("send", json!({"to": "pc-1", "body": "C", "queue": true}))));
    std::thread::sleep(Duration::from_millis(600));
    assert_eq!(cb.call("reply", json!({"msg_id": ib, "body": "Status: partial\nHASIL-B-DIAMBIL"}))["result"]["reason"], "group_wait");
    let w = ca.call("wait", json!({"reply": ib, "timeout_ms": 3000}));
    assert!(w["result"]["reply"]["body"].as_str().is_some_and(|b| b.contains("HASIL-B-DIAMBIL")), "{w}");
    cc.call("reply", json!({"msg_id": ic, "body": "HASIL-C-SENDIRI"}));
    let out = ui.attach_until(a, &["HASIL-C-SENDIRI"]);
    assert!(!out.contains("HASIL-B-DIAMBIL"), "{out}");
}

/// FR-91 + FR-95 (5): a `result` that states `Status:` shows it in the history row; one that doesn't says so; the handover
/// brief reaches the agent, and an agent can ask for the file itself.
#[test]
fn fr91_serah_terima_dan_status_hasil() {
    let (_d, mut ui, _a, b, mut ca, mut cb) = agent_pair("fr91");
    let id = |r: &Value| r["result"]["id"].as_str().unwrap_or_else(|| panic!("{r}")).to_string();
    let i1 = id(&ca.call("send", json!({"to": "pb-1", "body": "satu", "queue": true})));
    std::thread::sleep(Duration::from_millis(600));
    let r = id(&cb.call("reply", json!({"msg_id": i1, "body": "Status: blocked\nUnblock: kunci API"})));
    assert_eq!(history_row(&mut ui, "sent", &r)["msg"]["outcome"], "blocked");
    let i2 = id(&ca.call("send", json!({"to": "pb-1", "body": "dua", "queue": true})));
    std::thread::sleep(Duration::from_millis(600));
    let r = id(&cb.call("reply", json!({"msg_id": i2, "body": "beres kok"})));
    assert_eq!(history_row(&mut ui, "sent", &r)["msg"]["outcome"], "unspecified");
    // the user's button: the brief (format, path, target) is typed into the agent when it is idle; a shell is refused
    let h = ui.call("pane.handoff", json!({"pane": b, "to": "pa-1"}));
    let path = h["result"]["path"].as_str().unwrap_or_else(|| panic!("{h}")).to_string();
    assert!(path.contains("/handoff/") && path.ends_with(".md"), "{path}");
    let out = ui.attach_until(b, &["gembala send pa-1"]);
    for want in ["Hand your work over to `pa-1`", path.as_str(), "Status: done | partial | blocked", "Unblock:"] {
        assert!(out.contains(want), "{want}: {out}");
    }
    assert_eq!(ui.call("pane.handoff", json!({"pane": b, "to": "bad name;"}))["error"]["code"], "bad_params");
    let shell = ui.call("pane.create", json!({}))["result"]["pane"].as_u64().unwrap();
    assert_eq!(ui.call("pane.handoff", json!({"pane": shell, "to": "pa-1"}))["error"]["code"], "not_an_agent");
    // an agent hands over by itself: the file to write and the format
    let r = ca.call("handoff", json!({"to": "pb-1"}));
    assert!(r["result"]["path"].as_str().is_some_and(|p| p.ends_with(".md")) && r["result"]["format"].as_str().is_some_and(|f| f.contains("Remaining:")), "{r}");
}

/// FR-89: the sender or the user takes back / rewrites a queued message; sent ones are never touched.
#[test]
fn fr89_batal_dan_ubah_pesan_antre() {
    let (d, mut ui, a, b, mut ca, mut cb) = agent_pair("fr89");
    let status = |c: &mut Cli, s: &str| assert!(c.call("hook", json!({"agent": "omp", "status": s})).get("result").is_some());
    let queue = |c: &mut Cli, body: &str| {
        let r = c.call("send", json!({"to": "pb-1", "body": body, "queue": true}));
        assert_eq!(r["result"]["result"], "queued", "{r}");
        r["result"]["id"].as_str().unwrap().to_string()
    };
    let queued_body = |ui: &mut Cli, id: &str| {
        ui.call("msg.list", json!({}))["result"]["queued"].as_array().unwrap().iter().find(|m| m["id"] == id).map(|m| m["body"].as_str().unwrap().to_string())
    };
    status(&mut cb, "working");
    std::thread::sleep(Duration::from_millis(300));

    // the sender rewrites its own message, then the user rewrites it again: the user's change carries a mark
    let id = queue(&mut ca, "versi satu");
    assert_eq!(cb.call("reply", json!({"msg_id": id, "body": "x"}))["error"]["code"], "not_allowed", "belum diketik = belum bisa dibalas (TECH 18)");
    assert_eq!(cb.call("edit", json!({"msg_id": id, "body": "x"}))["error"]["code"], "not_allowed", "bukan pengirim");
    assert_eq!(cb.call("cancel", json!({"msg_id": id}))["error"]["code"], "not_allowed");
    assert_eq!(ca.call("edit", json!({"msg_id": id, "body": "versi dua\x1b[201~\r"}))["result"]["result"], "edited");
    assert_eq!(queued_body(&mut ui, &id).as_deref(), Some("versi dua[201~"), "disaring seperti pesan biasa (SEC-7)");
    assert_eq!(ui.call("msg.edit", json!({"id": id, "body": "versi pengguna"}))["result"]["result"], "edited");
    assert_eq!(queued_body(&mut ui, &id).as_deref(), Some("versi pengguna"));
    // delivered: the edited text arrives with the origin label plus the mark
    status(&mut cb, "idle");
    let out = ui.attach_until(b, &["versi pengguna"]);
    assert!(out.contains(&format!("[Gembala · from pa-1 · edited by user · {id}]")) && !out.contains("versi satu") && !out.contains("versi dua"), "{out}");
    // already typed into the pane: refused, text and state untouched
    let r = ca.call("cancel", json!({"msg_id": id}));
    assert_eq!((r["result"]["result"].as_str(), r["result"]["reason"].as_str()), (Some("rejected"), Some("already_sent")), "{r}");
    let r = ui.call("msg.edit", json!({"id": id, "body": "terlambat"}));
    assert_eq!(r["result"]["reason"], "already_sent", "{r}");
    assert_eq!(ui.call("msg.cancel", json!({"id": "msg_tidak_ada"}))["error"]["code"], "no_such_msg");

    // cancelled by the sender: gone from the queue, logged, and its `wait --reply` ends with `cancelled`
    std::thread::sleep(Duration::from_millis(600));
    status(&mut cb, "working");
    std::thread::sleep(Duration::from_millis(300));
    let id2 = queue(&mut ca, "batalin ini");
    let mut waiter = pane_client(&d, "a");
    let wid = id2.clone();
    let handle = std::thread::spawn(move || waiter.call("wait", json!({"reply": wid, "timeout_ms": 8000})));
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(ca.call("cancel", json!({"msg_id": id2}))["result"]["result"], "cancelled");
    assert_eq!(handle.join().unwrap()["result"]["cancelled"], true);
    assert!(queued_body(&mut ui, &id2).is_none());
    assert_ne!(history_row(&mut ui, "cancelled", &id2), Value::Null);

    // cancelled by the user: the sending agent hears it from Gembala; a confirm card can be rewritten and cancelled too
    let id3 = queue(&mut ca, "user batalin");
    assert_eq!(ui.call("msg.cancel", json!({"id": id3}))["result"]["result"], "cancelled");
    ui.attach_until(a, &["dibatalin user"]);
    ui.call("pane.policy", json!({"pane": b, "policy": "confirm"}));
    let r = ca.call("send", json!({"to": "pb-1", "body": "kartu", "queue": true}));
    assert_eq!(r["result"]["reason"], "needs_confirmation", "{r}");
    let id4 = r["result"]["id"].as_str().unwrap().to_string();
    assert_eq!(ui.call("msg.edit", json!({"id": id4, "body": "kartu diubah"}))["result"]["result"], "edited");
    let pending = ui.call("msg.list", json!({}))["result"]["pending"].clone();
    assert_eq!(pending[0]["body"], "kartu diubah", "{pending}");
    assert_eq!(ui.call("msg.cancel", json!({"id": id4}))["result"]["result"], "cancelled");
    assert!(ui.call("msg.list", json!({}))["result"]["pending"].as_array().unwrap().is_empty());

    // a target that needs permission holds the queue (SEC-6: nothing typed) instead of refusing it
    ui.call("pane.policy", json!({"pane": b, "policy": "auto"}));
    let id5 = queue(&mut ca, "tunggu izin");
    status(&mut cb, "blocked");
    std::thread::sleep(Duration::from_millis(1500));
    assert!(queued_body(&mut ui, &id5).is_some(), "antrean ke pane blocked ditolak");
    // ended without being typed (pane gone): cancel says so, not "already sent"
    ui.call("pane.close", json!({"pane": b}));
    wait_until("antrean pane tertutup", || queued_body(&mut ui, &id5).is_none());
    let r = ca.call("cancel", json!({"msg_id": id5}));
    assert_eq!(r["result"]["reason"], "not_delivered", "{r}");
}

const KEY_A: &str = "a1a1a1a1a1a1a1a1";
const KEY_B: &str = "b2b2b2b2b2b2b2b2";
const KEY_X: &str = "c3c3c3c3c3c3c3c3";

fn held_ids(ui: &mut Cli) -> Vec<String> {
    let mut v: Vec<String> = ui.call("msg.list", json!({}))["result"]["held"].as_array().unwrap().iter().map(|h| h["id"].as_str().unwrap().to_string()).collect();
    v.sort();
    v
}

fn wait_until(what: &str, mut ok: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !ok() {
        assert!(Instant::now() < deadline, "{what}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// FR-90 + SEC-39: queue and confirm card survive a daemon that dies; they come back as cards, never sent by themselves;
/// "Kirim" only reaches the same pane (not a new one with the old name); the file is private and gone when nothing waits.
#[test]
fn fr90_antrean_tahan_restart() {
    use std::os::unix::fs::PermissionsExt;
    let (mut d, mut ui, _a, b, mut ca, mut cb) = agent_pair_keys("fr90", Some([KEY_A, KEY_B]));
    assert!(cb.call("hook", json!({"agent": "omp", "status": "working"})).get("result").is_some());
    std::thread::sleep(Duration::from_millis(300));
    let id_of = |r: &Value| r["result"]["id"].as_str().unwrap_or_else(|| panic!("{r}")).to_string();
    // the card first: a message already queued while the policy is `confirm` rightly becomes a card too
    ui.call("pane.policy", json!({"pane": b, "policy": "confirm"}));
    let r = ca.call("send", json!({"to": "pb-1", "body": "kartu tiga", "queue": true}));
    assert_eq!(r["result"]["reason"], "needs_confirmation", "{r}");
    let m3 = id_of(&r);
    ui.call("pane.policy", json!({"pane": b, "policy": "auto"}));
    let m1 = id_of(&ca.call("send", json!({"to": "pb-1", "body": "antre satu", "queue": true})));
    let m2 = id_of(&ca.call("send", json!({"to": "pb-1", "body": "catatan dua", "queue": true, "kind": "note"})));
    // on disk, private
    let file = d.dir.join("cfg/outbox/queue.json");
    wait_until("queue.json", || std::fs::read_to_string(&file).is_ok_and(|t| t.contains("antre satu") && t.contains("catatan dua") && t.contains("kartu tiga")));
    assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
    assert_eq!(std::fs::metadata(file.parent().unwrap()).unwrap().permissions().mode() & 0o777, 0o700);
    // the daemon dies without a goodbye
    drop((ui, ca, cb));
    d.child.kill().unwrap();
    d.child.wait().unwrap();
    for t in ["a.token", "b.token"] {
        let _ = std::fs::remove_file(d.dir.join(t));
    }
    let d2 = spawn_in(d.dir.clone(), 3600, &[]);
    let mut ui = Cli::ui(&d2);
    wait_until("config", || ui.call("config.get", json!({}))["result"]["values"]["profiles"].to_string().contains("pb"));
    let mut want = vec![m1.clone(), m2.clone(), m3.clone()];
    want.sort();
    assert_eq!(held_ids(&mut ui), want);
    let held = ui.call("msg.list", json!({}))["result"]["held"].clone();
    let row = |id: &str| held.as_array().unwrap().iter().find(|h| h["id"] == id).unwrap().clone();
    assert_eq!((row(&m1)["body"].as_str(), row(&m1)["kind"].as_str(), row(&m1)["card"].as_bool()), (Some("antre satu"), Some("request"), Some(false)), "{held}");
    assert_eq!((row(&m2)["kind"].as_str(), row(&m3)["card"].as_bool()), (Some("note"), Some(true)), "{held}");
    assert!(held.as_array().unwrap().iter().all(|h| h["maybe"] == false), "{held}");
    // the panes come back: a NEW pane with the old name first (another history key), then the real ones
    let make = |ui: &mut Cli, profile: &str, key: &str| ui.call("pane.create", json!({"profile": profile, "workspace": "w", "history": key}))["result"]["pane"].as_u64().unwrap();
    make(&mut ui, "pb", KEY_X);
    make(&mut ui, "pa", KEY_A);
    let r = ui.call("msg.resend", json!({"id": m1}));
    assert_eq!((r["result"]["result"].as_str(), r["result"]["reason"].as_str()), (Some("rejected"), Some("target_gone")), "pane baru bernama sama bukan pane yang sama: {r}");
    assert_eq!(held_ids(&mut ui).len(), 3, "kartu tetap ada");
    let b2 = make(&mut ui, "pb", KEY_B);
    let (mut ca, mut cb) = (pane_client(&d2, "a"), pane_client(&d2, "b"));
    for c in [&mut ca, &mut cb] {
        assert!(c.call("hook", json!({"agent": "omp", "status": "idle"})).get("result").is_some());
    }
    std::thread::sleep(Duration::from_millis(700));
    // nothing was typed by itself while the cards waited
    let out = ui.attach_until(b2, &["tidak-ada"]);
    assert!(!out.contains("antre satu") && !out.contains("catatan dua") && !out.contains("kartu tiga"), "{out}");
    // Kirim: the label keeps the original sender and the kind
    let r = ui.call("msg.resend", json!({"id": m1}));
    assert_eq!(r["result"]["result"], "accepted", "{r}");
    // the first message may still be on its way in, then this one waits its turn; it must arrive either way
    let r = ui.call("msg.resend", json!({"id": m2}));
    assert!(r["result"]["result"] == "accepted" || r["result"]["result"] == "queued", "{r}");
    assert_eq!(ui.call("msg.discard", json!({"id": m3}))["result"]["result"], "discarded");
    let out = ui.attach_until(b2, &["catatan dua"]);
    assert!(out.contains(&format!("[Gembala · from pa-1 · {m1}]")) && out.contains("antre satu"), "{out}");
    assert!(out.contains(&format!("[Gembala · note from pa-1 · {m2}]")) && !out.contains("kartu tiga"), "{out}");
    assert_eq!(ui.call("msg.resend", json!({"id": m1}))["error"]["code"], "no_such_msg");
    // SEC-39: nothing waits, so no message text is left on disk
    assert!(held_ids(&mut ui).is_empty());
    wait_until("queue.json removed", || !file.exists());
}

/// FR-92: the user's request is a task owned by the agent; what the owner sends on is a child that follows send, reply and
/// pane close; "selesai giliran" and a helper's answer do not finish the task, the user's mark does; the notes survive a restart.
#[test]
fn fr92_panel_tugas() {
    use std::os::unix::fs::PermissionsExt;
    let (mut d, mut ui, a, b, mut ca, mut cb) = agent_pair_keys("fr92", Some([KEY_A, KEY_B]));
    let id_of = |r: &Value| r["result"]["id"].as_str().unwrap_or_else(|| panic!("{r}")).to_string();
    let tasks = |ui: &mut Cli| {
        let r = ui.call("task.list", json!({}));
        r["result"]["tasks"].as_array().unwrap_or_else(|| panic!("{r}")).clone()
    };
    assert!(tasks(&mut ui).is_empty());
    // the user asks pa: a task owned by pa-1
    let r = ui.call("msg.send", json!({"to": a, "body": "Migrasi tabel bucket\nlangkah dua"}));
    let tid = id_of(&r);
    let t = tasks(&mut ui);
    assert_eq!((t[0]["id"].as_str(), t[0]["title"].as_str(), t[0]["owner"]["name"].as_str()), (Some(tid.as_str()), Some("Migrasi tabel bucket"), Some("pa-1")), "{t:?}");
    assert!(t[0]["kids"].as_array().unwrap().is_empty() && t[0]["done"].is_null());
    // pa sends on: a child under the same task (not a second task)
    std::thread::sleep(Duration::from_millis(300));
    let m1 = id_of(&ca.call("send", json!({"to": "pb-1", "body": "tulis tes", "queue": true})));
    std::thread::sleep(Duration::from_millis(600));
    assert!(cb.call("hook", json!({"agent": "omp", "status": "working"})).get("result").is_some());
    let t = tasks(&mut ui);
    assert_eq!(t.len(), 1, "{t:?}");
    let kid = &t[0]["kids"][0];
    assert_eq!((kid["id"].as_str(), kid["to"].as_str(), kid["state"].as_str()), (Some(m1.as_str()), Some("pb-1"), Some("running")), "{t:?}");
    assert_eq!(t[0]["waiting_on"], json!(["pb-1"]));
    // the helper answers: the child is done with its first line, the task is not
    cb.call("reply", json!({"msg_id": m1, "body": "Status: done\nTes sudah ditulis\ndetail"}));
    let t = tasks(&mut ui);
    let kid = &t[0]["kids"][0];
    assert_eq!((kid["state"].as_str(), kid["result"].as_str(), kid["outcome"].as_str()), (Some("done"), Some("Tes sudah ditulis"), Some("done")), "{t:?}");
    assert!(t[0]["done"].is_null() && t[0]["waiting_on"].as_array().unwrap().is_empty(), "{t:?}");
    // a second child whose pane closes before it answers: failed
    assert!(cb.call("hook", json!({"agent": "omp", "status": "idle"})).get("result").is_some());
    std::thread::sleep(Duration::from_millis(600));
    let m2 = id_of(&ca.call("send", json!({"to": "pb-1", "body": "satu lagi", "queue": true})));
    std::thread::sleep(Duration::from_millis(600));
    ui.call("pane.close", json!({"pane": b}));
    std::thread::sleep(Duration::from_millis(2500));
    let t = tasks(&mut ui);
    let kid = t[0]["kids"].as_array().unwrap().iter().find(|k| k["id"] == m2).unwrap_or_else(|| panic!("{t:?}")).clone();
    assert_eq!(kid["state"], "failed", "{t:?}");
    // on disk, private; then the daemon dies and the notes come back
    let file = d.dir.join("cfg/outbox/tasks.json");
    wait_until("tasks.json", || std::fs::read_to_string(&file).is_ok_and(|x| x.contains("Migrasi tabel bucket") && x.contains("Tes sudah ditulis")));
    assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
    drop((ui, ca, cb));
    d.child.kill().unwrap();
    d.child.wait().unwrap();
    let d2 = spawn_in(d.dir.clone(), 3600, &[]);
    let mut ui = Cli::ui(&d2);
    wait_until("config", || ui.call("config.get", json!({}))["result"]["values"]["profiles"].to_string().contains("pb"));
    let t = tasks(&mut ui);
    assert_eq!((t.len(), t[0]["title"].as_str(), t[0]["kids"].as_array().unwrap().len()), (1, Some("Migrasi tabel bucket"), 2), "{t:?}");
    // the owner pane is not back yet (no pane has its key): the task is still listed with the name it had
    assert_eq!((t[0]["owner"]["name"].as_str(), t[0]["owner"]["pane"].as_u64()), (Some("pa-1"), Some(0)), "{t:?}");
    // the user marks it done: it stays listed as done; an unknown id is refused
    assert_eq!(ui.call("task.done", json!({"id": "msg_nope"}))["error"]["code"], "no_such_task");
    assert!(ui.call("task.done", json!({"id": tid})).get("result").is_some());
    let t = tasks(&mut ui);
    assert!(t[0]["done"].as_u64().is_some(), "{t:?}");
}

/// FR-90: what the daemon was typing when it died is never offered again; stale queue entries are `expired`; their text leaves the disk.
#[test]
fn fr90_mungkin_sampai_dan_kedaluwarsa() {
    use std::os::unix::fs::DirBuilderExt;
    let dir = std::env::temp_dir().join(format!("gbl-{}-fr90b", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::DirBuilder::new().mode(0o700).create(&dir).unwrap();
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
    let rec = |id: &str, body: &str, at: u64, maybe: bool| json!({"id": id, "from_key": KEY_A, "from_name": "pa-1", "to_key": KEY_B, "to_name": "pb-1", "body": body,
        "reply_to": null, "is_reply": false, "hop": 0, "at": at, "kind": "request", "task": id, "parent": null, "edited": false, "card": false, "maybe": maybe});
    let rows = json!([rec("msg_old1", "SUDAH-LEWAT", now - 3600, false), rec("msg_old2", "SEDANG-DIKETIK", now, true), rec("msg_old3", "MASIH-SEGAR", now, false)]);
    let file = dir.join("cfg/outbox/queue.json");
    std::fs::DirBuilder::new().mode(0o700).recursive(true).create(file.parent().unwrap()).unwrap();
    std::fs::write(&file, rows.to_string()).unwrap();
    let d = spawn_in(dir, 3600, &[]);
    let mut ui = Cli::ui(&d);
    assert_eq!(held_ids(&mut ui), ["msg_old2", "msg_old3"], "yang lewat 10 menit tidak dipulihkan");
    let list = ui.call("msg.list", json!({}))["result"].clone();
    assert!(list["history"].to_string().contains("expired"), "{}", list["history"]);
    let maybe = list["held"].as_array().unwrap().iter().find(|h| h["id"] == "msg_old2").unwrap().clone();
    assert_eq!(maybe["maybe"], true);
    // the rewritten file has no trace of the expired text
    wait_until("rewritten", || std::fs::read_to_string(&file).is_ok_and(|t| !t.contains("SUDAH-LEWAT") && t.contains("MASIH-SEGAR")));
    // "maybe arrived": no resend, even with both panes present; only discard
    let r = ui.call("msg.resend", json!({"id": "msg_old2"}));
    assert_eq!((r["result"]["result"].as_str(), r["result"]["reason"].as_str()), (Some("rejected"), Some("maybe_delivered")), "{r}");
    assert_eq!(ui.call("msg.discard", json!({"id": "msg_old2"}))["result"]["result"], "discarded");
    assert_eq!(held_ids(&mut ui), ["msg_old3"]);
    assert_eq!(ui.call("msg.discard", json!({"id": "msg_old2"}))["error"]["code"], "no_such_msg");
    wait_until("maybe text gone", || std::fs::read_to_string(&file).is_ok_and(|t| !t.contains("SEDANG-DIKETIK")));
    assert_eq!(ui.call("msg.discard", json!({"id": "msg_old3"}))["result"]["result"], "discarded");
    wait_until("file removed", || !file.exists());
}

/// TECH 43: a message typed into an idle hooked agent that never reports `working` gets one more Enter, then is logged
/// `unconfirmed`; an agent that takes it (prompt hook) gets exactly one Enter and no alarm
#[test]
fn tech43_enter_lost_is_retried_once_then_reported() {
    let d = start("enter43");
    let mut ui = Cli::ui(&d);
    let g = env!("CARGO_BIN_EXE_gembala");
    let script = |name: &str| format!("stty raw -echo; '{g}' token > '{0}/{name}.token'; echo > '{0}/{name}.ready'; cat -v", d.dir.display());
    profiles(&d, &mut ui, &(sh_profile("src", &script("src")) + &sh_profile("lost", &script("lost")) + &sh_profile("took", &script("took")) + &sh_profile("typed", &script("typed"))), "typed");
    let pane = |ui: &mut Cli, p: &str| ui.call("pane.create", json!({"profile":p, "workspace":"w"}))["result"]["pane"].as_u64().unwrap();
    let (_src, lost, took) = (pane(&mut ui, "src"), pane(&mut ui, "lost"), pane(&mut ui, "took"));
    let typed = pane(&mut ui, "typed");
    let client = |name: &str| {
        let path = d.dir.join(format!("{name}.token"));
        let deadline = Instant::now() + Duration::from_secs(10);
        let token = loop {
            if let Ok(t) = std::fs::read_to_string(&path) && !t.trim().is_empty() { break t; }
            assert!(Instant::now() < deadline, "token missing");
            std::thread::sleep(Duration::from_millis(20));
        };
        let mut c = Cli::connect(&d, "pane.sock");
        assert_eq!(c.call("hello", json!({"proto":1,"client":"cli","token":token.trim()}))["result"]["proto"], 1);
        c
    };
    // the token is written before `cat -v` starts; wait for the script's last step so nothing is sent to a shell that is still starting
    for n in ["src", "lost", "took", "typed"] { wait_until("pane script at cat", || d.dir.join(format!("{n}.ready")).exists()); }
    let (mut src, mut cl, mut ct, mut cy) = (client("src"), client("lost"), client("took"), client("typed"));
    for c in [&mut src, &mut cl, &mut ct, &mut cy] {
        assert!(c.call("hook", json!({"agent":"omp","status":"idle"})).get("result").is_some());
    }
    std::thread::sleep(Duration::from_millis(600));
    for to in ["lost-1", "took-1", "typed-1"] {
        let r = src.call("send", json!({"to":to,"body":"MARK","queue":true}));
        assert_eq!(r["result"]["result"], "accepted", "{r}");
    }
    // the user types into `typed` before the wait is over: no second Enter, still logged
    ui.call("pane.write", json!({"pane":typed, "data": B64.encode("half")}));
    // `took` reports the prompt hook right away, `lost` stays silent
    assert!(ct.call("hook", json!({"agent":"omp","status":"working"})).get("result").is_some());
    let enters = |out: &str| out.split("^[[201~").nth(1).map_or(0, |t| t.matches("^M").count());
    let out = ui.attach_until(took, &["MARK", "^[[201~^M"]);
    std::thread::sleep(Duration::from_millis(2500));
    let out2 = ui.attach_until(took, &["MARK"]);
    assert_eq!((enters(&out), enters(&out2)), (1, 1), "{out2}");
    let out = ui.attach_until(lost, &["MARK", "^[[201~^M^M"]);
    assert_eq!(enters(&out), 2, "{out}");
    let deadline = Instant::now() + Duration::from_secs(10);
    let unconfirmed = loop {
        let h = ui.call("msg.list", json!({}))["result"]["history"].clone();
        let hits: Vec<Value> = h.as_array().unwrap().iter().filter(|e| e["kind"] == "unconfirmed").cloned().collect();
        if hits.len() >= 2 || Instant::now() > deadline { break hits; }
        std::thread::sleep(Duration::from_millis(100));
    };
    let mut to: Vec<&str> = unconfirmed.iter().map(|e| e["msg"]["to"].as_str().unwrap()).collect();
    to.sort();
    assert_eq!(to, ["lost-1", "typed-1"], "{unconfirmed:?}");
    let out = ui.attach_until(typed, &["MARK", "half"]);
    assert_eq!(enters(&out), 1, "{out}");
    // the strip: both stuck panes are listed, the button sends one more Enter, and only once
    let stuck = ui.call("msg.list", json!({}))["result"]["stuck"].clone();
    let mut names: Vec<&str> = stuck.as_array().unwrap().iter().map(|e| e["to"].as_str().unwrap()).collect();
    names.sort();
    assert_eq!(names, ["lost-1", "typed-1"], "{stuck}");
    assert_eq!(ui.call("msg.enter_now", json!({"pane":lost}))["result"]["result"], "sent");
    // count the Enters in the replayed history alone: an attach that beats cat's echo of the third one gets the attach tail
    // (input modes) between the Enters and the echo as a live event after it, and an event that arrived while attaching is
    // also in the replay, so `attach_until`'s snapshot + events neither match side by side nor count once
    let mut out = String::new();
    let deadline = Instant::now() + Duration::from_secs(10);
    while enters(&out) < 3 && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(100));
        out = String::from_utf8_lossy(&written(&ui.call("pane.attach", json!({"pane":lost}))["result"])).into_owned();
    }
    assert_eq!(enters(&out), 3, "{out}");
    assert_eq!(ui.call("msg.enter_now", json!({"pane":lost}))["error"]["code"], "no_such_msg");
    assert_eq!(ui.call("msg.list", json!({}))["result"]["stuck"].as_array().unwrap().len(), 1);
}

/// FR-93: Claude's StopFailure hook (`error` rate_limit) holds the pane's queue without letting it expire; "Coba sekarang"
/// releases it; the agent working again ends the hold too. Nothing is read from the screen.
#[test]
fn fr93_limit_from_hook_holds_queue_until_retry() {
    let d = start("limit93");
    let mut ui = Cli::ui(&d);
    let g = env!("CARGO_BIN_EXE_gembala");
    let script = |name: &str| format!("stty raw -echo; '{g}' token > '{}/{name}.token'; cat -v", d.dir.display());
    profiles(&d, &mut ui, &(sh_profile("src", &script("src")) + &sh_profile("held", &script("held")) + &sh_profile("third", &script("third"))), "third");
    let pane = |ui: &mut Cli, p: &str| ui.call("pane.create", json!({"profile":p, "workspace":"w"}))["result"]["pane"].as_u64().unwrap();
    let (_src, held, third) = (pane(&mut ui, "src"), pane(&mut ui, "held"), pane(&mut ui, "third"));
    let client = |name: &str| {
        let path = d.dir.join(format!("{name}.token"));
        let deadline = Instant::now() + Duration::from_secs(10);
        let token = loop {
            if let Ok(t) = std::fs::read_to_string(&path) && !t.trim().is_empty() { break t; }
            assert!(Instant::now() < deadline, "token missing");
            std::thread::sleep(Duration::from_millis(20));
        };
        let mut c = Cli::connect(&d, "pane.sock");
        assert_eq!(c.call("hello", json!({"proto":1,"client":"cli","token":token.trim()}))["result"]["proto"], 1);
        c
    };
    let (mut src, mut ch, mut c3) = (client("src"), client("held"), client("third"));
    for c in [&mut src, &mut ch, &mut c3] {
        assert!(c.call("hook", json!({"agent":"omp","status":"idle"})).get("result").is_some());
    }
    std::thread::sleep(Duration::from_millis(600));
    // a hook without the error field (or with another error) holds nothing
    ch.call("hook", json!({"agent":"claude","status":"done"}));
    ch.call("hook", json!({"agent":"claude","status":"done","limit":"server_error"}));
    assert!(ui.call("pane.info", json!({"pane":held}))["result"]["limit"].is_null());
    assert!(ch.call("hook", json!({"agent":"claude","status":"done","limit":"rate_limit"})).get("result").is_some());
    let info = ui.call("pane.info", json!({"pane":held}))["result"].clone();
    assert!(info["limit"]["left"].as_u64().is_some_and(|s| s > 4 * 3600), "{info}");
    let r = src.call("send", json!({"to":"held-1","body":"MARK-HELD","queue":true}));
    assert_eq!(r["result"]["result"], "queued", "{r}");
    assert_eq!(ui.call("pane.info", json!({"pane":held}))["result"]["limit"]["queued"], 1);
    std::thread::sleep(Duration::from_millis(1200));
    assert!(!ui.attach_until(held, &[]).contains("MARK-HELD"));
    assert_eq!(ui.call("pane.limit_at_reset", json!({"pane":held}))["result"]["at_reset"], true);
    assert!(ui.call("pane.limit_retry", json!({"pane":held}))["result"].is_object());
    assert!(ui.call("pane.info", json!({"pane":held}))["result"]["limit"].is_null());
    let out = ui.attach_until(held, &["MARK-HELD"]);
    assert!(out.contains("MARK-HELD"), "{out}");
    // "Lempar ke agent lain": the held message goes to a pane the user names; the hold ends, nothing else moves
    ch.call("hook", json!({"agent":"claude","status":"done","limit":"rate_limit"}));
    let r = src.call("send", json!({"to":"held-1","body":"MARK-MOVED","queue":true}));
    assert_eq!(r["result"]["result"], "queued", "{r}");
    assert_eq!(ui.call("pane.limit_move", json!({"pane":held,"to":"held-1"}))["error"]["code"], "bad_params");
    let r = ui.call("pane.limit_move", json!({"pane":held,"to":"third-1"}));
    assert_eq!(r["result"]["moved"], 1, "{r}");
    assert!(ui.call("pane.info", json!({"pane":held}))["result"]["limit"].is_null());
    let out = ui.attach_until(third, &["MARK-MOVED"]);
    assert!(out.contains("MARK-MOVED"), "{out}");
    assert_eq!(ui.call("pane.limit_move", json!({"pane":held,"to":"third-1"}))["error"]["code"], "no_limit");
    assert_eq!(ui.call("pane.limit_brief", json!({"pane":held}))["error"]["code"], "no_limit");
    // TECH 80: the handover draft holds what the daemon knows (the user's open task); the summary the user edited goes
    // first and redacted, then what was held. A target closed after the dialog opened moves nothing.
    assert!(ui.call("msg.send", json!({"to":held,"body":"MARK-GOAL task title","force":true})).get("result").is_some());
    ch.call("hook", json!({"agent":"claude","status":"done","limit":"rate_limit","last":"a".repeat(4000)}));
    let r = src.call("send", json!({"to":"held-1","body":"MARK-AFTER","queue":true}));
    assert_eq!(r["result"]["result"], "queued", "{r}");
    let b = ui.call("pane.limit_brief", json!({"pane":held}))["result"].clone();
    assert_eq!(b["held"], 1, "{b}");
    assert_eq!(b["goal"], "MARK-GOAL task title", "{b}");
    // the agent's last answer is only a draft line, so a long one can't crowd out what the user types
    assert_eq!(b["last"].as_str().unwrap().chars().count(), 601, "{b}");
    // too long = refused whole, never cut, and nothing moves
    let long = "b".repeat(4001);
    assert_eq!(ui.call("pane.limit_move", json!({"pane":held,"to_pane":third,"brief":long}))["error"]["code"], "brief_too_long");
    let brief = "Goal: MARK-BRIEF\nKey: sk-ant-api03-abc";
    assert_eq!(ui.call("pane.limit_move", json!({"pane":held,"to_pane":9_999_999,"brief":brief}))["error"]["code"], "no_such_pane");
    assert_eq!(ui.call("pane.limit_move", json!({"pane":held,"to_pane":held,"brief":brief}))["error"]["code"], "bad_params");
    assert_eq!(ui.call("pane.info", json!({"pane":held}))["result"]["limit"]["queued"], 1);
    let r = ui.call("pane.limit_move", json!({"pane":held,"to_pane":third,"brief":brief}));
    assert_eq!(r["result"]["moved"], 1, "{r}");
    let out = ui.attach_until(third, &["MARK-AFTER"]);
    let (at_brief, at_after) = (out.find("MARK-BRIEF"), out.find("MARK-AFTER"));
    assert!(at_brief.is_some() && at_brief < at_after, "{out}");
    assert!(!out.contains("sk-ant-api03"), "{out}");
    // the agent working again ends a hold
    ch.call("hook", json!({"agent":"claude","status":"done","limit":"billing_error"}));
    assert!(!ui.call("pane.info", json!({"pane":held}))["result"]["limit"].is_null());
    ch.call("hook", json!({"agent":"claude","status":"working"}));
    assert!(ui.call("pane.info", json!({"pane":held}))["result"]["limit"].is_null());
}

/// FR-32: Claude's `StopFailure` with `authentication_failed` (and nothing else) puts the next step on the pane; working again clears it.
#[test]
fn fr32_login_failure_from_hook_shows_next_step() {
    let d = start("login32");
    let mut ui = Cli::ui(&d);
    let g = env!("CARGO_BIN_EXE_gembala");
    profiles(&d, &mut ui, &sh_profile("loginp", &format!("stty raw -echo; '{g}' token > '{}/p.token'; cat -v", d.dir.display())), "loginp");
    let pane = ui.call("pane.create", json!({"profile":"loginp", "workspace":"w"}))["result"]["pane"].as_u64().unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    let token = loop {
        if let Ok(t) = std::fs::read_to_string(d.dir.join("p.token")) && !t.trim().is_empty() { break t; }
        assert!(Instant::now() < deadline, "token missing");
        std::thread::sleep(Duration::from_millis(20));
    };
    let mut c = Cli::connect(&d, "pane.sock");
    assert_eq!(c.call("hello", json!({"proto":1,"client":"cli","token":token.trim()}))["result"]["proto"], 1);
    c.call("hook", json!({"agent":"claude","status":"done","limit":"server_error"}));
    assert!(ui.call("pane.info", json!({"pane":pane}))["result"]["login"].is_null());
    c.call("hook", json!({"agent":"claude","status":"done","limit":"authentication_failed"}));
    let step = ui.call("pane.info", json!({"pane":pane}))["result"]["login"].as_str().unwrap_or_default().to_string();
    assert!(step.contains("/login") && step.contains("claude auth login"), "{step}");
    c.call("hook", json!({"agent":"claude","status":"working"}));
    assert!(ui.call("pane.info", json!({"pane":pane}))["result"]["login"].is_null());
}

/// Hop inheritance: dropping `reply_to` does not start a fresh chain while the request typed into the sender is still open;
/// answering it does.
#[test]
fn hop_is_inherited_without_reply_to_until_the_request_is_answered() {
    let d = start("hopinh");
    let mut ui = Cli::ui(&d);
    let g = env!("CARGO_BIN_EXE_gembala");
    let script = |name: &str| format!("stty raw -echo; '{g}' token > '{}/{name}.token'; cat -v", d.dir.display());
    profiles(&d, &mut ui, &(sh_profile("pinga", &script("pinga")) + &sh_profile("pingb", &script("pingb"))), "pingb");
    for p in ["pinga", "pingb"] {
        ui.call("pane.create", json!({"profile":p, "workspace":"w"}));
    }
    let client = |name: &str| {
        let path = d.dir.join(format!("{name}.token"));
        let deadline = Instant::now() + Duration::from_secs(10);
        let token = loop {
            if let Ok(t) = std::fs::read_to_string(&path) && !t.trim().is_empty() { break t; }
            assert!(Instant::now() < deadline, "token missing");
            std::thread::sleep(Duration::from_millis(20));
        };
        let mut c = Cli::connect(&d, "pane.sock");
        assert_eq!(c.call("hello", json!({"proto":1,"client":"cli","token":token.trim()}))["result"]["proto"], 1);
        c
    };
    let (mut ca, mut cb) = (client("pinga"), client("pingb"));
    for c in [&mut ca, &mut cb] {
        assert!(c.call("hook", json!({"agent":"omp","status":"idle"})).get("result").is_some());
    }
    std::thread::sleep(Duration::from_millis(600));
    let send = |c: &mut Cli, to: &str| c.call("send", json!({"to":to,"body":"x","queue":true}));
    // a→b (hop 0), b→a (1), a→b (2), b→a (3), all without reply_to and all still open
    let mut ids = Vec::new();
    for (from_a, to) in [(true, "pingb-1"), (false, "pinga-1"), (true, "pingb-1"), (false, "pinga-1")] {
        let r = if from_a { send(&mut ca, to) } else { send(&mut cb, to) };
        assert_eq!(r["result"]["result"], "accepted", "{r}");
        ids.push(r["result"]["id"].as_str().unwrap().to_string());
    }
    let r = send(&mut ca, "pingb-1");
    assert_eq!(r["result"]["reason"], "hop_limit", "{r}");
    // a answers the request that was typed into it: its next message is a new chain
    let last_to_a = ids[3].clone();
    assert!(ca.call("reply", json!({"msg_id": last_to_a, "body": "done"})).get("result").is_some());
    let r = send(&mut ca, "pingb-1");
    assert_eq!(r["result"]["result"], "accepted", "{r}");
}

/// FR-114: `gembala bridge` as ssh would run it, over its own stdio, in an isolated run folder and config.
struct Bridge {
    child: Child,
    r: BufReader<std::process::ChildStdout>,
    id: u64,
}

impl Bridge {
    fn open(dir: &std::path::Path) -> Bridge {
        Bridge::open_env(dir, &[])
    }

    fn open_env(dir: &std::path::Path, env: &[(&str, &PathBuf)]) -> Bridge {
        let mut child = Command::new(env!("CARGO_BIN_EXE_gembala"))
            .arg("bridge")
            .envs(env.iter().map(|(k, v)| (*k, v.as_os_str())))
            .env("GEMBALA_RUNDIR", dir)
            .env("GEMBALA_CONFIG", dir.join("cfg/config.toml"))
            .env("GEMBALA_IDLE_SECS", "1")
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        let r = BufReader::new(child.stdout.take().unwrap());
        Bridge { child, r, id: 0 }
    }

    fn call(&mut self, method: &str, params: Value) -> Value {
        self.id += 1;
        let req = json!({"id": self.id, "method": method, "params": params});
        // the bridge may be gone already when the daemon ended this session: the same answer as a closed one
        if writeln!(self.child.stdin.as_mut().unwrap(), "{req}").is_err() {
            return Value::Null;
        }
        loop {
            let mut l = String::new();
            if self.r.read_line(&mut l).unwrap_or(0) == 0 {
                return Value::Null;
            }
            let v: Value = serde_json::from_str(&l).unwrap_or(Value::Null);
            if v["id"] == self.id {
                return v;
            }
        }
    }

    /// challenge, then hello signed with `seed`'s key as pair `id`
    fn hello(&mut self, seed: u8, id: &str) -> Value {
        use ed25519_dalek::{Signer, SigningKey};
        let c = self.call("pair.challenge", json!({"id": id}))["result"].clone();
        let msg = format!("gembala-pair-v1\n{}\n{}\n{}", c["nonce"].as_str().unwrap(), c["boot"].as_str().unwrap(), c["host"].as_str().unwrap());
        let sig = B64.encode(SigningKey::from_bytes(&[seed; 32]).sign(msg.as_bytes()).to_bytes());
        self.call("hello", json!({"proto": 1, "client": "ui", "pair": {"id": id, "sig": sig}}))
    }
}

/// A daemon started by `gembala bridge` is nobody's child: a test that panics before `daemon.stop` would leave it running,
/// with its panes and its phone door port (47600-47609, ten in all). It is found by the socket in this test's own folder,
/// so no other daemon is touched. Declared before the bridges = dropped after them.
struct Headless(PathBuf);

impl Headless {
    fn pid(&self) -> Option<i32> {
        use std::os::fd::AsRawFd;
        let s = UnixStream::connect(self.0.join("pane.sock")).ok()?;
        #[cfg(target_os = "macos")]
        let pid = {
            let (mut pid, mut len) = (0 as libc::pid_t, std::mem::size_of::<libc::pid_t>() as libc::socklen_t);
            let rc = unsafe { libc::getsockopt(s.as_raw_fd(), libc::SOL_LOCAL, libc::LOCAL_PEERPID, (&raw mut pid).cast(), &mut len) };
            if rc == 0 { pid } else { 0 }
        };
        #[cfg(target_os = "linux")]
        let pid = {
            let mut c: libc::ucred = unsafe { std::mem::zeroed() };
            let mut len = std::mem::size_of::<libc::ucred>() as libc::socklen_t;
            let rc = unsafe { libc::getsockopt(s.as_raw_fd(), libc::SOL_SOCKET, libc::SO_PEERCRED, (&raw mut c).cast(), &mut len) };
            if rc == 0 { c.pid } else { 0 }
        };
        (pid > 1).then_some(pid)
    }
}

impl Drop for Headless {
    fn drop(&mut self) {
        if let Some(pid) = self.pid() {
            unsafe { libc::kill(pid, libc::SIGKILL) };
        }
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn a_panicking_test_leaves_no_headless_daemon() {
    let dir = std::env::temp_dir().join(format!("gbl-{}-nosisa", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::DirBuilder::new().mode(0o700).create(&dir).unwrap();
    let a = "00000000000000a1";
    assert_eq!(pair_cli(&dir, 1, a)["status"], "paired");
    let pid = std::sync::Mutex::new(0);
    let r = std::panic::catch_unwind(|| {
        let guard = Headless(dir.clone());
        let mut x = Bridge::open(&dir);
        assert!(x.hello(1, a).get("result").is_some());
        // a pane keeps it from leaving by itself when idle
        x.call("pane.create", json!({"cmd": "sleep 60"}));
        *pid.lock().unwrap() = guard.pid().unwrap();
        std::panic::resume_unwind(Box::new("as a failing assert would"));
    });
    assert!(r.is_err());
    let pid = *pid.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let t0 = Instant::now();
    while unsafe { libc::kill(pid, 0) } == 0 {
        assert!(t0.elapsed() < Duration::from_secs(10), "daemon {pid} outlived its test");
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(!dir.exists());
}

impl Drop for Bridge {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn pub_key(seed: u8) -> String {
    B64.encode(ed25519_dalek::SigningKey::from_bytes(&[seed; 32]).verifying_key().to_bytes())
}

fn pair_cli(dir: &std::path::Path, seed: u8, id: &str) -> Value {
    let mut c = Command::new(env!("CARGO_BIN_EXE_gembala"))
        .arg("pair")
        .env("GEMBALA_CONFIG", dir.join("cfg/config.toml"))
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    writeln!(c.stdin.take().unwrap(), "{}", json!({"pub": pub_key(seed), "name": format!("mac-{seed}"), "id": id})).unwrap();
    let out = c.wait_with_output().unwrap();
    serde_json::from_slice(&out.stdout).unwrap_or(Value::Null)
}

#[test]
fn ssh_bridge_pairing() {
    let dir = std::env::temp_dir().join(format!("gbl-{}-bridge", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let _daemon = Headless(dir.clone());
    std::fs::DirBuilder::new().mode(0o700).create(&dir).unwrap();
    let (a, b) = ("00000000000000a1", "00000000000000b2");

    // no daemon yet: bridge starts a headless one; nobody is paired, so no signature passes
    let mut x = Bridge::open(&dir);
    assert_eq!(x.hello(1, a)["error"]["code"], "unauthorized");
    drop(x);

    // first pair is trusted (SEC-44 (2)) and takes effect on the running daemon
    assert_eq!(pair_cli(&dir, 1, a)["status"], "paired");
    let mut ok = Bridge::open(&dir);
    let r = ok.hello(1, a);
    assert!(r.get("result").is_some(), "{r}");
    assert!(ok.call("pane.list", json!({})).get("result").is_some());

    // a nonce is used once; another key under the same id fails; hello without a challenge fails
    let mut x = Bridge::open(&dir);
    let c = x.call("pair.challenge", json!({"id": a}))["result"].clone();
    assert!(c["nonce"].is_string() && c["pairs_fp"].is_string());
    assert_eq!(x.hello(2, a)["error"]["code"], "unauthorized");
    let mut x = Bridge::open(&dir);
    assert_eq!(x.call("hello", json!({"proto": 1, "pair": {"id": a, "sig": "AAAA"}}))["error"]["code"], "unauthorized");

    // the second Mac waits for approval from the paired one
    assert_eq!(pair_cli(&dir, 2, b)["status"], "pending");
    let mut x = Bridge::open(&dir);
    assert_eq!(x.hello(2, b)["error"]["code"], "unauthorized");
    let l = ok.call("pair.list", json!({}));
    assert_eq!(l["result"]["pending"][0]["id"], b, "{l}");
    let fp = l["result"]["fp"].clone();
    assert!(ok.call("pair.approve", json!({"id": b}))["result"]["active"][1]["id"] == b);
    let mut x = Bridge::open(&dir);
    assert!(x.hello(2, b).get("result").is_some());

    // SEC-44 (3): rewriting the file under a running daemon changes nothing until a restart
    std::fs::write(dir.join("cfg/pairs.json"), json!({"active": [{"id": "00000000000000c3", "key": pub_key(3)}], "pending": []}).to_string()).unwrap();
    let mut x = Bridge::open(&dir);
    assert!(x.hello(1, a).get("result").is_some());
    let mut x = Bridge::open(&dir);
    assert_eq!(x.hello(3, "00000000000000c3")["error"]["code"], "unauthorized");
    assert_ne!(ok.call("pair.list", json!({}))["result"]["fp"], fp); // b was approved since `fp`

    let _ = ok.call("daemon.stop", json!({}));
    let _ = std::fs::remove_dir_all(&dir);
}

/// FR-125 (TECH 68.3): `host.sleep` frees a running pane and keeps what wakes it: gone from the pane list, listed
/// asleep (also after a restart of the daemon), and back under the same history key and name.
#[test]
fn host_tidurin_pane_yang_hidup() {
    let dir = std::env::temp_dir().join(format!("gbl-{}-hostsleep", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let _daemon = Headless(dir.clone());
    std::fs::DirBuilder::new().mode(0o700).create(&dir).unwrap();
    let a = "00000000000000a1";
    assert_eq!(pair_cli(&dir, 1, a)["status"], "paired");
    let mut x = Bridge::open(&dir);
    assert!(x.hello(1, a).get("result").is_some());
    let made = x.call("pane.create", json!({"cwd": dir.display().to_string(), "workspace": "kebun"}))["result"].clone();
    let (pane, key) = (made["pane"].clone(), made["hist"].clone());
    // FR-119 (TECH 70.2): what the machine and the pane use, on macOS too; sizes and times only
    let s = x.call("host.stats", json!({}))["result"].clone();
    assert!(s["ram"]["total"].as_u64() > s["ram"]["available"].as_u64() && s["cpu"]["busy"].as_u64() > Some(0) && s["daemon"]["rss"].as_u64() > Some(0), "{s}");
    let p = s["panes"][0].as_object().unwrap();
    assert!(p["pane"] == pane && p["rss"].as_u64() > Some(0) && p["cpu_ms"].is_u64() && p.len() == 3, "{s}");
    assert_eq!(x.call("host.sleep", json!({"pane": 999}))["error"]["code"], "no_such_pane");
    assert_eq!(x.call("host.sleep", json!({"pane": pane}))["result"]["key"], key);
    let asleep = x.call("host.panes", json!({}))["result"]["asleep"].clone();
    assert_eq!((&asleep[0]["key"], &asleep[0]["state"], &asleep[0]["name"]), (&key, &json!("tidur"), &made["name"]), "{asleep}");
    // asleep twice is not a thing: the pane is closing or gone
    assert_eq!(x.call("host.sleep", json!({"pane": pane}))["error"]["code"], "no_such_pane");
    let t0 = Instant::now();
    while x.call("pane.list", json!({}))["result"] != json!([]) {
        assert!(t0.elapsed() < Duration::from_secs(10), "the slept pane never closed");
        std::thread::sleep(Duration::from_millis(50));
    }
    // its exit did not take the record with it
    let file = std::fs::read_to_string(dir.join("cfg/panes.json")).unwrap();
    assert!(file.contains(key.as_str().unwrap()), "{file}");
    let woke = x.call("host.wake", json!({"key": key}))["result"].clone();
    assert_eq!((&woke["hist"], &woke["name"]), (&key, &made["name"]), "{woke}");
    assert_eq!(x.call("host.panes", json!({}))["result"]["asleep"], json!([]));
    let _ = x.call("daemon.stop", json!({}));
    let _ = std::fs::remove_dir_all(&dir);
}

/// FR-127, SEC-46: a console gets in with the code only, five tries, never from a pane; it has its own few methods; a new
/// code, "off" and a kick end it at once and the pane keeps running at its old size.
#[test]
fn host_console_kode_dan_hak() {
    let dir = std::env::temp_dir().join(format!("gbl-{}-console", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let _daemon = Headless(dir.clone());
    std::fs::DirBuilder::new().mode(0o700).create(&dir).unwrap();
    let a = "00000000000000a1";
    assert_eq!(pair_cli(&dir, 1, a)["status"], "paired");
    let mut ui = Bridge::open(&dir);
    assert!(ui.hello(1, a).get("result").is_some());
    let enter = |code: Value| {
        let mut c = Bridge::open(&dir);
        let r = c.call("hello", json!({"proto": 1, "client": "console", "code": code, "from": "10.0.0.9"}));
        (c, r)
    };
    let err = |code: Value| enter(code).1["error"]["code"].as_str().unwrap_or("in").to_string();
    // off until the app turns it on
    assert_eq!(err(json!("x")), "console_off");
    let made = ui.call("pane.create", json!({"workspace": "kebun", "rows": 40, "cols": 120}))["result"].clone();
    let on = ui.call("console.enable", json!({"lang": "id"}))["result"].clone();
    let code = on["code"].as_str().unwrap().to_string();
    assert_eq!(code.split(' ').count(), 6);
    let file = std::fs::read_to_string(dir.join("cfg/console.json")).unwrap();
    // the whole code: a single word of it can be "name" or "salt", which the file has as its own field names
    assert!(!file.contains(&code) && !on["status"].to_string().contains(&code), "{file}");
    assert_eq!(std::os::unix::fs::PermissionsExt::mode(&std::fs::metadata(dir.join("cfg/console.json")).unwrap().permissions()) & 0o777, 0o600);
    // asking without a code is not a try
    for _ in 0..7 {
        assert_eq!(err(Value::Null), "code_required");
    }
    // the right code from inside a pane (a pane's env drops GEMBALA_*: without these it would reach the user's own daemon)
    let out = dir.join("dalam.txt");
    let cmd = format!("(printf '%s\\n' '{}'; sleep 2) | GEMBALA_RUNDIR='{}' GEMBALA_CONFIG='{}/cfg/config.toml' {} bridge > {}", json!({"id": 1, "method": "hello", "params": {"proto": 1, "client": "console", "code": code}}), dir.display(), dir.display(), env!("CARGO_BIN_EXE_gembala"), out.display());
    ui.call("pane.create", json!({"cmd": cmd, "workspace": "kebun"}));
    let t0 = Instant::now();
    while !std::fs::read_to_string(&out).unwrap_or_default().contains("in_pane") {
        assert!(t0.elapsed() < Duration::from_secs(15), "{}", std::fs::read_to_string(&out).unwrap_or_default());
        std::thread::sleep(Duration::from_millis(50));
    }

    let (mut c, r) = enter(json!(format!(" {} ", code.to_uppercase().replace(' ', "-"))));
    assert_eq!(r["result"]["lang"], "id", "{r}");
    let l = c.call("console.list", json!({}))["result"].clone();
    assert!(l["panes"].as_array().unwrap().iter().any(|p| p["name"] == made["name"]), "{l}");
    for m in ["config.set", "pair.approve", "console.enable", "console.disable", "console.status", "pane.create", "pane.close", "pane.list", "host.sleep", "host.forget", "cc.attach", "msg.list"] {
        assert_eq!(c.call(m, json!({"pane": made["pane"]}))["error"]["code"], "not_allowed", "{m}");
    }
    // open it: this terminal's size, typing works, the app sees who and where
    let r = c.call("pane.attach", json!({"pane": made["pane"], "rows": 23, "cols": 80}));
    assert_eq!((&r["result"]["rows"], &r["result"]["cols"]), (&json!(23), &json!(80)), "{r}");
    let s = ui.call("console.status", json!({}))["result"]["sessions"].clone();
    assert_eq!((&s[0]["from"], &s[0]["pane"]), (&json!("10.0.0.9"), &made["pane"]), "{s}");
    let mark = dir.join("ketik.txt");
    c.call("pane.write", json!({"pane": made["pane"], "data": B64.encode(format!("echo ya > {}\r", mark.display()))}));
    let t0 = Instant::now();
    while !mark.exists() {
        assert!(t0.elapsed() < Duration::from_secs(10), "typing never reached the pane");
        std::thread::sleep(Duration::from_millis(50));
    }
    // typing in the app takes the size over, an answer xterm sends by itself doesn't
    assert_eq!(s[0]["size"], json!({"rows": 23, "cols": 80}), "{s}");
    ui.call("pane.write", json!({"pane": made["pane"], "data": B64.encode("\x1b[?1;2c")}));
    assert_eq!(ui.call("console.status", json!({}))["result"]["sessions"][0]["size"]["cols"], 80);
    ui.call("pane.write", json!({"pane": made["pane"], "data": B64.encode("x")}));
    assert_eq!(ui.call("console.status", json!({}))["result"]["sessions"][0]["size"], Value::Null);
    // a kick ends this one; the pane lives on at its old size, and the code still works
    ui.call("console.kick", json!({"id": s[0]["id"]}));
    assert!(c.call("console.list", json!({})).get("result").is_none());
    let t0 = Instant::now();
    loop {
        let r = ui.call("pane.attach", json!({"pane": made["pane"]}))["result"].clone();
        if (&r["rows"], &r["cols"]) == (&json!(40), &json!(120)) { break; }
        assert!(t0.elapsed() < Duration::from_secs(5), "{r}");
        std::thread::sleep(Duration::from_millis(50));
    }
    let (mut c, r) = enter(json!(code));
    assert!(r.get("result").is_some(), "{r}");
    // a new code ends the open one and the old code
    let code2 = ui.call("console.enable", json!({}))["result"]["code"].as_str().unwrap().to_string();
    assert!(c.call("console.list", json!({})).get("result").is_none());
    for _ in 0..4 {
        assert_eq!(err(json!(code)), "bad_code");
    }
    assert_eq!(err(json!(code)), "console_locked");
    assert_eq!(err(json!(code2)), "console_locked");
    // the file changed behind the daemon's back
    let code3 = ui.call("console.enable", json!({}))["result"]["code"].clone();
    std::fs::write(dir.join("cfg/console.json"), &file).unwrap();
    assert_eq!((err(json!(code)), err(code3)), ("console_changed".into(), "console_changed".into()));
    ui.call("console.disable", json!({}));
    assert!(!dir.join("cfg/console.json").exists());
    assert_eq!(err(json!(code2)), "console_off");
    let log: String = std::fs::read_dir(dir.join("cfg/audit")).unwrap().flatten().filter(|e| e.path().extension().is_some_and(|x| x == "jsonl")).map(|e| std::fs::read_to_string(e.path()).unwrap()).collect();
    assert!(log.contains("console_open") && log.contains("console_wrong_code") && !log.contains(&code) && !log.contains(&code2), "{log}");
    let _ = ui.call("daemon.stop", json!({}));
    let _ = std::fs::remove_dir_all(&dir);
}

/// FR-125, SEC-4/5: a message may not wake a sleeping pane its sender could not write to. None of these start.
#[test]
fn host_pesan_tidak_bangunin_tanpa_izin() {
    let dir = std::env::temp_dir().join(format!("gbl-{}-hostacl", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let _daemon = Headless(dir.clone());
    std::fs::DirBuilder::new().mode(0o700).create(&dir).unwrap();
    let a = "00000000000000a1";
    assert_eq!(pair_cli(&dir, 1, a)["status"], "paired");
    let rec = |n: u8, name: &str, ws: &str, policy: &str, muted: bool| json!({"key": format!("00000000000000c{n}"), "name": name, "aliases": [], "agent": "claude",
        "workspace": ws, "cwd": null, "session": null, "status": "idle", "state": "tidur", "since": 1, "policy": policy, "muted": muted, "born": {"profile": "claude"}});
    let list = [rec(1, "lain", "w2", "auto", false), rec(2, "tolak", "w1", "deny", false), rec(3, "tanya", "w1", "confirm", false), rec(4, "bisu", "w1", "auto", true)];
    std::fs::write(dir.join("cfg/panes.json"), json!({"panes": list}).to_string()).unwrap();
    let mut x = Bridge::open(&dir);
    assert!(x.hello(1, a).get("result").is_some());
    for (name, code) in [("lain", "acl_denied"), ("tolak", "acl_denied"), ("tanya", "target_asleep"), ("bisu", "target_asleep")] {
        let out = dir.join(format!("{name}.txt"));
        let cmd = format!("{} send {name} halo > {} 2>&1", env!("CARGO_BIN_EXE_gembala"), out.display());
        x.call("pane.create", json!({"cmd": cmd, "workspace": "w1"}));
        let t0 = Instant::now();
        while !std::fs::read_to_string(&out).unwrap_or_default().contains(code) {
            assert!(t0.elapsed() < Duration::from_secs(15), "{name}: {}", std::fs::read_to_string(&out).unwrap_or_default());
            std::thread::sleep(Duration::from_millis(50));
        }
    }
    assert_eq!(x.call("host.panes", json!({}))["result"]["asleep"].as_array().map(Vec::len), Some(4));
    let _ = x.call("daemon.stop", json!({}));
    let _ = std::fs::remove_dir_all(&dir);
}

/// FR-125 (TECH 68.2): a host's panes outlive its daemon on disk. After a restart they are listed asleep, nothing runs
/// on its own, and `host.wake` brings one back under the same history key and name.
#[test]
fn host_ingat_pane_setelah_daemon_mati() {
    let dir = std::env::temp_dir().join(format!("gbl-{}-hostpanes", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let _daemon = Headless(dir.clone());
    std::fs::DirBuilder::new().mode(0o700).create(&dir).unwrap();
    let a = "00000000000000a1";
    assert_eq!(pair_cli(&dir, 1, a)["status"], "paired");
    let file = dir.join("cfg/panes.json");
    let saved = || serde_json::from_str::<Value>(&std::fs::read_to_string(&file).unwrap_or_default()).unwrap_or(Value::Null);
    // the daemon is gone once its bridge closes
    let stop = |mut x: Bridge| {
        let _ = x.call("daemon.stop", json!({}));
        let t0 = Instant::now();
        while !x.call("pane.list", json!({})).is_null() {
            assert!(t0.elapsed() < Duration::from_secs(10), "the daemon never stopped");
        }
    };

    let mut x = Bridge::open(&dir);
    assert!(x.hello(1, a).get("result").is_some());
    assert_eq!(x.call("host.panes", json!({}))["result"]["asleep"], json!([]));
    let made = x.call("pane.create", json!({"cwd": dir.display().to_string(), "workspace": "kebun"}))["result"].clone();
    let (key, name) = (made["hist"].as_str().unwrap().to_string(), made["name"].clone());
    // written when the pane is made, not at the next 15-second save
    assert_eq!(saved()["panes"][0]["key"], key.as_str());
    assert_eq!(std::os::unix::fs::PermissionsExt::mode(&std::fs::metadata(&file).unwrap().permissions()) & 0o777, 0o600);
    // a pane the user closes is forgotten
    let gone = x.call("pane.create", json!({}))["result"]["pane"].clone();
    x.call("pane.close", json!({"pane": gone}));
    let t0 = Instant::now();
    while saved()["panes"].as_array().is_none_or(|l| l.len() != 1) {
        assert!(t0.elapsed() < Duration::from_secs(10), "{}", saved());
        std::thread::sleep(Duration::from_millis(50));
    }
    stop(x);

    // restart: listed asleep, not running
    let mut x = Bridge::open(&dir);
    assert!(x.hello(1, a).get("result").is_some());
    let asleep = x.call("host.panes", json!({}))["result"]["asleep"].clone();
    assert_eq!(asleep.as_array().map(Vec::len), Some(1), "{asleep}");
    assert_eq!((&asleep[0]["key"], &asleep[0]["state"], &asleep[0]["workspace"]), (&json!(key), &json!("tidur"), &json!("kebun")));
    assert_eq!(x.call("pane.list", json!({}))["result"], json!([]));
    let woke = x.call("host.wake", json!({"key": key}))["result"].clone();
    assert_eq!((&woke["hist"], &woke["name"]), (&json!(key), &name), "{woke}");
    assert_eq!(x.call("host.panes", json!({}))["result"]["asleep"], json!([]));
    assert_eq!(x.call("host.wake", json!({"key": key}))["error"]["code"], "no_such_pane");
    stop(x);

    // an agent that was mid-turn is `keputus`; without a session id it is never started as a new session unasked
    let k2 = "00000000000000b2";
    std::fs::write(&file, json!({"panes": [
        {"key": k2, "name": "claude-1", "agent": "claude", "status": "working", "born": {"profile": "claude"}},
        {"key": "../x", "born": {}}, {"key": k2}
    ]}).to_string()).unwrap();
    let mut x = Bridge::open(&dir);
    assert!(x.hello(1, a).get("result").is_some());
    let asleep = x.call("host.panes", json!({}))["result"]["asleep"].clone();
    assert_eq!(asleep.as_array().map(Vec::len), Some(1), "{asleep}");
    assert_eq!(asleep[0]["state"], "keputus");
    assert_eq!(x.call("host.wake", json!({"key": k2}))["error"]["code"], "no_session");
    assert!(x.call("host.forget", json!({"key": k2})).get("result").is_some());
    assert_eq!(saved()["panes"], json!([]));
    stop(x);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn pair_challenge_only_on_headless() {
    let d = start("nopair");
    let mut c = Cli::connect(&d, "ui.sock");
    assert_eq!(c.call("pair.challenge", json!({"id": "00000000000000a1"}))["error"]["code"], "hello_required");
    let mut c = Cli::ui(&d);
    assert_eq!(c.call("pair.list", json!({}))["error"]["code"], "not_headless");
}

/// FR-116 (TECH 73.4): model/effort/context belong to the pane whose status line sent them (identity from `hello`);
/// a new session empties the context; the UI hears a change only when the 5-step value moves.
#[test]
fn fr116_model_konteks_per_pane() {
    let (_d, mut ui, a, b, mut ca, _cb) = agent_pair("fr116");
    let info = |ui: &mut Cli, p: u64| ui.call("pane.info", json!({"pane": p}))["result"].clone();
    let metas = |ui: &mut Cli| std::mem::take(&mut ui.events).into_iter().filter(|e| e["event"] == "pane.meta").collect::<Vec<_>>();
    info(&mut ui, a);
    metas(&mut ui);
    // a forged `pane` in the params doesn't move it to b
    assert!(ca.call("usage", json!({"pane": b, "model": "Opus 5.5", "effort": "high", "ctx": 41})).get("result").is_some());
    let ia = info(&mut ui, a);
    assert_eq!((ia["model"].as_str(), ia["effort"].as_str(), ia["ctx"].as_u64()), (Some("Opus 5.5"), Some("high"), Some(41)), "{ia}");
    let ib = info(&mut ui, b);
    assert!(ib["model"].is_null() && ib["effort"].is_null() && ib["ctx"].is_null(), "{ib}");
    let ev = metas(&mut ui);
    assert_eq!((ev.len(), ev[0]["params"]["pane"].as_u64()), (1, Some(a)), "{ev:?}");
    // 41 -> 42 stays at 40: no event; 44 rounds to 45: one event; unknown effort and a bad ctx are ignored
    ca.call("usage", json!({"ctx": 42}));
    ca.call("usage", json!({"effort": "turbo", "ctx": 400}));
    info(&mut ui, a);
    assert!(metas(&mut ui).is_empty(), "same 5-step value");
    ca.call("usage", json!({"ctx": 44}));
    info(&mut ui, a);
    assert_eq!(metas(&mut ui).len(), 1);
    // a new session: context unknown again, model kept
    assert!(ca.call("hook", json!({"agent": "omp", "status": "start"})).get("result").is_some());
    let ia = info(&mut ui, a);
    assert_eq!((ia["model"].as_str(), ia["ctx"].is_null()), (Some("Opus 5.5"), true), "{ia}");
}

/// A stand-in `tailscale` (FR-124): signed in, keeps one `serve` entry in a file
fn fake_tailscale(tag: &str) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let dir = std::env::temp_dir().join(format!("gbl-{}-{tag}-ts", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (bin, cfg) = (dir.join("tailscale"), dir.join("serve.json"));
    let _ = std::fs::remove_file(&cfg);
    // like the Mac app's binary: without this variable it isn't a CLI
    std::fs::write(&bin, format!(r#"#!/bin/sh
[ "$TAILSCALE_BE_CLI" = 1 ] || {{ echo 'not a CLI'; exit 0; }}
case "$1 $2" in
"status --json") echo '{{"BackendState":"Running","Self":{{"DNSName":"mac.x.ts.net.","TailscaleIPs":["127.0.0.1"]}}}}' ;;
"serve status") cat '{c}' 2>/dev/null || echo '{{}}' ;;
"serve --bg") p=${{3#--tcp=}}; echo "{{\"TCP\":{{\"$p\":{{\"TCPForward\":\"127.0.0.1:$p\"}}}}}}" > '{c}' ;;
*) rm -f '{c}' ;;
esac
"#, c = cfg.display())).unwrap();
    std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).unwrap();
    bin
}

struct Phone {
    s: std::net::TcpStream,
    l: gembala_link::Link,
    id: u64,
}

impl Phone {
    fn dial(inv: &gembala_link::Invite, private: &[u8]) -> Phone {
        let mut s = std::net::TcpStream::connect((inv.host.as_str(), inv.port)).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
        let l = gembala_link::connect(&mut s, private, &inv.key).unwrap();
        Phone { s, l, id: 0 }
    }

    fn send(&mut self, v: Value) {
        self.l.tx.send(&mut self.s, &v.to_string()).unwrap();
    }

    /// `Null` = the daemon hung up
    fn recv(&mut self) -> Value {
        self.l.rx.recv(&mut self.s, 4 << 20).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or(Value::Null)
    }

    fn hello(inv: &gembala_link::Invite, private: &[u8]) -> Phone {
        let mut p = Phone::dial(inv, private);
        p.send(json!({"method": "hello", "params": {"proto": 1, "lang": "id"}}));
        p
    }

    fn call(&mut self, m: &str, params: Value) -> Value {
        self.id += 1;
        self.send(json!({"id": self.id, "method": m, "params": params}));
        loop {
            let v = self.recv();
            if v.is_null() || v["id"] == self.id {
                return v;
            }
        }
    }

    fn event(&mut self, name: &str, ok: impl Fn(&Value) -> bool) -> Value {
        loop {
            let v = self.recv();
            assert!(!v.is_null(), "hung up before {name}");
            if v["event"] == name && ok(&v["params"]) {
                return v["params"].clone();
            }
        }
    }
}

fn mobile_until(ui: &mut Cli, what: &str, ok: impl Fn(&Value) -> bool) -> Value {
    let t0 = Instant::now();
    loop {
        let v = ui.call("mobile.status", json!({}))["result"].clone();
        if ok(&v) {
            return v;
        }
        assert!(t0.elapsed() < Duration::from_secs(20), "{what}: {}", v["error"]);
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// TECH 79.8, FR-123 (14): a phone's background connection asks for kinds of notice and gets only those: no pane list,
/// no screens. A notice that was answered elsewhere is taken back.
#[test]
fn tech79_phone_gets_its_own_notices() {
    use std::os::unix::fs::PermissionsExt;
    let ts = fake_tailscale("kabar");
    let away = PathBuf::from("1");
    let d = start_env("kabar", 3600, &[("GEMBALA_TAILSCALE", &ts), ("GEMBALA_TG_AWAY", &away)]);
    let dlg = format!("{}/tests/dialogs/codex-0.167.0-net-y.txt", env!("CARGO_MANIFEST_DIR"));
    let run = d.dir.join("run.sh");
    let token = d.dir.join("token");
    std::fs::write(&run, format!("#!/bin/sh\n'{}' token > '{}'\ncat '{dlg}'; sleep 60\n", env!("CARGO_BIN_EXE_gembala"), token.display())).unwrap();
    std::fs::set_permissions(&run, std::fs::Permissions::from_mode(0o755)).unwrap();
    let mut ui = Cli::ui(&d);
    profiles(&d, &mut ui, &format!("[[profile]]\nid = \"codex\"\ncommand = {}\n", json!(run.to_string_lossy())), "run.sh");
    ui.call("mobile.on", json!({"on": true}));
    mobile_until(&mut ui, "door", |v| v["open"] == true && v["busy"] == false);
    let (private, _) = gembala_link::keypair().unwrap();
    let (inv, mut p) = pair_phone(&mut ui, &private);
    p.send(json!({"method": "confirm"}));
    mobile_until(&mut ui, "phone confirm", |v| v["pending"]["phone"] == true);
    ui.call("mobile.approve", json!({"words": p.l.words}));
    p.event("paired", |v| v["ok"] == true);

    let mut bg = Phone::dial(&inv, &private);
    bg.send(json!({"method": "hello", "params": {"proto": 1, "lang": "id", "only": "notices", "notify": ["blocked", "ask", "done", "limit", "bukan jenis"]}}));
    // a phone that asked for nothing gets nothing
    let mut quiet = Phone::dial(&inv, &private);
    quiet.send(json!({"method": "hello", "params": {"proto": 1, "lang": "id", "only": "notices"}}));
    assert_eq!(bg.call("ping", json!({}))["result"], json!({}));
    assert_eq!(quiet.call("ping", json!({}))["result"], json!({}));

    let agent = ui.call("pane.create", json!({"profile": "codex", "rows": 45, "cols": 140}))["result"]["pane"].as_u64().unwrap();
    wait_blocked(&mut ui, agent, "dialog izin Codex");
    // the first thing it is sent: the notice, never a pane list
    let first = bg.recv();
    assert_eq!(first["event"], "notice", "{first}");
    let n = &first["params"];
    assert_eq!(n["kind"], "blocked", "a permission dialog is not the agent's question: {n}");
    assert!(n["text"].as_str().unwrap().contains("curl"), "{n}");
    assert_eq!(n["pane"], agent);
    assert!(n["n"].as_u64().is_some_and(|x| x > 0) && !n["name"].as_str().unwrap().is_empty() && !n["text"].as_str().unwrap().is_empty(), "{n}");
    assert!(!n["text"].as_str().unwrap().contains('\n') || n["text"].as_str().unwrap().len() <= 800, "{n}");
    // saying it is shown has no answer of its own
    bg.send(json!({"method": "notice_ok", "params": {"n": n["n"]}}));
    // FR-123 (14): the agent's own hook says it hit its limit (FR-93). The permission notice goes, a limit notice comes;
    // the same hook says "done", and that one must not come: it would say the agent finished.
    let mut hook = Cli::connect(&d, "pane.sock");
    assert_eq!(hook.call("hello", json!({"proto": 1, "client": "cli", "token": std::fs::read_to_string(&token).unwrap().trim()}))["result"]["proto"], 1);
    assert!(hook.call("hook", json!({"agent": "claude", "status": "done", "limit": "rate_limit"})).get("result").is_some());
    let mut got = vec![bg.recv(), bg.recv()];
    got.sort_by_key(|v| v["event"].as_str().map(str::len));
    assert_eq!((&got[0]["event"], &got[0]["params"]["kind"], &got[0]["params"]["pane"]), (&json!("notice"), &json!("limit"), &json!(agent)), "{got:?}");
    assert!(got[0]["params"]["reset_at"].is_null(), "no usage numbers here, so no reset time: {got:?}");
    assert_eq!((&got[1]["event"], &got[1]["params"]["pane"]), (&json!("notice_gone"), &json!(agent)), "{got:?}");
    std::thread::sleep(Duration::from_millis(300));
    bg.send(json!({"id": 900, "method": "ping"}));
    let next = bg.recv();
    assert_eq!(next["id"], 900, "said after the limit: {next}");
    // a pane with no notice up is closed: nothing more is said
    ui.call("pane.close", json!({"pane": agent}));
    assert_eq!(bg.call("ping", json!({}))["result"], json!({}));
    quiet.s.set_read_timeout(Some(Duration::from_millis(300))).unwrap();
    assert!(quiet.recv().is_null(), "a phone that asked for no kind was told something");
}

/// TECH 79.6, SEC-45 (9): `gembala tutup-hp` on the machine puts every phone out at once and keeps the door shut over
/// a restart; only the paired app opens it again. With no daemon the file is set to off for its next start.
#[test]
fn tech79_phone_door_is_shut_from_the_machine() {
    let ts = fake_tailscale("tutup");
    let mut d = start_env("tutup", 3600, &[("GEMBALA_TAILSCALE", &ts)]);
    let dir = d.dir.clone();
    let mut ui = Cli::ui(&d);
    ui.call("mobile.on", json!({"on": true}));
    mobile_until(&mut ui, "door", |v| v["open"] == true && v["busy"] == false);
    let (private, _) = gembala_link::keypair().unwrap();
    let (inv, mut p) = pair_phone(&mut ui, &private);
    p.send(json!({"method": "confirm"}));
    mobile_until(&mut ui, "phone confirm", |v| v["pending"]["phone"] == true);
    ui.call("mobile.approve", json!({"words": p.l.words}));
    p.event("paired", |v| v["ok"] == true);
    let mut p = Phone::hello(&inv, &private);
    p.event("state", |_| true);

    let cli = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_gembala")).args(args)
            .env("GEMBALA_RUNDIR", &dir).env("GEMBALA_CONFIG", dir.join("cfg/config.toml")).env("GEMBALA_TAILSCALE", &ts)
            .env("SSH_CONNECTION", "100.99.1.2$(id) 5022 100.99.1.3 22")
            .output().unwrap()
    };
    assert!(!cli(&["buka-hp"]).status.success(), "the machine never opens the door");
    assert_eq!(ui.call("mobile.status", json!({}))["result"]["open"], true);
    let out = cli(&["tutup-hp"]);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert!(String::from_utf8_lossy(&out.stderr).contains("1 phone(s)"), "{}", String::from_utf8_lossy(&out.stderr));
    // the phone is out now, and can't come back
    loop {
        if p.recv().is_null() {
            break;
        }
    }
    let st = ui.call("mobile.status", json!({}))["result"].clone();
    assert_eq!((&st["open"], &st["on"], st["phones"].as_array().unwrap().len()), (&json!(false), &json!(false), 1), "{st}");
    // where it came from is the command's own word, cleaned
    assert_eq!(st["closed"]["from"], "100.99.1.2id", "{st}");
    assert!(st["closed"]["at"].as_u64().is_some_and(|t| t > 0));
    assert!(std::net::TcpStream::connect(("127.0.0.1", inv.port)).is_err(), "the door still listens");
    let saved: Value = serde_json::from_str(&std::fs::read_to_string(dir.join("cfg/mobile.json")).unwrap()).unwrap();
    assert_eq!((&saved["on"], &saved["closed"]["from"]), (&json!(false), &json!("100.99.1.2id")));
    // the paired app opens it again, and the note goes
    ui.call("mobile.on", json!({"on": true}));
    let st = mobile_until(&mut ui, "door again", |v| v["open"] == true && v["busy"] == false);
    assert!(st["closed"].is_null(), "{st}");
    Phone::hello(&inv, &private).event("state", |_| true);

    // no daemon: the file says off for the next start
    let _ = ui.call("daemon.stop", json!({}));
    assert!(exited_within(&mut d, Duration::from_secs(5)));
    let out = cli(&["tutup-hp"]);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let saved: Value = serde_json::from_str(&std::fs::read_to_string(dir.join("cfg/mobile.json")).unwrap()).unwrap();
    assert_eq!((&saved["on"], &saved["closed"]["from"], saved["phones"].as_array().unwrap().len()), (&json!(false), &json!("100.99.1.2id"), 1), "{saved}");
}

/// TECH 74.9, pen 167/174: a phone paired with a host sees the panes asleep there, and a message wakes one. A shell
/// stays asleep, and a view-only phone wakes nothing.
#[test]
fn fr123_phone_wakes_a_host_pane() {
    use std::os::unix::fs::PermissionsExt;
    let dir = std::env::temp_dir().join(format!("gbl-{}-hpwake", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let _daemon = Headless(dir.clone());
    std::fs::DirBuilder::new().mode(0o700).recursive(true).create(dir.join("cfg")).unwrap();
    let a = "00000000000000a1";
    assert_eq!(pair_cli(&dir, 1, a)["status"], "paired");
    let run = dir.join("run.sh");
    std::fs::write(&run, "#!/bin/sh\nsleep 60\n").unwrap();
    std::fs::set_permissions(&run, std::fs::Permissions::from_mode(0o755)).unwrap();
    std::fs::write(dir.join("cfg/config.toml"), format!("[[profile]]\nid = \"codex\"\ncommand = {}\n", json!(run.to_string_lossy()))).unwrap();
    let (ka, ks) = ("00000000000000c1", "00000000000000c2");
    std::fs::write(dir.join("cfg/panes.json"), json!({"panes": [
        {"key": ka, "name": "codex-1", "agent": "codex", "workspace": "w1", "session": "019b7a00-0000-7000-8000-0000000000c1", "status": "idle", "policy": "auto", "born": {"profile": "codex"}},
        {"key": ks, "name": "shell-2", "agent": "shell", "workspace": "w1", "status": "idle", "born": {}},
    ]}).to_string()).unwrap();
    let ts = fake_tailscale("hpwake");
    let mut x = Bridge::open_env(&dir, &[("GEMBALA_TAILSCALE", &ts)]);
    assert!(x.hello(1, a).get("result").is_some());
    let until = |x: &mut Bridge, what: &str, ok: &dyn Fn(&Value) -> bool| -> Value {
        let t0 = Instant::now();
        loop {
            let v = x.call("mobile.status", json!({}))["result"].clone();
            if ok(&v) {
                return v;
            }
            assert!(t0.elapsed() < Duration::from_secs(20), "{what}: {v}");
            std::thread::sleep(Duration::from_millis(100));
        }
    };
    x.call("mobile.on", json!({"on": true}));
    until(&mut x, "door", &|v| v["open"] == true && v["busy"] == false);
    x.call("mobile.invite", json!({}));
    let inv = gembala_link::Invite::parse(until(&mut x, "invite", &|v| !v["invite"].is_null())["invite"]["url"].as_str().unwrap()).unwrap();
    let (private, _) = gembala_link::keypair().unwrap();
    let mut p = Phone::dial(&inv, &private);
    p.send(json!({"method": "pair", "params": {"code": inv.code, "name": "Pixel uji"}}));
    p.event("words", |_| true);
    p.send(json!({"method": "confirm"}));
    until(&mut x, "phone confirm", &|v| v["pending"]["phone"] == true);
    x.call("mobile.approve", json!({"words": p.l.words}));
    p.event("paired", |v| v["ok"] == true);

    let mut p = Phone::hello(&inv, &private);
    let state = p.event("state", |_| true);
    let asleep: Vec<&Value> = state["panes"].as_array().unwrap().iter().filter(|r| r["status"] == "asleep").collect();
    assert_eq!(asleep.len(), 2, "{state}");
    assert!(asleep.iter().all(|r| r["id"].is_null() && r["at"].as_u64().is_some()) && asleep.iter().any(|r| r["key"] == ka && r["agent"] == "codex"), "{state}");
    x.call("mobile.write", json!({"on": false}));
    assert_eq!(p.call("wake", json!({"key": ka, "text": "halo"}))["error"], "view_only");
    x.call("mobile.write", json!({"on": true}));
    assert_eq!(p.call("wake", json!({"key": ks, "text": "ls"}))["error"], "shell");
    assert_eq!(p.call("wake", json!({"key": ka, "text": "halo", "cwd": "/"}))["error"], "not_allowed");
    assert_eq!(p.call("wake", json!({"key": "00000000000000ff", "text": "halo"}))["error"], "no_such_pane");
    let woke = p.call("wake", json!({"key": ka, "text": "halo"}));
    let id = woke["result"]["pane"].as_u64().unwrap_or_else(|| panic!("{woke}"));
    let left = x.call("host.panes", json!({}))["result"]["asleep"].clone();
    assert_eq!(left.as_array().map(|l| l.iter().map(|r| r["key"].clone()).collect::<Vec<_>>()), Some(vec![json!(ks)]), "{left}");
    p.event("state", |v| v["panes"].as_array().is_some_and(|l| l.iter().any(|r| r["id"] == id)));
    // pen A313: what was said stays readable while it sleeps, and comes back with it
    let said = |v: &Value| v["result"].as_array().into_iter().flatten().map(|r| r["text"].as_str().unwrap_or_default().to_string()).collect::<Vec<_>>();
    assert_eq!(said(&p.call("chat", json!({"pane": id}))), ["halo"]);
    assert_eq!(x.call("host.sleep", json!({"pane": id, "force": true}))["result"]["key"], ka);
    assert_eq!(said(&p.call("chat", json!({"key": ka}))), ["halo"]);
    assert_eq!(p.call("chat", json!({"key": ks}))["result"], json!([]));
    let woke = p.call("wake", json!({"key": ka, "text": "lagi"}));
    let id = woke["result"]["pane"].as_u64().unwrap_or_else(|| panic!("{woke}"));
    assert_eq!(said(&p.call("chat", json!({"pane": id}))), ["halo", "lagi"]);
    assert_eq!(p.call("chat", json!({"key": ka}))["result"], json!([]));
    // gone for good, or the door shut: nothing is kept
    x.call("host.sleep", json!({"pane": id, "force": true}));
    x.call("host.forget", json!({"key": ka}));
    assert_eq!(p.call("chat", json!({"key": ka}))["result"], json!([]));
    let _ = x.call("daemon.stop", json!({}));
    let _ = std::fs::remove_dir_all(&dir);
}

/// TECH 85.5: a daemon that starts takes the phones off its list that were not seen for `stale_days`, door open or not,
/// and the settings can still name them.
#[test]
fn tech85_old_phones_are_off_the_list_at_the_start() {
    let dir = std::env::temp_dir().join(format!("gbl-{}-hplama", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::DirBuilder::new().mode(0o700).recursive(true).create(dir.join("cfg")).unwrap();
    let a = "00000000000000a1";
    assert_eq!(pair_cli(&dir, 1, a)["status"], "paired");
    let day = 86400;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
    let phone = |id: &str, seen: u64| json!({"id": id, "name": id, "key": gembala_link::encode(&[id.len() as u8; 32]), "since": now - 200 * day, "seen": now - seen * day});
    let (private, _) = gembala_link::keypair().unwrap();
    std::fs::write(dir.join("cfg/mobile.json"), json!({"on": false, "port": 0, "key": gembala_link::encode(&private), "phones": [phone("lama", 91), phone("kemarin", 89)]}).to_string()).unwrap();
    let mut x = Bridge::open_env(&dir, &[]);
    assert!(x.hello(1, a).get("result").is_some());
    let v = x.call("mobile.status", json!({}))["result"].clone();
    assert_eq!((v["phones"].as_array().map(Vec::len), &v["phones"][0]["name"], &v["dropped"][0]["name"], &v["stale_days"]), (Some(1), &json!("kemarin"), &json!("lama"), &json!(90)), "{v}");
    let file = std::fs::read_to_string(dir.join("cfg/mobile.json")).unwrap();
    assert_eq!(serde_json::from_str::<Value>(&file).unwrap()["phones"].as_array().map(Vec::len), Some(1), "{file}");
    let _ = x.call("daemon.stop", json!({}));
    let _ = std::fs::remove_dir_all(&dir);
}

/// TECH 74.14: a headless daemon has no layout (only the desktop app writes one), so the phone gets one workspace named
/// after the host, in ~/gembala: made 0700 when an agent first starts there, refused when the path is a symlink or a
/// file, used as it is when the folder is already there. Panes under the Mac's workspace ids group under it; the
/// layout is never written; with a layout of its own the daemon offers only that.
#[test]
fn fr123_headless_default_workspace() {
    use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
    let dir = std::env::temp_dir().join(format!("gbl-{}-hlws", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let _daemon = Headless(dir.clone());
    std::fs::DirBuilder::new().mode(0o700).recursive(true).create(dir.join("cfg")).unwrap();
    let home = dir.join("home");
    std::fs::DirBuilder::new().mode(0o700).create(&home).unwrap();
    // `start` offers only agents that agents.detect finds on PATH, and CI has no codex: a stand-in that is only looked
    // up, never run (the profile runs run.sh)
    let bin = dir.join("bin");
    std::fs::DirBuilder::new().mode(0o700).create(&bin).unwrap();
    std::fs::write(bin.join("codex"), "#!/bin/sh\necho codex-cli 0.0.0\n").unwrap();
    std::fs::set_permissions(bin.join("codex"), std::fs::Permissions::from_mode(0o755)).unwrap();
    let path = PathBuf::from(format!("{}:{}", bin.display(), std::env::var("PATH").unwrap_or_default()));
    let a = "00000000000000a1";
    assert_eq!(pair_cli(&dir, 1, a)["status"], "paired");
    // the agent writes where it started
    let run = dir.join("run.sh");
    std::fs::write(&run, format!("#!/bin/sh\npwd -P >> '{}'\nsleep 60\n", dir.join("cwd").display())).unwrap();
    std::fs::set_permissions(&run, std::fs::Permissions::from_mode(0o755)).unwrap();
    std::fs::write(dir.join("cfg/config.toml"), format!("[[profile]]\nid = \"codex\"\ncommand = {}\n", json!(run.to_string_lossy()))).unwrap();
    std::fs::write(dir.join("cfg/panes.json"), json!({"panes": [
        {"key": "00000000000000c1", "name": "codex-1", "agent": "codex", "workspace": "mac-ws-9", "session": "s-1", "status": "idle", "policy": "auto", "born": {"profile": "codex"}},
    ]}).to_string()).unwrap();
    let ts = fake_tailscale("hlws");
    let mut x = Bridge::open_env(&dir, &[("GEMBALA_TAILSCALE", &ts), ("HOME", &home), ("PATH", &path)]);
    assert!(x.hello(1, a).get("result").is_some());
    let until = |x: &mut Bridge, what: &str, ok: &dyn Fn(&Value) -> bool| -> Value {
        let t0 = Instant::now();
        loop {
            let v = x.call("mobile.status", json!({}))["result"].clone();
            if ok(&v) {
                return v;
            }
            assert!(t0.elapsed() < Duration::from_secs(20), "{what}: {v}");
            std::thread::sleep(Duration::from_millis(100));
        }
    };
    x.call("mobile.on", json!({"on": true}));
    until(&mut x, "door", &|v| v["open"] == true && v["busy"] == false);
    x.call("mobile.invite", json!({}));
    let inv = gembala_link::Invite::parse(until(&mut x, "invite", &|v| !v["invite"].is_null())["invite"]["url"].as_str().unwrap()).unwrap();
    let (private, _) = gembala_link::keypair().unwrap();
    let mut p = Phone::dial(&inv, &private);
    p.send(json!({"method": "pair", "params": {"code": inv.code, "name": "Pixel uji"}}));
    p.event("words", |_| true);
    p.send(json!({"method": "confirm"}));
    until(&mut x, "phone confirm", &|v| v["pending"]["phone"] == true);
    x.call("mobile.approve", json!({"words": p.l.words}));
    p.event("paired", |v| v["ok"] == true);
    let mut p = Phone::hello(&inv, &private);

    // one workspace named after the host; the pane made under a Mac workspace id groups under it
    let state = p.event("state", |_| true);
    let host = state["machine"].as_str().unwrap().to_string();
    assert_eq!(state["names"]["headless"], json!(host), "{state}");
    let rows = state["panes"].as_array().unwrap();
    assert!(!rows.is_empty() && rows.iter().all(|r| r["ws"] == "headless"), "{state}");
    assert_eq!(p.call("options", json!({}))["result"]["workspaces"], json!([{"id": "headless", "name": host, "color": null, "root": "~/gembala", "default": true}]));
    // the phone still names no folder
    assert_eq!(p.call("start", json!({"ws": "headless", "agent": "codex", "text": "halo", "cwd": "/"}))["error"], "not_allowed");

    // a symlink there is refused and not followed; so is a file
    let g = home.join("gembala");
    let away = dir.join("away");
    std::os::unix::fs::symlink(&away, &g).unwrap();
    assert_eq!(p.call("start", json!({"ws": "headless", "agent": "codex", "text": "halo"}))["error"], "ws_folder");
    assert!(!away.exists(), "the symlink was followed");
    std::fs::remove_file(&g).unwrap();
    std::fs::write(&g, "x").unwrap();
    assert_eq!(p.call("start", json!({"ws": "headless", "agent": "codex", "text": "halo"}))["error"], "ws_folder");
    std::fs::remove_file(&g).unwrap();

    // a folder already there keeps its mode and contents
    std::fs::DirBuilder::new().mode(0o755).create(&g).unwrap();
    std::fs::write(g.join("punya-user.txt"), "isi").unwrap();
    let r = p.call("start", json!({"ws": "headless", "agent": "codex", "text": "halo"}));
    assert!(r["result"]["pane"].as_u64().is_some(), "{r}");
    assert_eq!(std::fs::metadata(&g).unwrap().permissions().mode() & 0o777, 0o755);
    assert_eq!(std::fs::read_to_string(g.join("punya-user.txt")).unwrap(), "isi");
    let started = |n: usize| {
        let t0 = Instant::now();
        while std::fs::read_to_string(dir.join("cwd")).unwrap_or_default().lines().count() < n {
            assert!(t0.elapsed() < Duration::from_secs(10), "agents started in {:?}", std::fs::read_to_string(dir.join("cwd")));
            std::thread::sleep(Duration::from_millis(100));
        }
        std::fs::read_to_string(dir.join("cwd")).unwrap()
    };
    let want = std::fs::canonicalize(&g).unwrap().to_string_lossy().into_owned();
    assert_eq!(started(1).lines().last(), Some(want.as_str()));

    // none there: made 0700 on the first start, and the agent runs in it
    std::fs::remove_dir_all(&g).unwrap();
    let r = p.call("start", json!({"ws": "headless", "agent": "codex", "text": "halo"}));
    let id = r["result"]["pane"].as_u64().unwrap_or_else(|| panic!("{r}"));
    assert_eq!(std::fs::metadata(&g).unwrap().permissions().mode() & 0o777, 0o700);
    assert_eq!(started(2).lines().last(), Some(want.as_str()));
    p.event("state", |v| v["panes"].as_array().is_some_and(|l| l.iter().any(|r| r["id"] == id && r["ws"] == "headless")));
    assert!(!dir.join("cfg/layout.json").exists(), "the layout was written");

    // a layout of its own: only that is offered
    std::fs::write(dir.join("cfg/layout.json"), json!({"workspaces": [{"id": "w1", "name": "proyek", "root": home.join("kerja"), "tabs": []}]}).to_string()).unwrap();
    // TECH 79.14: the folder is shown with the home folder as `~`, so the user name on that machine stays there
    assert_eq!(p.call("options", json!({}))["result"]["workspaces"], json!([{"id": "w1", "name": "proyek", "color": null, "root": "~/kerja", "default": false}]));
    assert_eq!(p.call("start", json!({"ws": "headless", "agent": "codex", "text": "halo"}))["error"], "no_such_ws");
    let _ = x.call("daemon.stop", json!({}));
    let _ = std::fs::remove_dir_all(&dir);
}

/// FR-124 (4), pen 146: Settings > Tailscale asks with `ping` and gets path + latency per online device from
/// `tailscale ping`; a device that never answers costs at most the 3 s deadline, one that is off is not pinged, and
/// without `ping` (the add-a-machine list, the Mobile page) nothing is pinged at all.
#[test]
fn fr124_tailscale_check_pings_only_when_asked() {
    use std::os::unix::fs::PermissionsExt;
    let dir = std::env::temp_dir().join(format!("gbl-{}-ping-ts", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (bin, log) = (dir.join("tailscale"), dir.join("pinged"));
    let _ = std::fs::remove_file(&log);
    let peer = |n: &str, ip: &str, on: bool| format!(r#""{n}":{{"DNSName":"{n}.x.ts.net.","OS":"linux","Online":{on},"TailscaleIPs":["{ip}"]}}"#);
    let status = format!(r#"{{"BackendState":"Running","Self":{{"DNSName":"mac.x.ts.net.","TailscaleIPs":["100.64.0.1"]}},"Peer":{{{},{},{},{}}}}}"#,
        peer("devbox", "100.64.0.2", true), peer("vps", "100.64.0.3", true), peer("hang", "100.64.0.4", true), peer("nas", "100.64.0.5", false));
    std::fs::write(&bin, format!(r#"#!/bin/sh
[ "$TAILSCALE_BE_CLI" = 1 ] || {{ echo 'not a CLI'; exit 0; }}
case "$1" in
status) echo '{status}' ;;
ping) eval "ip=\${{$#}}"; echo "$ip" >> '{log}'
  case "$ip" in
  100.64.0.2) echo "pong from devbox ($ip) via 1.2.3.4:41641 in 18ms" ;;
  100.64.0.3) echo "pong from vps ($ip) via DERP(sin) in 121.6ms"; echo "direct connection not established"; exit 1 ;;
  *) exec sleep 30 ;;
  esac ;;
*) echo '{{}}' ;;
esac
"#, log = log.display())).unwrap();
    std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).unwrap();
    let d = start_env("tsping", 3600, &[("GEMBALA_TAILSCALE", &bin)]);
    let mut ui = Cli::ui(&d);
    // short reads: the windows below are timed, a 10 s read would overrun them
    ui.w.set_read_timeout(Some(Duration::from_millis(200))).unwrap();
    // every `tailscale.changed` within `secs`, with when it came
    let changed = |ui: &mut Cli, params: Value, secs: u64| {
        ui.events.clear();
        ui.call("tailscale.check", params);
        let t0 = Instant::now();
        let mut got = vec![];
        while t0.elapsed() < Duration::from_secs(secs) {
            for v in ui.events.drain(..) {
                if v["event"] == "tailscale.changed" { got.push((v["params"].clone(), t0.elapsed())); }
            }
            let v = ui.recv();
            if !v.is_null() { ui.events.push(v); }
        }
        got
    };
    let by = |v: &Value, n: &str| v["peers"].as_array().unwrap().iter().find(|p| p["name"] == n).unwrap().clone();

    let got = changed(&mut ui, json!({}), 2);
    assert_eq!(got.len(), 1, "{got:?}");
    assert!(by(&got[0].0, "devbox")["ms"].is_null() && !log.exists(), "pinged without being asked: {got:?}");

    // the status first, at once; the latency as a second event, bounded by the silent device
    let got = changed(&mut ui, json!({"ping": true}), 6);
    assert_eq!(got.len(), 2, "{got:?}");
    assert!(got[0].1 < Duration::from_secs(2) && by(&got[0].0, "devbox")["ms"].is_null(), "{got:?}");
    let (v, took) = &got[1];
    assert_eq!((by(v, "devbox")["path"].as_str(), by(v, "devbox")["ms"].as_u64()), (Some("direct"), Some(18)), "{v}");
    assert_eq!((by(v, "vps")["path"].as_str(), by(v, "vps")["ms"].as_u64()), (Some("relay"), Some(122)), "{v}");
    assert!(by(v, "hang")["ms"].is_null() && by(v, "nas")["ms"].is_null(), "{v}");
    assert!(*took < Duration::from_secs(5), "a silent device held the page for {took:?}");
    let pinged = std::fs::read_to_string(&log).unwrap();
    assert!(!pinged.contains("100.64.0.5"), "an offline device was pinged: {pinged}");

    // a newer check while the pings run: the old latency never lands on top of the newer status
    ui.call("tailscale.check", json!({"ping": true}));
    let got = changed(&mut ui, json!({}), 5);
    assert!(got.iter().all(|(v, _)| by(v, "devbox")["ms"].is_null()), "an old ping covered a newer status: {got:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

fn pair_phone(ui: &mut Cli, private: &[u8]) -> (gembala_link::Invite, Phone) {
    ui.call("mobile.invite", json!({}));
    let v = mobile_until(ui, "invite", |v| !v["invite"].is_null());
    let inv = gembala_link::Invite::parse(v["invite"]["url"].as_str().unwrap()).unwrap();
    let mut p = Phone::dial(&inv, private);
    p.send(json!({"method": "pair", "params": {"code": inv.code, "name": "Pixel uji"}}));
    p.event("words", |_| true);
    (inv, p)
}

/// FR-123, SEC-45, criterion 23: a phone gets in only after both sides said the words match, does only what the list
/// allows, and is out the moment it is revoked. Being on the tailnet or on this machine gets nobody in.
#[test]
fn fr123_phone_pairs_answers_and_is_revoked() {
    use std::os::unix::fs::PermissionsExt;
    let ts = fake_tailscale("mobile");
    let d = start_env("mobile", 3600, &[("GEMBALA_TAILSCALE", &ts)]);
    let dlg = format!("{}/tests/dialogs/codex-0.167.0-net-y.txt", env!("CARGO_MANIFEST_DIR"));
    let run = d.dir.join("run.sh");
    std::fs::write(&run, format!("#!/bin/sh\ncat '{dlg}'; sleep 60\n")).unwrap();
    std::fs::set_permissions(&run, std::fs::Permissions::from_mode(0o755)).unwrap();
    let mut ui = Cli::ui(&d);
    profiles(&d, &mut ui, &format!("[[profile]]\nid = \"codex\"\ncommand = {}\n", json!(run.to_string_lossy())), "run.sh");
    let agent = ui.call("pane.create", json!({"profile": "codex", "rows": 45, "cols": 140}))["result"]["pane"].as_u64().unwrap();
    let shell = ui.call("pane.create", json!({}))["result"]["pane"].as_u64().unwrap();
    wait_blocked(&mut ui, agent, "dialog izin Codex");

    // off by default; no invitation without the door
    assert_eq!(ui.call("mobile.status", json!({}))["result"]["open"], false);
    assert_eq!(ui.call("mobile.invite", json!({}))["error"]["code"], "mobile_off");
    ui.call("mobile.on", json!({"on": true}));
    mobile_until(&mut ui, "door", |v| v["open"] == true && v["busy"] == false);

    let (private, public) = gembala_link::keypair().unwrap();
    let (inv, mut p) = pair_phone(&mut ui, &private);
    let st = mobile_until(&mut ui, "pending", |v| !v["pending"].is_null());
    assert_eq!(st["pending"]["words"], json!(p.l.words), "both screens show the same words");
    assert!(st["invite"].is_null(), "the code is used up");
    // one side alone is not enough
    p.send(json!({"method": "confirm"}));
    mobile_until(&mut ui, "phone confirm", |v| v["pending"]["phone"] == true && v["phones"] == json!([]));
    assert_eq!(ui.call("mobile.approve", json!({"words": ["a", "b", "c", "d"]}))["error"]["code"], "mobile_gone");
    assert_eq!(ui.call("mobile.approve", json!({"words": p.l.words}))["result"]["phones"][0]["name"], "Pixel uji");
    p.event("paired", |v| v["ok"] == true);

    // TECH 79.7: one scan for every machine. The app reads the phone's public key here, asks a machine for its card,
    // registers the key there, and the cards reach the phone through the machine it is paired with.
    let pk = gembala_link::encode(&public);
    assert_eq!(ui.call("mobile.status", json!({}))["result"]["phones"][0]["key"], json!(pk));
    let asked = ui.call("mobile.card", json!({}));
    assert!(asked["error"].is_null(), "{asked}");
    let card = loop {
        let v = ui.recv();
        assert!(!v.is_null(), "no card came");
        if v["event"] == "mobile.card" {
            break v["params"].clone();
        }
    };
    assert_eq!(card, json!({"host": inv.host, "port": inv.port, "key": gembala_link::encode(&inv.key), "name": inv.name}), "a card is the invitation without its code");
    let (_, other) = gembala_link::keypair().unwrap();
    let other = gembala_link::encode(&other);
    assert_eq!(ui.call("mobile.enroll", json!({"name": "HP kedua", "key": "??"}))["error"]["code"], "bad_params");
    let two = ui.call("mobile.enroll", json!({"name": "HP kedua\n", "key": other}))["result"]["phones"].clone();
    assert_eq!((two.as_array().unwrap().len(), &two[1]["name"], &two[1]["key"]), (2, &json!("HP kedua"), &json!(other)));
    assert_eq!(ui.call("mobile.enroll", json!({"name": "lagi", "key": other}))["result"]["phones"].as_array().unwrap().len(), 2, "the same key is not listed twice");
    assert_eq!(ui.call("mobile.enroll", json!({"name": "Pixel uji", "key": pk}))["result"]["phones"].as_array().unwrap().len(), 2);
    let gone = two[1]["id"].as_str().unwrap().to_string();
    let mut online = Phone::hello(&inv, &private);
    online.event("state", |_| true);
    let me = two[0]["id"].as_str().unwrap();
    // a long machine name (a CI runner's) reaches the phone whole, up to the invitation's 64
    let long = json!({"host": "100.64.0.8", "port": 47602, "key": pk, "name": "m".repeat(70)});
    let mut cut = long.clone();
    cut["name"] = json!("m".repeat(64));
    let cards = json!([card, long, {"host": "x", "port": 0, "key": pk, "name": "port salah"}, {"host": "100.64.0.9", "port": 47601, "key": "??", "name": "kunci salah"}]);
    assert_eq!(ui.call("mobile.machines", json!({"phone": gone, "cards": cards}))["result"]["sent"], 0, "a phone that is not connected gets nothing");
    assert_eq!(ui.call("mobile.machines", json!({"phone": me, "cards": cards}))["result"]["sent"], 1);
    assert_eq!(online.event("machines", |_| true)["cards"], json!([card, cut]), "cards that can't be dialled are dropped here");
    // a phone can't ask for any of it
    for m in ["mobile.card", "mobile.enroll", "mobile.machines"] {
        assert_eq!(online.call(m, json!({"key": other, "name": "x", "phone": me, "cards": []}))["error"], "not_allowed", "{m}");
    }
    drop(online);
    ui.call("mobile.remove", json!({"id": gone}));

    // TECH 79.4: a paired phone that speaks another version is told which one this machine speaks
    let mut newer = Phone::dial(&inv, &private);
    newer.send(json!({"method": "hello", "params": {"proto": 99, "lang": "id"}}));
    assert_eq!(newer.recv(), json!({"error": "version_mismatch", "proto": 1}));

    // a tailnet device with its own key, and the used code again: refused
    let (stranger, _) = gembala_link::keypair().unwrap();
    assert_eq!(Phone::hello(&inv, &stranger).recv()["error"], "not_paired");
    let mut again = Phone::dial(&inv, &stranger);
    again.send(json!({"method": "pair", "params": {"code": inv.code, "name": "x"}}));
    assert_eq!(again.recv()["error"], "bad_code");

    let mut p = Phone::hello(&inv, &private);
    let state = p.event("state", |_| true);
    let row = state["panes"].as_array().unwrap().iter().find(|r| r["id"] == agent).unwrap().clone();
    assert_eq!((row["status"].as_str(), row["dialog"]["options"].as_array().map(Vec::len)), (Some("blocked"), Some(3)), "{row}");
    p.call("watch", json!({"pane": agent}));
    p.event("screen", |v| v["text"].as_str().is_some_and(|t| t.contains("Would you like to")));

    // the fixed list: UI methods, a shell pane, and typing into a permission dialog are all refused
    for m in ["pane.write", "pane.create", "git.commit", "config.set", "mobile.on", "mobile.invite", "pane.kill"] {
        assert_eq!(p.call(m, json!({"pane": agent}))["error"], "not_allowed", "{m}");
    }
    assert_eq!(p.call("send", json!({"pane": shell, "text": "id"}))["error"], "shell");
    assert_eq!(p.call("key", json!({"pane": shell, "key": "enter"}))["error"], "shell");
    assert_eq!(p.call("send", json!({"pane": agent, "text": "ya"}))["error"], "blocked");
    assert_eq!(p.call("key", json!({"pane": agent, "key": "enter"}))["error"], "blocked");
    // view only until the user allows answers; the generation the phone saw must still be the one on screen
    let seq = row["dialog"]["seq"].as_u64().or(row["seq"].as_u64()).unwrap();
    ui.call("mobile.write", json!({"on": false}));
    assert_eq!(p.call("answer", json!({"pane": agent, "key": "1", "seq": seq}))["error"], "view_only");
    ui.call("mobile.write", json!({"on": true}));
    assert_eq!(p.call("answer", json!({"pane": agent, "key": "1", "seq": seq + 9}))["result"]["reason"], "changed");
    assert_eq!(p.call("answer", json!({"pane": agent, "key": "1", "seq": seq}))["result"]["sent"], true);

    // TECH 74.14: a desktop daemon without a layout offers nothing to start in; the default workspace is headless only
    assert_eq!(p.call("options", json!({}))["result"]["workspaces"], json!([]));
    assert_eq!(p.call("start", json!({"ws": "headless", "agent": "codex", "text": "halo"}))["error"], "no_such_ws");
    // FR-123 (8): a new agent only in a known workspace, with this machine's own folder and permission mode
    std::fs::write(d.dir.join("cfg/layout.json"), json!({"workspaces": [{"id": "w1", "name": "gembala", "root": d.dir, "tabs": []}]}).to_string()).unwrap();
    assert_eq!(p.call("options", json!({}))["result"]["workspaces"][0]["name"], "gembala");
    for extra in ["cwd", "cmd", "args", "env", "permission", "account"] {
        assert_eq!(p.call("start", json!({"ws": "w1", "agent": "codex", "text": "halo", extra: "x"}))["error"], "not_allowed", "{extra}");
    }
    assert_eq!(p.call("start", json!({"ws": "lain", "agent": "codex", "text": "halo"}))["error"], "no_such_ws");
    assert_eq!(p.call("start", json!({"ws": "w1", "agent": "sh", "text": "halo"}))["error"], "no_such_profile");
    ui.call("mobile.write", json!({"on": false}));
    assert_eq!(p.call("start", json!({"ws": "w1", "agent": "codex", "text": "halo"}))["error"], "view_only");
    // reading the machine's load is not a write: a view-only phone gets it too
    let s = p.call("stats", json!({}))["result"].clone();
    assert!(s["ram"]["total"].as_u64().unwrap_or(0) > 0 && s["panes"].is_array() && s["uptime"].as_u64().unwrap_or(0) > 0, "{s}");

    // revoked: the open connection ends now and the key is worth nothing
    let id = ui.call("mobile.status", json!({}))["result"]["phones"][0]["id"].clone();
    ui.call("mobile.remove", json!({"id": id}));
    let t0 = Instant::now();
    while !p.recv().is_null() {
        assert!(t0.elapsed() < Duration::from_secs(5), "still connected after revoke");
    }
    assert_eq!(Phone::hello(&inv, &private).recv()["error"], "not_paired");

    // a phone written into the file from outside (an agent) closes the door instead of getting in
    let f = d.dir.join("cfg/mobile.json");
    assert_eq!(std::fs::metadata(&f).unwrap().permissions().mode() & 0o777, 0o600);
    let mut v: Value = serde_json::from_str(&std::fs::read_to_string(&f).unwrap()).unwrap();
    assert!(!v.to_string().contains(&inv.code), "the code never reaches a file");
    v["phones"] = json!([{"id": "x", "name": "x", "key": gembala_link::encode(&public)}]);
    std::fs::write(&f, v.to_string()).unwrap();
    let st = ui.call("mobile.status", json!({}))["result"].clone();
    assert_eq!((&st["open"], &st["error"]), (&json!(false), &json!("mobile_changed")));

    // off takes our Tailscale entry away
    let serve = ts.with_file_name("serve.json");
    assert!(serve.exists());
    ui.call("mobile.on", json!({"on": false}));
    mobile_until(&mut ui, "off", |v| v["busy"] == false && v["on"] == false);
    assert!(!serve.exists());
    let _ = std::fs::remove_dir_all(ts.parent().unwrap());
}

/// TECH 85.1, 85.3: silent strangers don't keep a registered phone out, and the oldest of them makes room; four agents
/// opened from phones is the most on a desktop machine, those opened at the machine itself don't count.
#[test]
fn tech85_phone_places_and_agents_are_limited() {
    use std::io::Read;
    use std::os::unix::fs::PermissionsExt;
    let ts = fake_tailscale("batas");
    // `start` offers only agents found on PATH, and CI has no codex: a stand-in that is looked up, never run
    let bin = ts.with_file_name("bin");
    std::fs::create_dir_all(&bin).unwrap();
    std::fs::write(bin.join("codex"), "#!/bin/sh\necho codex-cli 0.0.0\n").unwrap();
    std::fs::set_permissions(bin.join("codex"), std::fs::Permissions::from_mode(0o755)).unwrap();
    let path = PathBuf::from(format!("{}:{}", bin.display(), std::env::var("PATH").unwrap_or_default()));
    let d = start_env("batas", 3600, &[("GEMBALA_TAILSCALE", &ts), ("PATH", &path)]);
    let run = d.dir.join("run.sh");
    std::fs::write(&run, "#!/bin/sh\nsleep 60\n").unwrap();
    std::fs::set_permissions(&run, std::fs::Permissions::from_mode(0o755)).unwrap();
    let mut ui = Cli::ui(&d);
    profiles(&d, &mut ui, &format!("[[profile]]\nid = \"codex\"\ncommand = {}\n", json!(run.to_string_lossy())), "run.sh");
    std::fs::write(d.dir.join("cfg/layout.json"), json!({"workspaces": [{"id": "w1", "name": "gembala", "root": d.dir, "tabs": []}]}).to_string()).unwrap();
    ui.call("mobile.on", json!({"on": true}));
    mobile_until(&mut ui, "door", |v| v["open"] == true && v["busy"] == false);
    let (private, _) = gembala_link::keypair().unwrap();
    let (inv, mut p) = pair_phone(&mut ui, &private);
    p.send(json!({"method": "confirm"}));
    mobile_until(&mut ui, "phone confirm", |v| v["pending"]["phone"] == true);
    ui.call("mobile.approve", json!({"words": p.l.words}));
    p.event("paired", |v| v["ok"] == true);

    let mut p = Phone::hello(&inv, &private);
    p.event("state", |_| true);
    let guest = || std::net::TcpStream::connect((inv.host.as_str(), inv.port)).unwrap();
    let hung_up = |s: &mut std::net::TcpStream, wait: u64| {
        s.set_read_timeout(Some(Duration::from_millis(wait))).unwrap();
        !matches!(s.read(&mut [0u8; 1]), Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut))
    };
    let t0 = Instant::now();
    let mut first = guest();
    let _more: Vec<_> = (0..16).map(|_| guest()).collect();
    assert!(hung_up(&mut first, 2000) && t0.elapsed() < Duration::from_millis(2500), "the oldest stranger makes room before its time is up");
    assert_eq!(p.call("ping", json!({}))["result"], json!({}), "the phone that is in stays in");
    let mut again = Phone::hello(&inv, &private);
    again.event("state", |_| true);
    let mut quiet = guest();
    assert!(hung_up(&mut quiet, 6000), "a silent stranger is out after the handshake time");

    let pane = ui.call("pane.create", json!({"profile": "codex"}))["result"]["pane"].clone();
    let go = json!({"ws": "w1", "agent": "codex", "text": "halo"});

    // TECH 85.5: one phone only looks while another may act; the switch for all phones stays above both
    let (other, public) = gembala_link::keypair().unwrap();
    let all = ui.call("mobile.enroll", json!({"name": "HP kedua", "key": gembala_link::encode(&public)}))["result"]["phones"].clone();
    let me = all[0]["id"].clone();
    let mut q = Phone::hello(&inv, &other);
    q.event("state", |v| v["write"] == true);
    assert_eq!(ui.call("mobile.write", json!({"phone": "x", "on": false}))["error"]["code"], "mobile_gone");
    let r = ui.call("mobile.write", json!({"phone": me, "on": false}))["result"].clone();
    assert_eq!((&r["write"], &r["phones"][0]["write"], &r["phones"][1]["write"]), (&json!(true), &json!(false), &json!(true)));
    p.event("state", |v| v["write"] == false);
    for (m, v) in [("start", go.clone()), ("send", json!({"pane": pane, "text": "halo"})), ("answer", json!({"pane": pane, "key": "1", "seq": 0}))] {
        assert_eq!(p.call(m, v.clone())["error"], "view_only", "{m}");
        assert_ne!(q.call(m, if m == "start" { json!({}) } else { v })["error"], "view_only", "{m}");
    }
    ui.call("mobile.write", json!({"phone": me, "on": true}));
    ui.call("mobile.write", json!({"on": false}));
    assert_eq!((&p.call("start", go.clone())["error"], &q.call("start", go.clone())["error"]), (&json!("view_only"), &json!("view_only")));
    ui.call("mobile.write", json!({"on": true}));
    let opened: Vec<u64> = (0..4).map(|_| {
        let r = p.call("start", go.clone());
        r["result"]["pane"].as_u64().unwrap_or_else(|| panic!("{r}"))
    }).collect();
    let r = p.call("start", go.clone());
    assert_eq!((&r["error"], &r["detail"]), (&json!("phone_limit"), &json!({"limit": 4})));
    assert_eq!(ui.call("mobile.status", json!({}))["result"]["started"], json!({"n": 4, "max": 4}));
    ui.call("pane.close", json!({"pane": opened[0]}));
    mobile_until(&mut ui, "the count goes down", |v| v["started"]["n"] == 3);
    let t0 = Instant::now();
    while p.call("start", go.clone())["result"]["pane"].is_null() {
        assert!(t0.elapsed() < Duration::from_secs(10), "a closed one makes room");
        std::thread::sleep(Duration::from_millis(100));
    }
    assert_eq!(p.call("start", go)["error"], "phone_limit");
    let _ = std::fs::remove_dir_all(ts.parent().unwrap());
}

/// TECH 87.3: a photo comes in parts, is a JPEG of at most 2 MB, belongs to the phone that sent it, and leaves no file
/// behind when it is refused, cut off or its phone is taken off. TECH 87.4: the computer's own prompts join the chat.
#[test]
fn tech87_phone_sends_photos() {
    use std::os::unix::fs::PermissionsExt;
    let ts = fake_tailscale("foto");
    let d = start_env("foto", 3600, &[("GEMBALA_TAILSCALE", &ts)]);
    let dlg = format!("{}/tests/dialogs/codex-0.167.0-net-y.txt", env!("CARGO_MANIFEST_DIR"));
    let (run, heard) = (d.dir.join("run.sh"), d.dir.join("heard"));
    std::fs::write(&run, format!("#!/bin/sh\nif [ -e '{d}/asks' ]; then stty raw -echo; dd bs=1 count=1 of=/dev/null 2>/dev/null; cat '{dlg}'; exec cat > '{d}/late'; fi\nexec cat > '{h}'\n", d = d.dir.display(), h = heard.display(), dlg = dlg)).unwrap();
    std::fs::set_permissions(&run, std::fs::Permissions::from_mode(0o755)).unwrap();
    let mut ui = Cli::ui(&d);
    profiles(&d, &mut ui, &format!("[[profile]]\nid = \"codex\"\ncommand = {}\n", json!(run.to_string_lossy())), "run.sh");
    let pane = ui.call("pane.create", json!({"profile": "codex"}))["result"]["pane"].clone();
    let shell = ui.call("pane.create", json!({}))["result"]["pane"].clone();
    ui.call("mobile.on", json!({"on": true}));
    mobile_until(&mut ui, "door", |v| v["open"] == true && v["busy"] == false);
    let (private, _) = gembala_link::keypair().unwrap();
    let (inv, mut p) = pair_phone(&mut ui, &private);
    p.send(json!({"method": "confirm"}));
    mobile_until(&mut ui, "phone confirm", |v| v["pending"]["phone"] == true);
    ui.call("mobile.approve", json!({"words": p.l.words}));
    p.event("paired", |v| v["ok"] == true);
    let (other, public) = gembala_link::keypair().unwrap();
    let all = ui.call("mobile.enroll", json!({"name": "HP kedua", "key": gembala_link::encode(&public)}))["result"]["phones"].clone();
    let mut p = Phone::hello(&inv, &private);
    let mut q = Phone::hello(&inv, &other);
    p.event("state", |_| true);
    q.event("state", |_| true);

    let dir = d.dir.join("paste");
    let files = || std::fs::read_dir(&dir).map(|l| l.flatten().map(|e| e.path()).collect::<Vec<_>>()).unwrap_or_default();
    let gone = |what: &str| {
        let t0 = Instant::now();
        while !files().is_empty() {
            assert!(t0.elapsed() < Duration::from_secs(5), "{what}: {:?}", files());
            std::thread::sleep(Duration::from_millis(50));
        }
    };
    let jpeg = |n: usize| { let mut v = vec![0xff, 0xd8, 0xff, 0xe0]; v.resize(n, 7); v };
    let part = |id: u64, n: u64, last: bool, b: &[u8]| json!({"id": id, "part": n, "last": last, "data": B64.encode(b)});
    let whole = |p: &mut Phone, id: u64, b: &[u8]| {
        let n = b.chunks(20 * 1024).count();
        b.chunks(20 * 1024).enumerate().map(|(i, c)| p.call("photo", part(id, i as u64, i + 1 == n, c))).find(|r| !r["error"].is_null()).unwrap_or_default()
    };

    // refused, and nothing stays: not a JPEG, a part out of order, too big, a phone that only looks
    assert_eq!(p.call("photo", part(1, 0, true, b"\x89PNG\r\n"))["error"], "photo_type");
    assert_eq!(p.call("photo", part(1, 1, true, &jpeg(9)))["error"], "photo_gone");
    assert_eq!(p.call("photo", part(1, 0, false, &jpeg(900)))["result"], json!({}));
    assert_eq!(files().len(), 1);
    assert_eq!(std::fs::metadata(&files()[0]).unwrap().permissions().mode() & 0o777, 0o600);
    assert_eq!(p.call("photo", part(1, 2, true, b"x"))["error"], "photo_gone");
    gone("out of order");
    assert_eq!(whole(&mut p, 1, &jpeg((2 << 20) + 1))["error"], "photo_big");
    gone("too big");
    ui.call("mobile.write", json!({"phone": all[1]["id"], "on": false}));
    assert_eq!(q.call("photo", part(1, 0, true, &jpeg(9)))["error"], "view_only");
    ui.call("mobile.write", json!({"phone": all[1]["id"], "on": true}));
    gone("view only");

    // used by its own phone only, in a message of at most four, to an agent pane only
    let one = jpeg(50_000);
    assert_eq!(whole(&mut p, 1, &one), Value::Null);
    assert_eq!(q.call("send", json!({"pane": pane, "text": "x", "photos": [1]}))["error"], "photo_gone");
    assert_eq!(p.call("send", json!({"pane": pane, "text": "x", "photos": [1, 2, 3, 4, 5]}))["error"], "photo_many");
    assert_eq!(std::fs::read(&files()[0]).unwrap(), one);
    assert_eq!(p.call("send", json!({"pane": shell, "text": "x", "photos": [1]}))["error"], "shell");
    gone("refused message");
    for i in 1..=5 {
        assert_eq!(whole(&mut p, i, &one), Value::Null);
    }
    assert_eq!(files().len(), 4, "photos never used make room");
    assert_eq!(p.call("send", json!({"pane": pane, "text": "lihat", "photos": [4, 5]}))["result"], json!({}));
    let t0 = Instant::now();
    let said = loop {
        let t = std::fs::read_to_string(&heard).unwrap_or_default();
        if t.contains('\n') { break t }
        assert!(t0.elapsed() < Duration::from_secs(5), "{t:?}");
        std::thread::sleep(Duration::from_millis(50));
    };
    let paths: Vec<PathBuf> = files().into_iter().filter(|f| said.contains(&*f.to_string_lossy())).collect();
    assert_eq!((said.contains("lihat "), paths.len()), (true, 2), "{said:?}");
    let row = p.call("chat", json!({"pane": pane}))["result"][0].clone();
    assert_eq!((&row["text"], &row["photos"], row["from"].is_null()), (&json!("lihat"), &json!(2), true), "{row}");

    // a permission dialog comes up while the agent takes in the file: no Enter for it, and the phone is told so
    std::fs::write(d.dir.join("asks"), "").unwrap();
    let asks = ui.call("pane.create", json!({"profile": "codex", "rows": 45, "cols": 140}))["result"]["pane"].clone();
    std::thread::sleep(Duration::from_millis(500));
    let before = files();
    assert_eq!(whole(&mut p, 9, &one), Value::Null);
    assert_eq!(p.call("send", json!({"pane": asks, "text": "", "photos": [9]}))["result"], json!({"waiting": true}));
    assert!(!std::fs::read(d.dir.join("late")).unwrap_or_default().contains(&b'\r'), "no Enter into the dialog");
    let used = files().into_iter().find(|f| !before.contains(f)).unwrap();
    std::fs::remove_file(used).unwrap();

    // cut off mid-way, then the phone taken off: only the two a message used are left
    let mut r = Phone::hello(&inv, &other);
    r.event("state", |_| true);
    r.call("photo", part(7, 0, false, &jpeg(900)));
    assert_eq!(files().len(), 5);
    drop(r);
    let left = |n: usize, what: &str| {
        let t0 = Instant::now();
        while files().len() != n {
            assert!(t0.elapsed() < Duration::from_secs(5), "{what}: {}", files().len());
            std::thread::sleep(Duration::from_millis(50));
        }
    };
    left(4, "hung up");
    p.call("photo", part(8, 0, false, &jpeg(900)));
    assert_eq!(files().len(), 5);
    // a new line in the chat is news to the phone, also when the pane's status stays what it was
    let said = |v: &Value| v["panes"].as_array().into_iter().flatten().find(|r| r["id"] == pane).and_then(|r| r["said"].as_u64()).unwrap_or(0);
    assert!(p.call("send", json!({"pane": pane, "text": "masih di situ?"}))["error"].is_null());
    let first = said(&p.event("state", |v| said(v) > 0));
    assert!(p.call("send", json!({"pane": pane, "text": "halo?"}))["error"].is_null());
    p.event("state", |v| said(v) > first);
    ui.call("mobile.remove", json!({"id": all[0]["id"]}));
    left(2, "taken off");
    assert!(paths.iter().all(|f| f.exists()));
    let _ = std::fs::remove_dir_all(ts.parent().unwrap());
}

/// SEC-45 (3): a script in a pane can't open the door, invite, or approve through the pane channel
#[test]
fn fr123_pane_channel_has_no_mobile_methods() {
    let d = start("mobile-pane");
    let mut ui = Cli::ui(&d);
    let script = r#"(printf '%s\n' '{"id":1,"method":"hello","params":{"proto":1}}' '{"id":2,"method":"mobile.on","params":{"on":true}}' '{"id":3,"method":"mobile.invite","params":{}}' '{"id":4,"method":"mobile.approve","params":{"words":[]}}' '{"id":5,"method":"tailscale.check","params":{}}'; sleep 1) | nc -U "$GEMBALA_SOCKET"; echo SELESAI-K23"#;
    let pane = ui.call("pane.create", json!({"cmd": script, "rows": 40, "cols": 200}))["result"]["pane"].as_u64().unwrap();
    let out = ui.attach_until(pane, &["SELESAI-K23"]);
    for id in 2..=5 {
        assert!(out.contains(&format!(r#"{{"error":{{"code":"not_allowed"}},"id":{id}}}"#)), "{id}: {out}");
    }
    assert_eq!(ui.call("mobile.status", json!({}))["result"]["open"], false);
}

/// TECH 79.5, SEC-44 (8): the only trusted Mac is gone. `pairs reset` on the host asks for the machine's name, forgets
/// every Mac and phone, and stops the daemon; after the restart the old key is refused and the first Mac is trusted again.
#[test]
fn tech79_5_pairs_reset_forgets_every_mac_and_stops_the_daemon() {
    let dir = std::env::temp_dir().join(format!("gbl-{}-pairsreset", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let _daemon = Headless(dir.clone());
    std::fs::DirBuilder::new().mode(0o700).create(&dir).unwrap();
    let (a, b, c) = ("00000000000000a1", "00000000000000b2", "00000000000000c3");
    let host = {
        let mut buf = [0u8; 256];
        assert_eq!(unsafe { libc::gethostname(buf.as_mut_ptr().cast(), buf.len()) }, 0);
        let full = String::from_utf8_lossy(&buf[..buf.iter().position(|x| *x == 0).unwrap()]).into_owned();
        full.split('.').next().unwrap().to_string()
    };
    let reset = |typed: &str| {
        let mut child = Command::new(env!("CARGO_BIN_EXE_gembala"))
            .args(["pairs", "reset"])
            .env("GEMBALA_RUNDIR", &dir)
            .env("GEMBALA_CONFIG", dir.join("cfg/config.toml"))
            .stdin(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        writeln!(child.stdin.take().unwrap(), "{typed}").unwrap();
        let out = child.wait_with_output().unwrap();
        (out.status.success(), String::from_utf8_lossy(&out.stderr).into_owned())
    };

    assert_eq!(pair_cli(&dir, 1, a), json!({"status": "paired", "active": []}));
    let mut old = Bridge::open(&dir);
    assert!(old.hello(1, a).get("result").is_some());
    assert!(old.call("pane.create", json!({"cwd": dir.display().to_string(), "workspace": "kebun"})).get("result").is_some());
    // a second Mac is left waiting, and learns whose approval it waits for: a name and a date, no key and no id
    let waiting = pair_cli(&dir, 2, b);
    assert_eq!(waiting["status"], "pending");
    let who = waiting["active"].as_array().unwrap();
    assert_eq!(who.len(), 1, "{waiting}");
    assert_eq!(who[0]["name"], "mac-1");
    assert!(who[0]["since"].as_u64() > Some(0));
    assert_eq!(who[0].as_object().unwrap().len(), 2, "only name and since: {waiting}");
    let door = dir.join("cfg/mobile.json");
    std::fs::write(&door, json!({"on": false, "port": 0, "phones": [{"id": "p1", "name": "Pixel"}]}).to_string()).unwrap();

    // the wrong name changes nothing: the daemon runs on and still knows the old Mac
    let (ok, said) = reset("bukan-mesin-ini");
    assert!(!ok && said.contains(&host) && said.contains("1 pane"), "{said}");
    let mut x = Bridge::open(&dir);
    assert!(x.hello(1, a).get("result").is_some());
    assert!(door.exists());
    drop(x);

    let (ok, said) = reset(&host);
    assert!(ok, "{said}");
    assert!(old.call("pane.list", json!({})).is_null(), "the daemon kept running");
    assert_eq!(std::fs::read_to_string(dir.join("cfg/pairs.json")).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok()), Some(json!({"active": [], "pending": []})));
    assert!(!door.exists(), "the phone list survived");
    drop(old);

    // the next bridge starts a fresh daemon: the old key is refused, the waiting Mac was dropped too
    let mut x = Bridge::open(&dir);
    assert_eq!(x.hello(1, a)["error"]["code"], "unauthorized");
    let mut x = Bridge::open(&dir);
    assert_eq!(x.hello(2, b)["error"]["code"], "unauthorized");
    // and the first Mac to pair now is the trusted one
    assert_eq!(pair_cli(&dir, 3, c)["status"], "paired");
    let mut new = Bridge::open(&dir);
    assert!(new.hello(3, c).get("result").is_some());
    // the pane that was running is offered again, asleep
    let asleep = new.call("host.panes", json!({}));
    assert_eq!(asleep["result"]["asleep"].as_array().map(Vec::len), Some(1), "{asleep}");

    let _ = new.call("daemon.stop", json!({}));
    let _ = std::fs::remove_dir_all(&dir);
}

/// SEC-44 (8): a daemon that starts while `pairs reset` is still at work waits for it, so the phones that are being
/// revoked are never read back. Here the test holds the lock the reset holds.
#[test]
fn tech79_5_daemon_started_during_a_reset_waits_for_it() {
    use std::os::fd::AsRawFd;
    let dir = std::env::temp_dir().join(format!("gbl-{}-resetwait", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let _daemon = Headless(dir.clone());
    std::fs::DirBuilder::new().mode(0o700).create(&dir).unwrap();
    let a = "00000000000000a1";
    assert_eq!(pair_cli(&dir, 1, a)["status"], "paired");
    let door = dir.join("cfg/mobile.json");
    // paired today: one from long ago would be off the list at the start (TECH 85.5)
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
    let phone = json!({"on": false, "port": 0, "phones": [{"id": "p1", "name": "Pixel", "key": gembala_link::encode(&[7u8; 32]), "since": now}]}).to_string();

    // the file as a daemon finds it without a reset: the phone is known
    std::fs::write(&door, &phone).unwrap();
    let mut x = Bridge::open(&dir);
    assert!(x.hello(1, a).get("result").is_some());
    let seen = x.call("mobile.status", json!({}));
    assert_eq!(seen["result"]["phones"].as_array().map(Vec::len), Some(1), "{seen}");
    let _ = x.call("daemon.stop", json!({}));
    drop(x);
    std::thread::sleep(Duration::from_millis(300));

    // a reset is at work: the lock is held, the file is still there
    std::fs::write(&door, &phone).unwrap();
    let lock = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(dir.join("cfg/pairs.lock")).unwrap();
    assert_eq!(unsafe { libc::flock(lock.as_raw_fd(), libc::LOCK_EX) }, 0);
    let mut x = Bridge::open(&dir); // starts a daemon, which waits
    std::thread::sleep(Duration::from_millis(1500));
    std::fs::remove_file(&door).unwrap();
    drop(lock);
    assert!(x.hello(1, a).get("result").is_some());
    let seen = x.call("mobile.status", json!({}));
    assert_eq!(seen["result"]["phones"].as_array().map(Vec::len), Some(0), "{seen}");

    let _ = x.call("daemon.stop", json!({}));
    let _ = std::fs::remove_dir_all(&dir);
}

/// FR-46 (TECH 79.2): with `[awake] on`, a working agent makes the daemon hold one `caffeinate -i -w <daemon>`; on
/// battery (`ac_only`) nothing is held; turning it off lets go at once; and the keeper never outlives the daemon.
#[cfg(target_os = "macos")]
#[test]
fn fr46_mac_stays_awake_while_an_agent_works() {
    let keepers = |daemon: u32| -> Vec<i32> {
        let out = Command::new("/usr/bin/pgrep").args(["-P", &daemon.to_string(), "-x", "caffeinate"]).output().unwrap();
        String::from_utf8_lossy(&out.stdout).lines().filter_map(|l| l.trim().parse().ok()).collect()
    };
    let changed = |ui: &mut Cli, ok: &dyn Fn(&Value) -> bool| -> Value {
        loop {
            let e = next_event(ui, "awake.changed", Duration::from_secs(10));
            assert!(!e.is_null(), "no awake.changed");
            if ok(&e["params"]) {
                return e["params"].clone();
            }
        }
    };
    let ac = std::env::temp_dir().join(format!("gbl-{}-awake46.ac", std::process::id()));
    std::fs::write(&ac, "0").unwrap();
    let d = start_env("awake46", 3600, &[("GEMBALA_AWAKE_AC", &ac)]);
    let daemon = d.child.id();
    let mut ui = Cli::ui(&d);
    let g = env!("CARGO_BIN_EXE_gembala");
    profiles(&d, &mut ui, &sh_profile("src", &format!("stty raw -echo; '{g}' token > '{}/w.token'; cat -v", d.dir.display())), "src");
    assert_eq!(ui.call("awake.status", json!({}))["result"], json!({"held": false, "agents": 0, "ac": true}));
    let made = ui.call("pane.create", json!({"profile":"src", "workspace":"w"}));
    assert!(made["result"]["pane"].as_u64().is_some(), "{made}");
    let path = d.dir.join("w.token");
    let deadline = Instant::now() + Duration::from_secs(10);
    let token = loop {
        if let Ok(t) = std::fs::read_to_string(&path) && !t.trim().is_empty() { break t; }
        assert!(Instant::now() < deadline, "token missing");
        std::thread::sleep(Duration::from_millis(20));
    };
    let mut pane = Cli::connect(&d, "pane.sock");
    assert_eq!(pane.call("hello", json!({"proto":1,"client":"cli","token":token.trim()}))["result"]["proto"], 1);
    assert!(pane.call("hook", json!({"agent":"omp","status":"working"})).get("result").is_some());
    // off by default: an agent works, nothing is held and nothing is said
    std::thread::sleep(Duration::from_millis(2500));
    assert!(keepers(daemon).is_empty(), "held while [awake] is off");
    // on, but on battery: the agent is counted, the Mac is not held
    assert!(ui.call("config.set", json!({"section":"awake","key":"on","value":true})).get("result").is_some());
    let e = changed(&mut ui, &|p| p["ac"] == false);
    assert_eq!(e, json!({"held": false, "agents": 1, "ac": false}));
    assert!(keepers(daemon).is_empty(), "held on battery");
    // battery allowed: held, by exactly one keeper that belongs to this daemon
    assert!(ui.call("config.set", json!({"section":"awake","key":"ac_only","value":false})).get("result").is_some());
    changed(&mut ui, &|p| p["held"] == true);
    std::thread::sleep(Duration::from_millis(2200));
    let held = keepers(daemon);
    assert_eq!(held.len(), 1, "one keeper, not one per tick");
    assert_eq!(ui.call("awake.status", json!({}))["result"]["held"], true);
    // waiting for an answer still counts as working
    assert!(pane.call("hook", json!({"agent":"omp","status":"blocked"})).get("result").is_some());
    std::thread::sleep(Duration::from_millis(2200));
    assert_eq!(keepers(daemon), held);
    // turned off: let go at once
    assert!(ui.call("config.set", json!({"section":"awake","key":"on","value":false})).get("result").is_some());
    changed(&mut ui, &|p| p["held"] == false);
    assert!(keepers(daemon).is_empty());
    // on again, then the daemon dies without a goodbye: the keeper goes with it
    assert!(ui.call("config.set", json!({"section":"awake","key":"on","value":true})).get("result").is_some());
    changed(&mut ui, &|p| p["held"] == true);
    let last = keepers(daemon);
    assert_eq!(last.len(), 1);
    drop(ui);
    drop(pane);
    drop(d);
    let deadline = Instant::now() + Duration::from_secs(10);
    while unsafe { libc::kill(last[0], 0) } == 0 {
        assert!(Instant::now() < deadline, "caffeinate {} outlived its daemon", last[0]);
        std::thread::sleep(Duration::from_millis(100));
    }
    let _ = std::fs::remove_file(&ac);
}
