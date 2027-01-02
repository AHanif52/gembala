mod account;
mod agy;
mod addon;
mod bus;
mod commandcode;
mod config;
mod console;
mod daemon;
mod diag;
mod edit;
mod git;
mod grid;
mod harness;
mod history;
mod ipc;
mod jail;
mod mark;
mod md;
mod md_ext;
mod msg;
mod os;
mod omp_rpc;
mod outbox;
mod pair;
mod ports;
mod procs;
mod profile;
mod pty;
mod recipe;
mod rundir;
mod saver;
mod sign;
mod snap;
mod tailscale;
mod tasks;
mod unit;
mod wtsetup;

use std::fs::File;
use std::io::{Read, Write};
use std::os::fd::FromRawFd;
use std::process::ExitCode;

/// std's `print!` and `println!` panic when the reader is gone (`gembala status | head -1`), which a release build reports as
/// a crash. Ends quietly instead, with the exit code of a program stopped by SIGPIPE.
macro_rules! print {
    ($($t:tt)*) => {{
        let mut o = std::io::stdout();
        if write!(o, $($t)*).and_then(|_| o.flush()).is_err() {
            std::process::exit(141);
        }
    }};
}
macro_rules! println {
    ($($t:tt)*) => { print!("{}\n", format_args!($($t)*)) };
}

const USAGE: &str = "usage: gembala                 (on a host, in a terminal: list the panes and open one)
       gembala daemon [--secret-fd N | --secret-sock <path> | --headless]
       gembala bridge
       gembala --version
       gembala pair < {\"pub\":…,\"name\":…,\"id\":…}
       gembala unpair <id>
       gembala pairs reset          (on a host: forget every Mac and phone, stop the daemon)
       gembala tutup-hp               (shut the phone door on this machine; it opens again only from the app)
       gembala send <pane> <message…> [--queue] [--note] [--parent <msg_id>] [--reply-to <msg_id>] [--model <id>] [--effort <level>]
       gembala wait [<pane>] [--reply <msg_id> [--while-working]] [--pattern <regex>] [--timeout <seconds>]
       gembala read <pane> [-n <lines>]
       gembala reply <msg_id> <text…>
       gembala cancel <msg_id>
       gembala edit <msg_id> <text…>
       gembala handoff [<pane>]
       gembala close <pane>
       gembala report <title> [text…] [--screenshot]
       gembala status
       gembala watch";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str).unwrap_or_default() {
        "daemon" => daemon(&args[1..]),
        // FR-114: the add-host check reads the host's version over ssh
        "--version" | "version" => {
            println!("gembala {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        // FR-114: run on a host by `ssh -T <host> gembala bridge`; the app's UI channel over ssh stdio
        "bridge" => bridge(),
        "pair" => pair_cli(),
        // TECH 79.6, SEC-45 (9): a lost phone is shut out from the machine itself, without the Mac
        "tutup-hp" | "phone-off" => phone_off_cli(),
        "buka-hp" | "phone-on" => {
            eprintln!("The phone door opens only from a paired Gembala app: Settings > Gembala Mobile.\nPintu HP cuma bisa dibuka dari app Gembala yang sudah berpasangan: Pengaturan > Gembala Mobile.");
            ExitCode::FAILURE
        }
        "unpair" => match &args[1..] {
            [id] => unpair_cli(id),
            _ => usage(),
        },
        "pairs" => match &args[1..] {
            [a] if a == "reset" => pairs_reset_cli(),
            _ => usage(),
        },
        "hook" => hook(&args[1..]),
        // FR-98, SEC-20: runs an agent inside a Landlock domain (internal, not in USAGE; a wrapper prefix)
        "jail" => jail::main(&args[1..]),
        // FR-102: Claude Code status line wrapper, installed per launch through `--settings` (internal, not in USAGE)
        "statusline" => statusline(&args[1..]),
        // FR-61: called by the zsh `claude` function before Claude for another account runs (not in USAGE: internal)
        "trust-sync" => {
            // only accounts in config with trust on (FR-61 (8): "Trusted folders" can be Own)
            let text = std::fs::read_to_string(config::path()).ok();
            let on = |d: &str| config::load(text.as_deref()).accounts.iter().any(|a| a.trust && account::expand(&a.dir) == account::expand(d));
            if let Some(dir) = args.get(1).filter(|d| on(d)) {
                account::sync_trust(dir);
            }
            ExitCode::SUCCESS
        }
        // FR-78: `addons <agent>` is called by the zsh `claude`/`codex` functions (internal, not in USAGE)
        cmd @ ("send" | "wait" | "read" | "reply" | "cancel" | "edit" | "handoff" | "close" | "report" | "status" | "watch" | "token" | "addons") => agent_cli(cmd, &args[1..]),
        // FR-127: typed alone in an ssh session on a host; anywhere else (pipe, script, Mac) still the usage text
        "" => console::run().unwrap_or_else(usage),
        _ => usage(),
    }
}

enum Handoff {
    Fd(i32),
    Sock(std::path::PathBuf),
}

/// The UI channel secret is handed to the launcher, then the channel is closed. Without a flag the UI channel rejects every connection.
/// `--secret-fd N`: inherited descriptor (test scripts, UI fallback). `--secret-sock <path>`: socket owned by the UI when the daemon
/// runs as a helper app through `open` (FR-20); the secret is only written when the socket owner is this bundle's `gembala-ui`.
fn daemon(args: &[String]) -> ExitCode {
    let mut headless = false;
    let handoff = match args {
        [] => None,
        // FR-114: no UI launched it, so no secret; the UI channel takes paired Macs only (SEC-44)
        [f] if f == "--headless" => {
            headless = true;
            None
        }
        [f, n] if f == "--secret-fd" => match n.parse::<i32>() {
            Ok(n) if n > 2 => Some(Handoff::Fd(n)),
            _ => return usage(),
        },
        [f, p] if f == "--secret-sock" => Some(Handoff::Sock(p.into())),
        _ => return usage(),
    };
    let dir = daemon::default_dir();
    let res = rundir::ensure_private_dir(&dir).and_then(|_| {
        let secret = handoff.as_ref().map(|_| daemon::new_secret()).transpose()?;
        let s = secret.clone();
        daemon::run(&dir, secret, headless, move || {
            let (Some(h), Some(s)) = (handoff, s) else { return };
            if let Err(e) = hand_over(h, &s) {
                // without a handover nobody can use the UI channel: the daemon is useless
                eprintln!("gembala daemon: secret handover: {e}");
                std::process::exit(1);
            }
        })
    });
    match res {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("gembala daemon: {e}");
            ExitCode::FAILURE
        }
    }
}

