//! Exercise the real CLI against invented desktop data, never a live profile.
use serde_json::{json, Value};
use std::fs;
use std::path::Path;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

const PROFILE: &str = include_str!("../client/src/extensions/examples/profiles/studio.json");
const COMPARE: &[&str] = &["compare", "profile.json", "fleet.json"];
const PLAN: &[&str] = &["plan", "profile.json", "fleet.json", "pilot"];

fn run(dir: &Path, args: &[&str], code: i32) -> String {
    let output = Command::new(env!("CARGO_BIN_EXE_hgs"))
        .current_dir(dir)
        .env("HOME", dir)
        .env("USERPROFILE", dir)
        .env("HGS_CONFIG_DIR", dir.join("config"))
        .env("HGS_STATE_DIR", dir.join("state"))
        .args(args)
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(code), "{args:?} {output:?}");
    let bytes = if code == 0 {
        output.stdout
    } else {
        assert!(output.stdout.is_empty());
        output.stderr
    };
    String::from_utf8(bytes).unwrap()
}

fn fleet(dir: &Path, args: &[&str], code: i32) -> Value {
    let text = run(dir, &[&["extension", "fleet"][..], args].concat(), code);
    let response: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(response["apiVersion"], 1);
    response
}

fn desk(id: &str) -> Value {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let mut profile: Value = serde_json::from_str(PROFILE).unwrap();
    for row in profile["packages"].as_array_mut().unwrap() {
        row["compatible"] = json!(true);
        row["enabled"] = json!(true);
        row["withdrawn"] = json!(false);
        row["blocked"] = json!(false);
        row["rollbackBlocked"] = json!(false);
    }
    json!({"device":id,"group":"pilot","client":"desktop",
        "snapshot":{"apiVersion":1,"device":id,"capturedAt":now,"incidents":null,
                    "inventory":{"apiVersion":1,"revision":43,"packages":profile["packages"]}}})
}

fn store(dir: &Path, devices: &[Value]) {
    fs::write(dir.join("profile.json"), PROFILE).unwrap();
    let data = json!({"schema":1,"maxAgeSeconds":3600,"devices":devices});
    fs::write(dir.join("fleet.json"), data.to_string()).unwrap();
}

#[test]
fn discovery_and_mixed_roster_keep_unsupported_and_stale_clients_visible() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let spec: Value = serde_json::from_str(&run(dir, &["extension", "describe"], 0)).unwrap();
    assert_eq!(spec["fleet"]["readOnly"], true);
    assert_eq!(
        run(dir, &["guide", "extension-fleet"], 0),
        run(dir, &["extension", "fleet", "--help"], 0)
    );
    let mut old = desk("old");
    old["snapshot"]["inventory"]["packages"][0]
        .as_object_mut()
        .unwrap()
        .remove("blocked");
    let mut moved = desk("moved");
    moved["snapshot"]["device"] = json!("desk");
    let mut stale = desk("stale");
    stale["snapshot"]["capturedAt"] = json!(1);
    let mut future = desk("future");
    future["snapshot"]["capturedAt"] = json!(65000000000_u64);
    let devices = [
        desk("desk"),
        old,
        moved,
        stale,
        future,
        json!({"device":"away","client":"desktop","group":"pilot"}),
        json!({"device":"host","client":"agent","group":"others"}),
        json!({"device":"pocket","client":"mobile","group":"others"}),
    ];
    store(dir, &devices);
    let report = fleet(dir, COMPARE, 0);
    assert_eq!(report["pageCounts"], json!({"hold":7,"match":1,"review":0}));
    assert_eq!(report["devices"][0]["packages"][0]["status"], "match");
    for (i, reason) in [
        "invalidOrUnsupportedSnapshot",
        "wrongDevice",
        "stale",
        "clock",
        "unavailable",
        "unsupportedClient",
        "unsupportedClient",
    ]
    .iter()
    .enumerate()
    {
        let row = &report["devices"][i + 1];
        assert_eq!(&row["reason"], reason);
        assert!(row.get("packages").is_none());
    }
    let pilot = fleet(dir, PLAN, 0);
    assert_eq!(pilot["readOnly"], true);
    assert_eq!(pilot["selected"], 6);
    assert_eq!(pilot["devices"].as_array().unwrap().len(), 6);
    let roster = fs::read_to_string(dir.join("fleet.json")).unwrap();
    for (cli, group) in [(&report, None), (&pilot, Some("pilot"))] {
        let mut desktop = zerus_client_core::extension_fleet::report_with_groups(
            PROFILE,
            &roster,
            group,
            1,
            None,
            cli["evaluatedAt"].as_u64().unwrap(),
            zerus_extension_contract::valid_publisher_key,
        )
        .unwrap();
        assert_eq!(desktop["groups"], json!({"others":2,"pilot":6}));
        desktop.as_object_mut().unwrap().remove("groups");
        assert_eq!(&desktop, cli);
    }
    assert_eq!(fs::read_dir(dir).unwrap().count(), 2);
}

