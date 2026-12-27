//! Optional desktop shortcuts. Only an explicit settings edit
//! can ask the Linux desktop to grant a new binding.
use super::Voices;
use std::sync::{atomic::Ordering, Mutex, PoisonError};
use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::watch;
use zerus_client_core::voice_driver::Input;

pub(crate) const SETTING: &str = "speech/global_stop";
pub(crate) const MAPPING: &str = "speech/global_recording_keys";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Off,
    Preview,
    Review,
    Pair,
}

struct Registration {
    change: watch::Sender<u64>,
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

fn mode(app: &AppHandle) -> Mode {
    let store = app.state::<crate::settings::Store>();
    if !store.0.flag(SETTING) {
        Mode::Off
    } else {
        match store.0.get(MAPPING).as_str() {
            Some("pair") => Mode::Pair,
            Some("review") => Mode::Review,
            _ => Mode::Preview,
        }
    }
}

pub(crate) fn changed(app: &AppHandle) {
    if let Some(registration) = app.try_state::<Registration>() {
        registration
            .change
            .send_modify(|edit| *edit = edit.wrapping_add(1));
    }
}

// Capture changes wake the listener but never prompt for desktop permission.
pub(super) fn activity(app: &AppHandle) {
    if let Some(registration) = app.try_state::<Registration>() {
        registration.change.send_modify(|_| {});
    }
}

fn activate(app: &AppHandle, registered: Mode, primary: bool) {
    if registered == Mode::Off || registered != mode(app) || (primary && registered != Mode::Pair) {
        return;
    }
    let voices = app.state::<Voices>();
    let mut drivers = voices
        .drivers
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    let mut active = drivers
        .values_mut()
        .filter(|v| v.recording.load(Ordering::Acquire));
    let Some(driver) = active.next() else { return };
    if active.next().is_some() {
        return;
    }
    if primary {
        if let Some(handle) = driver.handle {
            // Revalidate the current composer, conversation and any cold-cache
            // warning through the same path as the local primary button.
            let _ = super::apply_input(
                driver,
                handle,
                &app.state::<crate::composer::Composers>(),
                &app.state::<crate::settings::Store>(),
                super::VoiceInput::FinishRecording,
            );
            return;
        }
    }
    driver.driver.input(Input::Stop { forget_send: false });
}

pub(crate) fn install(app: &AppHandle, replay: bool) {
    let (change, mut changes) = watch::channel(0);
    app.manage(Registration {
        change,
        status: Mutex::new(Ok(String::new())),
    });
    if replay {
        return;
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let mut last_edit = 0;
        let mut initial = true;
        loop {
            let edit = *changes.borrow_and_update();
            let interactive = edit != last_edit;
            last_edit = edit;
            let registered = mode(&app);
            let active = app
                .state::<Voices>()
                .drivers
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .values()
                .any(|d| d.recording.load(Ordering::Acquire));
            if registered == Mode::Off {
                if initial || interactive {
                    publish(&app, Ok(String::new()));
                }
            } else if initial || interactive || active {
                if interactive {
                    publish(&app, Ok(String::new()));
                }
                if let Err(message) =
                    listen(&app, &mut changes.clone(), interactive, registered, active).await
                {
                    publish(&app, Err(message));
                }
            }
            initial = false;
            if changes.changed().await.is_err() {
                break;
            }
        }
    });
}

