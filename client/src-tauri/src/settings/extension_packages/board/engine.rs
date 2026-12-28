//! A bounded projection and indexed append-only evidence in the board's transaction.
//! All dispatch is pure. A stopped worker leaves either a complete assignment
//! and its receipt or neither. No background job holds native process custody.
use super::{auth, Error, Request, Result, MAX_REVISION};
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};
use zerus_extension_contract::{
    board::{engine::Command, Action, PAGE_SIZE},
    Engine, Workflow,
};
use zerus_team_planner::{Assignment, Error as PlannerError, Plan};

impl From<PlannerError> for Error {
    fn from(error: PlannerError) -> Self {
        match error {
            PlannerError::Contract(error) => error.into(),
            PlannerError::Invalid => Self::Invalid,
            PlannerError::Conflict => Self::Conflict,
            PlannerError::Stale => Self::Stale,
            PlannerError::Permissions => Self::Permissions,
            PlannerError::Limit => Self::Limit,
            PlannerError::Storage => Self::Storage,
        }
    }
}

const LIMIT: usize = 220 * 1024;

pub(super) fn available(db: &Connection) -> Result<bool> {
    Ok(db.query_row("PRAGMA user_version", [], |r| r.get::<_, u32>(0))? == 4)
}

fn migrate(db: &Connection) -> Result<()> {
    if !available(db)? {
        super::database::ensure_process(db)?;
        db.execute_batch("CREATE TABLE team_state(
        singleton INTEGER PRIMARY KEY CHECK(singleton=1), plan TEXT NOT NULL, package_revision INTEGER, sponsor TEXT, seen INTEGER NOT NULL
    ) STRICT;
    CREATE TABLE team_keys(task TEXT PRIMARY KEY) STRICT;
    CREATE TABLE team_events(revision INTEGER PRIMARY KEY, request TEXT UNIQUE NOT NULL, receipt TEXT NOT NULL) STRICT;
    PRAGMA user_version=4;")?;
        db.execute(
            "INSERT INTO team_state VALUES(1,?1,NULL,NULL,0)",
            [encode(&Plan::default())?],
        )?;
    }
    Ok(())
}

fn encode(plan: &Plan) -> Result<String> {
    let data = serde_json::to_string(plan).map_err(|_| Error::Storage)?;
    if data.len() > LIMIT {
        return Err(Error::Limit);
    }
    Ok(data)
}

fn load(db: &Connection) -> Result<Plan> {
    if !available(db)? {
        return Ok(Plan::default());
    }
    let bytes: String = db.query_row(
        "SELECT plan FROM team_state WHERE singleton=1 AND length(CAST(plan AS BLOB))<=?",
        [LIMIT as i64],
        |r| r.get(0),
    )?;
    let plan: Plan = serde_json::from_str(&bytes).map_err(|_| Error::Storage)?;
    plan.validate()?;
    Ok(plan)
}

pub(super) fn current_plan(db: &Connection) -> Result<Value> {
    Ok(json!(load(db)?))
}

fn apply(
    db: &Connection,
    plan: &mut Plan,
    cmd: &Command,
    actor: &str,
    lead: bool,
    policy: (&Workflow, &Engine),
) -> Result<Option<Vec<Assignment>>> {
    plan.apply(cmd, actor, lead, &active(db)?, policy.0, policy.1)
        .map_err(Error::from)
}

// A revoke and its affected assignments commit together, including while
// the active package has temporarily stopped contributing an engine.
pub(super) fn revoke(db: &Connection) -> Result<()> {
    if available(db)? {
        let mut plan = load(db)?;
        plan.reconcile(&active(db)?);
        plan.validate()?;
        db.execute(
            "UPDATE team_state SET plan=? WHERE singleton=1",
            [encode(&plan)?],
        )?;
    }
    Ok(())
}

