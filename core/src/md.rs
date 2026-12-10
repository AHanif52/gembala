use crate::md_ext::{Kind, kind};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

const MAX: u64 = 2 * 1024 * 1024;
static TEMP_ID: AtomicU64 = AtomicU64::new(0);

fn kind_str(k: Kind) -> &'static str {
    match k {
        Kind::Md => "md",
        Kind::Code => "code",
    }
}

fn decode_text(bytes: Vec<u8>) -> Result<String, &'static str> {
    String::from_utf8(bytes)
        .ok()
        .filter(|s| !s.contains('\0'))
        .ok_or("not_text")
}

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

fn target(
    cwd: &Path,
    workspace: Option<&Path>,
    path: &str,
) -> Result<(PathBuf, Kind), &'static str> {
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
    let file_kind = kind(&real).ok_or("not_supported")?;
    let meta = fs::metadata(&real).map_err(|_| "io")?;
    if !meta.is_file() {
        return Err("not_file");
    }
    if meta.len() > MAX {
        return Err("too_large");
    }
    Ok((real, file_kind))
}

pub fn read(
    cwd: &Path,
    workspace: Option<&Path>,
    path: &str,
) -> Result<serde_json::Value, &'static str> {
    let (file, file_kind) = target(cwd, workspace, path)?;
    let bytes = fs::read(&file).map_err(|_| "io")?;
    if bytes.len() as u64 > MAX {
        return Err("too_large");
    }
    let digest = hash(&bytes);
    let text = decode_text(bytes)?;
    let base = workspace
        .and_then(|p| p.canonicalize().ok())
        .unwrap_or(cwd.canonicalize().map_err(|_| "io")?);
    Ok(
        json!({"path": file.to_string_lossy(), "display_path": file.strip_prefix(base).unwrap_or(&file).to_string_lossy(), "text": text, "hash": digest, "modified": modified(&file), "kind": kind_str(file_kind)}),
    )
}

