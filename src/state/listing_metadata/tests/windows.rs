//! Native refusal controls for the unqualified Windows advisory store.
//! Do not relax publication sharing or claim namespace durability to make a
//! Unix positive-store fixture pass here. Canonical I/O remains authoritative.
use super::*;

fn identity(path: &Path) -> crate::platform::FileIdentity {
    crate::platform::FileIdentity::of(&File::open(path).unwrap()).unwrap()
}

fn cannot_open(error: &anyhow::Error) {
    assert!(
        matches!(error.downcast_ref::<rusqlite::Error>(),
            Some(rusqlite::Error::SqliteFailure(code, _))
                if code.code == rusqlite::ErrorCode::CannotOpen),
        "expected the native SQLite reopening refusal, got {error:#}"
    );
}

#[test]
fn retained_publication_refuses_a_second_writer_until_the_original_closes() {
    let root = tempfile::tempdir().unwrap();
    let directory = Directory::open(&crate::platform::canonical(root.path()).unwrap()).unwrap();
    let original = directory.write_new_file("index.sqlite3", b"").unwrap();
    let path = directory.path.join("index.sqlite3");
    let before = identity(&path);
    let error = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(&path)
        .err()
        .expect("the original denies a second writer");
    assert_eq!(error.raw_os_error(), Some(32), "{error}");
    let flags = OpenFlags::SQLITE_OPEN_READ_WRITE
        | OpenFlags::SQLITE_OPEN_NO_MUTEX
        | OpenFlags::SQLITE_OPEN_NOFOLLOW;
    let error = Connection::open_with_flags(&path, flags)
        .err()
        .expect("SQLite cannot bypass the original share barrier");
    cannot_open(&error.into());
    assert_eq!(identity(&path), before);
    assert!(fs::read(&path).unwrap().is_empty());
    drop(original);
    let reopened = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(&path)
        .expect("closing the original releases its sharing restriction");
    let reopened_identity = crate::platform::FileIdentity::of(&reopened).unwrap();
    assert_eq!(
        (reopened_identity.device, reopened_identity.inode),
        (before.device, before.inode)
    );
}

#[test]
fn a_fresh_store_refusal_cannot_certify_or_rewrite_canonical_state() {
    let root = fixture();
    let path = path(root.path());
    let bytes = record().to_string();
    storage::atomic(&path, &bytes).unwrap();
    let before = identity(&path);
    let error = Store::open(root.path())
        .err()
        .expect("fresh SQLite reopening is unavailable with the held original");
    cannot_open(&error);
    let index = root.path().join("listing-metadata/index.sqlite3");
    let index_before = identity(&index);
    assert!(fs::read(&index).unwrap().is_empty());
    assert!(Store::read(root.path()).is_err());
    assert!(Store::open(root.path()).is_err());
    assert_eq!(identity(&index), index_before);
    assert!(fs::read(&index).unwrap().is_empty());
    assert_eq!(identity(&path), before);
    assert_eq!(fs::read(&path).unwrap(), bytes.as_bytes());
    let status = control::status_at(root.path());
    assert_eq!(status["enabled"], true);
    assert_eq!(status["qualified"], false);
    assert_eq!(status["state"], "unsupported");
}

#[test]
fn invalid_opt_in_or_the_kill_switch_preserves_an_existing_cache_unchanged() {
    for mode in ["absent", "invalid", "disabled", "directory"] {
        let root = fixture();
        let cache = root.path().join("listing-metadata");
        let directory = Directory::open(&crate::platform::canonical(&cache).unwrap()).unwrap();
        directory
            .write_new("index.sqlite3", b"unavailable original cache")
            .unwrap();
        let index = cache.join("index.sqlite3");
        let before = identity(&index);
        let marker = cache.join("enabled");
        match mode {
            "absent" => fs::remove_file(&marker).unwrap(),
            "invalid" => fs::write(&marker, b"0\n").unwrap(),
            "disabled" => fs::write(cache.join("disabled"), b"").unwrap(),
            _ => {
                fs::remove_file(&marker).unwrap();
                fs::create_dir(&marker).unwrap();
            }
        }
        assert!(!enabled(root.path()), "{mode}");
        let path = path(root.path());
        let value = record();
        let mut calls = 0;
        write_at(root.path(), &path, &value, |publication| {
            calls += 1;
            assert!(publication.is_none());
            storage::atomic_observed(&path, &value.to_string(), publication)
        })
        .unwrap();
        assert_eq!(fs::read(&path).unwrap(), value.to_string().as_bytes());
        remove_at(root.path(), &path, || {
            calls += 1;
            fs::remove_file(&path).map_err(|e| e.to_string())
        })
        .unwrap();
        assert_eq!(calls, 2, "{mode}: each original runs exactly once");
        assert!(!path.exists());
        let step = background_at(root.path(), &mut None).unwrap();
        assert_eq!((step.entries, step.rows, step.bytes), (0, 0, 0));
        assert!(!step.complete);
        assert_eq!(identity(&index), before);
        assert_eq!(fs::read(&index).unwrap(), b"unavailable original cache");
        assert!(!cache.join("coverage-lost.json").exists());
        assert!(!cache.join("writer.lock").exists());
    }
}