#[test]
fn holds_unsafe_copies_and_reports_precise_package_drift() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let cases = [
        ("disabled", "review", json!({"enabled":false})),
        (
            "older",
            "review",
            json!({"version":"0.0.9","digest":"f".repeat(64)}),
        ),
        (
            "newer",
            "hold",
            json!({"version":"0.10.0","digest":"d".repeat(64)}),
        ),
        ("different", "hold", json!({"digest":"c".repeat(64)})),
        (
            "permissions",
            "hold",
            json!({"permissions":["session.progress.render/1"]}),
        ),
        (
            "incompatible",
            "hold",
            json!({"compatible":false,"enabled":false}),
        ),
        ("withdrawn", "hold", json!({"withdrawn":true})),
        (
            "match",
            "hold",
            json!({"rollbackDigest":"e".repeat(64),"rollbackVersion":"0.0.8","rollbackWithdrawn":true}),
        ),
        ("targetBlocked", "hold", json!({"blocked":true})),
        (
            "match",
            "hold",
            json!({"rollbackDigest":"e".repeat(64),"rollbackVersion":"0.0.8","rollbackBlocked":true}),
        ),
    ];
    let mut devices = vec![];
    for (i, (_, _, patch)) in cases.iter().enumerate() {
        let mut d = desk(&format!("device-{i}"));
        d["snapshot"]["inventory"]["packages"][0]
            .as_object_mut()
            .unwrap()
            .extend(patch.as_object().unwrap().clone());
        let row = &d["snapshot"]["inventory"]["packages"][0];
        if row["blocked"] == true || row["rollbackBlocked"] == true {
            let (version, digest) = if row["blocked"] == true {
                ("version", "digest")
            } else {
                ("rollbackVersion", "rollbackDigest")
            };
            d["snapshot"]["incidents"] = json!({"checkedAt":d["snapshot"]["capturedAt"],
                "blocks":[{"id":row["id"],"version":row[version],"digest":row[digest]}]});
        }
        devices.push(d);
    }
    let mut full = desk("full");
    let rows = full["snapshot"]["inventory"]["packages"]
        .as_array_mut()
        .unwrap();
    for i in 0..15 {
        let mut row = rows[0].clone();
        row["id"] = json!(format!("ember.local-{i}"));
        row["digest"] = json!(format!("{i:064x}"));
        rows.push(row);
    }
    rows.remove(0);
    devices.push(full);
    store(dir, &devices);
    let report = fleet(dir, PLAN, 0);
    for (i, (status, state, _)) in cases.iter().enumerate() {
        let row = &report["devices"][i];
        assert_eq!(&row["state"], state);
        assert_eq!(&row["packages"][0]["status"], status);
    }
    let full = &report["devices"][cases.len()];
    assert_eq!(full["state"], "hold");
    assert_eq!(full["reason"], "capacity");
    assert_eq!(full["packages"][0]["status"], "missing");
    assert_eq!(full["extra"].as_array().unwrap().len(), 15);
}

