// The UI is only a daemon client (BRD R-5): never open a PTY here.
mod hostbin;
mod daemon;
mod i18n;
#[path = "../../../core/src/md_ext.rs"]
mod md_ext;

use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use tauri::{Emitter, Manager};

const LOCAL: &str = "local";

struct Daemon(Mutex<HashMap<String, Arc<daemon::Client>>>);

/// FR-114: a host pane's id in the webview = slot × SLOT + its id on the host, so the UI keeps one numeric pane id
/// space. The slot is the UI's (saved with the host in layout.json); a local daemon run never reaches SLOT panes.
const SLOT: u64 = 1_000_000;
struct Slots(Mutex<HashMap<u64, String>>);

/// The webview may only call pane methods; other human actions are added per feature.
const ALLOWED: &[&str] =
    &["pane.list", "pane.create", "pane.write", "pane.resize", "pane.attach", "pane.close", "pane.info", "pane.infos","pane.kill", "daemon.stop", "config.get", "config.set", "agents.detect", "codex.hooks", "daemon.info", "layout.load", "layout.save", "daemon.reset", "git.status", "git.diff", "md.read", "md.write", "dir.list", "pane.rename", "pane.agent_output", "pane.peek", "ui.show", "ui.adopt", "ui.close", "ui.focus", "notes.add", "notes.list", "notes.seen", "status.log", "notify.mute", "chat.rows", "chat.send", "profile.save", "profile.reset", "keys.set",
      "account.list", "account.create", "account.remove", "account.update", "git.worktree_add", "git.worktree_remove", "git.turns", "git.turn_diff", "git.turn_preview", "git.turn_restore", "git.file_preview", "git.file_restore", "git.file_commit", "ctx.compose", "msg.list", "task.list", "task.done", "msg.approve", "msg.reject", "msg.send_now", "msg.cancel", "msg.edit", "msg.resend", "msg.discard", "open.approve", "open.reject", "close.approve", "close.reject", "report.discard", "report.env", "update.status", "update.check", "msg.pause", "msg.mute", "msg.send", "pane.policy", "pane.handoff", "pane.readable", "pane.workspace",
      "addon.plugin", "addon.mcp.get", "addon.mcp.set", "addon.status", "lan.check",
      "recipe.list", "recipe.get", "recipe.approve", "recipe.delete", "recipe.duplicate", "recipe.draft_new", "recipe.draft_get", "recipe.draft_apply", "config.draft_new", "config.draft_get", "config.draft_apply", "agent_file.brief", "recipe.validate", "recipe.library", "recipe.render", "recipe.save", "recipe.step_draft_new", "recipe.step_draft_get",
      "harness.preflight", "harness.start", "harness.restart", "harness.artifact", "harness.state", "harness.runs", "harness.stop", "harness.gate", "harness.takeover", "harness.release", "harness.close_panes",
      "telegram.status", "user.here", "telegram.pair", "telegram.unpair",
      "tailscale.check", "tailscale.open", "mobile.status", "mobile.on", "mobile.write", "mobile.invite", "mobile.cancel", "mobile.approve", "mobile.remove",
      "usage.list", "pane.limit_retry", "pane.limit_move", "msg.enter_now", "pane.limit_at_reset", "models.list", "pane.dialogs", "pane.answer",
      // PLAN-CC-PANE: structured Command Code pane (UI channel only; the daemon guards kind and access itself)
      "cc.create", "cc.run", "cc.attach", "cc.detach", "cc.cancel", "cc.answer", "cc.sessions", "cc.resume", "cc.access", "cc.stale",
      // FR-114 / SEC-44: remote host pairing management
      "pair.list", "pair.approve", "pair.reject", "pair.remove",
      // FR-125: a host's sleeping panes, its systemd unit and what it has left
      "host.panes", "host.wake", "host.forget", "host.sleep", "host.idle", "host.autostart", "host.stats",
      // FR-127 / SEC-46: opening panes from a terminal on the host
      "console.status", "console.enable", "console.disable", "console.kick"];

/// Pane shortcuts (FR-37, 38, 39, 50), Warp-style defaults. Id = action the webview runs; labels in i18n.rs.
const PANE_KEYS: &[(&str, &str)] = &[
    ("pane.split.right", "Cmd+D"),
    ("pane.split.down", "Cmd+Shift+D"),
    ("pane.focus.left", "Cmd+Alt+Left"),
    ("pane.focus.right", "Cmd+Alt+Right"),
    ("pane.focus.up", "Cmd+Alt+Up"),
    ("pane.focus.down", "Cmd+Alt+Down"),
    ("pane.resize.left", "Ctrl+Cmd+Left"),
    ("pane.resize.right", "Ctrl+Cmd+Right"),
    ("pane.resize.up", "Ctrl+Cmd+Up"),
    ("pane.resize.down", "Ctrl+Cmd+Down"),
    ("pane.swap.left", "Cmd+Shift+Alt+Left"),
    ("pane.swap.right", "Cmd+Shift+Alt+Right"),
    ("pane.swap.up", "Cmd+Shift+Alt+Up"),
    ("pane.swap.down", "Cmd+Shift+Alt+Down"),
    ("pane.zoom.toggle", "Cmd+Shift+Enter"),
    ("pane.move.newtab", ""),
    ("pane.input.rich", "Cmd+G"),
    ("pane.diff.toggle", "Cmd+Shift+="), // = Warp's default Cmd+Shift++ (same key)
    ("md.raw.toggle", "Cmd+Shift+M"),
    ("pane.proc.kill", "Cmd+."),
    ("pane.proc.close", "Cmd+W"),
];

/// Menu "Tab" (FR-52, FR-39 default Warp).
const TAB_KEYS: &[(&str, &str)] = &[
    ("tab.new", "Cmd+T"),
    ("task.new", "Cmd+N"), // FR-73, FR-99 P1: "+ Suruh agent"
    ("tab.prev", "Cmd+Shift+["),
    ("tab.next", "Cmd+Shift+]"),
    // FR-101: Cmd+Alt+Up/Down already focus split panes; use free letter keys for helpers.
    ("tab.helper.owner", "Cmd+Alt+H"),
    ("tab.helper.next", "Cmd+Alt+J"),
    ("tab.helper.prev", "Cmd+Alt+K"),
    ("tab.helper.compare", "Cmd+Alt+\\"),
    ("tab.goto.1", "Cmd+1"),
    ("tab.goto.2", "Cmd+2"),
    ("tab.goto.3", "Cmd+3"),
    ("tab.goto.4", "Cmd+4"),
    ("tab.goto.5", "Cmd+5"),
    ("tab.goto.6", "Cmd+6"),
    ("tab.goto.7", "Cmd+7"),
    ("tab.goto.8", "Cmd+8"),
    ("tab.goto.9", "Cmd+9"),
    ("tab.sidebar", "Cmd+B"),
    ("tab.search", "Cmd+P"),
    ("pane.attention.next", "Cmd+Shift+U"), // FR-65
];

/// "Messages" menu (Phase 2: FR-10 to 12, SEC-10). ⌘K and ⌘. are already taken by Phase 1 (TECH, Phase 2 decision).
const MSG_KEYS: &[(&str, &str)] = &[
    ("msg.compose", "Cmd+Shift+K"),
    ("msg.drawer", "Cmd+J"),
    ("msg.tasks", "Cmd+Shift+J"), // FR-92; Cmd+Alt+J and Cmd+Alt+Shift+J are the helper and swap keys
    ("msg.stop", "Cmd+Shift+."),
];

/// Menu "View" (FR-34, FR-36).
const VIEW_KEYS: &[(&str, &str)] = &[
    ("term.find", "Cmd+F"),
    ("term.clear", "Cmd+K"),
    ("term.block.prev", "Cmd+Up"),
    ("term.block.next", "Cmd+Down"),
    ("term.zoom.in", "Cmd+="),
    ("term.zoom.out", "Cmd+-"),
    ("term.zoom.reset", "Cmd+0"),
    ("term.zoom.pane_in", "Alt+Cmd+="),
    ("term.zoom.pane_out", "Alt+Cmd+-"),
    ("term.zoom.pane_reset", "Alt+Cmd+0"),
];

/// FR-98: Linux/Windows defaults that differ because `Cmd` becomes `Ctrl+Shift` and two combos would land on the same
/// keys (Shift and the extra Ctrl are absorbed). Written in the macOS form, mapped by `platform_key`.
const ALT_KEYS: &[(&str, &str)] = &[
    ("pane.split.down", "Cmd+Alt+Shift+D"),   // Cmd+Shift+D would equal split.right
    // arrows: focus = app key + arrow, resize = + Alt (the mac extra Ctrl would be absorbed), block jumps move to Page Up/Down
    ("pane.focus.left", "Cmd+Left"),
    ("pane.focus.right", "Cmd+Right"),
    ("pane.focus.up", "Cmd+Up"),
    ("pane.focus.down", "Cmd+Down"),
    ("pane.resize.left", "Cmd+Alt+Left"),
    ("pane.resize.right", "Cmd+Alt+Right"),
    ("pane.resize.up", "Cmd+Alt+Up"),
    ("pane.resize.down", "Cmd+Alt+Down"),
    ("term.block.prev", "Cmd+PageUp"),
    ("term.block.next", "Cmd+PageDown"),
    // swap panes would equal focus (Alt+arrow): vim letters + Alt
    ("pane.swap.left", "Cmd+Alt+Shift+H"),
    ("pane.swap.right", "Cmd+Alt+Shift+L"),
    ("pane.swap.up", "Cmd+Alt+Shift+K"),
    ("pane.swap.down", "Cmd+Alt+Shift+J"),
    // FR-101 helpers move off H/J/K (taken by swap): owner / next / prev / compare
    ("tab.helper.owner", "Cmd+Alt+O"),
    ("tab.helper.next", "Cmd+Alt+N"),
    ("tab.helper.prev", "Cmd+Alt+B"),
    ("tab.helper.compare", "Cmd+Alt+C"),
    ("term.clear", "Cmd+L"),                   // Cmd+K would equal msg.compose
    ("msg.stop", "Cmd+Alt+Shift+."),           // Cmd+Shift+. would equal pane.proc.kill
    ("msg.tasks", "Cmd+Alt+Y"),                // Cmd+Shift+J would equal msg.drawer (Cmd+J)
    ("pane.diff.toggle", "Cmd+Alt+Shift+V"),   // Cmd+Shift+= would equal term.zoom.in (the same key on a US layout)
    ("md.raw.toggle", "Cmd+Shift+M"),
];

