//! FR-123: Gembala Mobile. This side holds the phone's key and the encrypted connection (crate `link`, the same code the
//! daemon runs); the webview only sees messages, never a key. One machine is connected at a time.

mod vault;
mod vpn;

use gembala_link as link;
use serde_json::{Value, json};
use std::net::{Shutdown, TcpStream, ToSocketAddrs};
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager, State};

/// largest message a machine may send (a masked diff is capped at 200 KB there)
const MSG_MAX: usize = 4 << 20;

#[derive(Default)]
struct Net {
    /// the live connection; a newer one makes an older reader's events stale
    conn: AtomicU64,
    out: Mutex<Option<(u64, link::Tx, TcpStream)>>,
    /// serializes reads and writes of machines.json
    file: Mutex<()>,
}

impl Net {
    fn write(&self, v: &Value) -> Result<(), String> {
        let mut g = self.out.lock().unwrap();
        let (_, tx, sock) = g.as_mut().ok_or("offline")?;
        tx.send(sock, &v.to_string()).map_err(|_| "offline".into())
    }

    fn hang_up(&self) -> u64 {
        if let Some((_, _, s)) = self.out.lock().unwrap().take() {
            let _ = s.shutdown(Shutdown::Both);
        }
        self.conn.fetch_add(1, Ordering::SeqCst) + 1
    }
}

fn dir(app: &AppHandle) -> Result<PathBuf, String> {
    let d = app.path().app_data_dir().map_err(|_| "io")?;
    std::fs::create_dir_all(&d).map_err(|_| "io")?;
    Ok(d)
}

