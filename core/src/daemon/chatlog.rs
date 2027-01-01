//! FR-121 (TECH 76.7): a Claude Code pane's conversation for Gembala Chat, from its hooks (`profile::hook_chat`). Rows
//! are appended to `history/<key>.chat`, next to the FR-62 files: same folder rights, same 14-day sweep, so the chat is
//! still there after the daemon restarts. Every text is redacted before it is written.

use super::*;
use std::io::Write;

/// rows a pane shows; the file is cut back to these, and to half of `FILE_MAX`, once it passes `FILE_MAX`
const KEEP: usize = 300;
const FILE_MAX: usize = 1 << 20;
/// Hooks of parallel steps arrive together: a row appended while the file is being cut back would be lost.
/// ponytail: one lock for every pane, per pane if writes ever queue up
static WRITE: Mutex<()> = Mutex::new(());

fn file(pane: &Pane) -> std::path::PathBuf {
    pane.hist.with_extension("chat")
}

/// redacted first, then cut: a cut in front of the redaction could leave half a secret that no pattern knows
fn clean(v: &Value, max: usize) -> String {
    crate::git::redact(&telegram::mask_secrets(v.as_str().unwrap_or_default())).chars().take(max).collect()
}

/// the row a hook sent (untrusted shape): known fields only, strings redacted and bounded
fn row(r: &Value) -> Value {
    let who = r["who"].as_str().filter(|w| ["me", "agent", "tool", "tool_end", "helper", "helper_end"].contains(w));
    let d = &r["diff"];
    let diff = d.is_object().then(|| json!({"file": clean(&d["file"], 1000), "old": clean(&d["old"], 2000), "new": clean(&d["new"], 2000)}));
    let name = |k: &str| r[k].as_str().map(|_| clean(&r[k], 200));
    json!({"who": who, "text": clean(&r["text"], 8000), "id": name("id"), "tool": name("tool"), "ok": r["ok"].as_bool(), "diff": diff, "at": history::now()})
}

/// the newest lines that fit in `KEEP` rows and `max` bytes, oldest first
fn newest(text: &str, max: usize) -> String {
    let mut left = max;
    let mut keep: Vec<&str> = text.lines().rev().take(KEEP).take_while(|l| { let fits = l.len() < left; left = left.saturating_sub(l.len() + 1); fits }).collect();
    keep.reverse();
    keep.iter().map(|l| format!("{l}\n")).collect()
}

/// TECH 76.7: a message from Gembala Chat, typed into Claude's prompt with its Enter. Refused here and not only in the
/// UI, because the same Enter would pick an option of a permission dialog or picker, and run the text as a command once
/// Claude has left the pane to its shell.
pub(super) fn send(st: &State, id: u64, pane: &Pane, text: &str) -> Result<(), &'static str> {
    let t = pane.terminal()?;
    // TECH 76.9: the CLI agents whose hooks feed the chat; a permission dialog on screen = `blocked`, refused below
    if !matches!(pane.agent_name().as_deref(), Some("claude" | "codex" | "opencode")) {
        return Err("chat_no_agent");
    }
    if st.harness.lock().unwrap().is_locked(id) {
        return Err("driver_locked");
    }
    let body = crate::msg::sanitize(text)?;
    if body.trim().is_empty() {
        return Err("bad_params");
    }
    // the screen too: Claude's hook names a dialog only after it is up, and `/model` style pickers have no hook at all
    let screen = t.view.lock().unwrap().0.tail(12);
    if telegram::picker_screen(&screen) || pty::busy(&t.master, t.sid).is_some() && pty::wants_password(&t.master) {
        return Err("chat_blocked");
    }
    mobile::write_unblocked(st, id, pane, &crate::msg::paste(body.trim())).map_err(|e| if e == "blocked" { "chat_blocked" } else { e })
}

pub(super) fn push(st: &State, id: u64, r: &Value) {
    let Some(pane) = st.panes.lock().unwrap().get(&id).cloned() else { return };
    let row = row(r);
    if row["who"].is_null() {
        return;
    }
    let f = file(&pane);
    {
        use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
        let _one = WRITE.lock().unwrap();
        if let Some(dir) = f.parent() {
            let _ = std::fs::DirBuilder::new().recursive(true).mode(0o700).create(dir);
        }
        if let Ok(mut out) = std::fs::OpenOptions::new().create(true).append(true).mode(0o600).open(&f) {
            let _ = out.write_all(format!("{row}\n").as_bytes());
        }
        if std::fs::metadata(&f).is_ok_and(|m| m.len() > FILE_MAX as u64) {
            let keep = newest(&std::fs::read_to_string(&f).unwrap_or_default(), FILE_MAX / 2);
            let tmp = f.with_extension("chat.tmp");
            if std::fs::OpenOptions::new().create(true).write(true).truncate(true).mode(0o600).open(&tmp).and_then(|mut o| o.write_all(keep.as_bytes())).is_ok() {
                let _ = std::fs::rename(&tmp, &f);
            }
        }
    }
    ui_pane_event(st, "pane.chat", json!({"pane": id, "row": row}));
}

/// the last `KEEP` rows of this pane's chat, oldest first
pub(super) fn rows(pane: &Pane) -> Vec<Value> {
    let Ok(text) = std::fs::read_to_string(file(pane)) else { return Vec::new() };
    let all: Vec<Value> = text.lines().filter_map(|l| serde_json::from_str(l).ok()).collect();
    all[all.len().saturating_sub(KEEP)..].to_vec()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// unknown kinds are dropped, a secret in a step never reaches the file
    #[test]
    fn row_keeps_known_fields_and_redacts() {
        assert!(row(&json!({"who": "system", "text": "x"}))["who"].is_null());
        let r = row(&json!({"who": "tool", "id": "t1", "tool": "Bash", "text": "curl -H 'Authorization: Bearer ghp_abcdefghijklmnopqrstuvwxyz0123456789'", "evil": 1}));
        assert_eq!(r["who"], "tool");
        assert_eq!(r["id"], "t1");
        assert!(r.get("evil").is_none());
        assert!(!r["text"].as_str().unwrap().contains("ghp_abcdefghijklmnopqrstuvwxyz0123456789"), "{r}");
        let long = row(&json!({"who": "tool", "tool": "x".repeat(9000), "text": "y".repeat(9000)}));
        assert_eq!((long["tool"].as_str().unwrap().len(), long["text"].as_str().unwrap().len()), (200, 8000));
    }

    /// cutting back keeps the newest rows, within both limits
    #[test]
    fn newest_rows_fit_in_bytes_and_count() {
        assert_eq!(newest("aaaa\nbb\ncc\n", 7), "bb\ncc\n");
        let many: String = (0..KEEP + 5).map(|i| format!("{i}\n")).collect();
        let kept = newest(&many, FILE_MAX);
        assert_eq!((kept.lines().count(), kept.lines().next()), (KEEP, Some("5")));
        let big = format!("{}\n", "z".repeat(10_000)).repeat(KEEP);
        assert!(newest(&big, FILE_MAX / 2).len() <= FILE_MAX / 2);
    }
}
