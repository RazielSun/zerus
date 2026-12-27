//! Package and run the real interpreter in disposable, profile-free homes.
#![cfg(any(
    target_os = "macos",
    all(
        target_os = "linux",
        any(target_arch = "aarch64", target_arch = "x86_64")
    )
))]

use base64::{engine::general_purpose::STANDARD, Engine};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::fs::{self, File, Permissions};
use std::io::Write;
use std::os::unix::fs::{symlink, MetadataExt, PermissionsExt};
use std::path::Path;
use std::process::{Command, Output, Stdio};

const EXAMPLE: &str = include_str!("../examples/extensions/wasm-phase-progress.json");
const ID: &str = "ember.phase-progress";
const DIGEST: &str = "025eaf98a225ceeb4d1884eee7ed538b03e3995067dd902ae97bc13be11eb48c";
const MODULE: &str = "f7c9640bbf9096246b26fc2613b95e548c4d1dc3159527558316fc24bfd929fe";
const TEAM: &str = "teams.progress/1";
const TOOLS: &str = "activity.tool-outcomes/1";
const STORE: &str = "data/hgs/wasm-metrics-v1";
const INSTALL: &[&str] = &["install", "-", ID, "--digest", DIGEST, "--revision", "0"];
const ENABLE: &[&str] = &["enable", ID, "--digest", DIGEST, "--revision", "1"];
const RUN: &[&str] = &[
    "run",
    ID,
    "--digest",
    DIGEST,
    "--grant",
    TEAM,
    "--accepted",
    "3",
    "--remaining",
    "2",
];

fn call(root: &Path, args: &[&str], stdin: &str) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_hgs"))
        .env_clear()
        .current_dir(root)
        .env("HOME", root)
        .env("XDG_DATA_HOME", root.join("data"))
        .args(["extension", "wasm"])
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(stdin.as_bytes())
        .unwrap();
    child.wait_with_output().unwrap()
}

fn ok(root: &Path, args: &[&str], stdin: &str) -> Value {
    let reply = call(root, args, stdin);
    assert!(
        reply.status.success() && reply.stderr.is_empty(),
        "{args:?} {reply:?}"
    );
    serde_json::from_slice(&reply.stdout).unwrap()
}

fn reject(root: &Path, args: &[&str], stdin: &str, code: &str) {
    let reply = call(root, args, stdin);
    assert_eq!(
        reply.status.code(),
        Some(if code == "usage" { 2 } else { 1 }),
        "{args:?} {reply:?}"
    );
    assert!(reply.stdout.is_empty());
    let err: Value = serde_json::from_slice(&reply.stderr).unwrap();
    assert_eq!(err["error"], code, "{args:?} {err}");
    assert!(!err.to_string().contains("PRIVATE"));
}

fn with_binary(version: &str, grant: &str, binary: &[u8]) -> String {
    let mut package: Value = serde_json::from_str(EXAMPLE).unwrap();
    package["version"] = json!(version);
    package["grant"] = json!(grant);
    package["sha256"] = json!(format!("{:x}", Sha256::digest(binary)));
    package["wasm"] = json!(STANDARD.encode(binary));
    package.to_string()
}

#[test]
fn discovery_and_authoring_are_offline_and_canonical() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let api = ok(dir, &["--describe"], "");
    assert_eq!(api["supported"], true);
    assert_eq!(api["automaticRuns"], false);
    assert_eq!(api["maxInstalled"], 32);
    assert_eq!(api["commands"]["check"], json!(["FILE"]));
    assert_eq!(
        ok(dir, &["list"], ""),
        json!({"apiVersion":1,"revision":0,"packages":[]})
    );
    assert_eq!(fs::read_dir(dir).unwrap().count(), 0);
    let binary = wat::parse_str(include_str!("../examples/extensions/team-progress.wat")).unwrap();
    fs::write(dir.join("phase.wasm"), binary).unwrap();
    let reply = call(
        dir,
        &[
            "pack",
            ID,
            "1.0.0",
            "phase.wasm",
            "--sha256",
            MODULE,
            "--grant",
            TEAM,
        ],
        "",
    );
    assert!(reply.status.success(), "{reply:?}");
    assert_eq!(reply.stdout, EXAMPLE.as_bytes());
    assert_eq!(
        format!("{:x}", Sha256::digest(EXAMPLE.trim().as_bytes())),
        DIGEST
    );
    assert!(include_str!("../docs/executable-extensions.md").contains(DIGEST));
    let formatted =
        serde_json::to_string_pretty(&serde_json::from_str::<Value>(EXAMPLE).unwrap()).unwrap();
    fs::write(dir.join("package.json"), &formatted).unwrap();
    let check = ok(dir, &["check", "package.json"], "");
    assert_eq!(
        check,
        json!({"apiVersion":1,"id":ID,"version":"1.0.0","grant":TEAM,"sha256":MODULE,"digest":DIGEST})
    );
    assert_eq!(ok(dir, &["check", "-"], EXAMPLE), check);
    reject(
        dir,
        &[
            "pack",
            ID,
            "1.0.0",
            "phase.wasm",
            "--sha256",
            DIGEST,
            "--grant",
            TEAM,
        ],
        "",
        "digest",
    );
    assert!(!dir.join("data").exists());
}