fn active(db: &Connection) -> Result<std::collections::BTreeSet<String>> {
    let mut s = db.prepare("SELECT member FROM members WHERE role='member' LIMIT 129")?;
    let ids = s
        .query_map([], |r| r.get::<_, String>(0))?
        .collect::<rusqlite::Result<std::collections::BTreeSet<_>>>()?;
    if ids.len() > 128 {
        return Err(Error::Storage);
    }
    Ok(ids)
}

// The sponsor and the package snapshot must both still be current. A package
// update, even a subsequent rollback, never renews scheduling consent.
fn armed(db: &Connection, package: u64) -> Result<Option<(String, i64)>> {
    if !available(db)? {
        return Ok(None);
    }
    Ok(db
        .query_row(
            "SELECT sponsor,seen FROM team_state WHERE singleton=1 AND package_revision=?1
 AND (sponsor='owner' OR EXISTS(SELECT 1 FROM members WHERE member=sponsor AND role='lead'))",
            [package as i64],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?)
}

pub(super) fn duplicate(db: &Connection, id: &str) -> Result<bool> {
    Ok(available(db)?
        && db.query_row(
            "SELECT EXISTS(SELECT 1 FROM team_events WHERE request=?)",
            [id],
            |r| r.get(0),
        )?)
}

fn decode(data: String) -> Result<Value> {
    serde_json::from_str(&data).map_err(|_| Error::Storage)
}

pub(super) fn receipt(db: &Connection, req: &Request) -> Result<Option<Value>> {
    if req.binding.is_some() || !available(db)? {
        return Ok(None);
    }
    db.query_row(
        "SELECT receipt FROM team_events WHERE request=? AND length(CAST(receipt AS BLOB))<8192",
        [&req.request_id],
        |r| r.get::<_, String>(0),
    )
    .optional()?
    .map(decode)
    .transpose()
}

fn journal(db: &Connection, req: &Request, reply: &mut Value, revision: u64) -> Result<()> {
    let after = req.after.ok_or(Error::Invalid)?;
    if after > revision {
        return Err(Error::Stale);
    }
    let mut events = vec![];
    if available(db)? {
        let mut q = db.prepare(
            "SELECT CASE WHEN length(CAST(receipt AS BLOB))<8192 THEN receipt END FROM team_events WHERE revision>? ORDER BY revision LIMIT ?",
        )?;
        for row in q.query_map(params![after as i64, PAGE_SIZE as i64], |r| {
            r.get::<_, String>(0)
        })? {
            events.push(decode(row?)?);
        }
    }
    reply["next"] = if events.len() == PAGE_SIZE {
        events[PAGE_SIZE - 1]["revision"].clone()
    } else {
        json!(revision)
    };
    reply["events"] = json!(events);
    Ok(())
}

struct Change<'a> {
    digest: &'a str,
    assignments: Option<Vec<Assignment>>,
    policy: (&'a Workflow, &'a Engine),
    actor: &'a str,
    request: &'a str,
    cmd: &'a Command,
    revision: u64,
    background: bool,
}

fn save(db: &Connection, plan: &Plan, change: Change<'_>) -> Result<Value> {
    let Change {
        digest,
        assignments,
        policy,
        actor,
        request,
        cmd,
        revision,
        background,
    } = change;
    if revision > MAX_REVISION {
        return Err(Error::Limit);
    }
    let encoded = encode(plan)?;
    // A manually requested tick and a background tick checkpoint the same cursor.
    // Non-tick decisions may unblock other work, so leave a wakeup outstanding.
    let tick = matches!(cmd, Command::Tick {});
    if db.execute(
        "UPDATE team_state SET plan=?,seen=CASE WHEN ? THEN ? ELSE seen END WHERE singleton=1",
        params![encoded, tick, revision as i64],
    )? != 1
    {
        return Err(Error::Storage);
    }
    let mut result = json!({"action":"engine","revision":revision,"requestId":request,"actor":actor,"background":background,"command":cmd});
    result["digest"] = json!(digest);
    if matches!(cmd, Command::Create { .. }) {
        result["workflow"] = json!(policy.0);
        result["roles"] = json!(policy.1.roles);
    }
    result["op"] = result["command"]["op"].clone();
    if let Some(task) = cmd.task() {
        result["task"] = json!(task)
    }
    if let Some(assignments) = assignments {
        result["assignments"] = json!(assignments);
    }
    let receipt = result.to_string();
    if receipt.len() >= 8192 {
        return Err(Error::Limit);
    }
    db.execute(
        "INSERT INTO team_events VALUES(?,?,?)",
        params![revision as i64, request, receipt],
    )?;
    Ok(result)
}

