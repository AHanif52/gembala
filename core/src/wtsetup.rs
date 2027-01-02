//! FR-133 (TECH 84.4, SEC-49): what a new worktree lacks because git doesn't track it. The window picks files by name and
//! size, never by content; only plain paths inside the repo are copied and nothing in the worktree is overwritten.
//! The choice per repo lives in Gembala's own folder: no file inside a repo is ever read for it.

use std::ffi::CString;
use std::fs;
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Component, Path, PathBuf};
use std::time::{Duration, Instant};

use serde_json::{json, Value};

/// rows the dialog gets, and paths one setup may copy
const ROWS: usize = 200;
const CMD_MAX: usize = 2000;

/// `.env` and `.env.local` start checked, the committed example does not
fn checked(path: &str) -> bool {
    let name = path.trim_end_matches('/').rsplit('/').next().unwrap_or_default();
    (name == ".env" || name.starts_with(".env.")) && name != ".env.example" && !path.ends_with('/')
}

/// Size of a file, or of everything in a folder; `None` = not counted before `until`. Links are not followed.
fn size(path: &Path, until: Instant) -> Option<u64> {
    let mut sum = 0;
    let mut todo = vec![path.to_path_buf()];
    while let Some(p) = todo.pop() {
        if Instant::now() > until {
            return None;
        }
        let Ok(m) = fs::symlink_metadata(&p) else { continue };
        if m.is_dir() {
            todo.extend(fs::read_dir(&p).into_iter().flatten().flatten().map(|e| e.path()));
        } else {
            sum += m.len();
        }
    }
    Some(sum)
}

/// What git ignores at `root`. `listed` = `git ls-files --others --ignored --exclude-standard --directory -z`, which reads
/// no file content and so runs none of the repo's filters; a folder that is ignored whole is one row ending in `/`.
pub fn files(root: &Path, listed: &str) -> Value {
    let until = Instant::now() + Duration::from_secs(2);
    let mut all: Vec<&str> = listed.split('\0').filter(|p| !p.is_empty() && plain(p).is_some()).collect();
    // what starts checked may not fall off the end of a long list
    all.sort_by_key(|p| (!checked(p), p.ends_with('/')));
    let rows: Vec<Value> = all.iter().take(ROWS).map(|p| json!({"path": p.trim_end_matches('/'), "dir": p.ends_with('/'), "size": size(&root.join(p), until), "on": checked(p)})).collect();
    json!({"files": rows, "more": all.len().saturating_sub(ROWS)})
}

/// A path below the repo made of ordinary names; git's own folder is never one
fn plain(path: &str) -> Option<PathBuf> {
    let p = Path::new(path.trim_end_matches('/'));
    let ok = |c: Component| matches!(c, Component::Normal(n) if !n.eq_ignore_ascii_case(".git"));
    (p.components().next().is_some() && p.components().all(ok)).then(|| p.to_path_buf())
}

#[derive(Debug, PartialEq)]
pub struct Failed {
    pub code: &'static str,
    pub path: String,
}

/// Copy `paths` from the repo at `from` to its new worktree at `to`. Stops at the first one that can't be copied. Answers
/// what was already there and so was left alone.
pub fn copy(from: &Path, to: &Path, paths: &[String]) -> Result<Vec<String>, Failed> {
    let fail = |code, path: &Path| Failed { code, path: path.to_string_lossy().into_owned() };
    let (from, to) = (from.canonicalize().map_err(|_| fail("copy_failed", from))?, to.canonicalize().map_err(|_| fail("copy_failed", to))?);
    let mut kept = Vec::new();
    for path in paths {
        let rel = plain(path).ok_or_else(|| fail("copy_outside", Path::new(path)))?;
        // a link on the way would lead out of the repo, or out of the worktree
        let mut at = PathBuf::new();
        for part in rel.parent().into_iter().flat_map(Path::components) {
            at.push(part);
            if !fs::symlink_metadata(from.join(&at)).is_ok_and(|m| m.is_dir()) {
                return Err(fail("copy_outside", &rel));
            }
            match fs::symlink_metadata(to.join(&at)) {
                Ok(m) if m.is_dir() => {}
                Ok(_) => return Err(fail("copy_outside", &rel)),
                Err(_) => fs::create_dir(to.join(&at)).map_err(|_| fail("copy_failed", &rel))?,
            }
        }
        one(&from, &to, &rel, &mut kept)?;
    }
    Ok(kept)
}

