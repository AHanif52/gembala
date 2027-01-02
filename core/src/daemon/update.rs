//! FR-82: is there a newer Gembala? One GET to GitHub's latest release when the daemon starts and every 6 hours, only
//! while `[update] check` is on (or when the user presses "Cek sekarang"). No user data is sent; nothing is downloaded or
//! installed: the UI shows the version and the `brew upgrade` command, the user runs it.

use super::*;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

const URL: &str = "https://api.github.com/repos/AHanif52/gembala/releases/latest";
const EVERY: Duration = Duration::from_secs(6 * 3600);
const NOTES_MAX: usize = 1500;

pub fn start(st: &Arc<State>) {
    let st = st.clone();
    thread::spawn(move || {
        loop {
            if on(&st) {
                check(&st);
            }
            thread::sleep(EVERY);
        }
    });
}

fn on(st: &State) -> bool {
    st.config.lock().unwrap()["values"]["update"]["check"].as_bool().unwrap_or(true)
}

/// last result + the switch; `latest` absent = never checked (or every check failed)
pub fn status(st: &State) -> Value {
    let mut v = st.update.lock().unwrap().clone();
    if !v.is_object() {
        v = json!({});
    }
    v["check"] = json!(on(st));
    // pen 332: the phone app of that release, as a code for the phone's camera
    if let Some(url) = v["apk"].as_str().map(String::from) {
        v["apk"] = json!({"url": url, "qr": mobile::qr_rows(&url)});
    }
    // FR-81: installed by Homebrew = the card shows `brew upgrade gembala`, otherwise the source steps
    v["brew"] = json!(["/opt/homebrew/Caskroom/gembala", "/usr/local/Caskroom/gembala"].iter().any(|p| std::path::Path::new(p).exists()));
    v
}

/// "Cek sekarang": in the background, the result comes as `update.changed` (a UI request never waits on the network)
pub fn check_now(st: &Arc<State>) {
    let st = st.clone();
    thread::spawn(move || check(&st));
}

fn check(st: &State) {
    // -4: IPv6 to GitHub/Telegram hangs on some networks (FR-80); the URL is fixed, nothing from the user goes in argv
    let out = Command::new(crate::os::curl())
        .args(["-4fsSL", "--max-time", "15", "-H", "Accept: application/vnd.github+json", "-H", &format!("User-Agent: gembala/{}", env!("CARGO_PKG_VERSION")), URL])
        .output();
    let at = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or_default();
    let parsed = out.ok().filter(|o| o.status.success()).and_then(|o| serde_json::from_slice::<Value>(&o.stdout).ok()).and_then(|r| release(&r));
    let listed = parsed.is_some();
    let parsed = parsed.or_else(redirect);
    {
        let mut cur = st.update.lock().unwrap();
        match parsed {
            Some(mut r) => {
                r["at"] = json!(at);
                // the redirect doesn't list files: what the same release was seen to hold still stands
                if !listed && cur["latest"] == r["latest"] && cur["apk"].is_string() {
                    r["apk"] = cur["apk"].clone();
                }
                *cur = r;
            }
            // offline or GitHub down: stay quiet, keep what was known (BRD FR-82)
            None if cur.is_object() => cur["failed_at"] = json!(at),
            None => *cur = json!({"failed_at": at}),
        }
    }
    let ev = line(json!({"event": "update.changed", "params": status(st)}));
    super::ui_broadcast(st, &ev);
}

/// The API allows 60 calls an hour per IP without a token (9 Nov: an office IP ran out, 403): the web page
/// `releases/latest` redirects to `releases/tag/v<x>` with no such limit. Version only, no notes.
fn redirect() -> Option<Value> {
    let out = Command::new(crate::os::curl()).args(["-4sSI", "--max-time", "15", "https://github.com/AHanif52/gembala/releases/latest"]).output().ok()?;
    let head = String::from_utf8_lossy(&out.stdout);
    let url = head.lines().find_map(|l| l.split_once(':').filter(|(k, _)| k.eq_ignore_ascii_case("location")).map(|(_, v)| v.trim().to_string()))?;
    let tag = url.rsplit_once("/releases/tag/")?.1;
    release(&json!({"tag_name": tag, "html_url": url}))
}

/// GitHub release JSON → what the UI shows. The text comes from the network: version must look like a version, the
/// link must point at this repo's releases, notes are plain text (the UI never renders them as HTML)
fn release(r: &Value) -> Option<Value> {
    let tag = r["tag_name"].as_str()?.trim_start_matches('v');
    if tag.is_empty() || tag.len() > 20 || !tag.chars().all(|c| c.is_ascii_digit() || c == '.') {
        return None;
    }
    let url = r["html_url"].as_str().filter(|u| u.starts_with("https://github.com/AHanif52/gembala/releases/")).unwrap_or("https://github.com/AHanif52/gembala/releases");
    let notes: String = r["body"].as_str().unwrap_or_default().chars().take(NOTES_MAX).collect();
    let mut v = json!({"latest": tag, "published": r["published_at"].as_str().unwrap_or_default(), "url": url, "notes": notes});
    // the APK comes from its own job (release.yml, TECH 74.7), later than the release or not at all: offered only once
    // GitHub lists it as uploaded, and the link is built here
    let apk = format!("gembala-mobile-{tag}-arm64.apk");
    if r["assets"].as_array().is_some_and(|a| a.iter().any(|f| f["name"] == apk.as_str() && f["state"] == "uploaded")) {
        v["apk"] = json!(format!("https://github.com/AHanif52/gembala/releases/download/v{tag}/{apk}"));
    }
    Some(v)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// network: `cargo test -p gembala redirect_asli -- --ignored`
    #[test]
    #[ignore]
    fn redirect_asli() {
        let r = redirect().expect("redirect");
        assert!(r["latest"].as_str().is_some_and(|v| !v.is_empty()), "{r}");
    }

    #[test]
    fn rilis_dari_github() {
        let r = json!({"tag_name": "v0.1.1", "html_url": "https://github.com/AHanif52/gembala/releases/tag/v0.1.1", "published_at": "2026-11-10T02:00:00Z", "body": "- Notif update"});
        assert_eq!(release(&r), Some(json!({"latest": "0.1.1", "published": "2026-11-10T02:00:00Z", "url": "https://github.com/AHanif52/gembala/releases/tag/v0.1.1", "notes": "- Notif update"})));
        // the phone app: only under its exact name and only once uploaded
        let with = |name: &str, state: &str| release(&json!({"tag_name": "v0.2.0", "assets": [{"name": name, "state": state, "browser_download_url": "https://evil.example/x"}]})).unwrap()["apk"].clone();
        assert_eq!(with("gembala-mobile-0.2.0-arm64.apk", "uploaded"), "https://github.com/AHanif52/gembala/releases/download/v0.2.0/gembala-mobile-0.2.0-arm64.apk");
        assert!(with("gembala-mobile-0.2.0-arm64.apk", "starter").is_null() && with("gembala-mobile-0.1.9-arm64.apk", "uploaded").is_null());
        // a tag that isn't a version, or a link to somewhere else, isn't taken as is
        assert_eq!(release(&json!({"tag_name": "v1; rm -rf ~"})), None);
        assert_eq!(release(&json!({"tag_name": "0.2.0", "html_url": "https://evil.example/x"})).unwrap()["url"], "https://github.com/AHanif52/gembala/releases");
    }
}
