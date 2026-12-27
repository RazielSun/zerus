//! Exercise the real aggregate worker. No live profile, publisher or network.
#![cfg(any(
    target_os = "macos",
    all(
        target_os = "linux",
        any(target_arch = "aarch64", target_arch = "x86_64")
    )
))]
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::fs;
use std::os::unix::fs::symlink;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Command, Output};

const TEAM: &str = "teams.progress/1";
const TOOLS: &str = "activity.tool-outcomes/1";

fn cmd(dir: &Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_hgs"));
    command
        .env_clear()
        .env("HOME", dir)
        .current_dir(dir)
        .args(["extension", "run"]);
    command
}

fn result(output: Output, success: bool) -> Value {
    assert_eq!(output.status.success(), success, "{output:?}");
    let bytes = if success {
        assert!(output.stderr.is_empty(), "{output:?}");
        output.stdout
    } else {
        assert!(output.stdout.is_empty(), "{output:?}");
        output.stderr
    };
    serde_json::from_slice(&bytes).unwrap()
}

fn run(binary: &[u8], grant: &str, a: &str, b: &str, success: bool) -> Value {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    fs::write(dir.join("metric.wasm"), binary).unwrap();
    let digest = format!("{:x}", Sha256::digest(binary));
    let flags = if grant == TOOLS {
        ["--finished", a, "--failed", b]
    } else {
        ["--accepted", a, "--remaining", b]
    };
    let reply = result(
        cmd(dir)
            .args(["metric.wasm", "--sha256", &digest, "--grant", grant])
            .args(flags)
            .output()
            .unwrap(),
        success,
    );
    assert_eq!(fs::read_dir(dir).unwrap().count(), 1);
    if success {
        assert_eq!(reply["grant"], grant);
        assert_eq!(reply["sha256"], digest);
        assert_eq!(reply["source"], "module");
    }
    reply
}

#[test]
fn explicit_reviewed_counts_support_teams_and_tool_outcomes() {
    let tmp = tempfile::tempdir().unwrap();
    let api = result(cmd(tmp.path()).arg("--describe").output().unwrap(), true);
    assert_eq!(api["grants"][0]["id"], TEAM);
    assert_eq!(api["grants"][1]["id"], TOOLS);
    assert_eq!(api["automaticReads"], false);
    assert_eq!(api["imports"], json!([]));
    let progress =
        wat::parse_str(include_str!("../examples/extensions/team-progress.wat")).unwrap();
    let doc = fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("docs/executable-extensions.md"),
    )
    .unwrap();
    let hex_example = doc
        .split("\"\"\"")
        .nth(1)
        .unwrap()
        .split_whitespace()
        .collect::<String>();
    assert_eq!(hex::encode(&progress), hex_example);
    assert!(doc.contains(&format!("{:x}", Sha256::digest(&progress))));
    for (a, b, score) in [
        ("3", "1", json!(7500)),
        ("0", "0", Value::Null),
        ("0", "1", json!(0)),
        ("65535", "0", json!(10000)),
        ("2", "1", json!(6667)),
    ] {
        assert_eq!(run(&progress, TEAM, a, b, true)["basisPoints"], score);
    }
    let failure = wat::parse_str(include_str!(
        "../crates/extension-wasm-lab/examples/batch-watch.wat"
    ))
    .unwrap();
    assert_eq!(run(&failure, TOOLS, "17", "3", true)["basisPoints"], 1500);
}

#[test]
fn reject_missing_or_ambiguous_authority_and_bad_counts() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let binary = wat::parse_str(include_str!("../examples/extensions/team-progress.wat")).unwrap();
    fs::write(dir.join("bin"), &binary).unwrap();
    symlink("bin", dir.join("link")).unwrap();
    let digest = format!("{:x}", Sha256::digest(&binary));
    let wrong = "0".repeat(64);
    for args in [
        vec!["bin"],
        vec!["bin", "--sha256", &digest],
        vec![
            "bin",
            "--sha256",
            &digest,
            "--grant",
            TEAM,
            "--finished",
            "1",
            "--failed",
            "2",
        ],
        vec![
            "bin",
            "--sha256",
            &digest,
            "--grant",
            TEAM,
            "--accepted",
            "1",
            "--remaining",
            "2",
            "--grant",
            TOOLS,
        ],
    ] {
        assert_eq!(
            result(cmd(dir).args(args).output().unwrap(), false)["error"],
            "usage"
        );
    }
    for (path, pin, code) in [
        ("bin", &wrong, "digest"),
        ("link", &digest, "input"),
        (".", &digest, "input"),
    ] {
        assert_eq!(
            result(
                cmd(dir)
                    .args([
                        path,
                        "--sha256",
                        pin,
                        "--grant",
                        TEAM,
                        "--accepted",
                        "1",
                        "--remaining",
                        "2"
                    ])
                    .output()
                    .unwrap(),
                false
            )["error"],
            code
        );
    }
    assert_eq!(
        run(&binary, "teams.control/1", "1", "1", false)["error"],
        "grant"
    );
    assert_eq!(run(&binary, TEAM, "65535", "1", false)["error"], "counts");
    for invalid in ["01", "+1", "-1", "1.5", "65536"] {
        assert_eq!(run(&binary, TEAM, invalid, "1", false)["error"], "usage");
    }
    for len in [7, 4097] {
        assert_eq!(run(&vec![0; len], TEAM, "1", "1", false)["error"], "input");
    }
}

