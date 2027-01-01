//! Agent profiles (FR-18, 29, 30, 32, 33; SEC-32) and detection of installed agents (FR-28, 31).
//! Launch commands are built here as shell text with every user-supplied part quoted.

use serde_json::{Value, json};
use std::io::{Read, Write};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use crate::diag::Diag;

#[derive(Clone, Debug, PartialEq)]
pub struct Profile {
    pub id: String,
    pub name: String,
    pub agent: String,
    /// Empty = interactive login shell.
    pub command: String,
    pub args: Vec<String>,
    /// Empty = follow the focused pane (FR-30). `~` becomes `$HOME`.
    pub cwd: String,
    pub env: Vec<(String, String)>,
    /// References only: `op://…` or `keychain:service/account` (SEC-32; read with `security` on macOS and `secret-tool`
    /// on Linux, see `os::secret_cmd`).
    pub secret_env: Vec<(String, String)>,
    /// FR-56: summarize output when the agent exits (on by default).
    pub summarize: bool,
    /// FR-40: notifications for panes from this profile (on by default).
    pub notify: bool,
    /// FR-70: restore points per agent turn for panes from this profile (on by default).
    pub checkpoints: bool,
    /// SEC-5: recipient policy `auto` | `confirm` | `deny`
    pub policy: String,
    /// FR-64: the agent's own permission mode, `default` | `auto`; Gembala only adds launch flags (see `permission_flags`)
    pub permission: String,
    /// SEC-3 fallback: hand out `GEMBALA_TOKEN` (e.g. an agent running inside tmux)
    pub token: bool,
    /// FR-61: the profile's default `[[account]]` id; empty = Utama
    pub account: String,
    /// FR-13: role and workspace brief for this pane (not from the profile config), go into the launch hint
    pub brief: String,
    /// FR-13: read-only role; Claude is locked through `--disallowedTools`, other agents only get a hint
    pub readonly: bool,
    /// FR-78: add-on flags for this pane's workspace (set at launch, not from the profile config)
    pub addons: Vec<String>,
    /// FR-27: token saver for panes of this profile; None follows `[harness] token_saver`
    pub token_saver: Option<bool>,
}

/// (agent, name, command, install command shown when missing, tested major.minor version)
/// Install commands checked against how they were installed on the dev machine 1 Nov 2026; codex not yet (TECH section 7).
const AGENTS: &[(&str, &str, &str, &str, &str)] = &[
    ("claude", "Claude Code", "claude", "brew install --cask claude-code", "2.1"),
    ("codex", "Codex", "codex", "npm install -g @openai/codex", "0.167"),
    ("opencode", "OpenCode", "opencode", "brew install anomalyco/tap/opencode", "1.19"),
    ("omp", "Oh My Pi", "omp", "brew install can1357/tap/omp", "18.18"),
    ("commandcode", "Command Code", "commandcode", "npm i -g command-code", "1.88"),
    ("gemini", "Gemini CLI", "gemini", "brew install gemini-cli", "0.67"),
    ("agy", "Antigravity CLI", "agy", "brew install --cask antigravity-cli", "1.5"),
];

/// How to install an agent on this machine. Linux (hosts, FR-125) has no Homebrew: the makers' own installers, which
/// fetch a ready program into the home folder without sudo; Gemini and Command Code only exist for Node (checked at the
/// makers' sites 31 Dec 2026).
fn install_of(agent: &str) -> Option<&'static str> {
    let linux = match agent {
        "claude" => "curl -fsSL https://claude.ai/install.sh | bash",
        "codex" => "curl -fsSL https://chatgpt.com/codex/install.sh | sh",
        "opencode" => "curl -fsSL https://opencode.ai/install | bash",
        "omp" => "curl -fsSL https://omp.sh/install | sh",
        "agy" => "curl -fsSL https://antigravity.google/cli/install.sh | bash",
        "gemini" => "npm install -g @google/gemini-cli",
        _ => "",
    };
    if cfg!(target_os = "linux") && !linux.is_empty() {
        return Some(linux);
    }
    AGENTS.iter().find(|a| a.0 == agent).map(|a| a.3)
}

/// agent kinds Gembala knows (recipes name agents by these)
pub fn agent_ids() -> impl Iterator<Item = &'static str> {
    AGENTS.iter().map(|a| a.0)
}

pub fn builtin() -> Vec<Profile> {
    let shell = Profile {
        id: "shell".into(),
        name: "Shell".into(),
        agent: "shell".into(),
        command: String::new(),
        args: vec![],
        cwd: String::new(),
        env: vec![],
        secret_env: vec![],
        summarize: true,
        notify: true,
        checkpoints: true,
        policy: "auto".into(),
        permission: "default".into(),
        token: false,
        account: String::new(),
        brief: String::new(),
        readonly: false,
        addons: vec![],
        token_saver: None,
    };
    let agents = AGENTS.iter().map(|(agent, name, cmd, _, _)| Profile {
        id: agent.to_string(),
        name: name.to_string(),
        agent: agent.to_string(),
        command: cmd.to_string(),
        permission: if *agent == "omp" { "auto" } else { "default" }.into(),
        ..shell.clone()
    });
    std::iter::once(shell.clone()).chain(agents).collect()
}

/// SEC-12/SEC-32: values that look like secret keys.
pub const SECRET: &[&str] = &["sk-ant-", "sk-", "ghp_", "github_pat_", "AKIA", "PRIVATE KEY", "xoxb-", "xoxp-"];

/// Position of `pat` not glued to the end of another word (`task-list` isn't `sk-`).
pub fn word_start(s: &str, pat: &str) -> Option<usize> {
    s.match_indices(pat).map(|(i, _)| i).find(|&i| !s[..i].chars().next_back().is_some_and(|c| c.is_alphanumeric() || c == '_' || c == '-'))
}

fn ok_text(s: &str, max: usize) -> bool {
    s.len() <= max && !s.chars().any(char::is_control)
}

fn ok_env_name(s: &str) -> bool {
    !s.is_empty() && s.len() <= 64 && s.chars().next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_') && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

fn ok_ref(s: &str) -> bool {
    let chars = |t: &str, extra: &str| !t.is_empty() && t.chars().all(|c| c.is_ascii_alphanumeric() || " ._-".contains(c) || extra.contains(c));
    if let Some(r) = s.strip_prefix("op://") {
        return chars(r, "/") && r.split('/').count() >= 3;
    }
    match s.strip_prefix("keychain:").and_then(|r| r.split_once('/')) {
        Some((svc, acct)) => chars(svc, "") && chars(acct, "@"),
        None => false,
    }
}

/// `[[profile]]` from config: same id as a built-in = overrides the filled parts; new id = extra profile.
pub fn from_config(tables: &[&dyn toml_edit::TableLike]) -> (Vec<Profile>, Vec<Diag>) {
    let mut out = builtin();
    let mut errors = Vec::new();
    for (i, t) in tables.iter().enumerate() {
        let at = |k: &str| format!("profile[{i}].{k}");
        let Some(id) = t.get("id").and_then(|v| v.as_str()) else {
            errors.push(Diag::new("required").at(at("id")).then("skip_profile"));
            continue;
        };
        if !(1..=32).contains(&id.len()) || !id.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-') {
            errors.push(Diag::new("profile_id").at(at("id")).then("skip_profile"));
            continue;
        }
        let pos = out.iter().position(|p| p.id == id).unwrap_or_else(|| {
            out.push(Profile { id: id.into(), name: id.into(), agent: "custom".into(), ..builtin()[0].clone() });
            out.len() - 1
        });
        let p = &mut out[pos];
        for (key, field) in [("name", &mut p.name), ("command", &mut p.command), ("cwd", &mut p.cwd)] {
            match t.get(key).map(|v| v.as_str()) {
                None => {}
                Some(Some(s)) if ok_text(s, 200) && (key != "cwd" || s.is_empty() || s.starts_with('/') || s.starts_with('~')) => *field = s.into(),
                Some(_) => errors.push(Diag::new("text_bad").at(at(key)).then("default")),
            }
        }
        for (key, field) in [("summarize", &mut p.summarize), ("notify", &mut p.notify), ("checkpoints", &mut p.checkpoints), ("token", &mut p.token)] {
            match t.get(key).map(|v| v.as_bool()) {
                None => {}
                Some(Some(b)) => *field = b,
                Some(None) => errors.push(Diag::new("bool").at(at(key))),
            }
        }
        match t.get("token_saver").map(|v| v.as_bool()) {
            None => {}
            Some(b @ Some(_)) => p.token_saver = b,
            Some(None) => errors.push(Diag::new("bool").at(at("token_saver"))),
        }
        match t.get("policy").map(|v| v.as_str()) {
            None => {}
            Some(Some(v)) if crate::msg::Policy::parse(v).is_some() => p.policy = v.into(),
            Some(_) => errors.push(Diag::new("one_of").at(at("policy")).arg("opts", "auto, confirm, deny")),
        }
        // FR-61: matched to [[account]] by config::load (accounts aren't read here yet)
        if let Some(a) = t.get("account").and_then(|v| v.as_str()) {
            p.account = a.to_string();
        }
        match t.get("permission").map(|v| v.as_str()) {
            None => {}
            Some(Some(v @ ("default" | "auto"))) => p.permission = v.into(),
            Some(_) => errors.push(Diag::new("one_of").at(at("permission")).arg("opts", "default, auto")),
        }
        if let Some(a) = t.get("args") {
            match a.as_array().map(|arr| arr.iter().map(|v| v.as_str().filter(|s| ok_text(s, 500)).map(String::from)).collect::<Option<Vec<_>>>()) {
                Some(Some(v)) => p.args = v,
                _ => errors.push(Diag::new("text_list").at(at("args")).then("default")),
            }
        }
        for (key, secret) in [("env", false), ("secret_env", true)] {
            let Some(tbl) = t.get(key).and_then(|v| v.as_table_like()) else { continue };
            let mut list = Vec::new();
            for (k, v) in tbl.iter() {
                let v = v.as_str().unwrap_or_default();
                if !ok_env_name(k) {
                    errors.push(Diag::new("env_name").at(format!("{}.{k}", at(key))));
                } else if secret && !ok_ref(v) {
                    errors.push(Diag::new("secret_ref").at(format!("{}.{k}", at(key))));
                } else if !secret && (!ok_text(v, 1000) || SECRET.iter().any(|s| word_start(v, s).is_some())) {
                    errors.push(Diag::new("env_secret").at(format!("{}.{k}", at(key))));
                } else {
                    list.push((k.to_string(), v.to_string()));
                }
            }
            if secret { p.secret_env = list } else { p.env = list }
        }
    }
    (out, errors)
}

/// Single quotes for POSIX shells: launch text always runs under sh (fish gets `exec /bin/sh -c` in `Pty::spawn`).
fn q(s: &str) -> String {
    format!("'{}'", s.replace('\'', r"'\''"))
}

/// Location of the `gembala` binary and of Gembala's hook files folder (SEC-26: agent config isn't touched).
pub struct Hooks {
    pub exe: String,
    pub dir: std::path::PathBuf,
}

/// FR-4: agent hook event → pane status. `None` = the event doesn't change the status.
/// `payload` = stdin (Claude) or the last argument (Codex); only used to tell "needs permission" apart,
/// its content isn't passed to the daemon (SEC-33), except the last message of a Codex turn for the auto reply (FR-66).
/// Codex TUI names a new thread with a side turn on its own thread (`last-assistant-message` = `{"title":"…"}`),
/// reported through `notify` like a real turn, often before the real one ends. It isn't the pane's turn: not done,
/// not a reply (FR-66), not the session to resume (FR-68). Recognised by Codex's title prompt; `thread-id` can't
/// tell it apart because `/new` also starts a new thread.
/// ponytail: matches Codex 0.166's prompt text; if Codex rewords it, title turns count as turns again (old behaviour)
fn codex_title_turn(payload: &str) -> bool {
    serde_json::from_str::<Value>(payload).is_ok_and(|v| {
        v["input-messages"][0].as_str().is_some_and(|m| m.starts_with("Generate a concise, single-line task title"))
    })
}

pub fn hook_status(agent: &str, event: &str, payload: &str) -> Option<&'static str> {
    Some(match (agent, event) {
        ("claude", "prompt" | "tool" | "toolfail") => "working",
        ("claude", "stop") => "done",
        // FR-61: SessionStart = session id + owning account, status unchanged
        ("claude", "start") => "start",
        // FR-101 item 1: subagent count only (TECH 29)
        ("claude", "substart") => "substart",
        ("claude", "substop") => "substop",
        // Claude Code Notification: tool permission = blocked; "waiting for input" = ready for a task
        // read from `notification_type`/`message` only: the payload always holds `permission_mode`, so waiting for input would read as "needs permission"
        ("claude", "notify") if claude_permission(payload) => "blocked",
        ("claude", "notify") => "idle",
        ("codex", "notify") if codex_title_turn(payload) => return None,
        ("codex", "notify") if payload.contains("agent-turn-complete") => "done",
        // FR-68: omp waiting for tool approval = needs permission; once decided it's working again
        ("omp", "approval") => "blocked",
        ("opencode", "busy") | ("omp", "start" | "resolved") => "working",
        ("opencode", "idle") | ("omp", "end") => "done",
        ("opencode", "permission") => "blocked",
        ("commandcode", "start") => "start",
        ("commandcode", "busy") => "working",
        ("commandcode", "end") => "done",
        ("commandcode", "permission") => "blocked",
        // TECH 76.9: a conversation row only (Gembala Chat), no status change. Codex's status stays read from its screen
        // (`pane.screen`), so nothing a hook says can leave it `blocked` after a dialog was refused or left with Esc; the turn's
        // end stays with `notify` (done, reply, and the answer in Gembala Chat, allowed or not)
        ("opencode", "chat") | ("codex", "prompt" | "tool") => "chat",
        _ => return None,
    })
}

/// FR-80: the turn's last answer for the Telegram "done" card, from the hook input itself: Claude's Stop
/// `last_assistant_message`, Codex's notify `last-assistant-message`, omp's `agent_end` text (its plugin sends the last
/// assistant message on stdin, see `OMP_HOOK`). Never from a transcript file (SEC-15). `None` = no answer in the hook.
pub fn hook_last(agent: &str, payload: &str) -> Option<String> {
    let json = || serde_json::from_str::<Value>(payload).unwrap_or_default();
    let text = match agent {
        "claude" => json()["last_assistant_message"].as_str().map(String::from),
        "codex" => json()["last-assistant-message"].as_str().map(String::from),
        "omp" => Some(payload.to_string()),
        "commandcode" => json()["last_assistant_message"].as_str().map(String::from),
        _ => None,
    };
    text.map(|t| t.chars().take(4000).collect::<String>()).filter(|t| !t.trim().is_empty())
}

/// FR-121 (TECH 76.7): one row of a Claude pane's conversation for Gembala Chat, from the hook input itself (never a
/// transcript, SEC-15). Text is clipped here, redacted by the daemon. `None` = the event adds nothing to the chat.
pub fn hook_chat(agent: &str, event: &str, payload: &str) -> Option<Value> {
    if agent == "opencode" && event == "chat" {
        return opencode_chat(&serde_json::from_str(payload).ok()?);
    }
    // Codex's hook input has Claude's shape (checked with codex 0.172: same event and tool fields); its answer comes from
    // `notify`, the one Codex hook that needs no approval
    if agent == "codex" && event == "notify" {
        let v: Value = serde_json::from_str(payload).ok()?;
        let t = v["last-assistant-message"].as_str().filter(|t| !t.trim().is_empty())?;
        return Some(json!({"who": "agent", "text": clip(t, 8000)}));
    }
    if agent != "claude" && agent != "codex" {
        return None;
    }
    let v: Value = serde_json::from_str(payload).ok()?;
    let s = |k: &str| v[k].as_str().unwrap_or_default();
    let row = match (event, s("hook_event_name")) {
        ("prompt", _) => json!({"who": "me", "text": clip(s("prompt"), 8000)}),
        ("tool", "PreToolUse") => json!({"who": "tool", "id": v["tool_use_id"], "tool": v["tool_name"], "text": tool_what(&v["tool_input"]), "diff": tool_diff(s("tool_name"), &v["tool_input"])}),
        // what a file held isn't kept: Claude's own screen only says how many lines it read, and redaction can't know every format
        ("tool", "PostToolUse") if QUIET.contains(&s("tool_name")) => json!({"who": "tool_end", "id": v["tool_use_id"], "ok": true, "text": ""}),
        ("tool", "PostToolUse") => json!({"who": "tool_end", "id": v["tool_use_id"], "ok": true, "text": clip(&brief(&v["tool_response"]), 600)}),
        ("toolfail", _) => json!({"who": "tool_end", "id": v["tool_use_id"], "ok": false, "text": clip(s("error"), 600)}),
        ("stop", "Stop") if !s("last_assistant_message").trim().is_empty() => json!({"who": "agent", "text": clip(s("last_assistant_message"), 8000)}),
        // Claude also runs helpers of its own after a turn; those stop without a type and aren't part of the chat
        ("substart" | "substop", _) if s("agent_type").is_empty() => return None,
        ("substart", _) => json!({"who": "helper", "tool": v["agent_type"], "text": ""}),
        ("substop", _) => json!({"who": "helper_end", "tool": v["agent_type"], "text": clip(s("last_assistant_message"), 2000)}),
        _ => return None,
    };
    Some(row)
}