/// `gembala hook <agent> <event> [payload]`, called by agent hooks inside a pane (SEC-26, FR-4).
/// Always exits 0 and never writes to stdout: a failing hook must not disturb the agent
/// (Claude Code's UserPromptSubmit hook stdout ends up in the prompt).
fn hook(args: &[String]) -> ExitCode {
    let (Some(agent), Some(event)) = (args.first(), args.get(1)) else { return ExitCode::SUCCESS };
    let mut payload = args.get(2).cloned().unwrap_or_default();
    // Claude's hook input is on stdin; omp's plugin passes a lone `-` for the same reason (its answer would otherwise
    // sit in the process arguments)
    if agent == "claude" || payload == "-" {
        use std::io::Read;
        payload.clear();
        // an edit's input holds the whole file, more than once (FR-131); the other events stay small
        let max = if agent == "claude" && event == "tool" { 8 << 20 } else { 64 * 1024 };
        let _ = std::io::stdin().take(max).read_to_string(&mut payload);
    }
    // FR-131: OpenCode's and Oh My Pi's plugins name the edited file; nothing else changes
    if event == "edit" && matches!(agent.as_str(), "opencode" | "omp") {
        send_hook(&[("file.edit", serde_json::json!({"path": payload}))]);
        return ExitCode::SUCCESS;
    }
    let Some(status) = profile::hook_status(agent, event, &payload) else { return ExitCode::SUCCESS };
    // FR-66: last message of a Codex turn; the daemon only uses it when a message is waiting for a reply
    let reply = (agent == "codex")
        .then(|| serde_json::from_str::<serde_json::Value>(&payload).ok())
        .flatten()
        .filter(|v| v["type"] == "agent-turn-complete")
        .and_then(|v| v["last-assistant-message"].as_str().map(|m| m.chars().take(4000).collect::<String>()))
        .filter(|m| !m.trim().is_empty());
    // FR-68: session id for exact resume (Codex `thread-id` in the notify payload, OpenCode `sessionID` from the plugin)
    let parsed = serde_json::from_str::<serde_json::Value>(&payload).unwrap_or_default();
    let json = || &parsed;
    let session = match agent.as_str() {
        "codex" => json()["thread-id"].as_str().map(String::from),
        "opencode" => Some(payload.trim().to_string()).filter(|p| !p.is_empty()),
        // FR-61: Claude `session_id` in every event, `source` in SessionStart; account folder from the hook process env
        "claude" | "commandcode" => json()["session_id"].as_str().map(String::from),
        _ => None,
    };
    let source = json()["source"].as_str().map(String::from);
    // FR-93: Claude's StopFailure hook names the error; only its `error` field counts, never the message text
    let limit = (agent == "claude" && json()["hook_event_name"] == "StopFailure").then(|| json()["error"].as_str().map(String::from)).flatten();
    // FR-80: the turn's last answer for the Telegram "done" message, from the hook input itself (see `hook_last`)
    let last = profile::hook_last(agent, &payload);
    let prompts = profile::hook_prompts(agent, event, &parsed);
    let dir = std::env::var("CLAUDE_CONFIG_DIR").ok().filter(|_| agent == "claude");
    let mut calls = vec![("hook", serde_json::json!({"status": status, "reply": reply, "last": last, "prompts": prompts, "agent": agent, "session": session, "source": source, "dir": dir, "limit": limit}))];
    calls.extend(edit::claude(&parsed).filter(|_| agent == "claude").map(|e| ("file.edit", e)));
    send_hook(&calls);
    ExitCode::SUCCESS
}

/// The daemon may be gone or slow: each answer is waited for at most a second, and nothing is reported back
fn send_hook(calls: &[(&str, serde_json::Value)]) {
    use std::io::{BufRead, BufReader};
    let Some(sock) = std::env::var_os("GEMBALA_SOCKET") else { return };
    let send = || -> std::io::Result<()> {
        let mut s = std::os::unix::net::UnixStream::connect(sock)?;
        s.set_read_timeout(Some(std::time::Duration::from_secs(1)))?;
        let mut r = BufReader::new(s.try_clone()?);
        let mut l = String::new();
        writeln!(s, "{}", serde_json::json!({"id": 1, "method": "hello", "params": {"proto": daemon::PROTO, "client": "hook"}}))?;
        r.read_line(&mut l)?;
        for (i, (method, params)) in calls.iter().enumerate() {
            writeln!(s, "{}", serde_json::json!({"id": i + 2, "method": method, "params": params}))?;
            r.read_line(&mut l)?;
        }
        Ok(())
    };
    let _ = send();
}