/// FR-98: the app key is `Cmd` (⌘) on macOS; on Linux/Windows it's `Ctrl+Shift`, because a plain Ctrl belongs to the
/// terminal (FR-39). One mapping for the menu, the labels, and `[keys]` overrides.
fn platform_key(canonical: &str) -> String {
    if cfg!(target_os = "macos") || canonical.is_empty() {
        return canonical.to_string();
    }
    let parts: Vec<&str> = canonical.split('+').collect();
    let Some((key, mods)) = parts.split_last() else { return canonical.to_string() };
    let mut out = vec!["Ctrl"];
    if mods.contains(&"Alt") {
        out.push("Alt");
    }
    out.push("Shift");
    out.push(key);
    out.join("+")
}

/// Default combo of an action for this system (`ALT_KEYS` only applies where the app key isn't `Cmd`).
fn default_key(id: &str, mac: &'static str) -> &'static str {
    if cfg!(target_os = "macos") {
        return mac;
    }
    ALT_KEYS.iter().find(|(a, _)| *a == id).map_or(mac, |(_, k)| *k)
}

/// Text shown for the app modifier in `[keys]` errors.
fn app_mod() -> &'static str {
    if cfg!(target_os = "macos") { "cmd" } else { "ctrl+shift" }
}

/// SEC-14: only http/https/mailto, no spaces or control characters; opened through the opener plugin, not a shell.
fn url_ok(url: &str) -> bool {
    (url.starts_with("https://") || url.starts_with("http://") || url.starts_with("mailto:")) && !url.chars().any(|c| c.is_whitespace() || c.is_control())
}

#[tauri::command]
fn open_url(app: tauri::AppHandle, url: String) -> Result<(), String> {
    use tauri_plugin_opener::OpenerExt;
    if !url_ok(&url) {
        return Err("url_not_http".into());
    }
    app.opener().open_url(url, None::<&str>).map_err(|e| e.to_string())
}

#[tauri::command]
fn md_file_action(app: tauri::AppHandle, action: String, path: String) -> Result<(), String> {
    use tauri_plugin_opener::OpenerExt;
    let file = std::path::Path::new(&path).canonicalize().map_err(|e| e.to_string())?;
    if md_ext::kind(&file).is_none() || !file.is_file() {
        return Err("not_supported".into());
    }
    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"))
        .and_then(|p| std::path::PathBuf::from(p).canonicalize().ok()).ok_or("outside_home")?;
    if !file.starts_with(home) { return Err("outside_home".into()); }
    match action.as_str() {
        "reveal" => app.opener().reveal_item_in_dir(&file).map_err(|e| e.to_string()),
        "text" => {
            #[cfg(target_os = "macos")]
            {
            let status = std::process::Command::new("open").args(["-t"]).arg(file).status().map_err(|e| e.to_string())?;
            if status.success() { Ok(()) } else { Err("open_failed".into()) }
            }
            #[cfg(not(target_os = "macos"))]
            { app.opener().open_path(file.to_string_lossy().into_owned(), None::<&str>).map_err(|e| e.to_string()) }
        }
        _ => Err("bad_action".into()),
    }
}

/// FR-100: the user's own Gembala window to the clipboard for a GitHub issue (pressed by the user in the report dialog, never by
/// an agent: the window shows panes an agent may not read, SEC-21). Nothing is saved; the user sees it when pasting into GitHub.
/// macOS asks for Screen Recording the first time.
#[cfg(target_os = "macos")]
#[tauri::command]
fn shot_window(window: tauri::WebviewWindow) -> Result<(), String> {
    let s = window.scale_factor().map_err(|e| e.to_string())?;
    let p = window.outer_position().map_err(|e| e.to_string())?.to_logical::<f64>(s);
    let z = window.outer_size().map_err(|e| e.to_string())?.to_logical::<f64>(s);
    let region = format!("{},{},{},{}", p.x.round(), p.y.round(), z.width.round(), z.height.round());
    let ok = std::process::Command::new("/usr/sbin/screencapture").args(["-c", "-x", "-R", &region]).status().map_err(|e| e.to_string())?.success();
    if ok { Ok(()) } else { Err("screencapture".into()) }
}

/// FR-100 on other systems: no window crop that behaves the same on X11 and Wayland yet; the dialog shows the message
/// instead of a broken screenshot.
#[cfg(not(target_os = "macos"))]
#[tauri::command]
fn shot_window() -> Result<(), String> {
    Err("screenshot_unsupported".into())
}

/// Folders next to config.toml that may be opened in Finder (Settings > Security > audit log).
/// `sub` is a folder name from this list, not a path, so the webview can't ask for another folder.
const REVEAL: &[&str] = &["", "audit", "hooks", "history", "recipes"];

/// Target of the "Open" button: a folder next to config.toml, only for names in REVEAL.
fn reveal_target(config: &str, sub: &str) -> Result<std::path::PathBuf, String> {
    if !REVEAL.contains(&sub) {
        return Err("dir_not_allowed".into());
    }
    Ok(std::path::Path::new(config).with_file_name(sub))
}

#[tauri::command]
fn reveal_dir(app: tauri::AppHandle, config: String, sub: String) -> Result<(), String> {
    use tauri_plugin_opener::OpenerExt;
    let dir = reveal_target(&config, &sub)?;
    app.opener().reveal_item_in_dir(&dir).map_err(|e| e.to_string())
}

fn tag_host(mut v: Value, host: &str) -> Value {
    if let Some(m) = v.as_object_mut() {
        m.insert("host".into(), Value::String(host.into()));
    }
    v
}

/// Rewrite pane ids in a host's reply or event (`enc`) or in a request to it (`!enc`).
/// ponytail: pane ids are found by key (pane, from_pane, to_pane); messaging between hosts comes later.
fn map_panes(v: &mut Value, slot: u64, enc: bool) {
    match v {
        Value::Object(m) => {
            for (k, x) in m.iter_mut() {
                match (k.as_str(), x.as_u64()) {
                    ("pane" | "from_pane" | "to_pane", Some(n)) => *x = json!(map_pane(n, slot, enc)),
                    _ => map_panes(x, slot, enc),
                }
            }
        }
        Value::Array(a) => a.iter_mut().for_each(|x| map_panes(x, slot, enc)),
        _ => {}
    }
}

fn map_pane(n: u64, slot: u64, enc: bool) -> u64 {
    match (enc, n) {
        (_, 0) => 0, // "no pane"
        (true, n) => slot * SLOT + n,
        (false, n) => n % SLOT,
    }
}

fn get_host(clients: &HashMap<String, Arc<daemon::Client>>, host: &str) -> Result<Arc<daemon::Client>, String> {
    clients
        .get(host)
        .filter(|c| c.alive.load(std::sync::atomic::Ordering::Relaxed))
        .cloned()
        .ok_or_else(|| "host_not_connected".into())
}

