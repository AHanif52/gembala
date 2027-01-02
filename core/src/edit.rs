//! FR-131 (TECH 84.2): which lines an agent's edit changed. Claude's own edit hook already carries the patch, so no file
//! content leaves the hook; agents that only name the file are compared by the daemon (`daemon/touch.rs`).

use serde_json::{Value, json};

/// One changed run: old start, old lines, new start, new lines. Starts are 1-based; for an empty side the start is the
/// line that follows it.
pub type Hunk = [u32; 4];
/// First and last line, 1-based, both included
pub type Range = (u32, u32);

const MAX_HUNKS: usize = 500;
const MAX_RANGES: usize = 200;

/// Claude's PreToolUse/PostToolUse input, cut down to what the daemon needs: the edited file with its changed runs, or a
/// shell command starting or ending (what a command changes is never reported). `None` = any other tool.
pub fn claude(p: &Value) -> Option<Value> {
    let after = match p["hook_event_name"].as_str()? {
        "PreToolUse" => false,
        "PostToolUse" => true,
        _ => return None,
    };
    let input = &p["tool_input"];
    match p["tool_name"].as_str()? {
        // one left in the background keeps changing files after the hook: it counts until the turn ends
        "Bash" if !after || input["run_in_background"] != true => Some(json!({"bash": p["tool_use_id"], "on": !after})),
        "Edit" | "Write" | "MultiEdit" | "NotebookEdit" if after => {
            let path = input["file_path"].as_str().or(input["notebook_path"].as_str())?;
            Some(json!({"path": path, "hunks": from_patch(&p["tool_response"])}))
        }
        _ => None,
    }
}

/// `None` = the answer doesn't say which lines
fn from_patch(r: &Value) -> Option<Vec<Hunk>> {
    let patch = r["structuredPatch"].as_array()?;
    if patch.is_empty() {
        let new = r["content"].as_str()?;
        if r["type"] == "create" {
            return Some(vec![[1, 0, 1, new.lines().count() as u32]]);
        }
        return (r["originalFile"].as_str() == Some(new)).then(Vec::new);
    }
    let mut out: Vec<Hunk> = Vec::new();
    for h in patch {
        let num = |k: &str| h[k].as_u64().and_then(|n| u32::try_from(n).ok());
        let (mut old, mut new) = (num("oldStart")?, num("newStart")?);
        let mut run: Hunk = [old, 0, new, 0];
        for l in h["lines"].as_array()? {
            match l.as_str()?.as_bytes().first() {
                Some(b'-') => (run[1], old) = (run[1] + 1, old.saturating_add(1)),
                Some(b'+') => (run[3], new) = (run[3] + 1, new.saturating_add(1)),
                Some(b'\\') => {} // "\ No newline at end of file"
                _ => {
                    (old, new) = (old.saturating_add(1), new.saturating_add(1));
                    if run[1] + run[3] > 0 {
                        out.push(run);
                    }
                    run = [old, 0, new, 0];
                }
            }
        }
        if run[1] + run[3] > 0 {
            out.push(run);
        }
    }
    (out.len() <= MAX_HUNKS).then_some(out)
}

/// The `@@ -a,b +c,d @@` headers of a `git diff -U0`
pub fn from_diff(text: &str) -> Vec<Hunk> {
    let side = |s: &str| -> Option<(u32, u32)> {
        let (start, n) = s[1..].split_once(',').unwrap_or((&s[1..], "1"));
        let (start, n) = (start.parse::<u32>().ok()?, n.parse::<u32>().ok()?);
        Some((if n == 0 { start.saturating_add(1) } else { start }, n))
    };
    text.lines()
        .filter_map(|l| {
            let mut w = l.strip_prefix("@@ ")?.split(' ');
            let ((a, b), (c, d)) = (side(w.next().filter(|s| s.starts_with('-'))?)?, side(w.next().filter(|s| s.starts_with('+'))?)?);
            Some([a, b, c, d])
        })
        .take(MAX_HUNKS)
        .collect()
}

/// Hunks sent over the pane channel: numbers only, in order, and not more than the limit (the process there is not trusted)
pub fn checked(v: &Value) -> Option<Vec<Hunk>> {
    let list = v.as_array().filter(|a| a.len() <= MAX_HUNKS)?;
    let out: Vec<Hunk> = list
        .iter()
        .map(|h| {
            let h = h.as_array().filter(|h| h.len() == 4)?;
            let n = |i: usize| h[i].as_u64().filter(|n| *n <= 10_000_000).map(|n| n as u32);
            Some([n(0)?, n(1)?, n(2)?, n(3)?])
        })
        .collect::<Option<_>>()?;
    let in_order = out.windows(2).all(|w| w[1][0] >= w[0][0] + w[0][1] && w[1][2] >= w[0][2] + w[0][3]);
    in_order.then_some(out)
}

/// The lines these hunks wrote. A pure deletion has none left, so the line that took its place stands for it.
pub fn written(hunks: &[Hunk]) -> Vec<Range> {
    hunks.iter().map(|h| (h[2].max(1), (h[2] + h[3].max(1) - 1).max(1))).collect()
}

/// Where earlier ranges are after the file changed by `hunks`
pub fn shift(ranges: &mut [Range], hunks: &[Hunk]) {
    let moved = |l: u32, end: bool| -> u32 {
        let Some(h) = hunks.iter().rev().find(|h| h[0] <= l) else { return l };
        // the numbers come from a process in the pane and add up over its reports
        let (old, new) = (h[0].saturating_add(h[1]), h[2].saturating_add(h[3]));
        if l >= old {
            return (l - old).saturating_add(new);
        }
        if end { new.saturating_sub(1) } else { h[2] }
    };
    for r in ranges {
        let start = moved(r.0, false).max(1);
        *r = (start, moved(r.1, true).max(start));
    }
}

