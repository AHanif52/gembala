//! FR-61, C-9: agent account = one agent config folder used through the official env (`CLAUDE_CONFIG_DIR`).
//! Gembala never touches login or tokens (the agent's Keychain); no path picks an account other than the human.

use serde_json::{Value, json};
use std::path::{Path, PathBuf};

use crate::config::io_err;
use crate::diag::Diag;

/// Items of the Utama folder a new account may link (not free input). `projects` = memory + history, optional.
pub const SHARE: &[&str] = &["CLAUDE.md", "settings.json", "skills", "commands", "agents", "plugins", "projects"];
pub const SHARE_DEFAULT: &[&str] = &["CLAUDE.md", "settings.json", "skills", "commands", "agents", "plugins"];
/// FR-61 (8): model and effort per account (official aliases, `claude --help`); empty = follow settings.json
pub const MODELS: &[&str] = &["fable", "opus", "sonnet", "haiku"];
pub const EFFORTS: &[&str] = &["low", "medium", "high", "xhigh", "max"];
const ENV: &str = "CLAUDE_CONFIG_DIR";

#[derive(Clone, Debug, PartialEq)]
pub struct Account {
    pub id: String,
    pub agent: String,
    pub name: String,
    /// as written in config (e.g. `~/.claude-kantor`)
    pub dir: String,
    pub share: Vec<String>,
    /// FR-61 (8): `--model`/`--effort` each time Claude for this account is launched from Gembala; empty = default
    pub model: String,
    pub effort: String,
    /// folders trusted in Utama are copied to this account (FR-61); on by default
    pub trust: bool,
}

fn home() -> PathBuf {
    std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| "/".into())
}

/// Folder Utama Claude Code.
pub fn main_dir() -> PathBuf {
    home().join(".claude")
}

/// SEC-15 exception 3: an account's `settings.json`, opened only for `statusLine.command` (FR-102) and `theme` (FR-34).
/// `dir` = that account's `CLAUDE_CONFIG_DIR`; none = Utama. Nothing is written.
pub fn claude_settings(dir: Option<&str>) -> Option<serde_json::Value> {
    let path = dir.map(expand).unwrap_or_else(main_dir).join("settings.json");
    // follows the account's link to Utama; a device or a giant file is not a settings file
    let meta = std::fs::metadata(&path).ok()?;
    if !meta.is_file() || meta.len() > 1024 * 1024 {
        return None;
    }
    serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()
}

/// FR-34: Claude Code draws in the pane's own light or dark, unless the user picked a theme that says more than that
/// (colour-blind, ANSI-only, custom): those stay theirs.
pub fn claude_follows_pane(dir: Option<&str>) -> bool {
    let theme = claude_settings(dir).and_then(|v| v["theme"].as_str().map(str::to_owned));
    matches!(theme.as_deref(), None | Some("auto" | "dark" | "light"))
}

/// `~/x` → `$HOME/x`; anything else as is.
pub fn expand(dir: &str) -> PathBuf {
    match dir.strip_prefix("~/") {
        Some(rest) => home().join(rest),
        None => PathBuf::from(dir),
    }
}

/// Valid account folder: under `$HOME` (no `..`, no escape through a symlink), not the Utama folder or home itself.
pub fn valid_dir(dir: &str) -> Result<PathBuf, Diag> {
    let p = expand(dir);
    if !p.is_absolute() || p.components().any(|c| matches!(c, std::path::Component::ParentDir)) {
        return Err("dir_bad_path".into());
    }
    let h = home();
    // the part that exists is resolved: a symlink pointing outside home is rejected
    let real = p.ancestors().find(|a| a.exists()).and_then(|a| a.canonicalize().ok().map(|r| r.join(p.strip_prefix(a).unwrap_or(Path::new("")))));
    let real = real.unwrap_or(p.clone());
    let home_real = h.canonicalize().unwrap_or(h.clone());
    if !real.starts_with(&home_real) || real == home_real {
        return Err("dir_not_home".into());
    }
    let main = main_dir().canonicalize().unwrap_or(main_dir());
    if real == main || real.starts_with(&main) {
        return Err("dir_is_main".into());
    }
    Ok(p)
}

fn valid_id(id: &str) -> bool {
    (1..=32).contains(&id.len()) && id.bytes().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-') && id != "utama"
}

