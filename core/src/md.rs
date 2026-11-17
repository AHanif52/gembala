use serde_json::json;
use sha2::{Digest, Sha256};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

const MAX: u64 = 2 * 1024 * 1024;
static TEMP_ID: AtomicU64 = AtomicU64::new(0);

fn hash(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}
fn modified(file: &Path) -> u64 {
    fs::metadata(file)
        .ok()
        .and_then(|m| m.modified().ok())
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |t| t.as_secs())
}

fn target(cwd: &Path, workspace: Option<&Path>, path: &str) -> Result<PathBuf, &'static str> {
    let root = cwd.canonicalize().map_err(|_| "io")?;
    let workspace = workspace.and_then(|p| p.canonicalize().ok());
    let requested = Path::new(path);
    let real = if requested.is_absolute() {
        requested.canonicalize().map_err(|_| "no_such_file")?
    } else {
        [Some(root.as_path()), workspace.as_deref()]
            .into_iter()
            .flatten()
            .find_map(|base| base.join(requested).canonicalize().ok())
            .ok_or("no_such_file")?
    };
    if !real.starts_with(&root) && !workspace.as_ref().is_some_and(|w| real.starts_with(w)) {
        return Err("outside_cwd");
    }
    if !matches!(
        real.extension().and_then(|x| x.to_str()),
        Some("md" | "markdown")
    ) {
        return Err("not_markdown");
    }
    let meta = fs::metadata(&real).map_err(|_| "io")?;
    if !meta.is_file() {
        return Err("not_file");
    }
    if meta.len() > MAX {
        return Err("too_large");
    }
    Ok(real)
}

pub fn read(
    cwd: &Path,
    workspace: Option<&Path>,
    path: &str,
) -> Result<serde_json::Value, &'static str> {
    let file = target(cwd, workspace, path)?;
    let bytes = fs::read(&file).map_err(|_| "io")?;
    if bytes.len() as u64 > MAX {
        return Err("too_large");
    }
    let text = String::from_utf8(bytes.clone()).map_err(|_| "not_utf8")?;
    let base = workspace
        .and_then(|p| p.canonicalize().ok())
        .unwrap_or(cwd.canonicalize().map_err(|_| "io")?);
    Ok(
        json!({"path": file.to_string_lossy(), "display_path": file.strip_prefix(base).unwrap_or(&file).to_string_lossy(), "text": text, "hash": hash(&bytes), "modified": modified(&file)}),
    )
}

pub fn write(
    cwd: &Path,
    workspace: Option<&Path>,
    path: &str,
    expected: &str,
    text: &str,
) -> Result<serde_json::Value, &'static str> {
    if text.len() as u64 > MAX {
        return Err("too_large");
    }
    let file = target(cwd, workspace, path)?;
    let current = fs::read(&file).map_err(|_| "io")?;
    if hash(&current) != expected {
        let current_hash = hash(&current);
        return Ok(
            json!({"conflict": true, "text": String::from_utf8(current).map_err(|_| "not_utf8")?, "hash": current_hash, "modified": modified(&file)}),
        );
    }
    let permissions = fs::metadata(&file).map_err(|_| "io")?.permissions();
    let id = TEMP_ID.fetch_add(1, Ordering::Relaxed);
    let tmp = file.with_file_name(format!(".gembala-md-{}-{id}.tmp", std::process::id()));
    let result = (|| {
        use std::io::Write;
        let mut out = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp)
            .map_err(|_| "io")?;
        out.write_all(text.as_bytes()).map_err(|_| "io")?;
        out.sync_all().map_err(|_| "io")?;
        fs::set_permissions(&tmp, permissions).map_err(|_| "io")?;
        // Recheck after writing the temp file so an agent edit during that write is not lost.
        if target(cwd, workspace, path)? != file {
            return Err("outside_cwd");
        }
        let latest = fs::read(&file).map_err(|_| "io")?;
        if hash(&latest) != expected {
            let current_hash = hash(&latest);
            return Ok(
                json!({"conflict": true, "text": String::from_utf8(latest).map_err(|_| "not_utf8")?, "hash": current_hash, "modified": modified(&file)}),
            );
        }
        fs::rename(&tmp, &file).map_err(|_| "io")?;
        Ok(json!({"conflict": false, "hash": hash(text.as_bytes())}))
    })();
    if tmp.exists() {
        let _ = fs::remove_file(tmp);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reads_and_atomically_saves_only_markdown_inside_cwd() {
        let dir = std::env::temp_dir().join(format!("gembala-md-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let file = dir.join("a.md");
        fs::write(&file, "old").unwrap();
        let opened = read(&dir, None, "a.md").unwrap();
        assert_eq!(
            write(&dir, None, "a.md", opened["hash"].as_str().unwrap(), "new").unwrap()["conflict"],
            false
        );
        assert_eq!(fs::read_to_string(&file).unwrap(), "new");
        let saved = read(&dir, None, "a.md").unwrap();
        fs::write(&file, "agent").unwrap();
        let conflict = write(&dir, None, "a.md", saved["hash"].as_str().unwrap(), "user").unwrap();
        assert_eq!(conflict["conflict"], true);
        assert_eq!(conflict["text"], "agent");
        assert_eq!(fs::read_to_string(&file).unwrap(), "agent");
        assert_eq!(
            target(&dir, None, "../outside.md").unwrap_err(),
            "no_such_file"
        );
        fs::write(dir.join("a.txt"), "plain").unwrap();
        assert_eq!(target(&dir, None, "a.txt").unwrap_err(), "not_markdown");
        fs::write(dir.join("large.md"), vec![b'x'; MAX as usize + 1]).unwrap();
        assert_eq!(target(&dir, None, "large.md").unwrap_err(), "too_large");
        let workspace = dir.join("workspace");
        let cwd = workspace.join("nested");
        fs::create_dir_all(&cwd).unwrap();
        fs::write(workspace.join("root.md"), "workspace root").unwrap();
        assert_eq!(
            target(&cwd, Some(&workspace), "root.md").unwrap(),
            workspace.join("root.md").canonicalize().unwrap()
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::{PermissionsExt, symlink};
            let outside = dir.with_extension("outside");
            fs::create_dir_all(&outside).unwrap();
            fs::write(outside.join("secret.md"), "secret").unwrap();
            symlink(outside.join("secret.md"), dir.join("escape.md")).unwrap();
            assert_eq!(target(&dir, None, "escape.md").unwrap_err(), "outside_cwd");
            fs::set_permissions(&file, fs::Permissions::from_mode(0o600)).unwrap();
            let snapshot = read(&dir, None, "a.md").unwrap();
            write(
                &dir,
                None,
                "a.md",
                snapshot["hash"].as_str().unwrap(),
                "mode",
            )
            .unwrap();
            assert_eq!(
                fs::metadata(&file).unwrap().permissions().mode() & 0o777,
                0o600
            );
            fs::remove_dir_all(outside).unwrap();
        }
        fs::remove_dir_all(dir).unwrap();
    }
}
