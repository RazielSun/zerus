//! An owner may share one checked, minimal observation with the protected
//! workspace. It is not a plan command. The latest observation lives outside
//! the reducer, revision, receipt log and scheduler. Readers refresh the plan
//! explicitly. Older schema 4 hosts can ignore this optional projection.
use super::{auth, database, engine, uuid, Error, Result, MAX_REVISION};
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::Path;
use zerus_client_core::desktop::team_person_actions::{digest, WorkSnapshot, WorkState};

// Milliseconds must also be representable by Date in the board UI.
const LAST_DATE: u64 = 8_640_000_000_000_000;

pub(in super::super) struct TeamResult<'a> {
    pub id: &'a str,
    pub task: &'a str,
    pub member: &'a str,
    pub attempt: u32,
    pub stage: u32,
    pub round: u32,
    pub epoch: &'a str,
    pub revision: u64,
    pub request_id: &'a str,
    pub work: &'a WorkSnapshot,
    pub checked_at: u64,
}

// No native worker identity, report body or task metadata in this table.
// One bounded row per shared task even across repeated observations.
const SCHEMA: &str = "CREATE TABLE IF NOT EXISTS team_results(
    task TEXT PRIMARY KEY, attempt INTEGER NOT NULL,
    data TEXT NOT NULL, checksum TEXT NOT NULL,
    FOREIGN KEY(task,attempt) REFERENCES native_handoffs(task,attempt)
) STRICT;";

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Snapshot {
    holder: String,
    board_revision: u64,
    native_revision: u64,
    state: WorkState,
    report: bool,
    checked_at: u64,
}

impl Snapshot {
    fn public(&self) -> Value {
        json!({"state":self.state,"report":self.report,"checkedAt":self.checked_at})
    }

    fn follows(&self, old: &Self) -> bool {
        self.holder == old.holder
            && self.board_revision >= old.board_revision
            && self.native_revision >= old.native_revision
            && self.checked_at >= old.checked_at
            // A cancellation no longer exposes the prior report. It must
            // still be a newer observation of the original holder.
            && (!old.report || self.report || self.state == WorkState::Cancelled)
            && ((self.native_revision > old.native_revision && self.checked_at > old.checked_at)
                || (self.state == old.state && self.report == old.report))
    }
}

// Rows are always taken from a validated, bounded plan. Only the exact
// originating developer and the leads may see a result for a live attempt.
fn checksum(epoch: &str, row: &Value, request: &str, data: &str) -> Result<String> {
    digest(&(
        epoch,
        &row["id"],
        &row["attempt"],
        &row["stage"],
        &row["round"],
        &row["memberId"],
        request,
        data,
    ))
    .ok_or(Error::Storage)
}

fn read(db: &Connection, epoch: &str, row: &Value, revision: u64) -> Result<Option<Snapshot>> {
    let task = row["id"].as_str().ok_or(Error::Storage)?;
    let attempt = row["attempt"].as_i64().ok_or(Error::Storage)?;
    let mut statement = db.prepare_cached(
        "SELECT CASE WHEN length(CAST(r.data AS BLOB)) BETWEEN 1 AND 512 THEN r.data END,
            CASE WHEN length(CAST(r.checksum AS BLOB))=64 THEN r.checksum END,
            CASE WHEN length(CAST(h.request AS BLOB))=36 THEN h.request END
         FROM team_results r LEFT JOIN native_handoffs h ON h.task=r.task AND h.attempt=r.attempt
         WHERE r.task=? AND r.attempt=?",
    )?;
    let item: Option<(String, String, String)> = statement
        .query_row(params![task, attempt], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?))
        })
        .optional()?;
    let Some((data, saved, request)) = item else {
        return Ok(None);
    };
    let snapshot: Snapshot = serde_json::from_str(&data).map_err(|_| Error::Storage)?;
    if !uuid(&request)
        || checksum(epoch, row, &request, &data)? != saved
        || !(1..=revision).contains(&snapshot.board_revision)
        || !(1..=MAX_REVISION).contains(&snapshot.native_revision)
        || !(1..=LAST_DATE).contains(&snapshot.checked_at)
    {
        return Err(Error::Storage);
    }
    Ok(Some(snapshot))
}

