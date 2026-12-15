//! Cursor and Grok Build are one provider, but not one command-line dialect.
//! Discovery runs only bounded public version/help commands, never a prompt.
use crate::platform;
use serde_json::{json, Value};
use std::{
    path::PathBuf,
    time::{Duration, Instant},
};

pub(crate) const FALLBACK: &str = "This Cursor CLI has no verified ACP transport. Use Terminal; Activity and UI answers are unavailable.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Dialect {
    Grok,
    Cursor,
    Unknown,
}

pub(crate) fn dialect(version: &str, help: &str) -> Dialect {
    if version.starts_with("grok 2.")
        && version.contains("[unified]")
        && help.contains("--cwd")
        && help.contains("--session-id")
    {
        Dialect::Grok
    } else if version.trim().starts_with("2026.")
        && help.contains("--workspace")
        && help.contains("--resume")
    {
        Dialect::Cursor
    } else {
        Dialect::Unknown
    }
}

pub(crate) fn executable() -> Option<PathBuf> {
    // Never use `cursor`, the editor, or an unrelated `agent` on PATH.
    platform::which("cursor-agent").or_else(|| platform::which("grok"))
}

pub(crate) fn capture(program: &str, args: &[&str]) -> Result<String, String> {
    let mut argv = vec![program.to_owned()];
    argv.extend(args.iter().map(|s| (*s).to_owned()));
    let mut command = platform::agent_command(&argv).map_err(|e| e.to_string())?;
    for key in ["CURSOR_API_KEY", "XAI_API_KEY", "GROK_API_KEY"] {
        command.env_remove(key);
    }
    let (status, out, _) = platform::run_bounded(
        &mut command,
        [128 * 1024, 16 * 1024],
        Instant::now() + Duration::from_secs(8),
        &|| false,
    )
    .map_err(|e| format!("Cursor capability probe failed: {e:?}"))?;
    if !status.success() {
        return Err("Cursor CLI capability probe failed".into());
    }
    String::from_utf8(out).map_err(|_| "Cursor CLI returned non-UTF-8 help".into())
}

pub(crate) fn discover(program: &str) -> Result<(Dialect, String), String> {
    let version = capture(program, &["--version"])?;
    let kind = dialect(&version, &capture(program, &["--help"])?);
    if kind == Dialect::Grok {
        let help = capture(program, &["agent", "--help"])?;
        if !help.contains("stdio") || !help.contains("--no-leader") {
            return Ok((Dialect::Unknown, version.trim().into()));
        }
    }
    Ok((kind, version.trim().into()))
}

/// Only the CLI's public authentication verdict is retained. Never inspect,
/// copy or return token files, token presence fields or account identifiers.
pub(crate) fn auth_status() -> &'static str {
    let Some(program) = executable() else {
        return "unknown";
    };
    let program = program.to_string_lossy();
    let Ok((Dialect::Grok, _)) = discover(&program) else {
        return "unknown";
    };
    let Ok(reply) = capture(&program, &["whoami", "--format", "json"]) else {
        return "unknown";
    };
    let Ok(reply) = serde_json::from_str::<Value>(&reply) else {
        return "unknown";
    };
    match reply["isAuthenticated"].as_bool() {
        Some(true) => "signed_in",
        Some(false) => "signed_out",
        None => "unknown",
    }
}

pub(crate) fn account(installed: bool) -> Value {
    json!({"id":"native-cursor","provider":"cursor","label":"Cursor",
        "home":"","native":true,"portable":false,"installed":installed,
        "launch_supported":installed,"native_login_supported":true,
        "credential_file":false,"auth_status":"unknown","account_status":"unknown",
        "permission_mode_supported":false,"model_options":[],"windows":[],
        "reason":"Uses the CLI's native subscription sign-in. Credentials are never imported. Models appear after the native session reports them; plan limits are available in the CLI."})
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dialect_requires_both_identity_and_public_flags() {
        assert_eq!(
            dialect(
                "grok 2.0.21 (87734434fd21, public 1.0.112) [unified]",
                "--cwd --session-id"
            ),
            Dialect::Grok
        );
        assert_eq!(
            dialect("2026.12.10-example", "--workspace --resume --print"),
            Dialect::Cursor
        );
        assert_eq!(
            dialect("grok 2.0.21", "--cwd --session-id"),
            Dialect::Unknown
        );
        assert_eq!(
            dialect("grok 3.0 [unified]", "--cwd --session-id"),
            Dialect::Unknown
        );
        assert_eq!(
            dialect("2026.12.10-example", "--cwd --single"),
            Dialect::Unknown
        );
    }
}
