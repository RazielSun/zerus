//! One local namespace per installation. The package lock remains held for
//! this bounded exchange. No provider code runs and no native task is touched.
use super::{Action, Binding, Error, Request, Result, MAX_REVISION};
use rusqlite::{params, Connection, OpenFlags, OptionalExtension, Row};
use serde_json::{json, Value};
use std::path::Path;
use std::time::Duration;

use zerus_extension_contract::board::PAGE_SIZE as PAGE;
const SCHEMA: &str = "
CREATE TABLE owner(singleton INTEGER PRIMARY KEY CHECK(singleton=1), installation TEXT NOT NULL) STRICT;
CREATE TABLE tasks(
 task TEXT PRIMARY KEY, title TEXT NOT NULL, assignee TEXT NOT NULL, status TEXT NOT NULL,
 attempt INTEGER NOT NULL, created INTEGER NOT NULL UNIQUE,
 machine TEXT, conversation TEXT
) STRICT;
CREATE INDEX tasks_link ON tasks(machine,conversation,created);
CREATE TABLE events(
 revision INTEGER PRIMARY KEY, request TEXT NOT NULL UNIQUE, task TEXT NOT NULL REFERENCES tasks(task),
 attempt INTEGER NOT NULL, action TEXT NOT NULL, assignee TEXT NOT NULL, note TEXT,
 machine TEXT, conversation TEXT
) STRICT;
CREATE INDEX events_task ON events(task,revision);
CREATE INDEX events_link ON events(machine,conversation,revision);
PRAGMA user_version=1;";

impl From<rusqlite::Error> for Error {
    fn from(_: rusqlite::Error) -> Self {
        Error::Storage
    }
}

fn database(dir: &Path, key: &str, create: bool) -> Result<Connection> {
    let folder = dir.join("extension-boards-v1");
    let path = folder.join(format!("{key}.sqlite"));
    if !folder.try_exists().map_err(|_| Error::Storage)? {
        if !create {
            return Err(Error::Storage);
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            std::fs::DirBuilder::new()
                .mode(0o700)
                .create(&folder)
                .map_err(|_| Error::Storage)?;
        }
        #[cfg(windows)]
        zerus_client_core::fsx::ensure_private_dir(&folder).map_err(|_| Error::Storage)?;
    }
    let meta = folder.symlink_metadata().map_err(|_| Error::Storage)?;
    if !meta.is_dir() {
        return Err(Error::Storage);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        // SAFETY: geteuid has no arguments.
        if meta.uid() != unsafe { libc::geteuid() } || meta.mode() & 0o077 != 0 {
            return Err(Error::Storage);
        }
    }
    #[cfg(windows)]
    zerus_client_core::fsx::ensure_private_dir(&folder).map_err(|_| Error::Storage)?;
    match path.symlink_metadata() {
        Ok(meta) => {
            if create || meta.len() == 0 || !meta.is_file() {
                return Err(Error::Storage);
            }
            #[cfg(unix)]
            {
                use std::os::unix::fs::MetadataExt;
                // SAFETY: geteuid has no arguments.
                if meta.uid() != unsafe { libc::geteuid() }
                    || meta.nlink() != 1
                    || meta.mode() & 0o077 != 0
                {
                    return Err(Error::Storage);
                }
            }
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            if !create {
                return Err(Error::Storage);
            }
            let mut opts = std::fs::OpenOptions::new();
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                opts.mode(0o600);
            }
            opts.create_new(true)
                .write(true)
                .open(&path)
                .map_err(|_| Error::Storage)?;
        }
        Err(_) => return Err(Error::Storage),
    };
    let connection = Connection::open_with_flags(
        &path,
        OpenFlags::SQLITE_OPEN_READ_WRITE
            | OpenFlags::SQLITE_OPEN_NO_MUTEX
            | OpenFlags::SQLITE_OPEN_NOFOLLOW,
    )?;
    connection.busy_timeout(Duration::ZERO)?;
    connection.execute_batch(
        "PRAGMA trusted_schema=OFF; PRAGMA synchronous=FULL; PRAGMA foreign_keys=ON;",
    )?;
    if create {
        let tx = connection.unchecked_transaction()?;
        tx.execute_batch(SCHEMA)?;
        tx.execute("INSERT INTO owner VALUES(1, ?1)", [key])?;
        tx.commit()?;
    }
    if connection.query_row("PRAGMA user_version", [], |row| row.get::<_, u32>(0))? != 1 {
        return Err(Error::Storage);
    }
    let actual: String = connection.query_row(
        "SELECT installation FROM owner WHERE singleton=1",
        [],
        |row| row.get(0),
    )?;
    if actual != key {
        return Err(Error::Storage);
    }
    Ok(connection)
}