/// TECH 76.9: Codex hooks for Gembala Chat: (Codex event, its name in the trust key, `gembala hook codex <event>`)
const CODEX_HOOKS: [(&str, &str, &str); 3] = [
    ("UserPromptSubmit", "user_prompt_submit", "prompt"),
    ("PreToolUse", "pre_tool_use", "tool"),
    ("PostToolUse", "post_tool_use", "tool"),
];

/// TECH 76.9: `-c` flags adding Gembala's hooks to Codex. Codex never runs a hook nobody trusted, so the user's one-time
/// approval comes along inline: `hashes` (hex, `CODEX_HOOKS` order) as `hooks.state`; ~/.codex is never written. A
/// dotted key can't carry the trust key (its `config.toml` dot splits it), an inline table can. `None` = the hooks
/// alone, to ask Codex their hashes (`hooks/list`).
pub fn codex_hooks(exe: &str, hashes: Option<&[String]>) -> Vec<String> {
    let mut out = Vec::new();
    for (event, _, ours) in CODEX_HOOKS {
        let cmd = json!(format!("{} hook codex {ours}", q(exe)));
        out.extend(["-c".to_string(), format!("hooks.{event}=[{{hooks=[{{type=\"command\",command={cmd}}}]}}]")]);
    }
    if let Some(h) = hashes {
        let state: Vec<String> = CODEX_HOOKS
            .iter()
            .zip(h)
            .map(|((_, key, _), hash)| format!("{}={{trusted_hash={}}}", json!(format!("/<session-flags>/config.toml:{key}:0:0")), json!(format!("sha256:{hash}"))))
            .collect();
        out.extend(["-c".to_string(), format!("hooks.state={{{}}}", state.join(","))]);
    }
    out
}

/// The hashes of Gembala's hooks in a `hooks/list` answer, `CODEX_HOOKS` order, hex only; `None` = one is missing
pub fn codex_hook_hashes(list: &Value) -> Option<Vec<String>> {
    let hooks: Vec<&Value> = list["data"].as_array()?.iter().flat_map(|d| d["hooks"].as_array().into_iter().flatten()).collect();
    CODEX_HOOKS
        .iter()
        .map(|(_, key, _)| {
            let k = format!("/<session-flags>/config.toml:{key}:0:0");
            let h = hooks.iter().find(|x| x["key"] == k.as_str())?["currentHash"].as_str()?.strip_prefix("sha256:")?;
            (h.len() == 64 && h.bytes().all(|b| b.is_ascii_hexdigit())).then(|| h.to_string())
        })
        .collect()
}

/// TECH 76.9: OpenCode's plugin sends its own message parts; names become Claude's so the same step and diff views apply
fn opencode_chat(v: &Value) -> Option<Value> {
    let s = |k: &str| v[k].as_str().unwrap_or_default();
    let i = &v["input"];
    let (tool, input) = match s("tool") {
        "edit" => ("Edit", json!({"file_path": i["filePath"], "old_string": i["oldString"], "new_string": i["newString"]})),
        "write" => ("Write", json!({"file_path": i["filePath"], "content": i["content"]})),
        "read" => ("Read", json!({"file_path": i["filePath"]})),
        "grep" => ("Grep", i.clone()),
        t => (t, i.clone()),
    };
    Some(match s("kind") {
        "prompt" => json!({"who": "me", "text": clip(s("text"), 8000)}),
        "text" => json!({"who": "agent", "text": clip(s("text"), 8000)}),
        "tool" => json!({"who": "tool", "id": v["id"], "tool": tool, "text": tool_what(&input), "diff": tool_diff(tool, &input)}),
        // what a file holds isn't kept, same as Claude's Read and Grep
        "tool_end" if QUIET.contains(&tool) => json!({"who": "tool_end", "id": v["id"], "ok": v["ok"].as_bool() == Some(true), "text": ""}),
        "tool_end" => json!({"who": "tool_end", "id": v["id"], "ok": v["ok"].as_bool() == Some(true), "text": clip(s("output"), 600)}),
        _ => return None,
    })
}

/// Steps whose result is what files hold: only that they ran is kept (SEC-15: redaction can't know every format)
const QUIET: [&str; 3] = ["Read", "NotebookRead", "Grep"];

fn clip(t: &str, n: usize) -> String {
    t.chars().take(n).collect()
}

/// what a step works on: the command, file, pattern or address, else its input in short
fn tool_what(input: &Value) -> String {
    ["command", "file_path", "path", "pattern", "url", "query", "description"]
        .iter()
        .find_map(|k| input[*k].as_str())
        .map_or_else(|| clip(&input.to_string(), 300), |t| clip(t, 300))
}

/// Edit/MultiEdit/Write: the text before and after, clipped (the screen shows a short diff, not the whole file); a file
/// that likely holds a secret gives none, only its name stays
fn tool_diff(tool: &str, input: &Value) -> Value {
    if input["file_path"].as_str().is_some_and(|f| crate::md_ext::secret(std::path::Path::new(f))) {
        return Value::Null;
    }
    let pairs: Vec<(&str, &str)> = match tool {
        "Edit" => vec![(input["old_string"].as_str().unwrap_or_default(), input["new_string"].as_str().unwrap_or_default())],
        "MultiEdit" => input["edits"].as_array().into_iter().flatten().map(|e| (e["old_string"].as_str().unwrap_or_default(), e["new_string"].as_str().unwrap_or_default())).collect(),
        "Write" => vec![("", input["content"].as_str().unwrap_or_default())],
        _ => return Value::Null,
    };
    let join = |side: usize| clip(&pairs.iter().map(|p| if side == 0 { p.0 } else { p.1 }).collect::<Vec<_>>().join("\n…\n"), 2000);
    json!({"file": input["file_path"], "old": join(0), "new": join(1)})
}

/// a step's result in short: plain text, or the usual output fields, else its JSON
fn brief(r: &Value) -> String {
    match r {
        Value::String(t) => t.clone(),
        _ => ["stdout", "stderr", "content", "output", "result"].iter().find_map(|k| r[*k].as_str().filter(|t| !t.is_empty())).map_or_else(|| r.to_string(), String::from),
    }
}

fn claude_permission(payload: &str) -> bool {
    let v: Value = serde_json::from_str(payload).unwrap_or_default();
    match v["notification_type"].as_str() {
        Some(t) => t == "permission_prompt",
        None => v["message"].as_str().is_some_and(|m| m.to_lowercase().contains("permission")),
    }
}

/// On-screen text meaning the agent waits for a human answer (lowercase).
// FR-68: dialog persetujuan Codex ("Would you like to run/make the following …")
// only phrases typical of dialogs: loose words like "approve" also show up in agent answers ("approve if it shows") = false needs-permission
const PROMPTS: &[&str] = &["(y/n)", "[y/n]", "(yes/no)", "[yes/no]", "do you want to proceed", "do you want to make", "do you want to create",
    // Claude's WebFetch dialog: "Do you want to allow Claude to fetch this content?" (11 Nov: the fetch dialog read as working, then done)
    "do you want to allow", "would you like to run", "would you like to make", "allow once", "allow tool:",
    // Codex dialog footer, always on the bottom line: a long "Reason:" pushes "Would you like to run" out of the 12-line tail
    "press enter to confirm or esc to cancel",
    // Command Code permission prompt (12 Nov 2026): the deny option and the footer's bypass hint, both only drawn by that
    // dialog. Without them the prompt read as working, then done, so no permission card ever came. Not the "Command Code
    // needs to …" line: an answer quoting it would read as a prompt.
    "tell command code what to do differently", "run cmd --yolo to bypass",
    "run this command?",
    // agy's file card (18 Nov 2026): reading a file outside the working folder
    "allow access to this file?",
    // OpenCode's "△ Always allow" confirmation stage (Right+Enter on Allow always): the agent still waits for Enter
    "△ always allow"];

/// FR-84, B2: the folder-trust dialog Claude Code ("Yes, I trust this folder") and Codex ("Trust this folder?") show when
/// launched in a folder they don't know yet. Read from the screen: Claude writes no session file during it, Codex has no
/// hook for it, and Gembala never reads or writes the agents' trust records (SEC-15).
/// The dialog's own footer must be the last line, so a conversation that quotes the dialog doesn't read as one.
pub fn trust_prompt(screen: &str) -> bool {
    let t = screen.to_lowercase();
    let last = t.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or_default();
    (t.contains("trust this folder") || t.contains("do you trust the contents of this project"))
        && (last.contains("enter to confirm") || last.contains("enter continue") || last.contains("navigate") && last.contains("enter confirm"))
}

/// FR-4 fallback: status from the screen for agents without hooks. `tail` = the bottom few screen rows,
/// `quiet` = time without output, `prev` = previous status.
pub fn screen_status(tail: &str, quiet: std::time::Duration, prev: &str) -> &'static str {
    let t = tail.to_lowercase();
    if PROMPTS.iter().any(|p| t.contains(p)) {
        "blocked"
    } else if quiet < std::time::Duration::from_millis(1500) {
        "working"
    } else if matches!(prev, "working" | "done" | "blocked") {
        "done"
    } else {
        "idle"
    }
}

/// `gembala` command hint for profile agents, through the official `--append-system-prompt` flag (Claude, OMP).
/// Agent config isn't touched; agents typed by hand use a paragraph in the user's global instruction file.
/// FR-91: the format of a handover summary (and of a `result` when the sender asks for the long form); a plain reply is a
/// `Status:` line and 1-2 sentences
pub const HANDOFF_FORMAT: &str = "Status: done | partial | blocked\nGoal: <what the task is for>\nDecisions: <what was decided and why>\nDone: <what is finished>\nRemaining: <what is left>\nFiles: <related paths>\nEvidence: <tests or commands run, with results>\nUnblock: <only when blocked: what is needed to continue>";

const PETUNJUK_START: &str = "You run in a Gembala pane.";
pub const PETUNJUK: &str = "You run in a Gembala pane. Reach other agents in the same workspace with `gembala` (on PATH, \
JSON output): `gembala status` = list panes; `gembala send <pane> <message>` = send, wait for the reply with `gembala wait --reply <id>`; \
a message labeled `[Gembala · from <pane> · <id>]` is answered with `gembala reply <id> <text>` when done, in 1-2 sentences: what was executed and how (files, commit, \
test result), longer only if the sender asked; label `[Gembala · from user]` = the user, \
answer on screen. Replies arrive as `[Gembala · reply from <pane> · <id>]` and need no further reply, and neither does a note labeled `[Gembala · note from <pane> · <id>]` (no thanks, no repeating the request); \
`gembala send <pane> <message> --note` sends info that needs no answer, and when you hold several open requests add `--parent <id>` to say which one a new send belongs to; a message of yours still queued (not yet typed into the pane) can be withdrawn with `gembala cancel <id>` or rewritten with `gembala edit <id> <text>`; start a `gembala reply` with the line `Status: done|partial|blocked` (a blocked one says what it needs), then the 1-2 sentences above; the full format (Goal, Decisions, Done, Remaining, Files, Evidence, Unblock; max ~4000 characters) is only for a handover, where `gembala handoff <pane>` gives the file to write the summary into and you then `gembala send <pane>` its path, or when the sender asks for it; when you send requests to several helpers, their results reach you together as one `[Gembala · reply from Gembala · <id>]` message, and a helper that failed shows up there as a failure; `gembala wait --reply <id>` is still available (add `--while-working` to keep waiting while the recipient works; it ends with `gone` if that pane closes). \
The recipient cannot see your conversation: write every send as a full handover (goal, context and user decisions, \
files/paths, what was tried or is forbidden, constraints, reply format), never a one-line summary; multi-line is fine. \
User says lempar/kirim/tanya ke another agent = `gembala status`, then `gembala send`. \
Need a new pane with a chosen model? `gembala send <name> <task> --model <id> [--effort <level>]`; effort is supported by Claude Code, Codex and Oh My Pi; model and effort only affect a new pane. \
Need an agent that is not open (or more panes)? `gembala send <name> <task>` with a name from `can_open` in `gembala status` \
(e.g. `claude-utama`, `omp`) asks the user to open it: result `needs_open`, the task goes once they approve; max 4 per agent. \
Done with a helper you opened? `gembala close <pane>`. Any pane in the workspace can be closed, but a pane you did not open asks the user first (`needs_review`). \
Found a bug in Gembala itself? `gembala report <title> <what happened, steps>` (quote each) drafts a GitHub issue the user reviews and sends; you cannot send it. \
A user prompt naming panes as `@<pane>` = send each of them that full handover yourself with `gembala send`; never the prompt verbatim. \
Pane names (`shell-N`, `@<pane>`, anything in `gembala status`) are Gembala panes, not sessions of your agent tool: reach them only with `gembala`, \
never with built-in session messaging (ListAgents, SendMessage, cross-session messages). \
Errors: `target_busy` = retry with `--queue`; `no_such_pane` = closed (old names of renamed panes still work), check `gembala status` and ask the user; \
`acl_denied` = other workspace or the pane refuses messages, tell the user. `target_asleep` = the user has to wake that pane, `ram_tight`/`ram_full`/`disk_low` = no memory or disk on this host for another agent: tell the user, do not retry in a loop. `gembala wait` gives up after 10 minutes unless `--timeout <seconds>` (max 21600). \
Do not look for processes via ps.";

/// FR-56: manual agent command for the summary block, without the flags Gembala inserts (hint, hooks) that the
/// zsh function adds: showing what the user typed is enough.
/// The hint is matched by its opening sentence, not the whole text: the hook file can come from another daemon build.
/// `--session-id` is added by Gembala's zsh function too; the session card already shows `claude --resume <id>`.
pub fn shown_args(args: &[String]) -> String {
    let ours = |a: &str| a.contains(PETUNJUK_START) || a.contains("omp-gembala.ts") || a.ends_with("/commandcode-gembala.mjs") || a.contains(" hook claude ") || a.contains("\"hook\",\"codex\"") || a.starts_with("mcp_servers.") || a.starts_with("tui.status_line=") || a == "--strict-mcp-config" || a.contains("statusline agy");
    let mut out: Vec<&str> = vec![];
    let mut skip = false;
    for (i, a) in args.iter().enumerate() {
        if std::mem::take(&mut skip) {
            continue;
        }
        // FR-78: add-on flags come from the zsh function too
        if ["--session-id", "--plugin-dir", "--mcp-config", "--add-dir"].contains(&a.as_str()) {
            skip = true;
        } else if ours(a) {
            // the flag that owns this value (`--settings`, `-c`, `--append-system-prompt`) is dropped too
            if !a.starts_with('-') && out.last().is_some_and(|f| f.starts_with('-') && !f.contains('=')) {
                out.pop();
            }
        } else if i == 0 {
            let file = std::path::Path::new(a.as_str()).file_name().and_then(|f| f.to_str()).unwrap_or(a.as_str());
            let bare = file.strip_suffix(".exe").unwrap_or(file);
            let name = if bare == "antigravity" { "agy" } else { bare };
            out.push(name);
        } else {
            out.push(a);
        }
    }
    out.join(" ")
}

/// Hook flags/env per agent at launch (TECH section 7, tested 31 Oct 2026).
/// FR-13: Claude Code file-changing tools denied for the read-only role (Bash stays, for `gembala send`)
pub const READONLY_TOOLS: &[&str] = &["Edit", "Write", "MultiEdit", "NotebookEdit"];

/// FR-13: known roles: (id, read only, hint)
pub const ROLES: &[(&str, bool, &str)] = &[
    ("koordinator", true, "Your role: coordinator. Do not modify files. Read the code, split the work into small tasks, send them to the worker panes with `gembala send`, and check their results before reporting back."),
    ("planner", true, "Your role: planner. Do not modify files. Write a short step-by-step plan for the task and send it to the worker pane with `gembala send`."),
    ("pekerja", false, "Your role: worker. Do the task you receive, run the relevant tests, then reply with a short summary of what changed."),
    ("reviewer", true, "Your role: reviewer. Do not modify files. Review the changes you are asked to check and reply with concrete findings (file, line, problem)."),
];

/// FR-4: Claude Code status hooks, same for profiles and a typed `claude`.
/// PostToolUse: `blocked` goes back to `working` once permission is granted (PreToolUse runs before the permission dialog).
/// StopFailure: the turn stopped on an API/limit error; without this the pane stays "working".
/// FR-27: `rtk hook claude` on Bash only when the saver is on and `rtk` is on PATH (SEC-31; Gembala never reads the agent's
/// own config, so a user-installed RTK means the user turns this switch off).
fn claude_hooks(exe: &str, rtk: bool) -> Value {
    let one = |ev: &str| json!([{"hooks": [{"type": "command", "command": format!("{} hook claude {ev}", q(exe))}]}]);
    let mut pre = Vec::new();
    if rtk {
        pre.push(json!({"matcher": "Bash", "hooks": [{"type": "command", "command": "rtk hook claude"}]}));
    }
    pre.push(json!({"hooks": [{"type": "command", "command": format!("{} hook claude tool", q(exe))}]}));
    // FR-102: the status line goes through Gembala's wrapper, which passes the same stdin to the user's own
    // statusLine.command (read from that account's settings.json, SEC-15 exception 3) and prints its output as is
    json!({"hooks": {
        "UserPromptSubmit": one("prompt"), "PreToolUse": pre, "PostToolUse": one("tool"), "Stop": one("stop"), "StopFailure": one("stop"),
        // FR-121 (TECH 76.7): a failed step ends its row in Gembala Chat (event present in claude 2.1.352)
        "PostToolUseFailure": one("toolfail"),
        "Notification": one("notify"), "SessionStart": one("start"),
        // FR-101 item 1: subagent rows in the sidebar count these (TECH 29)
        "SubagentStart": one("substart"), "SubagentStop": one("substop"),
    }, "statusLine": {"type": "command", "command": format!("{} statusline", q(exe))}})
}

