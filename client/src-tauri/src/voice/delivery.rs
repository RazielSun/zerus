//! Explicit history operations have no access to the draft, audio or Submit.
//! The CLI owns cancellation eligibility and returns the current job even if
//! delivery already won the race.
use super::{Voices, REPLAY_NEEDS_HGS};
use crate::composer::Composers;
use serde_json::{json, Value};
use tauri::State;
use zerus_client_core::{
    voice,
    voice_composer::{run_call, Call},
};

fn matches_receipt(reply: &Value, request: &Value) -> bool {
    let m = &reply["message"];
    reply["request_id"] == request["request_id"]
        && m["id"] == request["message_id"]
        && m["audio"]["request_id"] == m["id"]
        && m["audio"]["index"] == 0
        && m["run_id"] == request["expected_run_id"]
        && m["conversation_id"] == request["expected_conversation_id"]
        && request.get("first_session_id").is_none_or(|id| *id == m["first_session_id"])
        && m["revision"].is_u64()
        && m["created_at"].is_number()
}

#[tauri::command]
pub(crate) async fn voice_delivery(
    state: State<'_, Voices>,
    composers: State<'_, Composers>,
    handle: u64,
    run: String,
    conversation: String,
    id: String,
    cancel: bool,
) -> Result<(), String> {
    static LIMIT: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(4);
    if crate::actions::blocked() {
        return Err(REPLAY_NEEDS_HGS.into());
    }
    let permit = LIMIT
        .try_acquire()
        .map_err(|_| "Too many voice checks in progress.")?;
    let changed = "Open the original conversation to check this voice message.";
    let current = composers.voice_target(handle).ok_or(changed)?;
    if current.run != run
        || run.is_empty()
        || current.conversation != conversation
        || (conversation.is_empty() && !current.first_message)
        || uuid::Uuid::parse_str(&id).is_err()
    {
        return Err(changed.into());
    }
    let action = if cancel { "cancel" } else { "status" };
    let mut payload = voice::identity(
        action,
        &uuid::Uuid::new_v4().to_string(),
        &run,
        &conversation,
    );
    payload.insert("message_id".into(), json!(id));
    if current.first_message {
        payload.insert("first_session_id".into(), json!(current.session_id));
    }
    let payload = Value::Object(payload);
    let call = Call::Voice {
        host: current.host.clone(),
        session: current.session.clone(),
        payload: payload.clone(),
    };
    let hgs = state.hgs.clone();
    let reply = tauri::async_runtime::spawn_blocking(move || {
        let _permit = permit;
        run_call(&hgs, &call, &mut Default::default()).map(Value::Object)
    })
    .await
    .map_err(|e| e.to_string())??;
    if !matches_receipt(&reply, &payload)
        || !composers
            .voice_target(handle)
            .is_some_and(|t| current.same_conversation(&t))
    {
        return Err(changed.into());
    }
    composers.voice_message(&current.key, &reply["message"]);
    if cancel && reply["message"]["state"] != "cancelled" {
        return Err("The voice message could not be cancelled.".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn checks_are_bound_to_the_exact_request_recording_and_session() {
        let req = json!({"request_id":"check","message_id":"voice","expected_run_id":"run","expected_conversation_id":"conversation"});
        let mut reply = json!({"request_id":"check","message":{"id":"voice","run_id":"run","conversation_id":"conversation","audio":{"request_id":"voice","index":0},"created_at":100,"revision":3}});
        assert!(matches_receipt(&reply, &req));
        for key in [
            "id",
            "run_id",
            "conversation_id",
            "audio",
            "created_at",
            "revision",
        ] {
            let mut other = reply.clone();
            other["message"][key] = json!("other");
            assert!(!matches_receipt(&other, &req));
        }
        reply["request_id"] = json!("older");
        assert!(!matches_receipt(&reply, &req));
    }
}
