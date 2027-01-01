//! Pane PTY: spawn through the login shell, read/write, resize (TECH section 6, work item 0.1).

use std::fs::File;
use std::io;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Child, Command, Stdio};

pub struct Pty {
    /// PTY master; read = pane output, write = pane input. `try_clone` for a separate read thread.
    pub master: File,
    pub child: Child,
}

fn check(rc: libc::c_int) -> io::Result<()> {
    if rc == -1 { Err(io::Error::last_os_error()) } else { Ok(()) }
}

fn winsize(rows: u16, cols: u16) -> libc::winsize {
    libc::winsize { ws_row: rows, ws_col: cols, ws_xpixel: 0, ws_ypixel: 0 }
}

/// Master and slave opened with `O_CLOEXEC` from the start: `openpty` + `fcntl` leaves a window in which another thread's
/// fork (a git call, a second pane) hands the new PTY to its child — an agent must never hold another pane's master.
fn open_pty(ws: &libc::winsize) -> io::Result<(OwnedFd, OwnedFd)> {
    // `ptsname` returns a static buffer
    static NAME: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let fd = |rc: libc::c_int| if rc == -1 { Err(io::Error::last_os_error()) } else { Ok(unsafe { OwnedFd::from_raw_fd(rc) }) };
    let master = fd(unsafe { libc::posix_openpt(libc::O_RDWR | libc::O_NOCTTY | libc::O_CLOEXEC) })?;
    check(unsafe { libc::grantpt(master.as_raw_fd()) })?;
    check(unsafe { libc::unlockpt(master.as_raw_fd()) })?;
    let name = {
        let _g = NAME.lock().unwrap_or_else(|e| e.into_inner());
        let p = unsafe { libc::ptsname(master.as_raw_fd()) };
        if p.is_null() {
            return Err(io::Error::last_os_error());
        }
        unsafe { std::ffi::CStr::from_ptr(p) }.to_owned()
    };
    let slave = fd(unsafe { libc::open(name.as_ptr(), libc::O_RDWR | libc::O_NOCTTY | libc::O_CLOEXEC) })?;
    check(unsafe { libc::ioctl(master.as_raw_fd(), libc::TIOCSWINSZ as _, ws) })?;
    Ok((master, slave))
}

// ponytail: fixed list from the observed Claude Code 2.1 session env; add a prefix when another agent turns out to pass down markers
// FR-61: `CLAUDE_CONFIG_DIR` of an app opened from another account's session must not become the pane account; accounts only come from the profile/`claude-<account>`
// Color switches too: Oh My Pi's shell tool sets `NO_COLOR=1`, so a daemon started from an agent turned every pane's
// Claude Code black and white (11 Nov). A user's own setting comes back from their rc files, panes run `$SHELL -l`.
const INHERITED_DROP: &[&str] =
    &["CLAUDECODE", "CLAUDE_CODE_", "CLAUDE_PID", "CLAUDE_EFFORT", "CLAUDE_CONFIG_DIR", "CODEX_", "OPENCODE_", "GEMBALA_", "NO_COLOR", "FORCE_COLOR", "CLICOLOR"];

/// SEC-35: session markers of the agent running Gembala (including its message socket + token) don't reach panes.
pub fn scrub_env(c: &mut Command) {
    for (k, _) in std::env::vars_os() {
        let k = k.to_string_lossy();
        if INHERITED_DROP.iter().any(|p| k.starts_with(p)) {
            c.env_remove(&*k);
        }
    }
}

/// `$SHELL`, else the account's shell from the user database (a daemon started without a login env), else `/bin/sh`
/// (zsh isn't on every Linux)
pub fn login_shell() -> String {
    std::env::var("SHELL").ok().filter(|s| !s.is_empty()).or_else(passwd_shell).unwrap_or_else(|| "/bin/sh".into())
}

fn passwd_shell() -> Option<String> {
    let pw = unsafe { libc::getpwuid(libc::getuid()) };
    let sh = unsafe { pw.as_ref().filter(|p| !p.pw_shell.is_null()).map(|p| std::ffi::CStr::from_ptr(p.pw_shell)) }?;
    Some(sh.to_str().ok()?.to_owned()).filter(|s| !s.is_empty())
}

