//! One optional, app-owned stop shortcut. Only an explicit settings edit
//! can ask the Linux desktop to grant a new binding.
use super::Voices;
use std::sync::{atomic::Ordering, Mutex, PoisonError};
use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::watch;
use zerus_client_core::voice_driver::Input;

pub(crate) const SETTING: &str = "speech/global_stop";
struct Registration {
    change: watch::Sender<bool>,
    status: Mutex<Result<String, String>>,
}

#[tauri::command]
pub(crate) fn voice_shortcut_status(app: AppHandle) -> Result<String, String> {
    app.state::<Registration>()
        .status
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone()
}

fn publish(app: &AppHandle, result: Result<String, String>) {
    *app.state::<Registration>()
        .status
        .lock()
        .unwrap_or_else(PoisonError::into_inner) = result;
    let _ = app.emit("voice-shortcut-changed", ());
}

fn enabled(app: &AppHandle) -> bool {
    app.state::<crate::settings::Store>().0.flag(SETTING)
}

pub(crate) fn changed(app: &AppHandle) {
    if let Some(registration) = app.try_state::<Registration>() {
        registration.change.send_replace(enabled(app));
    }
}

fn stop(app: &AppHandle) {
    if !enabled(app) {
        return;
    }
    let voices = app.state::<Voices>();
    let drivers = voices
        .drivers
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    let mut active = drivers
        .values()
        .filter(|v| v.recording.load(Ordering::Acquire));
    if let Some(driver) = active.next() {
        if active.next().is_none() {
            driver.driver.input(Input::Stop { forget_send: false });
        }
    }
}

pub(crate) fn install(app: &AppHandle, replay: bool) {
    let (change, mut changes) = watch::channel(enabled(app));
    app.manage(Registration {
        change,
        status: Mutex::new(Ok(String::new())),
    });
    if replay {
        return;
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let mut interactive = false;
        loop {
            let on = *changes.borrow_and_update();
            if on {
                publish(&app, Ok(String::new()));
                if let Err(message) = listen(&app, &mut changes.clone(), interactive).await {
                    publish(&app, Err(message));
                }
            } else {
                publish(&app, Ok(String::new()));
            }
            if changes.changed().await.is_err() {
                break;
            }
            interactive = true;
        }
    });
}

#[cfg(target_os = "linux")]
async fn listen(
    app: &AppHandle,
    changes: &mut watch::Receiver<bool>,
    interactive: bool,
) -> Result<(), String> {
    use ashpd::desktop::global_shortcuts::{GlobalShortcuts, NewShortcut, Shortcut};
    use futures_util::StreamExt;
    use std::time::Duration;
    const ACTION: &str = "stop-voice-preview";
    fn trigger(shortcuts: &[Shortcut]) -> Option<String> {
        shortcuts
            .iter()
            .find(|item| item.id() == ACTION)
            .map(|s| s.trigger_description().trim().to_owned())
            .filter(|s| !s.is_empty())
    }
    let portal = GlobalShortcuts::new().await.map_err(|e| e.to_string())?;
    let session = portal.create_session().await.map_err(|e| e.to_string())?;
    let run = async {
        let path = serde_json::to_value(&session).map_err(|e| e.to_string())?;
        let mut keys = portal
            .receive_activated()
            .await
            .map_err(|e| e.to_string())?;
        let mut updates = portal
            .receive_shortcuts_changed()
            .await
            .map_err(|e| e.to_string())?;
        let mut closed = session.receive_closed().await.map_err(|e| e.to_string())?;
        let list = portal
            .list_shortcuts(&session)
            .await
            .and_then(|r| r.response())
            .map_err(|e| e.to_string())?;
        let mut binding = trigger(list.shortcuts());
        if binding.is_none() && interactive {
            let key = NewShortcut::new(ACTION, "Stop recording and keep a voice draft in Zerus")
                .preferred_trigger("CTRL+ALT+SHIFT+space");
            let reply = portal
                .bind_shortcuts(&session, &[key], None)
                .await
                .and_then(|r| r.response())
                .map_err(|e| e.to_string())?;
            binding = trigger(reply.shortcuts());
        }
        let missing = "No shortcut assigned. Turn the shortcut off and on to configure it.";
        publish(app, Ok(binding.ok_or(missing)?));
        loop {
            tokio::select! {
                _ = closed.next() => return Err("The desktop closed the shortcut session.".into()),
                key = keys.next() => {
                    let key = key.ok_or("The desktop shortcut listener stopped.")?;
                    if key.shortcut_id() == ACTION && Some(key.session_handle().as_str()) == path.as_str() {
                        stop(app);
                    }
                }
                update = updates.next() => {
                    let update = update.ok_or("The desktop shortcut listener stopped.")?;
                    if Some(update.session_handle().as_str()) == path.as_str() {
                        publish(app, Ok(trigger(update.shortcuts()).ok_or(missing)?));
                    }
                }
            }
        }
    };
    let result = tokio::select! {
        result = run => result,
        _ = changes.changed() => Ok(()),
    };
    let _ = tokio::time::timeout(Duration::from_secs(2), session.close()).await;
    result
}

#[cfg(any(target_os = "macos", windows))]
async fn listen(
    app: &AppHandle,
    changes: &mut watch::Receiver<bool>,
    _interactive: bool,
) -> Result<(), String> {
    use tauri_plugin_global_shortcut::{
        Code, GlobalShortcutExt, Modifiers, Shortcut, ShortcutState,
    };
    let shortcut = Shortcut::new(
        Some(Modifiers::CONTROL | Modifiers::ALT | Modifiers::SHIFT),
        Code::Space,
    );
    app.global_shortcut()
        .on_shortcut(shortcut, |app, _, event| {
            if event.state == ShortcutState::Pressed {
                stop(app);
            }
        })
        .map_err(|error| error.to_string())?;
    publish(
        app,
        Ok(if cfg!(target_os = "macos") {
            "⌃⌥⇧Space"
        } else {
            "Ctrl+Alt+Shift+Space"
        }
        .into()),
    );
    let _ = changes.changed().await;
    app.global_shortcut()
        .unregister(shortcut)
        .map_err(|error| error.to_string())
}
