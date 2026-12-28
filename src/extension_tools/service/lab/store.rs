//! One operator-created directory per trial, independent of all desktop stores.
//! The fixture ledger and scheduler have separate transaction boundaries.
use super::{Installation, Result};
use rusqlite::{params, Connection, OpenFlags, OptionalExtension, TransactionBehavior};
use std::fs::{self, File, OpenOptions};
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt};
use std::path::Path;
use std::time::Duration;

pub(super) struct Store {
    db: Connection,
    folder: File,
    timer: File,
}

fn private(path: &Path, directory: bool) -> Result<()> {
    let m = fs::symlink_metadata(path).map_err(|_| "directory")?;
    // SAFETY: geteuid has no preconditions.
    if m.uid() != unsafe { libc::geteuid() }
        || m.mode() & 0o077 != 0
        || !(if directory {
            m.is_dir()
        } else {
            m.is_file() && m.nlink() == 1
        })
    {
        return Err("directory");
    }
    Ok(())
}

impl Store {
    pub fn open(path: &Path, create: bool) -> Result<Self> {
        if create {
            fs::DirBuilder::new()
                .mode(0o700)
                .create(path)
                .map_err(|_| "directory")?;
        }
        private(path, true)?;
        let folder = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_DIRECTORY)
            .open(path)
            .map_err(|_| "directory")?;
        let timer = OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(create)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(path.join("timer.lock"))
            .map_err(|_| "directory")?;
        let file = path.join("service.sqlite3");
        if create {
            OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(&file)
                .map_err(|_| "directory")?;
        }
        private(&file, false)?;
        let db = Connection::open_with_flags(
            file,
            OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NOFOLLOW,
        )
        .map_err(|_| "store")?;
        db.busy_timeout(Duration::from_millis(100))
            .map_err(|_| "store")?;
        db.execute_batch(
            "PRAGMA trusted_schema=OFF; PRAGMA synchronous=FULL; PRAGMA temp_store=MEMORY;",
        )
        .map_err(|_| "store")?;
        Ok(Self { db, folder, timer })
    }

    pub fn init(&mut self, installation: &Installation, module: &[u8]) -> Result<()> {
        let tx = self.db.transaction().map_err(|_| "store")?;
        tx.execute_batch("
            CREATE TABLE installation(id INTEGER PRIMARY KEY CHECK(id=1), body BLOB NOT NULL CHECK(length(body)<=65536), module BLOB NOT NULL CHECK(length(module)<=65536)) STRICT;
            CREATE TABLE sessions(id INTEGER PRIMARY KEY, run TEXT NOT NULL, cursor INTEGER NOT NULL, status INTEGER NOT NULL) STRICT;
            CREATE TABLE inbox(token TEXT PRIMARY KEY, run TEXT NOT NULL, body TEXT NOT NULL) STRICT;
            WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<20000)
            INSERT INTO sessions SELECT i,'run-1',0,3 FROM n;
        ").map_err(|_|"store")?;
        tx.execute(
            "INSERT INTO installation VALUES(1,?,?)",
            params![encode(installation)?, module],
        )
        .map_err(|_| "store")?;
        tx.commit().map_err(|_| "store")?;
        self.folder.sync_all().map_err(|_| "store")
    }

    // Only the guest executor takes this nonblocking lease. Revocation and
    // fixture changes can still commit while the worker is sleeping or busy.
    pub fn lease(&self) -> Result<()> {
        self.folder.try_lock().map_err(|_| "busy")
    }

    pub fn timer(&self) -> Result<()> {
        self.timer.try_lock().map_err(|_| "busy")
    }

    pub fn load(&self) -> Result<Installation> {
        read(&self.db)
    }

    pub fn module(&self) -> Result<Vec<u8>> {
        module(&self.db)
    }

    pub fn commit(
        &mut self,
        old: &Installation,
        mut next: Installation,
        check_target: bool,
    ) -> Result<Installation> {
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|_| "busy")?;
        let current = read(&tx)?;
        if current.pin() != old.pin()
            || current.sha256 != old.sha256
            || current.id != old.id
            || current.grants != old.grants
        {
            return Err("stale");
        }
        if check_target {
            super::verified(&module(&tx)?, &next.sha256)?;
            fresh(&tx, &next)?;
        }
        // Revocation and delivery serialize on this same transaction. Keep
        // evidence even if the guest is gone before consuming the receipt.
        if !next.enabled && current.admitted {
            let accepted = receipt(&tx, &current)?;
            next.last = Some(super::Receipt {
                token: current.pending.as_ref().ok_or("pending")?.token,
                outcome: if accepted { "accepted" } else { "unknown" }.into(),
            });
            next.pending = None;
            next.admitted = false;
        }
        next.revision = old.revision.checked_add(1).ok_or("quota")?;
        tx.execute(
            "UPDATE installation SET body=? WHERE id=1",
            [encode(&next)?],
        )
        .map_err(|_| "store")?;
        tx.commit().map_err(|_| "store")?;
        Ok(next)
    }

    pub fn observe(&self, s: &Installation) -> Result<(u32, u32)> {
        target(&self.db, s)
    }

    pub fn fixture(
        &mut self,
        s: &Installation,
        cursor: u32,
        status: u32,
        replace: bool,
    ) -> Result<()> {
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|_| "busy")?;
        if read(&tx)?.pin() != s.pin() {
            return Err("stale");
        }
        let run = if replace { "run-2" } else { &s.target.run };
        let changed = tx
            .execute(
                "UPDATE sessions SET cursor=?,status=?,run=? WHERE id=? AND run=? AND cursor<?",
                params![cursor, status, run, s.target.session, s.target.run, cursor],
            )
            .map_err(|_| "store")?;
        if changed != 1 {
            return Err("cursor");
        }
        tx.commit().map_err(|_| "store")
    }

    // Called only on the original stack, never by recovery. The synthetic
    // recipient records the actual bytes and token as its durable receipt.
    pub fn deliver(&mut self, s: &Installation) -> Result<()> {
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|_| "busy")?;
        let current = read(&tx)?;
        if s.pin() != current.pin() || !current.enabled || !current.admitted || !current.grants.send
        {
            return Err("stale");
        }
        let p = current.pending.as_ref().ok_or("pending")?;
        if current.pending != s.pending {
            return Err("review");
        }
        super::verified(&module(&tx)?, &current.sha256)?;
        fresh(&tx, &current)?;
        let count = tx
            .execute(
                "INSERT INTO inbox SELECT ?,?,? WHERE (SELECT COUNT(*) FROM inbox)<4096",
                params![p.token.to_string(), p.target.run, p.text],
            )
            .map_err(|_| "store")?;
        if count != 1 {
            return Err("quota");
        }
        tx.commit().map_err(|_| "store")
    }

    pub fn receipt(&self, s: &Installation) -> Result<bool> {
        receipt(&self.db, s)
    }

    pub fn snapshot(&self, expected: Option<&Installation>) -> Result<serde_json::Value> {
        let tx = self.db.unchecked_transaction().map_err(|_| "store")?;
        let current = read(&tx)?;
        if expected.is_some_and(|s| s.pin() != current.pin()) {
            return Err("stale");
        }
        let delivered = tx
            .query_row("SELECT COUNT(*) FROM inbox", [], |r| r.get(0))
            .map_err(|_| "store")?;
        Ok(current.reply(delivered))
    }
}

