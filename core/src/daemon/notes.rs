//! FR-128 (TECH 77.2): the notification history, kept by the daemon so it outlives the app (100 rows), and a 24-hour
//! log of agent status changes for "Selama lu pergi". Neither holds a task label (FR-69, RAM only) or what a request asks
//! (SEC-33): the UI takes those from the live pane when it shows a row. Both files are written 0600 in a 0700 folder.

use serde_json::{json, Value};
use std::io::Write;
use std::path::{Path, PathBuf};

pub const MAX: usize = 100;
/// an event noted without `ref`: the same pane + kind inside this many seconds is the same one (TECH 27.3 rule 2). The
/// second app noting it gets `fresh = false` and posts no pop up or banner of its own
const REPEAT: u64 = 60;
const DAY: u64 = 24 * 3600;
pub const KINDS: &[&str] = &["permission", "answer", "password", "limit", "approve", "failed", "done"];

fn read(path: &Path) -> Vec<Value> {
    std::fs::read_to_string(path).unwrap_or_default().lines().filter_map(|l| serde_json::from_str::<Value>(l).ok()).filter(Value::is_object).collect()
}

/// whole file through a temp file; write failures are ignored (a history row is not worth failing the event for)
fn write(path: &Path, rows: &[Value]) {
    use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
    if let Some(dir) = path.parent() {
        let _ = std::fs::DirBuilder::new().recursive(true).mode(0o700).create(dir);
    }
    let tmp = path.with_extension("tmp");
    let text: String = rows.iter().map(|r| format!("{r}\n")).collect();
    let ok = std::fs::OpenOptions::new().create(true).write(true).truncate(true).mode(0o600).open(&tmp).and_then(|mut f| f.write_all(text.as_bytes()));
    if ok.is_ok() {
        let _ = std::fs::rename(&tmp, path);
    }
}

pub struct Notes {
    rows: Vec<Value>,
    /// last id read from disk: a request's number (`status_seq`) starts over with the daemon, so older rows never match
    old: u64,
    path: PathBuf,
}

impl Notes {
    pub fn load(path: PathBuf) -> Notes {
        let mut rows = read(&path);
        rows.drain(..rows.len().saturating_sub(MAX));
        let old = rows.last().and_then(|r| r["id"].as_u64()).unwrap_or(0);
        Notes { rows, old, path }
    }

    /// `(id, fresh)`; `key` = the pane's history key (the same across daemon restarts), `reason` = an FR-84 code,
    /// `rf` = which event ("" = unknown): the same key + kind + ref is one event while this daemon runs, two refs are two
    #[allow(clippy::too_many_arguments)]
    pub fn add(&mut self, key: &str, pane: u64, agent: &str, kind: &str, reason: &str, rf: &str, now: u64) -> (u64, bool) {
        let same = |r: &&Value| {
            r["id"].as_u64().unwrap_or(0) > self.old && r["key"] == key && r["kind"] == kind && r["ref"] == rf
                && (!rf.is_empty() || now.saturating_sub(r["at"].as_u64().unwrap_or(0)) < REPEAT)
        };
        if let Some(r) = self.rows.iter().rev().find(same) {
            return (r["id"].as_u64().unwrap_or(0), false);
        }
        let id = self.rows.last().and_then(|r| r["id"].as_u64()).unwrap_or(0) + 1;
        self.rows.push(json!({"id": id, "key": key, "pane": pane, "agent": agent, "kind": kind, "reason": reason, "ref": rf, "at": now, "seen": false}));
        self.rows.drain(..self.rows.len().saturating_sub(MAX));
        write(&self.path, &self.rows);
        (id, true)
    }

    /// `None` = every row
    pub fn seen(&mut self, ids: Option<&[u64]>) {
        for r in &mut self.rows {
            if ids.is_none_or(|ids| r["id"].as_u64().is_some_and(|id| ids.contains(&id))) {
                r["seen"] = json!(true);
            }
        }
        write(&self.path, &self.rows);
    }

    /// newest first
    pub fn list(&self) -> Vec<Value> {
        self.rows.iter().rev().cloned().collect()
    }
}

pub struct StatusLog {
    rows: Vec<Value>,
    path: PathBuf,
}

