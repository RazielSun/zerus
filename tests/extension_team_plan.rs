//! An extension may suggest work without allocating an execution identity.
use serde_json::{json, Value};
use std::process::Command;

fn sample() -> Value {
    serde_json::from_str(include_str!("../examples/extensions/team-plan.json")).unwrap()
}

fn run(plan: Value, first: u32, accept: bool) -> Value {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("draft.json");
    std::fs::write(&path, plan.to_string()).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_hgs"))
        .env_clear()
        .env("HOME", dir.path())
        .current_dir(dir.path())
        .args([
            "extension",
            "plan",
            "draft.json",
            "--next-node",
            &first.to_string(),
        ])
        .output()
        .unwrap();
    assert_eq!(output.status.success(), accept, "{output:?}");
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
    serde_json::from_slice(if accept {
        &output.stdout
    } else {
        &output.stderr
    })
    .unwrap()
}

#[test]
fn rebase_local_ids_and_review_without_a_live_team() {
    let r = run(sample(), 7, true);
    assert_eq!(r["submitted"], false);
    assert_eq!(r["requiresReview"], true);
    assert_eq!(r["draft"]["nodes"][0]["id"], 7);
    assert_eq!(r["draft"]["nodes"][1]["deps"][0]["node"], 7);
    assert_eq!(r["draft"]["nodes"][1]["id"], 8);
    assert!(r["layers"]["8"].as_u64().unwrap() > r["layers"]["7"].as_u64().unwrap());
    serde_json::from_value::<zerus_team_plan::draft::DraftInput>(r["draft"].clone()).unwrap();
}
#[test]
fn reject_control_fields_unrelated_writes_and_broken_graphs() {
    for (field, value) in [
        ("kind", json!("stage")),
        ("id", json!(2)),
        ("deps", json!([{"node":2}])),
        ("assignee", json!("member")),
        ("writes", json!(["../outside"])),
        ("task", json!("T-1")),
        ("criteria", json!([])),
        ("role", json!("x\n")),
    ] {
        let mut p = sample();
        p["draft"]["nodes"][0][field] = value;
        assert_eq!(run(p, 1, false)["error"], "invalid_plan");
    }
    let mut p = sample();
    p["approve"] = json!(true);
    run(p, 1, false);
    run(sample(), u32::MAX, false);
    run(sample(), 0, false);
}