/// FR-102: Claude Code's status line wrapper, installed per launch through `--settings`. Claude runs it with the session
/// JSON on stdin: the `rate_limits` numbers go to the daemon, then the user's own `statusLine.command` — that field only,
/// from that account's settings.json (SEC-15 exception 3) — gets the same stdin and its stdout is printed as is. Any
/// problem prints nothing: a failing wrapper must not break Claude's status line.
fn statusline(args: &[String]) -> ExitCode {
    use std::io::Read;
    let mut input = String::new();
    let _ = std::io::stdin().take(64 * 1024).read_to_string(&mut input);
    let payload: serde_json::Value = serde_json::from_str(&input).unwrap_or_default();
    if args.first().map(String::as_str) == Some("agy") {
        statusline_agy(&payload);
        // the session's `--settings` replaces the user's `statusLine`, so their command is run here (stacked under agy's own line)
        if let Some(cmd) = user_statusline_agy()
            && let Some(out) = run_statusline(&cmd, &input)
        {
            print!("{out}");
            let _ = std::io::stdout().flush();
        }
        return ExitCode::SUCCESS;
    }
    send_usage(&payload);
    if let Some(cmd) = user_statusline()
        && let Some(out) = run_statusline(&cmd, &input)
    {
        print!("{out}");
        let _ = std::io::stdout().flush();
    }
    ExitCode::SUCCESS
}

/// Antigravity status line: report numbers/state to Gembala and print nothing so its default line stays visible.
fn statusline_agy(payload: &serde_json::Value) {
    let state = payload["agent_state"].as_str().unwrap_or_default();
    let status = match state {
        "authenticating" => Some("authenticating"),
        "initializing" => Some("initializing"),
        _ => agy_status(state, payload["tool_confirmation_pending"] == true),
    };
    let Some(sock) = std::env::var_os("GEMBALA_SOCKET") else { return };
    let session = payload["conversation_id"].as_str().filter(|s| !s.is_empty());
    let mut s = match std::os::unix::net::UnixStream::connect(sock) { Ok(s) => s, Err(_) => return };
    let _ = s.set_read_timeout(Some(std::time::Duration::from_secs(1)));
    let Ok(mut r) = s.try_clone().map(std::io::BufReader::new) else { return };
    let mut line = String::new();
    if writeln!(s, "{}", serde_json::json!({"id":1,"method":"hello","params":{"proto":daemon::PROTO}})).is_err()
        || std::io::BufRead::read_line(&mut r, &mut line).is_err()
    { return; }
    if let Some(status) = status {
        let req = serde_json::json!({"id":2,"method":"hook","params":{"status":status,"agent":"agy","session":session,"login":state == "authenticating"}});
        if writeln!(s, "{req}").is_err() { return; }
        line.clear();
        if std::io::BufRead::read_line(&mut r, &mut line).is_err() { return; }
    }
    if payload["quota"].is_object() {
        let req = serde_json::json!({"id":3,"method":"usage","params":{"agent":"agy","quota":payload["quota"]}});
        let _ = writeln!(s, "{req}");
        line.clear();
        let _ = std::io::BufRead::read_line(&mut r, &mut line);
    }
}

fn agy_status(state: &str, confirmation: bool) -> Option<&'static str> {
    if confirmation { return Some("blocked"); }
    match state {
        "working" | "tool_use" | "reviewing" => Some("working"),
        "idle" => Some("idle"),
        "error" => Some("done"),
        _ => None,
    }
}

/// FR-116 (TECH 73.2): model name (max 40 characters), a known effort level, and context use 0-100 from Claude's
/// status line input. Absent or unknown = left out, never guessed.
fn usage_fields(payload: &serde_json::Value) -> serde_json::Map<String, serde_json::Value> {
    let mut out = serde_json::Map::new();
    if let Some(m) = payload["model"]["display_name"].as_str().map(|m| m.chars().filter(|c| !c.is_control()).take(40).collect::<String>()).filter(|m| !m.trim().is_empty()) {
        out.insert("model".into(), m.into());
    }
    if let Some(e) = payload["effort"]["level"].as_str().filter(|e| ["low", "medium", "high", "xhigh", "max"].contains(e)) {
        out.insert("effort".into(), e.into());
    }
    let cw = &payload["context_window"];
    if let (Some(used), Some(size)) = (cw["total_input_tokens"].as_f64(), cw["context_window_size"].as_f64().filter(|s| *s > 0.0)) {
        out.insert("ctx".into(), ((used / size * 100.0).round().clamp(0.0, 100.0) as u64).into());
    }
    out
}

/// The rate limits and the pane's model/effort/context reach the daemon as plain values through the pane channel; the
/// rest of the status line JSON stays here.
fn send_usage(payload: &serde_json::Value) {
    let rate = &payload["rate_limits"];
    let mut params = usage_fields(payload);
    if !rate.is_object() && params.is_empty() {
        return;
    }
    let Some(sock) = std::env::var_os("GEMBALA_SOCKET") else { return };
    params.insert("dir".into(), std::env::var("CLAUDE_CONFIG_DIR").ok().into());
    params.insert("rate_limits".into(), rate.clone());
    let token = std::env::var("GEMBALA_TOKEN").ok();
    let send = || -> std::io::Result<()> {
        use std::io::{BufRead, BufReader};
        let mut s = std::os::unix::net::UnixStream::connect(&sock)?;
        s.set_read_timeout(Some(std::time::Duration::from_secs(1)))?;
        let mut r = BufReader::new(s.try_clone()?);
        let mut l = String::new();
        writeln!(s, "{}", serde_json::json!({"id": 1, "method": "hello", "params": {"proto": daemon::PROTO, "client": "statusline", "token": token}}))?;
        r.read_line(&mut l)?;
        writeln!(s, "{}", serde_json::json!({"id": 2, "method": "usage", "params": params}))?;
        r.read_line(&mut l)?;
        Ok(())
    };
    let _ = send();
}

