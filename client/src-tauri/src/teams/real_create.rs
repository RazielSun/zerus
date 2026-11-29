//! Exercise the source-built CLI with a claimed session and a local person
//! terminal. The renderer's confirmation is not proof of the caller.
use serde_json::json;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use zerus_client_core::teams::action::{run_action, TeamCall, TeamOutcome};

const MACHINE: &str = "00000000-0000-4000-8000-0000000000aa";
const COMMIT: &str = "0123456789abcdef0123456789abcdef01234567";
// Pinned by the CLI producer's catalog::digest tests, not computed by a client.
const SHOWN_DIGEST: &str =
    include_str!("../../../../crates/team-plan/fixtures/template-create-digest.txt");

fn candidate_cli() -> PathBuf {
    let value = std::env::var_os("HGS_TEST_BIN").unwrap_or_else(|| {
        panic!(
            "set HGS_TEST_BIN to the hgs built from this source; scripts/ci/client-native.sh does"
        )
    });
    let path = PathBuf::from(value);
    let metadata = std::fs::metadata(&path)
        .unwrap_or_else(|error| panic!("HGS_TEST_BIN {}: {error}", path.display()));
    assert!(
        path.is_absolute() && metadata.is_file() && metadata.permissions().mode() & 0o111 != 0,
        "HGS_TEST_BIN is not an absolute executable: {}",
        path.display()
    );
    path.canonicalize().unwrap()
}

fn shell_word(path: &Path) -> String {
    format!("'{}'", path.display().to_string().replace('\'', r"'\''"))
}

struct Private {
    dir: tempfile::TempDir,
    hgs: PathBuf,
}

impl Private {
    fn new(claims_session: bool) -> Self {
        let binary = candidate_cli();
        let dir = tempfile::tempdir().unwrap();
        for folder in ["config", "state/teams"] {
            std::fs::create_dir_all(dir.path().join(folder)).unwrap();
        }
        // Enable preview in the private fixture before testing Create.
        std::fs::write(dir.path().join("state/teams/preview"), "on\n").unwrap();
        let hgs = dir.path().join("hgs-private");
        let markers = if claims_session {
            " HGS_SESSION='codex/teams-fixture/unproved' HGS_RUN_ID='00000000-0000-4000-8000-0000000000c1'"
        } else {
            ""
        };
        let script = format!(
            "#!/bin/sh\nexec env -i PATH=\"$PATH\" HOME={0} HGS_CONFIG_DIR={1} HGS_STATE_DIR={2} HGS_SELF='example-local' HGS_PEERS=''{markers} {3} \"$@\"\n",
            shell_word(dir.path()),
            shell_word(&dir.path().join("config")),
            shell_word(&dir.path().join("state")),
            shell_word(&binary),
        );
        crate::write_executable(&hgs, script);
        Self { dir, hgs }
    }

    fn create(&self, team: &str, digest: &str) -> TeamOutcome {
        let call: TeamCall = serde_json::from_value(json!({
            "team": team, "team_name": "Confirmed", "request_id": uuid::Uuid::new_v4().to_string(),
            "confirmed": true,
            "action": {
                "kind": "create", "template": "bugfix", "project": "example-project", "name": "Confirmed", "goal": "",
                "home": MACHINE, "integration_branch": "zerus/team/confirmed", "base_commit": COMMIT, "integration": "branch",
                "expected_template": digest,
                "delegations": {"accept_results": true, "answer_members": true, "confirm_trust": true, "resume_exited": true, "merge_accepted": false},
            },
        }))
        .unwrap();
        run_action(&self.hgs, &call)
    }

    fn assert_preview_only(&self) {
        let entries: Vec<_> = std::fs::read_dir(self.dir.path().join("state/teams"))
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        assert_eq!(entries, ["preview"], "no team store or receipt was created");
    }
}

#[test]
fn the_command_line_refuses_create_for_an_unproved_session_claim() {
    let hgs = Private::new(true);
    let stale = "0".repeat(64);
    assert_ne!(SHOWN_DIGEST.trim(), stale);
    for (team, digest) in [
        ("00000000-0000-4000-8000-00000000c0de", stale.as_str()),
        ("00000000-0000-4000-8000-00000000c0df", SHOWN_DIGEST.trim()),
    ] {
        match hgs.create(team, digest) {
            TeamOutcome::Failed { code, detail, .. } => {
                assert_eq!(code, "invalid_state");
                assert!(detail.contains("claimed agent's process"), "{detail}");
            }
            other => panic!("an unproved session could create a team: {other:?}"),
        }
        hgs.assert_preview_only();
    }
}

// A macOS system-shell ancestor may withhold its environment on the CI runner.
#[cfg(target_os = "linux")]
#[test]
fn the_local_person_terminal_checks_the_digest_then_can_create() {
    let hgs = Private::new(false);
    let team = "00000000-0000-4000-8000-00000000c0de";
    match hgs.create(team, &"0".repeat(64)) {
        TeamOutcome::Failed { code, .. } => assert_eq!(code, "template_changed"),
        other => panic!("create with the stale template was not refused: {other:?}"),
    }
    hgs.assert_preview_only();

    match hgs.create(team, SHOWN_DIGEST.trim()) {
        TeamOutcome::Done { receipt, .. } => {
            assert_eq!(receipt["team"], team);
            assert_eq!(receipt["revision"], 1);
            assert_eq!(receipt["actor"]["origin"], "cli_interim");
        }
        other => panic!("the local person terminal could not create the team: {other:?}"),
    }
}
