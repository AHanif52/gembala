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

fn record(pane: &Pane) -> Value {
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
    let live: Vec<Arc<Pane>> = st.panes.lock().unwrap().values().filter(|p| p.terminal().is_ok() && !p.closing.load(Ordering::Relaxed)).cloned().collect();
    let mut list: Vec<Value> = live.iter().map(|p| record(p)).collect();
    list.sort_by(|a, b| a["key"].as_str().cmp(&b["key"].as_str()));
    list.extend(st.asleep.lock().unwrap().iter().cloned());
    let text = json!({"panes": list}).to_string();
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
    let mut rec = record(&pane);
    let busy = matches!(rec["status"].as_str(), Some("working" | "blocked"));
    if busy && p["force"].as_bool() != Some(true) {
        return Err("busy");
    }
    rec["state"] = json!(if busy { "keputus" } else { "tidur" });
    rec["since"] = json!(unix_now());
    st.asleep.lock().unwrap().push(rec);
    close_pane(st, id, &pane);
    save(st);
    Ok(json!({"key": pane.key}))
}

pub fn method(st: &Arc<State>, m: &str, p: &Value) -> Res {
    if !st.headless {
        return Err("not_headless");
    }
    if m == "host.panes" {
        return Ok(json!({"asleep": *st.asleep.lock().unwrap()}));
    }
    if m == "host.sleep" {
        return sleep(st, p);
    }
    let key = p["key"].as_str().ok_or("bad_params")?;
    let rec = st.asleep.lock().unwrap().iter().find(|r| r["key"] == key).cloned().ok_or("no_such_pane")?;
    let out = match m {
        "host.forget" => json!({}),
        "host.wake" => {
            let session = rec["session"].as_str();
            // an agent without a known session would start a new one: only when the user asked for exactly that
            if rec["agent"] != "shell" && session.is_none() && p["fresh"].as_bool() != Some(true) {
                return Err("no_session");
            }
            let mut q = rec["born"].clone();
            for k in ["name", "aliases", "cwd", "workspace"] {
                q[k] = rec[k].clone();
            }
            q["history"] = json!(key);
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
            create_pane(st, &q, &[])?
        }
        _ => return Err("unknown_method"),
    };
    st.asleep.lock().unwrap().retain(|r| r["key"] != key);
    save(st);
    Ok(out)
}
