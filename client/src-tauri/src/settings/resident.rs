//! Local resident services. The webview can identify a proposal, but only
//! native code can construct the reviewed request sent to the installed CLI.
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::ffi::OsString;
use std::path::Path;
use std::time::Duration;
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind};
use tokio::sync::Semaphore;
use zerus_client_core::{
    actions::{Exit, Invocation},
    run::run_isolated_limited,
    text,
};

static WORK: Semaphore = Semaphore::const_new(1);
const UNAVAILABLE: &str = "unavailable";
const SEARCH_PATH: &str = "/usr/local/bin:/usr/bin:/bin";
type Result<T> = std::result::Result<T, &'static str>;

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "lowercase", deny_unknown_fields)]
pub(crate) enum Request {
    List {},
    Act { pin: Pin, id: u32 },
    Reject { pin: Pin },
    Revoke { pin: Pin },
    Approve { pin: Pin, token: String },
}

#[derive(Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub(crate) struct Pin {
    generation: String,
    revision: u64,
}

fn uuid(s: &str) -> bool {
    uuid::Uuid::parse_str(s).is_ok_and(|id| !id.is_nil() && id.to_string() == s)
}

impl Pin {
    fn valid(&self) -> bool {
        uuid(&self.generation) && (1..(1 << 53)).contains(&self.revision)
    }
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Reply {
    entries: Vec<Entry>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    id: String,
    sha256: String,
    pin: Pin,
    enabled: bool,
    target: Target,
    status: String,
    page: Surface,
    tab: Surface,
    pending: Option<Proposal>,
    admitted: bool,
    last: Option<Receipt>,
}

#[derive(Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Target {
    name: String,
    session_id: String,
    run_id: String,
    conversation_id: String,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Proposal {
    text: String,
    token: String,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Receipt {
    token: String,
    outcome: String,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Surface {
    title: String,
    rows: Vec<Row>,
    actions: Vec<Action>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Row {
    label: String,
    value: String,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Action {
    id: u32,
    label: String,
}

// The service protocol uses single-line, bounded labels. In particular,
// neither a session name nor a proposal can inject new dialog fields.
fn label(s: &str, limit: usize) -> bool {
    !s.trim().is_empty()
        && s.len() <= limit
        && !s.chars().any(|c| {
            c.is_control()
                || matches!(c, '\u{061c}' | '\u{200e}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        })
}

fn package_id(id: &str) -> bool {
    id.len() <= 80
        && id.contains('.')
        && !matches!(id.split('.').next(), Some("studio" | "zerus" | "review"))
        && id.split('.').all(|part| {
            (1..=40).contains(&part.len())
                && part.as_bytes()[0].is_ascii_lowercase()
                && !part.ends_with('-')
                && part
                    .bytes()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
        })
}

impl Entry {
    fn valid(&self) -> bool {
        let target = &self.target;
        let mut actions = std::collections::BTreeSet::new();
        self.pin.valid()
            && package_id(&self.id)
            && self.sha256.len() == 64
            && self
                .sha256
                .bytes()
                .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
            && label(&target.name, 256)
            && !target.name.contains('\\')
            && target
                .name
                .split('/')
                .all(|part| !matches!(part, "" | "." | ".."))
            && uuid(&target.session_id)
            && uuid(&target.run_id)
            && uuid(&target.conversation_id)
            && matches!(
                self.status.as_str(),
                "waiting" | "idle" | "busy" | "offline" | "paused" | "fault"
            )
            && (self.enabled || (self.status == "fault" && self.pending.is_none()))
            && (!self.admitted || self.pending.is_some())
            && self
                .pending
                .as_ref()
                .is_none_or(|p| uuid(&p.token) && label(&p.text, 512))
            && self.last.as_ref().is_none_or(|r| {
                uuid(&r.token) && matches!(r.outcome.as_str(), "accepted" | "refused" | "unknown")
            })
            && [&self.page, &self.tab].into_iter().all(|s| {
                label(&s.title, 80)
                    && s.rows.len() <= 12
                    && s.actions.len() <= 4
                    && s.rows
                        .iter()
                        .all(|r| label(&r.label, 80) && label(&r.value, 160))
                    && s.actions
                        .iter()
                        .all(|a| a.id != 0 && actions.insert(a.id) && label(&a.label, 80))
            })
    }
}

fn reply(bytes: &[u8]) -> Result<Reply> {
    let list: Reply = serde_json::from_slice(bytes).map_err(|_| UNAVAILABLE)?;
    let mut generations = std::collections::BTreeSet::new();
    if list.entries.len() > 4
        || !list
            .entries
            .iter()
            .all(|e| e.valid() && generations.insert(&e.pin.generation))
    {
        return Err(UNAVAILABLE);
    }
    Ok(list)
}

fn execute(
    request: Request,
    mut exchange: impl FnMut(Value) -> Result<Reply>,
    confirm: impl FnOnce(&Entry, Option<&str>) -> Result<bool>,
) -> Result<Reply> {
    let (pin, token) = match request {
        Request::List {} => return exchange(json!({"op":"list"})),
        Request::Act { pin, id } if pin.valid() && id != 0 => {
            return exchange(json!({"op":"act","pin":pin,"id":id}));
        }
        Request::Reject { pin } if pin.valid() => {
            return exchange(json!({"op":"reject","pin":pin}))
        }
        Request::Revoke { pin } if pin.valid() => (pin, None),
        Request::Approve { pin, token } if pin.valid() && uuid(&token) => (pin, Some(token)),
        _ => return Err("invalid"),
    };

    let list = exchange(json!({"op":"list"}))?;
    let entry = list
        .entries
        .iter()
        .find(|e| e.enabled && e.pin == pin)
        .ok_or("stale")?;
    let Some(token) = token else {
        if !confirm(entry, None)? {
            return Err("cancelled");
        }
        // Revocation covers the installation. A timer may have advanced
        // its revision while the dialog was open. Re-read only that same
        // installation and destination, then attempt one compare-and-set.
        let current = exchange(json!({"op":"list"}))?;
        let same = current
            .entries
            .iter()
            .find(|e| {
                e.enabled
                    && e.pin.generation == entry.pin.generation
                    && e.pin.revision >= entry.pin.revision
                    && e.id == entry.id
                    && e.sha256 == entry.sha256
                    && e.target == entry.target
            })
            .ok_or("stale")?;
        return exchange(json!({"op":"revoke","pin":same.pin}));
    };
    let proposal = entry
        .pending
        .as_ref()
        .filter(|p| {
            p.token == token
                && entry.status == "idle"
                && !entry.admitted
                && entry
                    .last
                    .as_ref()
                    .is_none_or(|last| last.token != p.token && last.outcome != "unknown")
        })
        .ok_or("stale")?;
    if proposal.text.trim() != proposal.text
        || zerus_client_core::send::is_terminal_command(&proposal.text)
    {
        return Err("invalid");
    }
    if !confirm(entry, Some(&proposal.text))? {
        return Err("cancelled");
    }
    // The CLI rechecks every field against the live proposal before admission.
    // Never reconstruct this review from the renderer or retry on uncertainty.
    exchange(json!({"op":"approve","pin":entry.pin,"review":{
        "id":entry.id,"sha256":entry.sha256,"target":entry.target,
        "token":proposal.token,"text":proposal.text,
    }}))
}

fn dialog_body(entry: &Entry, message: Option<&str>) -> String {
    use crate::native_text::render;
    let target = &entry.target;
    let mut lines = vec![
        render(&text!("On this computer")),
        format!("{}: {}", render(&text!("Package")), entry.id),
        format!("SHA-256: {}", entry.sha256),
        String::new(),
        format!("{}: {}", render(&text!("Session")), target.name),
        format!("{}: {}", render(&text!("Session ID")), target.session_id),
        format!("{}: {}", render(&text!("Run ID")), target.run_id),
        format!(
            "{}: {}",
            render(&text!("Conversation")),
            target.conversation_id
        ),
    ];
    if let Some(message) = message {
        lines.extend([String::new(), render(&text!("Message")), message.to_owned()]);
    }
    // rfd's GTK backend passes secondary text to GTK as a format string.
    lines.join("\n").replace('%', "%%")
}

fn confirm(app: &tauri::AppHandle, entry: &Entry, message: Option<&str>) -> Result<bool> {
    use crate::native_text::render;
    let window = crate::main_window(app).ok_or(UNAVAILABLE)?;
    let (title, button) = if message.is_some() {
        (text!("Send message"), text!("Send"))
    } else {
        (text!("Revoke"), text!("Revoke"))
    };
    let accepted = app
        .dialog()
        .message(dialog_body(entry, message))
        .title(render(&title))
        .parent(&window)
        .kind(MessageDialogKind::Warning)
        .buttons(MessageDialogButtons::OkCancelCustom(
            render(&button),
            render(&text!("Cancel")),
        ))
        .blocking_show();
    Ok(accepted && crate::main_window(app).is_some())
}

fn send_allowed(app: &tauri::AppHandle, program: &Path) -> bool {
    use tauri::Manager;
    if crate::desktop_service::mode() {
        return app
            .try_state::<crate::commands::AppState>()
            .and_then(|state| state.desktop_service())
            .is_some_and(|service| service.resident_send_allowed(program));
    }
    // In native mode the startup proof pins the selected helper. Only the
    // CLI can establish that this proposal still has a live background host.
    app.try_state::<crate::desktop_ownership::NativeReady>()
        .is_some_and(|ready| ready.helper().ok() == Some(program))
}

fn guarded_confirmation(
    sending: bool,
    allowed: impl Fn() -> bool,
    dialog: impl FnOnce() -> Result<bool>,
) -> Result<bool> {
    // Recovering, disconnected and read-only clients can still revoke access.
    if sending && !allowed() {
        return Err("stale");
    }
    let accepted = dialog()?;
    if accepted && sending && !allowed() {
        return Err("stale");
    }
    Ok(accepted)
}

fn environment(get: impl Fn(&str) -> Option<OsString>) -> Result<Vec<(&'static str, String)>> {
    if ["HGS_SESSION", "HGS_SESSION_ID", "HGS_RUN_ID", "HGS_AGENT"]
        .iter()
        .any(|key| get(key).is_some())
        || ["ZERUS_CLIENT_REPLAY", "ZERUS_CLIENT_HGS"]
            .iter()
            .any(|key| get(key).is_some_and(|s| !s.is_empty()))
    {
        return Err(UNAVAILABLE);
    }
    let mut env = vec![("PATH", SEARCH_PATH.to_owned())];
    for key in [
        "HOME",
        "HGS_CONFIG_DIR",
        "HGS_STATE_DIR",
        "XDG_STATE_HOME",
        "TMUX_TMPDIR",
    ] {
        match get(key) {
            Some(path) if Path::new(&path).is_absolute() => {
                env.push((key, path.into_string().map_err(|_| UNAVAILABLE)?))
            }
            None if key != "HOME" => {}
            _ => return Err(UNAVAILABLE),
        }
    }
    Ok(env)
}

fn invocation(request: &Value) -> Result<Invocation> {
    let bytes = serde_json::to_vec(request).map_err(|_| "invalid")?;
    if bytes.len() > 8192 {
        return Err("invalid");
    }
    Ok(Invocation {
        args: vec!["extension".into(), "resident".into()],
        stdin: Some(bytes),
        timeout: Duration::from_secs(12),
        request_id: None,
    })
}

fn exchange(program: &Path, env: &[(&str, &str)], request: Value) -> Result<Reply> {
    let failure = if request["op"] == "approve" {
        "unknown"
    } else {
        UNAVAILABLE
    };
    match run_isolated_limited(program, &invocation(&request)?, env, 64 * 1024) {
        Ok(Exit::Code {
            code: 0,
            stdout,
            stderr,
        }) if stderr.is_empty() => reply(&stdout).map_err(|_| failure),
        Ok(Exit::Code { code, stderr, .. }) if code != 0 => {
            let error: Value = serde_json::from_str(&stderr).unwrap_or_default();
            Err(match error["error"].as_str() {
                Some("busy") => "busy",
                Some("stale" | "target" | "pending" | "review" | "command" | "revoked") => "stale",
                Some("invalid" | "input" | "size") => "invalid",
                Some("unknown") => "unknown",
                _ => failure,
            })
        }
        _ => Err(failure),
    }
}

#[tauri::command]
pub(crate) async fn extension_resident(
    app: tauri::AppHandle,
    window: tauri::Webview,
    identity: tauri::State<'_, crate::identity::Identity>,
    request: Request,
) -> Result<Reply> {
    if !cfg!(all(
        target_os = "linux",
        any(target_arch = "aarch64", target_arch = "x86_64")
    )) || !identity.is_switch()
        || window.label() != crate::MAIN_WINDOW
    {
        return Err(UNAVAILABLE);
    }
    let guard = WORK.try_acquire().map_err(|_| "busy")?;
    let env = environment(|key| std::env::var_os(key))?;
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = guard;
        let env: Vec<_> = env
            .iter()
            .map(|(key, value)| (*key, value.as_str()))
            .collect();
        let home = env
            .iter()
            .find(|(key, _)| *key == "HOME")
            .ok_or(UNAVAILABLE)?
            .1;
        // Match the Linux preview's desktop admission. No PATH lookup or
        // fallback to another installation between reading and confirming.
        let program = Path::new(home).join(".local/bin/hgs");
        execute(
            request,
            |req| exchange(&program, &env, req),
            |entry, message| {
                guarded_confirmation(
                    message.is_some(),
                    || send_allowed(&app, &program),
                    || confirm(&app, entry, message),
                )
            },
        )
    })
    .await
    .map_err(|_| UNAVAILABLE)?
}

#[cfg(test)]
mod tests;
