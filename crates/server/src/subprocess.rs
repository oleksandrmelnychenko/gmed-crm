//! Sanitized subprocess builders for external binaries operating on untrusted
//! user uploads (`tesseract`, `pdftoppm`, `soffice`, `clamdscan`/`clamscan`).
//!
//! Calling `.env_clear()` ensures backend secrets (`DATABASE_URL`,
//! `JWT_SECRET`, `MESSAGE_ENCRYPTION_KEYS`, `GMED_*`, `*_API_KEY`, etc.) are
//! never inherited by native parsers, OCR engines, or office converters.

use std::ffi::OsStr;

const SAFE_ENV_ALLOWLIST: &[&str] = &[
    "PATH",
    "TMPDIR",
    "TEMP",
    "TMP",
    "LANG",
    "LC_ALL",
    "LC_CTYPE",
    "TZ",
    "TESSDATA_PREFIX",
    "FONTCONFIG_PATH",
    "FONTCONFIG_FILE",
    "XDG_CACHE_HOME",
    "XDG_CONFIG_HOME",
    "LD_LIBRARY_PATH",
    "DYLD_LIBRARY_PATH",
    "DYLD_FALLBACK_LIBRARY_PATH",
    "SYSTEMROOT",
    "WINDIR",
];

const FALLBACK_PATH: &str = "/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin";

fn collect_safe_env() -> Vec<(String, String)> {
    let mut vars = Vec::with_capacity(SAFE_ENV_ALLOWLIST.len());
    let mut has_path = false;
    for &key in SAFE_ENV_ALLOWLIST {
        if let Ok(value) = std::env::var(key) {
            if key == "PATH" {
                has_path = true;
            }
            vars.push((key.to_string(), value));
        }
    }
    if !has_path {
        vars.push(("PATH".to_string(), FALLBACK_PATH.to_string()));
    }
    vars
}

pub(crate) fn sanitized_tokio_command(program: impl AsRef<OsStr>) -> tokio::process::Command {
    let mut command = tokio::process::Command::new(program);
    command.env_clear();
    command.envs(collect_safe_env());
    command
}

pub(crate) fn sanitized_std_command(program: impl AsRef<OsStr>) -> std::process::Command {
    let mut command = std::process::Command::new(program);
    command.env_clear();
    command.envs(collect_safe_env());
    command
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitized_env_excludes_backend_secrets_and_keeps_path() {
        let env = collect_safe_env();
        let keys: std::collections::HashSet<&str> =
            env.iter().map(|(key, _)| key.as_str()).collect();
        assert!(keys.contains("PATH"));
        for forbidden in [
            "DATABASE_URL",
            "JWT_SECRET",
            "MESSAGE_ENCRYPTION_KEYS",
            "GMED_MAIL_API_KEY",
            "GMED_MT_API_KEY",
            "INVOICE_PARSER_API_KEY",
            "SKRIBBLE_API_KEY",
            "GMED_OPENAI_API_KEY",
        ] {
            assert!(
                !keys.contains(forbidden),
                "secret env var {forbidden} must never be forwarded to child processes"
            );
        }
    }
}
