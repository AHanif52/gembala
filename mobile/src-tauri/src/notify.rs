//! FR-123 (14), TECH 79.8: notices on the phone without Telegram. Off by default. For each machine the user picked
//! this side keeps one more connection that asks for notices only, and shows them with the system's own notification
//! tray; nothing goes through a server. The webview plays no part: it may be asleep while the app is in the background.

use crate::{dial, link, load};
use serde_json::{Value, json};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;
use tauri::AppHandle;

/// a settings change starts new watchers; the old ones see another number and end
static GEN: AtomicU64 = AtomicU64::new(0);
/// the daemon hangs up a notice connection after 10 quiet minutes
const PING: Duration = Duration::from_secs(240);
/// pen A309: the last one starts off
const KINDS: [&str; 4] = ["blocked", "ask", "done", "limit"];

fn file(app: &AppHandle) -> Option<std::path::PathBuf> {
    Some(crate::dir(app).ok()?.join("notify.json"))
}

/// `{on, machines: [id], kinds: [..], hide, lang}`; anything missing or odd reads as off
pub fn get(app: &AppHandle) -> Value {
    let v: Value = file(app).and_then(|f| std::fs::read(f).ok()).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or(Value::Null);
    let list = |k: &str| v[k].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect::<Vec<_>>()).unwrap_or_default();
    json!({
        "on": v["on"] == true,
        "machines": list("machines"),
        "kinds": if v["kinds"].is_array() { list("kinds").into_iter().filter(|k| KINDS.contains(&k.as_str())).collect::<Vec<_>>() } else { KINDS[..3].iter().map(|k| k.to_string()).collect() },
        // hidden on the lock screen unless the user said otherwise
        "hide": v["hide"] != false,
        "lang": if v["lang"] == "en" { "en" } else { "id" },
        "allowed": sys::allowed(),
    })
}

pub fn set(app: &AppHandle, v: &Value) -> Result<Value, String> {
    let f = file(app).ok_or("io")?;
    std::fs::write(&f, json!({"on": v["on"] == true, "machines": v["machines"], "kinds": v["kinds"], "hide": v["hide"] != false, "lang": v["lang"]}).to_string()).map_err(|_| "io")?;
    if v["on"] == true && !sys::allowed() {
        sys::ask();
    }
    start(app);
    Ok(get(app))
}

/// Called at app start and after every change
pub fn start(app: &AppHandle) {
    let me = GEN.fetch_add(1, Ordering::SeqCst) + 1;
    let cfg = get(app);
    let ids: Vec<String> = cfg["machines"].as_array().into_iter().flatten().filter_map(|m| m.as_str().map(String::from)).collect();
    let machines: Vec<Value> = load(app).into_iter().filter(|m| cfg["on"] == true && ids.iter().any(|i| m["id"] == i.as_str())).collect();
    sys::keep_alive(machines.len(), cfg["lang"] == "id");
    for m in machines {
        let (app, cfg) = (app.clone(), cfg.clone());
        std::thread::spawn(move || {
            let mut wait = 5;
            while GEN.load(Ordering::SeqCst) == me {
                if watch(&app, &m, &cfg, me).is_some() {
                    wait = 5;
                }
                // ponytail: a fixed ladder up to 5 minutes; the system's network callback if battery use says so
                for _ in 0..wait {
                    if GEN.load(Ordering::SeqCst) != me {
                        return;
                    }
                    std::thread::sleep(Duration::from_secs(1));
                }
                wait = (wait * 2).min(300);
            }
        });
    }
}

