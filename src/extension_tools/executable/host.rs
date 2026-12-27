use super::{issue, worker, Counts, Result, HELP, MAX_BYTES, METRICS, TEAM, TOOLS};
use crate::extension_tools::delivery::{hex, number};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::ffi::{OsStr, OsString};
use std::fs::OpenOptions;
use std::io::Read;
use std::os::unix::fs::OpenOptionsExt;
use std::time::{Duration, Instant};
use zerus_client_core::{
    actions::{Exit, Invocation},
    run::run_isolated_limited,
};

const WORKER: &str = "--metric-worker-v1";
const CHECK: &str = "--metric-check-v1";
const TIMEOUT: Duration = Duration::from_secs(2);

fn usage() -> Value {
    issue("usage", HELP)
}

fn unavailable() -> Value {
    issue(
        "worker",
        "The isolated metric worker was unavailable or returned an incomplete result.",
    )
}

pub(super) fn read(path: &OsStr) -> Result<Vec<u8>> {
    let bad = || {
        issue(
            "input",
            "Use a regular Wasm file of 8 to 4096 bytes without a symlink.",
        )
    };
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NONBLOCK | libc::O_NOFOLLOW | libc::O_NOCTTY)
        .open(path)
        .map_err(|_| bad())?;
    let meta = file.metadata().map_err(|_| bad())?;
    if !meta.is_file() || !(8..=MAX_BYTES as u64).contains(&meta.len()) {
        return Err(bad());
    }
    let mut bytes = Vec::new();
    file.take(MAX_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| bad())?;
    if bytes.len() as u64 != meta.len() {
        return Err(bad());
    }
    Ok(bytes)
}

pub(super) fn check_digest(bytes: &[u8], digest: &str) -> Result<()> {
    if format!("{:x}", Sha256::digest(bytes)) != digest {
        return Err(issue("digest", "Module differs from the reviewed bytes."));
    }
    Ok(())
}

pub(super) fn run(args: &[OsString]) -> Result<String> {
    let [path, pin, digest, flag, grant, rest @ ..] = args else {
        return Err(usage());
    };
    let digest = digest.to_str().filter(|v| hex(v, 64)).ok_or_else(usage)?;
    if pin != "--sha256" || flag != "--grant" {
        return Err(usage());
    }
    let grant = grant.to_str().ok_or_else(usage)?;
    if (path == WORKER || path == CHECK) && rest.is_empty() && matches!(grant, TEAM | TOOLS) {
        return worker::receive(digest, path == CHECK);
    }
    let counts = inputs(grant, rest)?;
    let bytes = read(path)?;
    Ok(measure(grant, digest, bytes, counts)?.to_string())
}

pub(super) fn inputs(grant: &str, rest: &[OsString]) -> Result<Counts> {
    let (first, second) = match grant {
        TEAM => ("--accepted", "--remaining"),
        TOOLS => ("--finished", "--failed"),
        _ => {
            return Err(issue(
                "grant",
                "Select one supported aggregate grant for this run.",
            ))
        }
    };
    let [left, a, right, b] = rest else {
        return Err(usage());
    };
    if left != first || right != second {
        return Err(usage());
    }
    Counts::new(
        number(a).map_err(|_| usage())?,
        number(b).map_err(|_| usage())?,
    )
}

pub(super) fn measure(grant: &str, digest: &str, bytes: Vec<u8>, counts: Counts) -> Result<Value> {
    let line = invoke(grant, digest, bytes, Some(counts))?;
    let value = std::str::from_utf8(&line)
        .ok()
        .and_then(|s| s.strip_suffix('\n'))
        .and_then(|s| s.parse::<i32>().ok())
        .ok_or_else(unavailable)?;
    if format!("{value}\n").as_bytes() != line {
        return Err(unavailable());
    }
    Ok(json!({
        "apiVersion":1,"kind":METRICS,"sha256":digest,"grant":grant,
        "basisPoints":counts.result(value)?,"source":"module"
    }))
}

pub(super) fn validate(grant: &str, digest: &str, bytes: Vec<u8>) -> Result<()> {
    if invoke(grant, digest, bytes, None)? != b"ok\n" {
        return Err(unavailable());
    }
    Ok(())
}

fn invoke(
    grant: &str,
    digest: &str,
    mut bytes: Vec<u8>,
    inputs: Option<Counts>,
) -> Result<Vec<u8>> {
    check_digest(&bytes, digest)?;
    super::package::admit_module(digest)?;
    // This single-use process runs no other services. Require ownership of
    // the child wait before using the bounded helper's PID-based cleanup.
    // SAFETY: sigaction with a null action reads the current disposition.
    let mut action: libc::sigaction = unsafe { std::mem::zeroed() };
    if unsafe { libc::sigaction(libc::SIGCHLD, std::ptr::null(), &mut action) } != 0
        || action.sa_sigaction == libc::SIG_IGN
        || action.sa_flags & libc::SA_NOCLDWAIT != 0
    {
        return Err(unavailable());
    }
    // On Linux re-execute this image even during an installation upgrade.
    #[cfg(target_os = "linux")]
    let exe = {
        crate::self_exec::ensure().map_err(|_| unavailable())?;
        std::path::PathBuf::from("/proc/self/exe")
    };
    #[cfg(target_os = "macos")]
    let exe = crate::self_exec::current().map_err(|_| unavailable())?;
    let counts = inputs.unwrap_or(Counts(0, 0));
    bytes.extend(counts.0.to_le_bytes());
    bytes.extend(counts.1.to_le_bytes());
    let request = Invocation {
        args: [
            "extension",
            "run",
            if inputs.is_some() { WORKER } else { CHECK },
            "--sha256",
            digest,
            "--grant",
            grant,
        ]
        .map(str::to_owned)
        .into(),
        stdin: Some(bytes),
        timeout: TIMEOUT,
        request_id: None,
    };
    let start = Instant::now();
    let reply = run_isolated_limited(&exe, &request, &[], 6);
    if start.elapsed() >= TIMEOUT || matches!(reply, Ok(Exit::TimedOut)) {
        return Err(issue(
            "timeout",
            "The metric did not finish in two seconds.",
        ));
    }
    match reply {
        Ok(Exit::Code {
            code: 0,
            stdout,
            stderr,
        }) if stderr.is_empty() => Ok(stdout),
        Ok(Exit::Code {
            code: 1, stderr, ..
        }) => {
            // Map only known failures. No worker-supplied diagnostic text,
            // paths, or guest data may enter the public response.
            let error = serde_json::from_str::<Value>(&stderr).unwrap_or_default();
            Err(match error["error"].as_str() {
                Some("module") => issue(
                    "module",
                    "Use a valid integer Wasm module within the documented limits.",
                ),
                Some("abi") => issue(
                    "abi",
                    "Export only summarize_v1(i32, i32) -> i32 and import nothing.",
                ),
                Some("fuel") => issue("fuel", "The module exceeded its instruction budget."),
                Some("trap") => issue("trap", "The module trapped during execution."),
                Some("result") => issue("result", "The module returned an invalid metric."),
                _ => unavailable(),
            })
        }
        _ => Err(unavailable()),
    }
}