/// `[{id, name, host, port, key}]`; `key` is the machine's public key
fn load(app: &AppHandle) -> Vec<Value> {
    dir(app).ok().and_then(|d| std::fs::read(d.join("machines.json")).ok()).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

fn save(app: &AppHandle, m: &[Value]) -> Result<(), String> {
    let d = dir(app)?;
    let tmp = d.join("machines.json.tmp");
    std::fs::write(&tmp, json!(m).to_string()).and_then(|()| std::fs::rename(&tmp, d.join("machines.json"))).map_err(|_| "io".into())
}

/// This phone's key, made on first use and kept sealed by the system's key store (`vault`)
fn my_key(app: &AppHandle) -> Result<Vec<u8>, String> {
    let f = dir(app)?.join("key");
    if let Ok(b) = std::fs::read(&f) {
        return vault::open(&b).ok_or_else(|| "key_lost".into());
    }
    let (k, _) = link::keypair().map_err(|_| "io")?;
    std::fs::write(&f, vault::seal(&k).ok_or("no_keystore")?).map_err(|_| "io")?;
    Ok(k)
}

fn dial(app: &AppHandle, host: &str, port: u16, key: &[u8]) -> Result<(link::Link, TcpStream), String> {
    let at = (host, port).to_socket_addrs().ok().and_then(|mut a| a.next()).ok_or("unreachable")?;
    let mut s = TcpStream::connect_timeout(&at, Duration::from_secs(8)).map_err(|_| "unreachable")?;
    let _ = s.set_nodelay(true);
    let _ = s.set_read_timeout(Some(Duration::from_secs(10)));
    let _ = s.set_write_timeout(Some(Duration::from_secs(10)));
    // a machine with another key can't finish the handshake: whoever answers there isn't the one that was paired
    let l = link::connect(&mut s, &my_key(app)?, key).map_err(|_| "unreachable")?;
    Ok((l, s))
}

/// Reads until the connection ends; every message goes to the webview as `link` {conn, msg}
fn pump(app: AppHandle, conn: u64, mut rx: link::Rx, mut s: TcpStream, quiet: Duration, paired: Option<Value>) {
    let _ = s.set_read_timeout(Some(quiet));
    std::thread::spawn(move || {
        let net = app.state::<Net>();
        let live = |n: &Net| n.conn.load(Ordering::SeqCst) == conn;
        while let Ok(t) = rx.recv(&mut s, MSG_MAX) {
            let Ok(mut v) = serde_json::from_str::<Value>(&t) else { break };
            if !live(&net) {
                return;
            }
            if v["event"] == "paired" && v["params"]["ok"] == true && let Some(m) = &paired {
                let _g = net.file.lock().unwrap();
                let mut all = load(&app);
                // the same machine again replaces its old entry
                all.retain(|x| x["key"] != m["key"]);
                all.push(m.clone());
                v["params"] = json!({"ok": save(&app, &all).is_ok(), "id": m["id"]});
            }
            let _ = app.emit("link", json!({"conn": conn, "msg": v}));
        }
        if live(&net) {
            *net.out.lock().unwrap() = None;
            let _ = app.emit("link", json!({"conn": conn, "msg": {"event": "closed"}}));
        }
    });
}

#[tauri::command(async)]
fn machines(app: AppHandle) -> Vec<Value> {
    load(&app).iter().map(|m| json!({"id": m["id"], "name": m["name"], "host": m["host"]})).collect()
}

/// Scanned or pasted code: connect, show the code, hand back the four words. Saved only when the machine says `paired`.
#[tauri::command(async)]
fn pair(app: AppHandle, net: State<Net>, url: String, name: String) -> Result<Value, String> {
    let inv = link::Invite::parse(&url).ok_or("bad_link")?;
    let conn = net.hang_up();
    let (mut l, mut s) = dial(&app, &inv.host, inv.port, &inv.key)?;
    l.tx.send(&mut s, &json!({"method": "pair", "params": {"code": inv.code, "name": name}}).to_string()).map_err(|_| "unreachable")?;
    let key = link::encode(&inv.key);
    let m = json!({"id": key[..16], "name": inv.name, "host": inv.host, "port": inv.port, "key": key});
    let words = l.words;
    *net.out.lock().unwrap() = Some((conn, l.tx, s.try_clone().map_err(|_| "io")?));
    pump(app, conn, l.rx, s, Duration::from_secs(300), Some(m));
    Ok(json!({"conn": conn, "words": words, "name": inv.name}))
}

#[tauri::command(async)]
fn connect(app: AppHandle, net: State<Net>, id: String, lang: String) -> Result<u64, String> {
    let m = load(&app).into_iter().find(|m| m["id"] == id.as_str()).ok_or("not_paired")?;
    let conn = net.hang_up();
    let key = m["key"].as_str().and_then(link::decode).ok_or("not_paired")?;
    let (mut l, mut s) = dial(&app, m["host"].as_str().unwrap_or_default(), m["port"].as_u64().and_then(|p| u16::try_from(p).ok()).unwrap_or(0), &key)?;
    l.tx.send(&mut s, &json!({"method": "hello", "params": {"proto": 1, "lang": lang}}).to_string()).map_err(|_| "unreachable")?;
    if net.conn.load(Ordering::SeqCst) != conn {
        return Err("stale".into());
    }
    *net.out.lock().unwrap() = Some((conn, l.tx, s.try_clone().map_err(|_| "io")?));
    // the webview pings every 15 seconds and each ping is answered
    pump(app, conn, l.rx, s, Duration::from_secs(40), None);
    Ok(conn)
}

#[tauri::command(async)]
fn send(net: State<Net>, msg: Value) -> Result<(), String> {
    net.write(&msg)
}

#[tauri::command(async)]
fn hang_up(net: State<Net>) {
    net.hang_up();
}

#[tauri::command(async)]
fn forget(app: AppHandle, net: State<Net>, id: String) -> Result<(), String> {
    let _g = net.file.lock().unwrap();
    let mut all = load(&app);
    all.retain(|m| m["id"] != id.as_str());
    save(&app, &all)
}

/// TECH 79.9: "tailnet", "other", "none", or "unknown" when the system won't list its interfaces
#[tauri::command(async)]
fn vpn() -> &'static str {
    vpn::up().map_or("unknown", |i| vpn::kind(&i))
}

#[tauri::command(async)]
fn open_tailscale() -> bool {
    vpn::open_tailscale()
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let b = tauri::Builder::default().plugin(tauri_plugin_opener::init()).manage(Net::default());
    #[cfg(mobile)]
    let b = b.plugin(tauri_plugin_barcode_scanner::init()).plugin(tauri_plugin_biometric::init());
    b.invoke_handler(tauri::generate_handler![machines, pair, connect, send, hang_up, forget, vpn, open_tailscale])
        .run(tauri::generate_context!())
        .expect("error while running Gembala Mobile");
}
