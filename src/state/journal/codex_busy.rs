//! Presentation matches are separate from delivery receipts and native events.
use super::*;
use input::acceptance::{BusyAppend, DEFERRED_WINDOW};
use sha2::{Digest, Sha256};
use std::time::Duration;

const PENDING_LIFETIME: f64 = 600.0;

fn initialize(db: &Connection) -> Result<()> {
    db.execute_batch(
        "CREATE TABLE IF NOT EXISTS codex_busy_activity (
            seq INTEGER PRIMARY KEY, request TEXT NOT NULL UNIQUE, name TEXT NOT NULL,
            run TEXT NOT NULL, conversation TEXT NOT NULL, submitted_at REAL NOT NULL,
            has_files INTEGER NOT NULL
         );
         CREATE INDEX IF NOT EXISTS codex_busy_activity_scope
         ON codex_busy_activity(name, conversation, run, seq);
         CREATE TABLE IF NOT EXISTS codex_busy_pending (
            request TEXT PRIMARY KEY, name TEXT NOT NULL, run TEXT NOT NULL,
            conversation TEXT NOT NULL, submitted_at REAL NOT NULL, has_files INTEGER NOT NULL,
            digest BLOB NOT NULL, enter_at REAL NOT NULL, until REAL NOT NULL, witness TEXT NOT NULL
         );
         CREATE INDEX IF NOT EXISTS codex_busy_pending_scope ON codex_busy_pending(name,conversation,run,enter_at);
         CREATE INDEX IF NOT EXISTS codex_busy_pending_age ON codex_busy_pending(enter_at);",
    )
    .map_err(|error| error.to_string())
}

struct Claim {
    request: String,
    submitted_at: f64,
    has_files: bool,
    digest: Vec<u8>,
}

impl Claim {
    fn submitted(receipt: &Value) -> Option<Self> {
        if receipt["status"] != "submitted" || receipt["transport"] != "terminal"
            || receipt["delivery"] == "uncertain"
        {
            return None;
        }
        Some(Self {
            request: receipt["request_id"].as_str()?.to_owned(),
            submitted_at: receipt["submitted_at"].as_f64()?,
            has_files: !receipt["attachments"].as_array()?.is_empty(),
            digest: Sha256::digest(receipt["submitted_text"].as_str()?.as_bytes()).to_vec(),
        })
    }
}

/// Keep only a short-lived display witness. The already persisted terminal
/// receipt is still the sole source of submission status.
pub(in crate::state) fn remember(record: &Value, receipt: &Value, witness: &BusyAppend) -> Result<()> {
    let db = event_db_with_timeout(&root(), Duration::from_millis(100))?;
    remember_in(&db, record, receipt, witness)
}

fn remember_in(db: &Connection, record: &Value, receipt: &Value, witness: &BusyAppend) -> Result<()> {
    let Some(claim) = Claim::submitted(receipt) else { return Ok(()) };
    let encoded = serde_json::to_string(witness).map_err(|error| error.to_string())?;
    if encoded.len() > 8192 {
        return Ok(());
    }
    initialize(db)?;
    let tx = db.unchecked_transaction().map_err(|err| err.to_string())?;
    let name = journal_name(record);
    let run = string(record, "run_id");
    let conversation = string(record, "conversation_id");
    tx.execute(
        "DELETE FROM codex_busy_pending WHERE request IN
         (SELECT request FROM codex_busy_pending WHERE enter_at<?1 ORDER BY enter_at LIMIT 128)",
        [now() - PENDING_LIFETIME],
    ).map_err(|err| err.to_string())?;
    // A later original must not let this witness borrow its append, even
    // if two requests carry identical text.
    tx.execute(
        "UPDATE codex_busy_pending SET until=?4 WHERE name=?1 AND conversation=?2 AND run=?3
         AND enter_at<?4 AND until>?4",
        params![name, conversation, run, witness.enter_at],
    ).map_err(|err| err.to_string())?;
    tx.execute(
        "INSERT OR IGNORE INTO codex_busy_pending
         SELECT ?1,?2,?3,?4,?5,?6,?7,?8,min(?9,coalesce(
           (SELECT min(enter_at) FROM codex_busy_pending WHERE name=?2 AND conversation=?4 AND run=?3 AND enter_at>?8),?9)),?10
         WHERE (SELECT count(*) FROM codex_busy_pending)<4096",
        params![claim.request, name, run, conversation, claim.submitted_at, claim.has_files,
            claim.digest, witness.enter_at, witness.enter_at + DEFERRED_WINDOW, encoded],
    ).map_err(|err| err.to_string())?;
    tx.commit().map_err(|err| err.to_string())
}

