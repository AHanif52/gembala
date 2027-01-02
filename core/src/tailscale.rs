//! FR-124: the user's own Tailscale, driven through its CLI. Gembala reads its state and, only after the user's click,
//! adds or removes one `serve` entry: a raw TCP forward from the tailnet to this machine's loopback. Never Funnel
//! (public), never `serve reset` (the user's other entries stay), no login or key of Tailscale is read or stored.

use serde_json::{Value, json};
use std::io::Read;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

/// Fixed places only: PATH of a daemon may hold folders an agent can write to
const PLACES: &[&str] = &[
    "/Applications/Tailscale.app/Contents/MacOS/Tailscale",
    "/usr/local/bin/tailscale",
    "/opt/homebrew/bin/tailscale",
    "/usr/bin/tailscale",
    "/usr/sbin/tailscale",
];

fn cli() -> Option<PathBuf> {
    // tests put a stub here; a release build ignores it
    #[cfg(debug_assertions)]
    if let Some(p) = std::env::var_os("GEMBALA_TAILSCALE") {
        return Some(p.into()).filter(|p: &PathBuf| p.exists());
    }
    PLACES.iter().map(PathBuf::from).find(|p| p.exists())
}

/// (exit ok, stdout, stderr). `serve` waits for a browser when the tailnet hasn't allowed it yet, hence the deadline.
fn run(args: &[&str], secs: u64) -> Option<(bool, String, String)> {
    // the Mac app's binary is also its CLI, but outside a terminal (a daemon has no TERM or SHLVL) it only acts as one when told
    let mut c = Command::new(cli()?).args(args).env("TAILSCALE_BE_CLI", "1").stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().ok()?;
    let (mut o, mut e) = (c.stdout.take()?, c.stderr.take()?);
    let read = |r: &mut dyn Read| {
        let mut b = Vec::new();
        let _ = r.take(4 << 20).read_to_end(&mut b);
        String::from_utf8_lossy(&b).into_owned()
    };
    let out = thread::spawn(move || read(&mut o));
    let err = thread::spawn(move || read(&mut e));
    let end = Instant::now() + Duration::from_secs(secs);
    let ok = loop {
        match c.try_wait() {
            Ok(Some(s)) => break s.success(),
            Ok(None) if Instant::now() < end => thread::sleep(Duration::from_millis(20)),
            _ => {
                let _ = c.kill();
                let _ = c.wait();
                break false;
            }
        }
    };
    Some((ok, out.join().ok()?, err.join().ok()?))
}

/// What Settings shows: `state` = missing | stopped | login | on
pub fn status() -> Value {
    if cli().is_none() {
        return json!({"state": "missing"});
    }
    let v: Value = run(&["status", "--json"], 5).and_then(|(_, o, _)| serde_json::from_str(&o).ok()).unwrap_or(Value::Null);
    view(&v)
}

fn view(v: &Value) -> Value {
    let state = match v["BackendState"].as_str() {
        Some("Running") => "on",
        Some("NeedsLogin" | "NeedsMachineAuth") => "login",
        _ => "stopped",
    };
    if state != "on" {
        return json!({"state": state});
    }
    let name = |n: &Value| n["DNSName"].as_str().and_then(|d| d.split('.').next()).filter(|d| !d.is_empty()).or(n["HostName"].as_str()).unwrap_or_default().to_string();
    let ip = |n: &Value| n["TailscaleIPs"].as_array().into_iter().flatten().filter_map(Value::as_str).find(|i| i.contains('.')).map(String::from);
    let me = &v["Self"];
    let user = &v["User"][me["UserID"].to_string()];
    let mut peers: Vec<Value> = v["Peer"].as_object().into_iter().flatten().map(|(_, p)| {
        // Tailscale only knows the path of a peer it is talking to right now
        let path = if p["CurAddr"].as_str().is_some_and(|a| !a.is_empty()) { "direct" } else if p["Active"] == true { "relay" } else { "" };
        // seen + dns: FR-124 (3), the "add a machine" list (TECH 74.6)
        let dns = p["DNSName"].as_str().map(|d| d.trim_end_matches('.')).filter(|d| !d.is_empty());
        json!({"name": name(p), "os": p["OS"], "ip": ip(p), "online": p["Online"], "path": path, "seen": p["LastSeen"], "dns": dns, "exp": p["KeyExpiry"], "expired": p["Expired"] == true})
    }).collect();
    peers.sort_by_key(|p| (p["online"] != true, p["name"].as_str().unwrap_or_default().to_string()));
    peers.truncate(50);
    json!({"state": state, "name": name(me), "ip": ip(me), "user": user["DisplayName"].as_str().or(user["LoginName"].as_str()),
        // FR-124 (7): no KeyExpiry = the key never runs out; `Expired` is only there once it has
        "exp": me["KeyExpiry"], "expired": me["Expired"] == true, "peers": peers})
}