#[cfg(target_os = "linux")]
async fn listen(
    app: &AppHandle,
    changes: &mut watch::Receiver<u64>,
    interactive: bool,
    mode: Mode,
    active: bool,
) -> Result<(), String> {
    use ashpd::desktop::global_shortcuts::{GlobalShortcuts, NewShortcut, Shortcut};
    use futures_util::StreamExt;
    use std::time::Duration;
    const STOP: &str = "stop-voice-preview";
    const REVIEW: &str = "voice-review";
    const FINISH: &str = "voice-finish";
    // A portal may remember grants. Never reuse an ID for a different action.
    let (preview, preferred) = match mode {
        Mode::Pair => (REVIEW, "CTRL+Escape"),
        Mode::Review => ("voice-preview-space", "CTRL+space"),
        _ => (STOP, "CTRL+ALT+SHIFT+space"),
    };
    let trigger = |shortcuts: &[Shortcut]| -> Option<String> {
        let name = |id| {
            shortcuts
                .iter()
                .find(|item| item.id() == id)
                .map(|s| s.trigger_description().trim().to_owned())
                .filter(|s| !s.is_empty())
        };
        let stop = name(preview)?;
        if mode == Mode::Pair {
            let finish = name(FINISH)?;
            if finish == stop {
                return None;
            }
            Some(format!("{finish} / {stop}"))
        } else {
            Some(stop)
        }
    };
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
            let mut keys =
                vec![
                    NewShortcut::new(preview, "Stop recording and keep a voice draft in Zerus")
                        .preferred_trigger(preferred),
                ];
            if mode == Mode::Pair {
                keys.push(
                    NewShortcut::new(FINISH, "Finish recording in Zerus (send or preview)")
                        .preferred_trigger("CTRL+space"),
                );
            }
            let reply = portal
                .bind_shortcuts(&session, &keys, None)
                .await
                .and_then(|r| r.response())
                .map_err(|e| e.to_string())?;
            binding = trigger(reply.shortcuts());
        }
        let missing = "No shortcut assigned. Turn the shortcut off and on to configure it.";
        publish(app, Ok(binding.ok_or(missing)?));
        if !active {
            return Ok(());
        }
        loop {
            tokio::select! {
                _ = closed.next() => return Err("The desktop closed the shortcut session.".into()),
                key = keys.next() => {
                    let key = key.ok_or("The desktop shortcut listener stopped.")?;
                    if Some(key.session_handle().as_str()) == path.as_str() {
                        if key.shortcut_id() == preview {
                            activate(app,mode,false);
                        } else if mode == Mode::Pair && key.shortcut_id() == FINISH {
                            activate(app,mode,true);
                        }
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
    changes: &mut watch::Receiver<u64>,
    _interactive: bool,
    mode: Mode,
    active: bool,
) -> Result<(), String> {
    use tauri_plugin_global_shortcut::{
        Code, GlobalShortcutExt, Modifiers, Shortcut, ShortcutState,
    };
    let pair = mode == Mode::Pair;
    let primary = Shortcut::new(Some(Modifiers::CONTROL), Code::Space);
    let review = match mode {
        Mode::Pair => Shortcut::new(Some(Modifiers::CONTROL), Code::Escape),
        Mode::Review => primary,
        _ => Shortcut::new(
            Some(Modifiers::CONTROL | Modifiers::ALT | Modifiers::SHIFT),
            Code::Space,
        ),
    };
    let bind = |shortcut: Shortcut, finish: bool| {
        app.global_shortcut()
            .on_shortcut(shortcut, move |app, _, event| {
                if active && event.state == ShortcutState::Pressed {
                    activate(app, mode, finish);
                }
            })
            .map_err(|error| error.to_string())
    };
    let remove = |key| {
        app.global_shortcut()
            .unregister(key)
            .map_err(|e| e.to_string())
    };
    bind(review, false)?;
    if pair {
        if let Err(error) = bind(primary, true) {
            remove(review)?;
            return Err(error);
        }
    }
    let label = match (mode, cfg!(target_os = "macos")) {
        (Mode::Pair, true) => "⌃Space / ⌃Esc",
        (Mode::Pair, false) => "Ctrl+Space / Ctrl+Esc",
        (Mode::Review, true) => "⌃Space",
        (Mode::Review, false) => "Ctrl+Space",
        (_, true) => "⌃⌥⇧Space",
        (_, false) => "Ctrl+Alt+Shift+Space",
    };
    publish(app, Ok(label.into()));
    if active {
        let _ = changes.changed().await;
    }
    let release = if pair { remove(primary) } else { Ok(()) };
    remove(review)?;
    release
}
