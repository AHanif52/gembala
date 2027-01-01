//! PLAN-CC-PANE phase 2: restricted non-PTY runs, bounded RAM replay and UI-only IPC.
//!
//! Survey: terminal fields were used by attach/write/resize/kill, screen/usage/Telegram
//! watchers, helper/harness delivery, message read/wait, history seeding/logging and
//! turn snapshots. Those callers now guard kind; layout remains opaque JSON and
//! restart/resume belongs to phase 4. Child sessions also participate in peer identity.
//! The existing profile names the executable `commandcode` (`cmd` is its alias).
//! `--print=<prompt>` is equivalent to `-p <prompt>` and prevents optional-argument
//! parsing from treating a prompt such as `--yolo` as an access flag.

use super::*;
use crate::commandcode::{Block, Envelope, Reader, RunResult};
use std::collections::VecDeque;
use std::io::Write;
use std::os::unix::process::CommandExt;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicI32, AtomicBool};
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::Instant;

const RING_MAX: usize = 8 << 20;
const BLOCK_MAX: usize = 256 << 10;
const SNAP_MAX: usize = 8 << 20;
const REQUESTS_MAX: usize = 256;
/// History browsing limits: header-only reads, a bounded transcript and the newest messages of one branch.
const SESSIONS_PAGE: usize = 50;
const HEADER_MAX: u64 = 64 << 10;
const TRANSCRIPT_MAX: u64 = 32 << 20;
const HISTORY_MESSAGES_MAX: usize = 200;
const AGY_FOLDERS_MAX: usize = 200;

#[derive(Clone)]
struct AgySession { id: String, updated_at: u64 }

#[derive(Default)]
pub(super) struct SessionCatalog { path: Option<PathBuf>, folders: HashMap<PathBuf, Vec<AgySession>> }

impl SessionCatalog {
    pub(super) fn load(path: PathBuf) -> Self {
        let folders: Vec<Value> = std::fs::read(&path).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default();
        let folders = folders.into_iter().filter_map(|folder| {
            let cwd = PathBuf::from(folder["cwd"].as_str()?);
            let sessions: Vec<_> = folder["sessions"].as_array()?.iter().filter_map(|s| {
                let id = s["id"].as_str().filter(|id| valid_session_id(id))?;
                Some(AgySession { id:id.into(), updated_at:s["updatedAt"].as_u64().unwrap_or(0) })
            }).take(SESSIONS_PAGE).collect();
            (!sessions.is_empty()).then_some((cwd, sessions))
        }).take(AGY_FOLDERS_MAX).collect();
        Self { path: Some(path), folders }
    }

    fn remember(&mut self, cwd: &Path, id: &str) {
        if !valid_session_id(id) { return; }
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
        let sessions = self.folders.entry(cwd.to_path_buf()).or_default();
        if let Some(session) = sessions.iter_mut().find(|s| s.id == id) { session.updated_at = now; }
        else { sessions.push(AgySession { id:id.into(), updated_at:now }); }
        sessions.sort_by_key(|s| std::cmp::Reverse(s.updated_at));
        sessions.truncate(SESSIONS_PAGE);
        while self.folders.len() > AGY_FOLDERS_MAX {
            let oldest = self.folders.iter().min_by_key(|(_, sessions)| sessions.first().map_or(0, |s| s.updated_at)).map(|(cwd, _)| cwd.clone());
            if let Some(oldest) = oldest { self.folders.remove(&oldest); } else { break; }
        }
        if let Some(path) = &self.path {
            let saved: Vec<_> = self.folders.iter().map(|(cwd, sessions)| json!({"cwd":cwd, "sessions":sessions.iter().map(|s| json!({"id":s.id, "updatedAt":s.updated_at})).collect::<Vec<_>>()})).collect();
            if let Ok(bytes) = serde_json::to_vec(&saved)
                && let Err(error) = crate::config::write_atomic(path, &bytes) {
                    eprintln!("AGY session catalog save failed: {}", error.kind());
            }
        }
    }

    fn sessions(&self, cwd: &Path) -> Vec<Value> {
        self.folders.get(cwd).into_iter().flatten().map(|s| json!({"id":s.id, "updatedAt":s.updated_at})).collect()
    }

    fn contains(&self, cwd: &Path, id: &str) -> bool {
        self.folders.get(cwd).is_some_and(|sessions| sessions.iter().any(|s| s.id == id))
    }
}

pub(super) struct Pane {
    pub(super) agent: String,
    pub(super) pid: AtomicI32,
    pub(super) cwd: PathBuf,
    command: String,
    env: Vec<(String, String)>,
    model: String,
    effort: String,
    closed: AtomicBool,
    worker: Mutex<Option<thread::JoinHandle<()>>>,
    omp: Mutex<Option<SyncSender<OmpCommand>>>,
    data: Mutex<Data>,
    /// Wide access is per pane, RAM only, and only after an explicit UI gate: it dies with the daemon.
    access: Mutex<Access>,
}

enum OmpCommand {
    Run {
        run_id: String,
        prompt: String,
    },
    Abort,
    Answer {
        id: String,
        value: String,
    },
    Switch {
        session: String,
        path: PathBuf,
        reply: SyncSender<Result<Value, &'static str>>,
    },
    History(SyncSender<Result<Value, &'static str>>),
    Stop,
}

type OmpReply = SyncSender<Result<Value, &'static str>>;
type OmpPending = HashMap<String, (String, Option<OmpReply>)>;

enum StreamReader {
    CommandCode(Reader),
    Antigravity(crate::agy::Reader),
}

impl StreamReader {
    fn new(agent: &str) -> Self {
        if agent == "agy" { Self::Antigravity(crate::agy::Reader::default()) } else { Self::CommandCode(Reader::default()) }
    }

    fn feed(&mut self, bytes: &[u8]) -> Result<Vec<Envelope>, String> {
        match self { Self::CommandCode(r) => r.feed(bytes), Self::Antigravity(r) => r.feed(bytes) }
    }

    fn finish(&mut self) -> Result<Vec<Envelope>, String> {
        match self { Self::CommandCode(r) => r.finish(), Self::Antigravity(r) => r.finish() }
    }
}

struct Access {
    mode: &'static str,
    revision: u64,
    /// The cwd and session the grant was made for; a different one means the grant no longer applies.
    cwd: PathBuf,
    session: String,
}

struct Data {
    seq: u64,
    run_id: String,
    /// Session bound to this pane: the next run resumes it explicitly, never the CLI's implicit latest session.
    session: String,
    active: bool,
    cancel: Option<Instant>,
    requests: VecDeque<(String, String)>,
    ring: VecDeque<(Value, usize)>,
    bytes: usize,
    snapshot: Value,
    subscribers: Vec<Sub>,
    /// Transcript file of the bound session and how it looked when this pane last read or wrote it: a different
    /// look later means another process (a terminal `cmd --resume`) continued the session.
    seen: Option<(PathBuf, (u64, u64))>,
}

fn snapshot() -> Value {
    json!({"state":"idle", "access":"restricted", "messages":[], "runs":[], "dropped":0, "text":"", "thinking":"", "tools":{}, "permissions":[], "truncated":false})
}

fn clip(text: &str, cap: usize) -> String {
    let mut end = text.len().min(cap);
    while !text.is_char_boundary(end) { end -= 1; }
    text[..end].to_string()
}

fn omp_truncated(text: &str) -> bool {
    text.contains("[Some lines truncated to ")
}

/// Bound every string before it becomes display state, including nested tool output.
fn bounded(v: &Value) -> Value {
    let value = match v {
        Value::String(s) => json!(clip(s, BLOCK_MAX)),
        Value::Array(a) => Value::Array(a.iter().take(128).map(bounded).collect()),
        Value::Object(o) => Value::Object(o.iter().take(128).map(|(k, v)| (clip(k, 256), bounded(v))).collect()),
        v => v.clone(),
    };
    let text = value.to_string();
    if text.len() > BLOCK_MAX {
        // JSON escaping can expand a byte up to sixfold inside the preview string.
        json!({"truncated":true, "preview":clip(&text, BLOCK_MAX / 6)})
    } else { value }
}

impl Data {
    /// Rolling dedup window: room for one more request id by dropping the oldest, so a long-lived pane never
    /// reaches a permanent `request_limit`.
    fn make_room(&mut self) {
        if self.requests.len() >= REQUESTS_MAX { self.requests.pop_front(); }
    }

    /// Bind the pane to a session id reported by the CLI or picked from history; validation keeps the value usable
    /// as an argument of the next `--resume`.
    fn bind_session(&mut self, id: Option<&str>) {
        if let Some(id) = id.filter(|id| valid_session_id(id)) {
            self.session = id.to_string();
            self.snapshot["sessionId"] = json!(self.session);
        }
    }

    /// The prompt of a run, kept beside `messages` (which only hold agent output) so a resync can show it again.
    /// `from` counts messages ever produced before the run, so evicting old messages doesn't move it.
    fn note_prompt(&mut self, prompt: &str) {
        let from = self.snapshot["dropped"].as_u64().unwrap_or(0) + self.snapshot["messages"].as_array().map_or(0, |m| m.len() as u64);
        let at = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64);
        if let Some(runs) = self.snapshot["runs"].as_array_mut() {
            runs.push(json!({"prompt": clip(prompt, 16 << 10), "at": at, "from": from}));
            if runs.len() > 64 { runs.remove(0); }
        }
    }

    /// Remember the transcript file as it is now (own run finished, or history just read).
    fn stamp_session(&mut self, cwd: &Path) {
        self.seen = scan_sessions(cwd).into_iter().find(|s| s.id == self.session).and_then(|s| Some((s.path.clone(), file_look(&s.path)?)));
    }

    fn emit(&mut self, epoch: &str, id: u64, kind: &str, payload: Value) {
        if kind == "agent" { self.reduce(&payload); }
        self.seq += 1;
        let ev = json!({"pane":id, "epoch":epoch, "runId":self.run_id, "seq":self.seq, "kind":kind, "payload":payload});
        let size = ev.to_string().len();
        while self.bytes + size > RING_MAX {
            let Some((_, n)) = self.ring.pop_front() else { break };
            self.bytes -= n;
        }
        if size <= RING_MAX { self.ring.push_back((ev.clone(), size)); self.bytes += size; }
        let line = line(json!({"event":"cc.event", "params":ev}));
        send_all(&mut self.subscribers, id, line);
    }

    fn reduce(&mut self, event: &Value) {
        if event.to_string().len() > BLOCK_MAX { self.snapshot["truncated"] = json!(true); }
        match event["type"].as_str().unwrap_or_default() {
            "run_start" => {
                self.snapshot["sessionId"] = event["sessionId"].clone();
                if !event["model"].is_null() { self.snapshot["model"] = event["model"].clone(); }
                self.bind_session(event["sessionId"].as_str());
            }
            "message_start" => { self.snapshot["text"] = json!(""); self.snapshot["thinking"] = json!(""); },
            "thinking_start" => self.snapshot["thinking"] = json!(""),
            "text_delta" | "thinking_delta" => {
                let key = if event["type"] == "text_delta" { "text" } else { "thinking" };
                let mut text = self.snapshot[key].as_str().unwrap_or_default().to_string();
                text.push_str(event["delta"].as_str().unwrap_or_default());
                if text.len() > BLOCK_MAX { self.snapshot["truncated"] = json!(true); }
                self.snapshot[key] = json!(clip(&text, BLOCK_MAX));
            }
            "thinking_end" => self.snapshot["thinking"] = bounded(&event["text"]),
            "message_update" | "message_end" => {
                let content = bounded(&event["content"]);
                self.snapshot["content"] = content.clone();
                if event["type"] == "message_end"
                    && let Some(messages) = self.snapshot["messages"].as_array_mut() {
                        messages.push(content);
                        if messages.len() > 64 { messages.remove(0); self.snapshot["dropped"] = json!(self.snapshot["dropped"].as_u64().unwrap_or(0) + 1); }
                        self.snapshot["text"] = json!("");
                        self.snapshot["thinking"] = json!("");
                        self.snapshot["content"] = Value::Null;
                }
            }
            kind if kind.starts_with("tool_") => {
                if let Some(tool) = event["toolCallId"].as_str()
                    && let Some(tools) = self.snapshot["tools"].as_object_mut()
                    && (tools.len() < 128 || tools.contains_key(tool)) {
                            let value = tools.entry(clip(tool, 256)).or_insert_with(|| json!({}));
                            if let (Some(current), Some(update)) = (value.as_object_mut(), bounded(event).as_object()) {
                                current.extend(update.clone());
                            }
                }
            }
            "stream_restart" => {
                self.snapshot["text"] = json!(""); self.snapshot["thinking"] = json!("");
                self.snapshot["content"] = Value::Null;
            }
            _ => {}
        }
        if self.snapshot.to_string().len() > SNAP_MAX {
            let gone = self.snapshot["messages"].as_array().map_or(0, |m| m.len() as u64);
            self.snapshot["dropped"] = json!(self.snapshot["dropped"].as_u64().unwrap_or(0) + gone);
            self.snapshot["messages"] = json!([]);
            self.snapshot["tools"] = json!({});
            self.snapshot["content"] = Value::Null;
            self.snapshot["truncated"] = json!(true);
        }
    }
}