pub(super) fn note_turn(record: &Value, hook: &Value, event: &mut Value) {
    if record["agent"] == "codex"
        && event["type"] == "UserPromptSubmit"
        && hook["session_id"] == record["conversation_id"]
        && !string(record, "conversation_id").is_empty()
        && event["message_text"].is_string()
    {
        if let Some(turn) = input::acceptance::codex_turn(hook) {
            event["codex_activity_turn"] = turn;
        }
    }
}

pub(in crate::state) fn record_match(
    record: &Value,
    receipt: &Value,
    turn: &Value,
    enter_at: f64,
    append_at: f64,
) -> Result<()> {
    let Some(claim) = Claim::submitted(receipt) else { return Ok(()) };
    let db = event_db_with_timeout(&root(), Duration::ZERO)?;
    match_prompt(&db, record, &claim, turn, enter_at, append_at)
}

fn match_prompt(
    db: &Connection, record: &Value, claim: &Claim, turn: &Value, enter_at: f64, append_at: f64,
) -> Result<()> {
    let name = journal_name(record);
    let run = string(record, "run_id");
    let conversation = string(record, "conversation_id");
    let Some(turn) = turn.as_str() else { return Ok(()) };
    // A synchronous hook reports the prompt before Codex appends its input.
    // Ambiguous or absent journal rows never get grouped.
    let mut search = db
        .prepare(
            "SELECT seq,payload FROM (SELECT seq,payload FROM events
           WHERE name=?1 AND conversation=?2 ORDER BY seq DESC LIMIT 64)
         WHERE json_extract(payload,'$.type')='UserPromptSubmit'
           AND json_extract(payload,'$.run_id')=?3
           AND json_extract(payload,'$.codex_activity_turn')=?4
           AND json_extract(payload,'$.at') BETWEEN ?5 AND ?6 LIMIT 2",
        )
        .map_err(|error| error.to_string())?;
    let mut rows = search
        .query(params![name, conversation, run, turn, enter_at, append_at])
        .map_err(|error| error.to_string())?;
    let Some(row) = rows.next().map_err(|error| error.to_string())? else {
        return Ok(());
    };
    let seq: i64 = row.get(0).map_err(|error| error.to_string())?;
    let payload: String = row.get(1).map_err(|error| error.to_string())?;
    if rows.next().map_err(|error| error.to_string())?.is_some() {
        return Ok(());
    }
    drop(rows);
    drop(search);
    let event: Value = serde_json::from_str(&payload).map_err(|error| error.to_string())?;
    if !event["message_text"].as_str().is_some_and(|text| Sha256::digest(text.as_bytes()).as_slice() == claim.digest)
        || event["message_text_truncated"] != false
        || event.get("codex_terminal_request_id").is_some()
    {
        return Ok(());
    }
    // Both uniqueness constraints apply atomically, including concurrent
    // observations of the same append. Neither original record is changed.
    initialize(db)?;
    db.execute(
        "INSERT OR IGNORE INTO codex_busy_activity
         SELECT ?1,?2,?3,?4,?5,?6,?7 FROM events WHERE seq=?1 AND payload=?8
         AND NOT EXISTS(SELECT 1 FROM codex_busy_pending WHERE request=?2 AND until<=?9)",
        params![
            seq,
            claim.request,
            name,
            run,
            conversation,
            claim.submitted_at,
            claim.has_files,
            payload,
            append_at
        ],
    )
    .map_err(|error| error.to_string())?;
    let _ = db.execute("DELETE FROM codex_busy_pending WHERE request=?1", [&claim.request]);
    let _ = db.execute(
        "DELETE FROM codex_busy_activity WHERE seq<=?1",
        [seq - 50000],
    );
    Ok(())
}