#[tauri::command]
async fn daemon_call(app: tauri::AppHandle, method: String, params: Value, host: Option<String>) -> Result<Value, String> {
    if !ALLOWED.contains(&method.as_str()) {
        return Err("method_not_allowed".into());
    }
    tauri::async_runtime::spawn_blocking(move || {
        // FR-114: a host pane's id picks its host; otherwise `host`, default this Mac
        let slots = app.state::<Slots>();
        let (host, slot) = {
            let slots = slots.0.lock().unwrap();
            match params["pane"].as_u64().filter(|n| *n >= SLOT) {
                Some(n) => (slots.get(&(n / SLOT)).cloned().ok_or("host_not_connected")?, n / SLOT),
                None => match host.filter(|h| !h.is_empty() && h != LOCAL) {
                    Some(h) => {
                        let slot = slots.iter().find(|(_, v)| **v == h).map(|(k, _)| *k).ok_or("host_not_connected")?;
                        (h, slot)
                    }
                    None => (LOCAL.to_string(), 0),
                },
            }
        };
        let st = app.state::<Daemon>();
        let mut params = params;
        if slot != 0 {
            map_panes(&mut params, slot, false);
        }
        let c = if host == LOCAL {
            let app2 = app.clone();
            let mut map = st.0.lock().unwrap();
            match get_host(&map, LOCAL) {
                Ok(c) => c,
                // not connected yet, or the daemon died: connect/launch again (criterion 17)
                Err(_) => {
                    let emit: daemon::OnEvent = Arc::new(move |v| {
                        if v["event"] == "config.changed" {
                            apply_keys(&app2, &v["params"]["values"]);
                        }
                        let _ = app2.emit("daemon", tag_host(v, LOCAL));
                    });
                    let c = Arc::new(daemon::connect(emit).map_err(|e| e.to_string())?);
                    map.insert(LOCAL.into(), c.clone());
                    c
                }
            }
        } else {
            get_host(&st.0.lock().unwrap(), &host)?
        };
        let mut r = c.call(&method, params)?;
        if slot != 0 {
            match r.as_array_mut() {
                // pane.list: bare ids
                Some(ids) if method == "pane.list" => ids.iter_mut().for_each(|x| *x = json!(map_pane(x.as_u64().unwrap_or(0), slot, true))),
                _ => map_panes(&mut r, slot, true),
            }
        }
        if host == LOCAL && method == "config.get" {
            apply_keys(&app, &r["values"]);
        }
        Ok(r)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// FR-114: probe SSH reachability, remote `gembala` path/version, linger, and OS.
#[tauri::command]
async fn host_check(name: String) -> Result<Value, String> {
    tauri::async_runtime::spawn_blocking(move || daemon::check_host(&name).map_err(|e| e.to_string()))
        .await
        .map_err(|e| e.to_string())?
}

/// FR-114 (pen 87)
#[tauri::command]
fn host_names() -> Vec<serde_json::Value> {
    daemon::ssh_hosts()
}

/// FR-114 (TECH 62.7): the user clicked "Pasang" or "Update" for this host. Never called on a reconnect.
#[tauri::command]
async fn host_install(name: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || hostbin::install(&name).map_err(|e| e.to_string())).await.map_err(|e| e.to_string())?
}

/// FR-114 / SEC-44: if connected, remove this Mac's pair id from the host (ignoring errors), then forget both Keychain items.
#[tauri::command]
async fn host_forget(app: tauri::AppHandle, name: String) -> Result<(), String> {
    if !daemon::host_name_ok(&name) {
        return Err("invalid_host".into());
    }
    tauri::async_runtime::spawn_blocking(move || {
        let client = get_host(&app.state::<Daemon>().0.lock().unwrap(), &name).ok();
        if let (Some(c), Some(id)) = (client, daemon::existing_pair_id(&name)) {
            let _ = c.call("pair.remove", json!({"id": id}));
        }
        daemon::forget_host(&name).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

/// FR-114 / SEC-44: pair this Mac with a remote SSH host (`gembala pair`).
#[tauri::command]
async fn host_pair(name: String, bin: Option<String>) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || daemon::pair_host(&name, bin.as_deref()).map_err(|e| e.to_string()))
        .await
        .map_err(|e| e.to_string())?
}

/// FR-114 / SEC-44: open an SSH bridge client to `name` and register it in the daemon map.
#[tauri::command]
async fn host_connect(app: tauri::AppHandle, name: String, slot: u64, interactive: Option<bool>, bin: Option<String>) -> Result<Value, String> {
    if !daemon::host_name_ok(&name) {
        return Err("invalid_host".into());
    }
    if slot == 0 || slot >= SLOT {
        return Err("invalid_slot".into());
    }
    let interactive = interactive.unwrap_or(false);
    tauri::async_runtime::spawn_blocking(move || {
        let app2 = app.clone();
        let host_ev = name.clone();
        let emit: daemon::OnEvent = Arc::new(move |mut v| {
            map_panes(&mut v, slot, true);
            let _ = app2.emit("daemon", tag_host(v, &host_ev));
        });
        let c = Arc::new(daemon::connect_host(&name, emit, interactive, bin.as_deref()).map_err(|e| e.to_string())?);
        let pairs_fp = c.pairs_fp.clone();
        let stderr = c.stderr.lock().unwrap().trim().to_string();
        {
            let st = app.state::<Slots>();
            let mut slots = st.0.lock().unwrap();
            slots.retain(|_, v| *v != name);
            slots.insert(slot, name.clone());
        }
        let old = app.state::<Daemon>().0.lock().unwrap().insert(name, c);
        if let Some(old) = old {
            old.close();
        }
        Ok(json!({"pairs_fp": pairs_fp, "stderr": stderr}))
    })
    .await
    .map_err(|e| e.to_string())?
}

/// FR-114: close and remove a remote SSH host client from the daemon map.
#[tauri::command]
async fn host_disconnect(app: tauri::AppHandle, name: String) -> Result<(), String> {
    if name == LOCAL {
        return Err("cannot_disconnect_local".into());
    }
    tauri::async_runtime::spawn_blocking(move || {
        app.state::<Slots>().0.lock().unwrap().retain(|_, v| *v != name);
        let old = app.state::<Daemon>().0.lock().unwrap().remove(&name);
        if let Some(c) = old {
            c.close();
        }
    })
    .await
    .map_err(|e| e.to_string())
}

/// Shortcuts in effect + `[keys]` problems, for Settings > Shortcuts (FR-39).
#[tauri::command]
fn shortcuts(app: tauri::AppHandle) -> (Vec<Shortcut>, Vec<String>) {
    app.state::<Shortcuts>().0.lock().unwrap().clone()
}

/// FR-40: Dock badge = number of panes needing attention while the window isn't being looked at; 0 = clear.
#[tauri::command]
fn badge(app: tauri::AppHandle, count: i64) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.set_badge_count((count > 0).then_some(count));
    }
}

/// FR-40: the Dock bounces once when an agent needs permission and the window isn't being looked at.
#[tauri::command]
fn attention(app: tauri::AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.request_user_attention(Some(tauri::UserAttentionType::Informational));
    }
}

/// FR-48: forget the UI channel secret in the login store (this app's items only).
#[tauri::command]
fn forget_secret() {
    let account = format!("ui-secret:{}", daemon::rundir().display());
    daemon::secret_forget(&account);
}

/// FR-54/SEC-34: pasted images are stored in `$TMPDIR/gembala/paste/` (`0700`), `0600` files with random names.
/// Only PNG/JPEG/GIF/WebP and max 20 MB; the path is returned to paste into the pane.
#[tauri::command]
fn save_paste(data: String, ext: String) -> Result<String, String> {
    use base64::{Engine, engine::general_purpose::STANDARD};
    use std::io::{Read, Write};
    use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
    if !["png", "jpg", "gif", "webp"].contains(&ext.as_str()) {
        return Err("not_image".into());
    }
    let bytes = STANDARD.decode(data).map_err(|e| e.to_string())?;
    if bytes.len() > 20 << 20 {
        return Err("image_too_big".into());
    }
    let dir = daemon::rundir().join("paste");
    std::fs::DirBuilder::new().recursive(true).mode(0o700).create(&dir).map_err(|e| e.to_string())?;
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).map_err(|e| e.to_string())?;
    let mut rnd = [0u8; 12];
    std::fs::File::open("/dev/urandom").and_then(|mut f| f.read_exact(&mut rnd)).map_err(|e| e.to_string())?;
    let name: String = rnd.iter().map(|b| format!("{b:02x}")).collect();
    let path = dir.join(format!("{name}.{ext}"));
    let mut f = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&path).map_err(|e| e.to_string())?;
    f.write_all(&bytes).map_err(|e| e.to_string())?;
    Ok(path.to_string_lossy().into_owned())
}

/// SEC-34: delete pasted images of a closed pane; only files in Gembala's paste folder.
#[tauri::command]
fn forget_paste(paths: Vec<String>) {
    let dir = daemon::rundir().join("paste");
    for p in paths {
        let p = std::path::PathBuf::from(p);
        if p.parent() == Some(dir.as_path()) {
            let _ = std::fs::remove_file(p);
        }
    }
}

