//! Exercise only the offline CLI, with no configured teams or local identity.
use serde_json::{json, Value};
use std::io::Write;
use std::process::{Command, Stdio};

const TEAM: &str = "38af942d-1248-4e15-8d28-9d8dbcf61f46";
const PINS: [&str; 13] = [
    "-",
    "--provider",
    "ember.dispatch",
    "--task",
    "check-9",
    "--team",
    TEAM,
    "--revision",
    "42",
    "--node",
    "7",
    "--generation",
    "2",
];

fn run(args: &[&str], text: &str, code: i32) -> Value {
    let dir = tempfile::tempdir().unwrap();
    let file = args[0] == "proposal.json";
    if file {
        std::fs::write(dir.path().join(args[0]), text).unwrap();
    }
    let mut child = Command::new(env!("CARGO_BIN_EXE_hgs"))
        .env_clear()
        .env("HOME", dir.path())
        .current_dir(dir.path())
        .args(["extension", "propose"])
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    if !file && !text.is_empty() {
        child
            .stdin
            .take()
            .unwrap()
            .write_all(text.as_bytes())
            .unwrap();
    }
    let out = child.wait_with_output().unwrap();
    assert_eq!(out.status.code(), Some(code), "{out:?}");
    assert_eq!(
        std::fs::read_dir(dir.path()).unwrap().count(),
        usize::from(file)
    );
    if code == 0 {
        assert!(out.stderr.is_empty());
        serde_json::from_slice(&out.stdout).unwrap()
    } else {
        assert!(out.stdout.is_empty());
        assert!(!String::from_utf8_lossy(&out.stderr).contains("private-marker"));
        serde_json::from_slice(&out.stderr).unwrap()
    }
}

fn sample() -> Value {
    let description = run(&["--describe"], "", 0);
    assert_eq!(description["api"], "teams.proposal/1");
    assert_eq!(description["writes"], false);
    assert_eq!(description["liveReads"], false);
    description["example"].clone()
}

#[test]
fn decisions_only_expose_expected_native_fields_and_no_request_id() {
    let mut input = sample();
    let mut args = PINS;
    args[0] = "proposal.json";
    let preview = run(&args, &input.to_string(), 0);
    assert_eq!(preview, run(&PINS, &input.to_string(), 0));
    assert_eq!(preview["requiresReview"], true);
    assert_eq!(preview["submitted"], false);
    assert_eq!(preview["generation"], 2);
    assert_eq!(preview["provider"], "ember.dispatch");
    assert_eq!(preview["task"], "check-9");
    assert_eq!(
        preview["candidate"],
        json!({
            "command":["hgs","team","return"],
            "fields":{"team":TEAM,"expected_revision":42,"node":7,"reason":input["decision"]["reason"]}
        })
    );
    input["decision"] = json!({"action":"accept","reason":"Tests passed."});
    let preview = run(&PINS, &input.to_string(), 0);
    assert_eq!(preview["reason"], "Tests passed.");
    assert_eq!(
        preview["candidate"],
        json!({
            "command":["hgs","team","accept"],
            "fields":{"team":TEAM,"expected_revision":42,"node":7}
        })
    );
    input["decision"] = json!({"action":"reassign","reason":"Shift change.","member":"m2"});
    let preview = run(&PINS, &input.to_string(), 0);
    assert_eq!(
        preview["candidate"],
        json!({
            "command":["hgs","team","reassign"],
            "fields":{"team":TEAM,"expected_revision":42,"node":7,"reason":"Shift change.","member":"m2"}
        })
    );
    assert_eq!(
        run(&PINS, &preview.to_string(), 1)["error"],
        "invalid_proposal"
    );
}

#[test]
fn compare_every_pin_and_the_workflow_api() {
    let sample = sample();
    for (field, value, error) in [
        ("api", json!("teams.proposal/2"), "unsupported_api"),
        ("provider", json!("other.dispatch"), "source_mismatch"),
        ("task", json!("check-8"), "source_mismatch"),
        (
            "team",
            json!("f97fa918-55b4-4d9d-9f38-cacc2d67740e"),
            "stale_reference",
        ),
        ("revision", json!(41), "stale_reference"),
        ("node", json!(8), "stale_reference"),
        ("generation", json!(1), "stale_reference"),
    ] {
        let mut input = sample.clone();
        input[field] = value;
        assert_eq!(run(&PINS, &input.to_string(), 1)["error"], error, "{field}");
    }
    for (index, bad) in [(4, "T-7"), (6, "team"), (8, "042"), (10, "0"), (12, "0")] {
        let mut args = PINS;
        args[index] = bad;
        assert_eq!(run(&args, "", 2)["error"], "usage");
    }
    for provider in ["zerus.tasks", "single", "Bad.name", "name.x@1.2.3"] {
        let mut args = PINS;
        args[2] = provider;
        assert_eq!(run(&args, "", 1)["error"], "id");
    }
}

#[test]
fn no_runtime_controls_untyped_payloads_or_private_diagnostics() {
    let sample = sample();
    let reject = |text: &str| assert_eq!(run(&PINS, text, 1)["error"], "invalid_proposal");
    for field in ["actor", "request_id", "op", "approve", "command", "token"] {
        let mut input = sample.clone();
        input[field] = json!("private-marker");
        reject(&input.to_string());
    }
    for decision in [
        json!({"action":"stop","reason":"why"}),
        json!({"action":"accept","member":null,"reason":"why"}),
        json!({"action":"reassign","reason":"why"}),
        json!({"action":"reassign","reason":"why","member":"../any"}),
        json!({"action":"return","reason":" \t"}),
        json!({"action":"return","reason":"private-marker\u{202e}"}),
        json!({"action":"return","reason":"a".repeat(2049)}),
        json!({"action":"return","reason":"why","request_id":"private-marker"}),
    ] {
        let mut input = sample.clone();
        input["decision"] = decision;
        reject(&input.to_string());
    }
    let raw = sample.to_string();
    reject(&raw.replacen('{', r#"{"node":7,"#, 1));
    reject(&raw.replace(r#""reason":"#, r#""reason":"private-marker","reason":"#));
    assert_eq!(run(&PINS, &" ".repeat(8193), 1)["error"], "input");
}
