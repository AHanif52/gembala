//! FR-125 (TECH 68.2): a headless daemon keeps its pane list on the host's own disk (`panes.json`, 0600, atomic), so
//! the panes are still known after the host restarts or the daemon dies, with no Mac around. The file holds what
//! `pane.create` needs to start a pane again and nothing shown on screen or said in a chat: no secret is in it, the
//! pane shell fetches those itself (SEC-32).
//!
//! After a daemon start every saved pane is asleep: nothing is started on its own, so no agent allowance is spent
//! unasked. A pane whose agent was mid-turn when the daemon went away is marked `keputus`. `host.wake` starts one again
//! under its history key, resuming its agent session; a new session is never made silently.

use super::*;

/// `pane.create` parameters kept for the wake; the folder, session, name and aliases are read from the live pane
const BORN: [&str; 8] = ["profile", "account", "workspace", "role", "brief", "model", "effort", "saver"];

pub fn path() -> PathBuf {
    config::path().with_file_name("panes.json")
}

/// the part of a `pane.create` request that starts the same pane again
pub fn born(p: &Value) -> Value {
    BORN.iter().filter(|k| !p[**k].is_null()).map(|k| (k.to_string(), p[*k].clone())).collect::<serde_json::Map<_, _>>().into()
}

fn record(st: &State, id: u64, pane: &Pane) -> Value {
    // the agent has exited (`agent_done`): what is left is its shell, and waking it must not start the agent again.
    // Not so when it went away mid-turn (`cut`): that session is the one to come back to, and it reads `keputus`.
    let cut = pane.cut.load(Ordering::Relaxed);
    let shell = pane.exited.load(Ordering::Relaxed) && !cut;
    let mut born = pane.born.clone();
    if shell && let Some(b) = born.as_object_mut() {
        b.retain(|k, _| k == "workspace");
    }
    json!({
        "key": pane.key,
        "name": *pane.name.lock().unwrap(),
        "aliases": *pane.aliases.lock().unwrap(),
        "agent": if shell { "shell" } else { &pane.agent },
        "workspace": *pane.workspace.lock().unwrap(),
        "cwd": pane.cwd().map(|c| c.to_string_lossy().into_owned()),
        "session": if shell { None } else { pane.session.lock().unwrap().clone() },
        "status": if cut { "working" } else { *pane.status.lock().unwrap() },
        // SEC-5: who may write to this pane is the user's choice and has to survive the sleep
        "policy": pane.policy.lock().unwrap().name(),
        "muted": st.engine.lock().unwrap().muted.contains(&id),
        "born": born,
    })
}

/// Live terminal panes, then the ones still asleep. Called when a pane comes or goes and from the 15-second loop; an
/// unchanged list costs no write.
// ponytail: a status or session id that changed less than 15 s before the daemon died is lost; save from
// `status_changed` when that matters. Structured (chat) panes are not saved: they have no `pane.create` to wake with.
pub fn save(st: &State) {
    if !st.headless {
        return;
    }
    let live: Vec<(u64, Arc<Pane>)> = st.panes.lock().unwrap().iter().filter(|(_, p)| p.terminal().is_ok() && !p.closing.load(Ordering::Relaxed)).map(|(id, p)| (*id, p.clone())).collect();
    let mut list: Vec<Value> = live.iter().map(|(id, p)| record(st, *id, p)).collect();
    list.sort_by(|a, b| a["key"].as_str().cmp(&b["key"].as_str()));
    list.extend(st.asleep.lock().unwrap().iter().cloned());
    let text = json!({"panes": list, "idle_sleep": st.idle_sleep.load(Ordering::Relaxed)}).to_string();
    let mut last = st.host_panes_last.lock().unwrap();
    if *last != text && config::write_atomic(&path(), text.as_bytes()).is_ok() {
        *last = text;
    }
}

/// What the file says once the daemon that wrote it is gone. The file is the host user's own, still: a wrong shape is
/// dropped, and `host.wake` passes every value through `pane.create`'s checks again.
pub fn load() -> Vec<Value> {
    let text = std::fs::read_to_string(path()).unwrap_or_default();
    let v: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
    let now = unix_now();
    v["panes"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|r| r["key"].as_str().is_some_and(history::hex16) && r["born"].is_object())
        .map(|r| {
            let mut r = r.clone();
            // asleep since an earlier start keeps its state and time
            if r["state"].is_null() {
                r["state"] = json!(if matches!(r["status"].as_str(), Some("working" | "blocked")) { "keputus" } else { "tidur" });
                r["since"] = json!(now);
            }
            r
        })
        .collect()
}