pub(super) fn create(st: &Arc<State>, p: &Value) -> Res {
    let max = st.config.lock().unwrap()["values"]["limits"]["max_panes"].as_u64().unwrap_or(32) as usize;
    if st.panes.lock().unwrap().len() >= max { return Err("max_panes"); }
    let profile_id = p["profile"].as_str().ok_or("bad_params")?;
    let profile = st.profiles.lock().unwrap().iter().find(|x| x.id == profile_id).cloned().ok_or("no_such_profile")?;
    if !matches!(profile.agent.as_str(), "commandcode" | "agy" | "omp") { return Err("wrong_kind"); }
    if p["agent"].as_str().is_some_and(|agent| agent != profile.agent) { return Err("wrong_kind"); }
    // Free-form profile flags/mods could undo restricted access. No shell or secret interpolation.
    if !profile.args.is_empty() || !profile.secret_env.is_empty() || profile.permission != "default" && !(profile.agent == "omp" && profile.permission == "auto") {
        return Err("unsupported_profile");
    }
    let cwd = p["cwd"].as_str().ok_or("bad_params")?;
    let cwd = Path::new(cwd).canonicalize().map_err(|_| "bad_dir")?;
    if !cwd.is_dir() { return Err("bad_dir"); }
    let workspace = p["workspace"].as_str().ok_or("bad_params")?;
    if workspace.len() > 64 { return Err("bad_params"); }
    let (model, effort) = if profile.agent == "omp" { ("", "") } else { model_effort(p)? };
    validate_model_effort(model, effort)?;
    let backend = Pane {
        agent: profile.agent.clone(),
        pid: AtomicI32::new(0), cwd: cwd.clone(), command: profile.command, env: profile.env,
        model: model.into(), effort: effort.into(), closed: AtomicBool::new(false),
        worker: Mutex::new(None),
        omp: Mutex::new(None),
        data: Mutex::new(Data { seq:0, run_id:String::new(), session:String::new(), active:false, cancel:None,
            requests:VecDeque::new(), ring:VecDeque::new(), bytes:0, snapshot:snapshot(), subscribers:Vec::new(), seen:None }),
        access: Mutex::new(Access { mode:"restricted", revision:0, cwd:cwd.clone(), session:String::new() }),
    };
    if profile.agent == "omp" {
        backend.access.lock().unwrap().mode = "always-ask";
        backend.data.lock().unwrap().snapshot["access"] = json!("always-ask");
    }
    let key = new_secret().map_err(|_| "io")?[..16].to_string();
    let agent = backend.agent.clone();
    let pane = Arc::new(make_pane(st, p, PaneKind::Structured(Box::new(backend)), agent.clone(), key));
    let id = st.next.fetch_add(1, Ordering::Relaxed);
    let name = pane.name.lock().unwrap().clone();
    st.panes.lock().unwrap().insert(id, pane);
    Ok(json!({"pane":id, "name":name, "kind":if agent == "commandcode" { "commandcode" } else { "structured" }, "agent":agent, "access":if agent == "omp" { "always-ask" } else { "restricted" }}))
}

pub(super) fn backend(pane: &super::Pane) -> Result<&Pane, &'static str> {
    match &pane.kind { PaneKind::Structured(cc) => Ok(cc), _ => Err("wrong_kind") }
}

pub(super) fn info(pane: &super::Pane) -> Res {
    let cc = backend(pane)?;
    let d = cc.data.lock().unwrap();
    let access = cc.access.lock().unwrap();
    Ok(json!({"kind":if cc.agent == "commandcode" { "commandcode" } else { "structured" }, "agent":cc.agent, "access":access.mode, "access_revision":access.revision,
        "pane_name":*pane.name.lock().unwrap(), "status":*pane.status.lock().unwrap(),
        "busy":d.active, "cwd":cc.cwd, "pid":cc.pid.load(Ordering::Acquire),
        "session": if d.session.is_empty() { Value::Null } else { json!(d.session) },
        "runId":d.run_id, "aliases":*pane.aliases.lock().unwrap()}))
}

pub(super) fn attach(st: &State, p: &Value, conn: u64, tx: &SyncSender<String>, lagging: &Arc<Mutex<Vec<u64>>>) -> Res {
    let pane = st.pane(p)?;
    let cc = backend(&pane)?;
    let mut d = cc.data.lock().unwrap();
    let after = p["afterSeq"].as_u64();
    if cc.closed.load(Ordering::Acquire) { return Err("no_such_pane"); }
    let gap = after.is_some_and(|seq| seq > d.seq || d.ring.front().is_some_and(|(e, _)| seq.saturating_add(1) < e["seq"].as_u64().unwrap_or(0)));
    let replay: Vec<_> = d.ring.iter().filter(|(e, _)| after.is_some_and(|seq| e["seq"].as_u64().unwrap_or(0) > seq)).map(|(e, _)| e.clone()).collect();
    d.subscribers.retain(|s| s.conn != conn);
    d.subscribers.push(Sub { conn, tx:tx.clone(), lagging:lagging.clone() });
    Ok(json!({"epoch":st.boot, "snapshot":d.snapshot, "throughSeq":d.seq, "gap":gap, "events":replay}))
}

/// TECH 76.8: what a message decides on: `working` while a run goes, else the pane's last state (a fresh pane = idle),
/// and whether access is wide (yolo). `None` = not a structured pane.
pub(super) fn msg_state(pane: &super::Pane) -> Option<(&'static str, bool)> {
    let cc = backend(pane).ok()?;
    if cc.closed.load(Ordering::Acquire) { return None; }
    let busy = cc.data.lock().unwrap().active;
    let wide = cc.access.lock().unwrap().mode == "yolo";
    let s = *pane.status.lock().unwrap();
    Some((if busy { "working" } else if matches!(s, "done" | "idle") { s } else { "idle" }, wide))
}

/// TECH 76.8: the last run's answer: the agent's text after the last prompt, redacted like the phone's chat
pub(super) fn last_answer(pane: &super::Pane) -> String {
    let Ok(Value::Array(rows)) = chat(pane) else { return String::new() };
    let start = rows.iter().rposition(|r| r["who"] == "me").map_or(0, |i| i + 1);
    rows[start..].iter().filter(|r| r["who"] == "agent").filter_map(|r| r["text"].as_str()).collect::<Vec<_>>().join("\n\n")
}

/// the pane's status through the daemon's `set_status` (pane.status event, Telegram, phone); never with `data` locked, since
/// Telegram's done card reads the conversation. agy starts with no status (`make_pane`), which `set_status` would skip.
fn set_status(st: &State, id: u64, pane: &super::Pane, status: &'static str) {
    { let mut s = pane.status.lock().unwrap(); if s.is_empty() { *s = "idle"; } }
    super::set_status(st, id, pane, status, None);
}

/// the request id of the run that just ended (a message id when a message started it)
fn ended_request(d: &Data) -> Option<String> {
    d.requests.iter().find(|(_, run)| *run == d.run_id).map(|(req, _)| req.clone())
}

/// FR-123: the conversation as plain rows for the phone: each run's prompt, then the agent's text and tool names
pub(super) fn chat(pane: &super::Pane) -> Res {
    let d = backend(pane)?.data.lock().unwrap();
    let s = &d.snapshot;
    let clean = |t: &str| crate::git::redact(&telegram::mask_secrets(&clip(t, 8000)));
    let mut runs = s["runs"].as_array().into_iter().flatten().peekable();
    let first = s["dropped"].as_u64().unwrap_or(0);
    let mut rows = Vec::new();
    let messages = s["messages"].as_array().map_or(&[][..], Vec::as_slice);
    for i in 0..=messages.len() {
        while let Some(r) = runs.next_if(|r| r["from"].as_u64().unwrap_or(0) <= first + i as u64) {
            rows.push(json!({"who": "me", "text": clean(r["prompt"].as_str().unwrap_or_default()), "at": r["at"].as_u64().map(|ms| ms / 1000)}));
        }
        for b in messages.get(i).and_then(Value::as_array).into_iter().flatten() {
            match b["type"].as_str() {
                Some("text") => rows.push(json!({"who": "agent", "text": clean(b["text"].as_str().unwrap_or_default()), "at": null})),
                Some("tool_use") => rows.push(json!({"who": "tool", "text": b["name"], "at": null})),
                _ => {}
            }
        }
    }
    if let Some(t) = s["text"].as_str().filter(|t| !t.is_empty()) {
        rows.push(json!({"who": "agent", "text": clean(t), "at": null}));
    }
    Ok(json!(rows.split_off(rows.len().saturating_sub(120))))
}

pub(super) fn detach(st: &State, p: &Value, conn: u64) -> Res {
    let pane = st.pane(p)?;
    backend(&pane)?.data.lock().unwrap().subscribers.retain(|s| s.conn != conn);
    Ok(json!({"ok":true}))
}

pub(super) fn unsubscribe(st: &State, conn: u64) {
    let panes: Vec<_> = st.panes.lock().unwrap().values().cloned().collect();
    for pane in panes {
        if let Ok(cc) = backend(&pane) { cc.data.lock().unwrap().subscribers.retain(|s| s.conn != conn); }
    }
}

