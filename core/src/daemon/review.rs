//! FR-132 (TECH 84.3): "Cek hasil", one queue of finished work the user hasn't looked at. A row = one pane in one git folder,
//! from the start of its first unchecked turn to the end of its last one. Nothing here ticks a file, closes a row or commits
//! without the user's click: every method is on the UI channel only (SEC-20).

use super::*;
use std::path::Path;

const KEEP: usize = 200;
const DAY: u64 = 86400;
/// Kept in memory only (SEC-13)
const SPOKEN: [&str; 2] = ["title", "summary"];

/// Its lock is held while git runs, so every `review.*` method is answered on a thread of its own, never on the connection
/// that carries the keystrokes
#[derive(Default)]
pub(super) struct Board {
    items: Vec<Value>,
    last: u64,
    changed: bool,
}

/// Whose turn just ended
pub(super) struct By {
    pub pane: u64,
    pub name: String,
    pub agent: String,
    pub workspace: String,
}

fn path() -> PathBuf {
    config::path().with_file_name("review.json")
}

fn tree(v: &Value) -> Option<&str> {
    v.as_str().filter(|t| (40..=64).contains(&t.len()) && t.bytes().all(|b| b.is_ascii_hexdigit()))
}

fn open(i: &Value) -> bool {
    i["done"].is_null()
}

/// What an earlier daemon left. Its panes are gone: a row keeps the name, and nothing can be sent to it.
pub(super) fn load() -> Board {
    let text = std::fs::read_to_string(path()).unwrap_or_default();
    let v: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
    let items: Vec<Value> = v["items"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|i| i["id"].is_u64() && (i["answer"] == true || i["root"].as_str().is_some_and(|r| r.starts_with('/')) && tree(&i["before"]).is_some() && tree(&i["after"]).is_some()))
        .map(|i| {
            let mut i = i.clone();
            i["pane"] = Value::Null;
            i
        })
        .collect();
    Board { last: items.iter().filter_map(|i| i["id"].as_u64()).max().unwrap_or(0), items, changed: false }
}

/// Write the list and hold its trees. A checked row leaves after a day.
fn save(b: &mut Board) {
    let old = history::now().saturating_sub(DAY);
    let mut roots: Vec<String> = b.items.iter().filter_map(|i| i["root"].as_str().map(String::from)).collect();
    b.items.retain(|i| i["done"].as_u64().is_none_or(|t| t >= old));
    let over = b.items.len().saturating_sub(KEEP);
    b.items.drain(..over);
    roots.sort();
    roots.dedup();
    for r in &roots {
        let trees: Vec<&str> = b.items.iter().filter(|i| i["root"] == **r).flat_map(|i| [tree(&i["before"]), tree(&i["after"])]).flatten().collect();
        snap::hold(r, &trees);
    }
    let mut items = b.items.clone();
    items.iter_mut().filter_map(Value::as_object_mut).for_each(|i| SPOKEN.iter().for_each(|k| drop(i.remove(*k))));
    let _ = config::write_atomic(&path(), json!({"items": items}).to_string().as_bytes());
    b.changed = true;
}