/// SEC-34: pasted images older than 24 hours are dropped when the app opens.
fn sweep_paste() {
    let Ok(entries) = std::fs::read_dir(daemon::rundir().join("paste")) else { return };
    for e in entries.flatten() {
        let old = e.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|d| d.as_secs() > 24 * 3600);
        if old {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

/// FR-15: real path (symlinks resolved); ones that fail to resolve are dropped.
fn canonical(paths: impl IntoIterator<Item = std::path::PathBuf>) -> Vec<String> {
    paths.into_iter().filter_map(|p| std::fs::canonicalize(p).ok()).map(|p| p.to_string_lossy().into_owned()).collect()
}

/// FR-15: file picker dialog; the UI pastes the chosen paths into the agent prompt (the agent reads them with its own permissions).
#[tauri::command]
async fn pick_files(app: tauri::AppHandle) -> Vec<String> {
    use tauri_plugin_dialog::DialogExt;
    let picked = tauri::async_runtime::spawn_blocking(move || app.dialog().file().blocking_pick_files()).await.ok().flatten();
    canonical(picked.unwrap_or_default().into_iter().filter_map(|f| f.into_path().ok()))
}

/// FR-44: dialog pilih folder akar workspace.
#[tauri::command]
async fn pick_folder(app: tauri::AppHandle) -> Option<String> {
    use tauri_plugin_dialog::DialogExt;
    let picked = tauri::async_runtime::spawn_blocking(move || app.dialog().file().blocking_pick_folder()).await.ok().flatten();
    canonical(picked.and_then(|f| f.into_path().ok())).pop()
}

/// FR-15: files dragged onto a pane get their symlinks resolved too.
#[tauri::command]
fn resolve_paths(paths: Vec<String>) -> Vec<String> {
    canonical(paths.into_iter().map(Into::into))
}

/// FR-40 macOS banner (T5). Title = pane name · agent, body = event · workspace › tab + the action (FR-87, SEC-33): it
/// may show on the lock screen, so the UI only passes fixed words and names, never output or a task label.
/// `replace` = titles of banners this one takes the place of, withdrawn first (a title is the pane's, so the old and the
/// new one can share it: two separate commands could withdraw the new banner too).
#[tauri::command]
fn notify_pane(app: tauri::AppHandle, title: String, body: String, sound: bool, pane: Option<u64>, replace: Option<Vec<String>>) {
    use tauri_plugin_notification::NotificationExt;
    let clean = |s: String, n: usize| s.chars().filter(|c| *c == '\n' || !c.is_control()).take(n).collect::<String>();
    if let Some(old) = &replace {
        withdraw(old.clone());
    }
    let keep = clean(title, 60);
    // id = pane: clicking the banner (`on_action` in `run`) moves to that pane
    let mut n = app.notification().builder().title(keep.clone()).body(clean(body, 120)).id(pane.and_then(|p| i32::try_from(p).ok()).unwrap_or(0));
    if sound {
        n = n.sound("default");
    }
    let _ = n.show();
    // macOS commits a delivery asynchronously: a banner shown a few milliseconds ago (every pane finishing inside one
    // poll, or the merged count taking over) can still be missing from the center when the withdraw above ran, and it
    // then stays there as a duplicate. Take the replaced titles out once more shortly after, never the one just shown
    // (a replacement may share its title).
    #[cfg(target_os = "macos")]
    if let Some(old) = replace {
        let titles: Vec<String> = old.into_iter().filter(|t| *t != keep).collect();
        if !titles.is_empty() {
            let app = app.clone();
            std::thread::spawn(move || {
                for ms in [250u64, 900] {
                    std::thread::sleep(std::time::Duration::from_millis(ms));
                    let t = titles.clone();
                    let _ = app.run_on_main_thread(move || withdraw(t));
                }
            });
        }
    }
}

/// FR-87: take the delivered banners with these titles out of Notification Center (replaced, merged, or answered).
/// The notification plugin's `remove_active` does nothing on macOS, so this talks to `NSUserNotificationCenter` itself
/// (the same center the plugin's backend delivers to). Titles are unique per pane (pane names are, FR-79).
#[tauri::command]
fn withdraw(titles: Vec<String>) {
    #[cfg(target_os = "macos")]
    #[allow(deprecated)] // the plugin's backend is the old center too; both move together
    {
        use objc2_foundation::NSUserNotificationCenter;
        // outside an .app bundle (a bare debug binary) macOS has no center for this process: the call returns NULL
        // and the binding panics on it, taking the app down
        if !std::env::current_exe().is_ok_and(|p| p.to_string_lossy().contains(".app/Contents/MacOS/")) {
            return;
        }
        let center = NSUserNotificationCenter::defaultUserNotificationCenter();
        for n in center.deliveredNotifications().iter() {
            if n.title().is_some_and(|t| titles.iter().any(|x| *x == t.to_string())) {
                center.removeDeliveredNotification(&n);
            }
        }
    }
    #[cfg(not(target_os = "macos"))]
    let _ = titles; // Linux: FR-98 follows the plugin's own `remove_active` there
}

/// FR-60: Gembala-owned processes for Settings > Processes: this UI, its WebKit, the daemon, and all daemon descendants.
/// macOS reads `ps` without process arguments (other processes' arguments may hold secrets); Linux reads the process
/// table through `sysinfo` (no `ps`, no arguments either).
#[cfg(target_os = "macos")]
#[tauri::command]
fn proc_list() -> Vec<Value> {
    let Ok(out) = std::process::Command::new("/bin/ps").args(["-axo", "pid=,ppid=,rss=,pcpu=,etime=,comm="]).output() else {
        return vec![];
    };
    let daemon = daemon::daemon_exe().map(|p| p.to_string_lossy().into_owned());
    procs_of(&String::from_utf8_lossy(&out.stdout), std::process::id(), daemon.as_deref().unwrap_or(""))
}

#[cfg(not(target_os = "macos"))]
#[tauri::command]
fn proc_list() -> Vec<Value> {
    use sysinfo::{Pid, System};
    let Ok(mut sys) = System::new_all() else { return vec![] };
    // cpu_usage is a delta between two reads: the first one is 0
    std::thread::sleep(sysinfo::MINIMUM_CPU_UPDATE_INTERVAL);
    sys.refresh_processes(sysinfo::ProcessesToUpdate::All, true);
    let row = |p: &sysinfo::Process, role: &str| json!({"pid": p.pid().as_u32(), "ppid": p.parent().map(|x| x.as_u32()).unwrap_or(0),
        "rss_kb": p.memory() / 1024, "cpu": p.cpu_usage(), "role": role, "name": p.name().to_string_lossy()});
    let me = Pid::from_u32(std::process::id());
    let mut rows = vec![];
    let Some(ui) = sys.process(me) else { return rows };
    rows.push(row(ui, "ui"));
    // WebKitGTK helpers are children of the UI process (WebKitWebProcess, WebKitNetworkProcess)
    for p in sys.processes().values().filter(|p| p.parent() == Some(me) && p.name().to_string_lossy().starts_with("WebKit")) {
        rows.push(row(p, "webkit-content"));
    }
    let Some(dex) = daemon::daemon_exe().and_then(|p| p.canonicalize().ok()) else { return rows };
    let mut tree: Vec<Pid> = sys.processes().values().filter(|p| p.exe() == Some(dex.as_path())).map(|p| p.pid()).collect();
    let mut i = 0;
    while i < tree.len() {
        let parent = tree[i];
        tree.extend(sys.processes().values().filter(|p| p.parent() == Some(parent)).map(|p| p.pid()));
        i += 1;
    }
    for pid in tree {
        if let Some(p) = sys.process(pid) {
            rows.push(row(p, if p.exe() == Some(dex.as_path()) { "daemon" } else { "pane" }));
        }
    }
    rows
}

/// `[[dd-]hh:]mm:ss` → detik
#[cfg(target_os = "macos")]
fn etime_secs(s: &str) -> u64 {
    let (days, rest) = s.split_once('-').map_or((0, s), |(d, r)| (d.parse().unwrap_or(0), r));
    rest.split(':').fold(0, |acc, p| acc * 60 + p.parse::<u64>().unwrap_or(0)) + days * 86400
}

#[cfg(target_os = "macos")]
fn procs_of(ps: &str, me: u32, daemon_exe: &str) -> Vec<Value> {
    struct P<'a> { pid: u32, ppid: u32, rss: u64, cpu: f64, age: u64, comm: &'a str }
    let all: Vec<P> = ps
        .lines()
        .filter_map(|l| {
            // five number columns, the rest is comm (may contain spaces)
            let mut rest = l.trim_start();
            let mut f = [""; 5];
            for x in f.iter_mut() {
                let (a, b) = rest.split_once(char::is_whitespace)?;
                (*x, rest) = (a, b.trim_start());
            }
            let [pid, ppid, rss, cpu, age] = f;
            Some(P { pid: pid.parse().ok()?, ppid: ppid.parse().ok()?, rss: rss.parse().ok()?, cpu: cpu.parse().ok()?, age: etime_secs(age), comm: rest.trim_end() })
        })
        .collect();
    let row = |p: &P, role: &str| json!({"pid": p.pid, "ppid": p.ppid, "rss_kb": p.rss, "cpu": p.cpu, "role": role,
        "name": p.comm.rsplit('/').next().unwrap_or(p.comm)});
    let mut rows = vec![];
    let Some(ui) = all.iter().find(|p| p.pid == me) else { return rows };
    rows.push(row(ui, "ui"));
    // The UI's WebKit is launched by launchd, not as a UI child: recognized by an almost identical start time
    // ponytail: two WebKit apps opened in the same second can get swapped; use the XPC audit token if it has to be certain
    for (svc, role) in [("WebContent", "webkit-content"), ("GPU", "webkit-gpu"), ("Networking", "webkit-net")] {
        let name = format!("com.apple.WebKit.{svc}");
        if let Some(p) = all.iter().filter(|p| p.comm.ends_with(&name) && p.age <= ui.age && ui.age - p.age <= 10).min_by_key(|p| ui.age - p.age) {
            rows.push(row(p, role));
        }
    }
    let mut tree: Vec<u32> = all.iter().filter(|p| p.comm == daemon_exe).map(|p| p.pid).collect();
    let mut i = 0;
    while i < tree.len() {
        let parent = tree[i];
        tree.extend(all.iter().filter(|p| p.ppid == parent).map(|p| p.pid));
        i += 1;
    }
    for pid in tree {
        if let Some(p) = all.iter().find(|p| p.pid == pid) {
            rows.push(row(p, if p.comm == daemon_exe { "daemon" } else { "pane" }));
        }
    }
    rows
}

/// FR-37/52: copy from the context menu (the user's selected text, tab folder) through the clipboard plugin;
/// the web clipboard needs a gesture that doesn't exist in a native menu callback.
#[tauri::command]
fn copy_text(app: tauri::AppHandle, text: String) -> Result<(), String> {
    use tauri_plugin_clipboard_manager::ClipboardExt;
    app.clipboard().write_text(text).map_err(|e| e.to_string())
}

/// FR-59 autocomplete: folder entries starting with `prefix` (name + is folder?), folders first, max 200.
/// Hidden files only when the prefix starts with a dot. Read only.
#[tauri::command]
fn list_dir(dir: String, prefix: String) -> Vec<(String, bool)> {
    let Ok(rd) = std::fs::read_dir(&dir) else { return vec![] };
    let mut out: Vec<(String, bool)> = rd
        .flatten()
        .filter_map(|e| {
            let n = e.file_name().into_string().ok()?;
            (n.starts_with(&prefix) && (prefix.starts_with('.') || !n.starts_with('.'))).then(|| (n, e.path().is_dir()))
        })
        .take(2000)
        .collect();
    out.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.to_lowercase().cmp(&b.0.to_lowercase())));
    out.truncate(200);
    out
}

/// FR-59 first-word autocomplete: commands on PATH (an app from Finder has a minimal PATH, so common folders are added).
#[tauri::command]
fn list_commands(prefix: String) -> Vec<String> {
    use std::os::unix::fs::PermissionsExt;
    let home = std::env::var("HOME").unwrap_or_default();
    let path = std::env::var("PATH").unwrap_or_default();
    // an app started from the desktop gets a minimal PATH on both systems; `~/.local/bin` (below) is where the agent
    // installers put user commands
    #[cfg(target_os = "macos")]
    let extra = ["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin", "/bin", "/usr/sbin", "/sbin"].map(String::from);
    #[cfg(not(target_os = "macos"))]
    let extra = ["/usr/local/bin", "/usr/bin", "/bin", "/usr/sbin", "/sbin"].map(String::from);
    let mut out: Vec<String> = path
        .split(':')
        .map(String::from)
        .chain(extra)
        .chain([format!("{home}/.local/bin"), format!("{home}/.cargo/bin")])
        .filter_map(|d| std::fs::read_dir(d).ok())
        .flat_map(|rd| rd.flatten())
        .filter(|e| e.metadata().is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0))
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| n.starts_with(&prefix))
        .collect();
    out.sort();
    out.dedup();
    out.truncate(200);
    out
}