#[test]
fn lifecycle_requires_current_pins_explicit_activation_and_matching_inputs() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    reject(
        dir,
        &["install", "-", ID, "--digest", MODULE, "--revision", "0"],
        EXAMPLE,
        "digest",
    );
    reject(
        dir,
        &["install", "-", ID, "--digest", DIGEST, "--revision", "1"],
        EXAMPLE,
        "stale",
    );
    assert!(!dir.join("data").exists());
    let first = ok(dir, INSTALL, EXAMPLE);
    assert_eq!(
        first,
        json!({"apiVersion":1,"revision":1,"packages":[{
            "id":ID,"version":"1.0.0","sha256":MODULE,"digest":DIGEST,"grant":TEAM,"enabled":false
        }]})
    );
    reject(dir, RUN, "", "disabled");
    reject(
        dir,
        &["enable", ID, "--digest", MODULE, "--revision", "1"],
        "",
        "digest",
    );
    reject(
        dir,
        &["enable", ID, "--digest", DIGEST, "--revision", "0"],
        "",
        "stale",
    );
    assert_eq!(ok(dir, &["list"], ""), first);
    let second = ok(dir, ENABLE, "");
    assert_eq!(second["packages"][0]["enabled"], true);
    reject(
        dir,
        &[
            "run",
            ID,
            "--digest",
            DIGEST,
            "--grant",
            TOOLS,
            "--finished",
            "1",
            "--failed",
            "2",
        ],
        "",
        "grant",
    );
    reject(
        dir,
        &["run", ID, "--digest", DIGEST, "--grant", TEAM],
        "",
        "usage",
    );
    reject(
        dir,
        &[
            "run",
            ID,
            "--digest",
            DIGEST,
            "--grant",
            TEAM,
            "--accepted",
            "65535",
            "--remaining",
            "1",
        ],
        "",
        "counts",
    );
    let report = ok(dir, RUN, "");
    assert_eq!(
        report,
        json!({"apiVersion":1,"kind":"zerus-wasm-metric","id":ID,"version":"1.0.0","digest":DIGEST,
        "sha256":MODULE,"grant":TEAM,"basisPoints":6000,"source":"module"})
    );
    assert_eq!(ok(dir, &["list"], ""), second);
    let off = ok(
        dir,
        &["disable", ID, "--digest", DIGEST, "--revision", "2"],
        "",
    );
    assert_eq!(off["packages"][0]["enabled"], false);
    reject(dir, RUN, "", "disabled");
    reject(
        dir,
        &["remove", ID, "--digest", DIGEST, "--revision", "2"],
        "",
        "stale",
    );
    let last = ok(
        dir,
        &["remove", ID, "--digest", DIGEST, "--revision", "3"],
        "",
    );
    assert_eq!(last, json!({"apiVersion":1,"revision":4,"packages":[]}));
    assert_eq!(ok(dir, &["list"], ""), last);
    reject(dir, INSTALL, EXAMPLE, "stale");
    reject(dir, RUN, "", "digest");
}

#[test]
fn changing_version_or_grant_resets_activation_and_old_reviews_cannot_run() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let binary = wat::parse_str(include_str!(
        "../crates/extension-wasm-lab/examples/batch-watch.wat"
    ))
    .unwrap();
    let update = with_binary("1.1.0", TOOLS, &binary);
    let check = ok(dir, &["check", "-"], &update);
    let next = check["digest"].as_str().unwrap();
    ok(dir, INSTALL, EXAMPLE);
    let enabled = ok(dir, ENABLE, "");
    reject(
        dir,
        &[
            "update",
            "-",
            ID,
            "--digest",
            next,
            "--revision",
            "2",
            "--current",
            next,
        ],
        &update,
        "digest",
    );
    reject(
        dir,
        &[
            "update",
            "-",
            ID,
            "--digest",
            DIGEST,
            "--revision",
            "2",
            "--current",
            DIGEST,
        ],
        EXAMPLE,
        "version",
    );
    assert_eq!(ok(dir, &["list"], ""), enabled);
    let new = ok(
        dir,
        &[
            "update",
            "-",
            ID,
            "--digest",
            next,
            "--revision",
            "2",
            "--current",
            DIGEST,
        ],
        &update,
    );
    assert_eq!(new["packages"][0]["enabled"], false);
    assert_eq!(new["packages"][0]["grant"], TOOLS);
    reject(dir, RUN, "", "digest");
    reject(
        dir,
        &[
            "update",
            "-",
            ID,
            "--digest",
            DIGEST,
            "--revision",
            "3",
            "--current",
            next,
        ],
        EXAMPLE,
        "version",
    );
    let run = [
        "run",
        ID,
        "--digest",
        next,
        "--grant",
        TOOLS,
        "--finished",
        "17",
        "--failed",
        "3",
    ];
    reject(dir, &run, "", "disabled");
    ok(
        dir,
        &["enable", ID, "--digest", next, "--revision", "3"],
        "",
    );
    assert_eq!(ok(dir, &run, "")["basisPoints"], 1500);
}

