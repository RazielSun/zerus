//! Private host evidence survives package changes and removal. The caller
//! holds the package lock through the reservation, never through an RPC.
//! Only a new insert authorizes an offer. All subsequent use is receipt-only.
use super::{Error, Record, Result, Status};
use rusqlite::{params, Connection, OpenFlags, OptionalExtension, Row, TransactionBehavior};
use std::fs;
use std::path::Path;
use std::time::Duration;
use zerus_extension_contract::board::{engine::task_id, uuid, MAX_REVISION, PAGE_SIZE};

const FOLDER: &str = "extension-handoffs-v1";
const FILE: &str = "ledger.sqlite";
const SCHEMA: &str = "
CREATE TABLE handoffs(
    seq INTEGER PRIMARY KEY CHECK(seq BETWEEN 1 AND 9007199254740991),
    installation TEXT NOT NULL, task TEXT NOT NULL, attempt INTEGER NOT NULL,
    request TEXT UNIQUE NOT NULL, record TEXT NOT NULL, checksum TEXT NOT NULL,
    UNIQUE(installation, task, attempt)
) STRICT;
PRAGMA user_version=1;";

fn check(path: &Path, directory: bool) -> Result<()> {
    let m = path.symlink_metadata().map_err(|_| Error::Storage)?;
    if (directory && !m.is_dir()) || (!directory && (!m.is_file() || m.len() == 0)) {
        return Err(Error::Storage);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        // SAFETY: geteuid has no arguments.
        if m.uid() != unsafe { libc::geteuid() }
            || m.mode() & 0o077 != 0
            || (!directory && m.nlink() != 1)
        {
            return Err(Error::Storage);
        }
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if m.file_attributes()
            & windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT
            != 0
        {
            return Err(Error::Storage);
        }
        if directory {
            zerus_client_core::fsx::ensure_private_dir(path).map_err(|_| Error::Storage)?;
        }
    }
    Ok(())
}

fn connect(path: &Path) -> Result<Connection> {
    let db = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_WRITE
            | OpenFlags::SQLITE_OPEN_NO_MUTEX
            | OpenFlags::SQLITE_OPEN_NOFOLLOW,
    )?;
    db.busy_timeout(Duration::ZERO)?;
    db.execute_batch("PRAGMA trusted_schema=OFF; PRAGMA synchronous=EXTRA;")?;
    Ok(db)
}

// Publish a complete empty database. Once the directory exists, a missing
// or empty file is a storage error, including on an attempted reservation.
fn provision(dir: &Path, folder: &Path) -> Result<()> {
    let staging = dir.join(format!(".handoffs-{}", ::uuid::Uuid::new_v4()));
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.create(&staging).map_err(|_| Error::Storage)?;
    let result = initialize(&staging)
        .and_then(|()| fs::rename(&staging, folder).map_err(|_| Error::Storage));
    if result.is_err() {
        let _ = fs::remove_file(staging.join(FILE));
        let _ = fs::remove_dir(staging);
    }
    result
}

fn initialize(staging: &Path) -> Result<()> {
    check(staging, true)?;
    let path = staging.join(FILE);
    let mut opts = fs::OpenOptions::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    opts.create_new(true)
        .write(true)
        .open(&path)
        .map_err(|_| Error::Storage)?;
    connect(&path)?.execute_batch(SCHEMA)?;
    Ok(())
}

fn open(dir: &Path, create: bool) -> Result<Option<Connection>> {
    // The host supplies the owner-checked, non-writable-by-others data directory.
    let folder = dir.join(FOLDER);
    match folder.symlink_metadata() {
        Ok(_) => (),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            if !create {
                return Ok(None);
            }
            provision(dir, &folder)?;
        }
        Err(_) => return Err(Error::Storage),
    }
    check(&folder, true)?;
    let path = folder.join(FILE);
    check(&path, false)?;
    let db = connect(&path)?;
    if db.query_row("PRAGMA user_version", [], |row| row.get::<_, u32>(0))? != 1 {
        return Err(Error::Storage);
    }
    // Also cover an interruption after publication but before either sync.
    #[cfg(unix)]
    if create {
        for parent in [folder.as_path(), dir] {
            fs::File::open(parent)
                .and_then(|f| f.sync_all())
                .map_err(|_| Error::Storage)?;
        }
    }
    Ok(Some(db))
}