/// FR-59 git argument autocomplete: local and remote branches (without `origin/HEAD`). Read only.
#[tauri::command]
fn git_branches(dir: String) -> Vec<String> {
    let out = std::process::Command::new("git").args(["-C", &dir, "for-each-ref", "--format=%(refname:short)", "refs/heads", "refs/remotes"]).output();
    let Ok(out) = out else { return vec![] };
    String::from_utf8_lossy(&out.stdout).lines().filter(|b| !b.ends_with("/HEAD") && !b.is_empty()).map(String::from).collect()
}

/// FR-59 `npm run` autocomplete: script names in that folder's package.json.
#[tauri::command]
fn npm_scripts(dir: String) -> Vec<String> {
    let text = std::fs::read_to_string(std::path::Path::new(&dir).join("package.json")).unwrap_or_default();
    let v: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
    v["scripts"].as_object().map(|m| m.keys().cloned().collect()).unwrap_or_default()
}

/// FR-59 gray suggestion: the user's zsh history, newest first, no duplicates (extended format `: ts:0;cmd` or plain).
#[tauri::command]
fn shell_history() -> Vec<String> {
    let path = std::env::var("HISTFILE").unwrap_or_else(|_| format!("{}/.zsh_history", std::env::var("HOME").unwrap_or_default()));
    let Ok(bytes) = std::fs::read(path) else { return vec![] };
    let text = String::from_utf8_lossy(&bytes);
    let mut seen = std::collections::HashSet::new();
    text.lines()
        .rev()
        .map(|l| if l.starts_with(": ") { l.split_once(';').map_or(l, |(_, c)| c) } else { l })
        .filter(|c| !c.trim().is_empty() && !c.ends_with('\\') && seen.insert(c.to_string()))
        .take(3000)
        .map(String::from)
        .collect()
}

/// FR-37: Paste from the terminal context menu (text only; images still go through ⌘V, FR-54).
#[tauri::command]
fn paste_text(app: tauri::AppHandle) -> Result<String, String> {
    use tauri_plugin_clipboard_manager::ClipboardExt;
    app.clipboard().read_text().map_err(|e| e.to_string())
}

/// TECH 20: macOS language list for `[ui] language = "system"`
#[tauri::command]
fn system_lang() -> Vec<String> {
    i18n::system_langs()
}

/// FR-121 (TECH 76.3 stage a): Gembala Chat starts Gembala Terminal, the bundle it lives in
/// (`Gembala.app/Contents/Helpers/Gembala Chat.app/Contents/MacOS/gembala-chat`); a Chat outside it has nothing to start
#[tauri::command]
fn open_terminal() -> Result<(), String> {
    let me = std::env::current_exe().map_err(|e| e.to_string())?;
    let outer = me.ancestors().nth(6).filter(|p| p.extension().is_some_and(|e| e == "app") && p.join("Contents/Helpers/Gembala Chat.app").is_dir()).ok_or("not_nested")?;
    let ok = std::process::Command::new("/usr/bin/open").arg(outer).status().map_err(|e| e.to_string())?.success();
    if ok { Ok(()) } else { Err("open_failed".into()) }
}

/// FR-121 stage d (pen 155 "Chat" for notifications): Gembala Terminal starts the Gembala Chat bundle inside it
#[tauri::command]
fn open_chat() -> Result<(), String> {
    let me = std::env::current_exe().map_err(|e| e.to_string())?;
    let chat = me.ancestors().nth(3).map(|app| app.join("Contents/Helpers/Gembala Chat.app")).filter(|c| c.is_dir()).ok_or("no_chat")?;
    let ok = std::process::Command::new("/usr/bin/open").arg(chat).status().map_err(|e| e.to_string())?.success();
    if ok { Ok(()) } else { Err("open_failed".into()) }
}

/// FR-121 (TECH 76.2): the same UI runs as Gembala Terminal or, under its own identifier, as Gembala Chat
#[tauri::command]
fn app_kind(app: tauri::AppHandle) -> &'static str {
    if app.config().identifier == "dev.gembala.chat" { "chat" } else { "terminal" }
}

/// FR-128 pen 195 (TECH 77.3): the menu bar icon, from Gembala Terminal only (Chat alone has none). Its title is the count
/// waiting on you (`tray_title`). A left click opens a small panel under the icon (the `tray` route); Linux sends no click
/// events, so the menu has the same entries. The panel hides when it loses focus and is never destroyed.
const TRAY_W: f64 = 380.0;
const TRAY_H: f64 = 480.0;
/// when the panel last hid (ms): the click on the icon that took its focus away must not open it again
static TRAY_HID: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
/// the icon's number, also what the panel adds up to ("N lainnya nunggu di Gembala")
static TRAY_COUNT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

/// Linux: tray-icon opens appindicator with dlopen and panics when neither library is there (installed outside the
/// .deb), and the release build aborts on panic. Try the same two names first; without them there is no icon.
#[cfg(target_os = "linux")]
fn appindicator_ok() -> bool {
    [c"libayatana-appindicator3.so.1", c"libappindicator3.so.1"]
        .iter()
        .any(|n| !unsafe { libc::dlopen(n.as_ptr(), libc::RTLD_LAZY) }.is_null())
}
#[cfg(not(target_os = "linux"))]
fn appindicator_ok() -> bool {
    true
}

/// where the panel goes, physical px: centred under the icon, kept inside the icon's monitor (one left of the main
/// screen has negative x). `icon` and `mon` are (x, y, w, h); `win` is the panel's size on that monitor.
fn panel_pos(icon: (f64, f64, f64, f64), mon: (f64, f64, f64, f64), win: (f64, f64), gap: f64) -> (f64, f64) {
    let x = icon.0 + icon.2 / 2.0 - win.0 / 2.0;
    let y = icon.1 + icon.3 + gap;
    (x.clamp(mon.0, (mon.0 + mon.2 - win.0).max(mon.0)), y.clamp(mon.1, (mon.1 + mon.3 - win.1).max(mon.1)))
}

fn tray_hide<R: tauri::Runtime>(w: &tauri::WebviewWindow<R>) {
    TRAY_HID.store(now_ms(), std::sync::atomic::Ordering::Relaxed);
    let _ = w.hide();
}

fn tray_setup<R: tauri::Runtime>(app: &tauri::AppHandle<R>, lang: &str) -> tauri::Result<()> {
    use tauri::menu::{MenuBuilder, MenuItemBuilder};
    use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
    let menu = MenuBuilder::new(app)
        .item(&MenuItemBuilder::with_id("tray.panel", i18n::tr(lang, "tray.panel")).build(app)?)
        .item(&MenuItemBuilder::with_id("tray.open", i18n::tr(lang, "tray.open")).build(app)?)
        .build()?;
    TrayIconBuilder::with_id("gembala")
        .icon(tauri::include_image!("icons/tray.png"))
        .icon_as_template(true)
        .tooltip("Gembala")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, ev| match ev.id().as_ref() {
            "tray.panel" => tray_panel(app, None),
            "tray.open" => show_main(app, None),
            _ => {}
        })
        .on_tray_icon_event(|tray, ev| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, rect, .. } = ev {
                tray_panel(tray.app_handle(), Some(rect));
            }
        })
        .build(app)?;
    Ok(())
}

/// the panel under the icon (`at` = the icon's rect; none = centred, from the menu)
fn tray_panel<R: tauri::Runtime>(app: &tauri::AppHandle<R>, at: Option<tauri::Rect>) {
    // a click on the icon while the panel is up: its blur hid it a moment ago, so this click closes it
    if at.is_some() && now_ms().saturating_sub(TRAY_HID.load(std::sync::atomic::Ordering::Relaxed)) < 250 {
        return;
    }
    let w = match app.get_webview_window("tray") {
        Some(w) => w,
        None => match tauri::WebviewWindowBuilder::new(app, "tray", tauri::WebviewUrl::App("tray".into()))
            .title("Gembala")
            .inner_size(TRAY_W, TRAY_H)
            .decorations(false)
            .resizable(false)
            .always_on_top(true)
            .skip_taskbar(true)
            .visible(false)
            .build()
        {
            Ok(w) => w,
            Err(_) => return,
        },
    };
    if w.is_visible().unwrap_or(false) {
        return tray_hide(&w);
    }
    // the icon's own monitor and its scale, not the panel's (it may still sit on another screen)
    let placed = at.and_then(|r| {
        let p = r.position.to_physical::<f64>(1.0);
        let m = app.monitor_from_point(p.x, p.y).ok().flatten()?;
        let scale = m.scale_factor();
        let s = r.size.to_physical::<f64>(scale);
        let (mp, ms) = (m.position(), m.size());
        let mon = (mp.x as f64, mp.y as f64, ms.width as f64, ms.height as f64);
        let (x, y) = panel_pos((p.x, p.y, s.width, s.height), mon, (TRAY_W * scale, TRAY_H * scale), 4.0 * scale);
        w.set_position(tauri::PhysicalPosition::new(x, y)).ok()
    });
    if placed.is_none() {
        let _ = w.center();
    }
    let _ = w.show();
    let _ = w.set_focus();
}

/// "Buka Gembala" from the tray; with a pane, the main window moves to it (the same event a banner click sends)
fn show_main<R: tauri::Runtime>(app: &tauri::AppHandle<R>, pane: Option<u64>) {
    if let Some(t) = app.get_webview_window("tray") {
        let _ = t.hide();
    }
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
    if let Some(p) = pane {
        let _ = app.emit_to("main", "notify-click", p);
    }
}

/// FR-128: the count waiting on you beside the icon (macOS, Linux); Windows shows it in the tooltip
#[tauri::command]
fn tray_title(app: tauri::AppHandle, n: u32) {
    TRAY_COUNT.store(n, std::sync::atomic::Ordering::Relaxed);
    let _ = app.emit_to("tray", "tray-count", n);
    if let Some(t) = app.tray_by_id("gembala") {
        let _ = t.set_title((n > 0).then(|| n.to_string()));
        let _ = t.set_tooltip(Some(if n > 0 { format!("Gembala · {n}") } else { "Gembala".into() }));
    }
}

#[tauri::command]
fn tray_open(app: tauri::AppHandle, pane: Option<u64>) {
    show_main(&app, pane);
}