#[test]
fn review_rejects_malformed_packages_and_checks_abi_without_calling_the_guest() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    for (text, code) in [
        (EXAMPLE.replacen('{', r#"{"id":"PRIVATE","#, 1), "package"),
        (EXAMPLE.replacen('{', r#"{"url":"PRIVATE","#, 1), "package"),
        (EXAMPLE.replace(ID, "review.package"), "id"),
        (EXAMPLE.replace(ID, "bad.id-"), "id"),
        (EXAMPLE.replace("1.0.0", "01.0.0"), "version"),
        (EXAMPLE.replace(TEAM, "teams.control/1"), "grant"),
        (EXAMPLE.replace(MODULE, DIGEST), "digest"),
        (EXAMPLE.replace("AGFzbQ", "*PRIVATE"), "package"),
        ("[]".to_owned(), "package"),
    ] {
        reject(dir, &["check", "-"], &text, code);
    }
    let file = dir.join("PRIVATE.json");
    fs::write(&file, vec![b' '; 8193]).unwrap();
    reject(dir, &["check", "PRIVATE.json"], "", "input");
    fs::write(&file, EXAMPLE).unwrap();
    symlink(&file, dir.join("link")).unwrap();
    reject(dir, &["check", "link"], "", "input");
    let import = wat::parse_str(r#"(module (import "host" "PRIVATE" (func)))"#).unwrap();
    reject(
        dir,
        &["check", "-"],
        &with_binary("1.0.0", TEAM, &import),
        "abi",
    );
    assert!(!dir.join("data").exists());
    let trap = wat::parse_str(
        r#"(module (func (export "summarize_v1") (param i32 i32) (result i32) unreachable))"#,
    )
    .unwrap();
    let package = with_binary("1.0.0", TEAM, &trap);
    let check = ok(dir, &["check", "-"], &package);
    let pin = check["digest"].as_str().unwrap();
    ok(
        dir,
        &["install", "-", ID, "--digest", pin, "--revision", "0"],
        &package,
    );
    ok(dir, &["enable", ID, "--digest", pin, "--revision", "1"], "");
    reject(
        dir,
        &[
            "run",
            ID,
            "--digest",
            pin,
            "--grant",
            TEAM,
            "--accepted",
            "1",
            "--remaining",
            "2",
        ],
        "",
        "trap",
    );
}

#[test]
fn private_store_rejects_substitution_contention_and_corruption() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let store = dir.join(STORE);
    let file = store.join("packages.json");
    symlink(dir, dir.join("data")).unwrap();
    reject(dir, INSTALL, EXAMPLE, "storage");
    fs::remove_file(dir.join("data")).unwrap();
    ok(dir, INSTALL, EXAMPLE);
    ok(dir, ENABLE, "");
    assert_eq!(fs::metadata(&store).unwrap().mode() & 0o777, 0o700);
    assert_eq!(fs::metadata(&file).unwrap().mode() & 0o777, 0o600);
    let lock = File::open(&store).unwrap();
    fs2::FileExt::try_lock_exclusive(&lock).unwrap();
    reject(dir, &["list"], "", "busy");
    reject(dir, RUN, "", "busy");
    drop(lock);
    let raw = fs::read_to_string(&file).unwrap();
    for data in [
        raw.replace("true", "false"),
        raw.replace(MODULE, DIGEST),
        raw.replace(DIGEST, MODULE),
        raw[..24].to_string(),
    ] {
        fs::write(&file, &data).unwrap();
        reject(dir, RUN, "", "storage");
        reject(dir, INSTALL, EXAMPLE, "storage");
        assert_eq!(fs::read_to_string(&file).unwrap(), data);
    }
    fs::write(&file, &raw).unwrap();
    fs::set_permissions(&file, Permissions::from_mode(0o644)).unwrap();
    reject(dir, RUN, "", "storage");
    fs::set_permissions(&file, Permissions::from_mode(0o600)).unwrap();
    fs::hard_link(&file, dir.join("other")).unwrap();
    reject(dir, RUN, "", "storage");
    fs::remove_file(&file).unwrap();
    symlink(dir.join("other"), &file).unwrap();
    reject(dir, RUN, "", "storage");
    fs::remove_file(&file).unwrap();
    fs::rename(dir.join("other"), &file).unwrap();
    fs::set_permissions(&store, Permissions::from_mode(0o755)).unwrap();
    reject(dir, RUN, "", "storage");
}