pub(super) fn run(st: &Arc<State>, p: &Value) -> Res {
    let id = p["pane"].as_u64().ok_or("bad_params")?;
    let pane = st.pane(p)?;
    let cc = backend(&pane)?;
    let request = p["requestId"].as_str().filter(|s| !s.is_empty() && s.len() <= 128).ok_or("bad_params")?;
    let prompt = p["prompt"].as_str().filter(|s| !s.is_empty() && !s.contains('\0')).ok_or("bad_params")?;
    if cc.cwd.canonicalize().ok().as_ref() != Some(&cc.cwd) { return Err("bad_dir"); }
    if p.as_object().is_none_or(|o| o.keys().any(|k| !["pane", "requestId", "prompt", "model", "effort"].contains(&k.as_str()))) {
        return Err("bad_params");
    }
    if cc.agent == "omp" { return run_omp(st, id, &pane, request, prompt); }
    let (model, effort) = model_effort(p)?;
    validate_model_effort(model, effort)?;
    // A daemon started by launchd has no Homebrew PATH; `cmd` is `#!/usr/bin/env node`. Taken before any lock (first call runs a shell).
    let path = [profile::user_path(), std::env::var("PATH").ok()].into_iter().flatten().collect::<Vec<_>>().join(":");
    let mut worker = cc.worker.lock().unwrap();
    let mut d = cc.data.lock().unwrap();
    if cc.closed.load(Ordering::Acquire) { return Err("no_such_pane"); }
    if let Some((_, run)) = d.requests.iter().find(|(r, _)| r == request) { return Ok(json!({"runId":run})); }
    if d.active { return Err("busy"); }
    // Dedup window: a retried id stays idempotent while it is one of the last REQUESTS_MAX runs.
    d.make_room();
    // A pane keeps one conversation: the next run resumes the bound session explicitly.
    let resume = (!d.session.is_empty()).then(|| d.session.clone());
    // Wide access only while a UI grant still covers this folder and the bound session.
    let (yolo, plan) = {
        let mut access = cc.access.lock().unwrap();
        let valid = access.mode == "yolo" && access.cwd == cc.cwd
            && (access.session.is_empty() || access.session == d.session);
        if access.mode == "yolo" && !valid {
            // The folder or session moved under the grant: it no longer applies, and the UI must ask again.
            access.mode = "restricted"; access.session.clear(); access.revision += 1;
        }
        (valid, access.mode == "plan")
    };
    // Never join while holding data: the worker completes its final state under that lock.
    drop(d);
    if let Some(old) = worker.take() { let _ = old.join(); }
    let mut d = cc.data.lock().unwrap();
    let run_id = new_secret().map_err(|_| "io")?;
    let mut cmd = Command::new(&st.hooks.exe);
    cmd.args(["jail", "--", &cc.command]);
    if cc.agent == "agy" {
        cmd.args(["-p=", "--input-format", "stream-json", "--output-format", "stream-json"])
            .args(profile::agy_structured_flags(&st.hooks));
        if !model.is_empty() || !cc.model.is_empty() { cmd.args(["--model", if model.is_empty() { &cc.model } else { model }]); }
        if !effort.is_empty() || !cc.effort.is_empty() { cmd.args(["--effort", if effort.is_empty() { &cc.effort } else { effort }]); }
    } else {
        cmd.arg(format!("--print={prompt}")).args(["--output-format", "json"]);
        cmd.args(runner::flags("commandcode", if model.is_empty() { &cc.model } else { model }, if effort.is_empty() { &cc.effort } else { effort }, None));
    }
    // `--resume <id>`, never `--continue`: the id is the pane's own conversation, not "the latest in this cwd".
    if let Some(session) = &resume {
        cmd.arg(if cc.agent == "agy" { "--conversation" } else { "--resume" }).arg(session);
    }
    cmd.args(access_flags(&cc.agent, yolo, plan));
    pty::scrub_env(&mut cmd);
    cmd.env("PATH", path).envs(cc.env.iter().cloned()).current_dir(&cc.cwd)
        .stdin(if cc.agent == "agy" { Stdio::piped() } else { Stdio::null() }).stdout(Stdio::piped()).stderr(Stdio::piped());
    unsafe { cmd.pre_exec(|| { pty::oom_first(); if libc::setsid() == -1 { Err(io::Error::last_os_error()) } else { Ok(()) } }); }
    // hello/pane_of_pid holds the same registry lock. Publish SID before the child can authenticate.
    let panes = st.panes.lock().unwrap();
    let mut child = cmd.spawn().map_err(|_| "spawn_failed")?;
    if cc.agent == "agy" {
        let input = json!({"event":"user", "message":{"content":prompt}}).to_string() + "\n";
        child.stdin.take().ok_or("spawn_failed")?.write_all(input.as_bytes()).map_err(|_| "spawn_failed")?;
    }
    let pid = child.id() as i32;
    if nonblocking(&child).is_err() {
        unsafe { libc::killpg(pid, libc::SIGKILL); }
        let _ = child.wait();
        return Err("io");
    }
    cc.pid.store(pid, Ordering::Release);
    drop(panes);
    d.active = true; d.cancel = None; d.run_id = run_id.clone();
    d.note_prompt(prompt);
    d.snapshot["text"] = json!(""); d.snapshot["thinking"] = json!("");
    d.snapshot["content"] = Value::Null; d.snapshot["result"] = Value::Null;
    d.snapshot["diagnostic"] = Value::Null; d.snapshot["stderr"] = json!("");
    d.snapshot["state"] = json!("working"); d.snapshot["runId"] = json!(run_id);
    d.snapshot["access"] = json!(access_state(yolo, plan));
    d.snapshot["exitCode"] = Value::Null;
    d.requests.push_back((request.into(), run_id.clone()));
    d.emit(&st.boot, id, "state", json!({"state":"working", "access": access_state(yolo, plan)}));
    drop(d);
    set_status(st, id, &pane, "working");
    let state = st.clone(); let running = pane.clone();
    *worker = Some(thread::spawn(move || pump(&state, id, &running, child)));
    Ok(json!({"runId":run_id}))
}

fn omp_args(cwd: &Path, mode: &str, session: &str) -> Vec<String> {
    let mut args = vec![
        "--mode".into(),
        "rpc".into(),
        "--cwd".into(),
        cwd.to_string_lossy().into_owned(),
        "--approval-mode".into(),
        match mode {
            "yolo" => "yolo",
            "write" => "write",
            _ => "always-ask",
        }
        .into(),
    ];
    if !session.is_empty() {
        args.extend(["--resume".into(), session.into()]);
    }
    args
}

fn omp_write(child: &mut Child, line: &str) -> io::Result<()> {
    let input = child
        .stdin
        .as_mut()
        .ok_or_else(|| io::Error::other("omp stdin closed"))?;
    input.write_all(line.as_bytes())?;
    input.write_all(b"\n")?;
    input.flush()
}

fn omp_command(
    child: &mut Child,
    line_id: &mut u64,
    pending: &mut OmpPending,
    name: &str,
    wire: String,
    reply: Option<SyncSender<Result<Value, &'static str>>>,
) -> io::Result<()> {
    *line_id += 1;
    let key = format!("g{line_id}");
    pending.insert(key, (name.into(), reply));
    omp_write(child, &wire)
}

fn run_omp(st: &Arc<State>, id: u64, pane: &Arc<super::Pane>, request: &str, prompt: &str) -> Res {
    let cc = backend(pane)?;
    let mut worker = cc.worker.lock().unwrap();
    let mut d = cc.data.lock().unwrap();
    if cc.closed.load(Ordering::Acquire) {
        return Err("no_such_pane");
    }
    if let Some((_, run)) = d.requests.iter().find(|(r, _)| r == request) {
        return Ok(json!({"runId":run}));
    }
    if d.active {
        return Err("busy");
    }
    d.make_room();
    let run_id = new_secret().map_err(|_| "io")?;
    let mode = cc.access.lock().unwrap().mode;
    if cc.omp.lock().unwrap().is_none() {
        if let Some(old) = worker.take() {
            let _ = old.join();
        }
        let path = [profile::user_path(), std::env::var("PATH").ok()]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(":");
        let mut cmd = Command::new(&st.hooks.exe);
        cmd.args(["jail", "--", &cc.command])
            .args(omp_args(&cc.cwd, mode, &d.session));
        pty::scrub_env(&mut cmd);
        cmd.env("PATH", path)
            .envs(cc.env.iter().cloned())
            .current_dir(&cc.cwd)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        unsafe {
            cmd.pre_exec(|| {
                pty::oom_first();
                if libc::setsid() == -1 {
                    Err(io::Error::last_os_error())
                } else {
                    Ok(())
                }
            });
        }
        let panes = st.panes.lock().unwrap();
        let mut child = cmd.spawn().map_err(|_| "spawn_failed")?;
        let pid = child.id() as i32;
        if nonblocking(&child).is_err() {
            unsafe {
                libc::killpg(pid, libc::SIGKILL);
            }
            let _ = child.wait();
            return Err("io");
        }
        cc.pid.store(pid, Ordering::Release);
        drop(panes);
        let (tx, rx) = sync_channel(64);
        *cc.omp.lock().unwrap() = Some(tx);
        let state = st.clone();
        let running = pane.clone();
        *worker = Some(thread::spawn(move || {
            omp_pump(state, id, running, child, rx)
        }));
    }
    let tx = cc.omp.lock().unwrap().clone().ok_or("spawn_failed")?;
    d.active = true;
    d.cancel = None;
    d.run_id = run_id.clone();
    d.note_prompt(prompt);
    d.snapshot["text"] = json!("");
    d.snapshot["thinking"] = json!("");
    d.snapshot["result"] = Value::Null;
    d.snapshot["state"] = json!("working");
    d.snapshot["runId"] = json!(run_id);
    d.snapshot["access"] = json!(mode);
    d.requests.push_back((request.into(), run_id.clone()));
    d.emit(
        &st.boot,
        id,
        "state",
        json!({"state":"working", "access":mode}),
    );
    drop(d);
    set_status(st, id, pane, "working");
    tx.send(OmpCommand::Run {
        run_id: run_id.clone(),
        prompt: prompt.into(),
    })
    .map_err(|_| "spawn_failed")?;
    Ok(json!({"runId":run_id}))
}

