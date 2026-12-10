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

pub fn kind(path: &Path) -> Option<Kind> {
    let ext = path.extension()?.to_str()?;
    if MD_EXT.iter().any(|x| ext.eq_ignore_ascii_case(x)) {
        Some(Kind::Md)
    } else if CODE_EXT.iter().any(|x| ext.eq_ignore_ascii_case(x)) {
        Some(Kind::Code)
    } else {
        None
    }
}