/// One connection's life. `Some` = it got as far as hello, so the next try starts soon again.
fn watch(app: &AppHandle, m: &Value, cfg: &Value, me: u64) -> Option<()> {
    let key = m["key"].as_str().and_then(link::decode)?;
    let port = m["port"].as_u64().and_then(|p| u16::try_from(p).ok())?;
    let (mut l, mut s) = dial(app, m["host"].as_str()?, port, &key).ok()?;
    l.tx.send(&mut s, &json!({"method": "hello", "params": {"proto": 1, "lang": cfg["lang"], "only": "notices", "notify": cfg["kinds"]}}).to_string()).ok()?;
    // wakes twice a minute to see a settings change (turned off = quiet within 30 s), pings every 4 minutes
    s.set_read_timeout(Some(Duration::from_secs(30))).ok()?;
    let mut pinged = std::time::Instant::now();
    let machine = m["name"].as_str().unwrap_or_default();
    let tag = m["id"].as_str().unwrap_or_default();
    while GEN.load(Ordering::SeqCst) == me {
        let v: Value = match l.rx.recv(&mut s, 64 * 1024) {
            Ok(t) => serde_json::from_str(&t).ok()?,
            // quiet for a while: say we are still here
            Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => {
                if pinged.elapsed() >= PING {
                    l.tx.send(&mut s, &json!({"id": 0, "method": "ping"}).to_string()).ok()?;
                    pinged = std::time::Instant::now();
                }
                continue;
            }
            Err(_) => return Some(()),
        };
        if v["error"].is_string() {
            // removed on that machine, or another version: trying again every few seconds helps nobody
            std::thread::sleep(Duration::from_secs(60));
            return None;
        }
        let p = &v["params"];
        let pane = p["pane"].as_u64().unwrap_or(0);
        if v["event"] == "notice" {
            let id = cfg["lang"] == "id";
            let (title, text, public) = words(p, machine, id);
            if sys::show(&slot(tag, pane, p["kind"] == "limit"), pane, &title, &text, (cfg["hide"] != false).then_some((public.as_str(), unlock(p, id)))) {
                // only a notice that is really on the screen stops the bot's message
                l.tx.send(&mut s, &json!({"method": "notice_ok", "params": {"n": p["n"]}}).to_string()).ok()?;
            }
        } else if v["event"] == "notice_gone" {
            sys::gone(&slot(tag, pane, false));
        }
    }
    Some(())
}

/// The notice's place in the tray: a new one replaces the one in its place. A limit has its own, because the permission
/// notice of the same pane is taken back at the same moment (`notice_gone`), in either order.
fn slot(machine: &str, pane: u64, limit: bool) -> String {
    format!("{machine}:{pane}{}", if limit { ":limit" } else { "" })
}

/// The notice the user tapped, once: its `slot`, so `"<machine id>:<pane>"` first
pub fn take() -> Option<String> {
    sys::take()
}

/// (title, body, what the lock screen may show): the public line names the agent and the kind, never the content
fn words(p: &Value, machine: &str, id: bool) -> (String, String, String) {
    let kind = match (p["kind"].as_str().unwrap_or_default(), id) {
        ("blocked", true) => "butuh izin",
        ("blocked", false) => "needs permission",
        ("ask", true) => "nanya",
        ("ask", false) => "has a question",
        ("done", true) => "selesai",
        ("limit", true) => "kena limit",
        (_, true) => "ada kabar",
        ("done", false) => "is done",
        ("limit", false) => "hit its limit",
        (_, false) => "has news",
    };
    // the machine sends when the limit lifts; the hour is written in this phone's own clock
    let back = p["reset_at"].as_i64().and_then(clock).map(|c| if id { format!("Bisa lagi jam {c}") } else { format!("Back at {c}") });
    let clean = |s: &str, n: usize| s.chars().filter(|c| !c.is_control()).take(n).collect::<String>();
    let name = clean(p["name"].as_str().unwrap_or("agent"), 60);
    let public = format!("{name} {kind}");
    (format!("{public} · {}", clean(machine, 40)), back.unwrap_or_else(|| clean(p["text"].as_str().unwrap_or_default(), 200)), public)
}

/// Pen A308: the lock screen's second line says what unlocking gives, never the content itself
fn unlock(p: &Value, id: bool) -> &'static str {
    match (p["kind"].as_str(), id) {
        (Some("blocked" | "ask"), true) => "Buka kunci HP buat lihat isinya dan jawab.",
        (Some("blocked" | "ask"), false) => "Unlock to see it and answer.",
        (_, true) => "Buka kunci HP buat lihat isinya.",
        (_, false) => "Unlock to see it.",
    }
}