/// Single quotes for fish: inside them only a backslash before `'` or `\` is an escape; the POSIX trick `'it'\''s'` is not understood.
pub fn fish_quote(s: &str) -> String {
    format!("'{}'", s.replace('\\', "\\\\").replace('\'', "\\'"))
}

/// FR-125 (TECH 68.2): when the host runs out of memory the kernel kills a pane's process first, never the daemon. The
/// pane shell and the agent in it inherit this value; the daemon's own stays as it was. Linux only, a no-op elsewhere.
/// For `pre_exec`: libc calls without allocation, and a failed write must not stop the pane. Raising the value needs no
/// privilege; a daemon already above 500 keeps its children at its own value.
pub fn oom_first() {
    #[cfg(target_os = "linux")]
    unsafe {
        let fd = libc::open(c"/proc/self/oom_score_adj".as_ptr(), libc::O_WRONLY | libc::O_CLOEXEC);
        if fd >= 0 {
            libc::write(fd, b"500".as_ptr().cast(), 3);
            libc::close(fd);
        }
    }
}

impl Pty {
    /// `$SHELL -l -c <cmd>`, or interactive `$SHELL -l` when `cmd` is empty.
    /// `hooks` = Gembala's startup-file folder for bash: `--rcfile` for an interactive shell, `BASH_ENV` for a `-c`
    /// command (zsh reaches the same folder through `ZDOTDIR`, set by the caller). Debian/Ubuntu `/etc/profile`
    /// replaces PATH wholesale, so a login bash would lose the daemon's folder and `gembala` with it (FR-9).
    pub fn spawn(cmd: Option<&str>, rows: u16, cols: u16, env: &[(&str, &str)], cwd: Option<&Path>, hooks: Option<&Path>) -> io::Result<Pty> {
        let (master, slave) = open_pty(&winsize(rows, cols))?;

        let shell = login_shell();
        let mut c = Command::new(&shell);
        if shell.rsplit('/').next() == Some("bash") && let Some(dir) = hooks {
            match cmd {
                // our .bash_env reads the login files, then puts the daemon's folder back; BASH_ENV is unset there so
                // the pane's own scripts don't read it
                Some(_) => drop(c.env("BASH_ENV", dir.join(".bash_env"))),
                None => drop(c.arg("--rcfile").arg(dir.join(".bashrc")).arg("-i")),
            }
        } else {
            c.arg("-l");
        }
        if let Some(cmd) = cmd {
            // the launch text is POSIX sh (case, $(), `;;`); fish can't run it, so fish hands it to /bin/sh with its own quoting
            if shell.rsplit('/').next() == Some("fish") {
                c.arg("-c").arg(format!("exec /bin/sh -c {}", fish_quote(cmd)));
            } else {
                c.arg("-c").arg(cmd);
            }
        }
        scrub_env(&mut c);
        // an app from Finder/Dock inherits cwd `/` from launchd; without a folder from the profile/pane, start in home
        match cwd.filter(|d| d.is_dir()) {
            Some(d) => drop(c.current_dir(d)),
            None => {
                if let Some(home) = std::env::var_os("HOME") {
                    c.current_dir(home);
                }
            }
        }
        c.env("TERM", "xterm-256color")
            .envs(env.iter().copied())
            .stdin(Stdio::from(slave.try_clone()?))
            .stdout(Stdio::from(slave.try_clone()?))
            .stderr(Stdio::from(slave));
        // setsid + make the slave the controlling terminal, so Ctrl+C/job control work.
        // FR-62 blocks SIGTERM in the daemon; a pane gets a clean mask: zsh unblocks it for its children, bash keeps the
        // block, and then `sleep` survived the FR-50 SIGTERM until the 3-second SIGKILL (tested 11 Nov 2026).
        unsafe {
            c.pre_exec(|| {
                let mut none: libc::sigset_t = std::mem::zeroed();
                libc::sigemptyset(&mut none);
                libc::pthread_sigmask(libc::SIG_SETMASK, &none, std::ptr::null_mut());
                oom_first();
                check(libc::setsid())?;
                check(libc::ioctl(0, libc::TIOCSCTTY as _, 0))
            });
        }
        let child = c.spawn()?;
        drop(c); // close the daemon's copy of the slave; without this reading the master never hits EOF
        Ok(Pty { master: File::from(master), child })
    }
}