/// `[[account]]` from config.toml; entries that fail are skipped with an error (FR-42).
pub fn from_config(tables: &[&dyn toml_edit::TableLike]) -> (Vec<Account>, Vec<Diag>) {
    let (mut out, mut errors): (Vec<Account>, Vec<Diag>) = (Vec::new(), Vec::new());
    for (i, t) in tables.iter().enumerate() {
        let at = |k: &str| format!("account[{i}].{k}");
        let s = |k: &str| t.get(k).and_then(|v| v.as_str()).map(str::to_string);
        let Some(id) = s("id").filter(|x| valid_id(x)) else {
            errors.push(Diag::new("account_id").at(at("id")).then("skip_account"));
            continue;
        };
        let agent = s("agent").unwrap_or_else(|| "claude".into());
        if agent != "claude" {
            errors.push(Diag::new("account_agent").at(at("agent")).then("skip_account"));
            continue;
        }
        let name = s("name").filter(|n| (1..=60).contains(&n.chars().count()) && !n.chars().any(char::is_control)).unwrap_or_else(|| id.clone());
        let Some(dir) = s("dir") else {
            errors.push(Diag::new("required").at(at("dir")).then("skip_account"));
            continue;
        };
        if let Err(e) = valid_dir(&dir) {
            errors.push(e.at(at("dir")).then("skip_account"));
            continue;
        }
        if out.iter().any(|a| a.agent == agent && (a.id == id || expand(&a.dir) == expand(&dir))) {
            errors.push(Diag::new("account_taken").at(at("id")).then("skip_account"));
            continue;
        }
        let share = match t.get("share").and_then(|v| v.as_array()) {
            None => SHARE_DEFAULT.iter().map(|x| x.to_string()).collect(),
            Some(a) => a.iter().filter_map(|v| v.as_str()).filter(|x| SHARE.contains(x)).map(String::from).collect(),
        };
        let pick = |k: &str, ok: &[&str], errors: &mut Vec<Diag>| match s(k) {
            Some(v) if ok.contains(&v.as_str()) => v,
            Some(_) => {
                errors.push(Diag::new("one_of").at(at(k)).arg("opts", ok.join(", ")).then("default"));
                String::new()
            }
            None => String::new(),
        };
        let model = pick("model", MODELS, &mut errors);
        let effort = pick("effort", EFFORTS, &mut errors);
        let trust = t.get("trust").and_then(|v| v.as_bool()).unwrap_or(true);
        out.push(Account { id, agent, name, dir, share, model, effort, trust });
    }
    (out, errors)
}

/// Env the agent launcher exports (`~/…` values expanded by the shell, section 6).
pub fn env(a: &Account) -> (String, String) {
    (ENV.into(), a.dir.clone())
}

/// FR-61 (8): the account's model/effort flags for the Claude command line
pub fn flags(a: &Account) -> Vec<String> {
    let mut out = vec![];
    for (flag, v) in [("--model", &a.model), ("--effort", &a.effort)] {
        if !v.is_empty() {
            out.extend([flag.to_string(), v.clone()]);
        }
    }
    out
}

pub fn conflicts(env: &[(String, String)]) -> bool {
    env.iter().any(|(k, _)| k == ENV)
}

/// FR-61, C-9: pane account = choice when opening the pane (`chosen`, from the UI incl. the workspace default) > profile
/// account > Utama. The account env is added to the profile; result is the account name for the label (empty = Utama).
pub fn apply(p: &mut crate::profile::Profile, chosen: Option<&str>, accounts: &[Account]) -> Result<String, &'static str> {
    let want = chosen.filter(|s| !s.is_empty()).map(String::from).unwrap_or_else(|| p.account.clone());
    if want.is_empty() || want == "utama" {
        return Ok(String::new());
    }
    let a = accounts.iter().find(|a| a.id == want && a.agent == p.agent).ok_or("no_such_account")?;
    if conflicts(&p.env) {
        return Err("account_env_conflict");
    }
    p.env.push(env(a));
    p.args.extend(flags(a));
    Ok(a.name.clone())
}

/// Create the account folder (0700) and link the `share` items from Utama. Items that already exist aren't overwritten;
/// they're returned as the skipped list.
pub fn create(a: &Account) -> Result<Vec<String>, Diag> {
    use std::os::unix::fs::PermissionsExt;
    let dir = valid_dir(&a.dir)?;
    std::fs::create_dir_all(&dir).map_err(|e| io_err("io_mkdir", e))?;
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).map_err(|e| io_err("io_chmod", e))?;
    let main = main_dir();
    let mut skipped = Vec::new();
    for item in a.share.iter().filter(|x| SHARE.contains(&x.as_str())) {
        let (src, dst) = (main.join(item), dir.join(item));
        if !src.exists() {
            continue;
        }
        if dst.symlink_metadata().is_ok() {
            skipped.push(item.clone());
            continue;
        }
        std::os::unix::fs::symlink(&src, &dst).map_err(|e| io_err("io_link", e).arg("item", item))?;
    }
    Ok(skipped)
}

