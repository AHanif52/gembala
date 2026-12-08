//! Small per-OS differences (TECH 21.1): the commands and folders whose name changes between macOS and Linux.
//! Everything else lives in the shared code; a caller here must not need an `if cfg!` of its own.

use std::path::PathBuf;

/// System `curl`: the macOS one; on Linux from PATH (Debian/Ubuntu package it, a newer one may sit elsewhere).
pub fn curl() -> &'static str {
    if cfg!(target_os = "macos") { "/usr/bin/curl" } else { "curl" }
}

/// Shell command printing a stored secret (FR-33, SEC-32: the pane shell reads it, the daemon never sees the value).
/// macOS Keychain through `security`; Linux Secret Service through `secret-tool` (same service/account words).
/// `service`/`account` come from `profile::ok_ref`, which allows no quote.
pub fn secret_cmd(service: &str, account: &str) -> String {
    if cfg!(target_os = "macos") {
        format!("security find-generic-password -w -s '{service}' -a '{account}'")
    } else {
        format!("secret-tool lookup service '{service}' account '{account}'")
    }
}

/// App folder name under `~/Library/Application Support` (macOS).
const MACOS_CONFIG_DIR: &str = if cfg!(feature = "next") { "Gembala Next" } else { "Gembala" };
/// App folder name under XDG config/runtime dirs (Linux) and `$TMPDIR` (macOS/Linux fallback).
const UNIX_APP_DIR: &str = if cfg!(feature = "next") { "gembala-next" } else { "gembala" };

/// Config folder: `~/Library/Application Support/Gembala` (`Gembala Next` with feature `next`) on macOS,
/// `$XDG_CONFIG_HOME/gembala` (`~/.config/gembala`, or `gembala-next` with feature `next`) on Linux.
/// `None` without a home folder.
pub fn config_dir() -> Option<PathBuf> {
    if cfg!(target_os = "macos") {
        let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| "/".into());
        return Some(home.join("Library/Application Support").join(MACOS_CONFIG_DIR));
    }
    if let Some(x) = std::env::var_os("XDG_CONFIG_HOME").filter(|x| !x.is_empty()) {
        return Some(PathBuf::from(x).join(UNIX_APP_DIR));
    }
    std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config").join(UNIX_APP_DIR))
}

/// Gembala v1 config folder (`Gembala` on macOS, `gembala` on Linux), used only by the one-time
/// account import when running with feature `next`.
#[cfg(any(feature = "next", test))]
pub fn v1_config_dir() -> Option<PathBuf> {
    if cfg!(target_os = "macos") {
        let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| "/".into());
        return Some(home.join("Library/Application Support/Gembala"));
    }
    if let Some(x) = std::env::var_os("XDG_CONFIG_HOME").filter(|x| !x.is_empty()) {
        return Some(PathBuf::from(x).join("gembala"));
    }
    std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config/gembala"))
}

/// Run folder: `$TMPDIR/gembala` (`$TMPDIR/gembala-next` with feature `next`) on macOS (already per user);
/// `$XDG_RUNTIME_DIR/gembala` (`gembala-next` with feature `next`) on Linux, `$TMPDIR/...` as the fallback
/// when the session has no runtime folder. `ensure_private_dir` still checks the owner and mode.
pub fn runtime_dir() -> PathBuf {
    if cfg!(target_os = "macos") {
        return std::env::var_os("TMPDIR").map(PathBuf::from).unwrap_or_else(|| "/tmp".into()).join(UNIX_APP_DIR);
    }
    if let Some(x) = std::env::var_os("XDG_RUNTIME_DIR").filter(|x| !x.is_empty()) {
        return PathBuf::from(x).join(UNIX_APP_DIR);
    }
    std::env::var_os("TMPDIR").map(PathBuf::from).unwrap_or_else(|| "/tmp".into()).join(UNIX_APP_DIR)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_and_runtime_dir_match_feature() {
        let cfg = config_dir().expect("config_dir");
        let run = runtime_dir();
        let cfg_name = cfg.file_name().and_then(|s| s.to_str()).unwrap_or("");
        let run_name = run.file_name().and_then(|s| s.to_str()).unwrap_or("");

        if cfg!(feature = "next") {
            let expected_cfg = if cfg!(target_os = "macos") { "Gembala Next" } else { "gembala-next" };
            let v1_cfg = if cfg!(target_os = "macos") { "Gembala" } else { "gembala" };
            assert_eq!(cfg_name, expected_cfg);
            assert_ne!(cfg_name, v1_cfg);
            assert_eq!(run_name, "gembala-next");
            assert_ne!(run_name, "gembala");
        } else {
            let expected_cfg = if cfg!(target_os = "macos") { "Gembala" } else { "gembala" };
            assert_eq!(cfg_name, expected_cfg);
            assert_eq!(run_name, "gembala");
        }
        let v1_name = v1_config_dir().and_then(|p| p.file_name().map(|s| s.to_string_lossy().into_owned())).unwrap_or_default();
        assert_eq!(v1_name, if cfg!(target_os = "macos") { "Gembala" } else { "gembala" });
    }
}
