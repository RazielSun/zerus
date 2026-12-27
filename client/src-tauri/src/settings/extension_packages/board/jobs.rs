//! All reads and transitions run inside the board transaction. No job supplies
//! code, paths or executable arguments. A lease is for one claim only.
use super::{Action, Error, Request, Result};
use rusqlite::{params, Connection, OptionalExtension, Row};
use serde_json::{json, Value};
use zerus_extension_contract::board::jobs::{
    command, Command, Op, LEASE_SECONDS, MAX_JOBS, MAX_OPEN, MAX_WORKERS, RECIPE,
};

pub(super) fn ensure_schema(db: &Connection) -> Result<()> {
    db.execute_batch(
        "CREATE TABLE IF NOT EXISTS board_jobs(
            seq INTEGER PRIMARY KEY, id TEXT NOT NULL UNIQUE, task TEXT NOT NULL REFERENCES tasks(task),
            attempt INTEGER NOT NULL, stage INTEGER NOT NULL, sha256 TEXT NOT NULL,
            state TEXT NOT NULL, revision INTEGER NOT NULL CHECK(revision BETWEEN 1 AND 5),
            board_revision INTEGER NOT NULL, worker TEXT, lease_until INTEGER, digest TEXT,
            open INTEGER GENERATED ALWAYS AS (state IN ('queued','claimed','running','draining')) STORED
        ) STRICT;
        CREATE UNIQUE INDEX IF NOT EXISTS board_jobs_open ON board_jobs(task) WHERE open=1;
        CREATE INDEX IF NOT EXISTS board_jobs_task ON board_jobs(task,seq);
        CREATE TABLE IF NOT EXISTS board_job_receipts(
            request TEXT PRIMARY KEY, job TEXT NOT NULL REFERENCES board_jobs(id) ON DELETE CASCADE,
            revision INTEGER NOT NULL, state TEXT NOT NULL, actor TEXT NOT NULL,
            UNIQUE(job,revision)
        ) STRICT;",
    )?;
    Ok(())
}

pub(super) fn ensure_idle(db: &Connection, task: &str) -> Result<()> {
    if db
        .prepare("SELECT 1 FROM board_jobs WHERE task=? AND open=1")?
        .exists([task])?
    {
        return Err(Error::Conflict);
    }
    Ok(())
}

pub(super) fn ensure_removable(db: &Connection) -> Result<()> {
    if db
        .prepare("SELECT 1 FROM board_jobs WHERE open=1")?
        .exists([])?
    {
        return Err(Error::Conflict);
    }
    Ok(())
}

struct Job {
    id: String,
    task: String,
    stage: u64,
    attempt: u64,
    sha256: String,
    revision: u64,
    state: String,
    worker: Option<String>,
    lease: Option<i64>,
    digest: Option<String>,
}

impl Job {
    fn load(row: &Row<'_>) -> rusqlite::Result<Self> {
        let number = |name: &str| -> rusqlite::Result<u64> {
            let index = row.as_ref().column_index(name)?;
            let value: i64 = row.get(index)?;
            value
                .try_into()
                .map_err(|_| rusqlite::Error::IntegralValueOutOfRange(index, value))
        };
        Ok(Self {
            id: row.get("id")?,
            task: row.get("task")?,
            stage: number("stage")?,
            attempt: number("attempt")?,
            sha256: row.get("sha256")?,
            revision: number("revision")?,
            state: row.get("state")?,
            worker: row.get("worker")?,
            lease: row.get("lease_until")?,
            digest: row.get("digest")?,
        })
    }

    fn state(&self, now: i64) -> &str {
        if self
            .lease
            .is_some_and(|end| now >= end || now < end - LEASE_SECONDS)
        {
            "unknown"
        } else {
            &self.state
        }
    }