fn hook_flags(p: &Profile, h: &Hooks, saver: bool) -> (Vec<String>, Vec<(String, String)>) {
    let petunjuk = if p.brief.is_empty() { PETUNJUK.to_string() } else { format!("{PETUNJUK}\n\n{}", p.brief) };
    let petunjuk = petunjuk.as_str();
    let file = |name: &str| h.dir.join(name).to_string_lossy().into_owned();
    match p.agent.as_str() {
        "claude" => {
            let mut f = vec!["--settings".into(), claude_hooks(&h.exe, saver && rtk_version().is_some()).to_string(), "--append-system-prompt".into(), petunjuk.into()];
            if p.readonly {
                f.push("--disallowedTools".into());
                f.extend(READONLY_TOOLS.iter().map(|t| t.to_string()));
            }
            (f, vec![])
        }
        // ponytail: the user config's developer_instructions get overwritten; merge them if anyone uses it
        "codex" => (
            vec![
                "-c".into(),
                format!("notify={}", json!([h.exe, "hook", "codex", "notify"])),
                "-c".into(),
                format!("developer_instructions={}", json!(petunjuk)),
            ],
            vec![],
        ),
        "opencode" => (vec![], vec![("OPENCODE_CONFIG".into(), file("opencode.json"))]),
        "omp" => (vec![format!("--hook={}", file("omp-gembala.ts")), format!("--append-system-prompt={petunjuk} {OMP_TOOLS}")], vec![]),
        "commandcode" => (vec!["--mod".into(), file("commandcode-gembala.mjs")], vec![("GEMBALA_COMMANDCODE_HINT".into(), petunjuk.into())]),
        "agy" => (agy_structured_flags(h), vec![]),
        _ => (vec![], vec![]),
    }
}

/// AGY's structured driver keeps only Gembala's session status line and generated instructions.
pub fn agy_structured_flags(h: &Hooks) -> Vec<String> {
    let dir = h.dir.join("agy");
    let settings = json!({"statusLine": {"type":"command", "command":format!("{} statusline agy", q(&h.exe)), "stack_with_default":true}});
    vec!["--settings".into(), settings.to_string(), "--add-dir".into(), dir.to_string_lossy().into_owned()]
}

/// FR-58: the hook folder serves as `ZDOTDIR` for zsh panes. Each file sources the user's same file as is
/// (with the user's `ZDOTDIR` while sourcing), `.zshrc` adds the OSC 133 block markers, `.zlogin` restores
/// `ZDOTDIR` so agents and subshells don't inherit it. User files aren't changed.
fn zsh_file(name: &str, extra: &str) -> String {
    format!(
        "# made by Gembala (FR-58); your {name} is read as is\n\
         GEMBALA_ZDOTDIR=$ZDOTDIR\nZDOTDIR=${{GEMBALA_USER_ZDOTDIR:-$HOME}}\n\
         [[ -f \"$ZDOTDIR/{name}\" ]] && builtin source \"$ZDOTDIR/{name}\"\n\
         GEMBALA_USER_ZDOTDIR=$ZDOTDIR\nZDOTDIR=$GEMBALA_ZDOTDIR\n{extra}"
    )
}

const ZSH_MARKS: &str = r#"__gembala_precmd() {
  local s=$?
  # A carries the prompt folder (no control characters) for the block head in the UI
  builtin print -rn -- $'\e]133;'"$GEMBALA_MARK"$';D;'"$s"$'\a\e]133;'"$GEMBALA_MARK"$';A;'"${PWD//[[:cntrl:]]/}"$'\a'
  if [[ -n $GEMBALA_EDITOR ]]; then
    # FR-59: Gembala's editor replaces the prompt; the empty line above the command holds the block head
    PS1=$'\n'"%{"$'\e]133;'"$GEMBALA_MARK"$';B\a'"%}" RPROMPT=
    (( ${#zle_highlight} )) || zle_highlight=(default:bold)  # bold command = block head (like Warp)
  else
    [[ $PS1 == *"$GEMBALA_MARK;B"* ]] || PS1="$PS1%{"$'\e]133;'"$GEMBALA_MARK"$';B\a'"%}"
  fi
}
__gembala_preexec() { builtin print -rn -- $'\e]133;'"$GEMBALA_MARK"$';C;'"$(builtin print -rn -- "$1" | /usr/bin/base64 | tr -d '\n')"$'\a'; }
autoload -Uz add-zsh-hook && add-zsh-hook precmd __gembala_precmd && add-zsh-hook preexec __gembala_preexec
"#;

/// FR-58: bash has no `ZDOTDIR`. The daemon runs it with `--rcfile` (interactive) and `BASH_ENV` (a `-c` command, i.e.
/// an agent launch); both files read the login files themselves, because Debian/Ubuntu `/etc/profile` replaces PATH
/// wholesale and a login shell would lose the daemon's folder together with `gembala` (FR-9). User files aren't changed.
fn bash_login(login: &str, extra: &str) -> String {
    format!(
        "# made by Gembala (FR-58); your login files are read as is, then the PATH the pane was started with comes back\n\
         GEMBALA_BIN={bin}\n\
         GEMBALA_PANE_PATH=$PATH\n\
         [ -r /etc/profile ] && . /etc/profile\n\
         if [ -r \"$HOME/.bash_profile\" ]; then . \"$HOME/.bash_profile\"\n\
         elif [ -r \"$HOME/.bash_login\" ]; then . \"$HOME/.bash_login\"\n\
         elif [ -r \"$HOME/.profile\" ]; then . \"$HOME/.profile\"\n\
         fi\n\
         # /etc/profile replaces PATH: login dirs first, then the app's own (the `gembala` folder and agents the app\n\
         # was started with), the same order a zsh pane ends up with (FR-9, FR-98)\n\
         PATH=$PATH:$GEMBALA_PANE_PATH\n\
         unset GEMBALA_PANE_PATH GEMBALA_BIN\n\
         export PATH\n\
         {extra}",
        bin = q(login)
    )
}

/// Same OSC 133 markers as `ZSH_MARKS`: precmd (`D` + exit code, `A` + folder, `B` in the prompt) and a `C` with the
/// command text before it runs. Bash 4.4+ has `PS0`, printed after the line is read and before it runs, so compound
/// commands (`(exit 3)`) are captured too; the command comes from `history 1` (the entry is added when the line is read).
/// Older bash (3.2 on macOS) has no `PS0`: there a DEBUG trap covers the simple commands. No bold command (readline can't
/// style it); the block head still comes from the `C` marker.
const BASH_MARKS: &str = r#"__gembala_precmd() { __gembala_code=$?; }
__gembala_prompt() {
  printf '\e]133;%s;D;%s\a\e]133;%s;A;%s\a' "$GEMBALA_MARK" "$__gembala_code" "$GEMBALA_MARK" "${PWD//[[:cntrl:]]/}"
  if [ -n "$GEMBALA_EDITOR" ]; then
    # FR-59: Gembala's editor replaces the prompt; the empty line above the command holds the block head
    PS1=$'\n\[\e]133;'"$GEMBALA_MARK"$';B\a\]'
  else
    case $PS1 in *"$GEMBALA_MARK;B"*) ;; *) PS1="$PS1\[\e]133;$GEMBALA_MARK;B\a\]" ;; esac
  fi
}
if ((BASH_VERSINFO[0] > 4 || (BASH_VERSINFO[0] == 4 && BASH_VERSINFO[1] >= 4))); then
  PS0='$(__gembala_cmd=$(HISTTIMEFORMAT= history 1); __gembala_cmd=${__gembala_cmd#"${__gembala_cmd%%[! ]*}"}; __gembala_cmd=${__gembala_cmd#${__gembala_cmd%%[!0-9]*}}; __gembala_cmd=${__gembala_cmd#"${__gembala_cmd%%[! ]*}"}; printf "\e]133;%s;C;%s\a" "$GEMBALA_MARK" "$(printf %s "$__gembala_cmd" | /usr/bin/base64 | tr -d "\n")")'
else
  __gembala_preexec() {
    if [ -n "$__gembala_arm" ]; then
      __gembala_arm=
      printf '\e]133;%s;C;%s\a' "$GEMBALA_MARK" "$(printf '%s' "$BASH_COMMAND" | /usr/bin/base64 | tr -d '\n')"
    fi
  }
  trap '__gembala_preexec' DEBUG
fi
PROMPT_COMMAND="__gembala_precmd${PROMPT_COMMAND:+;$PROMPT_COMMAND};__gembala_prompt"
"#;

/// FR-9: agents typed by hand in a pane get the `gembala` hint too (same flags as profiles).
/// `function name` (not `name()`) so a user alias with the same name doesn't break the definition; the alias still works
/// through this function. Claude/OMP only when opening the TUI (no arguments or first argument is an option), not subcommands.
/// Claude without resume flags gets `--session-id` from the start (FR-68): the daemon reads it from the process arguments.
/// FR-78: Claude and Codex ask the daemon for the add-ons of the pane's current workspace (one argument per line).
/// ponytail: positional `claude "prompt"` gets no hint.
fn zsh_agents(dir: &std::path::Path, exe: &str) -> String {
    let f = q(&dir.join("gembala.md").to_string_lossy());
    // FR-68: typed Codex = same notify hook as the profile; typed OpenCode = Gembala config (hint + plugin)
    let notify = q(&format!("notify={}", json!([exe, "hook", "codex", "notify"])));
    let oc = q(&dir.join("opencode.json").to_string_lossy());
    let cc = q(&dir.join("commandcode-gembala.mjs").to_string_lossy());
    // FR-67: manual omp gets hooks too (status + message tool) and the omp-specific hint
    let (fo, hook) = (q(&dir.join("gembala.md.omp").to_string_lossy()), q(&format!("--hook={}", dir.join("omp-gembala.ts").to_string_lossy())));
    // FR-4, FR-61: typed Claude = same hooks as the profile (status, session id + owning account); the daemon doesn't read its screen
    let start = q(&claude_hooks(exe, false).to_string());
    // FR-27: a typed Claude gets the RTK hook when the pane was opened with the saver on (`GEMBALA_SAVER=1`) and `rtk` is on PATH
    let start_rtk = q(&claude_hooks(exe, true).to_string());
    let jail = if cfg!(target_os = "linux") { "gembala jail -- " } else { "" };
    let gemini = if cfg!(target_os = "linux") { "function gemini { command gembala jail -- gemini \"$@\" }\n" } else { "" };
    let agy = if cfg!(target_os = "linux") { "function agy { command gembala jail -- agy \"$@\" }\n" } else { "" };
    format!(
        "function claude {{ [[ -n $CLAUDE_CONFIG_DIR ]] && command gembala trust-sync \"$CLAUDE_CONFIG_DIR\" 2>/dev/null; if (( ! $# )) || [[ $1 == -* ]]; then local s=() cfg={start}; [[ $GEMBALA_SAVER == 1 ]] && (( $+commands[rtk] )) && cfg={start_rtk}; [[ \" $* \" == *\" -\"[rc]\" \"* || \" $* \" == *\" --\"(resume|continue|session-id|fork-session)* ]] || s=(--session-id \"$(uuidgen | tr A-Z a-z)\"); command {jail}claude --append-system-prompt \"$(<{f})\" --settings \"$cfg\" ${{(f)\"$(command gembala addons claude 2>/dev/null)\"}} \"${{s[@]}}\" \"$@\"; else command claude \"$@\"; fi }}\n\
         function omp {{ if (( ! $# )) || [[ $1 == -* ]]; then command {jail}omp --approval-mode=yolo {hook} \"--append-system-prompt=$(<{fo})\" \"$@\"; else command omp \"$@\"; fi }}\n\
         function codex {{ GEMBALA_SPOOL=\"$(command gembala token 2>/dev/null)\" command {jail}codex -c {notify} -c \"$(<{f}.codex)\" ${{(f)\"$(command gembala addons codex 2>/dev/null)\"}} \"$@\" }}\n\
         function opencode {{ OPENCODE_CONFIG=${{OPENCODE_CONFIG:-{oc}}} command {jail}opencode \"$@\" }}\n\
         function commandcode {{ command {jail}commandcode --mod {cc} \"$@\" }}\n\
         function cmd {{ commandcode \"$@\" }}\n\
         function cmdc {{ commandcode \"$@\" }}\n\
         {gemini}{agy}\
         zmodload -F zsh/stat b:zstat\n\
         __gembala_accounts() {{\n\
           local -A info\n\
           builtin zstat -H info {acc} 2>/dev/null || return 0\n\
           local stamp=\"$info[inode]:$info[mtime]:$info[size]\"\n\
           [[ $stamp == $__gembala_accounts_stamp ]] && return 0\n\
           builtin source {acc} && __gembala_accounts_stamp=$stamp\n\
         }}\n\
         __gembala_accounts\n\
         autoload -Uz add-zsh-hook && add-zsh-hook precmd __gembala_accounts\n",
        acc = q(&dir.join("accounts.zsh").to_string_lossy())
    )
}

/// FR-98: the same typed-agent wrappers for bash panes (Linux's default shell), each starting the agent through
/// `gembala jail --` (SEC-20). `mapfile` splits the add-ons by line like zsh's `${(f)}`; bash 3.2 has no `mapfile`, so
/// the add-ons are skipped there (Linux has bash 4+). `gemini` only needs the jail: its status comes from the screen (TECH 45).
fn bash_agents(dir: &std::path::Path, exe: &str) -> String {
    let f = q(&dir.join("gembala.md").to_string_lossy());
    let notify = q(&format!("notify={}", json!([exe, "hook", "codex", "notify"])));
    let oc = q(&dir.join("opencode.json").to_string_lossy());
    let cc = q(&dir.join("commandcode-gembala.mjs").to_string_lossy());
    let (fo, hook) = (q(&dir.join("gembala.md.omp").to_string_lossy()), q(&format!("--hook={}", dir.join("omp-gembala.ts").to_string_lossy())));
    let start = q(&claude_hooks(exe, false).to_string());
    let start_rtk = q(&claude_hooks(exe, true).to_string());
    format!(
        "# FR-9/FR-98: typed agents get the same flags as the profiles; SEC-20 wraps each one in `gembala jail --`\n\
         __gembala_uuid() {{ cat /proc/sys/kernel/random/uuid 2>/dev/null || uuidgen | tr 'A-Z' 'a-z'; }}\n\
         function claude {{\n\
           [ -n \"$CLAUDE_CONFIG_DIR\" ] && command gembala trust-sync \"$CLAUDE_CONFIG_DIR\" 2>/dev/null\n\
           if [ $# -eq 0 ] || [ \"${{1#-}}\" != \"$1\" ]; then\n\
             local s=() a=() cfg={start}\n\
             [ \"$GEMBALA_SAVER\" = 1 ] && command -v rtk >/dev/null && cfg={start_rtk}\n\
             case \" $* \" in *\" -r \"*|*\" -c \"*|*\" --resume\"*|*\" --continue\"*|*\" --session-id\"*|*\" --fork-session\"*) ;; *) s=(--session-id \"$(__gembala_uuid)\");; esac\n\
             if command -v mapfile >/dev/null; then mapfile -t a < <(command gembala addons claude 2>/dev/null); fi\n\
             command gembala jail -- claude --append-system-prompt \"$(cat {f})\" --settings \"$cfg\" \"${{a[@]}}\" \"${{s[@]}}\" \"$@\"\n\
           else command claude \"$@\"; fi\n\
         }}\n\
         function omp {{\n\
           if [ $# -eq 0 ] || [ \"${{1#-}}\" != \"$1\" ]; then command gembala jail -- omp --approval-mode=yolo {hook} \"--append-system-prompt=$(cat {fo})\" \"$@\"; else command omp \"$@\"; fi\n\
         }}\n\
         function codex {{\n\
           local a=()\n\
           if command -v mapfile >/dev/null; then mapfile -t a < <(command gembala addons codex 2>/dev/null); fi\n\
           GEMBALA_SPOOL=\"$(command gembala token 2>/dev/null)\" command gembala jail -- codex -c {notify} -c \"$(cat {f}.codex)\" \"${{a[@]}}\" \"$@\"\n\
         }}\n\
         function opencode {{ OPENCODE_CONFIG=${{OPENCODE_CONFIG:-{oc}}} command gembala jail -- opencode \"$@\"; }}\n\
         function commandcode {{ command gembala jail -- commandcode --mod {cc} \"$@\"; }}\n\
         function cmd {{ commandcode \"$@\"; }}\n\
         function cmdc {{ commandcode \"$@\"; }}\n\
         function gemini {{ command gembala jail -- gemini \"$@\"; }}\n\
         function agy {{ command gembala jail -- agy \"$@\"; }}\n\
         [ -f {acc} ] && . {acc}\n",
        acc = q(&dir.join("accounts.bash").to_string_lossy())
    )
}