/// FR-61 (8): one item becomes Follow Utama (`follow`) or Own. Own = the link is replaced by a copy of Utama's content
/// (`projects` starts empty: big); Follow Utama = the account's content is kept as `<item>.gembala-bak`, then linked.
pub fn set_share(a: &Account, item: &str, follow: bool) -> Result<(), Diag> {
    if !SHARE.contains(&item) {
        return Err(Diag::new("unknown_item").arg("item", item));
    }
    let dir = valid_dir(&a.dir)?;
    let (src, dst) = (main_dir().join(item), dir.join(item));
    let linked = dst.symlink_metadata().is_ok_and(|m| m.file_type().is_symlink());
    if follow {
        if linked {
            return Ok(());
        }
        if dst.symlink_metadata().is_ok() {
            let bak = (0..).map(|n| dir.join(if n == 0 { format!("{item}.gembala-bak") } else { format!("{item}.gembala-bak{n}") })).find(|p| p.symlink_metadata().is_err()).unwrap();
            std::fs::rename(&dst, &bak).map_err(|e| io_err("io_backup", e).arg("item", item))?;
        }
        return if src.exists() { std::os::unix::fs::symlink(&src, &dst).map_err(|e| io_err("io_link", e).arg("item", item)) } else { Ok(()) };
    }
    if !linked {
        return Ok(());
    }
    std::fs::remove_file(&dst).map_err(|e| io_err("io_unlink", e).arg("item", item))?;
    if item == "projects" {
        return std::fs::create_dir(&dst).map_err(|e| io_err("io_mkdir", e).arg("item", item));
    }
    if !src.exists() {
        return Ok(());
    }
    // `cp -Rp`: Utama's current content becomes the account's starting point; symlinks inside are copied as is
    let ok = std::process::Command::new("/bin/cp").arg("-Rp").arg(&src).arg(&dst).status().is_ok_and(|s| s.success());
    if ok { Ok(()) } else { Err(Diag::new("copy_failed").arg("item", item)) }
}

/// FR-61 (7): the account folder is removed too. `remove_dir_all` doesn't follow symlinks, so links to Utama are only dropped.
/// Only `.claude…` folders that aren't symlinks, so another folder the account happens to point at isn't deleted.
pub fn delete_dir(dir: &str) -> Result<(), Diag> {
    let p = valid_dir(dir)?;
    let Ok(meta) = p.symlink_metadata() else { return Ok(()) }; // folder is already gone
    let named = p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with(".claude"));
    if !named || !meta.is_dir() {
        return Err(Diag::new("not_account_dir").arg("dir", dir));
    }
    std::fs::remove_dir_all(&p).map_err(|e| io_err("io_rmdir", e))
}

/// Account state for the list: used (`.claude.json` exists) and the email from `oauthAccount.emailAddress` only.
/// Other fields are dropped; file > 5 MB or broken = no email. Tokens aren't in this file (Keychain).
pub fn status(config_json: &Path) -> Value {
    let used = config_json.exists();
    let email = std::fs::metadata(config_json)
        .ok()
        .filter(|m| m.len() <= 5 << 20)
        .and_then(|_| std::fs::read_to_string(config_json).ok())
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .and_then(|v| v["oauthAccount"]["emailAddress"].as_str().map(|e| e.chars().filter(|c| !c.is_control()).take(120).collect::<String>()));
    json!({"used": used, "email": email})
}

/// Account `.claude.json`: Utama in home, other accounts inside their folder (verified 2 Nov 2026, Claude Code 2.1.309).
pub fn config_json(a: Option<&Account>) -> PathBuf {
    match a {
        None => home().join(".claude.json"),
        Some(a) => expand(&a.dir).join(".claude.json"),
    }
}