fn omp_pump(
    st: Arc<State>,
    id: u64,
    pane: Arc<super::Pane>,
    mut child: Child,
    rx: Receiver<OmpCommand>,
) {
    use crate::omp_rpc::{Delta, Frame, Reader as OmpReader};
    let Ok(cc) = backend(&pane) else {
        let _ = child.kill();
        let _ = child.wait();
        return;
    };
    let mut reader = OmpReader::default();
    let mut pending = OmpPending::new();
    let mut line_id = 0u64;
    let mut buf = [0u8; 16 * 1024];
    let mut ready = false;
    let mut pending_prompt: Option<String> = None;
    let mut pending_history: Vec<OmpReply> = Vec::new();
    let mut pending_switch: Vec<(String, PathBuf, OmpReply)> = Vec::new();
    let mut error = None;
    let mut stderr = Vec::new();
    let mut out_eof = false;
    let mut err_eof = false;
    let mut usage = json!({});
    loop {
        match rx.try_recv() {
            Ok(OmpCommand::Stop) => {
                let _ = child.kill();
                break;
            }
            Ok(OmpCommand::Run { run_id: r, prompt }) => {
                let _ = r;
                if ready {
                    let key = format!("g{}", line_id + 1);
                    if let Err(e) = omp_command(
                        &mut child,
                        &mut line_id,
                        &mut pending,
                        "prompt",
                        crate::omp_rpc::prompt(&key, &prompt),
                        None,
                    ) {
                        error = Some(e.to_string());
                    }
                } else {
                    pending_prompt = Some(prompt);
                }
            }
            Ok(OmpCommand::Abort) => {
                let key = format!("g{}", line_id + 1);
                if let Err(e) = omp_command(
                    &mut child,
                    &mut line_id,
                    &mut pending,
                    "abort",
                    crate::omp_rpc::abort(&key),
                    None,
                ) {
                    error = Some(e.to_string());
                }
            }
            Ok(OmpCommand::Answer {
                id: request_id,
                value,
            }) => {
                let _ = omp_write(
                    &mut child,
                    &crate::omp_rpc::ui_response(&request_id, &value),
                );
                let mut d = cc.data.lock().unwrap();
                d.snapshot["permissions"] = Value::Array(
                    d.snapshot["permissions"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter(|v| v["id"] != request_id)
                        .cloned()
                        .collect(),
                );
                d.emit(&st.boot, id, "permission_done", json!({"id":request_id}));
            }
            Ok(OmpCommand::History(reply)) => {
                if ready {
                    let key = format!("g{}", line_id + 1);
                    let _ = omp_command(
                        &mut child,
                        &mut line_id,
                        &mut pending,
                        "get_messages",
                        crate::omp_rpc::get_messages(&key),
                        Some(reply),
                    );
                } else {
                    pending_history.push(reply);
                }
            }
            Ok(OmpCommand::Switch {
                session,
                path,
                reply,
            }) => {
                if ready {
                    let key = format!("g{}", line_id + 1);
                    let _ = omp_command(
                        &mut child,
                        &mut line_id,
                        &mut pending,
                        "switch_session",
                        crate::omp_rpc::switch_session(&key, &path.to_string_lossy()),
                        Some(reply),
                    );
                } else {
                    pending_switch.push((session, path, reply));
                }
            }
            Err(TryRecvError::Disconnected) => {
                let _ = child.kill();
                break;
            }
            Err(TryRecvError::Empty) => {}
        }
        if !out_eof {
            match child.stdout.as_mut().map(|o| o.read(&mut buf)) {
                Some(Ok(n)) if n > 0 => match reader.feed(&buf[..n]) {
                    Ok(frames) => {
                        for frame in frames {
                            match frame {
                                Frame::Ready(r) => {
                                    if r.protocol != crate::omp_rpc::PROTOCOL {
                                        error = Some("unsupported omp RPC protocol".into());
                                    } else {
                                        ready = true;
                                        let key = format!("g{}", line_id + 1);
                                        let _ = omp_command(
                                            &mut child,
                                            &mut line_id,
                                            &mut pending,
                                            "get_state",
                                            crate::omp_rpc::get_state(&key),
                                            None,
                                        );
                                    }
                                }
                                Frame::Response {
                                    id: response_id,
                                    command,
                                    ok,
                                    data,
                                    error: message,
                                } => {
                                    if let Some((expected, reply)) = pending.remove(&response_id) {
                                        let result = if !ok || expected != command {
                                            Err("omp_rpc_error")
                                        } else {
                                            Ok(data.clone())
                                        };
                                        if let Some(reply) = reply {
                                            let _ = reply.send(result);
                                        }
                                        if command == "get_state"
                                            && ok
                                            && let Ok(state) = crate::omp_rpc::state(&data)
                                        {
                                            let mut d = cc.data.lock().unwrap();
                                            d.bind_session(Some(&state.session_id));
                                            d.snapshot["model"] = json!(
                                                state.model.clone().unwrap_or_else(|| "—".into())
                                            );
                                            d.snapshot["effort"] =
                                                json!(state.thinking.unwrap_or_else(|| "—".into()));
                                            d.snapshot["context"] =
                                                json!(state.context.map(|c| c.tokens));
                                            d.snapshot["sessionId"] = json!(state.session_id);
                                            if let Some(name) = data["sessionName"]
                                                .as_str()
                                                .filter(|n| !n.is_empty())
                                            {
                                                st.omp_titles.lock().unwrap().insert(
                                                    (cc.cwd.clone(), state.session_id.clone()),
                                                    name.chars().take(200).collect(),
                                                );
                                            }
                                            d.emit(&st.boot, id, "agent", json!({"type":"run_start", "sessionId":state.session_id, "model":state.model}));
                                        }
                                        if command == "get_state"
                                            && let Some(prompt) = pending_prompt.take()
                                        {
                                            let key = format!("g{}", line_id + 1);
                                            if let Err(e) = omp_command(
                                                &mut child,
                                                &mut line_id,
                                                &mut pending,
                                                "prompt",
                                                crate::omp_rpc::prompt(&key, &prompt),
                                                None,
                                            ) {
                                                error = Some(e.to_string());
                                            }
                                        }
                                        if command == "get_state" {
                                            for (session, path, reply) in pending_switch.drain(..) {
                                                let key = format!("g{}", line_id + 1);
                                                let _ = session;
                                                let _ = omp_command(
                                                    &mut child,
                                                    &mut line_id,
                                                    &mut pending,
                                                    "switch_session",
                                                    crate::omp_rpc::switch_session(
                                                        &key,
                                                        &path.to_string_lossy(),
                                                    ),
                                                    Some(reply),
                                                );
                                            }
                                            for reply in pending_history.drain(..) {
                                                let key = format!("g{}", line_id + 1);
                                                let _ = omp_command(
                                                    &mut child,
                                                    &mut line_id,
                                                    &mut pending,
                                                    "get_messages",
                                                    crate::omp_rpc::get_messages(&key),
                                                    Some(reply),
                                                );
                                            }
                                        }
                                        if !ok {
                                            error =
                                                Some(message.unwrap_or_else(|| {
                                                    "omp command failed".into()
                                                }));
                                        }
                                    }
                                }
                                Frame::UiRequest {
                                    id: request_id,
                                    method,
                                    title,
                                    options,
                                } => {
                                    if method == "select" {
                                        let mut d = cc.data.lock().unwrap();
                                        let p = json!({"id":request_id, "title":title, "options":options});
                                        if let Some(a) = d.snapshot["permissions"].as_array_mut() {
                                            a.push(p);
                                        }
                                        d.emit(&st.boot, id, "permission", json!({"id":request_id, "title":title, "options":options}));
                                    }
                                }
                                Frame::Delta(Delta::Text(delta)) => {
                                    cc.data.lock().unwrap().emit(
                                        &st.boot,
                                        id,
                                        "agent",
                                        json!({"type":"text_delta", "delta":delta}),
                                    );
                                }
                                Frame::Delta(Delta::Thinking(delta)) => {
                                    cc.data.lock().unwrap().emit(
                                        &st.boot,
                                        id,
                                        "agent",
                                        json!({"type":"thinking_delta", "delta":delta}),
                                    );
                                }
                                Frame::Delta(Delta::ToolCallStart) => {}
                                Frame::Delta(Delta::ToolCallEnd {
                                    id: tool,
                                    name,
                                    args,
                                }) => {
                                    cc.data.lock().unwrap().emit(&st.boot, id, "agent", json!({"type":"tool_queued", "toolCallId":tool, "toolName":name, "input":args}));
                                }
                                Frame::ToolStart {
                                    id: tool,
                                    name,
                                    args,
                                } => {
                                    cc.data.lock().unwrap().emit(&st.boot, id, "agent", json!({"type":"tool_running", "toolCallId":tool, "toolName":name, "input":args}));
                                }
                                Frame::ToolEnd {
                                    id: tool,
                                    name,
                                    is_error,
                                    text,
                                    details,
                                } => {
                                    let mut event = json!({"type":if is_error {"tool_errored"} else {"tool_completed"}, "toolCallId":tool, "toolName":name, "error":text, "result":text});
                                    if omp_truncated(&text) { event["note"] = json!("omp.truncated"); }
                                    if name == "edit" && details["op"] == "update" {
                                        event["input"] = json!({"path":details["path"], "old_string":details["oldText"], "new_string":details["newText"]});
                                    }
                                    cc.data.lock().unwrap().emit(&st.boot, id, "agent", event);
                                }
                                Frame::MessageEnd(message) if message.role == "assistant" => {
                                    if let Some(u) = message.usage {
                                        usage = json!({"inputTokens":u.input, "outputTokens":u.output, "cacheReadTokens":u.cache_read, "cacheWriteTokens":u.cache_write});
                                        cc.data.lock().unwrap().snapshot["usage"] = usage.clone();
                                    }
                                }
                                Frame::PromptResult { status, .. } => {
                                    let state = if status == "completed" {
                                        "done"
                                    } else if status == "aborted" {
                                        "interrupted"
                                    } else {
                                        "error"
                                    };
                                    let mut d = cc.data.lock().unwrap();
                                    d.snapshot["state"] = json!(state);
                                    d.snapshot["exitCode"] =
                                        json!(if state == "done" { 0 } else { 130 });
                                    d.snapshot["result"] = json!({"subtype":state, "usage":usage});
                                    d.active = false;
                                    d.cancel = None;
                                    d.emit(&st.boot, id, "result", json!({"usage":{"inputTokens":usage["inputTokens"], "outputTokens":usage["outputTokens"], "cacheReadTokens":usage["cacheReadTokens"], "cacheWriteTokens":usage["cacheWriteTokens"]}, "durationMs":null, "usageCumulative":true}));
                                    let exit_code = d.snapshot["exitCode"].clone();
                                    d.emit(
                                        &st.boot,
                                        id,
                                        "state",
                                        json!({"state":state, "exitCode":exit_code}),
                                    );
                                    let request = ended_request(&d);
                                    drop(d);
                                    set_status(&st, id, &pane, if state == "done" { "done" } else { "idle" });
                                    super::structured_done(&st, id, request, state == "done");
                                    let key = format!("g{}", line_id + 1);
                                    let _ = omp_command(
                                        &mut child,
                                        &mut line_id,
                                        &mut pending,
                                        "get_state",
                                        crate::omp_rpc::get_state(&key),
                                        None,
                                    );
                                }
                                _ => {}
                            }
                        }
                    }
                    Err(e) => error = Some(e),
                },
                Some(Err(ref e))
                    if e.kind() == io::ErrorKind::WouldBlock
                        || e.kind() == io::ErrorKind::Interrupted => {}
                Some(Ok(0)) | None => out_eof = true,
                Some(Ok(_)) => {}
                Some(Err(_)) => out_eof = true,
            }
        }
        if !err_eof {
            match child.stderr.as_mut().map(|e| e.read(&mut buf)) {
                Some(Ok(0)) | None => err_eof = true,
                Some(Ok(n)) => {
                    let left = BLOCK_MAX.saturating_sub(stderr.len());
                    stderr.extend_from_slice(&buf[..n.min(left)]);
                }
                Some(Err(ref e))
                    if e.kind() == io::ErrorKind::WouldBlock
                        || e.kind() == io::ErrorKind::Interrupted => {}
                Some(Err(_)) => err_eof = true,
            }
        }
        if error.is_some() {
            let _ = child.kill();
        }
        if out_eof && err_eof {
            break;
        }
        thread::sleep(Duration::from_millis(2));
    }
    let _ = child.wait();
    cc.pid.store(0, Ordering::Release);
    *cc.omp.lock().unwrap() = None;
    let mut d = cc.data.lock().unwrap();
    if d.active {
        let state = if d.cancel.is_some() {
            "interrupted"
        } else {
            "error"
        };
        d.snapshot["state"] = json!(state);
        d.snapshot["diagnostic"] = json!(error.or_else(|| Some("omp RPC process exited".into())));
        d.snapshot["stderr"] = json!(clip(
            &telegram::mask_secrets(&String::from_utf8_lossy(&stderr)),
            BLOCK_MAX
        ));
        d.active = false;
        d.emit(
            &st.boot,
            id,
            "state",
            json!({"state":state,"exitCode":null}),
        );
        let request = ended_request(&d);
        drop(d);
        set_status(&st, id, &pane, "idle");
        super::structured_done(&st, id, request, false);
    }
}

fn access_flags(agent: &str, yolo: bool, plan: bool) -> Vec<&'static str> {
    match agent {
        "agy" if yolo => vec!["--mode", "accept-edits"],
        "agy" if plan => vec!["--mode", "plan"],
        "agy" => vec![],
        _ if yolo => vec!["--yolo"],
        _ => vec![],
    }
}

fn access_state(yolo: bool, plan: bool) -> &'static str {
    if yolo { "yolo" } else if plan { "plan" } else { "restricted" }
}

fn nonblocking(child: &Child) -> io::Result<()> {
    let stdout = child.stdout.as_ref().ok_or_else(|| io::Error::other("missing stdout"))?;
    let stderr = child.stderr.as_ref().ok_or_else(|| io::Error::other("missing stderr"))?;
    for fd in [stdout.as_raw_fd(), stderr.as_raw_fd()] {
        let flags = unsafe { libc::fcntl(fd, libc::F_GETFL) };
        if flags < 0 || unsafe { libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK) } < 0 { return Err(io::Error::last_os_error()); }
    }
    Ok(())
}