/// `HH:MM` in the phone's time zone
fn clock(at: i64) -> Option<String> {
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    (!unsafe { libc::localtime_r(&(at as libc::time_t), &mut tm) }.is_null()).then(|| format!("{:02}:{:02}", tm.tm_hour, tm.tm_min))
}

#[cfg(target_os = "android")]
mod sys {
    use crate::vault::with;
    use jni::objects::{JObject, JValue};
    use jni::{JNIEnv, errors::Result};

    const CHANNEL: &str = "kabar";
    const PERMISSION: &str = "android.permission.POST_NOTIFICATIONS";

    fn ctx<'a>() -> JObject<'a> {
        unsafe { JObject::from_raw(ndk_context::android_context().context().cast()) }
    }

    fn manager<'a>(env: &mut JNIEnv<'a>) -> Result<JObject<'a>> {
        let name = env.new_string("notification")?;
        env.call_method(ctx(), "getSystemService", "(Ljava/lang/String;)Ljava/lang/Object;", &[(&name).into()])?.l()
    }

    pub fn allowed() -> bool {
        with(|env| {
            let p = env.new_string(PERMISSION)?;
            Ok(env.call_method(ctx(), "checkSelfPermission", "(Ljava/lang/String;)I", &[(&p).into()])?.i()? == 0)
        })
        .unwrap_or(false)
    }

    /// The system's own question; only an Activity may put it, so `MainActivity` does (`onNewIntent`). It shows once,
    /// after that the user changes it in the phone's settings.
    pub fn ask() {
        with(|env| {
            let pm = env.call_method(ctx(), "getPackageManager", "()Landroid/content/pm/PackageManager;", &[])?.l()?;
            let pkg = env.call_method(ctx(), "getPackageName", "()Ljava/lang/String;", &[])?.l()?;
            let open = env.call_method(&pm, "getLaunchIntentForPackage", "(Ljava/lang/String;)Landroid/content/Intent;", &[(&pkg).into()])?.l()?;
            let (k, v) = (env.new_string("ask")?, env.new_string(PERMISSION)?);
            env.call_method(&open, "putExtra", "(Ljava/lang/String;Ljava/lang/String;)Landroid/content/Intent;", &[(&k).into(), (&v).into()])?;
            env.call_method(ctx(), "startActivity", "(Landroid/content/Intent;)V", &[(&open).into()])?;
            Ok(())
        });
    }

    fn built<'a>(env: &mut JNIEnv<'a>, title: &str, text: &str) -> Result<JObject<'a>> {
        let (ch, t, x) = (env.new_string(CHANNEL)?, env.new_string(title)?, env.new_string(text)?);
        let b = env.new_object("android/app/Notification$Builder", "(Landroid/content/Context;Ljava/lang/String;)V", &[(&ctx()).into(), (&ch).into()])?;
        // the launcher icon would show as a plain white block here: Android keeps only the shape
        let (name, kind) = (env.new_string("ic_mark")?, env.new_string("drawable")?);
        let pkg = env.call_method(ctx(), "getPackageName", "()Ljava/lang/String;", &[])?.l()?;
        let res = env.call_method(ctx(), "getResources", "()Landroid/content/res/Resources;", &[])?.l()?;
        let icon = env.call_method(&res, "getIdentifier", "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)I", &[(&name).into(), (&kind).into(), (&pkg).into()])?.i()?;
        let sig = "(Ljava/lang/CharSequence;)Landroid/app/Notification$Builder;";
        env.call_method(&b, "setSmallIcon", "(I)Landroid/app/Notification$Builder;", &[JValue::Int(icon)])?;
        env.call_method(&b, "setContentTitle", sig, &[(&t).into()])?;
        env.call_method(&b, "setContentText", sig, &[(&x).into()])?;
        env.call_method(&b, "setAutoCancel", "(Z)Landroid/app/Notification$Builder;", &[JValue::Bool(1)])?;
        Ok(b)
    }

    /// True = handed to the system with the permission in place
    pub fn show(tag: &str, pane: u64, title: &str, text: &str, public: Option<(&str, &str)>) -> bool {
        if !allowed() {
            return false;
        }
        with(|env| {
            let nm = manager(env)?;
            let (id, name) = (env.new_string(CHANNEL)?, env.new_string("Gembala")?);
            // 4 = IMPORTANCE_HIGH: it may make a sound and peek; making a channel that exists changes nothing
            let ch = env.new_object("android/app/NotificationChannel", "(Ljava/lang/String;Ljava/lang/CharSequence;I)V", &[(&id).into(), (&name).into(), JValue::Int(4)])?;
            env.call_method(&nm, "createNotificationChannel", "(Landroid/app/NotificationChannel;)V", &[(&ch).into()])?;
            let b = built(env, title, text)?;
            if let Some((p, sub)) = public {
                // 0 = VISIBILITY_PRIVATE: the lock screen shows the public version only
                let pb = built(env, p, sub)?;
                let pn = env.call_method(&pb, "build", "()Landroid/app/Notification;", &[])?.l()?;
                env.call_method(&b, "setVisibility", "(I)Landroid/app/Notification$Builder;", &[JValue::Int(0)])?;
                env.call_method(&b, "setPublicVersion", "(Landroid/app/Notification;)Landroid/app/Notification$Builder;", &[(&pn).into()])?;
            }
            // a tap opens the app on that pane: `MainActivity` keeps the extra, `take` hands it to the page
            let pm = env.call_method(ctx(), "getPackageManager", "()Landroid/content/pm/PackageManager;", &[])?.l()?;
            let pkg = env.call_method(ctx(), "getPackageName", "()Ljava/lang/String;", &[])?.l()?;
            let open = env.call_method(&pm, "getLaunchIntentForPackage", "(Ljava/lang/String;)Landroid/content/Intent;", &[(&pkg).into()])?.l()?;
            let (k, v) = (env.new_string("open")?, env.new_string(tag)?);
            env.call_method(&open, "putExtra", "(Ljava/lang/String;Ljava/lang/String;)Landroid/content/Intent;", &[(&k).into(), (&v).into()])?;
            // 0x0400_0000 = FLAG_IMMUTABLE, 0x0800_0000 = FLAG_UPDATE_CURRENT. One request code per notice: with the same
            // code the system would hand every notice the newest one's pane.
            // ponytail: the code is the tag's bytes summed with the pane, so two machines can collide on a pane number; then
            // the older notice opens the newer one's pane. A real hash if that is ever seen.
            let code = tag.bytes().fold(pane as i32, |a, b| a.wrapping_mul(31).wrapping_add(i32::from(b)));
            let pi = env.call_static_method("android/app/PendingIntent", "getActivity", "(Landroid/content/Context;ILandroid/content/Intent;I)Landroid/app/PendingIntent;", &[(&ctx()).into(), JValue::Int(code), (&open).into(), JValue::Int(0x0c00_0000)])?.l()?;
            env.call_method(&b, "setContentIntent", "(Landroid/app/PendingIntent;)Landroid/app/Notification$Builder;", &[(&pi).into()])?;
            let n = env.call_method(&b, "build", "()Landroid/app/Notification;", &[])?.l()?;
            let tag = env.new_string(tag)?;
            env.call_method(&nm, "notify", "(Ljava/lang/String;ILandroid/app/Notification;)V", &[(&tag).into(), JValue::Int(1), (&n).into()])?;
            Ok(())
        })
        .is_some()
    }

    /// `MainActivity` writes the tapped notice into the app's own preferences; read once and cleared
    pub fn take() -> Option<String> {
        with(|env| {
            let (file, key) = (env.new_string("kabar")?, env.new_string("open")?);
            let prefs = env.call_method(ctx(), "getSharedPreferences", "(Ljava/lang/String;I)Landroid/content/SharedPreferences;", &[(&file).into(), JValue::Int(0)])?.l()?;
            let v = env.call_method(&prefs, "getString", "(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;", &[(&key).into(), (&JObject::null()).into()])?.l()?;
            if v.is_null() {
                return Ok(None);
            }
            let text: String = env.get_string(&v.into())?.into();
            let edit = env.call_method(&prefs, "edit", "()Landroid/content/SharedPreferences$Editor;", &[])?.l()?;
            env.call_method(&edit, "remove", "(Ljava/lang/String;)Landroid/content/SharedPreferences$Editor;", &[(&key).into()])?;
            env.call_method(&edit, "apply", "()V", &[])?;
            Ok(Some(text))
        })
        .flatten()
    }

    pub fn gone(tag: &str) {
        with(|env| {
            let nm = manager(env)?;
            let tag = env.new_string(tag)?;
            env.call_method(&nm, "cancel", "(Ljava/lang/String;I)V", &[(&tag).into(), JValue::Int(1)])?;
            Ok(())
        });
    }

    /// The foreground service that keeps this process (and so the connections) while the app is in the background
    pub fn keep_alive(machines: usize, id: bool) {
        with(|env| {
            let intent = env.new_object("android/content/Intent", "()V", &[])?;
            let cls = env.new_string("dev.gembala.mobile.KeepAlive")?;
            env.call_method(&intent, "setClassName", "(Landroid/content/Context;Ljava/lang/String;)Landroid/content/Intent;", &[(&ctx()).into(), (&cls).into()])?;
            if machines == 0 {
                env.call_method(ctx(), "stopService", "(Landroid/content/Intent;)Z", &[(&intent).into()])?;
                return Ok(());
            }
            let (k, v) = (env.new_string("title")?, env.new_string(if id { format!("Gembala nyambung ke {machines} mesin") } else { format!("Gembala is connected to {machines} machine(s)") })?);
            env.call_method(&intent, "putExtra", "(Ljava/lang/String;Ljava/lang/String;)Landroid/content/Intent;", &[(&k).into(), (&v).into()])?;
            env.call_method(ctx(), "startForegroundService", "(Landroid/content/Intent;)Landroid/content/ComponentName;", &[(&intent).into()])?;
            Ok(())
        });
    }
}