/// SEC-15 exception 3: only `statusLine.command` is read, and nothing is written.
fn user_statusline() -> Option<String> {
    let dir = std::env::var("CLAUDE_CONFIG_DIR").map(|d| account::expand(&d)).unwrap_or_else(|_| account::main_dir());
    let path = dir.join("settings.json");
    // follows the account's link to Utama; a device or a giant file is not a settings file
    let meta = std::fs::metadata(&path).ok()?;
    if !meta.is_file() || meta.len() > 1024 * 1024 {
        return None;
    }
    let text = std::fs::read_to_string(path).ok()?;
    let v: serde_json::Value = serde_json::from_str(&text).ok()?;
    let cmd = v["statusLine"]["command"].as_str()?.trim();
    (!cmd.is_empty()).then(|| cmd.to_string())
}

/// SEC-15 exception 3, same limits as `user_statusline`: only `statusLine.command` of Antigravity's settings is read.
/// A command that is Gembala's own wrapper would loop, so it is skipped.
fn user_statusline_agy() -> Option<String> {
    let path = std::path::Path::new(&std::env::var_os("HOME")?).join(".gemini/antigravity-cli/settings.json");
    let meta = std::fs::metadata(&path).ok()?;
    if !meta.is_file() || meta.len() > 1024 * 1024 {
        return None;
    }
    let v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()?;
    let s = &v["statusLine"];
    let cmd = s["command"].as_str()?.trim();
    (s["enabled"] != false && !cmd.is_empty() && !cmd.contains("statusline agy")).then(|| cmd.to_string())
}