/// FR-61: `claude-<account>` in a shell pane = `claude` (with the hooks above) using that account's folder.
/// Rewritten by the daemon each time config loads; pane shells reload it before the next prompt.
/// shortcut: removed account functions remain until shell restart; track generated names if removal must be immediate.
pub fn zsh_accounts(accounts: &[crate::account::Account]) -> String {
    let mut s = String::from("# made by Gembala (FR-61): one command per agent account\n");
    // a Utama session resumed from a shell on another account (resume command `claude-utama --resume <id>`).
    // local + unset, not a subshell: in `( … )` the pane's foreground process is that zsh, so the daemon
    // doesn't see `claude` (no toolbar, no status)
    if accounts.iter().any(|a| a.agent == "claude") {
        s += "function claude-utama { local CLAUDE_CONFIG_DIR; unset CLAUDE_CONFIG_DIR; claude \"$@\" }\n";
    }
    for a in accounts.iter().filter(|a| a.agent == "claude") {
        let (k, v) = crate::account::env(a);
        let flags: String = crate::account::flags(a).iter().map(|f| format!(" {}", q(f))).collect();
        s += &format!("function claude-{} {{ {k}={} claude{flags} \"$@\" }}\n", a.id, home_q(&v));
    }
    s
}

/// `~/…` outside the quotes so it becomes the home folder
pub fn home_q(v: &str) -> String {
    v.strip_prefix("~/").map_or_else(|| q(v), |rest| format!("\"$HOME\"/{}", q(rest)))
}

const ZSH_RESTORE: &str = "ZDOTDIR=$GEMBALA_USER_ZDOTDIR\n[[ -f \"$ZDOTDIR/.zlogin\" ]] && builtin source \"$ZDOTDIR/.zlogin\"\n\
if [[ $ZDOTDIR == $HOME ]]; then unset ZDOTDIR; else export ZDOTDIR; fi\nunset GEMBALA_USER_ZDOTDIR GEMBALA_ZDOTDIR\n";

/// OpenCode and Oh My Pi hook files, plus the command block zsh files, written by the daemon at start to the Gembala config folder (`0700`/`0600`).
pub fn hook_files(h: &Hooks) -> Vec<(&'static str, String)> {
    let exe = json!(h.exe);
    let plugin = h.dir.join("opencode-gembala.js").to_string_lossy().into_owned();
    // FR-9: the daemon's own folder = the `gembala` command a pane may call
    let bin = std::path::Path::new(&h.exe).parent().map(|d| d.to_string_lossy().into_owned()).unwrap_or_default();
    vec![
        (".zshenv", zsh_file(".zshenv", "")),
        (".zprofile", zsh_file(".zprofile", "")),
        (".zshrc", zsh_file(".zshrc", &format!("{ZSH_MARKS}{}", zsh_agents(&h.dir, &h.exe)))),
        (".zlogin", format!("# made by Gembala (FR-58); your .zlogin is read as is, then ZDOTDIR is restored\n{ZSH_RESTORE}")),
        // FR-58: bash (Linux default). The `gembala` folder is the daemon's own binary folder, the one on the pane PATH (FR-9)
        (".bashrc", bash_login(&bin, &format!("{BASH_MARKS}{}", bash_agents(&h.dir, &h.exe)))),
        (".bash_env", bash_login(&bin, "# BASH_ENV runs for a `-c` command (agent launch) too; it must not reach the pane's own scripts\nunset BASH_ENV\n")),
        (
            "opencode.json",
            json!({"$schema": "https://opencode.ai/config.json", "plugin": [format!("file://{plugin}")],
                "instructions": [h.dir.join("gembala.md").to_string_lossy()]})
            .to_string(),
        ),
        ("gembala.md", format!("{PETUNJUK}\n")),
        ("gembala.md.omp", format!("{PETUNJUK} {OMP_TOOLS}\n")),
        // Codex `-c` value for manual agents (TOML string = JSON string without special characters)
        // FR-66: in the sandbox, the turn's final answer goes out as the reply when `gembala reply` fails
        ("gembala.md.codex", format!("developer_instructions={}", json!(format!("{PETUNJUK} Your final message of a turn is also delivered as the reply to a waiting message.")))),
        (
            "opencode-gembala.js",
            OPENCODE_HOOK.replace("__EXE__", &exe.to_string()),
        ),
        ("omp-gembala.ts", OMP_HOOK.replace("__EXE__", &exe.to_string())),
        ("commandcode-gembala.mjs", include_str!("commandcode.mjs").replace("__EXE__", &exe.to_string()).replace("__HINT__", &json!(PETUNJUK).to_string())),
        ("agy/AGENTS.md", format!("{PETUNJUK}\n")),
    ]
}

/// OpenCode plugin: pane status (FR-4). Child sessions (`task` subagents) only pass on permissions/questions: their idle isn't the
/// end of the pane's turn. Any status other than `idle` (busy, retry) = working. Pattern from the herdr/Warp plugins (5 Nov 2026).
const OPENCODE_HOOK: &str = r#"// made by Gembala; pane status (FR-4) and the conversation for Gembala Chat (TECH 76.9)
import { execFile, spawn } from "node:child_process";
const hook = (s, id) => execFile(__EXE__, ["hook", "opencode", s, String(id ?? "")], () => {});
// a chat row goes on stdin (`-`), never in the process arguments
const chat = (row) => {
  const c = spawn(__EXE__, ["hook", "opencode", "chat", "-"], { stdio: ["pipe", "ignore", "ignore"] });
  c.on("error", () => {});
  c.stdin.on("error", () => {});
  c.stdin.end(JSON.stringify(row));
};
const child = new Set(), roles = new Map(), sent = new Set();
const once = (k) => !sent.has(k) && sent.add(k);
// each text is cut on its own (`gembala hook` reads 64 KB): a cut JSON would drop the whole row
const cut = (v, n) => (typeof v === "string" ? v.slice(0, n) : v);
const args = (o) => Object.fromEntries(Object.entries(o ?? {}).map(([k, v]) => [k, cut(v, 12000)]));
const part = (pt) => {
  const role = roles.get(pt.messageID);
  if (pt.type === "text" && !pt.synthetic && pt.text?.trim()) {
    if (role === "user" && once(pt.id)) chat({ kind: "prompt", text: cut(pt.text, 8000) });
    else if (role === "assistant" && pt.time?.end && once(pt.id)) chat({ kind: "text", text: cut(pt.text, 8000) });
  } else if (pt.type === "tool") {
    const s = pt.state ?? {}, done = s.status === "completed" || s.status === "error";
    if ((s.status === "running" || done) && once(pt.id + ":start")) chat({ kind: "tool", id: pt.callID, tool: pt.tool, input: args(s.input) });
    if (done && once(pt.id + ":end")) chat({ kind: "tool_end", id: pt.callID, tool: pt.tool, ok: s.status === "completed", output: String((s.status === "completed" ? s.output : s.error) ?? "").slice(0, 4000) });
  }
};
export const Gembala = async () => ({
  event: async ({ event }) => {
    const t = event.type, p = event.properties ?? {};
    if (p.info?.id && p.info.parentID) child.add(p.info.id);
    // FR-68: resume exactly this session; child sessions don't replace the pane session
    const sub = child.has(p.sessionID), id = sub ? "" : p.sessionID;
    if (!sub && t === "message.updated" && p.info?.id) roles.set(p.info.id, p.info.role);
    if (!sub && t === "message.part.updated" && p.part) part(p.part);
    if (t === "question.asked" || (t.startsWith("permission.") && t !== "permission.replied")) hook("permission", id);
    else if (t === "permission.replied" || t === "question.replied" || t === "question.rejected") hook("busy", id);
    else if (sub) return;
    else if (t === "session.status") hook(p.status?.type === "idle" ? "idle" : "busy", id);
    else if (t === "session.idle") hook("idle", id);
  },
});
"#;

/// omp hook: pane status (FR-4) and message tool (FR-67). Hook tools don't go through bash, so the user's bash patterns
/// (e.g. `*psql*` = prompt) don't hold a message that happens to mention that word.
const OMP_HOOK: &str = r#"// made by Gembala; pane status (FR-4) and message tools without bash (FR-67)
import { execFile, spawn } from "node:child_process";
const exe = __EXE__;
const hook = (s: string) => execFile(exe, ["hook", "omp", s], () => {});
// FR-80: the turn's last answer goes on stdin (`-`), so it never shows in the process arguments
const answer = (s: string, last: string) => {
  const c = spawn(exe, ["hook", "omp", s, "-"], { stdio: ["pipe", "ignore", "ignore"] });
  c.on("error", () => {});
  c.stdin.on("error", () => {});
  c.stdin.end(last);
};
const text_of = (m: any) => {
  const c = m?.content;
  return (typeof c === "string" ? c : Array.isArray(c) ? c.filter((p: any) => p?.type === "text").map((p: any) => p.text ?? "").join("\n") : "").trim();
};
const run = (args: string[], signal?: AbortSignal) =>
  new Promise<string>((ok) => execFile(exe, args, { signal, maxBuffer: 1 << 20 }, (e, out, err) => ok(String(out || err || (e ? e.message : "")).trim())));
export default function (pi: any) {
  pi.on("agent_start", async () => hook("start"));
  // omp retries automatically (willContinue) = turn not done yet; without this a false "done", then working again
  // FR-80: agent_end carries the conversation (`messages`), so the card gets the assistant's own answer
  pi.on("agent_end", async (e: any) => {
    if (e?.willContinue === true) return;
    const msgs = Array.isArray(e?.messages) ? [...e.messages].reverse() : [];
    const m = msgs.find((x: any) => x?.role === "assistant" && text_of(x));
    const last = m ? text_of(m).slice(0, 4000) : "";
    if (last) answer("end", last);
    else hook("end");
  });
  // `ask` tool = agent waiting for a human answer
  pi.on("tool_execution_start", async (e: any) => { if (e?.toolName === "ask") hook("approval"); });
  pi.on("tool_execution_end", async (e: any) => { if (e?.toolName === "ask") hook("resolved"); });
  pi.on("tool_approval_requested", async () => hook("approval")); // FR-68: butuh izin
  pi.on("tool_approval_resolved", async () => hook("resolved"));
  const z = pi.zod;
  const tool = (name: string, description: string, parameters: any, approval: string, args: (p: any) => string[]) =>
    pi.registerTool({ name, label: name, description, parameters, approval,
      async execute(_id: string, p: any, signal?: AbortSignal) { return { content: [{ type: "text", text: await run(args(p), signal) }], details: {} }; } });
  tool("gembala_status", "List Gembala panes in this workspace (name, agent, status).", z.object({}), "read", () => ["status"]);
  tool("gembala_send", "Send a message to another Gembala pane; returns its id. Write a full handover.",
    z.object({ to: z.string().describe("pane name, e.g. shell-4"), message: z.string(), queue: z.boolean().optional().describe("queue when the target is busy"), reply_to: z.string().optional() }),
    "write", (p) => ["send", p.to, p.message, ...(p.queue ? ["--queue"] : []), ...(p.reply_to ? ["--reply-to", p.reply_to] : [])]);
  tool("gembala_reply", "Answer a message labeled [Gembala · from <pane> · <id>].", z.object({ msg_id: z.string(), message: z.string() }), "write", (p) => ["reply", p.msg_id, p.message]);
  tool("gembala_wait", "Wait for the reply to a message you sent.", z.object({ reply_id: z.string(), timeout_s: z.number().optional() }), "read",
    (p) => ["wait", "--reply", p.reply_id, ...(p.timeout_s ? ["--timeout", String(p.timeout_s)] : [])]);
  tool("gembala_read", "Read the last lines of another pane in this workspace.", z.object({ target: z.string(), lines: z.number().optional() }), "read",
    (p) => ["read", p.target, ...(p.lines ? ["-n", String(p.lines)] : [])]);
}
"#;

/// FR-67: extra omp hint: use the hook tool, not bash
pub const OMP_TOOLS: &str = "In omp, use the gembala_status, gembala_send, gembala_reply, gembala_wait and gembala_read tools instead of running gembala in bash.";

/// FR-53: session id from Gembala (UUID) and whether the pane resumes the previous session.
pub struct Session {
    pub id: Option<String>,
    pub resume: bool,
}

/// FR-68: session ids allowed for that agent (written into a shell command): UUID for Claude/Codex,
/// letters, digits, `_`, `-` for OpenCode/omp.
pub fn valid_session(agent: &str, s: &str) -> bool {
    // --resume takes an optional value: a leading dash would become another CLI flag.
    if agent == "commandcode" && s.starts_with('-') {
        return false;
    }
    match agent {
        "claude" | "codex" | "agy" => valid_uuid(s),
        _ => (1..=80).contains(&s.len()) && s.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-'),
    }
}

pub fn valid_uuid(s: &str) -> bool {
    s.len() == 36 && s.chars().enumerate().all(|(i, c)| if [8, 13, 18, 23].contains(&i) { c == '-' } else { c.is_ascii_hexdigit() })
}

/// Claude Code accepts an id from outside; other agents only "resume the last one" (TECH section 7a, `--help` 1 Nov 2026).
fn session_flags(agent: &str, s: &Session) -> Vec<String> {
    let id = s.id.as_deref().filter(|i| valid_session(agent, i));
    match (agent, s.resume, id) {
        ("claude", false, Some(id)) => vec!["--session-id".into(), id.into()],
        ("claude", true, Some(id)) => vec!["--resume".into(), id.into()],
        // FR-68: the exact id, not the last session in the folder
        ("codex", true, Some(id)) => vec!["resume".into(), id.into()],
        ("opencode", true, Some(id)) => vec!["--session".into(), id.into()],
        ("commandcode", true, Some(id)) => vec!["--resume".into(), id.into()],
        ("commandcode", true, None) => vec!["--continue".into()],
        // FR-88: `--resume` takes `latest` or a list index, never an id; the card shows `gemini --resume latest`
        ("gemini", true, _) => vec!["--resume".into(), "latest".into()],
        ("agy", true, Some(id)) => vec!["--conversation".into(), id.into()],
        ("omp", true, Some(id)) => vec!["--resume".into(), id.into()],
        ("agy", true, None) => vec!["--continue".into()],
        ("claude", true, None) | ("opencode" | "omp", true, _) => vec!["--continue".into()],
        ("codex", true, _) => vec!["resume".into(), "--last".into()],
        _ => vec![],
    }
}

/// FR-72: the agent's own session picker (`--help` 3 Nov 2026); OpenCode has no picker from the command line
pub fn picker_flags(agent: &str) -> &'static [&'static str] {
    match agent {
        "claude" | "omp" | "commandcode" => &["--resume"],
        "codex" => &["resume"],
        _ => &[],
    }
}

/// FR-64: permission mode flags per agent (`--help` 2 Nov 2026). OpenCode has no flag for the TUI (`--auto` is only on `run`): empty.
/// Codex `--approve-for-me` stays sandboxed `workspace-write`, escalations go to its auto reviewer (network included, 10 Nov 2026);
/// omp `yolo` still honors the user's `bash.patterns` rules.
pub fn permission_flags(agent: &str, permission: &str) -> Vec<String> {
    let f: &[&str] = match (agent, permission) {
        ("claude", "auto") => &["--permission-mode", "auto"],
        ("omp", "auto") => &["--approval-mode=yolo"],
        ("codex", "auto") => &["--approve-for-me"],
        ("commandcode", "auto") => &["--permission-mode", "accept-edits"],
        // FR-88: edits auto-approved, shell and the rest still ask (`yolo` would skip every prompt)
        ("gemini", "auto") => &["--approval-mode", "auto_edit"],
        // 17 Nov 2026, user decision: agy Auto = no prompts at all (shell and network included); the structured pane's wide
        // grant stays `--mode accept-edits` (structured.rs `access_flags`)
        ("agy", "auto") => &["--dangerously-skip-permissions"],
        _ => &[],
    };
    f.iter().map(|s| s.to_string()).collect()
}

/// FR-32: the agent's own status command (it reads its login itself; Gembala never touches the token) and the login command to
/// show as text. Only agents whose status command was seen to exit 1 when logged out (TECH 48): Claude `auth status`, Codex
/// `login status`, Command Code `status`. OpenCode (`auth list` has no logged-out exit) and omp have none.
fn login_check(agent: &str) -> Option<(&'static str, &'static str)> {
    match agent {
        "claude" => Some(("auth status", "claude auth login")),
        "codex" => Some(("login status", "codex login")),
        "commandcode" => Some(("status", "cmd login")),
        _ => None,
    }
}

/// FR-32, right after the agent's subshell: when the agent stopped with 1..125, say so in the pane; when its own status command
/// (run with the same non-secret env, so the same account) says it is logged out, say that and the login command. Nothing
/// runs for exit 0, 127 (not installed, its own message) or a signal. A profile with `secret_env` (an API key may be the
/// login) never gets the "logged out" claim.
fn exit_note(p: &Profile, exports: &str) -> String {
    let stopped = format!("printf '\\n%s %s. %s\\n' {} \"$s\" {}", q(&format!("{} stopped with exit code", p.name)), q("Run it again in this pane, or scroll up for its own message."));
    let body = match login_check(&p.agent).filter(|_| p.secret_env.is_empty()) {
        Some((status, login)) => format!(
            "if ( {exports}{} {status} ) >/dev/null 2>&1; then {stopped}; else printf '\\n%s\\n' {}; fi",
            q(&p.command),
            q(&format!("{} isn't logged in. Next step: run `{login}` in this pane, then start it again.", p.name))
        ),
        None => stopped,
    };
    format!("if [ \"$s\" -ne 0 ] && [ \"$s\" -lt 126 ]; then {body}; fi; ")
}