pub fn resize(master: &File, rows: u16, cols: u16) -> io::Result<()> {
    let ws = winsize(rows, cols);
    check(unsafe { libc::ioctl(master.as_raw_fd(), libc::TIOCSWINSZ as _, &ws) })
}

/// Process running in the pane (FR-38, FR-50): `(pid, group)`. The foreground job when the shell
/// uses job control; the shell's direct child when it doesn't (`$SHELL -l -c`). `None` = shell idle.
pub fn busy(master: &File, shell: i32) -> Option<(i32, bool)> {
    let fg = unsafe { libc::tcgetpgrp(master.as_raw_fd()) };
    if fg > 0 && fg != shell {
        return Some((fg, true));
    }
    children(shell).first().map(|&c| (past_forks(shell, c), false))
}

/// FR-121 (TECH 76.4, screen 159): the shell has a child that is not the way to `agent` (a background job, a second
/// program); the agent's own children (MCP servers and the like) are not the shell's and don't count
pub fn others_than(shell: i32, agent: i32) -> bool {
    // the agent and the processes between it and the shell (a subshell, a wrapper script); bounded, pids can be reused
    let mut line = vec![agent];
    while line.len() < 16 && let Some(p) = ppid(*line.last().unwrap()).filter(|&p| p > 1 && p != shell) {
        line.push(p);
    }
    children(shell).into_iter().any(|c| !line.contains(&c))
}