fn one(from: &Path, to: &Path, rel: &Path, kept: &mut Vec<String>) -> Result<(), Failed> {
    let fail = |code| Failed { code, path: rel.to_string_lossy().into_owned() };
    let (src, dst) = (from.join(rel), to.join(rel));
    let m = fs::symlink_metadata(&src).map_err(|_| fail("copy_failed"))?;
    let there = fs::symlink_metadata(&dst).ok();
    if m.is_dir() {
        match there {
            None => fs::create_dir(&dst).map_err(|_| fail("copy_failed"))?,
            Some(t) if t.is_dir() => {}
            Some(_) => {
                kept.push(fail("").path);
                return Ok(());
            }
        }
        for e in fs::read_dir(&src).map_err(|_| fail("copy_failed"))? {
            one(from, to, &rel.join(e.map_err(|_| fail("copy_failed"))?.file_name()), kept)?;
        }
        // last: a folder that may not be written to still gets its files
        return fs::set_permissions(&dst, fs::Permissions::from_mode(m.permissions().mode() & 0o777)).map_err(|_| fail("copy_failed"));
    }
    if there.is_some() {
        kept.push(fail("").path);
        return Ok(());
    }
    if m.is_symlink() {
        let link = fs::read_link(&src).map_err(|_| fail("copy_failed"))?;
        let target = src.parent().unwrap_or(from).join(&link).canonicalize();
        if !target.is_ok_and(|t| t.starts_with(from)) {
            return Err(fail("copy_outside"));
        }
        return std::os::unix::fs::symlink(link, &dst).map_err(|_| fail("copy_failed"));
    }
    // a socket or a pipe has nothing to copy, and opening one could wait forever
    if !m.is_file() {
        return Ok(());
    }
    file(&src, &dst, m.permissions().mode() & 0o777).map_err(|_| fail("copy_failed"))
}

/// Neither side follows a link, and a file that is already there is an error, not overwritten
fn file(src: &Path, dst: &Path, mode: u32) -> io::Result<()> {
    #[cfg(target_os = "macos")]
    {
        let c = |p: &Path| CString::new(p.as_os_str().as_bytes()).map_err(io::Error::other);
        let (a, b) = (c(src)?, c(dst)?);
        const CLONE_NOFOLLOW: u32 = 1;
        // shares the blocks on APFS, so a big folder costs neither time nor disk; another disk can't and is copied below
        if unsafe { libc::clonefile(a.as_ptr(), b.as_ptr(), CLONE_NOFOLLOW) } == 0 {
            return Ok(());
        }
    }
    let mut from = fs::OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW).open(src)?;
    let mut to = fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(dst)?;
    io::copy(&mut from, &mut to)?;
    to.set_permissions(fs::Permissions::from_mode(mode))
}

/// The choice remembered for a repo. `repo` = its canonical `git rev-parse --git-common-dir`, the same from every worktree.
#[derive(Debug, Default, PartialEq)]
pub struct Saved {
    pub copy: Vec<String>,
    pub cmd: String,
}

/// One line the user could have typed; anything else is refused, not repaired
pub fn cmd_ok(cmd: &str) -> bool {
    cmd.len() <= CMD_MAX && !cmd.chars().any(char::is_control)
}

fn store() -> PathBuf {
    crate::config::path().with_file_name("worktree.toml")
}

pub fn saved(repo: &str) -> Option<Saved> {
    saved_in(&store(), repo)
}

/// A file that can't be read, or an entry that isn't valid, remembers nothing
fn saved_in(file: &Path, repo: &str) -> Option<Saved> {
    let doc: toml_edit::DocumentMut = fs::read_to_string(file).ok()?.parse().ok()?;
    let t = doc.get("repo")?.as_table_like()?.get(repo)?.as_table_like()?;
    let copy: Vec<String> = t.get("copy").and_then(|c| c.as_array()).into_iter().flatten().filter_map(|v| v.as_str()).filter(|p| plain(p).is_some()).take(ROWS).map(String::from).collect();
    let cmd = t.get("cmd").and_then(|c| c.as_str()).filter(|c| cmd_ok(c)).unwrap_or_default().to_string();
    Some(Saved { copy, cmd })
}

