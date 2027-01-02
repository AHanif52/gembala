//! FR-131 (TECH 84.2): two agents that changed the same file during their turns. Claims live in memory only, last as long
//! as the turn, and are shown to the user alone: the event never goes to the pane channel (SEC-21).
//!
//! Claude Code, OpenCode and Oh My Pi report the files they edit (`sure`). The others (Codex) don't: a change nobody
//! reported is theirs only when no one else could have made it.

use super::*;
use crate::edit::{self, Hunk, Range};
use std::time::Instant;

const MAX_TEXT: u64 = 2 << 20;
/// Agents whose own hook or plugin names the edited file
const REPORTS: [&str; 3] = ["claude", "opencode", "omp"];

struct Claim {
    pane: u64,
    sure: bool,
    ranges: Vec<Range>,
    at: u64,
}

#[derive(Default)]
struct File {
    claims: Vec<Claim>,
    /// The content after the last known change; kept only while an agent that doesn't name lines works in the folder
    text: Option<String>,
}

#[derive(Default)]
struct Shell {
    running: HashSet<String>,
    ended: Option<Instant>,
}

type Stamp = (std::time::SystemTime, u64);

/// Held while git runs, which also keeps the reports for one file in order. Only the agents' hooks and `watch` take it: the
/// UI, whose connection carries every keystroke, reads `Board`.
#[derive(Default)]
pub(super) struct Touch {
    /// (git root, path in it)
    files: HashMap<(String, String), File>,
    /// Working folder = its git root; emptied when no agent works
    roots: HashMap<PathBuf, Option<String>>,
    shells: HashMap<u64, Shell>,
    /// Changed files at the last look, per root, only while an agent there doesn't report
    seen: HashMap<String, (Instant, HashMap<String, Stamp>)>,
}

/// What the UI sees. Its lock is taken after `Touch`'s, never before, and only for a moment.
#[derive(Default)]
pub(super) struct Board {
    /// Files with claims from two panes or more, per root, muted ones included
    all: HashMap<String, Vec<Value>>,
    muted: HashSet<(String, String)>,
    /// What the UI was last told, per root
    sent: HashMap<String, Vec<Value>>,
}

/// An agent in the middle of a turn
struct Live {
    pane: u64,
    agent: String,
    root: String,
    /// Restore point from before the turn
    before: Option<String>,
}

fn live(st: &State, t: &mut Touch) -> Vec<Live> {
    let panes: Vec<(u64, Arc<Pane>)> = st.panes.lock().unwrap().iter().map(|(id, p)| (*id, p.clone())).collect();
    panes
        .into_iter()
        .filter_map(|(id, p)| {
            if !matches!(*p.status.lock().unwrap(), "working" | "blocked") {
                return None;
            }
            let agent = p.agent_name()?;
            let root = root_of(t, &folder(&p)?)?;
            let before = p.turns.lock().unwrap().open.as_ref().filter(|o| o.root == root).map(|o| o.before.clone());
            Some(Live { pane: id, agent, root, before })
        })
        .collect()
}

fn folder(p: &Pane) -> Option<PathBuf> {
    let term = p.terminal().ok()?;
    let pid = pty::busy(&term.master, term.sid).map_or(term.sid, |(pid, _)| pid);
    pty::cwd_of(pid).or_else(|| pty::cwd_of(term.sid))
}

/// A repo that runs its own filters is left alone, like restore points (FR-70): every look would run them
fn root_of(t: &mut Touch, cwd: &Path) -> Option<String> {
    t.roots.entry(cwd.to_path_buf()).or_insert_with(|| snap::root_of(cwd)).clone()
}

fn read(path: &Path) -> Option<String> {
    let m = std::fs::metadata(path).ok()?;
    (m.is_file() && m.len() <= MAX_TEXT).then(|| std::fs::read_to_string(path).ok()).flatten()
}

fn stamp(path: &Path) -> Option<Stamp> {
    let m = std::fs::symlink_metadata(path).ok().filter(|m| m.is_file())?;
    Some((m.modified().ok()?, m.len()))
}