pub(super) fn project(
    db: &Connection,
    key: &str,
    id: &str,
    actor: &auth::Principal,
    reply: &mut Value,
) -> Result<()> {
    if !actor.protected() || !db.table_exists(None, "team_results")? {
        return Ok(());
    }
    let epoch = auth::owner_epoch(key, id)?;
    let revision = reply["revision"].as_u64().ok_or(Error::Storage)?;
    // At most 32 primary key lookups, independent of the history size.
    for row in reply["plan"]["tasks"]
        .as_array_mut()
        .ok_or(Error::Storage)?
    {
        if row["role"] == "developer"
            && (row["status"] == "assigned" || row["status"] == "working")
            && (actor.lead() || actor.worker(row))
        {
            if let Some(snapshot) = read(db, &epoch, row, revision)? {
                row["teamResult"] = snapshot.public();
            }
        }
    }
    Ok(())
}

// The caller holds the package lock and has rechecked the live installation
// and native confirmation. Rebind the source to this board transaction, too.
pub(in super::super) fn share_result(
    dir: &Path,
    key: &str,
    result: TeamResult<'_>,
) -> Result<Value> {
    let work = result.work;
    if !work.valid()
        || work.worker.is_none()
        || work.binding.is_none()
        || work.task != result.request_id
        || !(1..=LAST_DATE).contains(&result.checked_at)
    {
        return Err(Error::Invalid);
    }
    let mut db = database::database(dir, key, false)?;
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    if !tx.query_row("SELECT protected FROM owner WHERE singleton=1", [], |row| {
        row.get::<_, bool>(0)
    })? {
        return Err(Error::Permissions);
    }
    if result.epoch != auth::owner_epoch(key, result.id)?
        || result.revision != database::revision(&tx)?
    {
        return Err(Error::Stale);
    }
    let plan = engine::current_plan(&tx)?;
    let row = plan["tasks"]
        .as_array()
        .and_then(|tasks| tasks.iter().find(|r| r["id"] == result.task))
        .ok_or(Error::Stale)?;
    if row["role"] != "developer"
        || row["status"] != "assigned"
        || row["attempt"] != result.attempt
        || row["memberId"] != result.member
        || row["stage"] != result.stage
        || row["round"] != result.round
    {
        return Err(Error::Stale);
    }
    auth::check_member(&tx, result.member)?;
    if !tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM native_handoffs WHERE task=? AND attempt=? AND request=?)",
        params![result.task, result.attempt, result.request_id],
        |row| row.get::<_, bool>(0),
    )? {
        return Err(Error::Stale);
    }
    let snapshot = Snapshot {
        holder: digest(&(
            &work.project,
            &work.team,
            work.node,
            work.generation,
            &work.worker,
            &work.binding,
        ))
        .ok_or(Error::Storage)?,
        board_revision: result.revision,
        native_revision: work.revision,
        state: work.state,
        report: work.report,
        checked_at: result.checked_at,
    };
    tx.execute_batch(SCHEMA)?;
    if read(&tx, result.epoch, row, result.revision)?.is_some_and(|old| !snapshot.follows(&old)) {
        return Err(Error::Stale);
    }
    let data = serde_json::to_string(&snapshot).map_err(|_| Error::Storage)?;
    let hash = checksum(result.epoch, row, result.request_id, &data)?;
    let changed = tx.execute(
        "INSERT INTO team_results(task,attempt,data,checksum) VALUES(?,?,?,?)
         ON CONFLICT(task) DO UPDATE SET attempt=excluded.attempt,
             data=excluded.data,checksum=excluded.checksum
         WHERE team_results.attempt<=excluded.attempt",
        params![result.task, result.attempt, data, hash],
    )?;
    if changed != 1 {
        return Err(Error::Stale);
    }
    tx.commit()?;
    Ok(snapshot.public())
}