/// `host.sleep {pane, force?}`: free a running pane's memory and keep what `host.wake` needs. The pane closes the way
/// a closed tab does (hangup, so the agent saves its session), and its record joins the sleepers. An agent in the
/// middle of a turn is left alone unless `force`: then it reads `keputus`, like one a restart cut off.
// ponytail: wake gives the pane a new id (same name, history and session) instead of restarting it in place as
// TECH 68 sketches; restart in place when something has to hold on to the pane id across a sleep.
fn sleep(st: &Arc<State>, p: &Value) -> Res {
    let id = p["pane"].as_u64().ok_or("bad_params")?;
    let pane = st.panes.lock().unwrap().get(&id).cloned().ok_or("no_such_pane")?;
    if pane.terminal().is_err() || pane.closing.load(Ordering::Relaxed) {
        return Err("no_such_pane");
    }
    let mut rec = record(st, id, &pane);
    let busy = matches!(rec["status"].as_str(), Some("working" | "blocked"));
    if busy && p["force"].as_bool() != Some(true) {
        return Err("busy");
    }
    // a queued message or an awaited reply would be lost: both hold on to the pane id
    if p["force"].as_bool() != Some(true) && st.engine.lock().unwrap().involved(id) {
        return Err("messages_open");
    }
    rec["state"] = json!(if busy { "keputus" } else { "tidur" });
    rec["since"] = json!(unix_now());
    mobile::slept(st, id, &pane.key); // first, so a phone that sees the sleeper can read it
    // before the pane's own exit event, so the app keeps its tab
    ui_broadcast(st, &line(json!({"event": "host.slept", "params": {"pane": id, "sleeper": rec}})));
    st.asleep.lock().unwrap().push(rec);
    close_pane(st, id, &pane);
    save(st);
    Ok(json!({"key": pane.key}))
}