#[cfg(test)]
#[test]
fn a_background_job_beside_the_agent_counts_its_own_child_does_not() {
    use std::process::Command;
    let with = |script: &str| {
        let mut sh = Command::new("sh").args(["-c", script]).spawn().unwrap();
        let pid = sh.id() as i32;
        let mut kids = Vec::new();
        for _ in 0..50 {
            kids = children(pid);
            if kids.len() >= 2 || (script.starts_with("sleep 31") && !kids.is_empty()) { break; }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        let agent = *kids.iter().max().unwrap();
        let r = others_than(pid, agent);
        let _ = Command::new("pkill").args(["-P", &pid.to_string()]).status();
        let _ = sh.kill();
        let _ = sh.wait();
        r
    };
    assert!(with("sleep 30 & sleep 31; :"), "a job beside the agent");
    assert!(!with("sleep 31 & wait"), "only the agent");
}

/// bash up to 5.1 (macOS, Ubuntu 22.04) runs `( export …; agent )` as shell → forked shell → agent, where zsh, dash, and
/// bash 5.2 exec the agent in the fork. A fork that never exec'd still has its parent's argv: step over it, so a signal,
/// the name, and the cwd are the agent's.
fn past_forks(shell: i32, mut pid: i32) -> i32 {
    let argv = args_of(shell);
    // bounded: pids can be reused while we walk
    for _ in 0..8 {
        if argv.is_empty() || args_of(pid) != argv {
            break;
        }
        let Some(&next) = children(pid).first() else { break };
        pid = next;
    }
    pid
}

/// FR-40: terminal waiting for a password = canonical (line) mode but echo off, the `sudo`/`read -s` pattern.
/// Agent TUIs use raw (non-canonical) mode, so they aren't detected.
pub fn wants_password(master: &File) -> bool {
    let mut t: libc::termios = unsafe { std::mem::zeroed() };
    if unsafe { libc::tcgetattr(master.as_raw_fd(), &mut t) } != 0 {
        return false;
    }
    t.c_lflag & libc::ICANON != 0 && t.c_lflag & libc::ECHO == 0
}

/// Every process below `pid`, itself not included.
pub fn tree(pid: i32) -> Vec<i32> {
    let mut out = children(pid);
    let mut i = 0;
    while i < out.len() && out.len() < 4096 {
        out.extend(children(out[i]));
        i += 1;
    }
    out
}

/// Signal to the `busy` process; `0` = check it's still alive.
pub fn signal((pid, group): (i32, bool), sig: libc::c_int) -> bool {
    unsafe { if group { libc::killpg(pid, sig) == 0 } else { libc::kill(pid, sig) == 0 } }
}

#[cfg(target_os = "macos")]
pub fn proc_name(pid: i32) -> Option<String> {
    let name = bare(proc_path(pid)?.file_name()?.to_str()?);
    Some(if matches!(name.as_str(), "node" | "bun") { interpreted_agent(&name, &args_of(pid)) } else { name })
}

// npm's Command Code and Gemini CLI run under node; match their entry points, never arbitrary node processes.
// It also sets `process.title = "command-code"`, which rewrites argv[0] and empties the slots behind it.
fn interpreted_agent(name: &str, args: &[String]) -> String {
    // FR-88: Gemini's bundle (`.../@google/gemini-cli/bundle/gemini.js`) or its bin link; it relaunches itself as
    // `node --max-old-space-size=8192 <bin/gemini>`, so the script is the first argument that isn't a node flag
    if matches!(name, "node" | "bun") && args.iter().skip(1).find(|a| !a.starts_with('-')).is_some_and(|a| a.ends_with("/gemini-cli/bundle/gemini.js") || a.ends_with("/bin/gemini")) {
        "gemini".into()
    } else if matches!(name, "node" | "bun") && (args.first().is_some_and(|a| a == "command-code") || args.get(1).is_some_and(|a| a.ends_with("/command-code/dist/index.mjs") || a.ends_with("/bin/commandcode") || a.ends_with("/bin/cmdc") || a.ends_with("/bin/cmd"))) {
        "commandcode".into()
    } else {
        name.into()
    }
}

/// OpenCode from npm (`opencode-ai`) runs as `opencode.exe` on macOS too (9 Nov, another user's Mac: the pane wasn't an
/// agent, `@@` found nobody); the name without `.exe` is what agent detection and the tab title compare
fn bare(name: &str) -> String {
    // Antigravity's brew cask `exec`s the Go binary `antigravity`; the profile and command are `agy`
    match name.strip_suffix(".exe").unwrap_or(name) {
        "antigravity" => "agy".into(),
        n => n.to_string(),
    }
}

/// Binary path of a process (secret handover: the other side must be the right Gembala binary).
#[cfg(target_os = "macos")]
pub fn proc_path(pid: i32) -> Option<std::path::PathBuf> {
    use std::os::unix::ffi::OsStrExt;
    let mut buf = [0u8; 4 * libc::MAXPATHLEN as usize];
    let n = unsafe { libc::proc_pidpath(pid, buf.as_mut_ptr().cast(), buf.len() as u32) };
    Some(std::ffi::OsStr::from_bytes(&buf[..usize::try_from(n).ok().filter(|&n| n > 0)?]).into())
}

/// Working folder of a process (FR-30: a new pane follows the focused pane's folder).
#[cfg(target_os = "macos")]
pub fn cwd_of(pid: i32) -> Option<std::path::PathBuf> {
    let mut info: libc::proc_vnodepathinfo = unsafe { std::mem::zeroed() };
    let size = std::mem::size_of::<libc::proc_vnodepathinfo>() as libc::c_int;
    let n = unsafe { libc::proc_pidinfo(pid, libc::PROC_PIDVNODEPATHINFO, 0, (&raw mut info).cast(), size) };
    if n != size {
        return None;
    }
    let raw: &[libc::c_char] = info.pvi_cdir.vip_path.as_flattened();
    let bytes: Vec<u8> = raw.iter().take_while(|&&c| c != 0).map(|&c| c as u8).collect();
    use std::os::unix::ffi::OsStringExt;
    Some(std::ffi::OsString::from_vec(bytes).into()).filter(|p: &std::path::PathBuf| p.is_absolute())
}

/// Proses induk (SEC-3: penelusuran peer PID sampai shell pane).
#[cfg(target_os = "macos")]
pub fn ppid(pid: i32) -> Option<i32> {
    let mut info: libc::proc_bsdinfo = unsafe { std::mem::zeroed() };
    let size = std::mem::size_of::<libc::proc_bsdinfo>() as libc::c_int;
    let n = unsafe { libc::proc_pidinfo(pid, libc::PROC_PIDTBSDINFO, 0, (&raw mut info).cast(), size) };
    (n == size).then_some(info.pbi_ppid as i32)
}

#[cfg(target_os = "linux")]
pub fn ppid(pid: i32) -> Option<i32> {
    let s = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    s.rsplit_once(')')?.1.split_whitespace().nth(1)?.parse().ok()
}

#[cfg(target_os = "linux")]
pub fn cwd_of(pid: i32) -> Option<std::path::PathBuf> {
    std::fs::read_link(format!("/proc/{pid}/cwd")).ok()
}

/// Process arguments (SEC-5: skip-permission flags on an agent typed by hand in a shell pane). A process that rewrote its
/// title (Command Code: `process.title = "command-code"`) only reports that title here; its real flags are gone.
#[cfg(target_os = "macos")]
pub fn args_of(pid: i32) -> Vec<String> {
    procargs(pid).0
}

/// One env variable of a process (FR-61: `CLAUDE_CONFIG_DIR` of a typed agent = which account). Nothing else is kept.
#[cfg(target_os = "macos")]
pub fn env_of(pid: i32, key: &str) -> Option<String> {
    procargs(pid).1.into_iter().find_map(|kv| kv.strip_prefix(key)?.strip_prefix('=').map(String::from))
}

/// (argv, env) from KERN_PROCARGS2
#[cfg(target_os = "macos")]
fn procargs(pid: i32) -> (Vec<String>, Vec<String>) {
    let mut mib = [libc::CTL_KERN, libc::KERN_PROCARGS2, pid];
    let mut buf = vec![0u8; 64 * 1024];
    let mut len = buf.len();
    let rc = unsafe { libc::sysctl(mib.as_mut_ptr(), 3, buf.as_mut_ptr().cast(), &mut len, std::ptr::null_mut(), 0) };
    if rc != 0 || len < 4 {
        return (vec![], vec![]);
    }
    let argc = i32::from_ne_bytes([buf[0], buf[1], buf[2], buf[3]]).max(0) as usize;
    split_procargs(&buf[4..len], argc)
}

/// argv and env of a KERN_PROCARGS2 tail, counted by position: argc (already read), exec path, NUL padding, then exactly
/// `argc` argv slots, then env. Slots are counted, not filtered: `process.title` empties the argv slots behind argv[0], and
/// dropping those empties first shifted the env variables into argv (a running Command Code read as plain `node` and got no
/// resume block).
#[cfg(any(target_os = "macos", test))]
fn split_procargs(rest: &[u8], argc: usize) -> (Vec<String>, Vec<String>) {
    let s = |p: &[u8]| String::from_utf8_lossy(p).into_owned();
    let mut parts = rest.split(|&b| b == 0);
    parts.next(); // exec path
    if argc == 0 {
        return (Vec::new(), parts.filter(|p| !p.is_empty()).map(s).collect());
    }
    // the NUL padding between the exec path and argv: argv[0] (the program or its title) is never empty
    let mut argv: Vec<String> = parts.find(|p| !p.is_empty()).map(s).into_iter().collect();
    argv.extend(parts.by_ref().take(argc - 1).filter(|p| !p.is_empty()).map(s));
    (argv, parts.filter(|p| !p.is_empty()).map(s).collect())
}

#[cfg(target_os = "linux")]
pub fn args_of(pid: i32) -> Vec<String> {
    std::fs::read(format!("/proc/{pid}/cmdline")).unwrap_or_default().split(|&b| b == 0).filter(|p| !p.is_empty()).map(|p| String::from_utf8_lossy(p).into_owned()).collect()
}

#[cfg(target_os = "linux")]
pub fn env_of(pid: i32, key: &str) -> Option<String> {
    let env = std::fs::read(format!("/proc/{pid}/environ")).ok()?;
    env.split(|&b| b == 0).find_map(|kv| Some(String::from_utf8_lossy(kv.strip_prefix(key.as_bytes())?.strip_prefix(b"=")?).into_owned()))
}

#[cfg(target_os = "macos")]
fn children(pid: i32) -> Vec<i32> {
    let mut buf = [0 as libc::pid_t; 64];
    let size = std::mem::size_of_val(&buf) as libc::c_int;
    let n = unsafe { libc::proc_listchildpids(pid, buf.as_mut_ptr().cast(), size) };
    buf[..n.clamp(0, 64) as usize].to_vec()
}

#[cfg(target_os = "linux")]
pub fn proc_path(pid: i32) -> Option<std::path::PathBuf> {
    std::fs::read_link(format!("/proc/{pid}/exe")).ok()
}

#[cfg(target_os = "linux")]
pub fn proc_name(pid: i32) -> Option<String> {
    let name = bare(std::fs::read_to_string(format!("/proc/{pid}/comm")).ok()?.trim());
    Some(if matches!(name.as_str(), "node" | "bun") { interpreted_agent(&name, &args_of(pid)) } else { name })
}

#[cfg(target_os = "linux")]
fn children(pid: i32) -> Vec<i32> {
    let s = std::fs::read_to_string(format!("/proc/{pid}/task/{pid}/children")).unwrap_or_default();
    s.split_whitespace().filter_map(|p| p.parse().ok()).collect()
}

/// Read the master until the pane closes. macOS/Linux give EIO, not EOF, once the slave is closed.
#[cfg(test)]
pub fn read_to_end(mut r: impl io::Read) -> io::Result<Vec<u8>> {
    let mut out = Vec::new();
    let mut buf = [0u8; 4096];
    loop {
        match r.read(&mut buf) {
            Ok(0) => return Ok(out),
            Ok(n) => out.extend_from_slice(&buf[..n]),
            Err(e) if e.raw_os_error() == Some(libc::EIO) => return Ok(out),
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn fish_quote_escapes_only_quote_and_backslash() {
        assert_eq!(super::fish_quote("plain $x `y` \"z\" ;; \n"), "'plain $x `y` \"z\" ;; \n'");
        assert_eq!(super::fish_quote("it's"), r"'it\'s'");
        assert_eq!(super::fish_quote(r"a\b'"), r"'a\\b\''");
    }

    use super::*;
    use std::io::Write;

    #[test]
    fn commandcode_node_entry_point() {
        let args = |path: &str| vec!["node".into(), path.into()];
        for path in ["/opt/homebrew/lib/node_modules/command-code/dist/index.mjs", "/opt/homebrew/bin/commandcode", "/usr/local/bin/cmd", "/usr/local/bin/cmdc"] {
            assert_eq!(interpreted_agent("node", &args(path)), "commandcode");
        }
        assert_eq!(interpreted_agent("node", &args("/tmp/other/index.mjs")), "node");
        for path in ["/opt/homebrew/lib/node_modules/@google/gemini-cli/bundle/gemini.js", "/usr/local/bin/gemini"] {
            assert_eq!(interpreted_agent("node", &args(path)), "gemini");
        }
        assert_eq!(interpreted_agent("node", &args("/tmp/gemini.js")), "node");
        assert_eq!(interpreted_agent("node", &["node".into(), "--max-old-space-size=8192".into(), "/opt/homebrew/bin/gemini".into(), "--skip-trust".into()]), "gemini");
        assert_eq!(interpreted_agent("node", &["node".into(), "other.mjs".into(), "/opt/homebrew/bin/cmd".into()]), "node");
        assert_eq!(interpreted_agent("node", &["command-code".into()]), "commandcode");
        assert_eq!(interpreted_agent("bun", &["command-code".into()]), "commandcode");
        assert_eq!(interpreted_agent("sh", &args("/opt/homebrew/bin/commandcode")), "sh");
    }

    /// `process.title` rewrites argv[0] and empties the slots behind it (read from a live node, 12 Nov 2026). Slots are
    /// counted by position, so the env variables can't become arguments.
    #[test]
    fn argv_dihitung_posisional() {
        let (argv, env) = split_procargs(b"/opt/homebrew/bin/node\0\0command-code\0\0\0GEMBALA_EDITOR=1\0TERM=xterm-256color\0", 3);
        assert_eq!(argv, ["command-code"]);
        assert_eq!(env, ["GEMBALA_EDITOR=1", "TERM=xterm-256color"]);
        // an ordinary node keeps its script and flags
        let (argv, env) = split_procargs(b"/opt/homebrew/bin/node\0\0node\0-e\0sleep 5\0TERM=xterm\0", 3);
        assert_eq!(argv, ["node", "-e", "sleep 5"]);
        assert_eq!(env, ["TERM=xterm"]);
        // no arguments: everything after the padding is env
        let (argv, env) = split_procargs(b"/bin/zsh\0\0PATH=/bin\0", 0);
        assert!(argv.is_empty());
        assert_eq!(env, ["PATH=/bin"]);
    }

    /// The real shape, not only the synthetic one: node's `process.title` empties the argv slots, and the process must
    /// still read as Command Code (12 Nov 2026: it read as `node`, so no resume block and no status).
    #[cfg(target_os = "macos")]
    #[test]
    fn nama_commandcode_dari_proses_nyata() {
        let node = std::env::var_os("PATH")
            .into_iter()
            .flat_map(|p| std::env::split_paths(&p).collect::<Vec<_>>())
            .map(|d| d.join("node"))
            .find(|c| c.is_file());
        let Some(node) = node else {
            eprintln!("lewati: node tidak ada di PATH");
            return;
        };
        let mut c = std::process::Command::new(node)
            .args(["-e", "process.title = 'command-code'; setTimeout(() => {}, 5000)"])
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let pid = c.id() as i32;
        let mut name = None;
        for _ in 0..60 {
            name = proc_name(pid);
            if name.as_deref() == Some("commandcode") {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        let _ = c.kill();
        let _ = c.wait();
        assert_eq!(name.as_deref(), Some("commandcode"));
    }

    #[test]
    fn nama_proses_tanpa_exe() {
        assert_eq!(bare("opencode.exe"), "opencode");
        assert_eq!(bare("opencode"), "opencode");
        assert_eq!(bare("omp"), "omp");
        assert_eq!(bare("antigravity"), "agy");
    }

    fn run(mut p: Pty) -> String {
        let out = read_to_end(&p.master).unwrap();
        p.child.wait().unwrap();
        String::from_utf8_lossy(&out).into_owned()
    }

    #[test]
    fn echo_lewat_pty() {
        let out = run(Pty::spawn(Some("echo gembala-ok"), 24, 80, &[], None, None).unwrap());
        assert!(out.contains("gembala-ok"), "{out:?}");
    }

    #[test]
    fn ukuran_awal_dan_resize() {
        assert!(run(Pty::spawn(Some("stty size"), 30, 100, &[], None, None).unwrap()).contains("30 100"));
        let p = Pty::spawn(Some("sleep 0.3; stty size"), 24, 80, &[], None, None).unwrap();
        resize(&p.master, 40, 120).unwrap();
        let out = run(p);
        assert!(out.contains("40 120"), "{out:?}");
    }

    #[test]
    fn tulis_ke_pty() {
        let p = Pty::spawn(Some("read x; echo dapat-$x"), 24, 80, &[], None, None).unwrap();
        (&p.master).write_all(b"halo\r").unwrap();
        let out = run(p);
        assert!(out.contains("dapat-halo"), "{out:?}");
    }

    #[test]
    fn argumen_proses_terbaca() {
        let mut c = std::process::Command::new("perl").args(["-e", "sleep 5", "--", "--yolo"]).spawn().unwrap();
        std::thread::sleep(std::time::Duration::from_millis(200));
        let args = args_of(c.id() as i32);
        let _ = c.kill();
        let _ = c.wait();
        assert_eq!(args, ["perl", "-e", "sleep 5", "--", "--yolo"]);
    }

    #[test]
    fn punya_tty_pengendali() {
        // /dev/tty can only be opened when setsid + TIOCSCTTY succeeded
        let out = run(Pty::spawn(Some("tty; echo x > /dev/tty"), 24, 80, &[], None, None).unwrap());
        assert!(!out.contains("Device not configured"), "{out:?}");
        assert!(out.contains("/dev/ttys") || out.contains("/dev/pts/"), "{out:?}");
    }

    /// called by `env_of_membaca_folder_akun` as a child process
    #[test]
    #[ignore]
    fn tidur() {
        std::thread::sleep(std::time::Duration::from_secs(5));
    }

    #[test]
    fn env_of_membaca_folder_akun() {
        // macOS hides the env of Apple binaries (e.g. /bin/sleep); agents (claude, node) aren't Apple binaries
        let exe = std::env::current_exe().unwrap();
        let mut c = std::process::Command::new(exe).args(["--ignored", "--exact", "pty::tests::tidur", "-q"]).env("CLAUDE_CONFIG_DIR", "/rumah/.claude-kantor")
            .stdout(std::process::Stdio::null()).spawn().unwrap();
        std::thread::sleep(std::time::Duration::from_millis(300));
        let pid = c.id() as i32;
        let (dir, none) = (env_of(pid, "CLAUDE_CONFIG_DIR"), env_of(pid, "CLAUDE_CONFIG"));
        let _ = c.kill();
        let _ = c.wait();
        assert_eq!(dir.as_deref(), Some("/rumah/.claude-kantor"));
        assert_eq!(none, None);
    }
}