fn encode(record: &Record) -> Result<String> {
    if !record.valid() {
        return Err(Error::Invalid);
    }
    let json = serde_json::to_string(record).map_err(|_| Error::Storage)?;
    if json.len() > 16384 {
        return Err(Error::Limit);
    }
    Ok(json)
}

// Bound each record in SQLite before decoding it. Every index key must
// match the saved original, including the native request / project Task ID.
const SELECT: &str = "SELECT seq,installation,task,attempt,request,checksum,
    CASE WHEN length(CAST(record AS BLOB)) BETWEEN 1 AND 16384 THEN record END FROM handoffs";

fn decode(row: &Row<'_>) -> Result<Record> {
    let text = |i: usize| row.get_ref(i)?.as_str().map_err(|_| Error::Storage);
    let json = text(6)?;
    let record: Record = serde_json::from_str(json).map_err(|_| Error::Storage)?;
    if !record.valid()
        || record.installation != text(1)?
        || record.source.task != text(2)?
        || record.source.attempt != row.get::<_, u32>(3)?
        || record.original.plan.request_id != text(4)?
        || super::super::storage::checksum(json.as_bytes()) != text(5)?
    {
        return Err(Error::Storage);
    }
    Ok(record)
}

pub(super) fn find(
    dir: &Path,
    installation: &str,
    task: &str,
    attempt: u32,
) -> Result<Option<Record>> {
    if !uuid(installation) || !task_id(task) || attempt == 0 {
        return Err(Error::Invalid);
    }
    let Some(db) = open(dir, false)? else {
        return Ok(None);
    };
    let mut stmt = db.prepare(&format!(
        "{SELECT} WHERE installation=? AND task=? AND attempt=?"
    ))?;
    let mut rows = stmt.query(params![installation, task, attempt])?;
    rows.next()?.map(decode).transpose()
}

fn lookup(db: &Connection, request: &str) -> Result<Record> {
    let mut stmt = db.prepare(&format!("{SELECT} WHERE request=?"))?;
    let mut rows = stmt.query([request])?;
    decode(rows.next()?.ok_or(Error::Conflict)?)
}

pub(super) fn get(dir: &Path, request: &str) -> Result<Record> {
    if !uuid(request) {
        return Err(Error::Invalid);
    }
    lookup(&open(dir, false)?.ok_or(Error::Conflict)?, request)
}

