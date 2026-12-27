//! One local, bounded CLI exchange per explicit manager action. The WebView
//! cannot name a path, command, peer, environment or live data projection.
use serde::Deserialize;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::time::Duration;
use tokio::sync::Semaphore;
use zerus_client_core::{
    actions::{Exit, Invocation},
    run::run_isolated_limited,
};

static WORK: Semaphore = Semaphore::const_new(1);
const MAX_FILE: usize = 8192;
const UNAVAILABLE: &str = "unavailable";

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "lowercase", deny_unknown_fields)]
pub(crate) enum Request {
    List,
    Check {
        text: String,
    },
    Install {
        text: String,
        id: String,
        digest: String,
        revision: u64,
    },
    Update {
        text: String,
        id: String,
        digest: String,
        revision: u64,
        current: String,
    },
    CatalogInstall {
        id: String,
        digest: String,
        revision: u64,
    },
    CatalogUpdate {
        id: String,
        digest: String,
        revision: u64,
        current: String,
    },
    Enable {
        id: String,
        digest: String,
        revision: u64,
    },
    Disable {
        id: String,
        digest: String,
        revision: u64,
    },
    Remove {
        id: String,
        digest: String,
        revision: u64,
    },
    Run {
        id: String,
        digest: String,
        grant: Grant,
        first: u16,
        second: u16,
    },
}

#[derive(Deserialize)]
pub(crate) enum Grant {
    #[serde(rename = "teams.progress/1")]
    Team,
    #[serde(rename = "activity.tool-outcomes/1")]
    Tools,
}

fn pin(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
}

fn invocation(request: Request) -> Result<Invocation, &'static str> {
    let bad = "input";
    let action = match &request {
        Request::List => "list",
        Request::Check { .. } => "check",
        Request::Install { .. } | Request::CatalogInstall { .. } => "install",
        Request::Update { .. } | Request::CatalogUpdate { .. } => "update",
        Request::Enable { .. } => "enable",
        Request::Disable { .. } => "disable",
        Request::Remove { .. } => "remove",
        Request::Run { .. } => "run",
    };
    let mut args = vec!["extension".into(), "wasm".into()];
    if matches!(
        &request,
        Request::CatalogInstall { .. } | Request::CatalogUpdate { .. }
    ) {
        args.push("catalog".into());
    }
    args.push(action.into());
    let mut stdin = None;
    let mut add_file = |text: String| -> Result<(), &'static str> {
        if text.is_empty() || text.len() > MAX_FILE {
            return Err(bad);
        }
        stdin = Some(text.into_bytes());
        Ok(())
    };
    let target = |id: String, digest: String| {
        if !pin(&digest)
            || !id.as_bytes().first().is_some_and(u8::is_ascii_lowercase)
            || id.len() > zerus_extension_contract::MAX_ID_BYTES
            || !id
                .bytes()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, b'.' | b'-'))
        {
            return Err(bad);
        }
        Ok([id, "--digest".into(), digest])
    };
    match request {
        Request::List => {}
        Request::Check { text } => {
            add_file(text)?;
            args.push("-".into());
        }
        Request::Run {
            id,
            digest,
            grant,
            first,
            second,
        } => {
            first.checked_add(second).ok_or(bad)?;
            args.extend(target(id, digest)?);
            let (grant, left, right) = match grant {
                Grant::Team => ("teams.progress/1", "--accepted", "--remaining"),
                Grant::Tools => ("activity.tool-outcomes/1", "--finished", "--failed"),
            };
            args.extend([
                "--grant".into(),
                grant.into(),
                left.into(),
                first.to_string(),
                right.into(),
                second.to_string(),
            ]);
        }
        change => {
            let (file, id, digest, revision, current) = match change {
                Request::Install {
                    text,
                    id,
                    digest,
                    revision,
                } => (Some(text), id, digest, revision, None),
                Request::Update {
                    text,
                    id,
                    digest,
                    revision,
                    current,
                } => (Some(text), id, digest, revision, Some(current)),
                Request::CatalogUpdate {
                    id,
                    digest,
                    revision,
                    current,
                } => (None, id, digest, revision, Some(current)),
                Request::CatalogInstall {
                    id,
                    digest,
                    revision,
                }
                | Request::Enable {
                    id,
                    digest,
                    revision,
                }
                | Request::Disable {
                    id,
                    digest,
                    revision,
                }
                | Request::Remove {
                    id,
                    digest,
                    revision,
                } => (None, id, digest, revision, None),
                _ => return Err(bad),
            };
            if let Some(text) = file {
                add_file(text)?;
                args.push("-".into());
            }
            if revision >= 1u64 << 53 {
                return Err(bad);
            }
            args.extend(target(id, digest)?);
            args.extend(["--revision".into(), revision.to_string()]);
            if let Some(old) = current {
                if !pin(&old) {
                    return Err(bad);
                }
                args.extend(["--current".into(), old]);
            }
        }
    }
    Ok(Invocation {
        args,
        stdin,
        timeout: Duration::from_secs(8),
        request_id: None,
    })
}

// Reject a mixed desktop/CLI installation before any read, mutation or run.
// The WebView cannot select the pin or pass a replacement catalog.
fn pin_catalog(call: &mut Invocation) {
    const BYTES: &[u8] = include_bytes!("../../../../examples/extensions/wasm-catalog.json");
    call.args.splice(
        2..2,
        [
            "--catalog-pin".into(),
            format!("{:x}", Sha256::digest(BYTES)),
        ],
    );
}