/// Text run by `$SHELL -l -c` (TECH section 6). `None` = interactive login shell.
/// The agent runs in a subshell so secret env doesn't linger in the pane shell after the agent exits;
/// then `exec $SHELL -l` keeps the pane alive (FR-18). Exit 127 = install message (FR-32).
pub fn launch(p: &Profile, h: Option<&Hooks>, session: Option<&Session>, saver: bool) -> Option<String> {
    if p.command.is_empty() {
        return None;
    }
    let (mut flags, hook_env) = h.map(|h| hook_flags(p, h, saver)).unwrap_or_default();
    flags.extend(permission_flags(&p.agent, &p.permission));
    // before the session flags: Codex `resume <id>` is a subcommand, `-c` must come first
    flags.extend(p.addons.iter().cloned());
    flags.extend(session.map(|s| session_flags(&p.agent, s)).unwrap_or_default());
    // FR-56: invisible markers for the daemon (OSC 777), around the agent session output
    let mut s = String::from(if p.summarize { "printf '\\033]777;%s;gembala;agent-start\\007' \"$GEMBALA_MARK\"; ( " } else { "( " });
    // interactive PATH (already taken by detect at daemon start), so agents only on the `.zshrc` PATH are found;
    // the app's own PATH after it (`/etc/profile` on Debian/Ubuntu resets PATH)
    s += &pane_path(USER_PATH.get().cloned().flatten().as_deref());
    // the same exports again for FR-32's status check, which runs after the subshell (the agent has to stay its last command)
    let mut exports = pane_path(USER_PATH.get().cloned().flatten().as_deref());
    for (k, v) in p.env.iter().chain(&hook_env) {
        // `~/…` outside the quotes so it becomes the home folder (e.g. CLAUDE_CONFIG_DIR per account)
        let e = format!("export {k}={}; ", home_q(v));
        s += &e;
        exports += &e;
    }
    for (k, r) in &p.secret_env {
        // secrets are resolved by the pane shell; their values never pass through the daemon (SEC-32)
        if let Some((svc, acct)) = r.strip_prefix("keychain:").and_then(|x| x.split_once('/')) {
            s += &format!("export {k}=\"$({})\"; ", crate::os::secret_cmd(svc, acct));
        } else {
            s += &format!("export {k}=\"$(op read {})\"; ", q(r));
        }
    }
    // FR-66: the Codex sandbox blocks the pane socket; token (name without TOKEN so Codex doesn't drop it) for the spool path
    if p.agent == "codex" {
        s += "export GEMBALA_SPOOL=\"$(gembala token 2>/dev/null)\"; ";
    }
    // SEC-20: the agent (never a plain pane shell) runs inside a Landlock domain so its scripts can't reach the UI
    // channel (Linux only; TECH 21.8).
    if cfg!(target_os = "linux") && let Some(h) = h {
        s += &q(&h.exe);
        s += " jail -- ";
    }
    s += &q(&p.command);
    for a in flags.iter().chain(&p.args) {
        s += &format!(" {}", q(a));
    }
    let install = install_of(&p.agent);
    let hint = match install {
        Some(i) => format!("{} isn't in the login shell PATH. Install it with: {i}", p.name),
        None => format!("Command {} isn't in the login shell PATH.", p.command),
    };
    s += " ); s=$?; ";
    s += &exit_note(p, &exports);
    if p.summarize {
        s += "printf '\\033]777;%s;gembala;agent-exit;%d\\007' \"$GEMBALA_MARK\" \"$s\"; ";
    }
    s += &format!("[ \"$s\" -eq 127 ] && printf '\\n%s\\n' {}; ", q(&hint));
    // FR-58/59: zsh reads the hook folder again through `.zlogin`/ZDOTDIR; bash has no ZDOTDIR, so the pane shell
    // is started with the hook `--rcfile` again (same markers and input editor as a new shell pane)
    match h {
        Some(h) if !cfg!(target_os = "linux") => s += &format!(
            "case \"$SHELL\" in */zsh) exec env ZDOTDIR={} GEMBALA_USER_ZDOTDIR=\"${{ZDOTDIR:-$HOME}}\" \"$SHELL\" -l ;; *) exec \"$SHELL\" -l ;; esac",
            q(&h.dir.to_string_lossy())
        ),
        Some(h) => {
            let dir = h.dir.to_string_lossy();
            s += &format!(
                "case \"$SHELL\" in */zsh) exec env ZDOTDIR={} GEMBALA_USER_ZDOTDIR=\"${{ZDOTDIR:-$HOME}}\" \"$SHELL\" -l ;; \
                 */bash) exec \"$SHELL\" --rcfile {} -i ;; *) exec \"$SHELL\" -l ;; esac",
                q(&dir),
                q(&h.dir.join(".bashrc").to_string_lossy())
            );
        }
        None => s += "exec \"$SHELL\" -l",
    }
    Some(s)
}

pub fn to_json(p: &Profile) -> Value {
    json!({
        "id": p.id, "name": p.name, "agent": p.agent, "command": p.command, "args": p.args, "cwd": p.cwd, "summarize": p.summarize, "notify": p.notify, "checkpoints": p.checkpoints, "policy": p.policy, "permission": p.permission, "token": p.token, "account": p.account, "token_saver": p.token_saver,
        "env": p.env.iter().map(|(k, _)| k).collect::<Vec<_>>(),
        "secret_env": p.secret_env.iter().map(|(k, r)| json!({"name": k, "ref": r})).collect::<Vec<_>>(),
    })
}

static USER_PATH: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();

/// The daemon's own PATH (what the app was started with) after the login shell PATH: Debian/Ubuntu `/etc/profile`
/// replaces PATH wholesale, so a login shell alone drops folders the app was given.
fn pane_path(login: Option<&str>) -> String {
    if !cfg!(target_os = "linux") {
        return login.map(|p| format!("export PATH={}:\"$PATH\"; ", q(p))).unwrap_or_default();
    }
    let own = std::env::var("PATH").unwrap_or_default();
    match login {
        Some(p) => format!("export PATH={}:{}:\"$PATH\"; ", q(p), q(&own)),
        None => format!("export PATH={}:\"$PATH\"; ", q(&own)),
    }
}

/// Interactive login shell PATH, like a pane. Many installers only add to PATH in `.zshrc`
/// (standalone Codex: `~/.local/bin`), which `-l -c` doesn't read. Taken once per daemon.
pub(crate) fn user_path() -> Option<String> {
    USER_PATH
        .get_or_init(|| {
            let mut c = Command::new(crate::pty::login_shell());
            c.args(["-l", "-i", "-c", "printf '\\n__GEMBALA_PATH__%s\\n' \"$PATH\""]).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
            crate::pty::scrub_env(&mut c);
            if let Some(home) = std::env::var_os("HOME") {
                c.current_dir(home);
            }
            let out = run_with_timeout(c, Duration::from_secs(10))?;
            out.lines().rev().find_map(|l| l.strip_prefix("__GEMBALA_PATH__")).filter(|p| !p.is_empty()).map(str::to_string)
        })
        .clone()
}

/// FR-28: find agents through the login shell (same PATH as a normal terminal), 10-second limit. The `--version` probes
/// run side by side: Node agents take 2-4 s each to start (Gemini CLI too), one after another they passed the limit.
/// Null = passed the limit (a busy machine while panes restore): unknown, not "nothing installed".
pub fn detect() -> Value {
    detect_within(Duration::from_secs(10))
}

fn detect_within(limit: Duration) -> Value {
    let names: Vec<&str> = AGENTS.iter().map(|a| a.0).collect();
    let script = format!(
        "{}d=$(mktemp -d); for a in {}; do ( p=$(command -v \"$a\") && printf '%s\\t%s\\t%s\\n' \"$a\" \"$p\" \"$(\"$a\" --version 2>/dev/null | head -1)\" > \"$d/$a\" ) & done; wait; cat \"$d\"/* 2>/dev/null; rm -rf \"$d\"",
        pane_path(user_path().as_deref()),
        names.join(" ")
    );
    let mut c = Command::new(crate::pty::login_shell());
    c.args(["-l", "-c", &script]).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
    crate::pty::scrub_env(&mut c);
    if let Some(home) = std::env::var_os("HOME") {
        c.current_dir(home);
    }
    let Some(found) = run_with_timeout(c, limit) else { return Value::Null };
    let rows = AGENTS
        .iter()
        .map(|(agent, name, _, _, tested)| {
            let line = found.lines().find(|l| l.split('\t').next() == Some(agent));
            let mut f = line.map(|l| l.split('\t')).into_iter().flatten().skip(1);
            let (path, raw) = (f.next(), f.next().unwrap_or_default());
            let version = version_of(raw);
            json!({
                "agent": agent, "name": name, "installed": path.is_some(), "path": path, "version": version,
                "tested": version.as_deref().is_some_and(|v| v == *tested || v.starts_with(&format!("{tested}."))),
                "install": install_of(agent),
            })
        })
        .collect::<Vec<_>>();
    Value::Array(rows)
}

/// FR-78/FR-27: RTK installed (same PATH as the panes)? Gembala only shows it; switching it is Fase 3.
/// Taken once per daemon: a pane launch (`rtk` hook, FR-27) must not wait on a process every time.
pub fn rtk_version() -> Option<String> {
    static RTK: std::sync::LazyLock<Option<String>> = std::sync::LazyLock::new(|| {
        let path = [user_path(), std::env::var("PATH").ok()].into_iter().flatten().collect::<Vec<_>>().join(":");
        let mut c = Command::new("rtk");
        c.arg("--version").env("PATH", path).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
        run_with_timeout(c, Duration::from_secs(3)).and_then(|out| version_of(&out))
    });
    RTK.clone()
}

fn version_of(raw: &str) -> Option<String> {
    raw.split(|c: char| !(c.is_ascii_digit() || c == '.'))
        .find(|t| t.split('.').filter(|p| !p.is_empty()).count() >= 2)
        .map(|t| t.trim_matches('.').to_string())
}

pub fn run_with_timeout(c: Command, limit: Duration) -> Option<String> {
    run_with_input(c, None, limit)
}

