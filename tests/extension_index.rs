//! Exercise the installed CLI with locally signed snapshots and an empty profile.
use ed25519_dalek::{Signer, SigningKey};
use rand_core::{OsRng, RngCore};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::Path;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};
use zerus_extension_contract::ExtensionIndex;

fn run(dir: &Path, args: &[&str], code: i32) -> String {
    let output = Command::new(env!("CARGO_BIN_EXE_hgs"))
        .current_dir(dir)
        .env("HOME", dir)
        .env("HGS_CONFIG_DIR", dir.join("config"))
        .env("HGS_STATE_DIR", dir.join("state"))
        .args(args)
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(code), "{args:?} {output:?}");
    let bytes = if code == 0 {
        output.stdout
    } else {
        assert!(output.stdout.is_empty(), "{output:?}");
        output.stderr
    };
    String::from_utf8(bytes).unwrap()
}

fn index(dir: &Path, args: &[&str], code: i32) -> Value {
    let text = run(dir, &[&["extension", "index"][..], args].concat(), code);
    let response: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(response["apiVersion"], 1);
    response
}

fn hash(text: &str) -> String {
    hex::encode(Sha256::digest(text))
}

fn key() -> SigningKey {
    let mut seed = [0; 32];
    OsRng.fill_bytes(&mut seed);
    SigningKey::from_bytes(&seed)
}

fn public(signer: &SigningKey) -> String {
    hex::encode(signer.verifying_key().to_bytes())
}

fn root(dir: &Path) -> Value {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs();
    fs::create_dir(dir.join("pages")).unwrap();
    let page = |kind: &str, items: Vec<Value>| {
        let bytes = json!({"schema":1,"kind":kind,"items":items}).to_string() + "\n";
        let digest = hash(&bytes);
        fs::write(dir.join(format!("pages/{digest}.json")), bytes).unwrap();
        digest
    };
    let offer = |id: String| {
        json!({"id":id,"version":"2.0.0","digest":hash(&id),
        "name":"Batch","description":"Track batch outcomes"})
    };
    let first = page(
        "offers",
        (0..16)
            .map(|i| offer(format!("ember.batch{i:02}")))
            .collect(),
    );
    let last = page("offers", vec![offer("kiln.watch".into())]);
    let mut old = json!({"id":"kiln.watch","version":"1.0.0","digest":hash("old")});
    let bans = page("withdrawals", vec![old.clone()]);
    old["sequence"] = json!(2);
    let history = page("history", vec![old]);
    json!({
        "schema":1,"kind":"zerus-extension-index","sequence":1,"previous":"0".repeat(64),
        "issuedAt":now-1,"expiresAt":now+600,
        "publishers":[
            {"namespace":"ember","key":public(&key()),"sequence":3,"sha256":hash("ember"),
             "expiresAt":now+900,"status":"active"},
            {"namespace":"kiln","key":public(&key()),"sequence":2,"sha256":hash("kiln"),
             "expiresAt":now-1,"status":"frozen"}
        ],
        "offers":{"count":17,"pages":[first,last]},
        "withdrawals":{"count":1,"pages":[bans]},
        "history":{"count":1,"pages":[history]}
    })
}

fn save(dir: &Path, file: &str, root: &Value, signer: &SigningKey) -> String {
    let index = ExtensionIndex::parse(&root.to_string()).unwrap();
    let key = public(signer);
    let sig = signer.sign(&index.signing_bytes(&key).unwrap());
    let bytes = index.seal(&key, &hex::encode(sig.to_bytes())).unwrap();
    let text = String::from_utf8(bytes).unwrap() + "\n";
    fs::write(dir.join(file), &text).unwrap();
    hash(&text)
}

#[test]
fn discovery_points_to_the_embedded_guide_and_the_page_contract() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let text = |args: &[&str]| run(dir, args, 0);
    let api: Value = serde_json::from_str(&text(&["extension", "describe"])).unwrap();
    let spec = &api["index"];
    assert_eq!(spec["guide"], json!(["hgs", "guide", "extension-index"]));
    assert_eq!(
        spec["sections"],
        json!(["offers", "withdrawals", "history"])
    );
    assert_eq!(spec["firstPage"], 1);
    assert_eq!(spec["pageSize"], 16);
    assert!(text(&["guide"]).contains("hgs guide extension-index"));
    assert!(text(&["extension", "--help"]).contains("hgs extension index --help"));
    let help = text(&["extension", "index", "--help"]);
    let guide = text(&["guide", "extension-index"]);
    for cmd in ["sign", "verify", "prior", "page"] {
        let prefix = format!("hgs extension index {cmd} ");
        assert!(help.contains(&prefix));
        assert!(guide.contains(&prefix));
        assert!(spec[cmd]
            .as_str()
            .unwrap()
            .starts_with(&format!("index {cmd} ")));
    }
    assert!(spec["historyOnly"].as_str().is_some_and(|s| !s.is_empty()));
    assert_eq!(index(dir, &["page"], 2)["error"], "usage");
    assert!(!dir.join("state").exists());
}

