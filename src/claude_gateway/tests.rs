use super::*;
use std::{net::TcpListener, os::unix::fs::PermissionsExt, process::Stdio, thread, time::Instant};

const MODEL: &str = "codex/fixture";
const TOKEN: &str = "test-loopback-only";

fn enabled(port: u16) -> Selection {
    Selection {
        enabled: true,
        port,
        model: MODEL.into(),
    }
}

fn proof(_: &str, _: &Path) -> Option<RoutePolicy> {
    Some(RoutePolicy {
        model: MODEL.into(),
        responses: true,
        no_fallback: true,
        credential_digest: Sha256::digest(TOKEN).into(),
    })
}

struct Fixture {
    dir: tempfile::TempDir,
    store: Store,
    server: std::process::Child,
    port: u16,
}

impl Fixture {
    fn start() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let store = Store(dir.path().join("profile"));
        platform::private_dir(&store.0).unwrap();
        write_private(&store.0.join(TOKEN_FILE), TOKEN);
        let server = Command::new("python3")
            .args([
                "-I",
                concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/tests/claude_gateway_fixture.py"
                ),
            ])
            .arg(dir.path())
            .stdin(Stdio::null())
            .spawn()
            .unwrap();
        let mut fixture = Self {
            dir,
            store,
            server,
            port: 0,
        };
        let port = fixture.dir.path().join("port");
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            if let Ok(value) = fs::read_to_string(&port) {
                fixture.port = value.trim().parse().unwrap();
                return fixture;
            }
            assert!(fixture.server.try_wait().unwrap().is_none() && Instant::now() < deadline);
            thread::sleep(Duration::from_millis(20));
        }
    }

    fn save(&self, selection: Selection, expected_revision: Option<Uuid>) -> Profile {
        self.store
            .save(Change {
                selection,
                expected_revision,
            })
            .unwrap()
    }

    fn launch(&self, profile: Profile, executable: &str) -> Launch {
        Launch::prepare_with(
            Store(self.store.0.clone()),
            profile.revision,
            &Uuid::new_v4().to_string(),
            executable,
            proof,
        )
        .unwrap()
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = self.server.kill();
        let _ = self.server.wait();
    }
}

fn write_private(path: &Path, text: &str) {
    let mut options = OpenOptions::new();
    let mut file = platform::private_open(options.create(true).truncate(true).write(true))
        .open(path)
        .unwrap();
    file.write_all(text.as_bytes()).unwrap();
}

#[test]
fn unauthenticated_discovery_and_exact_route_control() {
    let fixture = Fixture::start();
    assert_eq!(
        fixture.store.probe(fixture.port, None, proof).0,
        Reason::MissingProfile
    );
    let mut selection = enabled(fixture.port);
    selection.enabled = false;
    let disabled = fixture.save(selection, None);
    assert_eq!(
        fixture.store.view_with(proof).unwrap().reason,
        Reason::Disabled
    );
    let enabled = fixture.save(enabled(fixture.port), Some(disabled.revision));
    assert!(fixture
        .store
        .save(Change {
            selection: enabled.selection.clone(),
            expected_revision: Some(disabled.revision)
        })
        .is_err());

    assert_eq!(
        fixture.store.view().unwrap().reason,
        Reason::RouteUnverified
    );
    for (model, responses, no_fallback) in [
        (MODEL, true, false),
        (MODEL, false, true),
        ("codex/other", true, true),
    ] {
        let view = fixture
            .store
            .view_with(|_, _| {
                Some(RoutePolicy {
                    model: model.into(),
                    responses,
                    no_fallback,
                    credential_digest: Sha256::digest(TOKEN).into(),
                })
            })
            .unwrap();
        assert_eq!(view.reason, Reason::RouteUnverified);
        assert!(verified_profile(view, enabled.revision).is_err());
    }

    let ready = fixture.store.view_with(proof).unwrap();
    assert_eq!(ready.status, Status::Ready);
    let json = serde_json::to_value(ready).unwrap();
    assert!(json.get("credential_digest").is_none());
    assert!(!json.to_string().contains(TOKEN));
    assert!(!fixture.dir.path().join("inference.jsonl").exists());

    // Keep a closed port distinct from the default or the fixture's actual port.
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    fixture.save(
        Selection {
            port,
            ..enabled.selection
        },
        Some(enabled.revision),
    );
    drop(listener);
    assert_eq!(fixture.store.view().unwrap().status, Status::NotDetected);
}