#[tauri::command]
fn tray_count() -> u32 {
    TRAY_COUNT.load(std::sync::atomic::Ordering::Relaxed)
}

/// Esc in the panel
#[tauri::command]
fn tray_close(app: tauri::AppHandle) {
    if let Some(w) = app.get_webview_window("tray") {
        tray_hide(&w);
    }
}

#[tauri::command]
fn quit(app: tauri::AppHandle) {
    app.exit(0);
}

type Shortcut = (&'static str, &'static str, String); // action id, label, combo ("" = none)

/// Shortcuts in effect + `[keys]` problems (for Settings > Shortcuts).
struct Shortcuts(Mutex<(Vec<Shortcut>, Vec<String>)>);

const MODS: &[(&str, &[&str])] =
    &[("Ctrl", &["ctrl", "control"]), ("Alt", &["alt", "option"]), ("Shift", &["shift"]), ("Cmd", &["cmd", "command", "super", "meta"])];
const NAMED: &[&str] = &["enter", "tab", "space", "left", "right", "up", "down", "escape", "backspace", "delete", "home", "end", "pageup", "pagedown"];

/// "cmd+shift+d" → "Shift+Cmd+D". Must use ⌘: other keys belong to the terminal (FR-39).
fn canon_key(raw: &str, lang: &str) -> Result<String, String> {
    let parts: Vec<String> = raw.split('+').map(|t| t.trim().to_lowercase()).collect();
    let (key, mods) = parts.split_last().ok_or(i18n::tr(lang, "key.empty"))?;
    let mut out: Vec<&str> = Vec::new();
    for (name, aliases) in MODS {
        if mods.iter().any(|m| aliases.contains(&m.as_str())) {
            out.push(name);
        }
    }
    if mods.iter().any(|m| !MODS.iter().any(|(_, a)| a.contains(&m.as_str()))) {
        return Err(i18n::fmt(lang, "key.bad_mod", &[("raw", raw)]));
    }
    // FR-98: where the app key isn't `Cmd`, `Ctrl+Shift` is the same thing (what the UI shows and the user types)
    let app = out.contains(&"Cmd") || (!cfg!(target_os = "macos") && out.contains(&"Ctrl") && out.contains(&"Shift"));
    if !app {
        if cfg!(target_os = "macos") {
            return Err(i18n::fmt(lang, "key.need_cmd", &[("raw", raw)]));
        }
        return Err(i18n::fmt(lang, "key.need_cmd", &[("raw", raw), ("app", app_mod())]));
    }
    let key = if key.chars().count() == 1 && key.chars().all(|c| c.is_ascii_alphanumeric() || ".,=-;'/[]\\`".contains(c)) {
        key.to_uppercase()
    } else if NAMED.contains(&key.as_str()) || (key.starts_with('f') && key[1..].parse::<u8>().is_ok_and(|n| (1..=12).contains(&n))) {
        let mut c = key.chars();
        c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
    } else {
        return Err(i18n::fmt(lang, "key.bad_key", &[("raw", raw)]));
    };
    Ok(out.into_iter().chain([key.as_str()]).collect::<Vec<_>>().join("+"))
}

/// Default shortcuts overridden by `[keys]` ("combo" = "action id"). Conflict: the overriding action wins,
/// the other one loses its shortcut and gets flagged.
fn resolve_keys(overrides: &serde_json::Map<String, Value>, lang: &str) -> (Vec<Shortcut>, Vec<String>) {
    let mut items: Vec<(Shortcut, bool)> = TAB_KEYS
        .iter()
        .chain(PANE_KEYS)
        .chain(VIEW_KEYS)
        .chain(MSG_KEYS)
        .map(|(id, key)| {
            let key = default_key(id, key);
            ((*id, i18n::tr(lang, id), platform_key(&canon_key(key, lang).unwrap_or_default())), false)
        })
        .collect();
    let mut errors = Vec::new();
    for (raw, action) in overrides {
        let Some(action) = action.as_str() else { continue };
        let Some(item) = items.iter_mut().find(|((id, _, _), _)| *id == action) else {
            errors.push(i18n::fmt(lang, "key.bad_action", &[("raw", raw), ("action", action)]));
            continue;
        };
        match canon_key(raw, lang) {
            Ok(k) => *item = ((item.0.0, item.0.1, platform_key(&k)), true),
            Err(why) => errors.push(format!("keys: {why}")),
        }
    }
    let mut order: Vec<usize> = (0..items.len()).collect();
    order.sort_by_key(|&i| !items[i].1); // overrides are checked first
    let mut seen: Vec<(String, &'static str)> = Vec::new();
    for i in order {
        let ((id, _, key), _) = &mut items[i];
        if key.is_empty() {
            continue;
        }
        if let Some((_, owner)) = seen.iter().find(|(k, _)| k == key) {
            errors.push(i18n::fmt(lang, "key.clash", &[("key", key), ("owner", owner), ("id", id)]));
            key.clear();
        } else {
            seen.push((key.clone(), id));
        }
    }
    (items.into_iter().map(|(s, _)| s).collect(), errors)
}

fn build_menu<R: tauri::Runtime>(app: &tauri::AppHandle<R>, keys: &[Shortcut], lang: &str) -> tauri::Result<tauri::menu::Menu<R>> {
    use tauri::menu::{MenuBuilder, MenuItemBuilder, SubmenuBuilder};
    let tr = |k| i18n::tr(lang, k);
    let item = |(id, label, key): &Shortcut| {
        let b = MenuItemBuilder::with_id(*id, *label);
        if key.is_empty() { b.build(app) } else { b.accelerator(key).build(app) }
    };
    // predefined items get our text so they follow the app language, not the macOS one (TECH 20)
    let settings_key = platform_key(&canon_key("Cmd+,", lang).unwrap_or_default());
    let main = SubmenuBuilder::new(app, "Gembala")
        .about_with_text(tr("menu.about"), None)
        .separator()
        .item(&MenuItemBuilder::with_id("app.settings", tr("menu.settings")).accelerator(settings_key).build(app)?)
        .separator();
    // hide/show are macOS app-menu items; other systems have no equivalent (dead entries)
    #[cfg(target_os = "macos")]
    let main = main.hide_with_text(tr("menu.hide")).hide_others_with_text(tr("menu.hide_others")).show_all_with_text(tr("menu.show_all")).separator();
    let main = main
        // FR-46: Quit only closes the window; agents keep running in the daemon (FR-20)
        .item(&MenuItemBuilder::with_id("app.quit_all", tr("menu.quit_all")).build(app)?)
        .quit_with_text(tr("menu.quit"))
        .build()?;
    let edit = SubmenuBuilder::new(app, tr("menu.edit"))
        .undo_with_text(tr("menu.undo"))
        .redo_with_text(tr("menu.redo"))
        .separator()
        .cut_with_text(tr("menu.cut"))
        .copy_with_text(tr("menu.copy"))
        .paste_with_text(tr("menu.paste"))
        .select_all_with_text(tr("menu.select_all"))
        .build()?;
    // shortcuts through native key equivalents: WKWebView doesn't always pass ⌘⇧/⌘⌥/⌃⌘ to the JS keydown
    let mut view = SubmenuBuilder::new(app, tr("menu.view"));
    let mut tab = SubmenuBuilder::new(app, tr("menu.tab"));
    let mut pane = SubmenuBuilder::new(app, tr("menu.pane"));
    let mut msgs = SubmenuBuilder::new(app, tr("menu.msg"));
    let mut group = "";
    for k in keys {
        if k.0.starts_with("term.") {
            view = view.item(&item(k)?);
            continue;
        }
        if k.0.starts_with("tab.") {
            tab = tab.item(&item(k)?);
            continue;
        }
        if k.0.starts_with("msg.") {
            msgs = msgs.item(&item(k)?);
            continue;
        }
        let g = k.0.split('.').nth(1).unwrap_or("");
        if !group.is_empty() && g != group {
            pane = pane.separator();
        }
        group = g;
        pane = pane.item(&item(k)?);
    }
    let window = SubmenuBuilder::new(app, tr("menu.window")).minimize_with_text(tr("menu.minimize")).fullscreen_with_text(tr("menu.fullscreen")).build()?;
    MenuBuilder::new(app).items(&[&main, &edit, &view.build()?, &tab.build()?, &pane.build()?, &msgs.build()?, &window]).build()
}

/// `[keys]` and `[ui] language` from config → new menu (FR-39, TECH 20; no restart).
fn apply_keys(app: &tauri::AppHandle, values: &Value) {
    let empty = serde_json::Map::new();
    let lang = i18n::of_config(values);
    let (items, errors) = resolve_keys(values["keys"].as_object().unwrap_or(&empty), lang);
    *app.state::<Shortcuts>().0.lock().unwrap() = (items.clone(), errors);
    let app2 = app.clone();
    let _ = app.run_on_main_thread(move || {
        if let Ok(menu) = build_menu(&app2, &items, lang) {
            let _ = app2.set_menu(menu);
        }
    });
}

/// FR-112: files from Finder ("Open With", dropped on the Dock icon) wait here until the UI has restored its layout and takes them
/// (an app that wasn't running is launched first, so the event comes before any UI exists).
#[derive(Default)]
struct Opened {
    paths: Vec<String>,
    skipped: usize,
}
struct OpenedQ(Mutex<Opened>);

/// Only a regular Markdown or supported code/text file; the daemon (FR-109, FR-113) still decides what may be read.
fn readable_file(p: &std::path::Path) -> bool {
    md_ext::kind(p).is_some() && p.is_file()
}

/// (accepted paths in order, how many were refused)
fn sort_opened(paths: impl IntoIterator<Item = std::path::PathBuf>) -> (Vec<String>, usize) {
    let (mut ok, mut skipped) = (vec![], 0);
    for p in paths {
        if readable_file(&p) { ok.push(p.to_string_lossy().into_owned()) } else { skipped += 1 }
    }
    (ok, skipped)
}

/// The UI took what Finder sent while it was getting ready (or since the last `finder-open` event).
#[tauri::command]
fn take_opened(q: tauri::State<OpenedQ>) -> Value {
    let o = std::mem::take(&mut *q.0.lock().unwrap());
    json!({"paths": o.paths, "skipped": o.skipped})
}

#[cfg(target_os = "macos")]
fn on_opened(app: &tauri::AppHandle, urls: &[tauri::Url]) {
    let (paths, skipped) = sort_opened(urls.iter().filter_map(|u| u.to_file_path().ok()));
    let q = app.state::<OpenedQ>();
    {
        let mut q = q.0.lock().unwrap();
        q.paths.extend(paths);
        q.skipped += skipped;
    }
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
    let _ = app.emit("finder-open", ());
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    sweep_paste();
    // until the first config.get: macOS language (TECH 20)
    let lang0 = i18n::resolve("system", &i18n::system_langs());
    tauri::Builder::default()
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_clipboard_manager::init())
        .manage(Daemon(Mutex::new(HashMap::new())))
        .manage(Slots(Mutex::new(HashMap::new())))
        .manage(OpenedQ(Mutex::new(Opened::default())))
        // FR-40: clicking a banner = window shows + moves to its pane (notification id = pane id, see `notify_pane`).
        // ponytail: the plugin waits for clicks on one thread per banner until the banner leaves Notification Center
        .setup(move |app| {
            use tauri_plugin_notification::NotificationExt;
            // the icon is extra: without it (no appindicator, a tray error) Gembala still opens
            if app_kind(app.handle().clone()) == "terminal" {
                if !appindicator_ok() {
                    eprintln!("gembala-ui: no appindicator library, no menu bar icon");
                } else if let Err(e) = tray_setup(app.handle(), lang0) {
                    eprintln!("gembala-ui: menu bar icon: {e}");
                }
            }
            let h = app.handle().clone();
            app.notification().on_action(move |a| {
                let Some(pane) = a.notification().map(|n| n.id()).filter(|id| a.action_id() == "tap" && *id > 0) else { return };
                if let Some(w) = h.get_webview_window("main") {
                    let _ = w.unminimize();
                    let _ = w.show();
                    let _ = w.set_focus();
                }
                let _ = h.emit("notify-click", pane);
            })?;
            Ok(())
        })
        .manage(Shortcuts(Mutex::new(resolve_keys(&serde_json::Map::new(), lang0))))
        // Tauri's default menu sets ⌘W = close window; ⌘W here belongs to "close pane" (FR-38, FR-39)
        .menu(move |app| build_menu(app, &resolve_keys(&serde_json::Map::new(), lang0).0, lang0))
        .on_menu_event(|app, ev| {
            if ["pane.", "app.", "term.", "tab.", "msg."].iter().any(|p| ev.id().0.starts_with(p)) {
                let _ = app.emit("shortcut", ev.id().0.as_str());
            }
        })
        // FR-46: closing the window = the UI exits (doesn't linger in the background without a window); agents keep running in the daemon (FR-20)
        // FR-128: the tray panel only hides (losing focus, or ⌘W), it never ends the app
        .on_window_event(|w, ev| match ev {
            tauri::WindowEvent::Destroyed if w.label() == "main" => w.app_handle().exit(0),
            tauri::WindowEvent::Focused(false) if w.label() == "tray" => {
                if let Some(t) = w.app_handle().get_webview_window("tray") {
                    tray_hide(&t);
                }
            }
            tauri::WindowEvent::CloseRequested { api, .. } if w.label() == "tray" => {
                api.prevent_close();
                if let Some(t) = w.app_handle().get_webview_window("tray") {
                    tray_hide(&t);
                }
            }
            _ => {}
        })
        .invoke_handler(tauri::generate_handler![daemon_call, host_check, host_names, host_install, host_forget, host_pair, host_connect, host_disconnect, quit, open_url, md_file_action, reveal_dir, shortcuts, badge, attention, forget_secret, save_paste, forget_paste, notify_pane, withdraw, pick_files, pick_folder, resolve_paths, copy_text, paste_text, shot_window, list_dir, list_commands, shell_history, git_branches, npm_scripts, proc_list, system_lang, take_opened, app_kind, open_terminal, open_chat, tray_title, tray_open, tray_count, tray_close])
        .build(tauri::generate_context!())
        .expect("error while running tauri application")
        .run(|app, ev| {
            // Cmd+Q (AppKit terminate) only gives Exit, no ExitRequested
            if let tauri::RunEvent::Exit = ev {
                on_exit(app);
            }
            // FR-112: Finder "Open With" / Dock drop
            #[cfg(target_os = "macos")]
            if let tauri::RunEvent::Opened { urls } = &ev {
                on_opened(app, urls);
            }
        });
}