/// Pane channel `file.edit`: `{path, hunks?}` or `{bash, on}`. The content comes from a process in the pane, so the path must
/// end up in that pane's own git folder, whatever `..` or symlink it goes through; anything else is dropped.
pub(super) fn report(st: &State, me: u64, p: &Value) {
    let Some(pane) = st.panes.lock().unwrap().get(&me).cloned() else { return };
    let mut t = st.touch.lock().unwrap();
    if let Some(id) = p["bash"].as_str() {
        let s = t.shells.entry(me).or_default();
        if p["on"] == true {
            if s.running.len() < 200 {
                s.running.insert(id.to_string());
            }
        } else {
            s.running.remove(id);
            s.ended = Some(Instant::now());
        }
        return;
    }
    let (Some(path), Some(cwd)) = (p["path"].as_str(), folder(&pane)) else { return };
    let live = live(st, &mut t);
    let Some(who) = live.iter().find(|l| l.pane == me) else { return };
    let Ok(abs) = cwd.join(path).canonicalize() else { return };
    let Some(rel) = Path::new(&who.root).canonicalize().ok().and_then(|r| abs.strip_prefix(r).ok().and_then(|r| r.to_str()).map(String::from)) else { return };
    if !abs.is_file() {
        return;
    }
    claim(&mut t, &live, who, &rel, true, edit::checked(&p["hunks"]));
    if let (Some((_, files)), Some(s)) = (t.seen.get_mut(&who.root), stamp(&abs)) {
        files.insert(rel, s);
    }
    tell(st, &t, &who.root);
}

fn claim(t: &mut Touch, live: &[Live], who: &Live, rel: &str, sure: bool, hunks: Option<Vec<Hunk>>) {
    let key = (who.root.clone(), rel.to_string());
    let path = Path::new(&who.root).join(rel);
    let keep = live.iter().any(|l| l.root == who.root && l.agent != "claude");
    let text = (keep || hunks.is_none()).then(|| read(&path)).flatten();
    let old = t.files.get(&key).and_then(|f| f.text.clone());
    let hunks = hunks.or_else(|| {
        text.as_ref()?;
        let old = old.or_else(|| snap::file_at(&who.root, who.before.as_deref(), rel)).unwrap_or_default();
        git::changed_runs(Path::new(&who.root), &old, rel)
    });
    if hunks.as_ref().is_some_and(|h| h.is_empty()) {
        return;
    }
    let hunks = hunks.unwrap_or_default();
    let f = t.files.entry(key.clone()).or_default();
    f.text = text.filter(|_| keep);
    f.claims.iter_mut().for_each(|c| edit::shift(&mut c.ranges, &hunks));
    let new = edit::written(&hunks);
    let at = history::now();
    match f.claims.iter_mut().find(|c| c.pane == who.pane) {
        Some(c) => {
            c.ranges.extend(new);
            c.ranges = edit::joined(std::mem::take(&mut c.ranges));
            (c.sure, c.at) = (c.sure && sure, at);
        }
        None => {
            f.claims.push(Claim { pane: who.pane, sure, ranges: edit::joined(new), at });
            // an ignored file (a build output) never counts as shared work
            if f.claims.len() == 2 && git::dirty(Path::new(&who.root), &[rel]).is_some_and(|d| d.is_empty()) {
                t.files.remove(&key);
            }
        }
    }
}