#[test]
fn frozen_pages_bind_both_inputs_and_pilots_never_silently_truncate() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let devices: Vec<_> = (0..128).map(|i| desk(&format!("d-{i}"))).collect();
    store(dir, &devices);
    let first = fleet(dir, COMPARE, 0);
    assert_eq!(first["selected"], 128);
    assert_eq!(first["nextPage"], 2);
    assert_eq!(first["devices"].as_array().unwrap().len(), 16);
    assert_eq!(fleet(dir, PLAN, 1)["error"], "group");
    let page = [
        "compare",
        "profile.json",
        "fleet.json",
        "--page",
        "8",
        first["sha256"].as_str().unwrap(),
    ];
    let last = fleet(dir, &page, 0);
    assert_eq!(last["devices"][15]["device"], "d-127");
    assert!(last["nextPage"].is_null());
    fs::write(dir.join("profile.json"), format!("{PROFILE} ")).unwrap();
    assert_eq!(fleet(dir, &page, 1)["error"], "digest_mismatch");
    store(dir, &devices[..30]);
    assert_eq!(fleet(dir, &page, 1)["error"], "digest_mismatch");
}

#[test]
fn malformed_or_duplicated_input_and_unknown_groups_fail_closed() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    store(dir, &[desk("lab"), desk("lab")]);
    assert_eq!(fleet(dir, PLAN, 1)["error"], "fleet");
    store(dir, &[desk("lab")]);
    assert_eq!(
        fleet(dir, &["plan", "profile.json", "fleet.json", "missing"], 1)["error"],
        "group"
    );
    assert_eq!(fleet(dir, &["snapshot", "../other"], 2)["error"], "usage");
    let path = dir.join("profile.json");
    for invalid in [
        PROFILE.replacen("\"schema\": 2", "\"schema\": 1", 1),
        PROFILE.replacen("\"id\":", r#""id":"a.b","id":"#, 1),
    ] {
        assert_ne!(invalid, PROFILE);
        fs::write(&path, invalid).unwrap();
        assert_eq!(fleet(dir, COMPARE, 1)["error"], "profile");
    }
    fs::write(path, " ".repeat(16385)).unwrap();
    assert_eq!(fleet(dir, COMPARE, 1)["error"], "input");
}

#[test]
fn blocks_a_missing_target_and_holds_an_unpinned_installed_publisher() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let mut device = desk("desk-a");
    let row = device["snapshot"]["inventory"]["packages"]
        .as_array_mut()
        .unwrap()
        .remove(0);
    device["snapshot"]["incidents"] = json!({"checkedAt":device["snapshot"]["capturedAt"],"blocks":[
        {"id":row["id"],"version":row["version"],"digest":row["digest"]}]});
    store(dir, &[device]);
    let first = fleet(dir, PLAN, 0);
    assert_eq!(
        first["devices"][0]["packages"][0]["status"],
        "targetBlocked"
    );
    assert_eq!(first["devices"][0]["state"], "hold");
    assert_eq!(first["pageReview"]["missing"], 0);

    let mut profile: Value = serde_json::from_str(PROFILE).unwrap();
    let mut device = desk("desk-a");
    profile["packages"][0]["id"] = json!("ember.focus");
    device["snapshot"]["inventory"]["packages"][0]["id"] = json!("ember.focus");
    let key = ed25519_dalek::SigningKey::from_bytes(&[7; 32]).verifying_key();
    let roster = json!({"schema":1,"maxAgeSeconds":1800,
        "publishers":[{"id":"ember.focus","key":hex::encode(key.to_bytes())}],"devices":[device]});
    fs::write(dir.join("fleet.json"), roster.to_string()).unwrap();
    fs::write(dir.join("profile.json"), profile.to_string()).unwrap();
    let row = &fleet(dir, PLAN, 0)["devices"][0];
    assert_eq!(row["packages"][0]["status"], "publisherMismatch");
    assert_eq!(row["state"], "hold");
}