/// FR-61: folders trusted in Utama are trusted in account `dir` too. One way and add-only:
/// Utama's `.claude.json` is only read; the only thing written to the account is `projects.<folder>.hasTrustDialogAccepted`.
/// Accounts never used yet (no file) are skipped. Result = number of folders added.
pub fn sync_trust(dir: &str) -> usize {
    let Ok(dir) = valid_dir(dir) else { return 0 };
    let read = |p: &Path| -> Option<Value> {
        std::fs::metadata(p).ok().filter(|m| m.len() <= 32 << 20)?;
        serde_json::from_str(&std::fs::read_to_string(p).ok()?).ok()
    };
    let (Some(main), target_path) = (read(&config_json(None)), dir.join(".claude.json")) else { return 0 };
    let Some(mut target) = read(&target_path) else { return 0 };
    let n = merge_trust(&main, &mut target);
    if n == 0 {
        return 0;
    }
    // copy before writing (one, overwritten each sync) so the account file can be restored
    let _ = std::fs::copy(&target_path, dir.join(".claude.json.gembala-bak"));
    if crate::config::write_atomic(&target_path, target.to_string().as_bytes()).is_err() {
        return 0;
    }
    n
}

fn merge_trust(main: &Value, target: &mut Value) -> usize {
    let Some(projects) = main["projects"].as_object() else { return 0 };
    if !target.is_object() || !(target["projects"].is_object() || target["projects"].is_null()) {
        return 0;
    }
    let mut n = 0;
    for (folder, p) in projects.iter().filter(|(_, p)| p["hasTrustDialogAccepted"] == true) {
        let t = &mut target["projects"][folder.as_str()];
        if t["hasTrustDialogAccepted"] != true && (t.is_object() || t.is_null()) && p.is_object() {
            t["hasTrustDialogAccepted"] = json!(true);
            n += 1;
        }
    }
    n
}

pub fn to_json(a: &Account) -> Value {
    json!({"id": a.id, "agent": a.agent, "name": a.name, "dir": a.dir, "share": a.share, "model": a.model, "effort": a.effort, "trust": a.trust})
}

/// Name → id: lowercase, anything other than a-z0-9 becomes `-`.
pub fn slug(name: &str) -> String {
    let s: String = name.to_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
    s.split('-').filter(|x| !x.is_empty()).collect::<Vec<_>>().join("-").chars().take(32).collect()
}

const MAX_SESSIONS: usize = 2000;

/// FR-61: account owning a Claude session (account id, "" = Utama), recorded in `file` (`sessions.json`, id → account + time).
/// `new` = new session (SessionStart startup/clear): `cur` becomes the owner. Otherwise what's recorded, then a guess from
/// block history, then `cur`; the result gets recorded. Session history linked between accounts (FR-61 (2)) lets
/// `claude -r` in one account pick another account's session.
pub fn session_owner(file: &Path, id: &str, cur: &str, new: bool) -> String {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _g = LOCK.lock().unwrap();
    let mut map: serde_json::Map<String, Value> = std::fs::read(file).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    if !new && let Some(a) = map.get(id).and_then(|v| v["a"].as_str()) {
        return a.to_string();
    }
    let owner = if new { cur.to_string() } else { crate::history::resume_account(id).unwrap_or_else(|| cur.to_string()) };
    map.insert(id.into(), json!({"a": owner, "t": crate::history::now()}));
    // ponytail: full sort each time the cap is passed; enough for 2,000 entries
    if map.len() > MAX_SESSIONS {
        let mut by_t: Vec<(u64, String)> = map.iter().map(|(k, v)| (v["t"].as_u64().unwrap_or_default(), k.clone())).collect();
        by_t.sort();
        for (_, k) in by_t.iter().take(map.len() - MAX_SESSIONS) {
            map.remove(k);
        }
    }
    let _ = crate::config::write_atomic(file, Value::Object(map).to_string().as_bytes());
    owner
}