    fn report(&self, db: &Connection, now: i64) -> Result<Value> {
        let state = self.state(now);
        let mut stmt = db.prepare(
            "SELECT request,revision,state,actor FROM board_job_receipts WHERE job=? ORDER BY revision LIMIT 6",
        )?;
        let receipts = stmt
            .query_map([&self.id], |r| {
                Ok(json!({
                    "requestId":r.get::<_,String>(0)?, "revision":r.get::<_,i64>(1)?,
                    "state":r.get::<_,String>(2)?, "actor":r.get::<_,String>(3)?
                }))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        if receipts.len() as u64 != self.revision {
            return Err(Error::Storage);
        }
        let last = receipts.last().ok_or(Error::Storage)?;
        let progress = match state {
            "queued" => 0,
            "claimed" => 10,
            "running" | "draining" | "unknown" => 50,
            "passed" | "failed" | "cancelled" | "abandoned" => 100,
            _ => return Err(Error::Storage),
        };
        let mut result = json!({"id":self.id,"task":self.task,"stage":self.stage,"attempt":self.attempt,
            "recipe":RECIPE,"sha256":self.sha256,"revision":self.revision,"state":state,
            "progress":progress,"requestId":last["requestId"],"receipts":receipts});
        if let Some(end) = self.lease {
            result["leaseUntil"] = json!(end);
        }
        if let Some(digest) = &self.digest {
            result["digest"] = json!(digest);
        }
        Ok(result)
    }

    fn advance(&mut self, db: &Connection, cmd: &Command, actor: &str, now: i64) -> Result<()> {
        use Op::*;
        if cmd.revision != Some(self.revision) {
            return Err(Error::Stale);
        }
        if matches!(cmd.op, Admit | Finish | Drain) && self.worker.as_deref() != Some(actor) {
            return Err(Error::Permissions);
        }
        let next = match (self.state(now), cmd.op) {
            ("queued", Claim) if cmd.sha256.as_ref() == Some(&self.sha256) => {
                let leased: i64 = db.query_row(
                    "SELECT count(*) FROM board_jobs WHERE lease_until IS NOT NULL",
                    [],
                    |r| r.get(0),
                )?;
                if leased >= MAX_WORKERS {
                    return Err(Error::Limit);
                }
                self.worker = Some(actor.to_owned());
                self.lease = Some(now + LEASE_SECONDS);
                "claimed"
            }
            ("claimed", Admit) => "running",
            ("running", Finish) => {
                self.digest.clone_from(&cmd.digest);
                cmd.result.as_deref().ok_or(Error::Invalid)?
            }
            ("queued" | "claimed", Cancel) | ("draining", Drain) => "cancelled",
            ("running", Cancel) => "draining",
            ("unknown", Resolve) => "abandoned",
            _ => return Err(Error::Conflict),
        };
        if !matches!(next, "claimed" | "running" | "draining") {
            self.lease = None;
        }
        self.state = next.to_owned();
        self.revision += 1;
        Ok(())
    }
}

fn reserve(db: &Connection, revision: i64) -> Result<()> {
    let (count, open): (i64, i64) = db.query_row(
        "SELECT count(*),coalesce(sum(open),0) FROM board_jobs",
        [],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    if open >= MAX_OPEN {
        return Err(Error::Limit);
    }
    // Never evict a live job or a request that could still pass the board
    // revision guard. Receipts follow the terminal job via ON DELETE CASCADE.
    if count >= MAX_JOBS
        && db.execute(
            "DELETE FROM board_jobs WHERE seq=(SELECT seq FROM board_jobs
         WHERE open=0 AND board_revision<? ORDER BY seq LIMIT 1)",
            [revision],
        )? != 1
    {
        return Err(Error::Limit);
    }
    Ok(())
}

pub(super) fn handle(
    db: &Connection,
    req: &Request,
    revision: u64,
    reply: &mut Value,
    lead: bool,
    actor: &str,
) -> Result<()> {
    use Op::*;
    let cmd = command(req).map_err(|_| Error::Invalid)?;
    let task = req.task.as_deref().ok_or(Error::Invalid)?;
    let now: i64 = db.query_row("SELECT unixepoch()", [], |r| r.get(0))?;
    let load = |id: &str| -> Result<Job> {
        db.query_row(
            "SELECT * FROM board_jobs WHERE task=? AND id=?",
            [task, id],
            Job::load,
        )
        .optional()?
        .ok_or(Error::Conflict)
    };
    if req.action == Action::Jobs {
        let item = if let Some(id) = &cmd.id {
            Some(load(id)?)
        } else {
            db.query_row(
                "SELECT * FROM board_jobs WHERE task=? ORDER BY seq DESC LIMIT 1",
                [task],
                Job::load,
            )
            .optional()?
        };
        reply["job"] = match item {
            Some(job)
                if req.attempt.is_none()
                    || (req.stage, req.attempt) == (Some(job.stage), Some(job.attempt)) =>
            {
                job.report(db, now)?
            }
            Some(_) if cmd.op == Status => return Err(Error::Stale),
            _ => Value::Null,
        };
        return Ok(());
    }
    if matches!(cmd.op, Enqueue | Cancel | Resolve) && !lead {
        return Err(Error::Permissions);
    }
    let request = req.request_id.as_deref().ok_or(Error::Invalid)?;
    let attempt = req.attempt.ok_or(Error::Invalid)?;
    let stage = req.stage.ok_or(Error::Invalid)?;
    if req.revision != Some(revision)
        || attempt == 0
        || !db
            .prepare("SELECT 1 FROM tasks WHERE task=? AND status='working' AND attempt=?")?
            .exists(params![task, attempt as i64])?
    {
        return Err(Error::Stale);
    }
    if db
        .prepare("SELECT 1 FROM board_job_receipts WHERE request=?")?
        .exists([request])?
    {
        return Err(Error::Conflict);
    }
    let job = if cmd.op == Enqueue {
        ensure_idle(db, task)?;
        reserve(db, revision as i64)?;
        db.execute(
            "INSERT INTO board_jobs(id,task,stage,attempt,sha256,revision,state,board_revision)
             VALUES(?,?,?,?,?,1,'queued',?)",
            params![
                request,
                task,
                stage as i64,
                attempt as i64,
                cmd.sha256,
                revision as i64
            ],
        )?;
        load(request)?
    } else {
        let mut job = load(cmd.id.as_deref().ok_or(Error::Invalid)?)?;
        if (job.attempt, job.stage) != (attempt, stage) {
            return Err(Error::Stale);
        }
        job.advance(db, &cmd, actor, now)?;
        db.execute("UPDATE board_jobs SET state=?,revision=?,worker=?,lease_until=?,digest=?,board_revision=? WHERE id=?",
            params![job.state,job.revision as i64,job.worker,job.lease,job.digest,revision as i64,job.id])?;
        job
    };
    db.execute(
        "INSERT INTO board_job_receipts(request,job,revision,state,actor) VALUES(?,?,?,?,?)",
        params![request, job.id, job.revision as i64, job.state, actor],
    )?;
    reply["job"] = job.report(db, now)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use uuid::Uuid;

    fn db() -> Connection {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch(
            "PRAGMA foreign_keys=ON; PRAGMA trusted_schema=OFF;
            CREATE TABLE tasks(task TEXT PRIMARY KEY, attempt INTEGER, status TEXT);
            INSERT INTO tasks VALUES('release',1,'working');",
        )
        .unwrap();
        ensure_schema(&db).unwrap();
        db
    }

    fn send(db: &Connection, actor: &str, job: Value) -> Result<Value> {
        send_to(db, actor, "release", job)
    }

    fn send_to(db: &Connection, actor: &str, task: &str, job: Value) -> Result<Value> {
        let mut r = json!({"api":"board.tasks/1","id":"ember.board","packageRevision":2,
            "digest":"d".repeat(64),"action":"jobs","task":task,"job":job});
        if !matches!(job["op"].as_str(), Some("status" | "latest")) {
            r["action"] = json!("job");
            r["attempt"] = json!(1);
            r["stage"] = json!(1);
            r["requestId"] = json!(Uuid::new_v4());
            r["revision"] = json!(2);
        }
        let req = Request::parse(&r.to_string()).map_err(|_| Error::Invalid)?;
        let mut reply = json!({});
        let tx = db.unchecked_transaction()?;
        handle(&tx, &req, 2, &mut reply, actor == "owner", actor)?;
        tx.commit()?;
        Ok(reply["job"].clone())
    }

    fn enqueue() -> Value {
        json!({"op":"enqueue","recipe":RECIPE,"sha256":"a".repeat(64)})
    }

    fn claim(db: &Connection) -> Value {
        let queued = send(db, "owner", enqueue()).unwrap();
        let id = &queued["id"];
        assert_eq!(send(db, "owner", enqueue()), Err(Error::Conflict));
        let mut request = json!({"op":"claim","id":id,"revision":1,"sha256":"b".repeat(64)});
        assert_eq!(send(db, "worker", request.clone()), Err(Error::Conflict));
        request["sha256"] = queued["sha256"].clone();
        assert_eq!(
            send(db, "worker", request.clone()).unwrap()["state"],
            "claimed"
        );
        assert_eq!(send(db, "worker", request), Err(Error::Stale));
        let admit = json!({"op":"admit","id":id,"revision":2});
        assert_eq!(send(db, "other", admit.clone()), Err(Error::Permissions));
        assert_eq!(send(db, "worker", admit).unwrap()["state"], "running");
        id.clone()
    }

    #[test]
    fn exact_claim_and_bound_finish_with_durable_receipts() {
        let db = db();
        let latest = json!({"op":"latest"});
        assert_eq!(send(&db, "owner", latest.clone()).unwrap(), Value::Null);
        assert_eq!(send(&db, "worker", enqueue()), Err(Error::Permissions));
        let id = claim(&db);
        assert_eq!(ensure_idle(&db, "release"), Err(Error::Conflict));
        assert_eq!(ensure_removable(&db), Err(Error::Conflict));
        let finish =
            json!({"op":"finish","id":id,"revision":3,"result":"passed","digest":"e".repeat(64)});
        assert_eq!(send(&db, "other", finish.clone()), Err(Error::Permissions));
        let result = send(&db, "worker", finish.clone()).unwrap();
        assert_eq!(result["state"], "passed");
        assert_eq!(result["digest"], finish["digest"]);
        assert_eq!(result["receipts"].as_array().unwrap().len(), 4);
        assert_eq!(send(&db, "worker", finish), Err(Error::Stale));
        assert_eq!(send(&db, "owner", latest).unwrap(), result);
        ensure_removable(&db).unwrap();
    }

    #[test]
    fn cancel_drain_and_expiry_do_not_requeue_work() {
        let db = db();
        let id = claim(&db);
        let cancel = json!({"op":"cancel","id":id,"revision":3});
        assert_eq!(send(&db, "worker", cancel.clone()), Err(Error::Permissions));
        assert_eq!(send(&db, "owner", cancel).unwrap()["state"], "draining");
        assert!(ensure_removable(&db).is_err());
        let drain = json!({"op":"drain","id":id,"revision":4});
        assert_eq!(send(&db, "other", drain.clone()), Err(Error::Permissions));
        assert_eq!(send(&db, "worker", drain).unwrap()["state"], "cancelled");
        let id = claim(&db);
        db.execute(
            "UPDATE board_jobs SET lease_until=1 WHERE id=?",
            [id.as_str().unwrap()],
        )
        .unwrap();
        assert_eq!(
            send(&db, "worker", json!({"op":"status","id":id})).unwrap()["state"],
            "unknown"
        );
        assert_eq!(
            send(
                &db,
                "worker",
                json!({"op":"finish","result":"failed","id":id,"revision":3})
            ),
            Err(Error::Conflict)
        );
        assert!(ensure_removable(&db).is_err());
        let resolve = json!({"op":"resolve","id":id,"revision":3});
        assert_eq!(
            send(&db, "worker", resolve.clone()),
            Err(Error::Permissions)
        );
        assert_eq!(send(&db, "owner", resolve).unwrap()["state"], "abandoned");
        ensure_removable(&db).unwrap();
    }

    #[test]
    fn capacity_counts_expired_leases_until_explicit_resolution() {
        let db = db();
        for i in 0..MAX_OPEN {
            let task = format!("task-{i}");
            db.execute("INSERT INTO tasks VALUES(?,1,'working')", [&task])
                .unwrap();
            let queued = send_to(&db, "owner", &task, enqueue()).unwrap();
            if i == MAX_WORKERS {
                db.execute(
                    "UPDATE board_jobs SET lease_until=1 WHERE lease_until IS NOT NULL",
                    [],
                )
                .unwrap();
            }
            if i <= MAX_WORKERS {
                let result = send_to(
                    &db,
                    "worker",
                    &task,
                    json!({"op":"claim","id":queued["id"],"revision":1,"sha256":queued["sha256"]}),
                );
                if i == MAX_WORKERS {
                    assert_eq!(result, Err(Error::Limit));
                } else {
                    assert_eq!(result.unwrap()["state"], "claimed");
                }
            }
        }
        assert_eq!(send(&db, "owner", enqueue()), Err(Error::Limit));
    }

    #[test]
    fn retain_current_revision_receipts_until_board_pin_is_obsolete() {
        let db = db();
        for _ in 0..MAX_JOBS {
            let job = send(&db, "owner", enqueue()).unwrap();
            send(
                &db,
                "owner",
                json!({"op":"cancel","id":job["id"],"revision":1}),
            )
            .unwrap();
        }
        assert_eq!(send(&db, "owner", enqueue()), Err(Error::Limit));
        reserve(&db, 3).unwrap();
        let count: i64 = db
            .query_row("SELECT count(*) FROM board_job_receipts", [], |r| r.get(0))
            .unwrap();
        assert_eq!(count, (MAX_JOBS - 1) * 2);
    }
}