/// A turn ended (snapshot queue). Turns of the same pane in the same folder add up to one row until the user closes it; a turn
/// that changed no file only goes to the history, and a pane's answers in a row count as one.
pub(super) fn add(board: &Mutex<Board>, by: By, t: &snap::Turn, with: &HashMap<String, Vec<String>>) {
    let mut paths = snap::changed(&t.root, &t.before, Some(&t.after));
    // a pull or another branch during the turn: what git brought and nobody touched since isn't the agent's work
    let moved = git::brought(Path::new(&t.root), t.start);
    if let Some(theirs) = &moved {
        let dirty = git::dirty(Path::new(&t.root), &[]).unwrap_or_default();
        paths.retain(|p| !theirs.contains(p) || dirty.contains(p));
    }
    let mut b = board.lock().unwrap();
    let mine = |i: &Value| i["pane"] == by.pane;
    let at = match b.items.iter().position(|i| mine(i) && open(i) && i["root"] == *t.root) {
        Some(at) => at,
        None if paths.is_empty() => {
            if let Some(i) = b.items.iter_mut().rev().find(|i| mine(i)).filter(|i| i["answer"] == true) {
                i["done"] = json!(t.end);
            } else {
                b.last += 1;
                let id = b.last;
                b.items.push(json!({"id": id, "pane": by.pane, "name": by.name, "agent": by.agent, "workspace": by.workspace, "start": t.start, "end": t.end, "answer": true, "done": t.end}));
            }
            return save(&mut b);
        }
        None => {
            b.last += 1;
            let id = b.last;
            b.items.push(json!({"id": id, "pane": by.pane, "root": t.root, "before": t.before, "start": t.start, "files": {}, "seen": {}, "notes": 0}));
            b.items.len() - 1
        }
    };
    let i = &mut b.items[at];
    (i["name"], i["agent"], i["workspace"]) = (json!(by.name), json!(by.agent), json!(by.workspace));
    (i["after"], i["end"], i["title"]) = (json!(t.after), json!(t.end), json!(t.title));
    if !t.summary.is_empty() {
        i["summary"] = json!(t.summary);
    }
    if moved.is_some() {
        i["moved"] = json!(true);
    }
    // path = the other panes that changed it during these turns (FR-131)
    for p in paths {
        let others = with.get(&p).into_iter().flatten();
        let mut all: Vec<String> = i["files"][&p].as_array().into_iter().flatten().filter_map(|n| n.as_str().map(String::from)).chain(others.cloned()).collect();
        all.sort();
        all.dedup();
        i["files"][&p] = json!(all);
    }
    let (add, del) = snap::counts(&t.root, i["before"].as_str().unwrap_or_default(), Some(&t.after)).iter().filter(|(p, ..)| i["files"].get(p).is_some()).fold((0, 0), |(a, d), (_, x, y)| (a + x.unwrap_or(0), d + y.unwrap_or(0)));
    (i["add"], i["del"]) = (json!(add), json!(del));
    save(&mut b);
}

/// The snapshot queue has no connection to the UI: `touch::watch` asks every second whether something changed
pub(super) fn take_changed(st: &State) -> bool {
    std::mem::take(&mut st.review.lock().unwrap().changed)
}

fn gone(i: &Value) -> bool {
    i["answer"] != true && ![&i["before"], &i["after"]].into_iter().all(|t| snap::held(i["root"].as_str().unwrap_or_default(), t.as_str().unwrap_or_default()))
}

/// UI `review.list`
pub(super) fn list(st: &State) -> Value {
    let items = st.review.lock().unwrap().items.clone();
    // every keystroke takes this lock: not while the files below are looked at
    let panes: HashSet<u64> = st.panes.lock().unwrap().keys().copied().collect();
    json!({"items": items.into_iter().map(|mut i| {
        i["alive"] = json!(i["pane"].as_u64().is_some_and(|p| panes.contains(&p)));
        i["gone"] = json!(gone(&i));
        i["folder"] = json!(i["root"].as_str().and_then(|r| Path::new(r).file_name()).map(|n| n.to_string_lossy()));
        i["files"] = json!(i["files"].as_object().map_or(0, |f| f.len()));
        ["before", "after", "root", "seen"].iter().for_each(|k| drop(i.as_object_mut().unwrap().remove(*k)));
        i
    }).collect::<Vec<_>>()})
}

fn item(st: &State, p: &Value) -> Result<Value, &'static str> {
    st.review.lock().unwrap().items.iter().find(|i| i["id"].is_u64() && i["id"] == p["id"]).cloned().ok_or("no_such_review")
}

fn change(st: &State, p: &Value, f: impl FnOnce(&mut Value)) -> Result<Value, &'static str> {
    let mut b = st.review.lock().unwrap();
    f(b.items.iter_mut().find(|i| i["id"].is_u64() && i["id"] == p["id"]).ok_or("no_such_review")?);
    save(&mut b);
    drop(b);
    Ok(json!({}))
}