pub(super) fn cancel(st: &State, p: &Value) -> Res {
    let pane = st.pane(p)?;
    let cc = backend(&pane)?;
    let mut d = cc.data.lock().unwrap();
    if p["runId"].as_str().is_none_or(|id| id != d.run_id) || d.run_id.is_empty() { return Err("stale_run"); }
    if d.active && d.cancel.is_none() {
        d.cancel = Some(Instant::now());
        if cc.agent == "omp" && let Some(tx) = cc.omp.lock().unwrap().as_ref() { let _ = tx.send(OmpCommand::Abort); }
    }
    Ok(json!({"accepted":true}))
}

pub(super) fn answer(st: &State, p: &Value) -> Res {
    let pane = st.pane(p)?;
    let cc = backend(&pane)?;
    if cc.agent != "omp" || p.as_object().is_none_or(|o| o.keys().any(|k| !["pane", "id", "value"].contains(&k.as_str()))) { return Err("bad_params"); }
    let id = p["id"].as_str().filter(|s| !s.is_empty() && s.len() <= 128).ok_or("bad_params")?;
    let value = p["value"].as_str().filter(|s| matches!(*s, "Approve" | "Approve write for this session" | "Deny")).ok_or("bad_params")?;
    let d = cc.data.lock().unwrap();
    if !d.snapshot["permissions"].as_array().is_some_and(|a| a.iter().any(|r| r["id"] == id && r["options"].as_array().is_some_and(|opts| opts.iter().any(|x| x == value)))) { return Err("stale_request"); }
    drop(d);
    cc.omp.lock().unwrap().as_ref().ok_or("not_running")?.send(OmpCommand::Answer { id:id.into(), value:value.into() }).map_err(|_| "not_running")?;
    Ok(json!({"accepted":true}))
}

/// `cc.access`: the UI gate. Wide access is a grant held by the daemon for this pane, never an argument of `cc.run`;
/// only the UI channel reaches this (SEC-20). `revision` rejects a stale dialog, and revoking stops a live run first.
pub(super) fn access(st: &State, p: &Value) -> Res {
    let id = p["pane"].as_u64().ok_or("bad_params")?;
    let pane = st.pane(p)?;
    let cc = backend(&pane)?;
    if p.as_object().is_none_or(|o| o.keys().any(|k| !["pane", "mode", "gateId", "revision"].contains(&k.as_str()))) {
        return Err("bad_params");
    }
    let mode = p["mode"].as_str().filter(|m| matches!(*m, "restricted" | "always-ask" | "write" | "yolo" | "plan")).ok_or("bad_params")?;
    if mode == "plan" && cc.agent != "agy" || matches!(mode, "always-ask" | "write") && cc.agent != "omp" { return Err("bad_params"); }
    let revision = p["revision"].as_u64().ok_or("bad_params")?;
    let mut d = cc.data.lock().unwrap();
    let mut access = cc.access.lock().unwrap();
    if access.revision != revision { return Err("stale_revision"); }
    if mode == "yolo" {
        // The gate itself lives in the UI: the daemon only records the answered dialog and its scope.
        if p["gateId"].as_str().filter(|g| !g.is_empty() && g.len() <= 128).is_none() { return Err("bad_gate"); }
        access.mode = "yolo";
        access.cwd = cc.cwd.clone();
        access.session = d.session.clone();
    } else {
        // Revoking applies to the running request too, not just the next one.
        if d.active && d.cancel.is_none() { d.cancel = Some(Instant::now()); }
        access.mode = match mode { "always-ask" => "always-ask", "write" => "write", "plan" => "plan", _ => "restricted" };
        access.session.clear();
    }
    access.revision += 1;
    let out = json!({"mode":access.mode, "revision":access.revision, "cwd":access.cwd,
        "session": if access.session.is_empty() { Value::Null } else { json!(access.session) }});
    d.snapshot["access"] = json!(access.mode);
    drop(access);
    d.emit(&st.boot, id, "state", json!({"access":out["mode"], "revision":out["revision"]}));
    drop(d);
    if cc.agent == "omp" {
        if let Some(tx) = cc.omp.lock().unwrap().take() { let _ = tx.send(OmpCommand::Stop); }
        if let Some(worker) = cc.worker.lock().unwrap().take() { let _ = worker.join(); }
    }
    Ok(out)
}

fn valid_session_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 80 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

struct SessionFile {
    id: String,
    path: PathBuf,
    updated: u64,
    title: Option<String>,
    unsupported: bool,
}

fn omp_sessions(st: &State, cwd: &Path) -> Vec<Value> {
    let Some(home) = std::env::var_os("HOME").map(PathBuf::from) else {
        return Vec::new();
    };
    let slug = |p: &Path| p.to_string_lossy().trim_matches('/').replace('/', "-");
    let dir = match cwd.strip_prefix(&home) {
        Ok(r) if r.as_os_str().is_empty() => "----".into(),
        Ok(r) => format!("-{}", slug(r)),
        Err(_) => format!("--{}--", slug(cwd)),
    };
    let Ok(entries) = std::fs::read_dir(home.join(".omp/agent/sessions").join(dir)) else {
        return Vec::new();
    };
    let mut rows = entries
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            let stem = name.strip_suffix(".jsonl")?;
            let (_, id) = stem.split_once('_')?;
            if !valid_session_id(id) {
                return None;
            }
            let updated = entry
                .metadata()
                .ok()?
                .modified()
                .ok()?
                .duration_since(std::time::UNIX_EPOCH)
                .ok()?
                .as_secs();
            Some((updated, id.to_string()))
        })
        .collect::<Vec<_>>();
    rows.sort_by_key(|(updated, _)| std::cmp::Reverse(*updated));
    rows.dedup_by(|a, b| a.1 == b.1);
    rows.into_iter()
        .take(SESSIONS_PAGE)
        .map(|(updated, id)| {
            let title = st
                .omp_titles
                .lock()
                .unwrap()
                .get(&(cwd.to_path_buf(), id.clone()))
                .cloned();
            let mut row = json!({"id":id, "updatedAt":updated});
            if let Some(title) = title {
                row["title"] = json!(title);
            }
            row
        })
        .collect()
}

fn omp_session_path(cwd: &Path, wanted: &str) -> Option<PathBuf> {
    let home = std::env::var_os("HOME").map(PathBuf::from)?;
    let slug = |p: &Path| p.to_string_lossy().trim_matches('/').replace('/', "-");
    let dir = match cwd.strip_prefix(&home) {
        Ok(r) if r.as_os_str().is_empty() => "----".into(),
        Ok(r) => format!("-{}", slug(r)),
        Err(_) => format!("--{}--", slug(cwd)),
    };
    std::fs::read_dir(home.join(".omp/agent/sessions").join(dir))
        .ok()?
        .flatten()
        .find_map(|e| {
            let name = e.file_name().into_string().ok()?;
            let stem = name.strip_suffix(".jsonl")?;
            (stem.split_once('_')?.1 == wanted).then(|| e.path())
        })
}

fn start_omp_for_resume(
    st: &Arc<State>,
    id: u64,
    pane: &Arc<super::Pane>,
    session: &str,
) -> Result<SyncSender<OmpCommand>, &'static str> {
    let cc = backend(pane)?;
    let mut worker = cc.worker.lock().unwrap();
    if let Some(tx) = cc.omp.lock().unwrap().as_ref() {
        return Ok(tx.clone());
    }
    let mode = cc.access.lock().unwrap().mode;
    let path = [profile::user_path(), std::env::var("PATH").ok()]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(":");
    let mut cmd = Command::new(&st.hooks.exe);
    cmd.args(["jail", "--", &cc.command])
        .args(omp_args(&cc.cwd, mode, session));
    pty::scrub_env(&mut cmd);
    cmd.env("PATH", path)
        .envs(cc.env.iter().cloned())
        .current_dir(&cc.cwd)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    unsafe {
        cmd.pre_exec(|| {
            pty::oom_first();
            if libc::setsid() == -1 {
                Err(io::Error::last_os_error())
            } else {
                Ok(())
            }
        });
    }
    let panes = st.panes.lock().unwrap();
    let mut child = cmd.spawn().map_err(|_| "spawn_failed")?;
    let pid = child.id() as i32;
    if nonblocking(&child).is_err() {
        unsafe {
            libc::killpg(pid, libc::SIGKILL);
        }
        let _ = child.wait();
        return Err("io");
    }
    cc.pid.store(pid, Ordering::Release);
    drop(panes);
    let (tx, rx) = sync_channel(64);
    *cc.omp.lock().unwrap() = Some(tx.clone());
    let state = st.clone();
    let running = pane.clone();
    *worker = Some(thread::spawn(move || {
        omp_pump(state, id, running, child, rx)
    }));
    Ok(tx)
}

fn omp_history(data: &Value) -> Vec<Value> {
    let rows = data["messages"]
        .as_array()
        .or_else(|| data.as_array())
        .cloned()
        .unwrap_or_default();
    rows.into_iter().filter_map(|m| {
        let role = m["role"].as_str()?.to_string();
        let raw = m.get("content").or_else(|| m.get("message")).cloned().unwrap_or(Value::Null);
        let content = if raw.is_string() { vec![json!({"type":"text", "text":raw})] }
            else { raw.as_array().cloned().unwrap_or_default() };
        Some(json!({"role":role,"content":content,"timestamp":m.get("timestamp").cloned().unwrap_or(Value::Null)}))
    }).collect()
}

fn projects_root() -> Option<PathBuf> {
    let home = std::env::var_os("HOME")?;
    std::fs::canonicalize(Path::new(&home).join(".commandcode").join("projects")).ok()
}

/// First line only: the transcript header names the session, its format version and the folder it belongs to.
fn read_header(path: &Path) -> Option<Value> {
    use std::io::Read;
    let mut buf = Vec::new();
    std::fs::File::open(path).ok()?.take(HEADER_MAX).read_to_end(&mut buf).ok()?;
    serde_json::from_slice(buf.split(|b| *b == b'\n').next()?).ok()
}

/// Sessions of this pane's folder: the `cwd` in each header is the truth, not the project-slug folder name.
/// Files that resolve outside the projects folder are not ours, and sidecars are not transcripts.
fn scan_sessions(cwd: &Path) -> Vec<SessionFile> {
    let Some(root) = projects_root() else { return Vec::new() };
    let mut found = Vec::new();
    let Ok(dirs) = std::fs::read_dir(&root) else { return found };
    for dir in dirs.flatten() {
        let Ok(entries) = std::fs::read_dir(dir.path()) else { continue };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if !name.ends_with(".jsonl") || name.ends_with(".checkpoints.jsonl") || name.ends_with(".prompts.jsonl") { continue; }
            let Ok(path) = std::fs::canonicalize(entry.path()) else { continue };
            if !path.starts_with(&root) { continue; }
            let Ok(meta) = std::fs::metadata(&path) else { continue };
            let updated = meta.modified().ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs());
            let Some(header) = read_header(&path) else { continue };
            let Some(header_cwd) = header["cwd"].as_str().and_then(|c| std::fs::canonicalize(c).ok()) else { continue };
            if header_cwd != cwd { continue; }
            let Some(id) = header["id"].as_str().filter(|id| valid_session_id(id)) else { continue };
            found.push(SessionFile {
                id: id.to_string(), path, updated,
                unsupported: header["type"] != "session" || header["version"].as_u64() != Some(3),
                title: header["title"].as_str().map(|t| t.chars().take(200).collect()),
            });
        }
    }
    found.sort_by(|a, b| b.updated.cmp(&a.updated).then_with(|| a.path.cmp(&b.path)));
    found
}

/// FR-56 exit block of a typed `cmd`: the session this run wrote in `cwd` (newest first), none when no prompt was sent.
pub(super) fn session_since(cwd: &Path, since: std::time::SystemTime) -> Option<String> {
    let since = since.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs();
    scan_sessions(&std::fs::canonicalize(cwd).ok()?).into_iter().find(|s| s.updated >= since).map(|s| s.id)
}

