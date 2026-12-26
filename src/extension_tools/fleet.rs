//! Compatibility for scripts that already compare offline package snapshots.
//! Desktop extension settings operate only on the current computer.
mod compare;
use super::{
    delivery::{hex, issue, number, string, Result},
    desktop, publish,
};
use compare::{label, MAX_FLEET_BYTES, MAX_PROFILE_BYTES};
use serde_json::{json, Value};
use std::ffi::{OsStr, OsString};
use std::time::{SystemTime, UNIX_EPOCH};
use zerus_extension_contract::{incidents::verified_at, valid_publisher_key};

const HELP: &str = include_str!("../agent_guide/extension-fleet.md");

fn usage() -> Value {
    issue(
        "usage",
        "See hgs extension fleet --help for the offline report format.",
    )
}

fn error(code: &str) -> Value {
    let hint = match code {
        "input" => "Use a bounded, regular UTF-8 file without links.",
        "clock" => "Check the reporting computer clock.",
        "fleet" => "Check the fleet schema, device labels, publisher pins and limits.",
        "unsupported" => "Use a desktop that reports current and rollback incident decisions.",
        "digest_mismatch" => "The inputs changed. Restart at page 1.",
        "profile" => "Use a single exported schema 2 profile with exact package references.",
        "group" => "Select an existing pilot group with 1 to 16 clients.",
        _ => return usage(),
    };
    issue(code, hint)
}

fn read(path: &OsStr, limit: usize) -> Result<String> {
    publish::local(path, false)
        .ok()
        .and_then(|path| publish::read_bounded(&path, limit))
        .ok_or_else(|| error("input"))
}

pub(super) fn valid_incident_reply(reply: &Value) -> bool {
    compare::valid_incident_reply(reply, valid_publisher_key, verified_at)
}

fn snapshot(device: &str, now: u64) -> Result<Value> {
    if !label(device) {
        return Err(usage());
    }
    let reply = desktop::dispatch(json!({"action":"incidentstatus"}))?;
    compare::snapshot(reply, device, now, valid_publisher_key, verified_at).map_err(error)
}

pub(super) fn run(args: &[OsString]) -> Result<String> {
    if args.iter().any(|a| a.len() > 4096) {
        return Err(usage());
    }
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| error("clock"))?
        .as_secs();
    let (profile, fleet, pilot, page, pin) = match args {
        [cmd] if cmd == "--help" || cmd == "-h" => return Ok(HELP.trim_end().to_owned()),
        [cmd, id] if cmd == "snapshot" => return snapshot(string(id)?, now).map(|v| v.to_string()),
        [cmd, p, f] if cmd == "compare" => (p, f, None, 1, None),
        [cmd, p, f, flag, n, hash]
            if cmd == "compare" && flag == "--page" && hex(string(hash)?, 64) =>
        {
            (p, f, None, number(n)?, Some(string(hash)?))
        }
        [cmd, p, f, group] if cmd == "plan" && label(string(group)?) => {
            (p, f, Some(string(group)?), 1, None)
        }
        _ => return Err(usage()),
    };
    compare::report(
        &read(profile, MAX_PROFILE_BYTES)?,
        &read(fleet, MAX_FLEET_BYTES)?,
        pilot,
        page,
        pin,
        now,
        valid_publisher_key,
    )
    .map_err(error)
    .map(|v| v.to_string())
}