#[cfg(not(target_os = "android"))]
mod sys {
    // ponytail: iPhone has no build yet; there notices stay with the Telegram bot
    pub fn allowed() -> bool {
        false
    }
    pub fn ask() {}
    pub fn show(_: &str, _: u64, _: &str, _: &str, _: Option<(&str, &str)>) -> bool {
        false
    }
    pub fn take() -> Option<String> {
        None
    }
    pub fn gone(_: &str) {}
    pub fn keep_alive(_: usize, _: bool) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn taking_back_a_permission_notice_leaves_the_limit_notice() {
        assert_ne!(slot("m1", 3, true), slot("m1", 3, false));
        // the page reads machine and pane from the front of it
        assert_eq!(slot("m1", 3, true).split(':').take(2).collect::<Vec<_>>(), ["m1", "3"]);
    }

    #[test]
    fn the_lock_screen_line_never_carries_the_content() {
        let p = json!({"kind": "blocked", "name": "codex-1\n", "text": "rm -rf build\nsecret"});
        let (title, text, public) = words(&p, "vps-singapura", true);
        assert_eq!((title.as_str(), text.as_str(), public.as_str()), ("codex-1 butuh izin · vps-singapura", "rm -rf buildsecret", "codex-1 butuh izin"));
        assert_eq!((unlock(&p, true), unlock(&json!({"kind": "done"}), false)), ("Buka kunci HP buat lihat isinya dan jawab.", "Unlock to see it."));
        assert_eq!(words(&json!({"kind": "done", "name": "claude-2", "text": "3 file"}), "mac", false).2, "claude-2 is done");
        assert_eq!(words(&json!({"kind": "lain"}), "mac", true).2, "agent ada kabar");
        let (title, text, _) = words(&json!({"kind": "limit", "name": "claude-1", "text": "", "reset_at": 1_798_830_000}), "vps", false);
        assert_eq!(title, "claude-1 hit its limit · vps");
        assert!(text.starts_with("Back at ") && text.len() == 13 && text.as_bytes()[10] == b':', "{text}");
        assert_eq!(words(&json!({"kind": "limit", "name": "claude-1", "text": "", "reset_at": null}), "vps", true).1, "");
    }
}