/// Runs the user's command with the same stdin; 2 second limit, failure or timeout = nothing.
fn run_statusline(cmd: &str, input: &str) -> Option<String> {
    use std::process::{Command, Stdio};
    let mut c = Command::new("/bin/sh");
    c.args(["-c", cmd]).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
    let mut child = c.spawn().ok()?;
    let mut stdin = child.stdin.take()?;
    let stdout = child.stdout.take()?;
    let data = input.as_bytes().to_vec();
    let writer = std::thread::spawn(move || {
        use std::io::Write;
        let _ = stdin.write_all(&data);
    });
    let reader = std::thread::spawn(move || {
        use std::io::Read;
        let mut out = String::new();
        let _ = stdout.take(64 * 1024).read_to_string(&mut out);
        out
    });
    let start = std::time::Instant::now();
    while child.try_wait().ok()?.is_none() {
        if start.elapsed() > std::time::Duration::from_secs(2) {
            let _ = child.kill();
            let _ = child.wait();
            return None;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let _ = writer.join();
    // a command that wrote too much is cut, not an error
    reader.join().ok()
}

/// Phase 2 (O2): CLI for agents inside a pane. One JSON line to stdout; exit code 0 = accepted/succeeded,
/// 1 = rejected/timeout, 2 = misuse or can't connect. Identity comes from the kernel (SEC-3), not arguments.
fn agent_cli(cmd: &str, args: &[String]) -> ExitCode {
    use serde_json::{Value, json};
    let mut rest: Vec<String> = Vec::new();
    let mut opt = std::collections::HashMap::new();
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--queue" => drop(opt.insert("queue", Value::Bool(true))),
            "--note" => drop(opt.insert("note", Value::Bool(true))),
            "--while-working" => drop(opt.insert("while_working", Value::Bool(true))),
            "--screenshot" => drop(opt.insert("screenshot", Value::Bool(true))),
            "--reply-to" | "--parent" | "--reply" | "--pattern" | "--timeout" | "-n" | "--model" | "--effort" => match it.next() {
                Some(v) => drop(opt.insert(a.trim_start_matches('-'), json!(v))),
                None => return usage(),
            },
            _ => rest.push(a.clone()),
        }
    }
    let text = |from: usize| rest.get(from..).map(|r| r.join(" ")).unwrap_or_default();
    let params = match cmd {
        "send" if rest.len() >= 2 => json!({"to": rest[0], "body": text(1), "queue": opt.get("queue"), "reply_to": opt.get("reply-to"), "kind": opt.get("note").map(|_| "note"), "parent": opt.get("parent"), "model": opt.get("model"), "effort": opt.get("effort")}),
        "reply" if rest.len() >= 2 => json!({"msg_id": rest[0], "body": text(1)}),
        "cancel" if rest.len() == 1 => json!({"msg_id": rest[0]}),
        "edit" if rest.len() >= 2 => json!({"msg_id": rest[0], "body": text(1)}),
        "handoff" if rest.len() <= 1 => json!({"to": rest.first()}),
        "close" if rest.len() == 1 => json!({"target": rest[0]}),
        // FR-100: a draft for the user to review; Gembala never sends it anywhere (SEC-40)
        "report" if !rest.is_empty() => json!({"title": rest[0], "body": text(1), "screenshot": opt.get("screenshot")}),
        "read" if rest.len() == 1 => json!({"target": rest[0], "lines": opt.get("n").and_then(|v| v.as_str()).and_then(|v| v.parse::<u64>().ok())}),
        "wait" if rest.len() <= 1 => json!({
            "target": rest.first(), "reply": opt.get("reply"), "pattern": opt.get("pattern"), "while_working": opt.get("while_working"),
            "timeout_ms": opt.get("timeout").and_then(|v| v.as_str()).and_then(|v| v.parse::<u64>().ok()).map(|s| s * 1000),
        }),
        "status" | "watch" | "token" => json!({}),
        "addons" if rest.len() == 1 => json!({"agent": rest[0]}),
        _ => return usage(),
    };
    let Some(sock) = std::env::var_os("GEMBALA_SOCKET") else {
        eprintln!("gembala {cmd}: GEMBALA_SOCKET isn't set; run this from inside a Gembala pane");
        return ExitCode::from(2);
    };
    let run = || -> std::io::Result<Value> {
        use std::io::{BufRead, BufReader};
        let mut s = match std::os::unix::net::UnixStream::connect(&sock) {
            Ok(s) => s,
            // FR-66: the sandbox (Codex) blocks sockets: go through a spool file with the pane token
            Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied && cmd != "watch" => {
                let token = std::env::var("GEMBALA_SPOOL").or_else(|_| std::env::var("GEMBALA_TOKEN")).map_err(|_| e)?;
                return spool_call(std::path::Path::new(&sock), &token, cmd, &params);
            }
            Err(e) => return Err(e),
        };
        let mut r = BufReader::new(s.try_clone()?);
        let mut l = String::new();
        let token = std::env::var("GEMBALA_TOKEN").ok();
        writeln!(s, "{}", json!({"id": 1, "method": "hello", "params": {"proto": daemon::PROTO, "client": "cli", "token": token}}))?;
        r.read_line(&mut l)?;
        let hello: Value = serde_json::from_str(&l).unwrap_or_default();
        if hello.get("result").is_none() {
            return Ok(hello);
        }
        if cmd == "watch" {
            // FR-8: one JSON line per status change of a readable pane, until stopped
            writeln!(s, "{}", json!({"id": 2, "method": "subscribe", "params": {}}))?;
            for line in r.lines() {
                let v: Value = serde_json::from_str(&line?).unwrap_or_default();
                if v.get("event").is_some() {
                    println!("{}", v["params"]);
                }
            }
            return Ok(json!({"result": {"closed": true}}));
        }
        writeln!(s, "{}", json!({"id": 2, "method": cmd, "params": params}))?;
        l.clear();
        r.read_line(&mut l)?;
        Ok(serde_json::from_str(&l).unwrap_or_default())
    };
    match run() {
        Ok(v) => {
            if v["result"]["note"] == "model_ignored" {
                eprintln!("gembala send: model and effort only apply when opening a new pane");
            }
            let out = v.get("result").cloned().unwrap_or_else(|| v.get("error").cloned().unwrap_or_default());
            if cmd == "reply" {
                match out["result"].as_str() {
                    Some("delivered") => eprintln!("Reply delivered{}.", if out["delivered_via"] == "wait" { " via wait" } else { " to sender pane" }),
                    Some("queued") => eprintln!("Reply queued; sender will receive it when ready."),
                    Some("stored") => eprintln!("Reply stored; sender has not received it ({}). It can be retrieved with wait --reply.", out["reason"].as_str().unwrap_or("unavailable")),
                    _ => {},
                }
            }
            match out["token"].as_str() {
                // `GEMBALA_SPOOL="$(gembala token)"`: token polos
                Some(t) if cmd == "token" => println!("{t}"),
                // one argument per line for zsh `${(f)…}`; an error (older daemon) prints nothing, so no stray argument
                _ if cmd == "addons" => out["args"].as_array().into_iter().flatten().filter_map(Value::as_str).for_each(|a| println!("{a}")),
                _ => println!("{out}"),
            }
            let ok = v.get("result").is_some_and(|r| r["result"] != "rejected" && r.get("timeout").is_none() && r.get("gone").is_none() && r.get("cancelled").is_none());
            ExitCode::from(if ok { 0 } else { 1 })
        }
        Err(e) => {
            eprintln!("gembala {cmd}: {e}");
            ExitCode::from(2)
        }
    }
}