/// Every second: claims end with the turn. Every fifth time also: a file that equals HEAD again is no longer shared, and
/// changes nobody reported are looked up.
pub(super) fn watch(st: Arc<State>) {
    let mut n = 0u64;
    loop {
        thread::sleep(Duration::from_secs(1));
        n += 1;
        if review::take_changed(&st) {
            ui_pane_event(&st, "review.changed", json!({}));
        }
        let mut t = st.touch.lock().unwrap();
        let live = live(&st, &mut t);
        let on: HashSet<u64> = live.iter().map(|l| l.pane).collect();
        t.files.values_mut().for_each(|f| f.claims.retain(|c| on.contains(&c.pane)));
        t.files.retain(|_, f| !f.claims.is_empty());
        t.shells.retain(|p, _| on.contains(p));
        st.shared.lock().unwrap().muted.retain(|k| t.files.contains_key(k));
        let t_ref = &mut *t;
        if live.is_empty() {
            t_ref.roots.clear();
        }
        // an agent that doesn't name lines joined: its next change is compared with the files as they are now
        for ((root, rel), f) in t_ref.files.iter_mut().filter(|(k, f)| f.text.is_none() && live.iter().any(|l| l.root == k.0 && l.agent != "claude")) {
            f.text = read(&Path::new(root).join(rel));
        }
        let guess: HashSet<String> = live
            .iter()
            .filter(|l| !REPORTS.contains(&l.agent.as_str()) && live.iter().any(|o| o.root == l.root && o.pane != l.pane))
            .map(|l| l.root.clone())
            .collect();
        t.seen.retain(|r, _| guess.contains(r));
        let shared: HashSet<String> = t.files.iter().filter(|(_, f)| f.claims.len() > 1).map(|(k, _)| k.0.clone()).collect();
        drop(t);
        if n.is_multiple_of(5) {
            for root in guess.union(&shared) {
                // git runs without the lock: a slow repo must not hold an agent's hook
                let Some(dirty) = git::dirty(Path::new(root), &[]) else { continue };
                let mut t = st.touch.lock().unwrap();
                t.files.retain(|(r, p), f| r != root || f.claims.len() < 2 || dirty.contains(p));
                if guess.contains(root) {
                    unreported(&mut t, &live, root, dirty);
                }
            }
        }
        let t = st.touch.lock().unwrap();
        let roots: HashSet<String> = st.shared.lock().unwrap().all.keys().cloned().chain(shared).chain(guess).collect();
        roots.iter().for_each(|r| tell(&st, &t, r));
    }
}

/// Changes since the last look that no agent reported. ponytail: an edit the user makes in their own editor reads the
/// same way; that is why the claim says it is a guess.
fn unreported(t: &mut Touch, live: &[Live], root: &str, dirty: Vec<String>) {
    let now: HashMap<String, Stamp> = dirty.into_iter().filter_map(|p| Some((p.clone(), stamp(&Path::new(root).join(&p))?))).collect();
    let Some((last, old)) = t.seen.insert(root.to_string(), (Instant::now(), now.clone())) else { return };
    // whoever works here and could have changed a file without saying so: a Claude only through a shell command
    let could: Vec<&Live> = live
        .iter()
        .filter(|l| l.root == root && (l.agent != "claude" || t.shells.get(&l.pane).is_some_and(|s| !s.running.is_empty() || s.ended.is_some_and(|e| e >= last))))
        .collect();
    let one = match could[..] {
        [one] if !REPORTS.contains(&one.agent.as_str()) => Some(one),
        _ => None,
    };
    for (path, s) in now {
        if old.get(&path) == Some(&s) {
            continue;
        }
        if s.0.elapsed().is_ok_and(|a| a < Duration::from_secs(1)) {
            // its own report may still be on the way: looked at again next time
            let seen = &mut t.seen.get_mut(root).unwrap().1;
            match old.get(&path) {
                Some(o) => seen.insert(path, *o),
                None => seen.remove(&path),
            };
        } else if let Some(one) = one {
            claim(t, live, one, &path, false, None);
        }
    }
}

fn shared(t: &Touch, root: &str) -> Vec<Value> {
    let mut out: Vec<(&String, Value)> = t
        .files
        .iter()
        .filter(|(k, f)| k.0 == root && f.claims.len() > 1)
        .map(|((_, path), f)| {
            let mut both = Vec::new();
            for (i, a) in f.claims.iter().enumerate() {
                f.claims[i + 1..].iter().for_each(|b| both.extend(edit::overlap(&a.ranges, &b.ranges)));
            }
            let who: Vec<Value> = f.claims.iter().map(|c| json!({"pane": c.pane, "sure": c.sure, "ranges": c.ranges, "at": c.at})).collect();
            (path, json!({"path": path, "overlap": edit::joined(both), "who": who}))
        })
        .collect();
    out.sort_by_key(|(p, _)| *p);
    out.into_iter().map(|(_, v)| v).collect()
}

