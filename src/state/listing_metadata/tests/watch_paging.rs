use super::*;
use std::collections::{BTreeMap, BTreeSet};
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver};

const ROWS: usize = 530;

#[test]
#[ignore = "private Watch subprocess"]
fn stream_fixture() {
    assert!(std::env::var_os("ZERUS_WATCH_PAGING_FIXTURE").is_some());
    let config = crate::config::Config::load().unwrap();
    assert_eq!(
        crate::watch::run(&config, &["--json".into()], false).unwrap(),
        0
    );
}

#[test]
#[ignore = "private listing-index subprocess"]
fn disable_index_fixture() {
    assert!(std::env::var_os("ZERUS_WATCH_PAGING_FIXTURE").is_some());
    let status = control::dispatch(&["disable".into(), "--json".into()]).unwrap();
    assert_eq!(status["state"], "disabled");
}

struct Fixture {
    root: tempfile::TempDir,
    state: PathBuf,
    names: BTreeSet<String>,
    work: Option<repair::Background>,
}

impl Fixture {
    fn new(count: usize) -> Self {
        let root = tempfile::tempdir().unwrap();
        let state = root.path().join("state");
        for name in ["state", "config", "tmux"] {
            fs::create_dir(root.path().join(name)).unwrap();
        }
        fs::create_dir(state.join("telemetry")).unwrap();
        storage::atomic(&state.join(".lock"), "").unwrap();
        enable(&state);
        let mut fixture = Self {
            root,
            state,
            names: BTreeSet::new(),
            work: None,
        };
        for number in 0..count {
            fixture.add(number);
        }
        fixture
    }

    fn binding(&self, name: &str) -> PathBuf {
        self.state
            .join(format!("{}.json", storage::label_key(name)))
    }

    fn add(&mut self, number: usize) -> String {
        let name = format!("codex/example/row-{number:04}");
        let value = json!({"version":1,"name":name,"agent":"codex",
            "session_id":uuid::Uuid::new_v4(),"run_id":uuid::Uuid::new_v4(),
            "conversation_id":uuid::Uuid::new_v4(),"phase":"interrupted","activity":"idle"});
        storage::atomic(&self.binding(&name), &value.to_string()).unwrap();
        assert!(self.names.insert(name.clone()));
        name
    }

    fn remove_first_source(&mut self) -> String {
        let name = self
            .names
            .iter()
            .min_by_key(|name| self.binding(name))
            .unwrap()
            .clone();
        fs::remove_file(self.binding(&name)).unwrap();
        assert!(self.names.remove(&name));
        name
    }

    fn index_path(&self) -> PathBuf {
        self.state.join("listing-metadata/certified/index.sqlite3")
    }

    fn reader(&self) -> Store {
        Store::read_listing(&self.state, store::Index::Certified).unwrap()
    }

    fn publish(&mut self, after: i64) -> (i64, i64) {
        drop(Store::open(&self.state).unwrap());
        for _ in 0..2048 {
            let step = repair::background_for(&self.state, store::Index::Certified, &mut self.work)
                .unwrap();
            if step.complete {
                let store = self.reader();
                let cut = store.active_cut().unwrap().unwrap();
                if cut.generation > after {
                    assert!(store.covers(&cut));
                    let revision = store
                        .db
                        .query_row("SELECT revision FROM meta WHERE id=1", [], |r| r.get(0))
                        .unwrap();
                    return (cut.generation, revision);
                }
            }
        }
        panic!("worker did not certify a generation after {after}");
    }

    fn write_gate(&self, name: &str, value: &str) {
        storage::atomic(&self.root.path().join(name), value).unwrap();
    }