/// `cc.sessions`: a paged list of this pane's folder, newest first. Not a browser for the whole home folder.
pub(super) fn sessions(st: &State, p: &Value) -> Res {
    let pane = st.pane(p)?;
    let cc = backend(&pane)?;
    if p.as_object().is_none_or(|o| o.keys().any(|k| !["pane", "cursor"].contains(&k.as_str()))) { return Err("bad_params"); }
    let offset = match p.get("cursor") {
        None | Some(Value::Null) => 0,
        Some(Value::String(s)) => s.parse::<usize>().map_err(|_| "bad_params")?,
        Some(_) => return Err("bad_params"),
    };
    // The catalog contains only IDs reported by an AGY process launched from Gembala; private AGY files are never read.
    if cc.agent == "agy" { return Ok(json!({"sessions": st.agy_sessions.lock().unwrap().sessions(&cc.cwd)})); }
    if cc.agent == "omp" { return Ok(json!({"sessions": omp_sessions(st, &cc.cwd)})); }
    let all = scan_sessions(&cc.cwd);
    let page: Vec<Value> = all.iter().skip(offset).take(SESSIONS_PAGE).map(|s| {
        let mut v = json!({"id": s.id, "path": s.path.to_string_lossy(), "updatedAt": s.updated});
        if let Some(title) = &s.title { v["title"] = json!(title); }
        if s.unsupported { v["unsupported"] = json!(true); }
        v
    }).collect();
    let mut out = json!({"sessions": page});
    if offset + SESSIONS_PAGE < all.len() { out["next"] = json!((offset + SESSIONS_PAGE).to_string()); }
    Ok(out)
}

/// Size and modification time (ms): enough to notice that someone else appended to a transcript.
fn file_look(path: &Path) -> Option<(u64, u64)> {
    let m = std::fs::metadata(path).ok()?;
    let ms = m.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_millis() as u64;
    Some((m.len(), ms))
}

/// `cc.stale`: has another process written the bound session since this pane last read or wrote it? Never during a run.
pub(super) fn stale(st: &State, p: &Value) -> Res {
    let pane = st.pane(p)?;
    let cc = backend(&pane)?;
    if p.as_object().is_none_or(|o| o.keys().any(|k| k != "pane")) { return Err("bad_params"); }
    let d = cc.data.lock().unwrap();
    let stale = !d.active && d.seen.as_ref().is_some_and(|(path, look)| file_look(path).is_some_and(|now| now != *look));
    Ok(json!({"stale": stale}))
}

/// TECH 76.4: a terminal pane holds `session` when its hook named it and the program in front is that agent right now.
/// The process, not the pane's profile: an agent that went back to its shell (or a `vim` in front) holds nothing.
/// `(pid, own group)`: with job control the agent leads a process group of its own.
fn term_holder(pane: &super::Pane, agent: &str, session: &str) -> Option<(i32, bool)> {
    if pane.session.lock().unwrap().as_deref() != Some(session) { return None; }
    let t = pane.terminal().ok()?;
    let fg = crate::pty::busy(&t.master, t.sid)?;
    (crate::pty::proc_name(fg.0).as_deref() == Some(agent)).then_some(fg)
}