fn resolve_pending(db: &Connection, record: &Value, root: &Path) {
    let read = || -> rusqlite::Result<_> {
        let mut query = db.prepare(
            "SELECT request,submitted_at,has_files,digest,until,
                    CASE WHEN length(CAST(witness AS BLOB))<=8192 THEN witness END
             FROM codex_busy_pending WHERE name=?1 AND conversation=?2 AND run=?3 AND enter_at>=?4
               AND length(digest)=32 AND length(request)=36
             ORDER BY enter_at DESC LIMIT 8",
        )?;
        let rows = query.query_map(params![
            journal_name(record), string(record, "conversation_id"),
            string(record, "run_id"), now() - PENDING_LIFETIME,
        ], |row| Ok((
            Claim { request: row.get(0)?, submitted_at: row.get(1)?, has_files: row.get(2)?, digest: row.get(3)? },
            row.get::<_, f64>(4)?, row.get::<_, Option<String>>(5)?,
        )))?;
        rows.collect::<rusqlite::Result<Vec<_>>>()
    };
    let Ok(rows) = read() else { return };
    let mut writer = None;
    for (claim, until, encoded) in rows.into_iter().rev() {
        let Some(witness): Option<BusyAppend> = encoded.as_deref().and_then(|value| serde_json::from_str(value).ok()) else {
            continue;
        };
        let Some(at) = witness.read(record, &claim.digest, until) else { continue };
        if writer.is_none() {
            let Ok(db) = event_db_with_timeout(root, Duration::ZERO) else { return };
            writer = Some(db);
        }
        let _ = match_prompt(writer.as_ref().unwrap(), record, &claim, &witness.turn, witness.enter_at, at);
    }
}