fn exchange(mut call: Invocation) -> Result<Value, &'static str> {
    let _guard = WORK.try_acquire().map_err(|_| "busy")?;
    let program = zerus_client_core::default_hgs();
    let home = std::env::var("HOME").map_err(|_| UNAVAILABLE)?;
    if !program.is_absolute() || !std::path::Path::new(&home).is_absolute() {
        return Err(UNAVAILABLE);
    }
    let mut env = vec![("HOME", home.as_str())];
    let xdg = std::env::var_os("XDG_DATA_HOME").filter(|s| !s.is_empty());
    if let Some(folder) = &xdg {
        if !std::path::Path::new(folder).is_absolute() {
            return Err(UNAVAILABLE);
        }
        env.push(("XDG_DATA_HOME", folder.to_str().ok_or(UNAVAILABLE)?));
    }
    let checking = call.args[2] == "check";
    pin_catalog(&mut call);
    match run_isolated_limited(&program, &call, &env, 64 * 1024) {
        Ok(Exit::Code {
            code: 0,
            stdout,
            stderr,
        }) if stderr.is_empty() => {
            let value: Value = serde_json::from_slice(&stdout).map_err(|_| UNAVAILABLE)?;
            if value["apiVersion"] != 1 || value.get("error").is_some() {
                return Err(UNAVAILABLE);
            }
            Ok(value)
        }
        Ok(Exit::Code { stderr, .. }) => {
            let value: Value = serde_json::from_str(&stderr).unwrap_or_default();
            Err(match value["error"].as_str() {
                Some("catalog-pin") => "catalog-pin",
                Some("withdrawn") => "withdrawn",
                Some("revoked") => "revoked",
                Some("digest") if checking => "invalid",
                Some(
                    "stale" | "revision" | "digest" | "current" | "installed" | "unchanged"
                    | "disabled",
                ) => "stale",
                Some(
                    "module" | "abi" | "id" | "invalid" | "input" | "version" | "package" | "grant"
                    | "schema",
                ) => "invalid",
                Some("trap" | "fuel" | "timeout" | "result" | "worker") => "execution",
                Some("busy") => "busy",
                _ => UNAVAILABLE,
            })
        }
        _ => Err(UNAVAILABLE),
    }
}

#[tauri::command]
pub(crate) async fn extension_wasm(
    identity: tauri::State<'_, crate::identity::Identity>,
    request: Request,
) -> Result<Value, &'static str> {
    if !identity.is_switch()
        || !cfg!(any(
            target_os = "macos",
            all(
                target_os = "linux",
                any(target_arch = "aarch64", target_arch = "x86_64")
            )
        ))
        || std::env::var_os("ZERUS_CLIENT_REPLAY").is_some_and(|s| !s.is_empty())
    {
        return Err(UNAVAILABLE);
    }
    let call = invocation(request)?;
    tauri::async_runtime::spawn_blocking(move || exchange(call))
        .await
        .map_err(|_| UNAVAILABLE)?
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn catalog_changes_use_only_the_embedded_source_and_current_pins() {
        let hash = "3".repeat(64);
        let old = "4".repeat(64);
        let mut req = json!({"action":"catalogupdate","id":"ember.phase-progress","digest":hash,"revision":7,"current":old});
        let mut call = invocation(serde_json::from_value(req.clone()).unwrap()).unwrap();
        assert_eq!(
            call.args[2..],
            [
                "catalog",
                "update",
                "ember.phase-progress",
                "--digest",
                &hash,
                "--revision",
                "7",
                "--current",
                &old
            ]
        );
        assert!(call.stdin.is_none());
        pin_catalog(&mut call);
        assert!(pin(&call.args[3]));
        assert_eq!(call.args[2], "--catalog-pin");
        req["text"] = json!("untrusted");
        assert!(serde_json::from_value::<Request>(req).is_err());
    }
    #[test]
    fn install_passes_reviewed_bytes_only_on_stdin() {
        let hash = "a".repeat(64);
        let req = json!({"action":"update","text":"example","id":"demo.rate","digest":hash,"revision":7,"current":hash});
        let call = invocation(serde_json::from_value(req).unwrap()).unwrap();
        assert_eq!(
            call.args,
            [
                "extension",
                "wasm",
                "update",
                "-",
                "demo.rate",
                "--digest",
                &hash,
                "--revision",
                "7",
                "--current",
                &hash
            ]
        );
        assert_eq!(call.stdin.unwrap(), b"example");
        assert!(invocation(Request::Check {
            text: "a".repeat(MAX_FILE + 1)
        })
        .is_err());
    }
    #[test]
    fn run_cannot_accept_paths_or_other_grants() {
        let hash = "4".repeat(64);
        let req = json!({"action":"run","id":"demo.rate","digest":hash,"grant":"teams.progress/1","first":3,"second":2});
        let call = invocation(serde_json::from_value(req.clone()).unwrap()).unwrap();
        assert_eq!(
            call.args,
            [
                "extension",
                "wasm",
                "run",
                "demo.rate",
                "--digest",
                &hash,
                "--grant",
                "teams.progress/1",
                "--accepted",
                "3",
                "--remaining",
                "2"
            ]
        );
        for (field, v) in [
            ("path", json!("example")),
            ("grant", json!("all")),
            ("id", json!("../x")),
            ("first", json!(65535)),
            ("second", json!(-1)),
            ("digest", json!("0")),
        ] {
            let mut invalid = req.clone();
            invalid[field] = v;
            assert!(serde_json::from_value::<Request>(invalid)
                .ok()
                .and_then(|v| invocation(v).ok())
                .is_none());
        }
    }
}
