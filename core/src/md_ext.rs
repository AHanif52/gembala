use std::path::Path;

pub const MD_EXT: &[&str] = &["md", "markdown"];

/// Fixed allowlist of read-only code/text extensions (FR-113).
/// Sensitive files like `.env`, keys, certs, and extensionless files stay excluded.
pub const CODE_EXT: &[&str] = &[
    "sql", "txt", "log", "json", "yaml", "yml", "toml", "ini", "conf",
    "sh", "py", "js", "ts", "tsx", "jsx", "rs", "go", "java", "css", "html", "xml",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Md,
    Code,
}

/// FR-126 / TECH 71.2: files that likely hold a secret are never opened or offered, whatever their extension
/// (`token.json`, `credentials.yaml` were readable as code before). Deliberately broad: `password-reset.md` and
/// `tokenizer.rs` are refused too; a wrong refusal is cheaper than an opened token.
pub fn secret(path: &Path) -> bool {
    const KEY_EXT: &[&str] = &["pem", "key", "p12", "pfx", "jks", "keystore", "properties"];
    const WORDS: &[&str] = &["token", "secret", "credential", "password", "passwd", "apikey", "api_key", "private"];
    let Some(name) = path.file_name().and_then(|n| n.to_str()).map(str::to_lowercase) else { return false };
    let ext = path.extension().and_then(|e| e.to_str()).map(str::to_lowercase).unwrap_or_default();
    let stem = path.file_stem().and_then(|s| s.to_str()).map(str::to_lowercase).unwrap_or_default();
    // `.netrc` and the password files database clients keep (`.<client>pass`)
    name.starts_with(".env") || name.starts_with("id_") || name == ".netrc" || name.starts_with('.') && name.ends_with("pass") || KEY_EXT.contains(&ext.as_str()) || WORDS.iter().any(|w| stem.contains(w))
}

pub fn kind(path: &Path) -> Option<Kind> {
    if secret(path) {
        return None;
    }
    let ext = path.extension()?.to_str()?;
    if MD_EXT.iter().any(|x| ext.eq_ignore_ascii_case(x)) {
        Some(Kind::Md)
    } else if CODE_EXT.iter().any(|x| ext.eq_ignore_ascii_case(x)) {
        Some(Kind::Code)
    } else {
        None
    }
}