pub(super) fn handle(
    db: &Connection,
    req: &Request,
    actor: &auth::Principal,
    reply: &mut Value,
    revision: u64,
    policy: (&Workflow, &Engine),
) -> Result<()> {
    if !actor.protected() && req.action != Action::Plan {
        return Err(Error::Permissions);
    }
    if req.action == Action::Journal {
        return journal(db, req, reply, revision);
    }
    let mut plan = load(db)?;
    if let Some(cmd) = &req.engine {
        if req.revision != Some(revision) {
            return Err(Error::Stale);
        }
        if super::database::duplicate(db, req)? {
            return Err(Error::Conflict);
        }
        let assignments = apply(db, &mut plan, cmd, &actor.id, actor.lead(), policy)?;
        migrate(db)?;
        // Historical task IDs remain reserved across plan archives. A stale
        // assignment must never name a newly created task in the same install.
        if let Command::Create { task, .. } = cmd {
            if db.execute("INSERT OR IGNORE INTO team_keys VALUES(?)", [task])? != 1 {
                return Err(Error::Conflict);
            }
        }
        if let Command::Schedule { enabled } = cmd {
            if !actor.lead() {
                return Err(Error::Permissions);
            }
            db.execute(
                "UPDATE team_state SET package_revision=?,sponsor=? WHERE singleton=1",
                params![
                    enabled.then_some(req.package_revision as i64),
                    enabled.then_some(&actor.id)
                ],
            )?;
        }
        reply["receipt"] = save(
            db,
            &plan,
            Change {
                digest: &req.digest,
                assignments,
                policy,
                actor: &actor.id,
                request: req.request_id.as_deref().ok_or(Error::Invalid)?,
                cmd,
                revision: revision + 1,
                background: false,
            },
        )?;
        reply["revision"] = json!(revision + 1);
    }
    reply["plan"] = json!(plan);
    reply["workflow"] = json!(policy.0);
    reply["engine"] = json!(policy.1);
    reply["scheduled"] = json!(armed(db, req.package_revision)?.is_some());
    Ok(())
}

pub(super) fn pump(
    db: &mut Connection,
    package: u64,
    digest: &str,
    policy: (&Workflow, &Engine),
) -> Result<bool> {
    let tx = db.transaction()?;
    let Some((actor, seen)) = armed(&tx, package)? else {
        return Ok(false);
    };
    let revision = super::database::revision(&tx)?;
    let seen = u64::try_from(seen).map_err(|_| Error::Storage)?;
    if seen == revision {
        return Ok(false);
    }
    if seen > revision {
        return Err(Error::Storage);
    }
    let mut plan = load(&tx)?;
    let before = encode(&plan)?;
    let cmd = Command::Tick {};
    let assignments = apply(&tx, &mut plan, &cmd, &actor, true, policy)?;
    let changed = encode(&plan)? != before;
    if changed {
        let id = uuid::Uuid::new_v4().to_string();
        save(
            &tx,
            &plan,
            Change {
                digest,
                assignments,
                policy,
                actor: &actor,
                request: &id,
                cmd: &cmd,
                revision: revision + 1,
                background: true,
            },
        )?;
    } else {
        tx.execute(
            "UPDATE team_state SET seen=? WHERE singleton=1",
            [revision as i64],
        )?;
    }
    tx.commit()?;
    Ok(changed)
}