/// FR-66: request through `<run>/spool/<id>.req` (write then rename), the answer is awaited as `<id>.res`.
fn spool_call(sock: &std::path::Path, token: &str, method: &str, params: &serde_json::Value) -> std::io::Result<serde_json::Value> {
    use std::os::unix::fs::OpenOptionsExt;
    use std::time::{Duration, Instant};
    let dir = sock.parent().unwrap_or(std::path::Path::new(".")).join("spool");
    let id = daemon::new_secret()?[..16].to_string();
    let (tmp, req, res) = (dir.join(format!("{id}.tmp")), dir.join(format!("{id}.req")), dir.join(format!("{id}.res")));
    // 0600 like every file that holds a token; not `write_atomic`, whose temp name the daemon's 5-minute cleanup skips
    let mut f = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&tmp)?;
    f.write_all(serde_json::json!({"token": token, "method": method, "params": params}).to_string().as_bytes())?;
    std::fs::rename(&tmp, &req)?;
    // `wait` waits on its own in the daemon; the limit is a bit above its timeout (default 10 minutes)
    let limit = match params["timeout_ms"].as_u64() {
        _ if params["while_working"] == true => Duration::from_secs(7 * 86400),
        Some(ms) => Duration::from_millis(ms) + Duration::from_secs(10),
        None if method == "wait" => Duration::from_secs(600),
        None => Duration::from_secs(30),
    };
    let start = Instant::now();
    loop {
        if let Ok(text) = std::fs::read_to_string(&res) {
            let _ = std::fs::remove_file(&res);
            return Ok(serde_json::from_str(&text).unwrap_or_default());
        }
        if start.elapsed() > limit {
            let _ = std::fs::remove_file(&req);
            return Err(std::io::Error::new(std::io::ErrorKind::TimedOut, "the daemon didn't answer through the spool"));
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn hand_over(h: Handoff, secret: &str) -> std::io::Result<()> {
    match h {
        Handoff::Fd(fd) => writeln!(unsafe { File::from_raw_fd(fd) }, "{secret}"), // closed on drop
        Handoff::Sock(p) => {
            let mut s = std::os::unix::net::UnixStream::connect(p)?;
            // the socket owner must be this install's UI: macOS `Gembala.app/Contents/Helpers/Gembala Daemon.app/Contents/MacOS/gembala`
            // → `Gembala.app/Contents/MacOS/gembala-ui`; Linux/Windows side by side with the daemon binary
            let me = std::env::current_exe()?.canonicalize()?;
            #[cfg(target_os = "macos")]
            let ui = me.ancestors().nth(5).map(|c| c.join("MacOS/gembala-ui")).and_then(|p| p.canonicalize().ok());
            #[cfg(not(target_os = "macos"))]
            let ui = me.with_file_name("gembala-ui").canonicalize().ok();
            let peer = pty::proc_path(ipc::peer_pid(&s)?).and_then(|p| p.canonicalize().ok());
            if ui.is_none() || peer != ui {
                return Err(std::io::Error::other(format!("socket owner isn't this bundle's gembala-ui: {peer:?}")));
            }
            writeln!(s, "{secret}")?;
            // stay connected until the UI is done checking who the sender is (LOCAL_PEERPID fails after close)
            s.set_read_timeout(Some(std::time::Duration::from_secs(5)))?;
            let _ = std::io::Read::read(&mut s, &mut [0u8; 1]);
            Ok(())
        }
    }
}

fn usage() -> ExitCode {
    eprintln!("{USAGE}");
    ExitCode::from(2)
}

/// FR-114: stdio <-> the host daemon's UI channel, starting a headless daemon when none runs. Only carries bytes: the
/// pair proof and every other check are the daemon's (SEC-44).
fn bridge() -> ExitCode {
    let dir = daemon::default_dir();
    let s = match ipc::ui_stream(&dir).or_else(|_| start_headless(&dir)) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("gembala bridge: {e}");
            return ExitCode::FAILURE;
        }
    };
    let (Ok(mut from), Ok(mut to)) = (s.try_clone(), s.try_clone()) else { return ExitCode::FAILURE };
    std::thread::spawn(move || {
        pump(&mut std::io::stdin().lock(), &mut to);
        let _ = s.shutdown(std::net::Shutdown::Write); // ssh closed: the daemon sees the client leave
    });
    pump(&mut from, &mut std::io::stdout().lock());
    ExitCode::SUCCESS
}

/// Forward each read as it comes. Not `io::copy`: on Linux it splices stdin into the socket in the kernel, and a
/// request sat there until ssh closed stdin (found on a real Ubuntu host, 28 Dec 2026).
fn pump(r: &mut impl Read, w: &mut impl Write) {
    let mut buf = [0u8; 16 * 1024];
    while let Ok(n) = r.read(&mut buf) {
        if n == 0 || w.write_all(&buf[..n]).and_then(|_| w.flush()).is_err() {
            break;
        }
    }
}

