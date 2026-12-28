use super::*;
use crate::state::storage::hook_sync::{local_apfs, BEFORE_FLUSH};

fn writer(home: &Path, mode: &str) -> std::process::Command {
    let mut child = std::process::Command::new(std::env::current_exe().unwrap());
    for (key, _) in std::env::vars_os() {
        if key.to_string_lossy().starts_with("HGS_") {
            child.env_remove(key);
        }
    }
    child
        .args([
            "--exact",
            "state::listing_metadata::tests::writers::hook_sync::isolated_hook_writer",
            "--ignored",
            "--test-threads=1",
        ])
        .env("HOME", home)
        .env("HGS_STATE_DIR", home.join("state"))
        .env("HGS_CONFIG_DIR", home.join("config"))
        .env("TMUX_TMPDIR", home.join("tmux"))
        .env("ZERUS_TEST_HOOK_SYNC", mode);
    child
}

#[test]
fn competing_hooks_keep_every_update_to_the_same_binding() {
    let home = tempfile::tempdir().unwrap();
    let root = home.path().join("state");
    assert!(writer(home.path(), "success")
        .output()
        .unwrap()
        .status
        .success());
    let children: Vec<_> = (0..4)
        .map(|_| {
            writer(home.path(), "append")
                .stdout(std::process::Stdio::null())
                .spawn()
                .unwrap()
        })
        .collect();
    let results: Vec<_> = children
        .into_iter()
        .map(|mut c| c.wait().unwrap())
        .collect();
    assert!(
        results.iter().all(std::process::ExitStatus::success),
        "{results:?}"
    );
    let row: Value = serde_json::from_slice(&fs::read(path(&root)).unwrap()).unwrap();
    assert_eq!(row["prompt"], "after++++++++++++");
    assert_eq!(cached(&root)["record"]["prompt"], row["prompt"]);
}

#[test]
fn interrupted_hook_writes_recover_from_the_canonical_file_without_replay() {
    for mode in [
        "file",
        "directory",
        "exit-file",
        "exit-directory",
        "success",
    ] {
        let home = tempfile::tempdir().unwrap();
        if !local_apfs(&File::open(home.path()).unwrap()) {
            return;
        }
        let root = home.path().join("state");
        let output = writer(home.path(), mode).output().unwrap();
        let exit = if mode.starts_with("exit-") { 73 } else { 0 };
        assert_eq!(
            output.status.code(),
            Some(exit),
            "{mode}: {}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );

        let source = path(&root);
        let bytes = fs::read(&source).unwrap();
        let actual: Value = serde_json::from_slice(&bytes).unwrap();
        let expected = if mode.ends_with("file") {
            "before"
        } else {
            "after"
        };
        assert_eq!(actual["prompt"], expected, "{mode}");
        let pending = || {
            Store::read(&root)
                .unwrap()
                .db
                .query_row("SELECT count(*) FROM intents", [], |row| {
                    row.get::<_, i64>(0)
                })
                .unwrap()
        };
        assert_eq!(pending(), i64::from(mode != "success"), "{mode}");
        if mode != "success" {
            assert_eq!(cached(&root)["record"]["prompt"], "before", "{mode}");
        }
        let mut work = None;
        for _ in 0..128 {
            if pending() == 0 {
                break;
            }
            repair::settle_abandoned(&root, &mut work).unwrap();
        }
        assert_eq!(pending(), 0, "{mode}");
        assert_eq!(fs::read(&source).unwrap(), bytes, "{mode}");
        assert_eq!(cached(&root)["record"]["prompt"], expected, "{mode}");
    }
}

#[test]
#[ignore = "isolated hook publication and process exit fixture"]
fn isolated_hook_writer() {
    let Ok(mode) = std::env::var("ZERUS_TEST_HOOK_SYNC") else {
        return;
    };
    let root = root();
    assert_eq!(
        root,
        Path::new(&std::env::var_os("HOME").unwrap()).join("state")
    );
    if mode == "append" {
        for _ in 0..3 {
            let _guard = storage::lock(None).unwrap();
            let mut value = storage::read_label("codex/example/one").unwrap();
            value["prompt"] = json!(format!("{}+", string(&value, "prompt")));
            storage::write_hook(&mut value, true, None).unwrap();
        }
        return;
    }
    private_dir(&root).unwrap();
    enable(&root);
    let _guard = storage::lock(None).unwrap();
    let mut value = record();
    value["shell_jobs"] = json!({});
    value["prompt"] = json!("before");
    storage::write(&mut value).unwrap();
    value["prompt"] = json!("after");
    BEFORE_FLUSH.set(Some(|command| {
        let mode = std::env::var("ZERUS_TEST_HOOK_SYNC").unwrap();
        let before_rename = command == libc::F_BARRIERFSYNC;
        if mode == "success" || before_rename != mode.ends_with("file") {
            return Ok(());
        }
        if mode.starts_with("exit-") {
            std::process::exit(73);
        }
        Err(std::io::Error::from_raw_os_error(libc::EIO))
    }));
    let result = storage::write_hook(&mut value, true, None);
    assert_eq!(result.is_ok(), mode == "success", "{mode}: {result:?}");
}