/// Keep one high-water mark per inspected original. The first observed
/// actual handout pins the generation and worker, even across a restart.
/// A later handout cannot inherit the right to publish from the first one.
/// The auxiliary table leaves existing version-one intake records intact.
pub(super) fn observe(
    dir: &Path,
    record: &Record,
    work: &super::wire::WorkSnapshot,
) -> Result<bool> {
    use super::wire::digest;
    let request = &record.original.plan.request_id;
    if record.status != Status::Queued
        || !work.valid()
        || work.task != *request
        || work.team != record.source.team
        || work.project != record.source.project
        || work.revision <= record.original.plan.expected_revision
    {
        return Err(Error::Invalid);
    }
    let mut db = open(dir, false)?.ok_or(Error::Storage)?;
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    if lookup(&tx, request)? != *record {
        return Err(Error::Stale);
    }
    tx.execute_batch(
        "CREATE TABLE IF NOT EXISTS work_pins (
        request TEXT PRIMARY KEY, holder TEXT NOT NULL, revision INTEGER NOT NULL,
        changed INTEGER NOT NULL CHECK(changed IN (0,1)), checksum TEXT NOT NULL
    ) STRICT;",
    )?;
    let prior = tx
        .query_row(
            "SELECT CASE WHEN length(CAST(holder AS BLOB))<=64 THEN holder END,
        revision,changed,CASE WHEN length(CAST(checksum AS BLOB))=64 THEN checksum END
        FROM work_pins WHERE request=?",
            [request],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, u8>(2)?,
                    r.get::<_, String>(3)?,
                ))
            },
        )
        .optional()?;
    let checksum = |holder: &str, rev: u64, changed: bool| {
        digest(&("handoff/1", record, holder, rev, changed)).ok_or(Error::Storage)
    };
    let current = if work.worker.is_some() {
        digest(&(work.node, work.generation, &work.worker, &work.binding)).ok_or(Error::Storage)?
    } else {
        String::new()
    };
    let mut holder = current.clone();
    let mut changed = false;
    if let Some((saved, revision, flag, sum)) = prior {
        let revision = u64::try_from(revision).map_err(|_| Error::Storage)?;
        if flag > 1 || sum != checksum(&saved, revision, flag == 1)? {
            return Err(Error::Storage);
        }
        if work.revision < revision {
            return Err(Error::Stale);
        }
        if !saved.is_empty() {
            changed = flag == 1 || saved != current;
            holder = saved;
        }
        if revision == work.revision
            && flag == u8::from(changed)
            && sum == checksum(&holder, work.revision, changed)?
        {
            return Ok(changed);
        }
    }
    let sum = checksum(&holder, work.revision, changed)?;
    if tx.execute(
        "INSERT INTO work_pins(request,holder,revision,changed,checksum) VALUES(?,?,?,?,?)
        ON CONFLICT(request) DO UPDATE SET holder=excluded.holder, revision=excluded.revision,
        changed=excluded.changed,checksum=excluded.checksum",
        params![request, holder, work.revision as i64, changed, sum],
    )? != 1
    {
        return Err(Error::Storage);
    }
    tx.commit()?;
    Ok(changed)
}

pub(super) fn reserve(dir: &Path, record: &Record) -> Result<()> {
    if record.status != Status::Unknown {
        return Err(Error::Invalid);
    }
    let payload = encode(record)?;
    let db = open(dir, true)?.ok_or(Error::Storage)?;
    // Explicit conflict targets make a lost uniqueness constraint a hard
    // prepare error, rather than silently accepting a second reservation.
    let inserted = db.execute(
        "INSERT INTO handoffs(installation,task,attempt,request,record,checksum)
        VALUES(?,?,?,?,?,?)
        ON CONFLICT(installation,task,attempt) DO NOTHING
        ON CONFLICT(request) DO NOTHING",
        params![
            record.installation,
            record.source.task,
            record.source.attempt,
            record.original.plan.request_id,
            payload,
            super::super::storage::checksum(payload.as_bytes())
        ],
    )?;
    if inserted != 1 {
        return Err(Error::Conflict);
    }
    Ok(())
}

pub(super) fn settle(dir: &Path, record: &Record, status: Status) -> Result<()> {
    if status == Status::Unknown || !record.valid() {
        return Err(Error::Invalid);
    }
    let mut db = open(dir, false)?.ok_or(Error::Storage)?;
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let request = &record.original.plan.request_id;
    let current = lookup(&tx, request)?;
    if record.status != Status::Unknown && record.status != status {
        return Err(Error::Conflict);
    }
    let mut next = record.clone();
    next.status = status;
    if current == next {
        return Ok(());
    }
    if current.status != Status::Unknown || current != *record {
        return Err(Error::Conflict);
    }
    let payload = encode(&next)?;
    if tx.execute(
        "UPDATE handoffs SET record=?,checksum=? WHERE request=?",
        params![
            payload,
            super::super::storage::checksum(payload.as_bytes()),
            request
        ],
    )? != 1
    {
        return Err(Error::Storage);
    }
    tx.commit()?;
    Ok(())
}