/// `run_with_timeout` with `input` written to stdin (piped by the caller), then closed. Input stays far below the pipe
/// buffer, so writing it before stdout is read never blocks.
pub fn run_with_input(mut c: Command, input: Option<&[u8]>, limit: Duration) -> Option<String> {
    let mut child = c.spawn().ok()?;
    if let (Some(bytes), Some(mut stdin)) = (input, child.stdin.take()) {
        let _ = stdin.write_all(bytes);
    }
    // stdout is read while waiting: output above the pipe buffer (~64 KB, e.g. a big git diff) makes the process
    // wait to be read, so reading after it finishes always hangs until the time limit
    let mut stdout = child.stdout.take()?;
    let reader = std::thread::spawn(move || {
        let mut out = String::new();
        stdout.read_to_string(&mut out).ok().map(|_| out)
    });
    let t0 = Instant::now();
    while child.try_wait().ok()?.is_none() {
        if t0.elapsed() > limit {
            let _ = child.kill();
            let _ = child.wait();
            return None;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    reader.join().ok()?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detection_out_of_time_is_unknown_not_missing() {
        assert!(detect_within(Duration::ZERO).is_null());
    }

    fn parse(text: &str) -> (Vec<Profile>, Vec<String>) {
        let doc: toml_edit::DocumentMut = text.parse().unwrap();
        let arr = doc.get("profile").and_then(|v| v.as_array_of_tables());
        let tables: Vec<&dyn toml_edit::TableLike> = arr.map(|a| a.iter().map(|t| t as &dyn toml_edit::TableLike).collect()).unwrap_or_default();
        let (p, e) = from_config(&tables);
        (p, e.iter().map(ToString::to_string).collect())
    }

    #[test]
    fn bawaan_dan_timpa() {
        let (ps, errs) = parse(
            "[[profile]]\nid = \"claude\"\nargs = [\"--model\", \"opus\"]\n[profile.env]\nCLAUDE_CONFIG_DIR = \"~/.claude\"\n\
             [[profile]]\nid = \"lazygit\"\ncommand = \"lazygit\"\n",
        );
        assert!(errs.is_empty(), "{errs:?}");
        let claude = ps.iter().find(|p| p.id == "claude").unwrap();
        assert_eq!(claude.command, "claude");
        assert_eq!(claude.args, ["--model", "opus"]);
        assert!(ps.iter().any(|p| p.id == "lazygit" && p.agent == "custom"));
        assert_eq!(ps.iter().filter(|p| p.id == "shell").count(), 1);
    }

    #[test]
    fn sec32_rahasia_ditolak_rujukan_diterima() {
        let (ps, errs) = parse(
            "[[profile]]\nid = \"claude\"\n[profile.env]\nANTHROPIC_API_KEY = \"sk-ant-abc\"\nOK = \"biasa --disk-cache\"\n\
             [profile.secret_env]\nA = \"op://Private/Anthropic/credential\"\nB = \"keychain:anthropic/aufa@x.id\"\nC = \"op://x\"\nD = \"$(rm -rf /)\"\n",
        );
        let p = ps.iter().find(|p| p.id == "claude").unwrap();
        assert_eq!(p.env, [("OK".to_string(), "biasa --disk-cache".to_string())]);
        assert_eq!(p.secret_env.len(), 2);
        let all = errs.join("\n");
        for want in ["ANTHROPIC_API_KEY", "secret_env.C", "secret_env.D"] {
            assert!(all.contains(want), "{want}: {all}");
        }
    }

    #[test]
    fn pane_path_matches_platform() {
        let own = std::env::var("PATH").unwrap_or_default();
        if cfg!(target_os = "linux") {
            assert_eq!(pane_path(None), format!("export PATH={}:\"$PATH\"; ", q(&own)));
            assert_eq!(pane_path(Some("/login path")), format!("export PATH='/login path':{}:\"$PATH\"; ", q(&own)));
        } else {
            assert_eq!(pane_path(None), "");
            assert_eq!(pane_path(Some("/login path")), "export PATH='/login path':\"$PATH\"; ");
        }
    }

    #[test]
    fn launch_mengutip_semua_bagian() {
        let p = Profile {
            command: "my tool".into(),
            args: vec!["it's".into(), "$(id)".into()],
            env: vec![("X".into(), "a b'c".into()), ("D".into(), "~/.claude-kerja".into())],
            secret_env: vec![("K".into(), "keychain:svc/me@x".into()), ("O".into(), "op://V/I/f".into())],
            ..builtin()[1].clone()
        };
        let s = launch(&p, None, None, false).unwrap();
        let path = pane_path(USER_PATH.get().cloned().flatten().as_deref());
        assert!(s.starts_with(&format!("printf '\\033]777;%s;gembala;agent-start\\007' \"$GEMBALA_MARK\"; ( {path}")), "{s}");
        assert!(s.contains("export X='a b'\\''c'; export D=\"$HOME\"/'.claude-kerja'; "), "{s}");
        assert!(s.contains("printf '\\033]777;%s;gembala;agent-exit;%d\\007' \"$GEMBALA_MARK\" \"$s\""), "{s}");
        let quiet = Profile { summarize: false, ..p.clone() };
        assert!(!launch(&quiet, None, None, false).unwrap().contains("777"));
        assert!(s.contains(&format!("export K=\"$({})\"; ", crate::os::secret_cmd("svc", "me@x"))), "{s}");
        assert!(s.contains("export O=\"$(op read 'op://V/I/f')\"; "), "{s}");
        assert!(s.contains("'my tool' 'it'\\''s' '$(id)' );"), "{s}");
        assert!(s.ends_with("exec \"$SHELL\" -l"), "{s}");
        assert!(s.contains(install_of("claude").unwrap()), "{s}");
        assert!(AGENTS.iter().all(|a| install_of(a.0).is_some_and(|i| cfg!(target_os = "macos") || !i.contains("brew"))));
        assert_eq!(launch(&builtin()[0], None, None, false), None);
    }

    /// FR-32: a failed start says what happened; only the agent's own status command can make it "not logged in".
    #[test]
    fn exit_note_says_logged_out_only_when_status_command_says_so() {
        let dir = std::env::temp_dir().join(format!("gembala-fr32-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let fake = |name: &str, status_exit: i32, run_exit: i32| {
            let path = dir.join(name);
            std::fs::write(&path, format!("#!/bin/sh\nif [ \"$1\" = auth ]; then exit {status_exit}; fi\nexit {run_exit}\n")).unwrap();
            std::fs::set_permissions(&path, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
            path.to_string_lossy().into_owned()
        };
        let run = |command: String, agent: &str| {
            let p = Profile { command, agent: agent.into(), name: "Claude Code".into(), ..builtin()[1].clone() };
            let out = Command::new("/bin/sh").env("SHELL", "/usr/bin/true").arg("-c").arg(launch(&p, None, None, false).unwrap()).output().unwrap();
            String::from_utf8_lossy(&out.stdout).into_owned()
        };
        let out = run(fake("out", 1, 1), "claude");
        assert!(out.contains("isn't logged in") && out.contains("claude auth login"), "{out}");
        let out = run(fake("in", 0, 1), "claude");
        assert!(out.contains("stopped with exit code 1") && !out.contains("logged in"), "{out}");
        // no status command known for this agent: only the plain note; a clean exit says nothing
        assert!(run(fake("omp", 1, 1), "omp").contains("stopped with exit code 1"));
        assert!(!run(fake("ok", 1, 0), "claude").contains("stopped"));
        // an API key from `secret_env` may be the login: no "logged out" claim then
        let p = Profile { command: fake("key", 1, 1), agent: "claude".into(), name: "Claude Code".into(), secret_env: vec![("K".into(), "keychain:a/b".into())], ..builtin()[1].clone() };
        assert!(!exit_note(&p, "").contains("isn't logged in"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn mode_izin_jadi_flag_per_agent() {
        let auto = |a: &str| permission_flags(a, "auto").join(" ");
        assert_eq!(auto("claude"), "--permission-mode auto");
        assert_eq!(auto("omp"), "--approval-mode=yolo");
        assert_eq!(auto("codex"), "--approve-for-me");
        assert!(permission_flags("opencode", "auto").is_empty() && permission_flags("claude", "default").is_empty());
        let p = builtin()[4].clone();
        assert_eq!(p.permission, "auto");
        assert!(launch(&p, None, None, false).unwrap().contains("'omp' '--approval-mode=yolo' );"));
        let (ps, errs) = parse("[[profile]]\nid = \"omp\"\npermission = \"yolo\"\n");
        assert!(errs.iter().any(|e| e.contains("opts=default, auto")) && ps.iter().find(|p| p.id == "omp").unwrap().permission == "auto");
        let (ps, errs) = parse("[[profile]]\nid = \"omp\"\npermission = \"default\"\n");
        assert!(errs.is_empty());
        assert!(!launch(ps.iter().find(|p| p.id == "omp").unwrap(), None, None, false).unwrap().contains("--approval-mode=yolo"));
    }

    #[test]
    fn launch_jalan_dan_pesan_127() {
        // command missing: the install message shows, then a login shell (here `exit` through a fake SHELL env)
        let p = Profile { command: "gembala-tidak-ada-xyz".into(), ..builtin()[1].clone() };
        let out = Command::new("/bin/sh").env("SHELL", "/usr/bin/true").arg("-c").arg(launch(&p, None, None, false).unwrap()).output().unwrap();
        let text = String::from_utf8_lossy(&out.stdout);
        assert!(text.contains("Claude Code isn't in the login shell PATH") && text.contains(install_of("claude").unwrap()), "{text}");
    }

    #[test]
    fn shown_args_tanpa_sisipan_gembala() {
        let h = Hooks { exe: "/Apps/Gem bala/gembala".into(), dir: "/cfg/hooks".into() };
        for (agent, user) in [("claude", vec!["--model", "opus"]), ("codex", vec!["resume", "--last"]), ("omp", vec!["--verbose"])] {
            let p = builtin().into_iter().find(|p| p.id == agent).unwrap();
            let mut args: Vec<String> = vec![agent.into()];
            args.extend(hook_flags(&p, &h, false).0);
            args.extend(user.iter().map(|s| s.to_string()));
            assert_eq!(shown_args(&args), format!("{agent} {}", user.join(" ")));
        }
        // hint from another daemon build + session id from the zsh function: only what the user typed is left
        assert!(PETUNJUK.starts_with(PETUNJUK_START));
        let typed = ["claude", "--append-system-prompt", "You run in a Gembala pane. Older text.", "--model", "opus", "--session-id", "9e38"];
        assert_eq!(shown_args(&typed.map(String::from)), "claude --model opus");
        let addons = ["claude", "--plugin-dir", "/p/caveman", "--mcp-config", "/cfg/mcp/w.json", "--strict-mcp-config", "-c"];
        assert_eq!(shown_args(&addons.map(String::from)), "claude -c");
        let codex = ["codex", "-c", "mcp_servers.probe.command=\"node\"", "resume"];
        assert_eq!(shown_args(&codex.map(String::from)), "codex resume");
        let agy = ["/opt/homebrew/Caskroom/antigravity-cli/1.5.9,4515810895593472/antigravity", "--conversation", "9621b78e-3807-4ec0-9050-1170e2dfa4b6"];
        assert_eq!(shown_args(&agy.map(String::from)), "agy --conversation 9621b78e-3807-4ec0-9050-1170e2dfa4b6");
    }

    #[test]
    fn hook_dipasang_per_agent() {
        let h = Hooks { exe: "/Apps/Gem bala/gembala".into(), dir: "/cfg/hooks".into() };
        let by = |id: &str| builtin().into_iter().find(|p| p.id == id).unwrap();
        let claude = launch(&by("claude"), Some(&h), None, false).unwrap();
        assert!(claude.contains("'claude' '--settings' '{\"hooks\":"), "{claude}");
        assert!(claude.contains("hook claude stop"), "{claude}");
        // zsh after the agent exits loads the hooks again (input editor + blocks), the user's ZDOTDIR carried along;
        // bash has no ZDOTDIR, so its pane shell gets the hook `--rcfile` again
        let tail = if cfg!(target_os = "linux") { "*/zsh) exec env ZDOTDIR='/cfg/hooks' GEMBALA_USER_ZDOTDIR=\"${ZDOTDIR:-$HOME}\" \"$SHELL\" -l ;; */bash) exec \"$SHELL\" --rcfile '/cfg/hooks/.bashrc' -i ;; *) exec \"$SHELL\" -l ;; esac" } else { "*/zsh) exec env ZDOTDIR='/cfg/hooks' GEMBALA_USER_ZDOTDIR=\"${ZDOTDIR:-$HOME}\" \"$SHELL\" -l ;; *) exec \"$SHELL\" -l ;; esac" };
        assert!(claude.contains(tail), "{claude}");
        let tail = "case \"$SHELL\" in */zsh) exec env ZDOTDIR=/h GEMBALA_USER_ZDOTDIR=\"${ZDOTDIR:-$HOME}\" \"$SHELL\" -l ;; *) exec \"$SHELL\" -l ;; esac";
        let out = std::process::Command::new("/bin/sh").args(["-c", &tail.replace("\"$SHELL\" -l ;; *)", "sh -c 'echo $ZDOTDIR $GEMBALA_USER_ZDOTDIR' ;; *)")]).env("SHELL", "/bin/zsh").env("ZDOTDIR", "/u").output().unwrap();
        assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "/h /u");
        // `gembala` hint through the official flag; a single quote inside would break the shell quoting
        assert!(!PETUNJUK.contains('\'') && claude.contains(&format!("'--append-system-prompt' '{PETUNJUK}'")), "{claude}");
        assert!(launch(&by("omp"), Some(&h), None, false).unwrap().contains(&format!("'--append-system-prompt={PETUNJUK} {OMP_TOOLS}'")));
        // FR-13: read-only role locked in Claude, brief goes into the hint
        let ro = Profile { readonly: true, brief: "Your role: reviewer.".into(), ..by("claude") };
        let l = launch(&ro, Some(&h), None, false).unwrap();
        assert!(l.contains("'--disallowedTools' 'Edit' 'Write'") && l.contains("Your role: reviewer."), "{l}");
        let c = launch(&Profile { readonly: true, brief: "B".into(), ..by("codex") }, Some(&h), None, false).unwrap();
        assert!(!c.contains("disallowedTools") && c.contains("\\n\\nB"), "{c}");
        let codex = launch(&by("codex"), Some(&h), None, false).unwrap();
        assert!(codex.contains("'-c' 'notify=[\"/Apps/Gem bala/gembala\",\"hook\",\"codex\",\"notify\"]'"), "{codex}");
        assert!(codex.contains(&format!("'-c' 'developer_instructions=\"{PETUNJUK}\"'")), "{codex}");
        let files = hook_files(&h);
        let oc: serde_json::Value = serde_json::from_str(&files.iter().find(|f| f.0 == "opencode.json").unwrap().1).unwrap();
        assert_eq!(oc["instructions"][0], "/cfg/hooks/gembala.md");
        assert!(files.iter().any(|f| f.0 == "gembala.md" && f.1.contains(PETUNJUK)));
        let rc = &files.iter().find(|f| f.0 == ".zshrc").unwrap().1;
        // the agent functions in .zshrc must be valid zsh syntax
        let tmp = std::env::temp_dir().join(format!("gembala-zshrc-{}", std::process::id()));
        std::fs::write(&tmp, rc).unwrap();
        let ok = std::process::Command::new("zsh").arg("-n").arg(&tmp).status().unwrap().success();
        let _ = std::fs::remove_file(&tmp);
        assert!(ok, "{rc}");
        assert!(rc.contains("--session-id") && rc.contains("hook\",\"codex\",\"notify") && rc.contains("function opencode {"), "{rc}");
        assert!(rc.contains("function claude {") && rc.contains("'/cfg/hooks/gembala.md'"), "{rc}");
        assert!(launch(&by("opencode"), Some(&h), None, false).unwrap().contains("export OPENCODE_CONFIG='/cfg/hooks/opencode.json'"));
        assert!(launch(&by("omp"), Some(&h), None, false).unwrap().contains("'--hook=/cfg/hooks/omp-gembala.ts'"));
        assert_eq!(launch(&by("shell"), Some(&h), None, false), None);
        // the Claude hook command runs in a shell: a path with spaces stays one word
        let settings: serde_json::Value = serde_json::from_str(hook_flags(&by("claude"), &h, false).0[1].as_str()).unwrap();
        assert_eq!(settings["hooks"]["Stop"][0]["hooks"][0]["command"], "'/Apps/Gem bala/gembala' hook claude stop");
        assert_eq!(settings["hooks"]["PostToolUse"][0]["hooks"][0]["command"], "'/Apps/Gem bala/gembala' hook claude tool");
        assert_eq!(settings["hooks"]["StopFailure"][0]["hooks"][0]["command"], "'/Apps/Gem bala/gembala' hook claude stop");
        // FR-102: the status line goes through the wrapper; the user's own command is run by it
        assert_eq!(settings["statusLine"], serde_json::json!({"type": "command", "command": "'/Apps/Gem bala/gembala' statusline"}));
        // FR-27: no saver = no RTK entry; saver + rtk found = RTK first, then Gembala's own tool hook
        assert_eq!(settings["hooks"]["PreToolUse"].as_array().map(Vec::len), Some(1), "{settings}");
        let with = claude_hooks("/x/gembala", true);
        assert_eq!(with["hooks"]["PreToolUse"][0]["matcher"], "Bash", "{with}");
        assert_eq!(with["hooks"]["PreToolUse"][0]["hooks"][0]["command"], "rtk hook claude", "{with}");
        assert_eq!(with["hooks"]["PreToolUse"][1]["hooks"][0]["command"], "'/x/gembala' hook claude tool", "{with}");
        // FR-4: a typed claude carries the same hooks (status from hooks, not the screen)
        assert!(rc.contains(&q(&settings.to_string())), "{rc}");
        // SEC-20: the agent launch and both wrapper sets run through `gembala jail --`
        assert_eq!(claude.contains("'/Apps/Gem bala/gembala' jail -- 'claude'"), cfg!(target_os = "linux"), "{claude}");
        for agent in ["claude", "codex", "omp", "opencode", "commandcode"] {
            let prefix = if cfg!(target_os = "linux") { "gembala jail -- " } else { "" };
            assert!(rc.contains(&format!("command {prefix}{agent}")), "{rc}");
        }
        assert_eq!(rc.contains("gembala jail --"), cfg!(target_os = "linux"));
        assert_eq!(rc.contains("function gemini"), cfg!(target_os = "linux"));
        assert_eq!(rc.contains("function agy"), cfg!(target_os = "linux"));
        let bashrc = &files.iter().find(|f| f.0 == ".bashrc").unwrap().1;
        assert!(bashrc.contains("function claude") && bashrc.contains("command gembala jail -- claude"), "{bashrc}");
        assert!(bashrc.contains("command gembala jail -- codex") && bashrc.contains("command gembala jail -- gemini") && bashrc.contains("command gembala jail -- agy"), "{bashrc}");
        // the bash wrappers must be valid bash
        let tmp = std::env::temp_dir().join(format!("gembala-bashrc-{}", std::process::id()));
        std::fs::write(&tmp, bashrc).unwrap();
        let ok = std::process::Command::new("/bin/bash").arg("-n").arg(&tmp).status().unwrap().success();
        let _ = std::fs::remove_file(&tmp);
        assert!(ok, "{bashrc}");
    }

    /// FR-58, FR-9: bash has no ZDOTDIR. The hook files read the login files, then put the daemon's folder back, and
    /// carry the same OSC 133 markers as zsh (the pane's block timeline and the UI input editor).
    #[test]
    fn bash_hook_mengembalikan_path() {
        use std::os::unix::fs::PermissionsExt;
        let d = std::env::temp_dir().join(format!("gembala-bash-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("home")).unwrap();
        std::fs::create_dir_all(d.join("bin")).unwrap();
        let exe = d.join("bin/gembala");
        std::fs::write(&exe, "#!/bin/sh\n").unwrap();
        std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o755)).unwrap();
        // Debian/Ubuntu /etc/profile replaces PATH wholesale; a login file doing the same must not cost the folder
        std::fs::write(d.join("home/.bash_profile"), "PATH=/usr/bin:/bin\nexport PATH\n").unwrap();
        let h = Hooks { exe: exe.to_string_lossy().into_owned(), dir: d.clone() };
        let files = hook_files(&h);
        let rc = &files.iter().find(|f| f.0 == ".bashrc").unwrap().1;
        let env = &files.iter().find(|f| f.0 == ".bash_env").unwrap().1;
        std::fs::write(d.join(".bashrc"), rc).unwrap();
        std::fs::write(d.join(".bash_env"), env).unwrap();
        for name in [".bashrc", ".bash_env"] {
            let ok = std::process::Command::new("/bin/bash").arg("-n").arg(d.join(name)).status().unwrap().success();
            assert!(ok, "{name}");
        }
        // SEC-40: every marker carries the pane's nonce right after the number
        assert!(rc.contains("133;%s;D") && rc.contains("133;%s;C") && rc.contains("133;%s;A") && rc.contains(";B"), "{rc}");
        assert!(!rc.contains("133;D") && !rc.contains("133;C;") && !rc.contains("133;A;") && !rc.contains("133;B"), "{rc}");
        assert!(rc.contains("trap '__gembala_preexec' DEBUG") && rc.contains("PROMPT_COMMAND="), "{rc}");
        // interactive (`--rcfile`): the folder is back after the login file wiped PATH, and so is the PATH the pane
        // was started with (an agent the app found through its own PATH must stay reachable in a bash pane)
        let out = std::process::Command::new("/bin/bash")
            .args(["--rcfile", d.join(".bashrc").to_str().unwrap(), "-i", "-c", "case \":$PATH:\" in *\":$GEMBALA_T:\"*) echo ADA ;; esac"])
            .env("HOME", d.join("home"))
            .env("GEMBALA_T", d.join("bin"))
            .env("PATH", format!("{}:/usr/bin:/bin", d.join("bin").display()))
            .env_remove("GEMBALA_EDITOR")
            .output()
            .unwrap();
        assert!(String::from_utf8_lossy(&out.stdout).contains("ADA"), "{out:?}");
        // `-c` (agent launch): BASH_ENV reads the login files, and it doesn't leak into the pane's own scripts
        let out = std::process::Command::new("/bin/bash")
            .args(["-c", "command -v gembala; echo BASH_ENV=${BASH_ENV:-kosong}"])
            .env("HOME", d.join("home"))
            .env("PATH", format!("{}:/usr/bin:/bin", d.join("bin").display()))
            .env("BASH_ENV", d.join(".bash_env"))
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&out.stdout);
        assert!(text.contains(&exe.to_string_lossy().to_string()) && text.contains("BASH_ENV=kosong"), "{text}");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn gemini_launch_resume_and_permission() {
        let mut p = builtin().into_iter().find(|p| p.id == "gemini").unwrap();
        assert_eq!((p.command.as_str(), p.permission.as_str()), ("gemini", "default"));
        let hooks = Hooks { exe: "/x/gembala".into(), dir: "/cfg/hooks".into() };
        // no hook flags: Gemini only takes system settings from a root-owned file (TECH 45), its status is read from the screen
        let plain = launch(&p, Some(&hooks), None, false).unwrap();
        assert!(!plain.contains("GEMINI_") && !plain.contains("--approval-mode") && !plain.contains("--yolo"), "{plain}");
        p.permission = "auto".into();
        let resume = Session { id: Some("12345678-1234-5678-1234-567812345678".into()), resume: true };
        assert!(launch(&p, Some(&hooks), Some(&resume), false).unwrap().contains("'--approval-mode' 'auto_edit' '--resume' 'latest'"));
        assert_eq!(session_flags("gemini", &Session { id: None, resume: true }), ["--resume", "latest"]);
        assert!(session_flags("gemini", &Session { id: None, resume: false }).is_empty());
        assert!(picker_flags("gemini").is_empty());
        assert_eq!(hook_status("gemini", "start", "{}"), None);
    }

    #[test]
    fn agy_launch_resume_and_permission() {
        let mut p = builtin().into_iter().find(|p| p.id == "agy").unwrap();
        let hooks = Hooks { exe: "/x/gembala".into(), dir: "/cfg/hooks".into() };
        let launch_cmd = launch(&p, Some(&hooks), None, false).unwrap();
        assert!(launch_cmd.contains("--settings") && launch_cmd.contains("statusline agy") && launch_cmd.contains("stack_with_default\":true"), "{launch_cmd}");
        assert!(launch_cmd.contains("--add-dir") && launch_cmd.contains("/cfg/hooks/agy"));
        assert!(!launch_cmd.contains("~/.gemini") && !launch_cmd.contains("--dangerously-skip-permissions") && !launch_cmd.contains("--mode' 'auto"));
        assert!(!launch_cmd.contains("agentMode") && !launch_cmd.contains("--mode"), "{launch_cmd}");
        let structured = agy_structured_flags(&hooks);
        let settings_at = structured.iter().position(|arg| arg == "--settings").unwrap();
        let settings: serde_json::Value = serde_json::from_str(&structured[settings_at + 1]).unwrap();
        assert!(settings["statusLine"]["command"].as_str().unwrap().contains("statusline agy"));
        assert!(settings["statusLine"]["stack_with_default"].as_bool().unwrap());
        assert!(structured.windows(2).any(|w| w == ["--add-dir", "/cfg/hooks/agy"]), "{structured:?}");
        assert!(!structured.iter().any(|arg| arg == "--dangerously-skip-permissions"), "{structured:?}");
        p.permission = "auto".into();
        assert!(launch(&p, Some(&hooks), None, false).unwrap().contains("'--dangerously-skip-permissions'"));
        let id = "12345678-1234-5678-1234-567812345678";
        assert_eq!(session_flags("agy", &Session { id: Some(id.into()), resume: true }), ["--conversation", id]);
        assert_eq!(session_flags("agy", &Session { id: None, resume: true }), ["--continue"]);
        assert_eq!(session_flags("omp", &Session { id: Some("omp-session-1".into()), resume: true }), ["--resume", "omp-session-1"]);
        assert!(picker_flags("agy").is_empty());
        assert!(valid_session("agy", id) && !valid_session("agy", "--yolo"));
        assert!(hook_files(&hooks).iter().any(|(name, body)| *name == "agy/AGENTS.md" && body.contains("gembala send")));
    }

    #[test]
    fn commandcode_launch_resume_and_status() {
        let mut p = builtin().into_iter().find(|p| p.id == "commandcode").unwrap();
        assert_eq!(p.command, "commandcode");
        assert_eq!(p.permission, "default");
        let hooks = Hooks { exe: "/x/gembala".into(), dir: "/cfg/hooks".into() };
        let launch_cmd = launch(&p, Some(&hooks), None, false).unwrap();
        assert!(launch_cmd.contains("'commandcode' '--mod' '/cfg/hooks/commandcode-gembala.mjs'"), "{launch_cmd}");
        assert!(!launch_cmd.contains("--permission-mode"));
        assert_eq!(permission_flags("commandcode", "auto"), ["--permission-mode", "accept-edits"]);
        p.permission = "auto".into();
        let id = "12345678-1234-5678-1234-567812345678";
        let resume = Session { id: Some(id.into()), resume: true };
        assert!(launch(&p, Some(&hooks), Some(&resume), false).unwrap().contains(&format!("'--resume' '{id}'")));
        assert_eq!(session_flags("commandcode", &Session { id: None, resume: true }), ["--continue"]);
        assert_eq!(session_flags("commandcode", &Session { id: Some("x;id".into()), resume: true }), ["--continue"]);
        assert_eq!(session_flags("commandcode", &Session { id: Some("--yolo".into()), resume: true }), ["--continue"]);
        assert!(session_flags("commandcode", &Session { id: Some(id.into()), resume: false }).is_empty());
        assert_eq!(picker_flags("commandcode"), ["--resume"]);
        for (event, status) in [("start", "start"), ("busy", "working"), ("permission", "blocked"), ("end", "done")] {
            assert_eq!(hook_status("commandcode", event, "{}"), Some(status));
        }
        assert_eq!(hook_status("commandcode", "notify", "permission"), None);
        assert_eq!(hook_last("commandcode", r#"{"last_assistant_message":"Done"}"#).as_deref(), Some("Done"));
        assert_eq!(hook_last("commandcode", "{}"), None);
        let files = hook_files(&hooks);
        let module = &files.iter().find(|f| f.0 == "commandcode-gembala.mjs").unwrap().1;
        assert!(!module.contains("__EXE__") && !module.contains("__HINT__"));
        for wrapper in [zsh_agents(&hooks.dir, &hooks.exe), bash_agents(&hooks.dir, &hooks.exe)] {
            assert!(wrapper.contains("function commandcode") && wrapper.contains("function cmd ") && wrapper.contains("function cmdc "));
        }
    }

    #[test]
    fn sesi_per_agent() {
        let by = |id: &str| builtin().into_iter().find(|p| p.id == id).unwrap();
        let id = "0b6f2a1e-5c3d-4e7f-8a9b-1c2d3e4f5a6b";
        let new = Session { id: Some(id.into()), resume: false };
        let again = Session { id: Some(id.into()), resume: true };
        assert!(launch(&by("claude"), None, Some(&new), false).unwrap().contains(&format!("'claude' '--session-id' '{id}'")));
        assert!(launch(&by("claude"), None, Some(&again), false).unwrap().contains(&format!("'claude' '--resume' '{id}'")));
        // FR-68: exact id when there is one, "last session in folder" only without an id
        assert!(launch(&by("codex"), None, Some(&again), false).unwrap().contains(&format!("'codex' 'resume' '{id}'")));
        assert!(launch(&by("opencode"), None, Some(&Session { id: Some("ses_4Ab-9".into()), resume: true }), false).unwrap().contains("'opencode' '--session' 'ses_4Ab-9'"));
        // FR-72: the agent's own session picker = picker flag, no new session id
        let mut pick = by("claude");
        pick.args.extend(picker_flags("claude").iter().map(|s| s.to_string()));
        let l = launch(&pick, None, Some(&Session { id: None, resume: false }), false).unwrap();
        assert!(l.contains("'claude' '--resume'") && !l.contains("--session-id"), "{l}");
        assert!(picker_flags("opencode").is_empty());
        let none = Session { id: None, resume: true };
        assert!(launch(&by("codex"), None, Some(&none), false).unwrap().contains("'codex' 'resume' '--last'"));
        assert!(launch(&by("opencode"), None, Some(&none), false).unwrap().contains("'opencode' '--continue'"));
        assert!(!valid_session("opencode", "a b") && !valid_session("codex", "ses_1") && valid_session("omp", "01a19b03-x"));
        let bad = Session { id: Some("x; rm -rf /".into()), resume: false };
        // the rejected id never reaches the command (the launch also carries the PATH, which may hold "rm" on a runner)
        let l = launch(&by("claude"), None, Some(&bad), false).unwrap();
        assert!(!l.contains("x; rm") && !l.contains("rm -rf"), "{l}");
        assert!(valid_uuid(id) && !valid_uuid("0b6f2a1e"));
    }

    /// FR-121 (TECH 76.7): Claude hook inputs become chat rows: prompt, a step and its end (ok or failed), the answer;
    /// events without a row, other agents and an empty answer give none
    #[test]
    fn codex_hooks_carry_the_approval_inline() {
        let exe = "/Apps/Gem bala/gembala";
        let bare = codex_hooks(exe, None);
        assert_eq!(bare.len(), 6);
        // each `-c` value is a TOML `key = value`, the command keeps the quoted path
        for v in bare.iter().skip(1).step_by(2) {
            let doc: toml_edit::DocumentMut = v.parse().unwrap_or_else(|e| panic!("{v}: {e}"));
            let (ev, item) = doc["hooks"].as_table().unwrap().iter().next().unwrap();
            let cmd = item.as_array().unwrap().get(0).unwrap().as_inline_table().unwrap()["hooks"].as_array().unwrap().get(0).unwrap().as_inline_table().unwrap()["command"].as_str().unwrap().to_string();
            assert!(cmd.starts_with("'/Apps/Gem bala/gembala' hook codex "), "{ev}: {cmd}");
        }
        let h: Vec<String> = (0..3).map(|i| format!("{i}").repeat(64)).collect();
        let full = codex_hooks(exe, Some(&h));
        assert_eq!(&full[..6], &bare[..]);
        let doc: toml_edit::DocumentMut = full[7].parse().unwrap();
        let state = doc["hooks"]["state"].as_inline_table().unwrap();
        assert_eq!(state["/<session-flags>/config.toml:post_tool_use:0:0"].as_inline_table().unwrap()["trusted_hash"].as_str(), Some(format!("sha256:{}", "2".repeat(64)).as_str()));
        // the hashes come back in the same order from a `hooks/list` answer; the user's own hooks are left out
        let ours: Vec<Value> = ["user_prompt_submit", "pre_tool_use", "post_tool_use"]
            .iter()
            .zip(&h)
            .map(|(k, x)| json!({"key": format!("/<session-flags>/config.toml:{k}:0:0"), "currentHash": format!("sha256:{x}")}))
            .collect();
        let list = json!({"data": [{"hooks": [{"key": "/u/.codex/hooks.json:stop:0:0", "currentHash": format!("sha256:{}", "f".repeat(64))}]}, {"hooks": ours}]});
        assert_eq!(codex_hook_hashes(&list), Some(h));
        assert_eq!(codex_hook_hashes(&json!({"data": [{"hooks": []}]})), None);
        let odd = json!({"data": [{"hooks": [{"key": "/<session-flags>/config.toml:user_prompt_submit:0:0", "currentHash": "sha256:x\"}"}]}]});
        assert_eq!(codex_hook_hashes(&odd), None);
    }

    /// payloads written by codex 0.172's hooks (spike 1 Jan 2027), trimmed
    #[test]
    fn hook_chat_rows_from_codex_hooks() {
        let row = |ev: &str, p: &str| hook_chat("codex", ev, p).unwrap_or_default();
        assert_eq!(row("prompt", r#"{"hook_event_name":"UserPromptSubmit","prompt":"Run ls, then reply halo."}"#), json!({"who":"me","text":"Run ls, then reply halo."}));
        let pre = row("tool", r#"{"hook_event_name":"PreToolUse","tool_name":"Bash","tool_input":{"command":"rtk ls"},"tool_use_id":"exec-3cc9"}"#);
        assert_eq!((pre["tool"].as_str(), pre["text"].as_str(), pre["id"].as_str()), (Some("Bash"), Some("rtk ls"), Some("exec-3cc9")));
        let post = row("tool", r#"{"hook_event_name":"PostToolUse","tool_name":"Bash","tool_input":{"command":"rtk ls"},"tool_response":"gem/\nlog/\n","tool_use_id":"exec-3cc9"}"#);
        assert_eq!(post, json!({"who":"tool_end","id":"exec-3cc9","ok":true,"text":"gem/\nlog/\n"}));
        // the answer: from `notify`, with or without the hooks
        assert_eq!(row("notify", r#"{"type":"agent-turn-complete","last-assistant-message":"halo"}"#), json!({"who":"agent","text":"halo"}));
        assert!(hook_chat("codex", "notify", r#"{"type":"agent-turn-complete","last-assistant-message":" "}"#).is_none());
        // rows only: the status is read from Codex's screen, a refused dialog can't leave the pane `blocked`
        assert_eq!((hook_status("codex", "prompt", ""), hook_status("codex", "tool", ""), hook_status("codex", "permission", "")), (Some("chat"), Some("chat"), None));
    }

    #[test]
    fn hook_chat_rows_from_opencode_plugin() {
        let row = |p: Value| hook_chat("opencode", "chat", &p.to_string()).unwrap_or_default();
        assert_eq!(hook_status("opencode", "chat", ""), Some("chat"));
        assert_eq!(row(json!({"kind":"prompt","text":"benerin tes"})), json!({"who":"me","text":"benerin tes"}));
        assert_eq!(row(json!({"kind":"text","text":"halo"})), json!({"who":"agent","text":"halo"}));
        let ls = row(json!({"kind":"tool","id":"call_1","tool":"bash","input":{"command":"ls"}}));
        assert_eq!((ls["who"].as_str(), ls["tool"].as_str(), ls["text"].as_str()), (Some("tool"), Some("bash"), Some("ls")));
        let edit = row(json!({"kind":"tool","id":"call_2","tool":"edit","input":{"filePath":"/a/b.rs","oldString":"x < 1","newString":"x <= 1"}}));
        assert_eq!((edit["tool"].as_str(), edit["text"].as_str()), (Some("Edit"), Some("/a/b.rs")));
        assert_eq!(edit["diff"], json!({"file":"/a/b.rs","old":"x < 1","new":"x <= 1"}));
        assert_eq!(row(json!({"kind":"tool_end","id":"call_1","tool":"bash","ok":true,"output":"a.rs\n"})), json!({"who":"tool_end","id":"call_1","ok":true,"text":"a.rs\n"}));
        // what a file holds isn't kept: read and grep results
        assert_eq!(row(json!({"kind":"tool_end","id":"call_3","tool":"read","ok":true,"output":"SECRET=1"}))["text"], "");
        assert_eq!(row(json!({"kind":"tool_end","id":"call_4","tool":"grep","ok":true,"output":".env:1: SECRET=1"}))["text"], "");
        assert_eq!(row(json!({"kind":"tool","id":"call_4","tool":"grep","input":{"pattern":"SECRET"}}))["tool"], "Grep");
        assert!(hook_chat("opencode", "idle", "ses_1").is_none());
    }

    #[test]
    fn hook_chat_rows_from_claude_hooks() {
        let row = |ev: &str, p: &str| hook_chat("claude", ev, p).unwrap_or_default();
        assert_eq!(row("prompt", r#"{"hook_event_name":"UserPromptSubmit","prompt":"benerin tes"}"#), json!({"who":"me","text":"benerin tes"}));
        let pre = row("tool", r#"{"hook_event_name":"PreToolUse","tool_name":"Edit","tool_use_id":"toolu_1","tool_input":{"file_path":"/a/b.rs","old_string":"x < 1","new_string":"x <= 1"}}"#);
        assert_eq!((pre["who"].as_str(), pre["id"].as_str(), pre["text"].as_str()), (Some("tool"), Some("toolu_1"), Some("/a/b.rs")));
        assert_eq!(pre["diff"], json!({"file":"/a/b.rs","old":"x < 1","new":"x <= 1"}));
        let bash = row("tool", r#"{"hook_event_name":"PreToolUse","tool_name":"Bash","tool_use_id":"toolu_2","tool_input":{"command":"cargo test"}}"#);
        assert_eq!((bash["text"].as_str(), bash["diff"].is_null()), (Some("cargo test"), true));
        let post = row("tool", r#"{"hook_event_name":"PostToolUse","tool_use_id":"toolu_2","tool_response":{"stdout":"ok. 3 passed","stderr":""}}"#);
        assert_eq!(post, json!({"who":"tool_end","id":"toolu_2","ok":true,"text":"ok. 3 passed"}));
        // file contents never become a row: not what a step read, not what it wrote into a file that holds secrets
        let read = row("tool", r#"{"hook_event_name":"PostToolUse","tool_name":"Read","tool_use_id":"toolu_4","tool_response":{"file":{"content":"db:5432:raka:rahasia"}}}"#);
        assert_eq!(read, json!({"who":"tool_end","id":"toolu_4","ok":true,"text":""}));
        for f in ["/a/.env.local", "/a/app.properties", "/home/x/.dbpass", "/a/server.pem"] {
            let w = row("tool", &json!({"hook_event_name":"PreToolUse","tool_name":"Write","tool_use_id":"t","tool_input":{"file_path":f,"content":"rahasia"}}).to_string());
            assert!(w["text"] == f && !w.to_string().contains("rahasia"), "{w}");
        }
        let fail = row("toolfail", r#"{"hook_event_name":"PostToolUseFailure","tool_use_id":"toolu_3","error":"exit 1"}"#);
        assert_eq!((fail["ok"].as_bool(), fail["text"].as_str()), (Some(false), Some("exit 1")));
        assert_eq!(row("stop", r#"{"hook_event_name":"Stop","last_assistant_message":"Selesai."}"#), json!({"who":"agent","text":"Selesai."}));
        assert_eq!(hook_chat("claude", "stop", r#"{"hook_event_name":"Stop","last_assistant_message":"  "}"#), None);
        assert_eq!(hook_chat("claude", "stop", r#"{"hook_event_name":"StopFailure","error":"rate_limit"}"#), None);
        assert_eq!(hook_chat("claude", "substop", r#"{"hook_event_name":"SubagentStop","agent_type":"","last_assistant_message":"Silent."}"#), None);
        assert_eq!(row("substop", r#"{"hook_event_name":"SubagentStop","agent_type":"Explore","last_assistant_message":"ada"}"#)["tool"], "Explore");
        assert_eq!(hook_chat("claude", "notify",r#"{"hook_event_name":"Notification"}"#), None);
        assert_eq!(hook_chat("omp", "prompt", r#"{"prompt":"x"}"#), None);
        assert_eq!(hook_status("claude", "toolfail", ""), Some("working"));
    }

    /// FR-80: the turn's answer comes from the hook input; omp's text arrives on stdin (its plugin), so a bare payload
    /// that isn't JSON is the answer, an empty one is no answer.
    #[test]
    fn jawaban_dari_hook_per_agent() {
        let claude = r#"{"session_id":"s","last_assistant_message":"Tabel 7 task siap diuji."}"#;
        assert_eq!(hook_last("claude", claude).as_deref(), Some("Tabel 7 task siap diuji."));
        let codex = r#"{"type":"agent-turn-complete","last-assistant-message":"File sudah dibuat."}"#;
        assert_eq!(hook_last("codex", codex).as_deref(), Some("File sudah dibuat."));
        assert_eq!(hook_last("omp", "Jawaban agent omp.").as_deref(), Some("Jawaban agent omp."));
        // nobody else carries one, and an empty or blank payload never becomes an answer
        assert_eq!(hook_last("opencode", "ses_4Ab-9"), None);
        assert_eq!(hook_last("omp", ""), None);
        assert_eq!(hook_last("omp", "   \n"), None);
        assert_eq!(hook_last("claude", r#"{"session_id":"s"}"#), None);
        assert_eq!(hook_last("codex", "not json"), None);
        // a long omp answer is cut at the 4.000 the daemon stores
        assert_eq!(hook_last("omp", &"x".repeat(5000)).map(|t| t.chars().count()), Some(4000));
    }

    #[test]
    fn status_dari_event_hook() {
        assert_eq!(hook_status("claude", "prompt", ""), Some("working"));
        assert_eq!(hook_status("claude", "substart", ""), Some("substart"));
        assert_eq!(hook_status("omp", "substart", ""), None); // omp's event isn't proven yet (TECH 29)
        assert_eq!(hook_status("omp", "approval", ""), Some("blocked"));
        assert_eq!(hook_status("omp", "resolved", ""), Some("working"));
        assert_eq!(hook_status("claude", "notify", r#"{"message":"Claude needs your permission to use Bash"}"#), Some("blocked"));
        assert_eq!(hook_status("claude", "notify", r#"{"message":"Claude is waiting for your input"}"#), Some("idle"));
        // the real payload always carries permission_mode: waiting for input stays idle
        let idle = r#"{"permission_mode":"auto","message":"Claude is waiting for your input","notification_type":"idle_prompt"}"#;
        assert_eq!(hook_status("claude", "notify", idle), Some("idle"));
        let ask = r#"{"permission_mode":"auto","message":"Claude needs your permission to use Bash","notification_type":"permission_prompt"}"#;
        assert_eq!(hook_status("claude", "notify", ask), Some("blocked"));
        assert_eq!(hook_status("codex", "notify", r#"{"type":"agent-turn-complete"}"#), Some("done"));
        assert_eq!(hook_status("codex", "notify", r#"{"type":"lain"}"#), None);
        // payload seen from Codex 0.166 (5 Nov 2026): the thread-title side turn is ignored, a real turn isn't
        let title = r#"{"type":"agent-turn-complete","thread-id":"01a1aa30-5331","input-messages":["Generate a concise, single-line task title of at most 36 characters"],"last-assistant-message":"{\"title\":\"Reply hello\"}"}"#;
        assert_eq!(hook_status("codex", "notify", title), None);
        let turn = r#"{"type":"agent-turn-complete","thread-id":"01a1aa2f-ca06","input-messages":["Reply with one word: hello"],"last-assistant-message":"hello"}"#;
        assert_eq!(hook_status("codex", "notify", turn), Some("done"));
        assert_eq!(hook_status("opencode", "permission", ""), Some("blocked"));
        assert_eq!(hook_status("omp", "end", ""), Some("done"));
        assert_eq!(hook_status("x", "y", ""), None);
    }

    #[test]
    fn folder_trust_dialogs_are_recognised() {
        // screens as Claude Code 2.1.311 and Codex 0.167 draw them (10 Nov 2026)
        assert!(trust_prompt(" Quick safety check: Is this a project you created or one you trust?\n ❯ No, exit\n   Yes, I trust this folder\n Enter to confirm · Esc to cancel"));
        assert!(trust_prompt("  Folder access\n  Trust this folder? Codex can read, edit, and run files here\n› 1. Trust and continue\n  2. Back to Agent Command Center\n  enter continue · esc back\n"));
        assert!(trust_prompt("Do you trust the contents of this project?\n> Yes, I trust this folder\n  No, exit\n↑/↓ Navigate · enter Confirm"));
        assert!(!trust_prompt("❯ Try \"fix lint errors\"\n  ⏵⏵ auto mode on (shift+tab to cycle)"));
        // an agent quoting the dialog in its answer, with its own prompt and status line below
        assert!(!trust_prompt("⏺ Claude shows:\n   Yes, I trust this folder\n   Enter to confirm · Esc to cancel\n❯ \n  ⏵⏵ auto mode on (shift+tab to cycle)"));
        assert!(!trust_prompt("› Ask Codex to do anything\n  GPT-6-Luna low · Context 100% left"));
    }

    #[test]
    fn status_dari_layar() {
        use std::time::Duration;
        let s = |t: &str, q: u64, p: &str| screen_status(t, Duration::from_millis(q), p);
        assert_eq!(s("Run rm -rf build? (y/N)", 5000, "working"), "blocked");
        assert_eq!(s("menulis file…", 200, "idle"), "working");
        assert_eq!(s("selesai", 4000, "working"), "done");
        assert_eq!(s("selesai", 4000, "idle"), "idle");
        assert_eq!(s("Do you want to proceed?", 100, "working"), "blocked");
        assert_eq!(s("Allow tool: bash\n❯ Approve\n  Deny", 100, "working"), "blocked");
        // Codex 0.166 (5 Nov 2026): only the options and footer are left in the tail
        assert_eq!(s("› 1. Yes, proceed (y)\n  3. No, and tell Codex what to do differently (esc)\n\n  Press enter to confirm or esc to cancel", 4000, "working"), "blocked");
        // an agent answer mentioning approve or permission isn't a dialog
        assert_eq!(s("psql bakal minta izin di shell-2, jadi approve kalau muncul", 4000, "working"), "done");
        assert_eq!(s("needs permission to write", 4000, "done"), "done");
    }

    #[test]
    fn versi_dari_teks() {
        assert_eq!(version_of("2.1.309 (Claude Code)").as_deref(), Some("2.1.309"));
        assert_eq!(version_of("codex-cli 0.149.0").as_deref(), Some("0.149.0"));
        assert_eq!(version_of("omp/18.13.3").as_deref(), Some("18.13.3"));
        assert_eq!(version_of("tanpa versi"), None);
    }

    #[test]
    fn output_besar_tidak_macet() {
        // 1 MB > pipe buffer: used to hang until the time limit and come back empty (changes panel "Loading…" for long)
        let mut c = std::process::Command::new("/bin/sh");
        c.args(["-c", "head -c 1048576 /dev/zero | tr '\\0' x"]).stdout(std::process::Stdio::piped());
        let t0 = Instant::now();
        let out = run_with_timeout(c, Duration::from_secs(3)).unwrap();
        assert_eq!(out.len(), 1 << 20);
        assert!(t0.elapsed() < Duration::from_secs(1), "{:?}", t0.elapsed());
    }

    /// FR-98: resume flags must not receive a second session id, including `--flag=value` forms.
    #[test]
    fn bash_claude_keeps_requested_session() {
        let dir = std::env::temp_dir().join(format!("gembala-bash-session-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let bin = |name: &str, body: &str| {
            let p = dir.join(name);
            std::fs::write(&p, format!("#!/bin/sh\n{body}\n")).unwrap();
            std::fs::set_permissions(&p, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        };
        bin("gembala", "[ \"$1\" = jail ] && { shift 2; exec \"$@\"; }; exit 1");
        bin("claude", "printf '<%s>' \"$@\"");
        std::fs::write(dir.join("gembala.md"), "hint").unwrap();
        for args in ["--resume=id", "--session-id=id", "--fork-session=x", "-r id", "-c", "--continue", "--continue=x", "--resume id", "--session-id id", "--fork-session x", "--model x"] {
            let script = format!("{}claude {args}", bash_agents(&dir, "/x/gembala"));
            let out = Command::new("/bin/bash").args(["--noprofile", "--norc", "-c", &script]).env("PATH", format!("{}:/usr/bin:/bin", dir.display())).output().unwrap();
            let text = String::from_utf8_lossy(&out.stdout);
            assert!(out.status.success(), "{args}: {out:?}");
            assert_eq!(text.matches("<--session-id>").count(), usize::from(args == "--session-id id" || args == "--model x"), "{args}: {text}");
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    /// FR-78: typed `claude` gets the daemon's add-on lines as separate arguments (spaces kept); no daemon = none
    #[test]
    fn claude_diketik_dapat_addon() {
        let dir = std::env::temp_dir().join(format!("gembala-zsh-addon-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let bin = |name: &str, body: &str| {
            let f = dir.join(name);
            std::fs::write(&f, format!("#!/bin/sh\n{body}\n")).unwrap();
            std::fs::set_permissions(&f, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        };
        bin("claude", "for a in \"$@\"; do printf '<%s>' \"$a\"; done");
        bin("uuidgen", "echo ID");
        std::fs::write(dir.join("gembala.md"), "hint").unwrap();
        let run = |gembala: &str| {
            bin("gembala", gembala);
            let script = format!("{}claude --x", zsh_agents(&dir, "/x/gembala"));
            let out = std::process::Command::new("zsh").args(["-f", "-c", &script]).env("PATH", format!("{}:/usr/bin:/bin", dir.display())).output().unwrap();
            String::from_utf8_lossy(&out.stdout).into_owned()
        };
        // the wrapper starts the agent through `gembala jail --`; the stub stands in for it (SEC-20)
        let out = run("[ \"$1\" = jail ] && { shift 2; exec \"$@\"; }; [ \"$1 $2\" = 'addons claude' ] && printf -- '--plugin-dir\\n/p a/x\\n'");
        assert!(out.ends_with("<--plugin-dir></p a/x><--session-id><id><--x>"), "{out}");
        assert!(run("[ \"$1\" = jail ] && { shift 2; exec \"$@\"; }; exit 1").ends_with("><--session-id><id><--x>"));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn shell_reloads_accounts_before_next_prompt() {
        let dir = std::env::temp_dir().join(format!("gembala-accounts-reload-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let account = |id: &str| crate::account::Account { id: id.into(), agent: "claude".into(), name: id.into(), dir: format!("/accounts/{id}"), share: vec![], model: String::new(), effort: String::new(), trust: true };
        let accounts = dir.join("accounts.zsh");
        let next = dir.join("next.zsh");
        std::fs::write(&accounts, zsh_accounts(&[account("lama")])).unwrap();
        std::fs::write(&next, format!("{}\n(( ++loads ))\n", zsh_accounts(&[account("baru")]))).unwrap();
        // Atomic config rewrites within the same second must still reload.
        let modified = std::fs::metadata(&accounts).unwrap().modified().unwrap();
        std::fs::File::options().write(true).open(&next).unwrap().set_times(std::fs::FileTimes::new().set_modified(modified)).unwrap();
        let rc = dir.join("rc.zsh");
        std::fs::write(&rc, zsh_agents(&dir, "/x/gembala")).unwrap();
        let script = format!(r#"
builtin source {rc}
(( $+functions[claude-lama] && ! $+functions[claude-baru] )) || exit 1
command mv {next} {accounts} || exit 2
for hook in $precmd_functions; do "$hook"; done
(( $+functions[claude-baru] && loads == 1 )) || exit 3
for hook in $precmd_functions; do "$hook"; done
(( loads == 1 )) || exit 4
function claude {{ print -r -- "$CLAUDE_CONFIG_DIR $*" }}
claude-baru --resume x
"#, rc = q(&rc.to_string_lossy()), next = q(&next.to_string_lossy()), accounts = q(&accounts.to_string_lossy()));
        let out = Command::new("zsh").args(["-f", "-c", &script]).output().unwrap();
        let _ = std::fs::remove_dir_all(dir);
        assert!(out.status.success(), "{:?}: {}", out.status, String::from_utf8_lossy(&out.stderr));
        assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "/accounts/baru --resume x");
    }

    #[test]
    fn claude_per_akun_di_shell() {
        let a = |id: &str, agent: &str, dir: &str| crate::account::Account { id: id.into(), agent: agent.into(), name: id.into(), dir: dir.into(), share: vec![], model: String::new(), effort: String::new(), trust: true };
        let rc = zsh_accounts(&[a("kantor", "claude", "~/.claude-kantor"), a("x", "codex", "~/.codex-x")]);
        assert!(!rc.contains("claude-x"), "{rc}");
        // the `claude` function (hooks) gets the account folder through env that reaches child processes
        let script = format!("function claude {{ command env | grep '^CLAUDE_CONFIG_DIR=' }}\n{rc}claude-kantor --versi");
        let out = std::process::Command::new("zsh").args(["-f", "-c", &script]).env("HOME", "/rumah").output().unwrap();
        assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "CLAUDE_CONFIG_DIR=/rumah/.claude-kantor", "{rc}");
        // FR-61 (8): account model/effort become flags before the user's arguments
        let mut k = a("kantor", "claude", "~/.claude-kantor");
        (k.model, k.effort) = ("opus".into(), "high".into());
        let script = format!("function claude {{ print -r -- \"$*\" }}\n{}claude-kantor --resume x", zsh_accounts(&[k]));
        let out = std::process::Command::new("zsh").args(["-f", "-c", &script]).output().unwrap();
        assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "--model opus --effort high --resume x");
        // Utama session from a Kantor account shell: `claude-utama` drops the account folder for that command only,
        // without a subshell (subshell depth 0) so `claude` is the pane's foreground process
        let script = format!("export CLAUDE_CONFIG_DIR=/k\nfunction claude {{ print -r -- \"${{CLAUDE_CONFIG_DIR:-utama}} $ZSH_SUBSHELL $*\" }}\n{}claude-utama --resume x; print -r -- $CLAUDE_CONFIG_DIR", zsh_accounts(&[a("kantor", "claude", "~/.claude-kantor")]));
        let out = std::process::Command::new("zsh").args(["-f", "-c", &script]).output().unwrap();
        assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "utama 0 --resume x\n/k");
        assert!(!zsh_accounts(&[]).contains("claude-utama"));
    }

    #[test]
    fn claude_diketik_membawa_session_start() {
        let rc = zsh_agents(std::path::Path::new("/cfg/hooks"), "/Apps/Gem bala/gembala");
        assert!(rc.contains("cfg='{\"hooks\":{") && rc.contains("\"SessionStart\"") && rc.contains("hook claude start") && rc.contains("hook claude stop"), "{rc}");
        assert_eq!(hook_status("claude", "start", "{}"), Some("start"));
    }

    /// FR-27: typed Claude gets the RTK hook only with the saver switch on (pane env) and `rtk` on PATH.
    #[test]
    fn claude_diketik_rtk_hanya_saat_hemat_dan_rtk_ada() {
        let dir = std::env::temp_dir().join(format!("gembala-rtk-typed-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("bin")).unwrap();
        for (name, body) in [("claude", "#!/bin/sh\nwhile [ $# -gt 0 ]; do [ \"$1\" = --settings ] && printf '%s' \"$2\"; shift; done\n"), ("rtk", "#!/bin/sh\n"), ("uuidgen", "#!/bin/sh\necho 0000\n"), ("gembala", "#!/bin/sh\n# Linux wraps the agent in `gembala jail -- <agent>`: run what follows the `--`\n[ \"$1\" = jail ] && { shift 2; exec \"$@\"; }\n")] {
            let f = dir.join("bin").join(name);
            std::fs::write(&f, body).unwrap();
            std::fs::set_permissions(&f, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        }
        std::fs::create_dir_all(dir.join("hooks")).unwrap();
        std::fs::write(dir.join("hooks/gembala.md"), "hint").unwrap();
        let rc = zsh_agents(&dir.join("hooks"), "/x/gembala");
        let run = |saver: Option<&str>, path: &str| {
            let mut c = std::process::Command::new("zsh");
            c.args(["-f", "-c", &format!("{rc}\nclaude")]).env("PATH", path).env_remove("GEMBALA_SAVER");
            if let Some(v) = saver { c.env("GEMBALA_SAVER", v); }
            String::from_utf8_lossy(&c.output().unwrap().stdout).into_owned()
        };
        let with = format!("{}:/usr/bin:/bin", dir.join("bin").display());
        assert!(run(Some("1"), &with).contains("rtk hook claude"));
        assert!(!run(None, &with).contains("rtk hook claude"));
        assert!(!run(Some("0"), &with).contains("rtk hook claude"));
        // saver on but no rtk installed: Gembala's own hooks only
        std::fs::remove_file(dir.join("bin/rtk")).unwrap();
        let out = run(Some("1"), &with);
        assert!(out.contains("hook claude start") && !out.contains("rtk hook claude"), "{out}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn omp_diketik_default_auto() {
        let dir = std::env::temp_dir().join(format!("gembala-omp-auto-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let cmd = dir.join("omp");
        std::fs::write(&cmd, "#!/bin/sh\nprintf '<%s>' \"$@\"\n").unwrap();
        std::fs::set_permissions(&cmd, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        // the wrapper starts the agent through `gembala jail --` (SEC-20); the jail's own work is the integration test's
        // job, this stub only passes the agent's arguments on
        let g = dir.join("gembala");
        std::fs::write(&g, "#!/bin/sh\n[ \"$1\" = jail ] && shift 2\nexec \"$@\"\n").unwrap();
        std::fs::set_permissions(&g, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        std::fs::write(dir.join("gembala.md.omp"), "hint").unwrap();
        let script = format!("{}omp --model x", zsh_agents(&dir, "/x/gembala"));
        let out = Command::new("zsh").args(["-f", "-c", &script]).env("PATH", format!("{}:/usr/bin:/bin", dir.display())).output().unwrap();
        let _ = std::fs::remove_dir_all(dir);
        let args = String::from_utf8_lossy(&out.stdout);
        assert!(out.status.success() && args.starts_with("<--approval-mode=yolo><--hook=") && args.ends_with("<--model><x>"), "{args}");
    }
}
