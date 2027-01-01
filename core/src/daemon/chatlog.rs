//! FR-121 (TECH 76.7): a Claude Code pane's conversation for Gembala Chat, from its hooks (`profile::hook_chat`). Rows
//! are appended to `history/<key>.chat`, next to the FR-62 files: same folder rights, same 14-day sweep, so the chat is
//! still there after the daemon restarts. Every text is redacted before it is written.

use super::*;
use std::io::Write;

/// rows a pane keeps and shows; the file is cut back to these once it passes `FILE_MAX`
const KEEP: usize = 300;
const FILE_MAX: u64 = 1 << 20;

fn file(pane: &Pane) -> std::path::PathBuf {
    pane.hist.with_extension("chat")
}

fn clean(t: &str) -> String {
    crate::git::redact(&telegram::mask_secrets(t))
}

/// the row a hook sent (untrusted shape): known fields only, strings redacted
fn row(r: &Value) -> Value {
    let who = r["who"].as_str().filter(|w| ["me", "agent", "tool", "tool_end", "helper", "helper_end"].contains(w));
    let s = |k: &str| clean(r[k].as_str().unwrap_or_default());
    let diff = r["diff"].is_object().then(|| json!({"file": s_of(&r["diff"], "file"), "old": s_of(&r["diff"], "old"), "new": s_of(&r["diff"], "new")}));
    json!({"who": who, "text": s("text"), "id": r["id"].as_str(), "tool": r["tool"].as_str(), "ok": r["ok"].as_bool(), "diff": diff, "at": history::now()})
}

fn s_of(v: &Value, k: &str) -> String {
    clean(v[k].as_str().unwrap_or_default())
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
        if let Some(dir) = f.parent() {
            let _ = std::fs::DirBuilder::new().recursive(true).mode(0o700).create(dir);
        }
        if let Ok(mut out) = std::fs::OpenOptions::new().create(true).append(true).mode(0o600).open(&f) {
            let _ = out.write_all(format!("{row}\n").as_bytes());
        }
        if std::fs::metadata(&f).is_ok_and(|m| m.len() > FILE_MAX) {
            let keep: String = rows(&pane).iter().map(|r| format!("{r}\n")).collect();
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
    }
}