#[test]
fn next_page_keeps_the_same_pin_and_only_its_publishers() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let signer = key();
    let trusted = public(&signer);
    let mut root = root(dir);
    let sha = save(dir, "first", &root, &signer);
    let checked = index(dir, &["verify", "first", &trusted], 0);
    assert_eq!(checked["index"], root);
    assert_eq!(checked["sha256"], sha);
    assert_eq!(
        index(dir, &["verify", "first", &public(&key())], 1)["error"],
        "invalid"
    );
    let page = |kind: &str, n: &str, code| {
        index(dir, &["page", "first", &trusted, "1", &sha, kind, n], code)
    };
    let first = page("offers", "1", 0);
    assert_eq!(first["items"].as_array().unwrap().len(), 16);
    assert_eq!(first["total"], 17);
    assert_eq!(first["next"], 2);
    assert_eq!(first["publishers"], json!([root["publishers"][0]]));
    assert_eq!(first["notices"], json!([]));
    let last = page("offers", "2", 0);
    assert_eq!(last["sequence"], 1);
    assert_eq!(last["sha256"], sha);
    assert_eq!(last["items"][0]["id"], "kiln.watch");
    assert_eq!(last["next"], Value::Null);
    assert_eq!(last["publishers"], json!([root["publishers"][1]]));
    assert_eq!(last["notices"][0]["code"], "publisherFrozen");
    assert_eq!(page("withdrawals", "1", 0)["items"][0]["version"], "1.0.0");
    assert_eq!(page("history", "1", 0)["items"][0]["sequence"], 2);
    for n in ["0", "01", "3"] {
        assert_eq!(page("offers", n, 2)["error"], "usage");
    }

    root["sequence"] = json!(2);
    root["previous"] = json!(sha);
    let next = save(dir, "second", &root, &signer);
    assert_eq!(
        index(dir, &["verify", "second", &trusted], 1)["error"],
        "invalid"
    );
    assert_eq!(
        index(dir, &["verify", "second", &trusted, "1", &sha], 0)["sha256"],
        next
    );
    // A valid update cannot be spliced into a list opened on its predecessor.
    let second = |seq: &str, pin: &str, code| {
        index(
            dir,
            &["page", "second", &trusted, seq, pin, "offers", "2"],
            code,
        )
    };
    assert_eq!(second("1", &sha, 1)["error"], "stale");
    assert_eq!(second("2", &sha, 1)["error"], "invalid");
    assert_eq!(second("2", &next, 0)["sha256"], next);

    let digest = root["offers"]["pages"][1].as_str().unwrap();
    let path = dir.join(format!("pages/{digest}.json"));
    let bytes = fs::read_to_string(&path).unwrap();
    fs::write(path, bytes.trim_end()).unwrap();
    assert_eq!(page("offers", "2", 1)["error"], "page");
    assert_eq!(second("2", &next, 1)["error"], "page");
}

#[test]
fn expired_snapshot_is_available_only_as_exactly_pinned_history() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let signer = key();
    let trusted = public(&signer);
    let mut root = root(dir);
    root["issuedAt"] = json!(100);
    root["expiresAt"] = json!(200);
    let sha = save(dir, "expired", &root, &signer);
    let history = index(dir, &["prior", "expired", &trusted, "1", &sha], 0);
    assert_eq!(history["historyOnly"], true);
    assert_eq!(history["index"], root);
    assert_eq!(history["sha256"], sha);
    for args in [
        vec!["verify", "expired", &trusted, "1", &sha],
        vec!["page", "expired", &trusted, "1", &sha, "history", "1"],
        vec!["prior", "expired", &trusted, "2", &sha],
        vec!["prior", "expired", &trusted, "1", &hash("other")],
        vec!["prior", "expired", &public(&key()), "1", &sha],
    ] {
        assert_eq!(index(dir, &args, 1)["error"], "invalid");
    }
}

#[cfg(unix)]
#[test]
fn signer_receives_only_the_reviewed_payload_after_exact_file_pin() {
    use std::os::unix::fs::PermissionsExt;
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let signer = key();
    let trusted = public(&signer);
    let root = root(dir);
    let raw = root.to_string();
    let pin = hash(&raw);
    let index_root = ExtensionIndex::parse(&raw).unwrap();
    let payload = index_root.signing_bytes(&trusted).unwrap();
    let sig = hex::encode(signer.sign(&payload).to_bytes());
    let helper = dir.join("helper");
    fs::write(
        &helper,
        format!("#!/bin/sh\nset -eu\ntest \"$#\" = 0\ncat > received\necho {sig}\n"),
    )
    .unwrap();
    fs::set_permissions(&helper, fs::Permissions::from_mode(0o700)).unwrap();
    let sign = |key: &str, code| {
        run(
            dir,
            &[
                "extension",
                "index",
                "sign",
                "root",
                "--key",
                key,
                "--expect-sha256",
                &pin,
                "--signer",
                helper.to_str().unwrap(),
            ],
            code,
        )
    };
    fs::write(dir.join("root"), format!("{raw}\n")).unwrap();
    let failure = |key: &str| serde_json::from_str::<Value>(&sign(key, 1)).unwrap();
    assert_eq!(failure(&trusted)["error"], "digest_mismatch");
    assert!(!dir.join("received").exists());
    fs::write(dir.join("root"), raw).unwrap();
    let publisher = root["publishers"][0]["key"].as_str().unwrap();
    assert_eq!(failure(publisher)["error"], "invalid");
    assert!(!dir.join("received").exists());
    let signed = sign(&trusted, 0);
    assert_eq!(fs::read(dir.join("received")).unwrap(), payload);
    fs::write(dir.join("signed"), &signed).unwrap();
    assert_eq!(
        index(dir, &["verify", "signed", &trusted], 0)["sha256"],
        hash(&signed)
    );
}