#[cfg(unix)]
fn install_fixture(dir: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let helper = dir.join(if cfg!(target_os = "macos") {
        "Applications/hgs-tray.app/Contents/MacOS/hgs-tray"
    } else {
        ".local/bin/hgs-tray"
    });
    fs::create_dir_all(helper.parent().unwrap()).unwrap();
    fs::write(&helper,"#!/bin/sh\nset -eu\ntest \"$1\" = --extension-operation-v1\ncat >> \"$HOME/request\"\ncat \"$HOME/reply\"\n").unwrap();
    fs::set_permissions(&helper, fs::Permissions::from_mode(0o700)).unwrap();
}

#[cfg(unix)]
#[test]
fn captures_one_status_and_never_asks_the_helper_to_apply() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    install_fixture(dir);
    let mut native = desk("desk")["snapshot"]["inventory"].clone();
    native["mode"] = json!("status");
    native["incidents"] = Value::Null;
    fs::write(dir.join("reply"), native.to_string()).unwrap();
    let output = fleet(dir, &["snapshot", "desk"], 0);
    assert_eq!(output["inventory"], desk("desk")["snapshot"]["inventory"]);
    assert_eq!(output["device"], "desk");
    assert_eq!(output["incidents"], Value::Null);
    let mut device = desk("desk");
    device["snapshot"] = output;
    store(dir, &[device]);
    assert_eq!(fleet(dir, PLAN, 0)["pageCounts"]["match"], 1);
    let body = fs::read_to_string(dir.join("request")).unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(&body).unwrap(),
        json!({"action":"incidentstatus"})
    );
}

#[cfg(unix)]
fn expect_unknown_status(dir: &Path, reply: &Value) {
    fs::write(dir.join("reply"), reply.to_string()).unwrap();
    let response: Value =
        serde_json::from_str(&run(dir, &["extension", "incidents", "status"], 1)).unwrap();
    assert_eq!(response["error"], "unknown");
}

#[cfg(unix)]
#[test]
fn absent_journals_require_negative_decisions_in_status_and_offline_snapshots() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    install_fixture(dir);
    for flag in ["blocked", "rollbackBlocked"] {
        let mut d = desk("desk");
        let row = &mut d["snapshot"]["inventory"]["packages"][0];
        row["rollbackVersion"] = json!("0.0.8");
        row["rollbackDigest"] = json!("e".repeat(64));
        row[flag] = json!(true);
        let mut native = d["snapshot"]["inventory"].clone();
        native["mode"] = json!("status");
        native["incidents"] = Value::Null;
        expect_unknown_status(dir, &native);
        store(dir, &[d]);
        assert_eq!(
            fleet(dir, PLAN, 0)["devices"][0]["reason"],
            "invalidOrUnsupportedSnapshot"
        );
    }
}

#[cfg(unix)]
fn check_incident_receipts(dir: &Path, native: &Value) {
    use sha2::{Digest, Sha256};
    let policy = &native["incidents"];
    let signed = policy["document"].to_string();
    let digest = hex::encode(Sha256::digest(signed.as_bytes()));
    fs::write(dir.join("signed.json"), signed).unwrap();
    for (command, mode, revision) in [("review", "review", 43), ("apply", "applied", 44)] {
        let args = [
            "extension",
            "incidents",
            command,
            "signed.json",
            "--operator",
            policy["operator"].as_str().unwrap(),
            "--reviewer",
            policy["reviewer"].as_str().unwrap(),
            "--expect-sha256",
            &digest,
            "--revision",
            "43",
        ];
        let mut reply = native.clone();
        reply["mode"] = json!(mode);
        reply["revision"] = json!(revision);
        fs::write(dir.join("reply"), reply.to_string()).unwrap();
        let accepted: Value = serde_json::from_str(&run(dir, &args, 0)).unwrap();
        assert_eq!(accepted, reply);
        reply["packages"][0]["blocked"] =
            json!(!native["packages"][0]["blocked"].as_bool().unwrap());
        fs::write(dir.join("reply"), reply.to_string()).unwrap();
        let rejected: Value = serde_json::from_str(&run(dir, &args, 1)).unwrap();
        assert_eq!(rejected["error"], "unknown");
    }
}