pub(super) fn decorate(db: &Connection, record: &Value, output: &mut Value) {
    if record["agent"] != "codex"
        || string(record, "conversation_id").is_empty()
        || string(record, "run_id").is_empty()
    {
        return;
    }
    resolve_pending(db, record, &root());
    let rows = (|| {
        let mut query = db.prepare(
            "SELECT matches.seq, request, submitted_at, has_files
             FROM codex_busy_activity matches JOIN events ON events.seq=matches.seq
               AND events.name=matches.name AND events.conversation=matches.conversation
             WHERE matches.name=?1 AND matches.conversation=?2 AND matches.run=?3
             ORDER BY matches.seq DESC LIMIT 64",
        )?;
        let matches = query.query_map(
            params![
                journal_name(record),
                string(record, "conversation_id"),
                string(record, "run_id")
            ],
            |row| {
                Ok(json!({"native_seq": row.get::<_, i64>(0)?,
                "request_id": row.get::<_, String>(1)?,
                "submitted_at": row.get::<_, f64>(2)?,
                "has_files": row.get::<_, bool>(3)?}))
            },
        )?;
        matches.collect::<rusqlite::Result<Vec<_>>>()
    })();
    if let Ok(matches) = rows {
        output["codex_busy_activity_matches"] = json!(matches);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{DateTime, Utc};
    use std::fs::File;
    use std::io::Write;

    fn write_row(file: &mut File, kind: &str, at: f64, payload: Value) {
        let timestamp = DateTime::<Utc>::from_timestamp_micros((at * 1_000_000.0) as i64).unwrap().to_rfc3339();
        writeln!(file, "{}", json!({"type":kind,"timestamp":timestamp,"payload":payload})).unwrap();
    }

    #[test]
    fn a_single_turn_recovers_multiple_late_appends_including_distinct_equal_sends() {
        let root = tempfile::tempdir().unwrap();
        let db = event_db_at(root.path()).unwrap();
        let mut rollout = tempfile::NamedTempFile::new_in(root.path()).unwrap();
        let base = now() - 26.0;
        write_row(rollout.as_file_mut(), "session_meta", base, json!({"id":"conversation"}));
        write_row(rollout.as_file_mut(), "event_msg", base, json!({"type":"task_started","turn_id":"turn"}));
        let record = json!({"name":"codex/example/same-turn","agent":"codex","activity":"busy",
            "conversation_id":"conversation","run_id":"run","transcript":rollout.path()});
        let mut expected = Vec::new();
        for (index, prompt) in ["Equal message", "Distinct message", "Equal message"].into_iter().enumerate() {
            let enter = base + 1.0 + index as f64 * 7.0;
            let seq = index as i64 + 1;
            let id = uuid::Uuid::new_v4().to_string();
            let receipt = json!({"status":"submitted","transport":"terminal","request_id":id,
                "submitted_at":enter - 0.1,"attachments":[],"submitted_text":prompt});
            let witness = BusyAppend::fixture(&record, enter).unwrap();
            remember_in(&db, &record, &receipt, &witness).unwrap();
            let event = json!({"type":"UserPromptSubmit","run_id":"run","codex_activity_turn":"turn",
                "at":enter + 2.8,"message_text":prompt,"message_text_truncated":false});
            db.execute("INSERT INTO events VALUES(?1,?2,'conversation',?3)",
                params![seq, journal_name(&record), event.to_string()]).unwrap();
            write_row(rollout.as_file_mut(), "response_item", enter + 3.0,
                json!({"type":"message","role":"user","content":[{"type":"input_text","text":prompt}]}));
            expected.push((seq, id));
        }
        resolve_pending(&db, &record, root.path());
        let mut query = db.prepare("SELECT seq,request FROM codex_busy_activity ORDER BY seq").unwrap();
        let matched = query.query_map([], |row| Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?))).unwrap()
            .collect::<rusqlite::Result<Vec<_>>>().unwrap();
        assert_eq!(matched, expected);
        assert_eq!(db.query_row("SELECT count(*) FROM codex_busy_pending", [], |row| row.get::<_, i64>(0)).unwrap(), 0);
        drop(query);

        // Two originals saw the same rollout offset. The older candidate
        // must never claim the newer equal append across its Enter boundary.
        let earlier = now() - 7.0;
        let later = earlier + 1.0;
        let body = "Equal overlapping input";
        let request = uuid::Uuid::new_v4().to_string();
        let receipt = |id: &str, at: f64| json!({"status":"submitted","transport":"terminal",
            "request_id":id,"submitted_at":at - 0.1,"attachments":[],"submitted_text":body});
        for (id, enter) in [(&uuid::Uuid::new_v4().to_string(), earlier), (&request, later)] {
            remember_in(&db, &record, &receipt(id, enter), &BusyAppend::fixture(&record, enter).unwrap()).unwrap();
        }
        let event = json!({"type":"UserPromptSubmit","run_id":"run","codex_activity_turn":"turn",
            "at":later + 2.8,"message_text":body,"message_text_truncated":false});
        db.execute("INSERT INTO events VALUES(4,?1,'conversation',?2)",
            params![journal_name(&record), event.to_string()]).unwrap();
        write_row(rollout.as_file_mut(), "response_item", later + 3.0,
            json!({"type":"message","role":"user","content":[{"type":"input_text","text":body}]}));
        resolve_pending(&db, &record, root.path());
        assert_eq!(db.query_row("SELECT request FROM codex_busy_activity WHERE seq=4", [], |row| row.get::<_, String>(0)).unwrap(), request);
    }
}