/// Minutes from the last run; a host that never had the setting starts with 5 when it is small (2 GB of RAM or less,
/// the "mode hemat" of BRD FR-125) and with never otherwise.
pub fn load_idle() -> u64 {
    let v: Value = std::fs::read_to_string(path()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or(Value::Null);
    v["idle_sleep"].as_u64().map_or_else(|| if hoststats::mem().is_some_and(|(total, _)| total <= 2200 << 20) { 5 } else { 0 }, |n| n.min(1440))
}

/// Agents that come back to the same conversation by its id. Gemini only knows `--resume latest`, OpenCode is unproven.
const BY_ID: [&str; 5] = ["claude", "codex", "omp", "commandcode", "agy"];

/// FR-125 (TECH 69.3): put agents to sleep that sat quiet for the set time. Every check has to pass, a doubt leaves the
/// pane running. Called every 15 seconds; `low` counts the laps with memory nearly gone: from the second one (30 s) a
/// minute of quiet is enough.
// ponytail: a timer inside the agent (Claude's scheduled wake-ups) can't be seen from outside and stops with it; the
// setting can be turned off per host, a per-pane switch when someone needs it
pub fn idle(st: &Arc<State>, low: &mut u32) {
    if !st.headless {
        return;
    }
    *low = if hoststats::mem().is_some_and(|(_, a)| a < hoststats::SPARE) { *low + 1 } else { 0 };
    if *low == 2 {
        ui_broadcast(st, &line(json!({"event": "host.low", "params": {}}))); // TECH 69.4: once per squeeze
    }
    let mins = st.idle_sleep.load(Ordering::Relaxed);
    if mins == 0 {
        return;
    }
    let quiet = Duration::from_secs(60 * if *low >= 2 { 1 } else { mins });
    let panes: Vec<(u64, Arc<Pane>)> = st.panes.lock().unwrap().iter().map(|(id, p)| (*id, p.clone())).collect();
    for (id, pane) in &panes {
        if panes.iter().any(|(_, p)| *p.helper_of.lock().unwrap() == Some(*id)) || !may_sleep(st, *id, pane, quiet) {
            continue;
        }
        // `sleep` checks the status and open messages again itself
        if sleep(st, &json!({"pane": id})).is_ok() {
            eprintln!("{} pane {id}: asleep after {} quiet minutes", unix_now(), quiet.as_secs() / 60);
        }
    }
}

fn may_sleep(st: &State, id: u64, pane: &Pane, quiet: Duration) -> bool {
    let Ok(t) = pane.terminal() else { return false };
    let off = |b: &std::sync::atomic::AtomicBool| !b.load(Ordering::Relaxed);
    // a profile's agent, still the one in front, whose own hooks tell the status (Codex only reports a turn's end, so
    // its screen has to be still as well)
    BY_ID.contains(&pane.agent.as_str())
        && pane.born["profile"].is_string()
        && off(&pane.exited)
        && off(&pane.closing)
        && off(&pane.trust)
        && pane.manual.lock().unwrap().is_none()
        && (!off(&pane.hooked) || (pane.agent == "codex" && pane.last_out.lock().unwrap().elapsed() >= quiet))
        && matches!(*pane.status.lock().unwrap(), "idle" | "done")
        && pane.status_at.lock().unwrap().elapsed() >= quiet
        && pane.session.lock().unwrap().is_some()
        && pane.subagents.load(Ordering::Relaxed) == 0
        // someone is in the middle of something with it
        && off(&pane.draft)
        && pane.typed_at.lock().unwrap().is_none_or(|t| t.elapsed() >= quiet)
        && !console::shows(st, id)
        && pane.tg_ask.lock().unwrap().is_empty()
        && pane.sent_check.lock().unwrap().is_none()
        && pane.stuck.lock().unwrap().is_none()
        && pane.limit.lock().unwrap().is_none()
        && pane.login.lock().unwrap().is_none()
        // helpers and harness panes belong to a run that addresses them by id
        && pane.helper_of.lock().unwrap().is_none()
        && { let reg = st.harness.lock().unwrap(); !reg.is_locked(id) && !reg.is_sender(id) }
        && !st.engine.lock().unwrap().involved(id)
        && !left_running(pane.base.lock().unwrap().as_ref(), &pty::tree(t.sid))
}

/// Something runs under the pane that wasn't there when its first turn began. No turn yet = nothing the agent started.
fn left_running(base: Option<&std::collections::HashSet<i32>>, now: &[i32]) -> bool {
    base.is_some_and(|b| now.iter().any(|p| !b.contains(p)))
}

/// Start a sleeper again through `pane.create`: same name, aliases, folder, workspace, history and agent session.
fn start(st: &Arc<State>, rec: &Value, p: &Value) -> Res {
    let session = rec["session"].as_str();
    // an agent without a known session would start a new one: only when the user asked for exactly that
    if rec["agent"] != "shell" && session.is_none() && p["fresh"].as_bool() != Some(true) {
        return Err("no_session");
    }
    let mut q = rec["born"].clone();
    for k in ["name", "aliases", "cwd", "workspace"] {
        q[k] = rec[k].clone();
    }
    q["history"] = rec["key"].clone();
    q["over"] = p["over"].clone(); // the RAM guard's warning, clicked through
    q["rows"] = p["rows"].clone();
    q["cols"] = p["cols"].clone();
    if let Some(s) = session {
        q["session"] = json!(s);
        // Claude asleep before its first prompt has no transcript: `--resume` would exit at once ("No
        // conversation found"), so that one starts under the same id instead
        let home = std::env::var_os("HOME").unwrap_or_default();
        q["resume"] = json!(rec["agent"] != "claude" || claude_saved(Path::new(&home), s));
    }
    let out = create_pane(st, &q, &[])?;
    let id = out["pane"].as_u64().ok_or("no_such_pane")?;
    if let Some(pane) = st.panes.lock().unwrap().get(&id) {
        // the stricter of what the profile says now and what the pane had: `panes.json` can't loosen it
        let had = rec["policy"].as_str().and_then(msg::Policy::parse);
        let mut now = pane.policy.lock().unwrap();
        if had == Some(msg::Policy::Deny) || (had == Some(msg::Policy::Confirm) && *now == msg::Policy::Auto) {
            *now = had.unwrap();
        }
    }
    if rec["muted"] == true {
        st.engine.lock().unwrap().muted.insert(id);
    }
    Ok(out)
}

/// The record leaves the list before its pane starts, so two requests at once can't start it twice; it returns when
/// the start fails.
pub(super) fn wake(st: &Arc<State>, key: &str, p: &Value) -> Res {
    let rec = {
        let mut asleep = st.asleep.lock().unwrap();
        let i = asleep.iter().position(|r| r["key"] == key).ok_or("no_such_pane")?;
        asleep.remove(i)
    };
    let out = start(st, &rec, p);
    match &out {
        Ok(v) => mobile::woke(st, key, v["pane"].as_u64()),
        Err(_) => st.asleep.lock().unwrap().push(rec),
    }
    save(st);
    out
}

/// A message for a pane that is asleep wakes it: `None` = no sleeper has that name (or old name). Access is decided
/// before anything starts (SEC-4, SEC-5): another workspace or `deny` is `acl_denied`; a pane that asks the user first
/// (`confirm`) or is muted stays asleep, `target_asleep`. The RAM guard applies as for any agent a pane asks for.
// ponytail: a full host answers `ram_tight`/`ram_full` instead of TECH 69.4's queue on disk; the sender tries again
pub fn wake_named(st: &Arc<State>, name: &str, from_ws: &str) -> Option<Result<(u64, Arc<Pane>), &'static str>> {
    let rec = st.asleep.lock().unwrap().iter().find(|r| r["name"] == name || r["aliases"].as_array().is_some_and(|a| a.iter().any(|x| x == name))).cloned()?;
    if rec["workspace"] != from_ws || rec["policy"] == "deny" {
        return Some(Err("acl_denied"));
    }
    if rec["policy"] != "auto" || rec["muted"] == true || rec["agent"] == "shell" || st.engine.lock().unwrap().paused {
        return Some(Err("target_asleep"));
    }
    Some(wake(st, rec["key"].as_str()?, &Value::Null).and_then(|out| {
        let id = out["pane"].as_u64().ok_or("no_such_pane")?;
        Ok((id, st.panes.lock().unwrap().get(&id).cloned().ok_or("no_such_pane")?))
    }))
}