/// Sorted, with touching ranges joined
pub fn joined(mut ranges: Vec<Range>) -> Vec<Range> {
    ranges.sort_unstable();
    let mut out: Vec<Range> = Vec::new();
    for r in ranges {
        match out.last_mut() {
            Some(last) if r.0 <= last.1.saturating_add(1) => last.1 = last.1.max(r.1),
            _ => out.push(r),
        }
    }
    out.truncate(MAX_RANGES);
    out
}

pub fn overlap(a: &[Range], b: &[Range]) -> Vec<Range> {
    a.iter().flat_map(|x| b.iter().map(move |y| (x.0.max(y.0), x.1.min(y.1)))).filter(|(s, e)| s <= e).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn post(tool: &str, input: Value, resp: Value) -> Value {
        json!({"hook_event_name": "PostToolUse", "tool_name": tool, "tool_use_id": "t1", "tool_input": input, "tool_response": resp})
    }

    #[test]
    fn claude_edit_names_only_the_changed_lines() {
        // the real shape (Claude Code 2.1.352): three lines of context around the change
        let r = json!({"structuredPatch": [{"oldStart": 1, "oldLines": 5, "newStart": 1, "newLines": 6, "lines": [" a", "-b", "+B2", "+B3", " c", " d", " e"]}]});
        let got = claude(&post("Edit", json!({"file_path": "/r/x", "new_string": "rahasia"}), r)).unwrap();
        assert_eq!(got, json!({"path": "/r/x", "hunks": [[2, 1, 2, 2]]}), "no file content goes along");
        let new = claude(&post("Write", json!({"file_path": "/r/y"}), json!({"type": "create", "content": "1\n2\n", "structuredPatch": []}))).unwrap();
        assert_eq!(new["hunks"], json!([[1, 0, 1, 2]]));
        let same = claude(&post("Write", json!({"file_path": "/r/y"}), json!({"type": "update", "content": "1", "originalFile": "1", "structuredPatch": []}))).unwrap();
        assert_eq!(same["hunks"], json!([]));
        // no patch in the answer: the daemon compares the file itself
        assert_eq!(claude(&post("NotebookEdit", json!({"notebook_path": "/r/n"}), json!({}))).unwrap()["hunks"], Value::Null);
        assert_eq!(claude(&post("Read", json!({"file_path": "/r/x"}), json!({}))), None);
    }

    #[test]
    fn claude_shell_commands_are_marked_while_they_run() {
        let ev = |name: &str, bg: bool| claude(&json!({"hook_event_name": name, "tool_name": "Bash", "tool_use_id": "t", "tool_input": {"command": "sed", "run_in_background": bg}}));
        assert_eq!(ev("PreToolUse", false).unwrap(), json!({"bash": "t", "on": true}));
        assert_eq!(ev("PostToolUse", false).unwrap(), json!({"bash": "t", "on": false}));
        assert_eq!(ev("PostToolUse", true), None, "a background command is still running");
    }

    #[test]
    fn diff_headers() {
        assert_eq!(from_diff("--- a\n+++ b\n@@ -2 +2,2 @@ fn x\n-b\n+B\n@@ -9,0 +11 @@\n+z\n@@ -12,2 +13,0 @@\n"), vec![[2, 1, 2, 2], [10, 0, 11, 1], [12, 2, 14, 0]]);
    }

    #[test]
    fn earlier_ranges_follow_later_edits() {
        let at = |r: Range, h: &[Hunk]| {
            let mut v = vec![r];
            shift(&mut v, h);
            v[0]
        };
        assert_eq!(at((400, 410), &[[1, 0, 1, 50]]), (450, 460), "lines added above");
        assert_eq!(at((400, 410), &[[500, 3, 500, 9]]), (400, 410), "below: unchanged");
        assert_eq!(at((400, 410), &[[405, 0, 405, 5]]), (400, 415), "added in the middle");
        assert_eq!(at((400, 410), &[[395, 20, 395, 2]]), (395, 396), "replaced with everything around it");
        assert_eq!(at((400, 410), &[[10, 2, 10, 0], [405, 1, 403, 1]]), (398, 408), "two hunks in one edit");
        // hundreds of huge reports: the numbers stop at the limit
        let mut far = vec![(1, 2)];
        (0..600).for_each(|_| shift(&mut far, &[[1, 0, 1, 10_000_000]]));
        assert_eq!(far, vec![(u32::MAX, u32::MAX)]);
        // two agents on the same lines, in either order
        let mut a = written(&[[402, 1, 402, 30]]);
        let b: Vec<Hunk> = vec![[420, 2, 420, 4]];
        shift(&mut a, &b);
        assert_eq!(overlap(&a, &written(&b)), vec![(420, 423)]);
        assert_eq!(overlap(&[(1, 5)], &[(6, 9)]), vec![]);
        assert_eq!(joined(vec![(6, 9), (1, 5), (20, 21)]), vec![(1, 9), (20, 21)]);
    }

    #[test]
    fn hunks_from_the_pane_channel_are_checked() {
        assert_eq!(checked(&json!([[1, 0, 1, 2]])), Some(vec![[1, 0, 1, 2]]));
        for bad in [json!(null), json!([[1, 2]]), json!([[1, 0, 1, -2]]), json!([[1, 0, 1, 99_999_999]]), json!([[9, 1, 9, 1], [1, 1, 1, 1]]), json!(vec![[1, 0, 1, 1]; 501])] {
            assert_eq!(checked(&bad), None, "{}", bad.to_string().chars().take(60).collect::<String>());
        }
    }
}