fn tell(st: &State, t: &Touch, root: &str) {
    let files = shared(t, root);
    let mut b = st.shared.lock().unwrap();
    if files.is_empty() {
        b.all.remove(root);
    } else {
        b.all.insert(root.to_string(), files);
    }
    show(st, &mut b, root);
}

/// Tell the UI when what it may see changed
fn show(st: &State, b: &mut Board, root: &str) {
    let mut files = b.all.get(root).cloned().unwrap_or_default();
    files.retain(|f| !b.muted.contains(&(root.to_string(), f["path"].as_str().unwrap_or_default().to_string())));
    if b.sent.get(root).map_or(files.is_empty(), |s| *s == files) {
        return;
    }
    ui_pane_event(st, "files.shared", json!({"root": root, "files": files}));
    if files.is_empty() {
        b.sent.remove(root);
    } else {
        b.sent.insert(root.to_string(), files);
    }
}

fn with_pane(f: &Value, pane: u64) -> bool {
    f["who"].as_array().is_some_and(|w| w.iter().any(|c| c["pane"] == pane))
}

/// FR-132: the files of this pane that others changed too, with the others' names
pub(super) fn with(st: &State, me: u64) -> HashMap<String, Vec<String>> {
    let all: Vec<Value> = st.shared.lock().unwrap().all.values().flatten().filter(|f| with_pane(f, me)).cloned().collect();
    let panes = st.panes.lock().unwrap();
    all.iter().map(|f| {
        let names = f["who"].as_array().into_iter().flatten().filter_map(|c| c["pane"].as_u64().filter(|p| *p != me)).filter_map(|p| Some(panes.get(&p)?.name.lock().unwrap().clone()));
        (f["path"].as_str().unwrap_or_default().to_string(), names.collect())
    }).collect()
}

/// UI `files.shared {}`: everything shared now (a UI that just connected); `{pane}`: that pane's files with their diff.
/// Runs git per file, so it is answered on a thread of its own.
pub(super) fn list(st: &State, p: &Value) -> Result<Value, &'static str> {
    let sent = st.shared.lock().unwrap().sent.clone();
    let Some(me) = p["pane"].as_u64() else {
        return Ok(json!({"roots": sent.iter().map(|(r, f)| json!({"root": r, "files": f})).collect::<Vec<_>>()}));
    };
    let Some((root, mut files)) = sent.into_iter().find(|(_, files)| files.iter().any(|f| with_pane(f, me))) else {
        return Ok(json!({"root": null, "files": []}));
    };
    files.retain(|f| with_pane(f, me));
    for f in &mut files {
        let rel = f["path"].as_str().unwrap_or_default().to_string();
        f["lines"] = json!(read(&Path::new(&root).join(&rel)).map(|s| s.lines().count()));
        f["diff"] = json!(git::file_diff(Path::new(&root), &rel));
    }
    Ok(json!({"root": root, "files": files}))
}

/// UI `files.mute {pane, path}`: quiet until both turns are over
pub(super) fn mute(st: &State, p: &Value) -> Result<Value, &'static str> {
    let (me, path) = (p["pane"].as_u64().ok_or("bad_params")?, p["path"].as_str().ok_or("bad_params")?);
    let mut b = st.shared.lock().unwrap();
    let root = b.sent.iter().find(|(_, files)| files.iter().any(|f| f["path"] == path && with_pane(f, me))).map(|(r, _)| r.clone()).ok_or("not_shared")?;
    b.muted.insert((root.clone(), path.to_string()));
    show(st, &mut b, &root);
    Ok(json!({}))
}
