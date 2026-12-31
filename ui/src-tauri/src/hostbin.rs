//! FR-114 (TECH 62.7): put the `gembala` daemon on an ssh host, or a newer one, when the user clicks for it. The Mac
//! downloads the release asset of its own version, checks it against the sha256 built into this app and sends the
//! program through `ssh`: the host needs neither `curl` nor internet. Only `~/.local/bin/gembala` is ever written, never
//! with sudo, and any failure leaves the program that was there. Reconnecting never comes here, and the daemon has no
//! method for it, so an agent can't start it.

use sha2::{Digest, Sha256};
use std::io::{self, Write};
use std::process::{Command, Stdio};

const VERSION: &str = env!("CARGO_PKG_VERSION");
const MAX: u64 = 64 << 20;

/// sha256 of this version's asset for `arch` (`uname -m` of the host). Set when the release is built (release.yml); a
/// build without it installs nothing and the dialog shows the commands instead.
fn sha256_for(arch: &str) -> Option<&'static str> {
    match arch {
        "x86_64" => option_env!("GEMBALA_HOST_SHA256_X86_64"),
        "aarch64" => option_env!("GEMBALA_HOST_SHA256_AARCH64"),
        _ => None,
    }
    .filter(|h| h.len() == 64 && h.bytes().all(|b| b.is_ascii_hexdigit()))
}

/// Can the click work on this host? Otherwise the code of the reason. `own` = `gembala` there is ours to replace: missing
/// or `~/.local/bin/gembala`, not a package's.
pub fn possible(os: &str, arch: &str, own: bool) -> Result<(), &'static str> {
    if os != "Linux" || !matches!(arch, "x86_64" | "aarch64") {
        return Err("host_arch");
    }
    if !own {
        return Err("host_elsewhere");
    }
    sha256_for(arch).map(|_| ()).ok_or("host_no_asset")
}

/// Writes stdin next to the target, tries it there, then renames it over. No single quote in here: ssh hands the text to
/// the login shell, which gets it as one single-quoted word (the same in sh, zsh and fish).
const SCRIPT: &str = r#"set -eu
umask 022
d="$HOME/.local/bin"
mkdir -p "$d"
t=$(mktemp "$d/.gembala.XXXXXX")
fin() { rm -f "$t"; }
trap fin EXIT
trap "exit 1" HUP INT TERM
cat > "$t"
[ "$(wc -c < "$t")" -eq "$SIZE" ] || { echo cut_off >&2; exit 1; }
chmod 755 "$t"
v=$("$t" --version) || { echo not_runnable >&2; exit 1; }
[ "$v" = "gembala $VER" ] || { echo "wrong_version $v" >&2; exit 1; }
mv -f "$t" "$d/gembala"
"#;

fn script(size: usize, version: &str) -> String {
    format!("SIZE={size}; VER={version}; {SCRIPT}")
}

fn reason(stderr: &str) -> &'static str {
    let has = |s: &str| stderr.contains(s);
    if has("No space left") || has("quota exceeded") {
        "host_disk_full"
    } else if has("not_runnable") {
        "host_noexec"
    } else {
        "host_install_failed"
    }
}

/// `cmd` runs the script with its stdin; ssh in the app, a local `sh` in the test
fn send(mut cmd: Command, program: &[u8]) -> io::Result<()> {
    let mut child = cmd.stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::piped()).spawn()?;
    // a script that stopped early closes its end; its stderr says why
    let _ = child.stdin.take().map(|mut i| i.write_all(program));
    let out = child.wait_with_output()?;
    if out.status.success() {
        return Ok(());
    }
    let text = String::from_utf8_lossy(&out.stderr);
    eprintln!("host install: {}", text.trim().chars().take(400).collect::<String>());
    Err(io::Error::other(reason(&text)))
}

fn download(arch: &str) -> io::Result<Vec<u8>> {
    let fail = || io::Error::other("host_download");
    let url = format!("https://github.com/AHanif52/gembala/releases/download/v{VERSION}/gembala-{VERSION}-linux-{arch}.tar.gz");
    let out = Command::new("/usr/bin/curl")
        .args(["-fsSL", "--proto", "=https", "--proto-redir", "=https", "--connect-timeout", "20", "--max-time", "600", "--max-filesize", &MAX.to_string(), &url])
        .stdin(Stdio::null())
        .output()?;
    if out.status.success() { Ok(out.stdout) } else { Err(fail()) }
}