fn module(declarations: &str, body: &str) -> Vec<u8> {
    wat::parse_str(format!(
        r#"(module {declarations}
            (func (export "summarize_v1") (param i32 i32) (result i32) {body}))"#
    ))
    .unwrap()
}

#[test]
fn deny_imports_start_extra_exports_memory_tables_floats_and_wrong_signatures() {
    for decl in [
        r#"(import "wasi_snapshot_preview1" "fd_write" (func))"#,
        r#"(import "host" "run" (func))"#,
        r#"(func (export "extra"))"#,
    ] {
        assert_eq!(
            run(&module(decl, "i32.const 0"), TEAM, "1", "1", false)["error"],
            "abi"
        );
    }
    let bad = wat::parse_str(r#"(module (func (export "summarize_v1") (param i32)))"#).unwrap();
    assert_eq!(run(&bad, TEAM, "1", "1", false)["error"], "abi");
    for decl in [
        "(func $start) (start $start)",
        "(memory 1)",
        "(table 1 funcref)",
        "(global f32 (f32.const 1))",
    ] {
        assert_eq!(
            run(&module(decl, "i32.const 0"), TEAM, "1", "1", false)["error"],
            "module"
        );
    }
    assert_eq!(run(&[0; 8], TEAM, "1", "1", false)["error"], "module");
}

#[test]
fn budget_traps_and_invalid_outputs_never_produce_a_metric() {
    for (body, error) in [
        ("(loop br 0) unreachable", "fuel"),
        ("unreachable", "trap"),
        ("i32.const 10001", "result"),
        ("i32.const -1", "result"),
    ] {
        assert_eq!(
            run(&module("", body), TEAM, "1", "1", false)["error"],
            error
        );
    }
    assert_eq!(
        run(&module("", "i32.const 0"), TEAM, "0", "0", false)["error"],
        "result"
    );
}

#[test]
fn a_desktop_handle_cannot_reach_the_worker_or_block_a_metric() {
    use std::os::fd::AsRawFd;

    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let handle = fs::File::open(dir).unwrap();
    let fd = handle.as_raw_fd();
    assert!(fd > 2);
    let binary = module("", "i32.const 6000");
    fs::write(dir.join("bin"), &binary).unwrap();
    let digest = format!("{:x}", Sha256::digest(&binary));
    let mut command = cmd(dir);
    command.args([
        "bin",
        "--sha256",
        &digest,
        "--grant",
        TEAM,
        "--accepted",
        "3",
        "--remaining",
        "2",
    ]);
    // SAFETY: simulate a toolkit handle only in the disposable CLI child.
    // The real worker rejects any extra handle before parsing the module.
    unsafe {
        command.pre_exec(move || {
            if libc::fcntl(fd, libc::F_SETFD, 0) < 0 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        });
    }
    assert_eq!(result(command.output().unwrap(), true)["basisPoints"], 6000);
    assert!(handle.metadata().unwrap().is_dir());
}

#[test]
fn refuses_a_parent_that_cannot_reap_its_worker() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let binary = module("", "i32.const 0");
    fs::write(dir.join("bin"), &binary).unwrap();
    let digest = format!("{:x}", Sha256::digest(&binary));
    let mut command = cmd(dir);
    command.args([
        "bin",
        "--sha256",
        &digest,
        "--grant",
        TEAM,
        "--accepted",
        "1",
        "--remaining",
        "2",
    ]);
    // SAFETY: this disposable child changes only its own signal disposition.
    unsafe {
        command.pre_exec(|| {
            let mut action: libc::sigaction = std::mem::zeroed();
            action.sa_sigaction = libc::SIG_IGN;
            if libc::sigemptyset(&mut action.sa_mask) != 0
                || libc::sigaction(libc::SIGCHLD, &action, std::ptr::null_mut()) != 0
            {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        });
    }
    assert_eq!(result(command.output().unwrap(), false)["error"], "worker");
}
