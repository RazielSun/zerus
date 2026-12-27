//! Exercise the offline grammar and the hand-off to a disposable desktop.
use serde_json::{json, Value};
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

fn board(home: &Path, args: &[&str], input: &str, success: bool) -> Value {
    let mut child = Command::new(env!("CARGO_BIN_EXE_hgs"))
        .current_dir(home)
        .env("HOME", home)
        .env("HGS_CONFIG_DIR", home.join("config"))
        .env("HGS_STATE_DIR", home.join("state"))
        .env("XDG_DATA_HOME", home.join("data"))
        .args(["extension", "board"])
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    if !input.is_empty() {
        child
            .stdin
            .take()
            .unwrap()
            .write_all(input.as_bytes())
            .unwrap();
    }
    let result = child.wait_with_output().unwrap();
    assert_eq!(result.status.success(), success, "{result:?}");
    let bytes = if success {
        &result.stdout
    } else {
        &result.stderr
    };
    serde_json::from_slice(bytes).unwrap()
}

#[test]
fn discovery_examples_are_checked_without_accessing_the_desktop() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let desc = board(dir, &["--describe"], "", true);
    let list = &desc["example"];
    let starter = zerus_extension_contract::Preview::parse(include_str!(
        "../crates/extension-contract/examples/board.json"
    ))
    .unwrap();
    assert_eq!(list["digest"], starter.digest);
    for request in [
        list,
        &desc["examples"]["create"],
        &desc["examples"]["receipt"],
    ] {
        let checked = board(dir, &["--check", "-"], &request.to_string(), true);
        assert_eq!(checked["applied"], false);
        assert_eq!(checked["action"], request["action"]);
    }
    for (field, value, path) in [
        ("id", json!("bad"), "$.id"),
        ("api", json!("board.assigned/1"), "$.binding"),
        ("packageRevision", json!(-1), "$.packageRevision"),
        ("digest", json!("B".repeat(64)), "$.digest"),
        ("action", json!("accept"), "$.task"),
        ("action", json!("run"), "$.action"),
        ("actor", json!("secret-name"), "$"),
        ("binding", json!({}), "$.binding"),
        ("task", Value::Null, "$"),
    ] {
        let mut bad = list.clone();
        bad[field] = value;
        let err = board(dir, &["--check", "-"], &bad.to_string(), false);
        assert_eq!(err["path"], path);
        assert_eq!(err["error"], "invalid");
        assert!(!err.to_string().contains("secret-name"));
    }
    let dup = list.to_string().replacen('{', r#"{"id":"other.task","#, 1);
    assert_eq!(board(dir, &["-"], &dup, false)["error"], "invalid");
    assert_eq!(
        board(dir, &["--check", "-"], &" ".repeat(8193), false)["error"],
        "input"
    );
}

#[cfg(unix)]
#[test]
fn handoff_preserves_raw_request_and_never_retries_a_mismatched_receipt() {
    use std::{fs, os::unix::fs::PermissionsExt};
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let helper = dir.join(if cfg!(target_os = "macos") {
        "Applications/hgs-tray.app/Contents/MacOS/hgs-tray"
    } else {
        ".local/bin/hgs-tray"
    });
    fs::create_dir_all(helper.parent().unwrap()).unwrap();
    fs::write(
        &helper,
        r#"#!/bin/sh
set -eu
test "$1" = --extension-operation-v1
cat >> "$HOME/request"
cat "$HOME/reply"
"#,
    )
    .unwrap();
    fs::set_permissions(&helper, fs::Permissions::from_mode(0o700)).unwrap();
    let desc = board(dir, &["--describe"], "", true);
    let req = &desc["examples"]["create"];
    let body = serde_json::to_string_pretty(req).unwrap();
    let mut reply = req.clone();
    reply["kind"] = json!("zerus-board");
    reply["apiVersion"] = json!(1);
    reply["revision"] = json!(1);
    reply["receipt"] = desc["examples"]["receiptEvent"].clone();
    fs::write(dir.join("reply"), reply.to_string()).unwrap();
    fs::write(dir.join("test.json"), &body).unwrap();
    board(dir, &["--check", "test.json"], "", true);
    assert!(!dir.join("request").exists());
    assert_eq!(board(dir, &["-"], &body, true), reply);
    let envelope: Value = serde_json::from_slice(&fs::read(dir.join("request")).unwrap()).unwrap();
    assert_eq!(envelope, json!({"action":"board","text":body}));
    reply["receipt"]["task"] = json!("replacement");
    fs::write(dir.join("request"), "").unwrap();
    fs::write(dir.join("reply"), reply.to_string()).unwrap();
    let err = board(dir, &["test.json"], "", false);
    assert_eq!(err["error"], "unknown");
    assert!(err["hint"].as_str().unwrap().contains("requestId"));
    assert_eq!(
        serde_json::from_slice::<Value>(&fs::read(dir.join("request")).unwrap()).unwrap(),
        envelope
    );
}
