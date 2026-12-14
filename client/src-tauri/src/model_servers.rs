//! the Model servers tab and Settings > Model servers. Every call
//! is client/core's guarded `hgs model-server ...` on this computer; the last
//! list read is kept here so Save and Delete send the whole list with a check for concurrent edits.
use std::collections::BTreeMap;
use std::sync::{Mutex, PoisonError};
use tauri::State;
use zerus_client_core::default_hgs;
use zerus_client_core::model_servers::{
    self as core, Form, Logs, Op, Server, Status, TestResult, UpPoll, UpStart,
};
use zerus_client_core::text::Text;

pub struct ModelServers {
    replay: bool,
    list: Mutex<Option<(Vec<Server>, Vec<serde_json::Value>)>>,
}

impl ModelServers {
    pub fn new(replay: bool) -> Self {
        Self {
            replay,
            list: Mutex::new(None),
        }
    }
    fn snapshot(&self) -> Result<(Vec<Server>, Vec<serde_json::Value>), Text> {
        self.list
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
            .ok_or_else(|| Text::verbatim("Read the server list before saving"))
    }
    fn stored(&self) -> Vec<Server> {
        self.snapshot().map(|(list, _)| list).unwrap_or_default()
    }
    fn keep(&self, value: &serde_json::Value) -> Result<Vec<Server>, String> {
        let rows = value["servers"]
            .as_array()
            .ok_or("Invalid model server list")?;
        let servers = core::parse_list(value);
        if rows.len() != servers.len() {
            return Err("Invalid model server list".into());
        }
        *self.list.lock().unwrap_or_else(PoisonError::into_inner) =
            Some((servers.clone(), rows.clone()));
        Ok(servers)
    }
    fn server(&self, name: &str) -> Server {
        self.stored()
            .into_iter()
            .find(|s| s.name == name)
            .unwrap_or_default()
    }
}

/// Runs one operation off the UI thread; a replay runs no hgs.
async fn call(replay: bool, op: Op) -> Result<serde_json::Value, String> {
    if replay {
        return Err("Model servers need hgs; a replay has none.".into());
    }
    tauri::async_runtime::spawn_blocking(move || core::run(&default_hgs(), &op))
        .await
        .map_err(|error| error.to_string())?
}

/// List configured servers on this computer.
#[tauri::command]
pub async fn model_servers_list(
    window: tauri::WebviewWindow,
    servers: State<'_, ModelServers>,
) -> Result<Vec<Server>, String> {
    if window.label() != crate::MAIN_WINDOW {
        return Err("Use the main window".into());
    }
    let listed = call(servers.replay, Op::List).await?;
    servers.keep(&listed)
}

#[tauri::command]
pub async fn model_server_status(
    window: tauri::WebviewWindow,
    servers: State<'_, ModelServers>,
    server: String,
) -> Result<Status, String> {
    if window.label() != crate::MAIN_WINDOW {
        return Err("Use the main window".into());
    }
    let reply = call(
        servers.replay,
        Op::Status {
            server: server.clone(),
        },
    )
    .await;
    Ok(core::parse_status(
        &servers.server(&server),
        reply.as_ref().map_err(String::as_str),
    ))
}

#[tauri::command]
pub async fn model_server_up(
    window: tauri::WebviewWindow,
    servers: State<'_, ModelServers>,
    server: String,
    model: String,
) -> Result<UpStart, String> {
    if window.label() != crate::MAIN_WINDOW {
        return Err("Use the main window".into());
    }
    let reply = call(
        servers.replay,
        Op::Up {
            server: server.clone(),
            model: model.clone(),
        },
    )
    .await;
    Ok(core::up_started(
        &server,
        &model,
        reply.as_ref().map_err(String::as_str),
    ))
}

/// One read of a detached Up's run; `expired` once its time limit passed.
#[tauri::command]
pub async fn model_server_up_result(
    window: tauri::WebviewWindow,
    servers: State<'_, ModelServers>,
    server: String,
    model: String,
    id: String,
    expired: bool,
) -> Result<UpPoll, String> {
    if window.label() != crate::MAIN_WINDOW {
        return Err("Use the main window".into());
    }
    let reply = call(servers.replay, Op::UpResult { id: id.clone() }).await;
    Ok(core::up_poll(
        &server,
        &model,
        &id,
        reply.as_ref().map_err(String::as_str),
        expired,
    ))
}

#[tauri::command]
pub async fn model_server_sessions(
    window: tauri::WebviewWindow,
    servers: State<'_, ModelServers>,
    server: String,
) -> Result<BTreeMap<String, Vec<String>>, Text> {
    if window.label() != crate::MAIN_WINDOW {
        return Err(Text::verbatim("Use the main window"));
    }
    let reply = call(servers.replay, Op::Sessions { server }).await;
    core::sessions_by_model(reply.as_ref().map_err(String::as_str))
}

/// One confirmed Down: its failure, if any.
#[tauri::command]
pub async fn model_server_down(
    window: tauri::WebviewWindow,
    servers: State<'_, ModelServers>,
    server: String,
    model: String,
) -> Result<Option<Text>, String> {
    if window.label() != crate::MAIN_WINDOW {
        return Err("Use the main window".into());
    }
    let reply = call(servers.replay, Op::Down { server, model }).await;
    Ok(core::down_failure(reply.as_ref().map_err(String::as_str)))
}

/// model-catalog/2: one confirmed variant change (a running service restarts
/// with `restart`); its failure, if any.
#[tauri::command]
pub async fn model_server_variant(
    window: tauri::WebviewWindow,
    servers: State<'_, ModelServers>,
    server: String,
    model: String,
    variant: String,
    restart: bool,
) -> Result<Option<Text>, String> {
    if window.label() != crate::MAIN_WINDOW {
        return Err("Use the main window".into());
    }
    let reply = call(
        servers.replay,
        Op::Variant {
            server,
            model,
            variant,
            restart,
        },
    )
    .await;
    Ok(core::down_failure(reply.as_ref().map_err(String::as_str)))
}