/// FR-124 (4), pen 146 "langsung, 18 ms": one `tailscale ping` per online peer, at most 8, side by side, 2 s each. The
/// status JSON has no latency, and its path only exists while a peer is being talked to, so the pong gives both.
/// Only while Settings > Tailscale is open (its `tailscale.check {ping}`), never in the background.
pub fn ping_peers(v: &mut Value) {
    let Some(peers) = v["peers"].as_array_mut() else { return };
    let jobs: Vec<_> = peers.iter().enumerate().filter(|(_, p)| p["online"] == true).filter_map(|(i, p)| Some((i, p["ip"].as_str()?.to_string()))).take(8)
        .map(|(i, ip)| (i, thread::spawn(move || run(&["ping", "-c", "1", "--timeout", "2s", &ip], 3).and_then(|(_, o, _)| pong(&o)))))
        .collect();
    for (i, job) in jobs {
        if let Ok(Some((path, ms))) = job.join() {
            peers[i]["path"] = json!(path);
            peers[i]["ms"] = json!(ms);
        }
    }
}

/// `pong from devbox (100.64.0.2) via 1.2.3.4:41641 in 18ms` = direct; `via DERP(sin)` or `via peer-relay(..)` = relay
/// (cmd/tailscale/cli/ping.go; the time is a Go duration rounded to ms: `18ms`, `1.234s`). Exit code is ignored: a
/// pong over DERP with `-c 1` still ends with "direct connection not established" and code 1.
fn pong(out: &str) -> Option<(&'static str, u64)> {
    let l = out.lines().find(|l| l.starts_with("pong from "))?;
    let (via, t) = l.split_once(" via ")?.1.rsplit_once(" in ")?;
    let t = t.trim();
    let ms = match t.strip_suffix("ms") {
        Some(ms) => ms.parse::<f64>().ok()?,
        None => t.strip_suffix('s')?.parse::<f64>().ok()? * 1000.0,
    };
    Some((if via.starts_with("DERP(") || via.starts_with("peer-relay(") { "relay" } else { "direct" }, ms.round() as u64))
}

/// "Buka Tailscale": the menu-bar app on a Mac; Linux has no window to open, Settings shows the command there
pub fn open_app() {
    #[cfg(target_os = "macos")]
    if let Ok(mut c) = Command::new("/usr/bin/open").args(["-a", "Tailscale"]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn() {
        thread::spawn(move || c.wait());
    }
}

/// This machine's tailnet IPv4 when Tailscale is up
pub fn ip() -> Option<String> {
    status()["ip"].as_str().map(String::from)
}

fn config() -> Option<Value> {
    let (ok, o, _) = run(&["serve", "status", "--json"], 5)?;
    ok.then(|| serde_json::from_str(&o).unwrap_or(Value::Null))
}

/// `Some(true)` = the forward to our door is in place; `Some(false)` = that port has none, or someone else's
fn forwards(cfg: &Value, port: u16) -> bool {
    cfg["TCP"][port.to_string()]["TCPForward"].as_str() == Some(&format!("127.0.0.1:{port}"))
}

pub fn served(port: u16) -> bool {
    config().is_some_and(|c| forwards(&c, port))
}

/// Port already used by another entry of the user's `serve` config
pub fn taken(port: u16) -> bool {
    config().is_some_and(|c| !c["TCP"][port.to_string()].is_null() && !forwards(&c, port))
}

pub fn serve(port: u16) -> Result<(), &'static str> {
    if served(port) {
        return Ok(());
    }
    if taken(port) {
        return Err("ts_port_taken");
    }
    let (ok, o, e) = run(&["serve", "--bg", &format!("--tcp={port}"), &format!("tcp://127.0.0.1:{port}")], 15).ok_or("ts_missing")?;
    if ok && served(port) {
        return Ok(());
    }
    let said = format!("{o}{e}").to_lowercase();
    Err(if said.contains("denied") || said.contains("operator") { "ts_denied" } else if said.contains("not enabled") || said.contains("login.tailscale.com") { "ts_serve_off" } else { "ts_failed" })
}

