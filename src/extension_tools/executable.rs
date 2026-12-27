//! Offline, single-use grants. No manifest, catalog, live session or setting
//! can request an invocation. Only the worker loads the interpreter.
use super::delivery::{issue, Result};
use serde_json::json;
use std::ffi::OsString;

#[cfg(any(target_os = "linux", target_os = "macos"))]
mod host;
#[cfg(any(target_os = "linux", target_os = "macos"))]
mod worker;

const HELP: &str =
    "hgs extension run FILE --sha256 HEX --grant teams.progress/1 --accepted N --remaining N
hgs extension run FILE --sha256 HEX --grant activity.tool-outcomes/1 --finished N --failed N
hgs extension run --describe

Linux (x86-64 or arm64) and macOS. Review the binary and pin its lowercase SHA-256.
Supply two disjoint counts (sum up to 65535). For one team phase exclude
cancelled items. For one session count successful and failed tool completions.
The module receives only these numbers. No automatic reads or installation.
Output is an unverified module metric in basis points, null for no observations.";

const MAX_BYTES: usize = 4096;
const SUPPORTED: bool = cfg!(any(
    target_os = "macos",
    all(
        target_os = "linux",
        any(target_arch = "aarch64", target_arch = "x86_64")
    )
));
const EXPORT: &str = "summarize_v1";
const TEAM: &str = "teams.progress/1";
const TOOLS: &str = "activity.tool-outcomes/1";

pub(super) fn run(args: &[OsString]) -> Result<String> {
    match args {
        [flag] if flag == "--help" || flag == "-h" => Ok(HELP.to_owned()),
        [flag] if flag == "--describe" => Ok(json!({
            "apiVersion":1, "kind":"zerus-wasm-metric",
            "supported":SUPPORTED,
            "automaticReads":false, "installable":false, "imports":[],
            "module":{"format":"wasm", "maxBytes":MAX_BYTES, "sha256Required":true,
                "export":EXPORT, "parameters":["i32","i32"], "result":"i32"},
            "grants":[
                {"id":TEAM,"flags":["--accepted","--remaining"],"scope":"one team phase, excluding cancellations"},
                {"id":TOOLS,"flags":["--finished","--failed"],"scope":"one session's disjoint tool outcomes"}
            ],
            "maxTotal":u16::MAX, "emptyResult":-1, "basisPoints":[0,10000],
            "usage":HELP
        }).to_string()),
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        _ if SUPPORTED => host::run(args),
        _ => Err(issue("unsupported", "Use Linux (x86-64 or arm64) or macOS.")),
    }
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[derive(Clone, Copy)]
struct Counts(u16, u16);

#[cfg(any(target_os = "linux", target_os = "macos"))]
impl Counts {
    fn new(a: u16, b: u16) -> Result<Self> {
        a.checked_add(b)
            .map(|_| Self(a, b))
            .ok_or_else(|| issue("counts", "The disjoint counts must total at most 65535."))
    }

    fn result(self, value: i32) -> Result<Option<u16>> {
        match (self.0 == 0 && self.1 == 0, value) {
            (true, -1) => Ok(None),
            (false, 0..=10000) => Ok(Some(value as u16)),
            _ => Err(issue(
                "result",
                "Expected basis points or -1 for no observations.",
            )),
        }
    }
}