/// App exits (Cmd+Q, window closed). Setting "On Cmd+Q: Stop everything" = the daemon is stopped (FR-20).
/// Otherwise, FR-60: the daemon stays alive because panes are still running processes = tell the user why,
/// so background processes aren't taken as sneaky. "Stop everything" stops the daemon first, so it doesn't show.
fn on_exit(app: &tauri::AppHandle) {
    use tauri_plugin_notification::NotificationExt;
    // Cmd+Q and the window's Destroyed -> exit(0) can both reach Exit: stop the daemon once (a second `daemon.stop`
    // call would reconnect, i.e. launch a fresh daemon just to stop it)
    static DONE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if DONE.swap(true, std::sync::atomic::Ordering::SeqCst) {
        return;
    }
    let Some(c) = app.state::<Daemon>().0.lock().unwrap().get(LOCAL).cloned() else { return };
    let values = c.call("config.get", json!({})).map(|v| v["values"].clone()).unwrap_or_default();
    if values["ui"]["on_quit"] == "stop" {
        let _ = c.call("daemon.stop", json!({}));
        return;
    }
    let lang = i18n::of_config(&values);
    let Ok(ids) = c.call("pane.list", json!({})) else { return };
    let busy: Vec<String> = ids
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|id| c.call("pane.info", json!({"pane": id})).ok())
        .filter(|i| i["busy"] == true)
        .map(|i| i["name"].as_str().unwrap_or(i18n::tr(lang, "quit.process")).to_string())
        .collect();
    if busy.is_empty() {
        return;
    }
    let body = i18n::fmt(lang, "quit.body", &[("n", &busy.len().to_string()), ("names", &busy.join(", "))]);
    let _ = app.notification().builder().title(i18n::tr(lang, "quit.title")).body(body).show();
    std::thread::sleep(std::time::Duration::from_millis(300)); // give the notification time to go out before the process exits
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    #[test]
    fn tray_panel_stays_on_the_icons_monitor() {
        use super::panel_pos;
        let (win, gap) = ((380.0, 480.0), 4.0);
        // centred under an icon in the middle of the main screen
        assert_eq!(panel_pos((1000.0, 0.0, 40.0, 24.0), (0.0, 0.0, 2560.0, 1440.0), win, gap), (830.0, 28.0));
        // an icon near the right edge: the panel's right edge stops at the screen's
        assert_eq!(panel_pos((2540.0, 0.0, 20.0, 24.0), (0.0, 0.0, 2560.0, 1440.0), win, gap), (2180.0, 28.0));
        // a monitor left of the main one (negative x): not pushed onto the main screen
        assert_eq!(panel_pos((-1900.0, 0.0, 40.0, 24.0), (-1920.0, 0.0, 1920.0, 1080.0), win, gap), (-1920.0, 28.0));
        assert_eq!(panel_pos((-500.0, 0.0, 40.0, 24.0), (-1920.0, 0.0, 1920.0, 1080.0), win, gap), (-670.0, 28.0));
    }

    /// FR-60: the UI, the WebKit started at the same time, the daemon, and its descendants; no other processes
    #[cfg(target_os = "macos")]
    #[test]
    fn proses_milik_gembala() {
        let d = "/Apps/Gembala.app/Contents/MacOS/gembala";
        let ps = format!(
            "  10     1  100000   2.0    05:00 /Apps/Gembala.app/Contents/MacOS/gembala-ui\n\
             \x20 11     1  300000  10.5    04:58 /S/WebKit/com.apple.WebKit.WebContent\n\
             \x20 12     1  300000   0.0 01-02:00:00 /S/WebKit/com.apple.WebKit.WebContent\n\
             \x20 13     1   12000   0.0    04:59 /S/WebKit/com.apple.WebKit.Networking\n\
             \x20 20     1   13000   0.1 02:00:00 {d}\n\
             \x20 21    20    4000   0.0    10:00 /bin/zsh\n\
             \x20 22    21  500000  30.0    09:00 /opt/bin/claude\n\
             \x20 30     1  800000   1.0    09:00 /Applications/Google Chrome.app/Contents/MacOS/Google Chrome\n"
        );
        let rows = super::procs_of(&ps, 10, d);
        let got: Vec<(u64, &str, &str)> = rows.iter().map(|r| (r["pid"].as_u64().unwrap(), r["role"].as_str().unwrap(), r["name"].as_str().unwrap())).collect();
        assert_eq!(got, vec![
            (10, "ui", "gembala-ui"),
            (11, "webkit-content", "com.apple.WebKit.WebContent"),
            (13, "webkit-net", "com.apple.WebKit.Networking"),
            (20, "daemon", "gembala"),
            (21, "pane", "zsh"),
            (22, "pane", "claude"),
        ]);
        assert_eq!(super::etime_secs("01-02:03:04"), 93784);
    }

    /// FR-59: folders first, prefix filter, hidden only when the prefix starts with a dot
    #[test]
    fn list_dir_saring_dan_urut() {
        let d = std::env::temp_dir().join(format!("gbl-lsdir-{}", std::process::id()));
        for sub in ["Beta", "alpha", ".git"] {
            std::fs::create_dir_all(d.join(sub)).unwrap();
        }
        std::fs::write(d.join("aku.txt"), "").unwrap();
        let dir = d.to_string_lossy().to_string();
        assert_eq!(super::list_dir(dir.clone(), "".into()), vec![("alpha".into(), true), ("Beta".into(), true), ("aku.txt".into(), false)]);
        assert_eq!(super::list_dir(dir.clone(), "a".into()), vec![("alpha".into(), true), ("aku.txt".into(), false)]);
        assert_eq!(super::list_dir(dir.clone(), ".".into()), vec![(".git".into(), true)]);
        // package.json without scripts = empty; with scripts = their names
        assert!(super::npm_scripts(dir.clone()).is_empty());
        std::fs::write(d.join("package.json"), r#"{"scripts":{"dev":"vite","test":"node --test"}}"#).unwrap();
        assert_eq!(super::npm_scripts(dir), vec!["dev".to_string(), "test".to_string()]);
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn path_symlink_diselesaikan() {
        let d = std::env::temp_dir().join(format!("gembala-canon-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("asli.txt"), "x").unwrap();
        std::os::unix::fs::symlink(d.join("asli.txt"), d.join("tautan.txt")).unwrap();
        let out = super::resolve_paths(vec![d.join("tautan.txt").to_string_lossy().into(), d.join("tidak-ada").to_string_lossy().into()]);
        assert_eq!(out.len(), 1);
        assert!(out[0].ends_with("/asli.txt"), "{out:?}");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn paste_gambar_aman() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("gembala-paste-{}", std::process::id()));
        // the only test using this env; other tests in this crate don't read env
        unsafe { std::env::set_var("GEMBALA_RUNDIR", &dir) };
        let p = super::save_paste("iVBORw0KGgo=".into(), "png".into()).unwrap();
        let meta = std::fs::metadata(&p).unwrap();
        assert_eq!(meta.permissions().mode() & 0o777, 0o600);
        assert_eq!(std::fs::metadata(dir.join("paste")).unwrap().permissions().mode() & 0o777, 0o700);
        assert!(super::save_paste("aGFp".into(), "sh".into()).is_err());
        let outside = dir.join("jangan.txt");
        std::fs::write(&outside, "x").unwrap();
        super::forget_paste(vec![p.clone(), outside.to_string_lossy().into_owned()]);
        assert!(!std::path::Path::new(&p).exists() && outside.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn canon_key_wajib_cmd() {
        assert_eq!(super::canon_key("cmd+shift+d", "en").unwrap(), "Shift+Cmd+D");
        assert_eq!(super::canon_key("Option+Command+Left", "en").unwrap(), "Alt+Cmd+Left");
        assert_eq!(super::canon_key("cmd+,", "en").unwrap(), "Cmd+,");
        for bad in ["ctrl+c", "cmd+hyper+x", "cmd+foo", "", "shift+tab"] {
            assert!(super::canon_key(bad, "en").is_err(), "{bad}");
        }
        // FR-98: `Ctrl+Shift` is the app key where `Cmd` doesn't exist
        if cfg!(target_os = "macos") {
            assert!(super::canon_key("ctrl+shift+t", "en").is_err());
        } else {
            assert_eq!(super::canon_key("ctrl+shift+t", "en").unwrap(), "Ctrl+Shift+T");
            assert_eq!(super::platform_key("Shift+Cmd+T"), "Ctrl+Shift+T");
        }
    }

    #[test]
    fn keys_override_dan_bentrok() {
        if cfg!(target_os = "macos") {
            assert_eq!(super::canon_key("ctrl+x", "en"), Err("\"ctrl+x\" has to use cmd; other keys belong to the terminal".into()));
            assert_eq!(super::canon_key("ctrl+x", "id"), Err("\"ctrl+x\" harus memakai cmd; tombol lain milik terminal".into()));
        }
        let o = json!({"cmd+t": "pane.split.right", "cmd+k": "pane.zoom.toggle", "cmd+y": "tidak.ada", "ctrl+x": "pane.proc.kill"});
        let (items, errors) = super::resolve_keys(o.as_object().unwrap(), "id");
        let key = |id: &str| items.iter().find(|i| i.0 == id).unwrap().2.clone();
        let app = |k: &str| super::platform_key(k);
        assert_eq!(key("pane.split.right"), app("Cmd+T"));
        assert_eq!(key("pane.zoom.toggle"), app("Cmd+K")); // ditimpa = menang
        assert_eq!(key("pane.proc.kill"), app("Cmd+.")); // bad override = default stays
        let all = errors.join("\n");
        for want in ["tidak.ada", "ctrl+x"] {
            assert!(all.contains(want), "{want}: {all}");
        }
        if cfg!(target_os = "macos") {
            assert_eq!(key("term.clear"), ""); // default Cmd+K loses
            assert!(all.contains(&format!("bentrok: {}", app("Cmd+K"))), "{all}");
        } else {
            // FR-98: clear has its own Linux default (Cmd+K is Messages compose there), so nothing clashes
            assert_eq!(key("term.clear"), app("Cmd+L"), "{all}");
        }
    }

    /// TECH 20: every shortcut has a label in both languages (menu and Settings > Shortcuts)
    #[test]
    fn shortcut_labels_in_both_languages() {
        for lang in ["en", "id"] {
            let (items, errors) = super::resolve_keys(&serde_json::Map::new(), lang);
            assert!(errors.is_empty(), "{errors:?}");
            for (id, label, _) in items {
                assert!(!label.is_empty(), "{lang} {id}");
            }
        }
        assert_eq!(super::i18n::tr("en", "pane.split.right"), "Split Right");
        assert_eq!(super::i18n::tr("id", "pane.split.right"), "Split ke Kanan");
    }

    #[test]
    fn model_choices_allowed_on_ui_channel() {
        assert!(super::ALLOWED.contains(&"models.list"));
        assert!(super::ALLOWED.contains(&"md.read"));
        assert!(super::ALLOWED.contains(&"md.write"));
        assert!(super::ALLOWED.contains(&"dir.list"));
    }

    /// FR-112, FR-113: only regular Markdown or supported code/text files from Finder; the rest is counted, not opened
    #[test]
    fn finder_hanya_md_biasa() {
        let d = std::env::temp_dir().join(format!("gembala-finder-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("folder.md")).unwrap();
        for f in ["a.md", "b.MARKDOWN", "c.sql", "d.TXT", ".env", "img.png", "md"] {
            std::fs::write(d.join(f), "x").unwrap();
        }
        let (ok, skipped) = super::sort_opened(["a.md", "c.sql", "b.MARKDOWN", "d.TXT", ".env", "img.png", "folder.md", "hilang.md", "md"].map(|f| d.join(f)));
        assert_eq!(ok, [d.join("a.md"), d.join("c.sql"), d.join("b.MARKDOWN"), d.join("d.TXT")].map(|p| p.to_string_lossy().into_owned()));
        assert_eq!(skipped, 5);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn url_ok_hanya_http() {
        assert!(super::url_ok("https://github.com/AHanif52/gembala"));
        assert!(super::url_ok("http://localhost:1420/"));
        assert!(super::url_ok("mailto:a@example.com"));
        for bad in ["javascript:alert(1)", "file:///etc/passwd", "ssh://x", "https://a b", "https://x\n-a", "HTTPS://x", "mailto:a b@example.com", "mailto:a@example.com\n"] {
            assert!(!super::url_ok(bad), "{bad}");
        }
    }

    /// The "Open" button (Settings > Security) must not open folders outside the Gembala config folder.
    #[test]
    fn reveal_hanya_folder_di_sebelah_config() {
        assert_eq!(super::reveal_target("/u/Library/Application Support/Gembala/config.toml", "audit").unwrap(), std::path::Path::new("/u/Library/Application Support/Gembala/audit"));
        for bad in ["..", "../../etc", "/etc", "audit/../../..", "Audit"] {
            assert!(super::reveal_target("/u/cfg/config.toml", bad).is_err(), "{bad}");
        }
    }

    /// FR-114: a host pane id = slot × SLOT + its id there, both ways, nested too.
    #[test]
    fn id_pane_host_dikodekan_per_slot() {
        let mut ev = json!({"event": "pane.output", "params": {"pane": 7, "data": "x"}});
        super::map_panes(&mut ev, 3, true);
        assert_eq!(ev["params"]["pane"], 3_000_007);
        let mut req = json!({"pane": 3_000_007, "text": "ls"});
        super::map_panes(&mut req, 3, false);
        assert_eq!(req, json!({"pane": 7, "text": "ls"}));
        // nested ids and "no pane" (0); non-numeric "pane" values stay
        let mut r = json!({"closes": [{"from_pane": 2, "to_pane": 0}], "pane": "nama"});
        super::map_panes(&mut r, 1, true);
        assert_eq!(r, json!({"closes": [{"from_pane": 1_000_002, "to_pane": 0}], "pane": "nama"}));
    }

    /// FR-114: client map returns `host_not_connected` for missing or dead hosts and tags events with `host`.
    #[test]
    fn peta_klien_host_dan_tag_event() {
        let mut map = std::collections::HashMap::new();
        assert_eq!(super::get_host(&map, "devbox").err().as_deref(), Some("host_not_connected"));

        let live = std::sync::Arc::new(super::daemon::Client::dummy_for_test(true));
        let dead = std::sync::Arc::new(super::daemon::Client::dummy_for_test(false));
        map.insert("devbox".into(), live);
        map.insert("stale".into(), dead);

        assert!(super::get_host(&map, "devbox").is_ok());
        assert_eq!(super::get_host(&map, "stale").err().as_deref(), Some("host_not_connected"));

        assert_eq!(super::tag_host(json!({"event": "pane.output", "pane": 1}), "local"), json!({"event": "pane.output", "pane": 1, "host": "local"}));
        assert_eq!(super::tag_host(json!({"event": "daemon.lost"}), "devbox"), json!({"event": "daemon.lost", "host": "devbox"}));
        for m in ["pair.list", "pair.approve", "pair.reject", "pair.remove"] {
            assert!(super::ALLOWED.contains(&m), "{m}");
        }
    }
}