fn check(asset: &[u8], want: &str) -> io::Result<()> {
    let got: String = Sha256::digest(asset).iter().map(|b| format!("{b:02x}")).collect();
    if got.eq_ignore_ascii_case(want) { Ok(()) } else { Err(io::Error::other("host_hash")) }
}

/// the one file in the checked archive
fn unpack(asset: &[u8]) -> io::Result<Vec<u8>> {
    let mut child = Command::new("tar").args(["-xzOf", "-", "gembala"]).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn()?;
    let (mut stdin, asset) = (child.stdin.take().expect("piped"), asset.to_vec());
    // its own thread: tar writes while it still reads
    let feed = std::thread::spawn(move || drop(stdin.write_all(&asset)));
    let out = child.wait_with_output()?;
    let _ = feed.join();
    if out.status.success() && !out.stdout.is_empty() { Ok(out.stdout) } else { Err(io::Error::other("host_install_failed")) }
}

/// The host is looked at again here: what the dialog saw may be minutes old.
pub fn install(name: &str) -> io::Result<()> {
    let seen = crate::daemon::check_host(name)?;
    let arch = seen["arch"].as_str().unwrap_or_default();
    possible(seen["os"].as_str().unwrap_or_default(), arch, seen["own"] == true).map_err(io::Error::other)?;
    if seen["version"].as_str() == Some(&format!("gembala {VERSION}")) {
        return Ok(());
    }
    let asset = download(arch)?;
    check(&asset, sha256_for(arch).unwrap_or_default())?;
    let program = unpack(&asset)?;
    let mut ssh = Command::new("/usr/bin/ssh");
    ssh.args(["-T", "-o", "BatchMode=yes", "-o", "ServerAliveInterval=15", "-o", "ServerAliveCountMax=2", "--", name]);
    ssh.arg(format!("sh -c '{}'", script(program.len(), VERSION)));
    send(ssh, &program)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn a_failed_install_leaves_the_old_program() {
        assert!(!SCRIPT.contains('\'') && !SCRIPT.contains('\\'));
        let home = std::env::temp_dir().join(format!("gembala hostbin {}", std::process::id()));
        let bin = home.join(".local/bin");
        std::fs::create_dir_all(&bin).unwrap();
        let old = bin.join("gembala");
        std::fs::write(&old, "old").unwrap();
        let run = |size: usize, program: &str| {
            let mut c = Command::new("sh");
            c.args(["-c", &script(size, "9.9.9")]).env("HOME", &home);
            send(c, program.as_bytes()).map_err(|e| e.to_string())
        };
        let kept = || {
            assert_eq!(std::fs::read_to_string(&old).unwrap(), "old");
            assert_eq!(std::fs::read_dir(&bin).unwrap().count(), 1, "no temporary file left");
        };
        let good = "#!/bin/sh\necho gembala 9.9.9\n";
        assert_eq!(run(good.len() + 1, good), Err("host_install_failed".into()), "cut off on the way");
        kept();
        let other = "#!/bin/sh\necho gembala 0.0.1\n";
        assert_eq!(run(other.len(), other), Err("host_install_failed".into()));
        kept();
        let broken = "#!/bin/sh\nexit 1\n";
        assert_eq!(run(broken.len(), broken), Err("host_noexec".into()));
        kept();
        assert_eq!(run(good.len(), good), Ok(()));
        assert_eq!(std::fs::read_to_string(&old).unwrap(), good);
        assert_eq!(std::fs::metadata(&old).unwrap().permissions().mode() & 0o777, 0o755);
        std::fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    fn only_the_built_in_hash_passes() {
        let abc = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        assert!(check(b"abc", abc).is_ok());
        assert_eq!(check(b"abd", abc).unwrap_err().to_string(), "host_hash");
        assert_eq!(check(b"abc", "").unwrap_err().to_string(), "host_hash");
    }

    #[test]
    fn where_it_may_install() {
        assert_eq!(possible("Darwin", "aarch64", true), Err("host_arch"));
        assert_eq!(possible("Linux", "armv7l", true), Err("host_arch"));
        assert_eq!(possible("Linux", "x86_64", false), Err("host_elsewhere"));
        assert_eq!(reason("cat: write error: No space left on device"), "host_disk_full");
        assert_eq!(reason("cat: write error: Disk quota exceeded"), "host_disk_full");
    }
}