#[cfg(unix)]
#[test]
fn snapshots_report_only_active_blocks_and_detect_contradictory_evidence() {
    use ed25519_dalek::{Signer, SigningKey};
    use zerus_extension_contract::incidents::Bulletin;
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    install_fixture(dir);
    let operator = SigningKey::from_bytes(&[11; 32]);
    let reviewer = SigningKey::from_bytes(&[12; 32]);
    let key = hex::encode(operator.verifying_key().to_bytes());
    let peer = hex::encode(reviewer.verifying_key().to_bytes());
    let mut native = desk("desk")["snapshot"]["inventory"].clone();
    let current = &native["packages"][0];
    let event = json!({"case":1,"id":current["id"],"version":current["version"],
        "digest":current["digest"],"at":99,"action":"block","reason":"privacy"});
    let mut clear = event.clone();
    clear["action"] = json!("clear");
    clear["reason"] = json!("false-alarm");
    let mut events = vec![event];
    for blocked in [true, false] {
        let bulletin = Bulletin::parse(
            &json!({"schema":1,"issuedAt":100,"expiresAt":200,
            "events":events})
            .to_string(),
        )
        .unwrap();
        let bytes = bulletin.signing_bytes(&key, &peer).unwrap();
        native["mode"] = json!("status");
        native["packages"][0]["blocked"] = json!(blocked);
        native["incidents"] = json!({"operator":key,"reviewer":peer,"checkedAt":150,
            "document":{"bulletin":bulletin,
            "operatorSignature":hex::encode(operator.sign(&bytes).to_bytes()),
            "reviewerSignature":hex::encode(reviewer.sign(&bytes).to_bytes())}});
        fs::write(dir.join("reply"), native.to_string()).unwrap();
        let mut snapshot = fleet(dir, &["snapshot", "desk"], 0);
        assert_eq!(
            snapshot["incidents"]["blocks"].as_array().unwrap().len(),
            usize::from(blocked)
        );
        assert!(!snapshot.to_string().contains("privacy"));
        assert!(!snapshot.to_string().contains(&key));
        check_incident_receipts(dir, &native);
        for field in ["operatorSignature", "reviewerSignature"] {
            let mut invalid = native.clone();
            invalid["incidents"]["document"][field] = json!("00".repeat(64));
            expect_unknown_status(dir, &invalid);
        }
        for time in [99, 200] {
            let mut invalid = native.clone();
            invalid["incidents"]["checkedAt"] = json!(time);
            expect_unknown_status(dir, &invalid);
        }
        let mut invalid = native.clone();
        invalid["packages"][0]["blocked"] = json!(!blocked);
        expect_unknown_status(dir, &invalid);
        invalid = native.clone();
        invalid["packages"][0]["rollbackVersion"] = json!("0.0.8");
        invalid["packages"][0]["rollbackDigest"] = json!("e".repeat(64));
        invalid["packages"][0]["rollbackBlocked"] = json!(true);
        expect_unknown_status(dir, &invalid);
        if blocked {
            snapshot["inventory"]["packages"][0]["blocked"] = json!(false);
            let mut device = desk("desk");
            device["snapshot"] = snapshot;
            store(dir, &[device]);
            assert_eq!(
                fleet(dir, PLAN, 0)["devices"][0]["reason"],
                "invalidOrUnsupportedSnapshot"
            );
        }
        events.push(clear.clone());
    }
}
