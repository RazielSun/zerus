//! Review a single decision against independently supplied task and evidence
//! pins. No live reads, request identity, command execution or submission.
use super::{
    delivery::{issue, number, string, Result},
    input, package_identity, publish,
};
use serde::Deserialize;
use serde_json::json;
use std::ffi::OsString;
use zerus_team_plan::{id_problem, name_problem};

const API: &str = "teams.proposal/1";
const LIMIT: usize = 8192;
const MAX_REASON: usize = 2048;
const HELP: &str = "hgs extension propose FILE --provider ID --task LOCAL_ID --team UUID --revision N --node N --generation N
hgs extension propose --describe
Read one teams.proposal/1 decision from FILE or - and print a preview only.
Select the provider and local task independently. Use the current team, revision,
node and generation from hgs team evidence. Never forward a preview as a request.";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Proposal {
    api: String,
    provider: String,
    task: String,
    team: String,
    revision: u64,
    node: u32,
    generation: u32,
    decision: Decision,
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "lowercase", deny_unknown_fields)]
enum Decision {
    Accept { reason: String },
    Return { reason: String },
    Reassign { member: String, reason: String },
}

fn describe() -> String {
    json!({
        "api":API, "usage":HELP, "limitBytes":LIMIT, "maxReasonBytes":MAX_REASON,
        "liveReads":false, "writes":false, "requiresReview":true,
        "actions":{"accept":["reason"],"return":["reason"],"reassign":["member","reason"]},
        "example":{
            "api":API,"provider":"ember.dispatch","task":"check-9",
            "team":"38af942d-1248-4e15-8d28-9d8dbcf61f46","revision":42,"node":7,"generation":2,
            "decision":{"action":"return","reason":"Add coverage for the empty queue."}
        }
    })
    .to_string()
}

pub(super) fn run(args: &[OsString]) -> Result<String> {
    let usage = || issue("usage", HELP);
    if let [flag] = args {
        if flag == "--help" || flag == "-h" {
            return Ok(HELP.to_owned());
        }
        if flag == "--describe" {
            return Ok(describe());
        }
    }
    let [path, p, provider, t, task, k, team, r, revision, n, node, g, generation] = args else {
        return Err(usage());
    };
    if p != "--provider"
        || t != "--task"
        || k != "--team"
        || r != "--revision"
        || n != "--node"
        || g != "--generation"
    {
        return Err(usage());
    }
    let provider = string(provider).map_err(|_| usage())?;
    let task = string(task).map_err(|_| usage())?;
    let team = string(team).map_err(|_| usage())?;
    let revision: u64 = number(revision).map_err(|_| usage())?;
    let node: u32 = number(node).map_err(|_| usage())?;
    let generation: u32 = number(generation).map_err(|_| usage())?;
    package_identity(provider)?;
    if id_problem(task, "task").is_some()
        || !uuid::Uuid::parse_str(team).is_ok_and(|id| !id.is_nil() && id.to_string() == team)
        || !(1..=i64::MAX as u64).contains(&revision)
        || node == 0
        || generation == 0
    {
        return Err(usage());
    }
    let text = if path == "-" {
        input::read(std::io::stdin().lock(), LIMIT).ok()
    } else {
        publish::local(path, false)
            .ok()
            .and_then(|path| publish::read_bounded(&path, LIMIT))
    }
    .ok_or_else(|| {
        issue(
            "input",
            "Use a regular UTF-8 file without links or stdin, up to 8 KiB.",
        )
    })?;
    let invalid = || {
        issue(
            "invalid_proposal",
            "Supply one strict decision object. Check action, reason and member with --describe.",
        )
    };
    if !text.trim_start().starts_with('{') {
        return Err(invalid());
    }
    let proposal: Proposal = serde_json::from_str(&text).map_err(|_| invalid())?;
    if proposal.api != API {
        return Err(issue("unsupported_api", "Use teams.proposal/1."));
    }
    if proposal.provider != provider || proposal.task != task {
        return Err(issue(
            "source_mismatch",
            "Check the selected provider and its local task ID.",
        ));
    }
    if proposal.team != team
        || proposal.revision != revision
        || proposal.node != node
        || proposal.generation != generation
    {
        return Err(issue(
            "stale_reference",
            "Refresh the evidence and regenerate the proposal.",
        ));
    }

    // Build the native fields from pins and an explicit allowlist. Generation
    // and the explanation for accept are review evidence only.
    let mut fields = json!({"team":team,"expected_revision":revision,"node":node});
    let (action, reason) = match proposal.decision {
        Decision::Accept { reason } => ("accept", reason),
        Decision::Return { reason } => ("return", reason),
        Decision::Reassign { member, reason } => {
            if id_problem(&member, "member").is_some() {
                return Err(invalid());
            }
            fields["member"] = json!(member);
            ("reassign", reason)
        }
    };
    if reason.trim().is_empty() || name_problem(&reason, "reason", MAX_REASON).is_some() {
        return Err(invalid());
    }
    if action != "accept" {
        fields["reason"] = json!(reason);
    }
    Ok(json!({
        "apiVersion":1,"kind":"zerus-team-decision-preview","api":API,
        "requiresReview":true,"submitted":false,
        "provider":provider,"task":task,"generation":generation,"reason":reason,
        "candidate":{"command":["hgs","team",action],"fields":fields}
    })
    .to_string())
}