/// TECH 76.4 "Lanjutin di sini": the terminal pane holding the session goes only while nothing is going on in it (not
/// working or asking, not a harness stage, no message still on its way in, no program beside the agent), all checked
/// here in one step; then `pane.close`'s own path, and the session is bound once the shell AND the agent are gone
/// (the agent may lead its own group and outlive a HUP'd shell: two writers). Out of time = `holder_closing`.
/// ponytail: waits up to 5 s inside the call, so this UI connection's other calls wait too; a reply after the
/// fact (event) if that ever shows
fn take_over(st: &Arc<State>, id: u64, pane: &super::Pane, name: &str, (agent, own): (i32, bool)) -> Result<(), &'static str> {
    if matches!(*pane.status.lock().unwrap(), "working" | "blocked")
        || pane.sent_check.lock().unwrap().is_some()
        || st.harness.lock().unwrap().is_locked(id)
    {
        return Err("holder_busy");
    }
    let t = pane.terminal().map_err(|_| "holder_changed")?;
    if crate::pty::others_than(t.sid, agent) { return Err("holder_busy"); }
    let sid = t.sid;
    let alive = move || unsafe { if own { libc::killpg(agent, 0) == 0 } else { libc::kill(agent, 0) == 0 } };
    super::close_pane(st, id, pane);
    for i in 0..50 {
        if unsafe { libc::killpg(sid, 0) } != 0 && !alive() { return Ok(()); }
        // `close_pane` SIGKILLs the shell's group at 3 s; an agent group that ignored the HUP goes too, if it is
        // still the same one (the leader still leads it, under the same name)
        if i == 30 && alive() && crate::pty::proc_name(agent).as_deref() == Some(name) {
            unsafe {
                if !own { libc::kill(agent, libc::SIGKILL); } else if libc::getpgid(agent) == agent { libc::killpg(agent, libc::SIGKILL); }
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    Err("holder_closing")
}


fn block_value(block: &Block) -> Value {
    match block {
        Block::Text(text) => json!({"type":"text", "text":clip(text, BLOCK_MAX)}),
        Block::Thinking(text) => json!({"type":"thinking", "thinking":clip(text, BLOCK_MAX)}),
        Block::ToolUse { id, name, input } => json!({"type":"tool_use", "id":id, "name":name, "input":bounded(input)}),
        Block::ToolResult { tool_use_id, content, is_error } =>
            json!({"type":"tool_result", "tool_use_id":tool_use_id, "content":bounded(content), "is_error":is_error}),
        Block::Unsupported(kind) => json!({"type":"unsupported", "name":kind}),
    }
}

/// `cc.resume`: bind the pane to a committed transcript and show its active branch. No spawn: the next `cc.run`
/// resumes it. A session has one writer, so a second pane cannot bind the same id: another structured pane, or a
/// terminal pane running the same agent on it (FR-121 screen 159). `takeover` = that terminal pane, closed here first
/// when it is free to go (TECH 76.4).
pub(super) fn resume(st: &Arc<State>, p: &Value) -> Res {
    let id = p["pane"].as_u64().ok_or("bad_params")?;
    let pane = st.pane(p)?;
    let cc = backend(&pane)?;
    if p.as_object().is_none_or(|o| o.keys().any(|k| !["pane", "sessionId", "takeover"].contains(&k.as_str()))) { return Err("bad_params"); }
    let wanted = p["sessionId"].as_str().filter(|s| valid_session_id(s)).ok_or("bad_params")?;
    let takeover = match p.get("takeover") { Some(t) => Some(t.as_u64().ok_or("bad_params")?), None => None };
    if cc.closed.load(Ordering::Acquire) { return Err("no_such_pane"); }
    if cc.data.lock().unwrap().active { return Err("busy"); }
    let others: Vec<(u64, Arc<super::Pane>)> = st.panes.lock().unwrap().iter().map(|(id, p)| (*id, Arc::clone(p))).collect();
    let mut holder = None;
    for (other, pane) in &others {
        if *other == id { continue; }
        if let Ok(backend) = backend(pane) {
            if backend.data.lock().unwrap().session == wanted { return Err("session_in_use"); }
        } else if let Some(fg) = term_holder(pane, &cc.agent, wanted) {
            // closed but its agent hasn't gone yet (a takeover that ran out of time): still the session's writer
            if pane.closing.load(Ordering::Relaxed) { return Err("holder_closing"); }
            holder = Some((*other, Arc::clone(pane), fg));
        }
    }
    match (holder, takeover) {
        (None, None) => {}
        // the card was about another pane or a session that moved on: nothing is closed, the card asks again
        (None, Some(_)) => return Err("holder_changed"),
        (Some(_), None) => return Err("session_in_use"),
        (Some((h, ..)), Some(t)) if h != t => return Err("holder_changed"),
        (Some((h, holder, fg)), Some(_)) => take_over(st, h, &holder, &cc.agent, fg)?,
    }
    if cc.agent == "agy" {
        if !st.agy_sessions.lock().unwrap().contains(&cc.cwd, wanted) { return Err("no_such_session"); }
        let mut d = cc.data.lock().unwrap();
        d.bind_session(Some(wanted));
        let mut access = cc.access.lock().unwrap();
        access.mode = "restricted";
        access.session.clear();
        access.revision += 1;
        let revision = access.revision;
        drop(access);
        d.snapshot["access"] = json!("restricted");
        let state = d.snapshot["state"].clone();
        d.emit(&st.boot, id, "state", json!({"state":state, "sessionId":wanted, "access":"restricted", "revision":revision}));
        return Ok(json!({"sessionId":wanted, "history":{"messages":[], "partial":null}}));
    }
    if cc.agent == "omp" {
        omp_sessions(st, &cc.cwd).into_iter().find(|s| s["id"] == wanted).ok_or("no_such_session")?;
        let path = omp_session_path(&cc.cwd, wanted).ok_or("no_such_session")?;
        let tx = if let Some(tx) = cc.omp.lock().unwrap().as_ref() {
            let (reply, answer) = sync_channel(1);
            tx.send(OmpCommand::Switch { session:wanted.into(), path, reply }).map_err(|_| "not_running")?;
            answer.recv_timeout(Duration::from_secs(15)).map_err(|_| "timeout")?.map_err(|_| "resume_failed")?;
            tx.clone()
        } else { start_omp_for_resume(st, id, &pane, wanted)? };
        let (reply, answer) = sync_channel(1);
        tx.send(OmpCommand::History(reply)).map_err(|_| "not_running")?;
        let messages = omp_history(&answer.recv_timeout(Duration::from_secs(15)).map_err(|_| "timeout")?.map_err(|_| "resume_failed")?);
        let mut d = cc.data.lock().unwrap();
        d.bind_session(Some(wanted));
        let mut access = cc.access.lock().unwrap();
        access.mode = "always-ask";
        access.session.clear();
        access.revision += 1;
        d.snapshot["access"] = json!("always-ask");
        let state = d.snapshot["state"].clone();
        d.emit(&st.boot, id, "state", json!({"state":state, "sessionId":wanted, "access":"always-ask"}));
        return Ok(json!({"sessionId":wanted, "history":{"messages":messages}}));
    }
    let found = scan_sessions(&cc.cwd).into_iter().find(|s| s.id == wanted).ok_or("no_such_session")?;
    if found.unsupported { return Err("unsupported_format"); }
    let meta = std::fs::metadata(&found.path).map_err(|_| "io")?;
    if meta.len() > TRANSCRIPT_MAX { return Err("too_large"); }
    let bytes = std::fs::read(&found.path).map_err(|_| "io")?;
    let history = crate::commandcode::transcript(&bytes, None).map_err(|_| "unsupported_format")?;
    let mut messages: Vec<Value> = history.entries.iter()
        .filter_map(|e| e.message.as_ref().map(|m| (e, m)))
        .map(|(e, m)| json!({"id":e.id, "role":m.role, "timestamp":e.timestamp,
            "content": m.content.iter().map(block_value).collect::<Vec<_>>() }))
        .collect();
    if messages.len() > HISTORY_MESSAGES_MAX { messages.drain(..messages.len() - HISTORY_MESSAGES_MAX); }
    let partial = history.partial;
    let mut d = cc.data.lock().unwrap();
    d.bind_session(Some(wanted));
    d.seen = file_look(&found.path).map(|l| (found.path.clone(), l));
    // Reopened history starts restricted again: wide access needs a fresh gate.
    let mut access = cc.access.lock().unwrap();
    if access.mode != "restricted" { access.mode = "restricted"; access.session.clear(); access.revision += 1; }
    let revision = access.revision;
    drop(access);
    d.snapshot["access"] = json!("restricted");
    let state = d.snapshot["state"].clone();
    d.emit(&st.boot, id, "state", json!({"state":state, "sessionId":wanted, "access":"restricted", "revision":revision}));
    drop(d);
    Ok(json!({"sessionId":wanted, "path":found.path.to_string_lossy(),
        "history":{"messages":messages, "partial":partial}}))
}

pub(super) fn close(st: &State, id: u64, pane: &super::Pane) {
    let Ok(cc) = backend(pane) else { return };
    let mut worker = cc.worker.lock().unwrap();
    cc.closed.store(true, Ordering::Release);
    if let Some(tx) = cc.omp.lock().unwrap().take() { let _ = tx.send(OmpCommand::Stop); }
    { let mut d = cc.data.lock().unwrap(); if d.active && d.cancel.is_none() { d.cancel = Some(Instant::now()); } }
    if let Some(worker) = worker.take() { let _ = worker.join(); }
    st.panes.lock().unwrap().remove(&id);
    st.engine.lock().unwrap().opens.retain(|o| o.msg.from != id);
    super::drop_closes(st, id);
    cc.data.lock().unwrap().subscribers.clear();
    let ev = line(json!({"event":"pane.exit", "params":{"pane":id, "code":null}}));
    super::ui_broadcast(st, &ev);
}

/// Daemon shutdown: stop and reap every live Command Code run. A pane without a PTY doesn't get the kernel's
/// SIGHUP when the daemon exits, so its setsid child would outlive us; cancel + join is bounded by the pump's
/// escalation (SIGINT, SIGTERM at 500 ms, SIGKILL at 2 s, drain cap 1 s).
pub(super) fn shutdown(st: &State) {
    let panes: Vec<(u64, Arc<super::Pane>)> = st.panes.lock().unwrap().iter().map(|(id, p)| (*id, Arc::clone(p))).collect();
    for (id, pane) in panes.iter().filter(|(_, p)| matches!(p.kind, PaneKind::Structured(_))) {
        close(st, *id, pane);
    }
}

fn result_value(r: &RunResult) -> Value {
    json!({"subtype":r.subtype, "sessionId":r.session_id, "stopReason":r.stop_reason,
        "finalText":r.final_text.as_deref().map(|s| clip(s, BLOCK_MAX)), "error":r.error.as_ref().map(bounded), "durationMs":r.duration_ms,
        "usage":{"inputTokens":r.usage.input_tokens,"outputTokens":r.usage.output_tokens,
            "cacheReadTokens":r.usage.cache_read_tokens,"cacheWriteTokens":r.usage.cache_write_tokens}})
}

fn bind_grant(cc: &Pane, d: &Data) {
    if d.session.is_empty() { return; }
    let mut access = cc.access.lock().unwrap();
    // A grant made before the first run follows the session that run created.
    if access.mode == "yolo" && access.session.is_empty() { access.session = d.session.clone(); }
}

fn envelopes(st: &State, id: u64, cc: &Pane, values: Vec<Envelope>, result: &mut Option<RunResult>) {
    if cc.agent == "agy" {
        let mut catalog = st.agy_sessions.lock().unwrap();
        for value in &values {
            let session = match value {
                Envelope::Event(event) => event["sessionId"].as_str(),
                Envelope::Result(result) => result.session_id.as_deref(),
            };
            if let Some(session) = session { catalog.remember(&cc.cwd, session); }
        }
    }
    let mut d = cc.data.lock().unwrap();
    for value in values {
        match value {
            Envelope::Event(event) => d.emit(&st.boot, id, "agent", event),
            Envelope::Result(r) => *result = Some(r),
        }
    }
    bind_grant(cc, &d);
}

fn exit_kind(code: Option<i32>) -> &'static str {
    match code { Some(0) => "done", Some(3) => "auth", Some(4) => "permission", Some(5) => "rate_limit",
        Some(6) => "network", Some(7) => "server", Some(8) => "max_turns", Some(9) => "no_response",
        Some(10) => "credits", Some(130) | None => "interrupted", _ => "error" }
}

fn pump(st: &State, id: u64, pane: &super::Pane, mut child: Child) {
    let Ok(cc) = backend(pane) else { let _ = child.kill(); let _ = child.wait(); return };
    let mut reader = StreamReader::new(&cc.agent);
    let mut result = None;
    let mut failure = None;
    let mut stderr = Vec::new();
    let mut out_eof = false; let mut err_eof = false;
    let mut exit = None;
    let mut exited_at = None;
    let mut signal = 0;
    let pid = child.id() as i32;
    loop {
        let cancel = cc.data.lock().unwrap().cancel;
        if let Some(at) = cancel {
            let next = if at.elapsed() >= Duration::from_secs(2) { libc::SIGKILL } else if at.elapsed() >= Duration::from_millis(500) { libc::SIGTERM } else { libc::SIGINT };
            if next != signal { unsafe { libc::killpg(pid, next); } signal = next; }
        }
        let mut buf = [0u8; 16 * 1024];
        // a read that returned bytes loops again at once: sleeping 5 ms after every 16 KB capped a run's output at ~1.6 MB/s
        let mut moved = false;
        if !out_eof {
            match child.stdout.as_mut().map(|out| out.read(&mut buf)) {
                Some(Ok(0)) | None => out_eof = true,
                Some(Ok(n)) if failure.is_none() => { moved = true; match reader.feed(&buf[..n]) {
                    Ok(values) => envelopes(st, id, cc, values, &mut result),
                    Err(e) => failure = Some(e),
                } },
                Some(Ok(_)) => moved = true,
                Some(Err(e)) if e.kind() != io::ErrorKind::WouldBlock && e.kind() != io::ErrorKind::Interrupted => { failure = Some("stdout read failed".into()); out_eof = true; },
                _ => {}
            }
        }
        if !err_eof {
            match child.stderr.as_mut().map(|err| err.read(&mut buf)) {
                Some(Ok(0)) | None => err_eof = true,
                Some(Ok(n)) => { moved = true; let left = BLOCK_MAX.saturating_sub(stderr.len()); stderr.extend_from_slice(&buf[..n.min(left)]); },
                Some(Err(e)) if e.kind() != io::ErrorKind::WouldBlock && e.kind() != io::ErrorKind::Interrupted => err_eof = true,
                _ => {}
            }
        }
        if failure.is_some() { let mut d = cc.data.lock().unwrap(); if d.cancel.is_none() { d.cancel = Some(Instant::now()); } }
        if exit.is_none() {
            match child.try_wait() {
                Ok(Some(status)) => { exit = Some(status); exited_at = Some(Instant::now()); },
                Ok(None) => {},
                Err(_) => { failure = Some("child wait failed".into()); unsafe { libc::killpg(pid, libc::SIGKILL); } exit = child.wait().ok(); exited_at = Some(Instant::now()); },
            }
        }
        if exited_at.is_some() && out_eof && err_eof {
            if cancel.is_some() { unsafe { libc::killpg(pid, libc::SIGKILL); } }
            break;
        }
        // Descendants holding pipes cannot keep close/cancel or a dead child alive forever.
        if exited_at.is_some_and(|at| at.elapsed() >= Duration::from_secs(1)) {
            unsafe { libc::killpg(pid, libc::SIGKILL); }
            // the answer already came: a program the agent left running (a dev server) only holds the pipe, nothing is missing
            if result.is_none() { failure.get_or_insert_with(|| "output drain timed out".into()); }
            break;
        }
        if !moved { thread::sleep(Duration::from_millis(5)); }
    }
    if failure.is_none() {
        match reader.finish() { Ok(values) => envelopes(st, id, cc, values, &mut result), Err(e) => failure = Some(e) }
    }
    let code = exit.and_then(|status| status.code());
    let mut d = cc.data.lock().unwrap();
    let eof = failure.as_deref() == Some("EOF without result");
    let cancelled = d.cancel.is_some() && (failure.is_none() || eof);
    let mismatch = result.as_ref().is_some_and(|r| match r.subtype.as_str() {
        "success" => code != Some(0),
        "interrupted" => false,
        "max_turns" => code != Some(8),
        _ => cc.agent != "agy" && (code == Some(0) || code == Some(8)),
    });
    let state = if failure.is_some() && !eof { "protocol_error" }
        else if cancelled || (eof && code == Some(0)) { "interrupted" }
        else if eof { exit_kind(code) }
        else if result.as_ref().is_some_and(|r| r.subtype == "interrupted") { "interrupted" }
        else if cc.agent == "agy" && result.as_ref().is_some_and(|r| r.subtype == "error") { "error" }
        else if mismatch { failure = Some("result/exit mismatch".into()); "protocol_error" }
        else { exit_kind(code) };
    if let Some(r) = result && state != "protocol_error" && !cancelled {
        if r.final_text.as_ref().is_some_and(|s| s.len() > BLOCK_MAX) { d.snapshot["truncated"] = json!(true); }
        let mut value = result_value(&r);
        if cc.agent == "agy" { value["usageCumulative"] = json!(true); }
        d.bind_session(r.session_id.as_deref());
        bind_grant(cc, &d);
        d.snapshot["result"] = value.clone();
        d.emit(&st.boot, id, "result", value);
    }
    d.snapshot["state"] = json!(state); d.snapshot["exitCode"] = json!(code);
    d.snapshot["diagnostic"] = json!(failure);
    d.snapshot["stderr"] = json!(clip(&telegram::mask_secrets(&String::from_utf8_lossy(&stderr)), BLOCK_MAX));
    d.stamp_session(&cc.cwd);
    d.active = false;
    cc.pid.store(0, Ordering::Release);
    d.emit(&st.boot, id, "state", json!({"state":state,"exitCode":code}));
    let request = ended_request(&d);
    drop(d);
    set_status(st, id, pane, if state == "done" { "done" } else { "idle" });
    super::structured_done(st, id, request, state == "done");
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state() -> Arc<State> {
        Arc::new_cyclic(|me| State {
            me: me.clone(),
            panes: Mutex::default(), starting: Default::default(), next: AtomicU64::new(1), secret: None, headless: false, pairs: Mutex::default(), ui_req: None,
            pane_sock: String::new(), ui_clients: AtomicUsize::new(0), ui_txs: Mutex::default(),
            ui_next: AtomicU64::new(1), ui_apps: Mutex::default(), last_app: Mutex::new("terminal"), away_since: AtomicU64::new(0), mute_until: AtomicU64::new(0),
            notes: Mutex::new(super::notes::Notes::load(std::env::temp_dir().join(format!("gbl-st-{}-notes.jsonl", std::process::id())))),
            status_log: Mutex::new(super::notes::StatusLog::load(std::env::temp_dir().join(format!("gbl-st-{}-status.jsonl", std::process::id())), 0)), config: Mutex::new(Value::Null),
            profiles: Mutex::new(profile::builtin()), accounts: Mutex::default(), addons: Mutex::default(),
            agents: Mutex::new(Value::Null), boot:"test-epoch".into(), started_at:0,
            agy_sessions:Mutex::new(SessionCatalog::default()),
            omp_titles:Mutex::default(),
            hooks:profile::Hooks { exe:String::new(), dir:PathBuf::new() }, engine:Mutex::default(),
            pane_subs:Mutex::default(), audit:None, harness:Mutex::default(), tg:Mutex::default(),
            mobile: Mutex::default(),
            update:Mutex::default(), usage:Mutex::default(), models:Mutex::default(), report_shot:Mutex::default(), outbox_last:Mutex::default(),
            asleep:Mutex::default(), host_panes_last:Mutex::default(), idle_sleep:AtomicU64::new(0), here:Mutex::default(), console:Mutex::default(),
        })
    }

    fn pane(st: &Arc<State>) -> (u64, Arc<super::super::Pane>) {
        let r = create(st, &json!({"workspace":"test", "cwd":std::env::temp_dir(), "profile":"commandcode"})).unwrap();
        let id = r["pane"].as_u64().unwrap();
        (id, st.pane(&json!({"pane":id})).unwrap())
    }

    #[test]
    fn agy_uses_the_shared_structured_pane_and_session_modes() {
        let st = state();
        let created = create(&st, &json!({"workspace":"test", "cwd":std::env::temp_dir(), "profile":"agy", "agent":"agy"})).unwrap();
        assert_eq!(created["kind"], "structured");
        assert_eq!(created["agent"], "agy");
        let id = created["pane"].as_u64().unwrap();
        let plan = access(&st, &json!({"pane":id, "mode":"plan", "revision":0})).unwrap();
        assert_eq!(plan["mode"], "plan");
        let pane = st.pane(&json!({"pane":id})).unwrap();
        assert!(matches!(&pane.kind, PaneKind::Structured(_)));
        assert_eq!(info(&pane).unwrap()["agent"], "agy");
        let wide = access_flags("agy", true, false);
        assert_eq!(wide, ["--mode", "accept-edits"]);
        assert!(!wide.iter().any(|flag| matches!(*flag, "--yolo" | "--dangerously-skip-permissions")));
        assert_eq!(access_state(false, true), "plan");
        assert_eq!(access_flags("commandcode", true, false), ["--yolo"]);
    }

    #[test]
    fn omp_structured_defaults_to_approval_and_ignores_model_options() {
        let st = state();
        let created = create(&st, &json!({"workspace":"test", "cwd":std::env::temp_dir(), "profile":"omp", "agent":"omp", "model":"invalid", "effort":"invalid"})).unwrap();
        assert_eq!(created["access"], "always-ask");
        let pane = st.pane(&json!({"pane":created["pane"]})).unwrap();
        assert_eq!(info(&pane).unwrap()["access"], "always-ask");
        assert_eq!(access(&st, &json!({"pane":created["pane"], "mode":"write", "revision":0})).unwrap()["mode"], "write");
        assert_eq!(access(&st, &json!({"pane":created["pane"], "mode":"yolo", "revision":1, "gateId":"confirmed"})).unwrap()["mode"], "yolo");
        assert_eq!(access(&st, &json!({"pane":created["pane"], "mode":"always-ask", "revision":2})).unwrap()["mode"], "always-ask");
        assert_eq!(omp_args(Path::new("/tmp/project"), "always-ask", "session-1"), ["--mode", "rpc", "--cwd", "/tmp/project", "--approval-mode", "always-ask", "--resume", "session-1"]);
        assert_eq!(omp_args(Path::new("/tmp/project"), "write", ""), ["--mode", "rpc", "--cwd", "/tmp/project", "--approval-mode", "write"]);
        assert!(!omp_args(Path::new("/tmp/project"), "yolo", "").iter().any(|a| a == "--no-session"));
    }

    #[test]
    fn agy_history_uses_only_gembala_ids_scoped_by_folder_and_persists_them() {
        // write_atomic wants a 0700 folder of our own; Linux /tmp itself is shared, so the catalog gets a private subfolder
        let dir = std::env::temp_dir().join(format!("gbl-agy-{}", new_secret().unwrap()));
        let path = dir.join("agy-sessions.json");
        let cwd = std::fs::canonicalize(std::env::temp_dir()).unwrap();
        let mut catalog = SessionCatalog::load(path.clone());
        catalog.remember(&cwd, "agy-session-1");
        let catalog = SessionCatalog::load(path.clone());
        assert!(catalog.contains(&cwd, "agy-session-1"));
        assert!(!catalog.contains(Path::new("/elsewhere"), "agy-session-1"));
        std::fs::remove_dir_all(dir).unwrap();

        let st = state();
        *st.agy_sessions.lock().unwrap() = catalog;
        let created = create(&st, &json!({"workspace":"test", "cwd":cwd, "profile":"agy", "agent":"agy"})).unwrap();
        let pane = created["pane"].as_u64().unwrap();
        assert_eq!(sessions(&st, &json!({"pane":pane})).unwrap()["sessions"][0]["id"], "agy-session-1");
        assert_eq!(resume(&st, &json!({"pane":pane, "sessionId":"agy-session-1"})).unwrap()["sessionId"], "agy-session-1");
        assert_eq!(resume(&st, &json!({"pane":pane, "sessionId":"outside-session"})).unwrap_err(), "no_such_session");
    }

    #[test]
    fn request_ledger_rolls_instead_of_locking_the_pane() {
        let st = state(); let (_, pane) = pane(&st);
        let mut d = backend(&pane).unwrap().data.lock().unwrap();
        for i in 0..REQUESTS_MAX { d.requests.push_back((format!("r{i}"), format!("run{i}"))); }
        d.make_room();
        d.requests.push_back(("latest".into(), "run-latest".into()));
        assert_eq!(d.requests.len(), REQUESTS_MAX);
        assert_eq!(d.requests.front().map(|(r, _)| r.as_str()), Some("r1"), "oldest request id evicted");
        assert_eq!(d.requests.back().map(|(r, _)| r.as_str()), Some("latest"));
        assert_eq!(d.requests.iter().find(|(r, _)| r == "latest").map(|(_, run)| run.as_str()), Some("run-latest"));
    }

    #[test]
    fn output_strings_are_bounded_at_utf8_boundary() {
        assert_eq!(clip("a🌱b", 4), "a");
        let large = bounded(&json!({"text":"x".repeat(BLOCK_MAX + 1)}));
        assert!(large.to_string().len() <= BLOCK_MAX);
        assert!(large["truncated"] == true || large["text"]["truncated"] == true);
    }

    #[test]
    fn omp_truncation_marker_stays_visible_and_gets_a_label() {
        assert!(omp_truncated("...\n[Some lines truncated to 768 bytes]"));
        assert!(!omp_truncated("ordinary tool output"));
    }

    #[test]
    fn reducer_replaces_message_snapshots_and_keeps_tool_input() {
        let st = state(); let (_, pane) = pane(&st);
        let mut d = backend(&pane).unwrap().data.lock().unwrap();
        d.reduce(&json!({"type":"text_delta","delta":"draft"}));
        d.reduce(&json!({"type":"message_update","content":[{"type":"text","text":"draft"}]}));
        d.reduce(&json!({"type":"message_end","content":[{"type":"text","text":"final"}]}));
        assert_eq!(d.snapshot["messages"], json!([[{"type":"text","text":"final"}]]));
        assert_eq!(d.snapshot["text"], "");
        d.reduce(&json!({"type":"tool_queued","toolCallId":"one","toolName":"read_file","input":{"path":"a"}}));
        d.reduce(&json!({"type":"tool_completed","toolCallId":"one","result":"read"}));
        assert_eq!(d.snapshot["tools"]["one"]["input"]["path"], "a");
        assert_eq!(d.snapshot["tools"]["one"]["type"], "tool_completed");
        d.reduce(&json!({"type":"text_delta","delta":"discard"}));
        d.reduce(&json!({"type":"stream_restart"}));
        assert_eq!(d.snapshot["text"], "");
        assert_eq!(d.snapshot["messages"].as_array().unwrap().len(), 1);
        assert_eq!(d.snapshot["tools"]["one"]["result"], "read");
    }

    #[test]
    fn bounded_ring_reduces_before_eviction_and_drops_slow_subscribers() {
        let st = state(); let (id, pane) = pane(&st);
        let mut d = backend(&pane).unwrap().data.lock().unwrap();
        let (tx, _rx) = sync_channel(1);
        let lagging = Arc::new(Mutex::new(Vec::new()));
        d.subscribers.push(Sub { conn:7, tx, lagging:lagging.clone() });
        for _ in 0..34 { d.emit(&st.boot, id, "agent", json!({"type":"text_delta","delta":"x".repeat(BLOCK_MAX)})); }
        assert!(d.bytes <= RING_MAX);
        assert!(d.ring.front().unwrap().0["seq"].as_u64().unwrap() > 1);
        assert_eq!(d.snapshot["text"].as_str().unwrap().len(), BLOCK_MAX);
        assert_eq!(d.snapshot["truncated"], true);
        assert!(d.subscribers.is_empty());
        assert_eq!(*lagging.lock().unwrap(), vec![id]);
    }

    #[test]
    fn attach_and_snapshot_have_no_race_gap() {
        let st = state(); let (id, pane) = pane(&st);
        let (tx, rx) = sync_channel(2048);
        let running = pane.clone(); let epoch = st.boot.clone();
        let writer = thread::spawn(move || {
            for _ in 0..1000 { backend(&running).unwrap().data.lock().unwrap().emit(&epoch, id, "agent", json!({"type":"text_delta","delta":"a"})); }
        });
        let r = attach(&st, &json!({"pane":id}), 1, &tx, &Arc::default()).unwrap();
        let through = r["throughSeq"].as_u64().unwrap();
        assert_eq!(r["snapshot"]["text"].as_str().unwrap().len() as u64, through);
        writer.join().unwrap();
        let events: Vec<Value> = rx.try_iter().map(|s| serde_json::from_str(&s).unwrap()).collect();
        assert_eq!(events.len() as u64, 1000 - through);
        for (i, event) in events.iter().enumerate() { assert_eq!(event["params"]["seq"], through + i as u64 + 1); }
        unsubscribe(&st, 1);
        assert!(backend(&pane).unwrap().data.lock().unwrap().subscribers.is_empty());
    }

    #[test]
    fn telegram_remote_and_harness_capability_guards() {
        let st = state(); let (id, pane) = pane(&st);
        assert_eq!(pane.terminal().err(), Some("wrong_kind"));
        // TECH 76.8: the phone and the harness reach a structured pane; its own pane channel stays closed
        assert!(telegram::checked_target(Some((id, pane.clone())), "no_pane").is_ok());
        assert_eq!(pane_method(&st, id, "send", &json!({})).unwrap_err(), "unsupported_kind");
        assert_ne!(runner::method(&st, "harness.preflight", &json!({"from_pane":id})).err(), Some("unsupported_kind"));
        assert_eq!(runner::method(&st, "harness.start", &json!({"pane":id})).unwrap_err(), "unsupported_kind");
        let m = bus::Msg { id:"test".into(), from:0, from_name:"remote".into(), to:id, to_name:"commandcode-1".into(), body:"do not execute".into(), reply_to:None, hop:0, is_reply: false, at:std::time::SystemTime::now(), tag: Default::default() };
        // TECH 76.8: structured panes take messages now; the usual rules still apply first (other workspace = refused)
        assert_eq!(try_send(&st, m, true, true)["reason"], "acl_denied");
        assert!(backend(&pane).unwrap().data.lock().unwrap().requests.is_empty());
    }

    #[test]
    fn a_message_that_meets_a_run_the_user_just_started_goes_back_to_the_queue() {
        let st = state(); let (id, pane) = pane(&st);
        backend(&pane).unwrap().data.lock().unwrap().active = true;
        let m = bus::Msg { id:"race".into(), from:0, from_name:"remote".into(), to:id, to_name:"commandcode-1".into(), body:"x".into(), reply_to:None, hop:0, is_reply: false, at:std::time::SystemTime::now(), tag: Default::default() };
        assert!(super::super::deliver(&st, &m, &pane));
        let eng = st.engine.lock().unwrap();
        let q = eng.queues.get(&id).unwrap();
        assert!(q.len() == 1 && q[0].msg.id == "race" && !q[0].approved, "must be decided again: access can change while it waits");
    }

    #[test]
    fn unsafe_profile_and_invalid_directory_fail_before_spawn() {
        let st = state();
        let p = json!({"workspace":"test", "cwd":std::env::temp_dir(), "profile":"commandcode"});
        st.profiles.lock().unwrap().iter_mut().find(|p| p.id == "commandcode").unwrap().args.push("--yolo".into());
        assert_eq!(create(&st, &p).unwrap_err(), "unsupported_profile");
        st.profiles.lock().unwrap().iter_mut().find(|p| p.id == "commandcode").unwrap().args.clear();
        assert_eq!(create(&st, &json!({"workspace":"test", "cwd":"/gembala-missing-test-directory", "profile":"commandcode"})).unwrap_err(), "bad_dir");
        assert!(st.panes.lock().unwrap().is_empty());
    }
}