#[test]
fn advisory_refusal_preserves_each_original_write_outcome_without_replay() {
    for outcome in ["success", "refused", "unknown"] {
        let root = fixture();
        let index = root.path().join("listing-metadata/index.sqlite3");
        assert!(!index.exists());
        let path = path(root.path());
        let original = record();
        let original_bytes = original.to_string();
        storage::atomic(&path, &original_bytes).unwrap();
        let before = identity(&path);
        let draft = root.path().join("draft.json");
        storage::atomic(&draft, "editable synthetic draft").unwrap();
        let draft_before = identity(&draft);
        let mut next = original;
        next["last_message"] = json!("New canonical reply");
        let mut calls = 0;
        let result = write_at(root.path(), &path, &next, |publication| {
            calls += 1;
            assert!(publication.is_none(), "no advisory witness was admitted");
            if outcome == "refused" {
                return Err("original write refused".into());
            }
            storage::atomic_observed(&path, &next.to_string(), publication)?;
            if outcome == "unknown" {
                Err("original write outcome unknown".into())
            } else {
                Ok("original write receipt")
            }
        });
        assert_eq!(
            result,
            match outcome {
                "refused" => Err("original write refused".into()),
                "unknown" => Err("original write outcome unknown".into()),
                _ => Ok("original write receipt"),
            }
        );
        assert_eq!(calls, 1, "{outcome}: never retry the canonical callback");
        assert!(
            index.is_file(),
            "{outcome}: advisory open must be attempted"
        );
        assert!(fs::read(&index).unwrap().is_empty());
        let expected = if outcome == "refused" {
            assert_eq!(identity(&path), before);
            original_bytes
        } else {
            next.to_string()
        };
        assert_eq!(fs::read(&path).unwrap(), expected.as_bytes());
        assert_eq!(identity(&draft), draft_before);
        assert_eq!(fs::read(&draft).unwrap(), b"editable synthetic draft");
        assert!(Store::read(root.path()).is_err());
        assert_eq!(control::status_at(root.path())["state"], "unsupported");
    }
}

#[test]
fn advisory_refusal_preserves_each_original_removal_outcome_without_replay() {
    for outcome in ["success", "refused", "unknown"] {
        let root = fixture();
        let index = root.path().join("listing-metadata/index.sqlite3");
        assert!(!index.exists());
        let path = path(root.path());
        let bytes = record().to_string();
        storage::atomic(&path, &bytes).unwrap();
        let before = identity(&path);
        let mut calls = 0;
        let result = remove_at(root.path(), &path, || {
            calls += 1;
            if outcome == "refused" {
                return Err("original removal refused".into());
            }
            fs::remove_file(&path).map_err(|e| e.to_string())?;
            if outcome == "unknown" {
                Err("original removal outcome unknown".into())
            } else {
                Ok("original removal receipt")
            }
        });
        assert_eq!(
            result,
            match outcome {
                "refused" => Err("original removal refused".into()),
                "unknown" => Err("original removal outcome unknown".into()),
                _ => Ok("original removal receipt"),
            }
        );
        assert_eq!(calls, 1, "{outcome}: never retry the canonical callback");
        assert!(
            index.is_file(),
            "{outcome}: advisory open must be attempted"
        );
        assert!(fs::read(&index).unwrap().is_empty());
        if outcome == "refused" {
            assert_eq!(identity(&path), before);
            assert_eq!(fs::read(&path).unwrap(), bytes.as_bytes());
        } else {
            assert!(!path.exists());
        }
        assert!(Store::read(root.path()).is_err());
        assert_eq!(control::status_at(root.path())["state"], "unsupported");
    }
}

#[test]
fn manual_opt_in_cannot_qualify_a_native_feed_or_namespace_durability() {
    let root = tempfile::tempdir().unwrap();
    control::automatic(root.path());
    assert!(!root.path().join("listing-metadata").exists());
    enable(root.path());
    assert!(enabled(root.path()));
    assert!(!changes::qualified());
    assert!(changes::Changes::new(root.path()).unwrap().is_none());
    assert_eq!(control::status_at(root.path())["state"], "unsupported");
    let directory = Directory::open(&crate::platform::canonical(root.path()).unwrap()).unwrap();
    assert_eq!(
        directory.sync().unwrap_err(),
        "Native namespace durability is unverified on this computer"
    );
    assert!(!root.path().join("listing-metadata/index.sqlite3").exists());
}