pub(super) fn list(dir: &Path, before: Option<u64>) -> Result<(Vec<Record>, Option<u64>)> {
    if before.is_some_and(|n| !(1..=MAX_REVISION).contains(&n)) {
        return Err(Error::Invalid);
    }
    let Some(db) = open(dir, false)? else {
        return Ok((vec![], None));
    };
    let mut stmt = db.prepare(&format!("{SELECT} WHERE seq<? ORDER BY seq DESC LIMIT ?"))?;
    let mut rows = stmt.query(params![
        before.unwrap_or(MAX_REVISION + 1) as i64,
        (PAGE_SIZE + 1) as i64
    ])?;
    let mut records = Vec::new();
    let mut cursor = None;
    while let Some(row) = rows.next()? {
        if records.len() == PAGE_SIZE {
            return Ok((records, cursor));
        }
        records.push(decode(row)?);
        let seq: i64 = row.get(0)?;
        if !(1..=MAX_REVISION as i64).contains(&seq) {
            return Err(Error::Storage);
        }
        cursor = Some(seq as u64);
    }
    Ok((records, None))
}

#[cfg(test)]
mod tests {
    use super::super::test_record;
    use super::*;
    use ::uuid::Uuid;

    fn rebind(mut row: Record) -> Record {
        row.original.plan = row
            .source
            .draft(&row.title, &Uuid::new_v4().to_string())
            .plan(3)
            .unwrap();
        row.original.intent.plan = row.original.plan.reference().unwrap();
        assert!(row.valid());
        row
    }