/// Only our own entry goes; an entry of someone else on that port stays
pub fn unserve(port: u16) {
    if served(port) {
        run(&["serve", &format!("--tcp={port}"), "off"], 15);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_view_and_paths() {
        assert_eq!(view(&json!({"BackendState": "NeedsLogin"})), json!({"state": "login"}));
        assert_eq!(view(&Value::Null), json!({"state": "stopped"}));
        let v = view(&json!({"BackendState": "Running",
            "Self": {"DNSName": "mac-kantor.x.ts.net.", "TailscaleIPs": ["100.64.0.1", "fd7a::1"], "UserID": 7},
            "User": {"7": {"DisplayName": "Raka", "LoginName": "raka@example.com"}},
            "Peer": {"a": {"HostName": "Pixel", "DNSName": "", "OS": "android", "Online": false, "Relay": "sin", "LastSeen": "2026-12-31T10:00:00Z"},
                     "b": {"DNSName": "devbox.x.ts.net.", "OS": "linux", "Online": true, "CurAddr": "1.2.3.4:5", "TailscaleIPs": ["100.64.0.2"]},
                     "c": {"DNSName": "zz.x.ts.net.", "OS": "linux", "Online": true, "Active": true, "CurAddr": "", "Relay": "sin"}}}));
        assert_eq!((v["state"].as_str(), v["name"].as_str(), v["ip"].as_str(), v["user"].as_str()), (Some("on"), Some("mac-kantor"), Some("100.64.0.1"), Some("Raka")));
        let p: Vec<_> = v["peers"].as_array().unwrap().iter().map(|p| (p["name"].as_str().unwrap(), p["path"].as_str().unwrap())).collect();
        assert_eq!(p, [("devbox", "direct"), ("zz", "relay"), ("Pixel", "")]);
        let d = &v["peers"][0];
        assert_eq!((d["dns"].as_str(), d["ip"].as_str()), (Some("devbox.x.ts.net"), Some("100.64.0.2")));
        assert_eq!((v["peers"][2]["dns"].clone(), v["peers"][2]["seen"].as_str()), (Value::Null, Some("2026-12-31T10:00:00Z")));
    }

    /// FR-124 (7), shapes as Tailscale 1.106 writes them: RFC 3339 UTC, and no `Expired` before the key has run out
    #[test]
    fn key_expiry_of_this_machine_and_its_peers() {
        let v = view(&json!({"BackendState": "Running",
            "Self": {"DNSName": "mac-kantor.x.ts.net.", "KeyExpiry": "2027-06-26T12:08:15Z"},
            "Peer": {"a": {"DNSName": "a.x.ts.net.", "KeyExpiry": "2027-01-10T08:00:00Z", "Expired": true},
                     "b": {"DNSName": "b.x.ts.net.", "KeyExpiry": "2027-01-10T08:00:00Z"},
                     "c": {"DNSName": "c.x.ts.net."}}}));
        let of = |n: &Value| (n["exp"].as_str().map(String::from), n["expired"].as_bool());
        assert_eq!(of(&v), (Some("2027-06-26T12:08:15Z".into()), Some(false)));
        let p: Vec<_> = v["peers"].as_array().unwrap().iter().map(of).collect();
        let jan = Some("2027-01-10T08:00:00Z".to_string());
        assert_eq!(p, [(jan.clone(), Some(true)), (jan, Some(false)), (None, Some(false))]);
    }

    /// The real Tailscale of this machine, read only: `env -i HOME=$HOME <test binary> --ignored live_status`
    #[test]
    #[ignore]
    fn live_status() {
        assert_eq!(status()["state"], "on");
        assert!(config().is_some());
    }

    #[test]
    fn pong_gives_path_and_latency() {
        assert_eq!(pong("pong from devbox (100.64.0.2) via 1.2.3.4:41641 in 18ms\n"), Some(("direct", 18)));
        assert_eq!(pong("pong from zz (100.64.0.3) via DERP(sin) in 121.6ms\ndirect connection not established\n"), Some(("relay", 122)));
        assert_eq!(pong("pong from nas (100.64.0.4) via peer-relay(1.2.3.4:7:vni:5) in 1.234s\n"), Some(("relay", 1234)));
        assert_eq!(pong("pong from box (100.64.0.5, 41641) via [fd7a::1]:41641 in 0s\n"), Some(("direct", 0)));
        assert_eq!(pong("ping \"1.2.3.4\" timed out\n"), None);
        assert_eq!(pong(""), None);
    }

    #[test]
    fn only_our_forward_counts() {
        let c = json!({"TCP": {"47600": {"TCPForward": "127.0.0.1:47600"}, "443": {"HTTPS": true}}});
        assert!(forwards(&c, 47600) && !forwards(&c, 443) && !forwards(&Value::Null, 47600));
        assert!(!forwards(&json!({"TCP": {"47600": {"TCPForward": "127.0.0.1:9"}}}), 47600));
    }
}