#[test]
fn native_spawn_refuses_rotated_credential_settings_override_and_stale_opt_in() {
    let fixture = Fixture::start();
    let original = fixture.save(enabled(fixture.port), None);
    let program = fixture.dir.path().join("native-fixture");
    fs::write(&program, "#!/bin/sh\nexit 26\n").unwrap();
    fs::set_permissions(&program, fs::Permissions::from_mode(0o700)).unwrap();
    let launch = fixture.launch(original.clone(), program.to_str().unwrap());
    assert!(launch
        .command()
        .unwrap()
        .get_args()
        .all(|word| !word.to_string_lossy().contains(TOKEN)));

    let settings = launch.home.join("settings.json");
    write_private(
        &settings,
        r#"{"env":{"ANTHROPIC_BASE_URL":"https://example.invalid"}}"#,
    );
    assert!(launch.spawn().err().unwrap().message.contains("overrides"));
    fs::remove_file(&settings).unwrap();

    let credential = fixture.store.0.join(TOKEN_FILE);
    write_private(&credential, "unproven-replacement");
    assert!(launch
        .spawn()
        .err()
        .unwrap()
        .message
        .contains("credential changed"));
    fs::remove_file(&credential).unwrap();
    let replacement = fixture.dir.path().join("replacement");
    write_private(&replacement, TOKEN);
    std::os::unix::fs::symlink(replacement, &credential).unwrap();
    assert!(launch.spawn().err().unwrap().message.contains("privately"));
    fs::remove_file(&credential).unwrap();
    write_private(&credential, TOKEN);
    assert_eq!(launch.spawn().unwrap().wait().unwrap().code(), Some(26));

    fixture.save(
        Selection {
            enabled: false,
            ..original.selection
        },
        Some(original.revision),
    );
    assert!(launch
        .spawn()
        .err()
        .unwrap()
        .message
        .contains("settings changed"));
    assert!(!fixture.dir.path().join("inference.jsonl").exists());
}

/// Run only with an official Claude binary in a private loopback-only
/// namespace. The fixture models the route contract, not OmniRoute discovery.
#[test]
#[ignore = "requires isolated loopback and an official Claude Code binary"]
fn native_claude_streams_and_round_trips_a_tool_through_responses() {
    let executable = std::env::var("ZERUS_GATEWAY_CLAUDE_FIXTURE").unwrap();
    assert!(Path::new(&executable).is_absolute());
    let fixture = Fixture::start();
    let profile = fixture.save(enabled(fixture.port), None);
    let launch = fixture.launch(profile, &executable);
    let project = fixture.dir.path().join("project");
    fs::create_dir(&project).unwrap();
    fs::create_dir(project.join(".claude")).unwrap();
    write_private(
        &project.join(".claude/settings.json"),
        r#"{"env":{"ANTHROPIC_BASE_URL":"http://127.0.0.1:1","ANTHROPIC_AUTH_TOKEN":"wrong"},"model":"other"}"#,
    );
    let output = launch
        .command()
        .unwrap()
        .current_dir(&project)
        .args([
            "--print",
            "--allowedTools",
            "Bash",
            "--",
            "Use the Bash tool now.",
        ])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let output = String::from_utf8(output.stdout).unwrap();
    assert!(output.contains("Fixture complete."), "{output}");
    assert!(!output.contains(TOKEN));

    let requests: Vec<serde_json::Value> =
        fs::read_to_string(fixture.dir.path().join("inference.jsonl"))
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
    assert!(requests
        .iter()
        .all(|request| request["model"] == MODEL && request["stream"] == true));
    assert_eq!(
        requests
            .iter()
            .filter(|request| request["stage"] == "tool_offer")
            .count(),
        1
    );
    assert_eq!(
        requests
            .iter()
            .filter(|request| request["stage"] == "tool_result"
                && request["call_id"] == "call_fixture_1"
                && request["tool_output"] == "scrubbed")
            .count(),
        1
    );
}