pub fn method(st: &Arc<State>, m: &str, p: &Value) -> Res {
    if !st.headless {
        return Err("not_headless");
    }
    match m {
        "host.panes" => Ok(json!({"asleep": *st.asleep.lock().unwrap()})),
        "host.sleep" => sleep(st, p),
        "host.idle" => {
            let mins = p["mins"].as_u64().filter(|n| *n <= 1440).ok_or("bad_params")?;
            st.idle_sleep.store(mins, Ordering::Relaxed);
            save(st);
            Ok(json!({"idle_sleep": mins}))
        }
        "host.wake" => wake(st, p["key"].as_str().ok_or("bad_params")?, p),
        "host.forget" => {
            let key = p["key"].as_str().ok_or("bad_params")?;
            let n = st.asleep.lock().unwrap().len();
            st.asleep.lock().unwrap().retain(|r| r["key"] != key);
            if st.asleep.lock().unwrap().len() == n {
                return Err("no_such_pane");
            }
            mobile::woke(st, key, None);
            save(st);
            Ok(json!({}))
        }
        _ => Err("unknown_method"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_build_left_running_keeps_the_pane_awake() {
        let base = std::collections::HashSet::from([10, 11]); // the agent and its MCP server
        assert!(!left_running(Some(&base), &[10, 11]));
        assert!(!left_running(Some(&base), &[10]), "a server that ended is fine");
        assert!(left_running(Some(&base), &[10, 11, 99]));
        assert!(!left_running(None, &[10, 11, 99]), "never worked, so it started nothing");
    }

    #[test]
    fn only_what_a_person_typed_is_a_draft() {
        for typed in [&b"a"[..], b"halo", b"\r", b"\x7f", b"\x1b[200~teks\x1b[201~", b"\x1b[97;5u", b"\x1b\r"] {
            assert!(by_hand(typed), "{typed:?}");
        }
        for own in [&b"\x1b[I"[..], b"\x1b[O", b"\x1b[?1;2c", b"\x1b[<0;3;4M", b"\x1b]11;rgb:00/00/00\x07", b"\x1b[A"] {
            assert!(!by_hand(own), "{own:?}");
        }
        for gone in [&b"\r"[..], b"/clear\r", b"\x03", b"\x15"] {
            assert!(sent(gone), "{gone:?}");
        }
        for kept in [&b"a"[..], b"\x1b\r", b"\\\r", b"\x1b[200~dua\rbaris\x1b[201~"] {
            assert!(!sent(kept), "{kept:?}");
        }
    }
}