fn writable_target(
    cwd: &Path,
    workspace: Option<&Path>,
    path: &str,
) -> Result<PathBuf, &'static str> {
    match target(cwd, workspace, path) {
        Ok((file, Kind::Md)) => Ok(file),
        Ok((_, Kind::Code)) => Err("read_only"),
        Err("not_supported") => Err("not_markdown"),
        Err(e) => Err(e),
    }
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
    let file = writable_target(cwd, workspace, path)?;
    let current = fs::read(&file).map_err(|_| "io")?;
    if hash(&current) != expected {
        let current_hash = hash(&current);
        return Ok(
            json!({"conflict": true, "text": decode_text(current)?, "hash": current_hash, "modified": modified(&file)}),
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
        if writable_target(cwd, workspace, path)? != file {
            return Err("outside_cwd");
        }
        let latest = fs::read(&file).map_err(|_| "io")?;
        if hash(&latest) != expected {
            let current_hash = hash(&latest);
            return Ok(
                json!({"conflict": true, "text": decode_text(latest)?, "hash": current_hash, "modified": modified(&file)}),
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
    use crate::md_ext::{CODE_EXT, MD_EXT};

    #[test]
    fn reads_and_atomically_saves_only_markdown_inside_cwd() {
        let dir = std::env::temp_dir().join(format!("gembala-md-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let file = dir.join("a.md");
        fs::write(&file, "old").unwrap();
        let opened = read(&dir, None, "a.md").unwrap();
        assert_eq!(opened["kind"], "md");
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
        fs::write(dir.join("a.bin"), "plain").unwrap();
        assert_eq!(target(&dir, None, "a.bin").unwrap_err(), "not_supported");
        fs::write(dir.join("large.md"), vec![b'x'; MAX as usize + 1]).unwrap();
        assert_eq!(target(&dir, None, "large.md").unwrap_err(), "too_large");
        let workspace = dir.join("workspace");
        let cwd = workspace.join("nested");
        fs::create_dir_all(&cwd).unwrap();
        fs::write(workspace.join("root.md"), "workspace root").unwrap();
        assert_eq!(
            target(&cwd, Some(&workspace), "root.md").unwrap(),
            (workspace.join("root.md").canonicalize().unwrap(), Kind::Md)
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

    #[test]
    fn classifies_supported_extensions_case_insensitively() {
        for ext in MD_EXT {
            assert_eq!(kind(Path::new(&format!("doc.{ext}"))), Some(Kind::Md));
            assert_eq!(
                kind(Path::new(&format!("doc.{}", ext.to_ascii_uppercase()))),
                Some(Kind::Md)
            );
        }
        for ext in CODE_EXT {
            assert_eq!(kind(Path::new(&format!("file.{ext}"))), Some(Kind::Code), "{ext}");
            assert_eq!(
                kind(Path::new(&format!("file.{}", ext.to_ascii_uppercase()))),
                Some(Kind::Code),
                "{ext}"
            );
        }
        for rejected in [
            ".env",
            ".env.local",
            ".sql",
            "Makefile",
            "md",
            "id_rsa",
            "cert.pem",
            "secret.key",
            "a.md.bak",
            "photo.png",
            "trailing.",
        ] {
            assert_eq!(kind(Path::new(rejected)), None, "{rejected}");
        }
    }

    #[test]
    fn code_files_are_read_only_and_enforced_with_text_and_boundary_checks() {
        let dir = std::env::temp_dir().join(format!("gembala-code-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        let sql = dir.join("query.SQL");
        fs::write(&sql, "SELECT 1;\n").unwrap();
        let opened = read(&dir, None, "query.SQL").unwrap();
        assert_eq!(opened["kind"], "code");
        assert_eq!(opened["text"], "SELECT 1;\n");
        assert_eq!(
            write(&dir, None, "query.SQL", opened["hash"].as_str().unwrap(), "DROP TABLE x;")
                .unwrap_err(),
            "read_only"
        );
        assert_eq!(fs::read_to_string(&sql).unwrap(), "SELECT 1;\n");

        for secret in [".env", "server.key", "README"] {
            fs::write(dir.join(secret), "SECRET=1").unwrap();
            assert_eq!(read(&dir, None, secret).unwrap_err(), "not_supported", "{secret}");
            assert_eq!(write(&dir, None, secret, "h", "x").unwrap_err(), "not_markdown", "{secret}");
        }

        fs::write(dir.join("nul.sql"), b"SELECT 1;\0DROP").unwrap();
        assert_eq!(read(&dir, None, "nul.sql").unwrap_err(), "not_text");
        fs::write(dir.join("badutf8.sql"), b"SELECT \xff\xfe;").unwrap();
        assert_eq!(read(&dir, None, "badutf8.sql").unwrap_err(), "not_text");
        fs::write(dir.join("huge.sql"), vec![b'a'; MAX as usize + 1]).unwrap();
        assert_eq!(read(&dir, None, "huge.sql").unwrap_err(), "too_large");

        let workspace = dir.join("ws");
        let cwd = workspace.join("sub");
        fs::create_dir_all(&cwd).unwrap();
        fs::write(workspace.join("schema.sql"), "CREATE TABLE t (id INT);").unwrap();
        let ws_read = read(&cwd, Some(&workspace), "schema.sql").unwrap();
        assert_eq!(ws_read["kind"], "code");
        assert_eq!(ws_read["display_path"], "schema.sql");

        #[cfg(unix)]
        {
            use std::os::unix::fs::symlink;
            let outside = dir.with_extension("outside");
            let _ = fs::remove_dir_all(&outside);
            fs::create_dir_all(&outside).unwrap();
            fs::write(outside.join("leak.sql"), "SELECT 42;").unwrap();
            symlink(outside.join("leak.sql"), cwd.join("escape.sql")).unwrap();
            assert_eq!(read(&cwd, Some(&workspace), "escape.sql").unwrap_err(), "outside_cwd");
            symlink(dir.join(".env"), dir.join("mask.sql")).unwrap();
            assert_eq!(read(&dir, None, "mask.sql").unwrap_err(), "not_supported");
            symlink(&sql, dir.join("alias.md")).unwrap();
            assert_eq!(write(&dir, None, "alias.md", "h", "x").unwrap_err(), "read_only");
            fs::remove_dir_all(outside).unwrap();
        }

        fs::remove_dir_all(dir).unwrap();
    }
}