// Before the host commits a new installation, provision its database.
// A missing database for an existing key must never reset a journal to zero.
pub(in super::super) fn provision(dir: &Path, key: &str) -> Result<()> {
    drop(database(dir, key, true)?);
    #[cfg(unix)]
    for folder in [dir.join("extension-boards-v1"), dir.to_path_buf()] {
        std::fs::File::open(folder)
            .and_then(|f| f.sync_all())
            .map_err(|_| Error::Storage)?;
    }
    Ok(())
}

fn binding(row: &Row<'_>) -> rusqlite::Result<Option<Binding>> {
    match row.get::<_, Option<String>>("machine")? {
        None => Ok(None),
        Some(machine) => Ok(Some(Binding {
            machine,
            conversation: row.get("conversation")?,
        })),
    }
}

fn task(row: &Row<'_>) -> rusqlite::Result<Value> {
    let mut value = json!({"task":row.get::<_,String>("task")?,"title":row.get::<_,String>("title")?,
        "assignee":row.get::<_,String>("assignee")?,"attempt":row.get::<_,i64>("attempt")?,
        "status":row.get::<_,String>("status")?});
    if let Some(b) = binding(row)? {
        value["binding"] = json!(b)
    }
    Ok(value)
}

fn event(row: &Row<'_>) -> rusqlite::Result<Value> {
    let mut value = json!({"task":row.get::<_,String>("task")?,"attempt":row.get::<_,i64>("attempt")?,
        "assignee":row.get::<_,String>("assignee")?,"revision":row.get::<_,i64>("revision")?,
        "action":row.get::<_,String>("action")?,"requestId":row.get::<_,String>("request")?});
    if let Some(note) = row.get::<_, Option<String>>("note")? {
        value["note"] = json!(note)
    }
    Ok(value)
}

fn load(db: &Connection, req: &Request) -> Result<Value> {
    let item = db
        .query_row("SELECT * FROM tasks WHERE task=?1", [&req.task], task)
        .optional()?
        .ok_or(Error::Conflict)?;
    if req.binding.is_some() && item["binding"] != json!(req.binding) {
        return Err(Error::Conflict);
    }
    Ok(item)
}

fn receipt(db: &Connection, req: &Request) -> Result<Value> {
    let mut stmt = db.prepare("SELECT * FROM events WHERE request=?1")?;
    let mut rows = stmt.query([&req.request_id])?;
    let row = rows.next()?.ok_or(Error::Conflict)?;
    if req.binding.is_some() && binding(row)? != req.binding {
        return Err(Error::Conflict);
    }
    Ok(event(row)?)
}

fn list(db: &Connection, req: &Request, reply: &mut Value) -> Result<()> {
    use Action::*;
    // Fixed SQL variants let SQLite seek directly to the correct index even
    // when a single conversation has few matches on a very large board.
    let (column, table, order, key) = match req.action {
        List => ("created", "tasks", "< ?1 ORDER BY created DESC", "tasks"),
        Events => ("revision", "events", "> ?1 ORDER BY revision ASC", "events"),
        History => (
            "revision",
            "events",
            "< ?1 ORDER BY revision DESC",
            "events",
        ),
        _ => return Err(Error::Invalid),
    };
    let mut values: Vec<rusqlite::types::Value> =
        vec![(req.cursor.or(req.after).unwrap_or(MAX_REVISION + 1) as i64).into()];
    let filter = if req.action == History {
        load(db, req)?;
        values.push(req.task.clone().ok_or(Error::Invalid)?.into());
        "task=?2 AND "
    } else if let Some(b) = &req.binding {
        values.extend([b.machine.clone().into(), b.conversation.clone().into()]);
        "machine=?2 AND conversation=?3 AND "
    } else {
        ""
    };
    let mut stmt = db.prepare(&format!(
        "SELECT * FROM {table} WHERE {filter}{column} {order} LIMIT {}",
        PAGE + 1
    ))?;
    let mut rows = stmt.query(rusqlite::params_from_iter(values))?;
    let mut items = Vec::new();
    let mut next = 0u64;
    while let Some(row) = rows.next()? {
        if items.len() == PAGE {
            reply["next"] = json!(next);
            break;
        }
        next = u64::try_from(row.get::<_, i64>(column)?).map_err(|_| Error::Storage)?;
        items.push(if req.action == List {
            task(row)?
        } else {
            event(row)?
        });
    }
    reply[key] = json!(items);
    Ok(())
}

