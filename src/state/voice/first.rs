//! A fresh Codex run can accept input before its first SessionStart. Scope
//! the recording to that one session and run until native evidence binds it.
use super::*;

pub(in crate::state) fn eligible(record: &Value) -> bool {
    record["agent"] == "codex"
        && record["startup_kind"] == "new"
        && uuid(&record["session_id"])
        && uuid(&record["run_id"])
        && string(record, "fork_parent_id").is_empty()
        && input::first_message_ready(record)
}

pub(super) fn unbound(job: &Value) -> bool {
    job["conversation_id"] == "" && uuid(&job["first_session_id"])
}

pub(super) fn same_run(job: &Value, record: &Value) -> bool {
    uuid(&job["first_session_id"])
        && job["first_session_id"] == record["session_id"]
        && job["run_id"] == record["run_id"]
        && record["agent"] == "codex"
        && job["agent"] == record["agent"]
        && job["agent_home"] == record["agent_home"]
        && job["account_id"] == record["account_id"]
        && record["state"] != "archived"
}

// A status poll can race SessionStart in either direction. A direct offer
// already has the thread, while a terminal receipt can still be waiting for it.
pub(super) fn owns_receipt(job: &Value, record: &Value) -> bool {
    same_run(job, record)
        && (unbound(job)
            || string(record, "conversation_id").is_empty()
            || job["conversation_id"] == record["conversation_id"])
}

pub(super) fn record_for(job: &Value) -> Option<Value> {
    let found = session_index::find(string(job, "first_session_id"))?;
    (matches!(
        found.kind,
        session_index::Kind::Record | session_index::Kind::IdRecord
    ) && same_run(job, &found.record))
    .then_some(found.record)
}

// The SQL index must never pool unrelated unbound rows. This private key is
// never a conversation ID on the wire or in a native input request.
pub(super) fn storage_key(value: &Value) -> String {
    let conversation = string(value, "conversation_id");
    if conversation.is_empty() {
        let session = value
            .get("first_session_id")
            .unwrap_or(&value["session_id"]);
        if uuid(session) && uuid(&value["run_id"]) {
            return format!(
                "first:{}:{}",
                session.as_str().unwrap(),
                string(value, "run_id")
            );
        }
    }
    conversation.into()
}

pub(super) fn pending(tx: &rusqlite::Transaction<'_>, job: &Value) -> Result<bool> {
    if !unbound(job) {
        return Ok(false);
    }
    tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM messages WHERE conversation=?1 AND state NOT IN ('failed','cancelled'))",
        [storage_key(job)], |row| row.get(0),
    ).map_err(err)
}

// A submitted terminal receipt is final for delivery. Only the original
// prompt's own acknowledgement and the run's first main SessionStart may
// move its history. Waiting for that proof never offers another input.
pub(super) fn resolve(store: &Store, mut job: Value) -> Result<()> {
    let record = record_for(&job);
    let confirmed = record.as_ref().is_some_and(|record| {
        record["input_pending_request"] == job["id"]
            && record["input_seen_at"].as_f64().is_some_and(|seen| {
                seen > record["input_pending_at"].as_f64().unwrap_or(f64::INFINITY)
            })
            && input::acceptance::pending_receipt_of(record).is_some_and(|receipt| {
                receipt["status"] == "submitted"
                    && receipt["first_message"] == true
                    && receipt["transport"] == "terminal"
                    && receipt["conversation_id"] == ""
                    && receipt["text"] == job["transcript"]
                    && receipt["submitted_at"] == job["native_submitted_at"]
                    && receipt
                        .get("resolved_conversation_id")
                        .is_none_or(|id| *id == record["conversation_id"])
            })
            && codex_tasks::bootstrap_start(record)
    });
    if let Some(record) = record.filter(|_| confirmed) {
        job["conversation_id"] = record["conversation_id"].clone();
        job["state"] = json!("submitted");
    } else if now() - job["native_submitted_at"].as_f64().unwrap_or_default() > 60. {
        settle(&mut job, None, true);
    } else {
        return Ok(());
    }
    store.save(&mut job)?;
    Ok(())
}