fn encode(s: &Installation) -> Result<Vec<u8>> {
    serde_json::to_vec(s).map_err(|_| "store")
}

fn read(db: &Connection) -> Result<Installation> {
    let bytes: Vec<u8> = db
        .query_row(
            "SELECT body FROM installation WHERE id=1 AND length(body)<=65536",
            [],
            |r| r.get(0),
        )
        .map_err(|_| "store")?;
    let saved: Installation = serde_json::from_slice(&bytes).map_err(|_| "store")?;
    saved.validate()?;
    Ok(saved)
}

fn target(db: &Connection, s: &Installation) -> Result<(u32, u32)> {
    db.query_row(
        "SELECT cursor,status FROM sessions WHERE id=? AND run=?",
        params![s.target.session, s.target.run],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )
    .map_err(|_| "target")
}

fn fresh(db: &Connection, s: &Installation) -> Result<()> {
    if target(db, s)?.0 != s.cursor {
        return Err("cursor");
    }
    Ok(())
}

fn receipt(db: &Connection, s: &Installation) -> Result<bool> {
    let p = s.pending.as_ref().ok_or("pending")?;
    db.query_row(
        "SELECT 1 FROM inbox WHERE token=? AND run=? AND body=?",
        params![p.token.to_string(), p.target.run, p.text],
        |_| Ok(()),
    )
    .optional()
    .map(|r| r.is_some())
    .map_err(|_| "store")
}

fn module(db: &Connection) -> Result<Vec<u8>> {
    db.query_row(
        "SELECT module FROM installation WHERE id=1 AND length(module)<=65536",
        [],
        |row| row.get(0),
    )
    .map_err(|_| "store")
}