fn start_headless(dir: &std::path::Path) -> std::io::Result<std::os::unix::net::UnixStream> {
    use std::os::unix::process::CommandExt;
    use std::process::{Command, Stdio};
    let wait = || (0..50).find_map(|_| {
        std::thread::sleep(std::time::Duration::from_millis(100));
        ipc::ui_stream(dir).ok()
    });
    // FR-125: with the unit installed the daemon belongs to systemd (restart, OOMPolicy), never a second one beside it.
    // A test or demo daemon in its own run folder is not that unit's.
    if daemon::rundir_override().is_none() && unit::installed() && unit::start()
        && let Some(s) = wait()
    {
        return Ok(s);
    }
    rundir::ensure_private_dir(dir)?;
    use std::os::unix::fs::OpenOptionsExt;
    let log = dir.join("headless.log");
    if std::fs::metadata(&log).is_ok_and(|m| m.len() > 10 << 20) {
        let _ = std::fs::rename(&log, dir.join("headless.log.1")); // one older generation is kept
    }
    let log = std::fs::OpenOptions::new().create(true).append(true).mode(0o600).open(log)?;
    let mut c = Command::new(std::env::current_exe()?);
    c.args(["daemon", "--headless"]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(log);
    // own session: the daemon and its panes outlive this ssh session's bridge
    unsafe {
        c.pre_exec(|| if libc::setsid() == -1 { Err(std::io::Error::last_os_error()) } else { Ok(()) });
    }
    c.spawn()?;
    wait().ok_or_else(|| std::io::Error::new(std::io::ErrorKind::TimedOut, "headless daemon did not start"))
}

fn now_secs() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// FR-114 (SEC-44 (1)): one JSON line on stdin, never arguments, so the key doesn't show in a process list. Prints
/// `{"status":"paired"|"pending"}` or `{"error":…}`.
fn pair_cli() -> ExitCode {
    let mut line = String::new();
    let _ = std::io::stdin().read_line(&mut line);
    let path = pair::path();
    let r = pair::request(&line, now_secs()).and_then(|p| {
        pair::locked(&path, || {
            let mut ps = pair::load(&path);
            let status = pair::add(&mut ps, p);
            // TECH 79.5: a Mac left waiting is told whose approval it waits for (name and date, never a key or an id)
            let who = if status == "pending" { pair::trusted(&ps) } else { serde_json::json!([]) };
            pair::save(&path, &ps).map(|_| (status, who))
        })
        .map_err(|_| "io")
    });
    match r {
        Ok((s, active)) => {
            println!("{}", serde_json::json!({"status": s, "active": active}));
            ExitCode::SUCCESS
        }
        Err(e) => {
            println!("{}", serde_json::json!({"error": e}));
            ExitCode::FAILURE
        }
    }
}

/// This machine's name as its prompt shows it: the part before the first dot.
fn host_short() -> String {
    let mut buf = [0u8; 256];
    if unsafe { libc::gethostname(buf.as_mut_ptr().cast(), buf.len()) } != 0 {
        return String::new();
    }
    let full = String::from_utf8_lossy(&buf[..buf.iter().position(|b| *b == 0).unwrap_or(buf.len())]).into_owned();
    full.split('.').next().unwrap_or_default().to_string()
}

/// TECH 79.5, SEC-44 (8): the only trusted Mac is gone, so nobody can approve a new one. Run by the user over ssh:
/// forgets every paired Mac and phone, closes the phone door, and stops the daemon, because a running daemon reads its
/// trusted list once. The machine's name is typed as the confirmation, so a pasted command alone does nothing.
fn pairs_reset_cli() -> ExitCode {
    let host = host_short();
    if host.is_empty() {
        eprintln!("gembala pairs reset: this machine has no name to confirm with");
        return ExitCode::FAILURE;
    }
    let dir = daemon::default_dir();
    let running = ipc::ui_stream(&dir).ok().and_then(|s| ipc::peer_pid(&s).ok()).filter(|pid| *pid > 1);
    // a pane's shell leads its own session under the daemon
    let panes = running.map_or(0, |d| procs::all().iter().filter(|p| p.child_session_of(d)).count());
    eprintln!("This forgets every Mac and phone paired with {host}, and closes the phone door.\nSemua Mac dan HP yang pernah disambungin ke {host} kecabut, dan pintu HP ditutup.");
    match running {
        Some(_) => eprintln!("Gembala stops here: {panes} pane(s) stop; their sessions can be resumed.\nGembala di sini berhenti: {panes} pane ikut berhenti; sesinya bisa dilanjutin."),
        None => eprintln!("Gembala isn't running here, so nothing stops.\nGembala lagi nggak jalan di sini, jadi nggak ada yang berhenti."),
    }
    eprint!("Type {host} to go on / Ketik {host} buat lanjut: ");
    let mut typed = String::new();
    let _ = std::io::stdin().read_line(&mut typed);
    if typed.trim() != host {
        eprintln!("Not the same. Nothing was changed. / Nggak sama. Nggak ada yang diubah.");
        return ExitCode::FAILURE;
    }
    let (pairs, door) = (pair::path(), config::path().with_file_name("mobile.json"));
    // the door's port, read before its file goes: the Tailscale entry pointing at it is taken down too
    let port = std::fs::read_to_string(&door).ok().and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok()).and_then(|v| v["port"].as_u64()).and_then(|p| u16::try_from(p).ok()).filter(|p| *p != 0);
    let r = pair::locked(&pairs, || {
        let n = pair::reset(&pairs)?;
        let _ = std::fs::remove_file(&door);
        if let Some(pid) = running {
            unsafe { libc::kill(pid, libc::SIGTERM) };
            // the daemon saves its screens on SIGTERM; only a dead daemon can no longer write the phone list back
            for _ in 0..100 {
                if unsafe { libc::kill(pid, 0) } != 0 {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
            if unsafe { libc::kill(pid, 0) } == 0 {
                return Err(std::io::Error::new(std::io::ErrorKind::TimedOut, "the daemon did not stop"));
            }
            let _ = std::fs::remove_file(&door);
        }
        Ok(n)
    });
    match r {
        Ok(n) => {
            if let Some(p) = port {
                tailscale::unserve(p);
            }
            eprintln!("Done: {n} Mac(s) forgotten. The first Mac to connect now is the trusted one.\nBeres: {n} Mac dilupain. Mac pertama yang nyambung sesudah ini yang dipercaya.");
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("gembala pairs reset: {e}");
            ExitCode::FAILURE
        }
    }
}

/// Manual cleanup on the host. A running daemon keeps its active list until it restarts (SEC-44 (3)); the app removes
/// a pair through `pair.remove` instead.
fn phone_off_cli() -> ExitCode {
    use std::io::{BufRead, Write};
    let from = std::env::var("SSH_CONNECTION").ok().and_then(|c| c.split(' ').next().map(String::from)).unwrap_or_default();
    let asked = ipc::ui_stream(&daemon::default_dir()).ok().and_then(|mut s| {
        writeln!(s, "{}", serde_json::json!({"id": 1, "method": "hello", "params": {"proto": daemon::PROTO, "client": "phone-off", "from": from}})).ok()?;
        let mut l = String::new();
        std::io::BufReader::new(s).read_line(&mut l).ok()?;
        serde_json::from_str::<serde_json::Value>(&l).ok()
    });
    let done = |n: u64| {
        eprintln!("Phone door shut. {n} phone(s) stay listed but can't connect; open it again from the Gembala app.\nPintu HP ditutup. {n} HP masih terdaftar tapi nggak bisa nyambung; buka lagi dari app Gembala.");
        ExitCode::SUCCESS
    };
    match asked {
        Some(v) if v.get("result").is_some() => done(v["result"]["phones"].as_u64().unwrap_or(0)),
        Some(v) => {
            eprintln!("gembala tutup-hp: {}", v["error"]["code"].as_str().unwrap_or("io"));
            ExitCode::FAILURE
        }
        // no daemon: the file says off for its next start, and the Tailscale forward to that port goes now
        None => {
            let path = config::path().with_file_name("mobile.json");
            let Some(mut v) = std::fs::read_to_string(&path).ok().and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok()) else {
                eprintln!("Gembala Mobile was never turned on here.\nGembala Mobile belum pernah dinyalain di sini.");
                return ExitCode::SUCCESS;
            };
            v["on"] = false.into();
            v["closed"] = serde_json::json!({"at": std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs()), "from": daemon::clean_from(&from)});
            if config::write_atomic(&path, format!("{v:#}\n").as_bytes()).is_err() {
                eprintln!("gembala tutup-hp: io");
                return ExitCode::FAILURE;
            }
            if let Some(port) = v["port"].as_u64().and_then(|p| u16::try_from(p).ok()).filter(|p| *p != 0) {
                tailscale::unserve(port);
            }
            done(v["phones"].as_array().map_or(0, |a| a.len() as u64))
        }
    }
}