    fn held(&self, point: &str, stream: &mut Stream) -> String {
        let gate = self.root.path().join(format!("{point}-entered"));
        let until = Instant::now() + Duration::from_secs(20);
        loop {
            if let Ok(value) = fs::read_to_string(&gate) {
                return value;
            }
            assert!(Instant::now() < until, "stream never reached {point}");
            assert!(
                stream.child.try_wait().unwrap().is_none(),
                "stream exited before {point}"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn command(&self, fixture: &str) -> Command {
        let mut command = Command::new(std::env::current_exe().unwrap());
        for (key, _) in std::env::vars_os() {
            if key.to_string_lossy().starts_with("HGS_") {
                command.env_remove(key);
            }
        }
        command
            .arg("--exact")
            .arg(format!(
                "state::listing_metadata::tests::watch_paging::{fixture}"
            ))
            .args(["--ignored", "--quiet", "--nocapture"])
            .env_remove("TMUX")
            .env_remove("TMUX_PANE")
            .env("HOME", self.root.path())
            .env("XDG_CONFIG_HOME", self.root.path().join("config"))
            .env("XDG_STATE_HOME", &self.state)
            .env("XDG_DATA_HOME", self.root.path().join("data"))
            .env("HGS_SELF", "example")
            .env("HGS_PEERS", "")
            .env("HGS_STATE_DIR", &self.state)
            .env("HGS_CONFIG_DIR", self.root.path().join("config"))
            .env("TMUX_TMPDIR", self.root.path().join("tmux"))
            .env("ZERUS_WATCH_PAGING_FIXTURE", self.root.path());
        command
    }

    fn stream(&self, point: &str) -> Stream {
        let mut child = self
            .command("stream_fixture")
            .env("ZERUS_WATCH_PAGING_PAUSE", point)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let (send, frames) = mpsc::sync_channel(64);
        let output = child.stdout.take().unwrap();
        std::thread::spawn(move || {
            for line in BufReader::new(output)
                .lines()
                .map_while(std::result::Result::ok)
            {
                // libtest writes its own lines around the real Watch stream.
                if let Ok(frame) = serde_json::from_str::<Value>(&line) {
                    if send.send(frame).is_err() {
                        break;
                    }
                }
            }
        });
        let mut stream = Stream {
            child,
            frames,
            deadline: Instant::now() + Duration::from_secs(45),
        };
        assert_eq!(stream.frame()["t"], "hello");
        stream
    }
}

struct Stream {
    child: Child,
    frames: Receiver<Value>,
    deadline: Instant,
}

impl Drop for Stream {
    fn drop(&mut self) {
        drop(self.child.stdin.take());
        let until = Instant::now() + Duration::from_secs(2);
        while self.child.try_wait().unwrap().is_none() {
            if Instant::now() >= until {
                let _ = self.child.kill();
                let _ = self.child.wait();
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

impl Stream {
    fn frame(&mut self) -> Value {
        self.frames
            .recv_timeout(self.deadline.saturating_duration_since(Instant::now()))
            .expect("Watch frame timed out")
    }

    fn ping(&mut self) {
        writeln!(
            self.child.stdin.as_mut().unwrap(),
            "{}",
            json!({"op":"ping","id":"gate"})
        )
        .unwrap();
    }

    fn quiescent_through_pong(&mut self) {
        loop {
            let frame = self.frame();
            if frame["t"] == "pong" {
                assert_eq!(frame["id"], "gate");
                return;
            }
            assert_eq!(
                frame["t"], "heartbeat",
                "published at an unverified cut: {frame}"
            );
        }
    }

    fn snapshot(&mut self, expected: &BTreeSet<String>) -> (i64, BTreeMap<String, String>) {
        let mut keys = BTreeMap::new();
        let mut page = 0;
        loop {
            let frame = self.frame();
            if frame["t"] == "heartbeat" {
                continue;
            }
            assert_eq!(
                (&frame["t"], &frame["topic"]),
                (&json!("snapshot"), &json!("catalog")),
                "{frame}"
            );
            assert_eq!(frame["cursor"], 1);
            assert_eq!(frame["page"], page);
            page += 1;
            for item in frame["items"].as_array().unwrap() {
                let name = string(&item["row"], "name").to_owned();
                let key = string(item, "key").to_owned();
                assert!(keys.insert(name, key).is_none());
            }
            if frame["last"] == true {
                assert!(keys.keys().eq(expected), "incorrect Watch roster: {keys:?}");
                let meta = self.frame();
                assert_eq!(
                    (&meta["t"], &meta["topic"]),
                    (&json!("snapshot"), &json!("catalog.meta"))
                );
                assert_eq!(meta["cursor"], frame["cursor"]);
                return (frame["cursor"].as_i64().unwrap(), keys);
            }
        }
    }

    fn listing_failure(&mut self, message: &str) {
        loop {
            let frame = self.frame();
            if frame["t"] == "heartbeat" {
                continue;
            }
            assert_eq!(
                frame["t"], "error",
                "published with an invalid store: {frame}"
            );
            assert_eq!(frame["topic"], "catalog");
            assert_eq!(frame["code"], "listing_failed");
            assert!(string(&frame, "message").contains(message), "{frame}");
            return;
        }
    }

    fn replacement_delta(&mut self, previous: i64, added: &str, removed: &str) {
        loop {
            let frame = self.frame();
            if frame["t"] == "heartbeat" {
                continue;
            }
            assert_eq!(frame["t"], "delta", "{frame}");
            assert_eq!(frame["topic"], "catalog");
            assert_eq!(frame["cursor"], previous + 1);
            let upsert = frame["upsert"].as_array().unwrap();
            assert_eq!(upsert.len(), 1, "{frame}");
            assert_eq!(upsert[0]["row"]["name"], added);
            let remove = frame["remove"].as_array().unwrap();
            assert_eq!(remove.len(), 1, "{frame}");
            assert_eq!(remove[0]["key"], removed);
            return;
        }
    }
}

fn damage_database(fixture: &Fixture) {
    let index = fixture.index_path();
    fs::write(&index, vec![b'x'; 4096]).unwrap();
}

#[test]
fn retired_and_retained_continuations_restart_with_a_certified_replacement() {
    for retire in [false, true] {
        let mut fixture = Fixture::new(ROWS);
        let (first, _) = fixture.publish(0);
        fixture.write_gate("armed", "");
        let mut stream = fixture.stream("continuation");
        fixture.held("continuation", &mut stream);
        fixture.remove_first_source();
        fixture.add(ROWS);
        let (second, _) = fixture.publish(first);
        if retire {
            fixture.add(ROWS + 1);
            let (third, _) = fixture.publish(second);
            // Collection runs at the start of a worker batch and retains
            // the active generation and its immediate predecessor.
            fixture.add(ROWS + 2);
            fixture.publish(third);
        }
        let was_retained = fixture
            .reader()
            .db
            .query_row(
                "SELECT EXISTS (SELECT 1 FROM generations WHERE generation=?1 AND complete=1)",
                [first],
                |row| row.get::<_, bool>(0),
            )
            .unwrap();
        assert_eq!(was_retained, !retire);
        stream.ping();
        fixture.write_gate("continuation-release", "");
        stream.quiescent_through_pong();
        stream.snapshot(&fixture.names);
    }
}

#[test]
fn supersession_waits_for_coverage_of_the_intact_new_generation() {
    let mut fixture = Fixture::new(ROWS);
    let (first, _) = fixture.publish(0);
    let certificate = fixture.state.join("listing-coverage-v1/certified-cut.json");
    let old = fs::read_to_string(&certificate).unwrap();
    fixture.write_gate("armed", "");
    let mut stream = fixture.stream("continuation");
    fixture.held("continuation", &mut stream);
    fixture.remove_first_source();
    fixture.add(ROWS);
    fixture.publish(first);
    let certified = fs::read_to_string(&certificate).unwrap();
    storage::atomic(&certificate, &old).unwrap();
    stream.ping();
    fixture.write_gate("continuation-release", "");
    stream.quiescent_through_pong();
    storage::atomic(&certificate, &certified).unwrap();
    stream.snapshot(&fixture.names);
}

#[test]
fn missing_active_generation_and_database_damage_are_hard_at_continuation() {
    for damage in [false, true] {
        let mut fixture = Fixture::new(ROWS);
        let (first, _) = fixture.publish(0);
        fixture.write_gate("armed", "");
        let mut stream = fixture.stream("continuation");
        fixture.held("continuation", &mut stream);
        let diagnostic = if damage {
            damage_database(&fixture);
            "cannot be read"
        } else {
            let db = Connection::open(fixture.index_path()).unwrap();
            db.execute("DELETE FROM generations WHERE generation=?1", [first])
                .unwrap();
            "advertised Watch listing generation is missing"
        };
        fixture.write_gate("continuation-release", "");
        stream.listing_failure(diagnostic);
    }
}

#[test]
fn cold_missing_empty_busy_and_locked_observations_keep_one_stream() {
    for cold in ["missing", "empty", "busy", "locked"] {
        let mut fixture = Fixture::new(2);
        let point = match cold {
            "missing" => "",
            "empty" => {
                let dir = fixture.index_path().parent().unwrap().to_owned();
                fs::create_dir(dir).unwrap();
                storage::atomic(&fixture.index_path(), "").unwrap();
                ""
            }
            _ => {
                fixture.publish(0);
                fixture.write_gate("armed", "");
                "initial"
            }
        };
        let mut stream = fixture.stream(point);
        if !point.is_empty() {
            fixture.held(point, &mut stream);
        }
        stream.ping();
        if !point.is_empty() {
            fixture.write_gate("initial-release", cold);
        }
        stream.quiescent_through_pong();
        if point.is_empty() {
            fixture.publish(0);
        }
        stream.snapshot(&fixture.names);
    }
}

#[test]
fn disabled_index_during_continuation_switches_to_legacy_on_the_same_stream() {
    for point in ["continuation", "canonical-writer"] {
        let mut fixture = Fixture::new(ROWS);
        fixture.publish(0);
        fixture.write_gate("armed", "");
        let mut stream = fixture.stream(point);
        fixture.held(point, &mut stream);
        fixture.remove_first_source();
        fixture.add(ROWS);

        let writer = fs::File::open(fixture.state.join(".lock")).unwrap();
        fs2::FileExt::lock_exclusive(&writer).unwrap();
        let disable = fixture.command("disable_index_fixture").output().unwrap();
        assert!(
            disable.status.success(),
            "{}",
            String::from_utf8_lossy(&disable.stderr)
        );
        stream.ping();
        fixture.write_gate(&format!("{point}-release"), "");
        stream.quiescent_through_pong();
        drop(writer);
        stream.snapshot(&fixture.names);
    }
}

#[test]
fn an_enabled_index_still_reports_a_held_canonical_writer() {
    let mut fixture = Fixture::new(ROWS);
    fixture.publish(0);
    fixture.write_gate("armed", "");
    let mut stream = fixture.stream("continuation");
    fixture.held("continuation", &mut stream);
    let writer = fs::File::open(fixture.state.join(".lock")).unwrap();
    fs2::FileExt::lock_exclusive(&writer).unwrap();
    fixture.write_gate("continuation-release", "");
    stream.listing_failure("waiting for the canonical writer");
}

#[test]
fn final_reopen_preserves_the_published_catalog_on_contention_or_hard_error() {
    for fault in ["busy", "locked", "damage", "replacement", "epoch"] {
        let mut fixture = Fixture::new(2);
        let (first, revision) = fixture.publish(0);
        let mut stream = fixture.stream("final");
        let (previous, keys) = stream.snapshot(&fixture.names);
        fixture.write_gate("armed", &(revision + 1).to_string());
        let removed = fixture.remove_first_source();
        let added = fixture.add(2);
        let (_, staged) = fixture.publish(first);
        assert_eq!(fixture.held("final", &mut stream), staged.to_string());
        let diagnostic = match fault {
            "damage" => {
                damage_database(&fixture);
                "cannot be read"
            }
            "replacement" => {
                let backup = fixture.root.path().join("original.sqlite3");
                fs::rename(fixture.index_path(), &backup).unwrap();
                fs::copy(backup, fixture.index_path()).unwrap();
                "store was replaced"
            }
            "epoch" => {
                let db = Connection::open(fixture.index_path()).unwrap();
                db.execute(
                    "UPDATE meta SET epoch=?1",
                    [uuid::Uuid::new_v4().to_string()],
                )
                .unwrap();
                "store epoch changed"
            }
            _ => "",
        };
        stream.ping();
        fixture.write_gate(
            "final-release",
            if diagnostic.is_empty() { fault } else { "" },
        );
        if diagnostic.is_empty() {
            stream.quiescent_through_pong();
            stream.replacement_delta(previous, &added, &keys[&removed]);
        } else {
            stream.listing_failure(diagnostic);
            stream.quiescent_through_pong();
        }
    }
}