/// `None` forgets the repo
pub fn remember(repo: &str, choice: Option<&Saved>) -> Result<(), &'static str> {
    remember_in(&store(), repo, choice)
}

fn remember_in(file: &Path, repo: &str, choice: Option<&Saved>) -> Result<(), &'static str> {
    // two setups can end together: each rewrites the whole file
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _one = ONE.lock();
    let text = match fs::read_to_string(file) {
        Ok(t) => t,
        Err(e) if e.kind() == io::ErrorKind::NotFound && choice.is_none() => return Ok(()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => String::new(),
        Err(_) => return Err("io_read"),
    };
    let mut doc: toml_edit::DocumentMut = text.parse().map_err(|_| "config_broken")?;
    let repos = doc.entry("repo").or_insert_with(|| {
        let mut t = toml_edit::Table::new();
        t.set_implicit(true);
        toml_edit::Item::Table(t)
    }).as_table_mut().ok_or("config_broken")?;
    match choice {
        None => drop(repos.remove(repo)),
        Some(c) => {
            let mut t = toml_edit::Table::new();
            t["copy"] = toml_edit::value(c.copy.iter().map(String::as_str).collect::<toml_edit::Array>());
            t["cmd"] = toml_edit::value(c.cmd.as_str());
            repos.insert(repo, toml_edit::Item::Table(t));
        }
    }
    crate::config::write_atomic(file, doc.to_string().as_bytes()).map_err(|_| "io_write")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    fn base(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("gembala-wts-{}-{tag}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(d.join("repo/ui/node_modules/.bin")).unwrap();
        fs::create_dir_all(d.join("tree")).unwrap();
        d.canonicalize().unwrap()
    }

    fn strings(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn env_starts_checked_and_big_folders_do_not() {
        let d = base("files");
        fs::write(d.join("repo/.env"), "12345").unwrap();
        fs::write(d.join("repo/ui/node_modules/a.js"), "123").unwrap();
        let v = files(&d.join("repo"), "ui/node_modules/\0app/.env.local\0.env.example\0.env\0.git/x\0../x\0\0");
        let rows: Vec<_> = v["files"].as_array().unwrap().iter().map(|f| (f["path"].as_str().unwrap(), f["dir"] == true, f["on"] == true)).collect();
        assert_eq!(rows, [("app/.env.local", false, true), (".env", false, true), (".env.example", false, false), ("ui/node_modules", true, false)]);
        assert_eq!((v["files"][1]["size"].as_u64(), v["files"][3]["size"].as_u64()), (Some(5), Some(3)));
        assert!(!v.to_string().contains("12345"), "names and sizes only");
        let long: String = (0..ROWS + 5).map(|i| format!("f{i}\0")).collect::<String>() + ".env\0";
        let v = files(&d.join("repo"), &long);
        assert_eq!((v["files"].as_array().unwrap().len(), v["more"].as_u64(), v["files"][0]["path"].as_str()), (ROWS, Some(6), Some(".env")));
        assert_eq!(size(&d, Instant::now() - Duration::from_secs(1)), None, "out of time");
        let _ = fs::remove_dir_all(d);
    }

    #[test]
    fn copies_with_mode_and_overwrites_nothing() {
        let d = base("copy");
        let (repo, tree) = (d.join("repo"), d.join("tree"));
        fs::write(repo.join(".env"), "A=1").unwrap();
        fs::set_permissions(repo.join(".env"), fs::Permissions::from_mode(0o640)).unwrap();
        fs::write(repo.join("ui/.env"), "B=2").unwrap();
        fs::write(repo.join("ui/node_modules/vite.js"), "x").unwrap();
        symlink("../vite.js", repo.join("ui/node_modules/.bin/vite")).unwrap();
        fs::create_dir(tree.join("ui")).unwrap();
        fs::write(tree.join("ui/.env"), "mine").unwrap();
        let kept = copy(&repo, &tree, &strings(&[".env", "ui/.env", "ui/node_modules"])).unwrap();
        assert_eq!(kept, ["ui/.env"]);
        assert_eq!(fs::read_to_string(tree.join("ui/.env")).unwrap(), "mine");
        assert_eq!(fs::read_to_string(tree.join(".env")).unwrap(), "A=1");
        assert_eq!(fs::metadata(tree.join(".env")).unwrap().permissions().mode() & 0o777, 0o640);
        assert_eq!(fs::read_link(tree.join("ui/node_modules/.bin/vite")).unwrap(), Path::new("../vite.js"));
        assert_eq!(fs::read_to_string(tree.join("ui/node_modules/.bin/vite")).unwrap(), "x");
        let _ = fs::remove_dir_all(d);
    }

    #[test]
    fn nothing_from_outside_the_repo() {
        let d = base("outside");
        let (repo, tree) = (d.join("repo"), d.join("tree"));
        fs::write(d.join("secret"), "s").unwrap();
        fs::create_dir(d.join("other")).unwrap();
        fs::write(d.join("other/f"), "s").unwrap();
        symlink("../secret", repo.join("link")).unwrap();
        symlink(d.join("other"), repo.join("dir")).unwrap();
        symlink("nowhere", repo.join("broken")).unwrap();
        symlink(d.join("secret"), repo.join("ui/node_modules/deep")).unwrap();
        for bad in ["../secret", "/etc/hosts", "", ".", "ui/../../secret", ".git/config", "ui/.GIT/x", "link", "dir/f", "dir", "broken", "ui/node_modules"] {
            assert_eq!(copy(&repo, &tree, &strings(&[bad])).unwrap_err().code, "copy_outside", "{bad}");
        }
        assert_eq!(copy(&repo, &tree, &strings(&["gone"])).unwrap_err(), Failed { code: "copy_failed", path: "gone".into() });
        // the worktree's own folder may be a link too (a tracked one): nothing is written through it
        fs::write(repo.join("ui/.env"), "B").unwrap();
        fs::remove_dir_all(tree.join("ui")).unwrap();
        symlink(d.join("other"), tree.join("ui")).unwrap();
        assert_eq!(copy(&repo, &tree, &strings(&["ui/.env"])).unwrap_err().code, "copy_outside");
        assert!(!d.join("other/.env").exists());
        let _ = fs::remove_dir_all(d);
    }

    #[test]
    fn a_choice_per_repo() {
        let d = base("saved");
        let f = d.join("gembala/worktree.toml");
        let (a, b) = ("/x/a b.\"c\"/.git", "/x/other/.git");
        let choice = Saved { copy: strings(&[".env", "ui/node_modules"]), cmd: "npm ci --prefix ui".into() };
        assert_eq!(saved_in(&f, a), None);
        remember_in(&f, a, None).unwrap();
        assert!(!f.exists(), "forgetting makes no file");
        remember_in(&f, a, Some(&choice)).unwrap();
        remember_in(&f, b, Some(&Saved::default())).unwrap();
        assert_eq!(saved_in(&f, a), Some(choice));
        assert_eq!(saved_in(&f, b), Some(Saved::default()));
        remember_in(&f, a, None).unwrap();
        assert_eq!((saved_in(&f, a), saved_in(&f, b)), (None, Some(Saved::default())));
        // written by hand: what isn't valid is left out, and a broken file is not overwritten
        fs::write(&f, "[repo.\"/r\"]\ncopy = [\"../x\", 5, \".env\"]\ncmd = \"a\\nb\"\n").unwrap();
        assert_eq!(saved_in(&f, "/r"), Some(Saved { copy: strings(&[".env"]), cmd: String::new() }));
        for text in ["repo = 5\n", "[repo\n"] {
            fs::write(&f, text).unwrap();
            assert_eq!(saved_in(&f, "/r"), None);
            assert!(remember_in(&f, "/r", Some(&Saved::default())).is_err());
            assert_eq!(fs::read_to_string(&f).unwrap(), text);
        }
        assert!(cmd_ok("npm ci && echo 'é'") && !cmd_ok("a\nb") && !cmd_ok("a\u{1b}[0m") && !cmd_ok(&"x".repeat(CMD_MAX + 1)));
        let _ = fs::remove_dir_all(d);
    }
}
