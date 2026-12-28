//! Developer experiment. Its transport cannot address a Zerus session.
use serde_json::json;
use std::{ffi::OsString, process::ExitCode};

#[cfg(target_os = "linux")]
mod lab;
#[cfg(target_os = "linux")]
mod protocol;
#[cfg(target_os = "linux")]
mod sandbox;

const HELP: &str = "hgs extension service --describe
hgs extension service LAB_DIRECTORY < request.json
Linux author lab. Use a new directory for each installation. Only synthetic
sessions and messages. See docs/extension-service-lab.md for the v1 protocol.";

pub(super) fn run(args: &[OsString]) -> ExitCode {
    if matches!(args, [cmd] if cmd=="--help" || cmd=="-h") {
        return super::author::print_output(HELP, true);
    }
    let spec = json!({
        "apiVersion":1,"kind":"service-lab","synthetic":true,
        "supported":cfg!(all(target_os="linux",any(target_arch="x86_64",target_arch="aarch64"))),
        "export":"zerus_step_v1","moduleBytes":65536,"eventBytes":8192,"guestOutputBytes":8192,
        "requestBytes":8192,"replyBytes":16384,"directory":"new on install, one installation per directory",
        "guest":{
            "signature":"(input:i32,length:i32,output:i32,capacity:i32)->i32",
            "memory":{"pages":2,"input":98304,"output":114688},
            "input":["stateLength:u32le","event:u32le","value:u32le","cursor:u32le","state:ascii-hex"],
            "events":{"init":0,"status":1,"wake":2,"receipt":3,"action":4},
            "status":{"idle":1,"busy":2,"offline":3},
            "receipt":{"accepted":1,"refused":2,"unknown":3},
            "view":{"titleBytes":80,"rows":12,"actions":4,"labelBytes":80,"valueBytes":160},
            "stateHexBytes":4096,"intentTextBytes":512,"wakeRangeMs":[10,60000],
            "example":{"state":"00","wakeMs":null,"intent":null,
                "page":{"title":"Page","rows":[{"label":"Items","value":"1"}],"actions":[{"id":1,"label":"Reset"}]},
                "tab":{"title":"Status","rows":[],"actions":[]}}
        },
        "grants":["fixture.observe/1","fixture.send/1"],
        "operations":["install","show","fixture","snapshot","observe","act","supervise","approve","reject","resume","revoke"]
    });
    if matches!(args,[cmd] if cmd=="--describe") {
        return super::author::print_output(&spec.to_string(), true);
    }
    let [directory] = args else {
        eprintln!("{HELP}");
        return ExitCode::from(2);
    };
    #[cfg(target_os = "linux")]
    if directory == "--worker-v1" {
        return sandbox::worker();
    }
    #[cfg(target_os = "linux")]
    if spec["supported"] == true {
        return match lab::request(directory.as_ref()) {
            Ok(reply) => super::author::print_output(&reply.to_string(), true),
            Err(code) => {
                eprintln!("{}", json!({"apiVersion":1,"error":code}));
                ExitCode::FAILURE
            }
        };
    }
    let _ = directory;
    eprintln!("Service lab confinement unavailable");
    ExitCode::FAILURE
}