#[cfg(test)]
mod tests {
    #[test]
    fn claude_follows_the_pane_unless_the_theme_says_more() {
        let dir = std::env::temp_dir().join(format!("gembala-tema-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let d = dir.to_str().unwrap();
        assert!(super::claude_follows_pane(Some(d)), "no settings file");
        for (theme, follows) in [("dark", true), ("light", true), ("auto", true), ("light-daltonized", false), ("dark-ansi", false), ("custom:mine", false)] {
            std::fs::write(dir.join("settings.json"), format!(r#"{{"theme": "{theme}", "env": {{"X": "y"}}}}"#)).unwrap();
            assert_eq!(super::claude_follows_pane(Some(d)), follows, "{theme}");
        }
        std::fs::write(dir.join("settings.json"), "{}").unwrap();
        assert!(super::claude_follows_pane(Some(d)), "no theme chosen");
        let _ = std::fs::remove_dir_all(&dir);
    }

    use super::*;

    fn parse(toml: &str) -> (Vec<Account>, Vec<String>) {
        let doc: toml_edit::DocumentMut = toml.parse().unwrap();
        let arr = doc.get("account").and_then(|v| v.as_array_of_tables()).unwrap();
        let tables: Vec<&dyn toml_edit::TableLike> = arr.iter().map(|t| t as &dyn toml_edit::TableLike).collect();
        let (a, e) = from_config(&tables);
        (a, e.iter().map(ToString::to_string).collect())
    }

    #[test]
    fn validasi_akun() {
        let (a, e) = parse(
            "[[account]]\nid = \"kantor\"\nname = \"Kantor\"\ndir = \"~/.claude-kantor-uji\"\n\
             [[account]]\nid = \"utama\"\ndir = \"~/.claude-x\"\n\
             [[account]]\nid = \"luar\"\ndir = \"/tmp/akun\"\n\
             [[account]]\nid = \"naik\"\ndir = \"~/../etc\"\n\
             [[account]]\nid = \"inti\"\ndir = \"~/.claude\"\n\
             [[account]]\nid = \"kantor\"\ndir = \"~/.claude-lain\"\n\
             [[account]]\nid = \"kembar\"\ndir = \"~/.claude-kantor-uji\"\n",
        );
        assert_eq!(a.len(), 1, "{a:?} {e:?}");
        assert_eq!(a[0].share, SHARE_DEFAULT.iter().map(|s| s.to_string()).collect::<Vec<_>>());
        assert_eq!(e.len(), 6, "{e:?}");
        assert!(e.iter().any(|x| x.contains("account_id")) && e.iter().any(|x| x.contains("dir_not_home")));
    }

    #[test]
    fn urutan_akun_dan_env() {
        let claude = || crate::profile::builtin().into_iter().find(|p| p.id == "claude").unwrap();
        let acc = |id: &str, name: &str| Account { id: id.into(), agent: "claude".into(), name: name.into(), dir: format!("~/.claude-{id}"), share: vec![], model: String::new(), effort: String::new(), trust: true };
        let all = [acc("kantor", "Kantor"), acc("klien", "Klien")];
        // no choice, no profile account = Utama
        let mut p = claude();
        assert_eq!(apply(&mut p, None, &all), Ok(String::new()));
        assert!(!conflicts(&p.env));
        // the profile account is used when none is picked while opening the pane
        let mut p = crate::profile::Profile { account: "klien".into(), ..claude() };
        assert_eq!(apply(&mut p, Some(""), &all), Ok("Klien".into()));
        assert!(crate::profile::launch(&p, None, None, false).unwrap().contains("export CLAUDE_CONFIG_DIR=\"$HOME\"/'.claude-klien'"));
        // the choice when opening the pane wins over the profile account; "utama" = no env
        let mut p = crate::profile::Profile { account: "klien".into(), ..claude() };
        assert_eq!(apply(&mut p, Some("kantor"), &all), Ok("Kantor".into()));
        let mut p = crate::profile::Profile { account: "klien".into(), ..claude() };
        assert_eq!(apply(&mut p, Some("utama"), &all), Ok(String::new()));
        assert!(!conflicts(&p.env));
        // unknown account, or another agent, is rejected; duplicate env is rejected
        assert_eq!(apply(&mut claude(), Some("hilang"), &all), Err("no_such_account"));
        let mut codex = crate::profile::builtin().into_iter().find(|p| p.id == "codex").unwrap();
        assert_eq!(apply(&mut codex, Some("kantor"), &all), Err("no_such_account"));
        let mut p = crate::profile::Profile { env: vec![(ENV.into(), "~/.x".into())], ..claude() };
        assert_eq!(apply(&mut p, Some("kantor"), &all), Err("account_env_conflict"));
    }

    #[test]
    fn hapus_folder_akun_tautan_utama_aman() {
        let pid = std::process::id();
        let target = std::env::temp_dir().join(format!("gembala-utama-{pid}"));
        std::fs::create_dir_all(&target).unwrap();
        std::fs::write(target.join("CLAUDE.md"), "x").unwrap();
        let dir = format!("~/.claude-gembala-uji-{pid}");
        let p = expand(&dir);
        std::fs::create_dir_all(p.join("sessions")).unwrap();
        std::os::unix::fs::symlink(&target, p.join("skills")).unwrap();
        assert_eq!(delete_dir(&dir), Ok(()));
        assert!(!p.exists() && target.join("CLAUDE.md").exists(), "tautan dilepas, isi Utama tetap");
        assert_eq!(delete_dir(&dir), Ok(()), "sudah tidak ada = beres");
        // a folder that isn't .claude… or is a symlink is rejected
        let other = format!("~/gembala-uji-{pid}");
        std::fs::create_dir_all(expand(&other)).unwrap();
        assert!(delete_dir(&other).is_err() && expand(&other).exists());
        std::fs::remove_dir(expand(&other)).unwrap();
        std::os::unix::fs::symlink(&target, &p).unwrap();
        assert!(delete_dir(&dir).is_err() && target.exists());
        std::fs::remove_file(&p).unwrap();
        std::fs::remove_dir_all(&target).unwrap();
    }

    #[test]
    fn status_hanya_email() {
        let d = std::env::temp_dir().join(format!("gembala-akun-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let f = d.join(".claude.json");
        assert_eq!(status(&f), json!({"used": false, "email": null}));
        std::fs::write(&f, r#"{"oauthAccount":{"emailAddress":"a@b.c","accountUuid":"rahasia"},"mcpServers":{"x":{"headers":{"Authorization":"Bearer t"}}}}"#).unwrap();
        let s = status(&f);
        assert_eq!(s, json!({"used": true, "email": "a@b.c"}));
        assert!(!s.to_string().contains("rahasia") && !s.to_string().contains("Bearer"));
        std::fs::write(&f, "{rusak").unwrap();
        assert_eq!(status(&f), json!({"used": true, "email": null}));
        let _ = std::fs::remove_dir_all(&d);
        assert_eq!(slug("Kantor Javan!"), "kantor-javan");
    }

    #[test]
    fn trust_utama_ditambahkan_satu_arah() {
        let main = json!({"oauthAccount": {"emailAddress": "a@b"}, "projects": {
            "/r/a": {"hasTrustDialogAccepted": true, "allowedTools": ["x"]},
            "/r/b": {"hasTrustDialogAccepted": false},
            "/r/c": {"hasTrustDialogAccepted": true}}});
        let mut t = json!({"oauthAccount": {"emailAddress": "k@b"}, "projects": {
            "/r/c": {"hasTrustDialogAccepted": false, "history": [1]},
            "/r/k": {"hasTrustDialogAccepted": true}}});
        assert_eq!(merge_trust(&main, &mut t), 2);
        // only the trust flag is copied; the account's other content and login stay untouched
        assert_eq!(t["projects"]["/r/a"], json!({"hasTrustDialogAccepted": true}));
        assert_eq!(t["projects"]["/r/c"], json!({"hasTrustDialogAccepted": true, "history": [1]}));
        assert_eq!(t["projects"]["/r/b"], Value::Null);
        assert_eq!(t["projects"]["/r/k"]["hasTrustDialogAccepted"], true);
        assert_eq!(t["oauthAccount"]["emailAddress"], "k@b");
        assert_eq!(merge_trust(&main, &mut t), 0, "sinkron kedua tidak menulis apa-apa");
        // a new account without `projects` still gets filled; a foreign format is skipped
        let mut fresh = json!({"numStartups": 1});
        assert_eq!(merge_trust(&main, &mut fresh), 2);
        assert_eq!(merge_trust(&main, &mut json!([])), 0);
    }

    #[test]
    fn pemilik_sesi_dicatat_saat_mulai() {
        use std::os::unix::fs::DirBuilderExt;
        let d = std::env::temp_dir().join(format!("gembala-uji-sesi-{}", std::process::id()));
        std::fs::DirBuilder::new().mode(0o700).create(&d).unwrap();
        let f = d.join("sessions.json");
        let id = "9b7c267f-d248-4521-aa3c-fe3293169e49";
        // started in Utama, continued in Kantor: owner stays Utama
        assert_eq!(session_owner(&f, id, "", true), "");
        assert_eq!(session_owner(&f, id, "kantor", false), "");
        // /clear in Kantor = new session owned by Kantor
        assert_eq!(session_owner(&f, id, "kantor", true), "kantor");
        assert_eq!(session_owner(&f, id, "", false), "kantor");
        // broken file = start empty, no panic
        std::fs::write(&f, b"{rusak").unwrap();
        assert_eq!(session_owner(&f, id, "kantor", true), "kantor");
        std::fs::remove_dir_all(&d).unwrap();
    }
}