fn unpair_cli(id: &str) -> ExitCode {
    let path = pair::path();
    let r = pair::locked(&path, || {
        let mut ps = pair::load(&path);
        let n = ps.active.len() + ps.pending.len();
        ps.active.retain(|p| p.id != id);
        ps.pending.retain(|p| p.id != id);
        let gone = n != ps.active.len() + ps.pending.len();
        if gone {
            pair::save(&path, &ps)?;
        }
        Ok(gone)
    });
    match r {
        Ok(true) => {
            eprintln!("dihapus; daemon yang sedang jalan baru lupa setelah restart");
            ExitCode::SUCCESS
        }
        Ok(false) => {
            eprintln!("id {id} tidak ada");
            ExitCode::FAILURE
        }
        Err(e) => {
            eprintln!("gembala unpair: {e}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// SEC-50 item 7: the request file holds the pane token, so it is 0600 whatever the umask is.
    #[test]
    fn spool_request_is_private() {
        use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
        let run = std::env::temp_dir().join(format!("gembala-spool-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&run);
        let spool = run.join("spool");
        std::fs::DirBuilder::new().recursive(true).mode(0o700).create(&spool).unwrap();
        let sock = run.join("x.sock");
        let call = std::thread::spawn(move || spool_call(&sock, "tok", "status", &serde_json::json!({})));
        let start = std::time::Instant::now();
        let req = loop {
            let found = std::fs::read_dir(&spool).unwrap().flatten().map(|e| e.path()).find(|p| p.extension().is_some_and(|x| x == "req"));
            if let Some(p) = found {
                break p;
            }
            assert!(start.elapsed() < std::time::Duration::from_secs(5), "no request");
            std::thread::sleep(std::time::Duration::from_millis(20));
        };
        assert_eq!(std::fs::metadata(&req).unwrap().permissions().mode() & 0o777, 0o600);
        std::fs::write(req.with_extension("out"), r#"{"result":1}"#).unwrap();
        std::fs::rename(req.with_extension("out"), req.with_extension("res")).unwrap();
        assert_eq!(call.join().unwrap().unwrap()["result"], 1);
        let _ = std::fs::remove_dir_all(&run);
    }

    /// FR-102: the user's command gets the status line stdin as is; one that doesn't answer in 2 seconds prints nothing.
    #[test]
    fn statusline_perintah_pengguna() {
        assert_eq!(run_statusline("/bin/cat", "{\"a\":1}"), Some("{\"a\":1}".into()));
        let start = std::time::Instant::now();
        assert_eq!(run_statusline("sleep 5; echo lama", "x"), None);
        assert!(start.elapsed() < std::time::Duration::from_secs(4), "batas waktu tidak jalan");
        // a command that prints nothing is not an error
        assert_eq!(run_statusline("/bin/cat >/dev/null", "x"), Some(String::new()));
    }

    /// FR-116 (TECH 73.4)
    #[test]
    fn usage_fields_from_claude_status_line() {
        let f = usage_fields(&serde_json::json!({
            "model": {"id": "claude-opus-5-5", "display_name": "Opus 5.5 with a very long marketing suffix here"},
            "effort": {"level": "xhigh"},
            "context_window": {"total_input_tokens": 84_499, "context_window_size": 200_000},
        }));
        assert_eq!(f["model"], "Opus 5.5 with a very long marketing suff", "max 40");
        assert_eq!((f["effort"].as_str(), f["ctx"].as_u64()), (Some("xhigh"), Some(42)));
        let f = usage_fields(&serde_json::json!({"effort": {"level": "turbo"}, "context_window": {"total_input_tokens": 900, "context_window_size": 100}}));
        assert!(f.get("effort").is_none(), "unknown effort dropped");
        assert_eq!(f["ctx"], 100, "clamped");
        for cw in [serde_json::json!({}), serde_json::json!({"total_input_tokens": 5, "context_window_size": 0})] {
            assert!(usage_fields(&serde_json::json!({"context_window": cw})).is_empty(), "{cw}");
        }
    }

    #[test]
    fn statusline_agy_maps_only_documented_states() {
        assert_eq!(agy_status("working", false), Some("working"));
        assert_eq!(agy_status("tool_use", false), Some("working"));
        assert_eq!(agy_status("reviewing", false), Some("working"));
        assert_eq!(agy_status("idle", false), Some("idle"));
        assert_eq!(agy_status("authenticating", false), None);
        assert_eq!(agy_status("error", false), Some("done"));
        assert_eq!(agy_status("initializing", false), None);
        assert_eq!(agy_status("idle", true), Some("blocked"));
    }
}