fn write(db: &Connection, req: &Request, revision: u64) -> Result<()> {
    use Action::*;
    if revision > MAX_REVISION {
        return Err(Error::Limit);
    }
    let (attempt, status, assignee, link) = if req.action == Create {
        (
            0,
            "todo",
            req.assignee.as_deref().ok_or(Error::Invalid)?.to_owned(),
            req.binding.clone(),
        )
    } else {
        let item = load(db, req)?;
        let mut attempt = item["attempt"].as_u64().ok_or(Error::Storage)?;
        let mut who = item["assignee"].as_str().ok_or(Error::Storage)?.to_owned();
        let state = match (item["status"].as_str(), req.action) {
            (Some("todo"), Start) => {
                attempt = attempt.checked_add(1).ok_or(Error::Limit)?;
                "working"
            }
            (Some("working"), Submit) => "review",
            (Some("review"), Return) => "todo",
            (Some("review"), Accept) => "accepted",
            (Some("todo" | "working" | "review"), Reassign)
                if req.assignee.as_ref() != Some(&who) =>
            {
                who = req.assignee.clone().ok_or(Error::Invalid)?;
                "todo"
            }
            _ => return Err(Error::Conflict),
        };
        let link: Option<Binding> =
            serde_json::from_value(item["binding"].clone()).map_err(|_| Error::Storage)?;
        (attempt, state, who, link)
    };
    let attempt = i64::try_from(attempt).map_err(|_| Error::Storage)?;
    let revision = revision as i64;
    let machine = link.as_ref().map(|b| &b.machine);
    let conversation = link.as_ref().map(|b| &b.conversation);
    let changed = if req.action == Create {
        db.execute(
            "INSERT INTO tasks(task,title,assignee,status,attempt,created,machine,conversation)
            VALUES(?,?,?,?,?,?,?,?) ON CONFLICT(task) DO NOTHING",
            params![
                req.task,
                req.title,
                assignee,
                status,
                attempt,
                revision,
                machine,
                conversation
            ],
        )?
    } else {
        db.execute(
            "UPDATE tasks SET status=?, attempt=?, assignee=? WHERE task=?",
            params![status, attempt, assignee, req.task],
        )?
    };
    if changed != 1 {
        return Err(Error::Conflict);
    }
    let action = serde_json::to_value(req.action).map_err(|_| Error::Invalid)?;
    let appended = db.execute(
        "INSERT INTO events(revision,request,task,attempt,action,assignee,note,machine,conversation)
         VALUES(?,?,?,?,?,?,?,?,?) ON CONFLICT(request) DO NOTHING",
        params![revision,req.request_id,req.task,attempt,action.as_str(),assignee,req.note,machine,conversation],
    )?;
    if appended != 1 {
        return Err(Error::Conflict);
    }
    Ok(())
}

pub(super) fn exchange(dir: &Path, key: &str, req: &Request, reply: &mut Value) -> Result<()> {
    use Action::*;
    let mut db = database(dir, key, false)?;
    let tx = db.transaction()?;
    let revision = tx.query_row("SELECT COALESCE(MAX(revision),0) FROM events", [], |r| {
        r.get::<_, i64>(0)
    })?;
    let revision = u64::try_from(revision).map_err(|_| Error::Storage)?;
    if revision > MAX_REVISION {
        return Err(Error::Storage);
    }
    reply["revision"] = json!(revision);
    match req.action {
        List | Events | History => {
            if req.after.is_some_and(|a| a > revision) {
                return Err(Error::Stale);
            }
            list(&tx, req, reply)?;
        }
        Watch => reply["changed"] = json!(Some(revision) != req.revision),
        Receipt => reply["receipt"] = receipt(&tx, req)?,
        _ => {
            if req.revision != Some(revision) {
                return Err(Error::Stale);
            }
            write(&tx, req, revision + 1)?;
            reply["revision"] = json!(revision + 1);
            reply["receipt"] = receipt(&tx, req)?;
        }
    }
    tx.commit()?;
    Ok(())
}