#[tauri::command]
pub async fn model_server_logs(
    window: tauri::WebviewWindow,
    servers: State<'_, ModelServers>,
    server: String,
    model: String,
) -> Result<Logs, Text> {
    if window.label() != crate::MAIN_WINDOW {
        return Err(Text::verbatim("Use the main window"));
    }
    let reply = call(servers.replay, Op::Logs { server, model }).await;
    core::logs(reply.as_ref().map_err(String::as_str))
}

async fn save(
    servers: &ModelServers,
    expected: Vec<serde_json::Value>,
    list: Vec<serde_json::Value>,
) -> Result<Vec<Server>, Text> {
    let reply = call(
        servers.replay,
        Op::Save {
            servers: list,
            expected,
        },
    )
    .await;
    if let Some(why) = core::save_refusal(reply.as_ref().map_err(String::as_str)) {
        return Err(why);
    }
    servers
        .keep(&reply.unwrap_or_default())
        .map_err(Text::verbatim)
}

/// Save: the whole list, this form in its server's place.
#[tauri::command]
pub async fn model_server_save(
    window: tauri::WebviewWindow,
    servers: State<'_, ModelServers>,
    form: Form,
) -> Result<Vec<Server>, Text> {
    if window.label() != crate::MAIN_WINDOW {
        return Err(Text::verbatim("Use the main window"));
    }
    let (stored, expected) = servers.snapshot()?;
    if !form.was.is_empty() && !stored.iter().any(|row| row.name == form.was) {
        return Err(Text::verbatim(
            "Model server changed. Reload before saving.",
        ));
    }
    let list = core::saved_list(&stored, &form);
    save(&servers, expected, list).await
}

/// Delete server (confirmed by the owner first): every other server.
#[tauri::command]
pub async fn model_server_delete(
    window: tauri::WebviewWindow,
    servers: State<'_, ModelServers>,
    name: String,
) -> Result<Vec<Server>, Text> {
    if window.label() != crate::MAIN_WINDOW {
        return Err(Text::verbatim("Use the main window"));
    }
    let (stored, expected) = servers.snapshot()?;
    let list = core::without(&stored, &name);
    save(&servers, expected, list).await
}

/// Test API (`api`) or Test status (`status`): once, nothing saved.
#[tauri::command]
pub async fn model_server_test(
    window: tauri::WebviewWindow,
    servers: State<'_, ModelServers>,
    form: Form,
    what: String,
) -> Result<TestResult, String> {
    if window.label() != crate::MAIN_WINDOW {
        return Err("Use the main window".into());
    }
    let server = form.server(&servers.stored(), what == "status");
    let reply = call(servers.replay, Op::Test { server }).await;
    Ok(core::test_result(
        &what,
        &form.base_url,
        reply.as_ref().map_err(String::as_str),
    ))
}

/// Test logs: the saved server's logs once, with a model its status listed.
#[tauri::command]
pub async fn model_server_test_logs(
    window: tauri::WebviewWindow,
    servers: State<'_, ModelServers>,
    form: Form,
    model: String,
) -> Result<TestResult, String> {
    if window.label() != crate::MAIN_WINDOW {
        return Err("Use the main window".into());
    }
    let stored = servers.server(&form.was);
    let saved = (!form.was.is_empty() && stored.name == form.was).then_some(&stored);
    let ready = core::logs_test(saved, &form.logs, &model, None);
    if ready.text.english() != "Not read" {
        return Ok(ready);
    }
    let reply = call(
        servers.replay,
        Op::Logs {
            server: form.was.clone(),
            model: model.clone(),
        },
    )
    .await;
    Ok(core::logs_test(
        saved,
        &form.logs,
        &model,
        Some(reply.as_ref().map_err(String::as_str)),
    ))
}

/// Start one tracked native session with an explicitly chosen model.
#[tauri::command]
pub async fn model_server_session(
    window: tauri::WebviewWindow,
    servers: State<'_, ModelServers>,
    agent: String,
    folder: String,
    tag: String,
    server: String,
    model: String,
) -> Result<(), String> {
    if window.label() != crate::MAIN_WINDOW {
        return Err("Use the main window".into());
    }
    if servers.replay {
        return Err("Model servers need hgs; a replay has none.".into());
    }
    if std::env::var("HGS_MODEL_SERVERS_PREVIEW").as_deref() != Ok("1") {
        return Err("Model server sessions are in preview".into());
    }
    if !std::path::Path::new(&folder).is_absolute() || !std::path::Path::new(&folder).is_dir() {
        return Err("Choose an existing absolute folder on this computer.".into());
    }
    let launch = uuid::Uuid::new_v4().to_string();
    let call = core::session_launch(&agent, &folder, &tag, &server, &model, &launch)?;
    tauri::async_runtime::spawn_blocking(move || core::launch(&default_hgs(), &call))
        .await
        .map_err(|error| error.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_kept_list_is_what_save_and_delete_send() {
        let servers = ModelServers::new(false);
        let listed = core::parse_list(
            &serde_json::json!({"servers": [{"name": "lab", "base_url": "http://x", "kind": "openai"}]}),
        );
        servers.keep(&serde_json::json!({"servers":[{"name":"lab","base_url":"http://x","kind":"openai"}]})).unwrap();
        assert_eq!(servers.stored(), listed);
        assert_eq!(servers.server("lab").name, "lab");
        assert_eq!(servers.server("gone"), Server::default());
        assert_eq!(core::without(&servers.stored(), "lab").len(), 0);
    }
}
