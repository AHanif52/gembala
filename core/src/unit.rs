//! FR-125 (TECH 68.2): the systemd user unit that keeps a host's daemon across a restart. Written only when the user
//! asks for it from a paired UI (`host.autostart`); Gembala never runs sudo, so `linger` stays the user's own command
//! (TECH 62.2). Once the unit exists `gembala bridge` starts the daemon through it, so there are never two.
//!
//! `OOMPolicy=continue` has to be written out: with the default `stop`, one agent killed for memory takes the daemon
//! and every other pane with it. `Delegate=yes` leaves the unit's cgroup subtree to the daemon.

use std::io;
use std::path::PathBuf;
use std::process::{Command, Stdio};

const NAME: &str = "gembala.service";

/// `$XDG_CONFIG_HOME/systemd/user/gembala.service`, where `systemctl --user` looks first
pub fn path() -> Option<PathBuf> {
    let base = match std::env::var_os("XDG_CONFIG_HOME").filter(|x| !x.is_empty()) {
        Some(x) => PathBuf::from(x),
        None => PathBuf::from(std::env::var_os("HOME")?).join(".config"),
    };
    Some(base.join("systemd/user").join(NAME))
}

/// `None` for a path systemd would read differently than written (a quote, `%` specifier, backslash, line break)
pub fn text(exe: &str) -> Option<String> {
    if !exe.starts_with('/') || exe.chars().any(|c| matches!(c, '"' | '%' | '\\' | '$') || c.is_control()) {
        return None;
    }
    Some(format!(
        "# Written by Gembala (FR-125). Turn it off in the app, or: systemctl --user disable --now {NAME}\n\
         [Unit]\nDescription=Gembala daemon\n\n\
         [Service]\nExecStart=\"{exe}\" daemon --headless\nRestart=on-failure\nDelegate=yes\nOOMPolicy=continue\n\n\
         [Install]\nWantedBy=default.target\n"
    ))
}

pub fn installed() -> bool {
    cfg!(target_os = "linux") && path().is_some_and(|p| p.exists())
}

fn systemctl(args: &[&str]) -> bool {
    Command::new("systemctl").arg("--user").args(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success())
}

/// a user manager is running for this account (no systemd, or a container without one = false)
pub fn available() -> bool {
    cfg!(target_os = "linux") && systemctl(&["show-environment"])
}

/// Write and enable the unit, or disable and remove it. Not `--now`: the running daemon keeps its panes, the unit takes
/// over at the next start.
pub fn set(on: bool, exe: &str) -> io::Result<()> {
    let path = path().ok_or_else(|| io::Error::other("no home folder"))?;
    let fail = |what: &str| io::Error::other(format!("systemctl {what} failed"));
    if on {
        let text = text(exe).ok_or_else(|| io::Error::other("daemon path not usable in a unit"))?;
        std::fs::create_dir_all(path.parent().unwrap_or(&path))?;
        std::fs::write(&path, text)?;
        if !systemctl(&["daemon-reload"]) || !systemctl(&["enable", NAME]) {
            return Err(fail("enable"));
        }
    } else {
        let _ = systemctl(&["disable", NAME]);
        match std::fs::remove_file(&path) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
            _ => {}
        }
        let _ = systemctl(&["daemon-reload"]);
    }
    Ok(())
}

/// `bridge`: let systemd start the daemon, so it runs inside the unit
pub fn start() -> bool {
    systemctl(&["start", NAME])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unit_text() {
        let t = text("/home/u/.local/bin/gembala").unwrap();
        assert!(t.contains("ExecStart=\"/home/u/.local/bin/gembala\" daemon --headless\n"));
        // the two settings the design depends on
        assert!(t.contains("\nOOMPolicy=continue\n") && t.contains("\nDelegate=yes\n") && t.contains("\nRestart=on-failure\n"));
        assert!(text("/home/my user/bin/gembala").is_some(), "a space is fine inside the quotes");
        for bad in ["gembala", "/x/%h/gembala", "/x/\"/gembala", "/x/a\nb", "/x/$HOME/gembala", "/x/a\\b"] {
            assert!(text(bad).is_none(), "{bad}");
        }
    }
}
