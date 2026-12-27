//! Offline, single-use grants. A stored package still requires an explicit
//! invocation with its current pin. Only the worker loads the interpreter.
use super::delivery::{issue, Result};
use serde_json::json;
use std::ffi::OsString;

#[cfg(any(target_os = "linux", target_os = "macos"))]
mod host;
#[cfg(any(target_os = "linux", target_os = "macos"))]
mod package;
#[cfg(any(target_os = "linux", target_os = "macos"))]
mod worker;

const HELP: &str =
    "hgs extension run FILE --sha256 HEX --grant teams.progress/1 --accepted N --remaining N
hgs extension run FILE --sha256 HEX --grant activity.tool-outcomes/1 --finished N --failed N
hgs extension run --describe
hgs extension wasm --help     for packaged metrics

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
const METRICS: &str = "zerus-wasm-metric";
const MAX_PACKAGE: usize = 8 * 1024;
const MAX_INSTALLED: usize = 32;
const MAX_RELEASES: usize = 32;
const MAX_CATALOG: usize = 256 * 1024;
const CATALOG: &str = "zerus-wasm-catalog";
const PACKAGE_HELP: &str = "hgs extension wasm --describe
hgs extension wasm catalog [list|--describe]
hgs extension wasm catalog install ID --digest HEX --revision N
hgs extension wasm catalog update ID --digest HEX --revision N --current OLD
hgs extension wasm catalog publish FILE --digest HEX --sha256 HEX --title TITLE
hgs extension wasm catalog withdraw ID --digest HEX
hgs extension wasm catalog revoke --sha256 HEX
hgs extension wasm catalog check FILE
hgs extension wasm pack ID VERSION FILE --sha256 HEX --grant GRANT
hgs extension wasm check FILE
hgs extension wasm list
hgs extension wasm install FILE ID --digest HEX --revision N
hgs extension wasm update FILE ID --digest HEX --revision N --current OLD
hgs extension wasm enable|disable|remove ID --digest HEX --revision N
hgs extension wasm run ID --digest HEX --grant teams.progress/1 --accepted N --remaining N
hgs extension wasm run ID --digest HEX --grant activity.tool-outcomes/1 --finished N --failed N

Catalog publish, withdraw and revoke print a proposed build snapshot for review.
Check it before inclusion. These commands do not change a running catalog.
Linux (x86-64 or arm64) and macOS. Pack reads a reviewed raw Wasm file.
Use - for package JSON from stdin. Check returns the canonical package digest.
Compare it with a trusted pin. Use the store revision from list. Review any
changed grant. Install and update leave the metric disabled. Each run takes
two explicit counts. Packages have no automatic reads or background actions.";

fn grants() -> serde_json::Value {
    json!([
        {"id":TEAM,"flags":["--accepted","--remaining"],"scope":"one team phase, excluding cancellations"},
        {"id":TOOLS,"flags":["--finished","--failed"],"scope":"one session's disjoint tool outcomes"}
    ])
}

fn catalog_spec() -> serde_json::Value {
    json!({
        "apiVersion":1,"kind":CATALOG,"source":"embedded","supported":SUPPORTED,
        "maxReleases":MAX_RELEASES,"maxBytes":MAX_CATALOG,"automaticRuns":false,
        "states":["available","older","withdrawn","revoked"],
        "withdrawn":"package digest","revoked":"raw module sha256",
        "reviewLink":"zerus://extension/wasm?id=ID&digest=HEX",
        "candidateOutput":["publish","withdraw","revoke"],
        "commands":{
            "list":[],"install":["ID","--digest","HEX","--revision","N"],
            "update":["ID","--digest","HEX","--revision","N","--current","OLD"],
            "check":["FILE"],"withdraw":["ID","--digest","HEX"],"revoke":["--sha256","HEX"],
            "publish":["FILE","--digest","HEX","--sha256","HEX","--title","TITLE"]
        }
    })
}

pub(super) fn packages(args: &[OsString]) -> Result<String> {
    match args {
        [flag] if flag == "--help" || flag == "-h" => Ok(PACKAGE_HELP.to_owned()),
        [cmd,flag] if cmd=="catalog" && flag=="--describe" => Ok(catalog_spec().to_string()),
        [flag] if flag == "--describe" => Ok(json!({
            "apiVersion":1, "kind":METRICS, "supported":SUPPORTED,
            "offline":true, "automaticReads":false, "automaticRuns":false,
            "installEnabled":false, "updateEnabled":false,
            "maxInstalled":MAX_INSTALLED, "maxPackageBytes":MAX_PACKAGE,
            "catalog":catalog_spec(),
            "package":{"schema":1,"kind":METRICS,
                "fields":["schema","kind","id","version","grant","sha256","wasm"],
                "id":"publisher.name, lowercase extension ID, excluding studio, zerus and review",
                "version":"three canonical decimal u32 components, higher on update",
                "sha256":"lowercase SHA-256 of raw module bytes",
                "wasm":"padded standard base64, no whitespace",
                "digest":"lowercase SHA-256 of compact JSON in fields order without a final newline"},
            "module":{"describe":["hgs","extension","run","--describe"],"maxBytes":MAX_BYTES},
            "grants":grants(), "maxTotal":u16::MAX,
            "commands":{
                "pack":["ID","VERSION","FILE","--sha256","HEX","--grant","GRANT"],
                "check":["FILE"],"list":[],
                "install":["FILE","ID","--digest","HEX","--revision","N"],
                "update":["FILE","ID","--digest","HEX","--revision","N","--current","OLD"],
                "enable":["ID","--digest","HEX","--revision","N"],
                "disable":["ID","--digest","HEX","--revision","N"],
                "remove":["ID","--digest","HEX","--revision","N"],
                "run":["ID","--digest","HEX","--grant","GRANT","FIRST_FLAG","N","SECOND_FLAG","N"]
            },
            "usage":PACKAGE_HELP
        }).to_string()),
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        _ if SUPPORTED => package::dispatch(args),
        _ => Err(issue("unsupported", "Use Linux (x86-64 or arm64) or macOS.")),
    }
}

pub(super) fn run(args: &[OsString]) -> Result<String> {
    match args {
        [flag] if flag == "--help" || flag == "-h" => Ok(HELP.to_owned()),
        [flag] if flag == "--describe" => Ok(json!({
            "apiVersion":1, "kind":METRICS,
            "supported":SUPPORTED,
            "localPackages":{"describe":["hgs","extension","wasm","--describe"]},
            "automaticReads":false, "installable":false, "imports":[],
            "module":{"format":"wasm", "maxBytes":MAX_BYTES, "sha256Required":true,
                "export":EXPORT, "parameters":["i32","i32"], "result":"i32"},
            "grants":grants(),
            "maxTotal":u16::MAX, "emptyResult":-1, "basisPoints":[0,10000],
            "usage":HELP
        })
        .to_string()),
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        _ if SUPPORTED => host::run(args),
        _ => Err(issue(
            "unsupported",
            "Use Linux (x86-64 or arm64) or macOS.",
        )),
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