    fn home() -> tempfile::TempDir {
        let home = tempfile::tempdir().unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(home.path(), fs::Permissions::from_mode(0o700)).unwrap();
        }
        home
    }

    #[test]
    fn one_original_per_attempt_across_reopens_and_choice_changes() {
        let home = home();
        let dir = home.path();
        let row = test_record();
        let source = &row.source;
        let request = &row.original.plan.request_id;
        assert_eq!(list(dir, None).unwrap(), (vec![], None));
        assert_eq!(
            find(dir, &row.installation, &source.task, source.attempt).unwrap(),
            None
        );
        assert!(!dir.join(FOLDER).exists());
        reserve(dir, &row).unwrap();
        assert_eq!(get(dir, request).unwrap(), row);
        assert_eq!(
            find(dir, &row.installation, &source.task, source.attempt).unwrap(),
            Some(row.clone())
        );
        assert_eq!(reserve(dir, &row), Err(Error::Conflict));
        let mut another = row.clone();
        another.source.team = Uuid::new_v4().to_string();
        let another = rebind(another);
        assert_eq!(reserve(dir, &another), Err(Error::Conflict));
        assert_eq!(
            get(dir, &another.original.plan.request_id),
            Err(Error::Conflict)
        );
        settle(dir, &row, Status::Queued).unwrap();
        settle(dir, &row, Status::Queued).unwrap();
        assert_eq!(settle(dir, &row, Status::Created), Err(Error::Conflict));
        assert_eq!(settle(dir, &row, Status::Unknown), Err(Error::Invalid));
        assert_eq!(reserve(dir, &another), Err(Error::Conflict));
        assert_eq!(get(dir, request).unwrap().status, Status::Queued);
    }

    #[test]
    fn a_new_installation_or_attempt_needs_its_own_native_request() {
        let home = home();
        let dir = home.path();
        let mut row = test_record();
        reserve(dir, &row).unwrap();
        row.installation = Uuid::new_v4().to_string();
        assert_eq!(reserve(dir, &row), Err(Error::Conflict));
        row = rebind(row);
        reserve(dir, &row).unwrap();
        row.source.attempt += 1;
        reserve(dir, &rebind(row)).unwrap();
        assert_eq!(list(dir, None).unwrap().0.len(), 3);
    }

    #[test]
    fn failure_to_commit_a_result_preserves_the_original_as_unknown() {
        let home = home();
        let dir = home.path();
        let row = test_record();
        reserve(dir, &row).unwrap();
        let db = open(dir, false).unwrap().unwrap();
        db.execute_batch(
            "CREATE TRIGGER blocked AFTER UPDATE ON handoffs
            BEGIN SELECT RAISE(ABORT,'failed settlement'); END;",
        )
        .unwrap();
        assert_eq!(settle(dir, &row, Status::Queued), Err(Error::Storage));
        assert_eq!(get(dir, &row.original.plan.request_id).unwrap(), row);
        assert_eq!(reserve(dir, &row), Err(Error::Conflict));
        db.execute_batch("DROP TRIGGER blocked").unwrap();
        settle(dir, &row, Status::Queued).unwrap();
    }

    #[test]
    fn terminal_results_are_bound_to_the_exact_saved_original() {
        let home = home();
        let dir = home.path();
        for status in [Status::Created, Status::Refused] {
            let mut row = test_record();
            row.source.task = format!("t{}", usize::from(status == Status::Created));
            let row = rebind(row);
            reserve(dir, &row).unwrap();
            let mut other = row.clone();
            other.original.intent.facts = "f".repeat(64);
            assert!(other.valid());
            assert_eq!(settle(dir, &other, status), Err(Error::Conflict));
            settle(dir, &row, status).unwrap();
            assert_eq!(
                get(dir, &row.original.plan.request_id).unwrap().status,
                status
            );
        }
    }

    #[test]
    fn new_reservations_cannot_shift_a_page_in_progress() {
        let home = home();
        let dir = home.path();
        let add = |i| {
            let mut row = test_record();
            row.source.task = format!("item-{i}");
            reserve(dir, &rebind(row)).unwrap();
        };
        for i in 0..=PAGE_SIZE {
            add(i);
        }
        let (page, next) = list(dir, None).unwrap();
        assert_eq!(page.len(), PAGE_SIZE);
        assert_eq!(page[0].source.task, format!("item-{PAGE_SIZE}"));
        assert!(next.is_some());
        add(PAGE_SIZE + 1);
        let (end, next) = list(dir, next).unwrap();
        assert_eq!(end.len(), 1);
        assert_eq!(end[0].source.task, "item-0");
        assert_eq!(next, None);
        assert_eq!(list(dir, Some(0)), Err(Error::Invalid));
        assert_eq!(list(dir, Some(MAX_REVISION + 1)), Err(Error::Invalid));
    }

    #[test]
    fn corrupt_or_lost_entries_never_create_a_clean_slot() {
        let home = home();
        let dir = home.path();
        let mut row = test_record();
        row.original.plan.team = Uuid::new_v4().to_string();
        assert_eq!(reserve(dir, &row), Err(Error::Invalid));
        assert!(!dir.join(FOLDER).exists());
        let row = test_record();
        reserve(dir, &row).unwrap();
        let db = open(dir, false).unwrap().unwrap();
        db.execute("UPDATE handoffs SET checksum='damaged'", [])
            .unwrap();
        assert_eq!(list(dir, None), Err(Error::Storage));
        assert_eq!(settle(dir, &row, Status::Queued), Err(Error::Storage));
        assert_eq!(reserve(dir, &row), Err(Error::Conflict));
        db.execute("UPDATE handoffs SET record=hex(zeroblob(9000))", [])
            .unwrap();
        assert_eq!(get(dir, &row.original.plan.request_id), Err(Error::Storage));
        drop(db);
        fs::remove_file(dir.join(FOLDER).join(FILE)).unwrap();
        assert_eq!(list(dir, None), Err(Error::Storage));
        assert_eq!(reserve(dir, &row), Err(Error::Storage));
    }

    #[cfg(unix)]
    #[test]
    fn private_single_link_file_and_real_directory_are_required() {
        use std::os::unix::fs::{symlink, PermissionsExt};
        let home = home();
        let dir = home.path();
        let folder = dir.join(FOLDER);
        let file = folder.join(FILE);
        let row = test_record();
        reserve(dir, &row).unwrap();
        let link = dir.join("other");
        fs::hard_link(&file, &link).unwrap();
        assert_eq!(list(dir, None), Err(Error::Storage));
        fs::remove_file(&link).unwrap();
        fs::set_permissions(&file, fs::Permissions::from_mode(0o640)).unwrap();
        assert_eq!(list(dir, None), Err(Error::Storage));
        fs::set_permissions(&file, fs::Permissions::from_mode(0o600)).unwrap();
        fs::rename(&folder, &link).unwrap();
        symlink(&link, &folder).unwrap();
        assert_eq!(list(dir, None), Err(Error::Storage));
    }
}