/// A file's content now, as a mark: "" = it isn't there
fn mark(root: &str, rel: &str) -> String {
    use sha2::{Digest, Sha256};
    let p = Path::new(root).join(rel);
    let Ok(m) = std::fs::symlink_metadata(&p) else { return String::new() };
    let mut h = Sha256::new();
    if m.is_file() {
        let Ok(mut f) = std::fs::File::open(&p) else { return String::new() };
        let mut buf = vec![0; 64 << 10];
        while let Ok(n @ 1..) = io::Read::read(&mut f, &mut buf) {
            h.update(&buf[..n]);
        }
    } else {
        h.update(std::fs::read_link(&p).map(|l| l.to_string_lossy().into_owned()).unwrap_or_default());
    }
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

/// UI `review.get {id}`: the files; `{id, path}`: one file's diff. A row that is still open shows the folder as it is now,
/// because that is what a tick and a commit are about; a checked one shows what its last turn left.
pub(super) fn get(st: &State, p: &Value) -> Result<Value, &'static str> {
    let i = item(st, p)?;
    if i["answer"] == true {
        return Ok(json!({"files": []}));
    }
    if gone(&i) {
        return Err("review_gone");
    }
    let (root, before, after) = (i["root"].as_str().ok_or("io")?, i["before"].as_str().ok_or("io")?, i["after"].as_str().ok_or("io")?);
    if !Path::new(root).is_dir() {
        return Err("review_gone");
    }
    let files = i["files"].as_object().ok_or("io")?;
    let upto = (!open(&i)).then_some(after);
    if let Some(rel) = p["path"].as_str() {
        files.get(rel).ok_or("bad_params")?;
        let (diff, truncated) = snap::file_diff(root, before, upto, rel);
        return Ok(json!({"diff": diff, "truncated": truncated, "hash": mark(root, rel)}));
    }
    let again: HashSet<String> = if open(&i) { snap::changed(root, after, None).into_iter().collect() } else { HashSet::new() };
    let dirty: HashSet<String> = git::dirty(Path::new(root), &[]).unwrap_or_default().into_iter().collect();
    let out: Vec<Value> = snap::counts(root, before, upto)
        .into_iter()
        .filter(|(rel, ..)| files.contains_key(rel))
        .map(|(rel, add, del)| {
            let hash = mark(root, &rel);
            json!({"path": rel, "add": add, "del": del, "seen": i["seen"][&rel] == hash, "again": again.contains(&rel), "dirty": dirty.contains(&rel), "with": files[&rel], "hash": hash})
        })
        .collect();
    Ok(json!({"files": out}))
}

/// UI `review.seen {id, path, hash}`: the tick belongs to the content the user saw; `hash: null` takes it off
pub(super) fn seen(st: &State, p: &Value) -> Result<Value, &'static str> {
    let rel = p["path"].as_str().ok_or("bad_params")?;
    item(st, p)?["files"].get(rel).ok_or("bad_params")?;
    let hash = p["hash"].as_str().filter(|h| h.len() <= 64).map(String::from);
    change(st, p, |i| {
        if let Some(seen) = i["seen"].as_object_mut() {
            match hash {
                Some(h) => drop(seen.insert(rel.to_string(), json!(h))),
                None => drop(seen.remove(rel)),
            }
        }
    })
}

/// UI `review.done {id}`
pub(super) fn done(st: &State, p: &Value) -> Result<Value, &'static str> {
    change(st, p, |i| i["done"] = json!(history::now()))
}

/// UI `review.commit {id, message, files: {path: hash}}`: FR-23's commit, only for files of this row and only while each one
/// still has the content the user was shown. A commit git refused leaves the row open.
pub(super) fn commit(st: &State, p: &Value) -> Result<Value, &'static str> {
    let i = item(st, p)?;
    let files = p["files"].as_object().filter(|f| !f.is_empty()).ok_or("bad_params")?;
    if !open(&i) || files.keys().any(|f| i["files"].get(f).is_none()) {
        return Err("bad_params");
    }
    let root = i["root"].as_str().ok_or("io")?;
    if files.iter().any(|(rel, hash)| *hash != mark(root, rel)) {
        return Err("review_changed");
    }
    let paths: Vec<String> = files.keys().cloned().collect();
    match git::commit_files(Path::new(root), &paths, p["message"].as_str().unwrap_or_default()) {
        Ok(r) => {
            change(st, p, |i| (i["done"], i["commit"]) = (json!(history::now()), r["commit"].clone()))?;
            Ok(r)
        }
        Err(e) => Ok(e.reply()),
    }
}

/// UI `review.send {id, body, n}`: the line notes as one message from the user, to the pane that did the work
pub(super) fn send(st: &Arc<State>, peer: i32, p: &Value) -> Result<Value, &'static str> {
    let pane = item(st, p)?["pane"].as_u64().ok_or("no_such_pane")?;
    let r = ui_method(st, peer, "msg.send", &json!({"to": pane, "body": p["body"], "queue": true}))?;
    change(st, p, |i| i["notes"] = json!(i["notes"].as_u64().unwrap_or(0) + p["n"].as_u64().unwrap_or(1).min(1000)))?;
    Ok(r)
}