impl StatusLog {
    pub fn load(path: PathBuf, now: u64) -> StatusLog {
        let mut log = StatusLog { rows: read(&path), path };
        log.rows.retain(|r| now.saturating_sub(r["at"].as_u64().unwrap_or(0)) < DAY);
        log
    }

    /// appended; the file is rewritten only when rows older than a day were dropped
    pub fn push(&mut self, key: &str, pane: u64, agent: &str, status: &str, now: u64) {
        let row = json!({"key": key, "pane": pane, "agent": agent, "status": status, "at": now});
        let before = self.rows.len();
        self.rows.retain(|r| now.saturating_sub(r["at"].as_u64().unwrap_or(0)) < DAY);
        self.rows.push(row.clone());
        if self.rows.len() <= before {
            write(&self.path, &self.rows);
        } else {
            use std::os::unix::fs::OpenOptionsExt;
            let ok = std::fs::OpenOptions::new().create(true).append(true).mode(0o600).open(&self.path).and_then(|mut f| writeln!(f, "{row}"));
            if ok.is_err() {
                write(&self.path, &self.rows);
            }
        }
    }

    pub fn since(&self, at: u64) -> Vec<Value> {
        self.rows.iter().filter(|r| r["at"].as_u64().unwrap_or(0) >= at).cloned().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("gembala-notes-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d.join(format!("{name}.jsonl"))
    }

    #[test]
    fn notes_keep_100_survive_a_restart_and_one_event_is_fresh_once() {
        let p = tmp("notes");
        let mut n = Notes::load(p.clone());
        assert_eq!(n.add("k1", 3, "claude", "permission", "permission", "", 1000), (1, true));
        // without a ref: a second app noting the same event, then the same kind a minute later = a new event
        assert_eq!(n.add("k1", 3, "claude", "permission", "permission", "", 1030), (1, false));
        assert_eq!(n.add("k1", 3, "claude", "permission", "permission", "", 1061), (2, true));
        // with a ref: two requests (or two messages) in the same minute are two, one ref from both apps is one
        assert_eq!(n.add("k1", 3, "claude", "permission", "permission", "7", 1062), (3, true));
        assert_eq!(n.add("k1", 3, "claude", "permission", "permission", "8", 1070), (4, true));
        assert_eq!(n.add("k1", 3, "claude", "permission", "permission", "7", 1500), (3, false));
        assert_eq!(n.add("k1", 3, "claude", "approve", "", "msg_a", 1501), (5, true));
        assert_eq!(n.add("k1", 3, "claude", "approve", "", "msg_b", 1502), (6, true));
        for i in 0..120 {
            n.add(&format!("k{i}"), i, "codex", "done", "", "", 2000 + i);
        }
        n.seen(Some(&[126]));
        // after a daemon restart request numbers start over: the same ref is a new event
        let q = tmp("restart");
        Notes::load(q.clone()).add("k1", 3, "claude", "permission", "", "4", 100);
        assert_eq!(Notes::load(q).add("k1", 3, "claude", "permission", "", "4", 110), (2, true));
        let back = Notes::load(p);
        let rows = back.list();
        assert_eq!((rows.len(), rows[0]["id"].as_u64(), rows[99]["id"].as_u64()), (MAX, Some(126), Some(27)));
        assert_eq!((&rows[0]["seen"], &rows[1]["seen"]), (&json!(true), &json!(false)));
        // nothing beyond the row's fields: no task label, no request text
        let keys: Vec<_> = rows[0].as_object().unwrap().keys().cloned().collect();
        assert_eq!(keys, ["agent", "at", "id", "key", "kind", "pane", "reason", "ref", "seen"]);
    }

    #[test]
    fn status_log_drops_what_is_older_than_a_day() {
        let p = tmp("status");
        let mut log = StatusLog::load(p.clone(), 0);
        log.push("k1", 1, "claude", "working", 100);
        log.push("k1", 1, "claude", "done", 200);
        log.push("k2", 2, "codex", "blocked", 100 + DAY);
        assert_eq!(log.since(0).len(), 2, "the row at 100 is a day old");
        let back = StatusLog::load(p, 250 + DAY);
        assert_eq!(back.since(0).iter().map(|r| r["status"].as_str().unwrap()).collect::<Vec<_>>(), ["blocked"]);
        assert_eq!(back.since(150 + DAY).len(), 0);
    }
}
