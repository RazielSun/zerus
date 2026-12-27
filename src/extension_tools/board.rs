//! Host-owned provider boards. Never synthesize a receipt or retry a mutation.
use super::{
    delivery::{issue, Result},
    desktop, input, publish,
};
use serde_json::{json, Value};
use std::ffi::OsString;
use zerus_extension_contract::board::{Request, MAX_BYTES as MAX, PAGE_SIZE};

const HELP: &str = "hgs extension board --describe | [--check] FILE | -\nRead a single local board request. Writes need current revisions and a fresh requestId. Read receipt on an unknown result.";

fn describe() -> Value {
    let example = json!({"api":"board.tasks/1","id":"ember.board","digest":"2b3efeb3cb486b3da0cf8ea8dcfcdce630a6acac7ebc832ea3b762de7362dd9c","packageRevision":2,"action":"list"});
    let mut create = example.clone();
    let mut receipt = example.clone();
    let request_id = "2b030000-1111-4444-aaaa-000000000001";
    create["action"] = json!("create");
    create["requestId"] = json!(request_id);
    create["revision"] = json!(0);
    create["task"] = json!("review-42");
    create["title"] = json!("Check the release notes");
    create["assignee"] = json!("Reviewer");
    receipt["action"] = json!("receipt");
    receipt["requestId"] = json!(request_id);
    json!({
        "apiVersion":1, "command":["hgs","extension","board","-"],"maxBytes":MAX,"pageSize":PAGE_SIZE,
        "check":["hgs","extension","board","--check","-"],
        "errors":{
            "invalid":"Correct path and check again. Unknown and duplicate fields are rejected.",
            "input":"Supply one bounded UTF-8 request.",
            "stale":"Read installed and list. Re-evaluate the intended change against both revisions.",
            "busy":"The store is in use. No write started. Refresh and review the current revisions.",
            "conflict":"Check the current task, binding, transition and request receipt.",
            "permissions":"Check the enabled package, its board grants and safety status.",
            "unknown":"Never replay. Look up receipt by requestId and compare task history.",
            "storage":"Check the local package store and board database. For writes inspect the receipt before any new decision."
        },
        "apis":{"board.tasks/1":"Local workspace. Omit binding.",
                "board.assigned/1":"Include binding with exact machine and conversation UUIDs on every operation. Creation links the task. This label does not prove session existence or assign an agent."},
        "required":["api","id","digest","packageRevision","action"],
        "pins":"From hgs extension installed use an enabled package id and digest and the top-level revision as packageRevision.",
        "reads":{"list":"Newest created first. Optional cursor from next.",
            "history":"Specify task. Newest event first. Optional cursor from next.",
            "watch":"Specify revision. Returns changed.",
            "events":"Specify after (initially 0). Ascending page. Continue with next or resume at revision when drained.",
            "receipt":"Specify requestId. Resolve uncertain writes without replay."},
        "writes":{"required":["task","revision","requestId"],
            "revision":"Use the board revision from list. A successful write increments it once.",
            "requestId":"A fresh canonical lowercase UUID. Never retry an unknown write. Look up receipt and inspect current state.",
            "create":["title","assignee"],"start":[],"submit":["note"],"return":["note"],"reassign":["assignee"],"accept":[]},
        "limits":{"task":"^[a-z0-9][a-z0-9_-]{0,63}$","title":160,"assignee":60,"note":500,
            "text":"Trimmed nonempty text. Only notes may contain line breaks."},
        "workflow":"create → todo, start → working (new attempt), submit → review, return → todo, accept → accepted (final). Reassign unfinished tasks to a different label and reset to todo.",
        "authority":"Local host records only. No native Tasks, model, session messages, team operation or authenticated actor roles.",
        "example":example,"examples":{"create":create,"receipt":receipt,
            "receiptEvent":{"action":"create","task":"review-42","requestId":request_id,"revision":1,"attempt":0,"assignee":"Reviewer"},
            "replace":"Example pins and UUIDs are placeholders. Use installed, list and a fresh requestId for every new decision."}
    })
}

pub(super) fn run(args: &[OsString]) -> Result<String> {
    let (path, check) = match args {
        [one] if one == "--describe" => return Ok(describe().to_string()),
        [one] if one == "--help" || one == "-h" => return Ok(HELP.into()),
        [one] if one != "--check" => (one, false),
        [flag, path] if flag == "--check" => (path, true),
        _ => return Err(issue("usage", HELP)),
    };
    let text = if path == "-" {
        input::read(std::io::stdin().lock(), MAX).ok()
    } else {
        publish::local(path, false)
            .ok()
            .and_then(|p| publish::read_bounded(&p, MAX))
    }
    .ok_or_else(|| {
        issue(
            "input",
            "Supply one UTF-8 request on stdin or in a regular local file (8 KiB maximum).",
        )
    })?;
    let request = Request::parse(&text).map_err(|why| {
        let mut failure = issue("invalid", why.hint);
        failure["path"] = json!(why.path);
        failure
    })?;
    if check {
        return Ok(
            json!({"apiVersion":1,"valid":true,"checked":"syntax","action":request.action,
            "api":request.api,"applied":false})
            .to_string(),
        );
    }
    // Preserve the original JSON for strict duplicate-field checks by the host.
    desktop::dispatch(json!({"action":"board","text":text})).map(|r| r.to_string())
}

pub(super) fn confirms(request: &Value, response: &Value) -> bool {
    let Some(text) = request["text"].as_str() else {
        return false;
    };
    let Ok(req) = serde_json::from_str::<Value>(text) else {
        return false;
    };
    if response["kind"] != "zerus-board"
        || response.get("error").is_some()
        || ![
            "api",
            "id",
            "digest",
            "action",
            "packageRevision",
            "binding",
            "task",
            "requestId",
        ]
        .iter()
        .all(|k| req.get(*k) == response.get(*k))
    {
        return false;
    }
    let Some(rev) = response["revision"].as_u64().filter(|n| *n < 1 << 53) else {
        return false;
    };
    let next = response.get("next");
    let older =
        |n: u64| n > 0 && n <= rev && req["cursor"].as_u64().is_none_or(|cursor| n < cursor);
    let valid_receipt = |event: &Value| {
        event["task"].as_str().is_some_and(|s| !s.is_empty())
            && matches!(
                event["action"].as_str(),
                Some("create" | "start" | "submit" | "return" | "accept" | "reassign")
            )
            && event["attempt"].as_u64().is_some_and(|n| n <= rev)
            && event["assignee"].as_str().is_some_and(|s| !s.is_empty())
            && event["requestId"]
                .as_str()
                .is_some_and(zerus_extension_contract::board::uuid)
    };
    match req["action"].as_str() {
        Some("list") => response["tasks"].as_array().is_some_and(|p| {
            p.len() <= PAGE_SIZE
                && next.is_none_or(|v| p.len() == PAGE_SIZE && v.as_u64().is_some_and(older))
                && p.iter().all(|t| {
                    t["task"].is_string()
                        && t["title"].is_string()
                        && t["assignee"].is_string()
                        && t["attempt"].is_u64()
                        && matches!(
                            t["status"].as_str(),
                            Some("todo" | "working" | "review" | "accepted")
                        )
                        && (req.get("binding").is_none() || t["binding"] == req["binding"])
                })
        }),
        Some("history" | "events") => response["events"].as_array().is_some_and(|p| {
            let history = req["action"] == "history";
            let mut last = if history {
                req["cursor"].as_u64().unwrap_or(rev + 1)
            } else {
                req["after"].as_u64().unwrap_or(0)
            };
            p.len() <= PAGE_SIZE
                && p.iter().all(|e| {
                    let Some(n) = e["revision"].as_u64() else {
                        return false;
                    };
                    let valid = valid_receipt(e)
                        && n > 0
                        && n <= rev
                        && if history {
                            n < last && e["task"] == req["task"]
                        } else {
                            n > last
                        };
                    last = n;
                    valid
                })
                && next.is_none_or(|v| p.len() == PAGE_SIZE && *v == last)
        }),
        Some("watch") => response["changed"] == json!(req["revision"].as_u64() != Some(rev)),
        Some("receipt") => {
            valid_receipt(&response["receipt"])
                && response["receipt"]["requestId"] == req["requestId"]
                && response["receipt"]["revision"]
                    .as_u64()
                    .is_some_and(|n| n > 0 && n <= rev)
        }
        Some("create" | "start" | "submit" | "return" | "accept" | "reassign") => {
            ["note", "assignee"]
                .iter()
                .all(|k| req.get(*k).is_none_or(|v| response["receipt"][*k] == *v))
                && valid_receipt(&response["receipt"])
                && req["revision"].as_u64().and_then(|v| v.checked_add(1)) == Some(rev)
                && response["receipt"]["revision"] == rev
                && ["requestId", "task", "action"]
                    .iter()
                    .all(|k| response["receipt"][*k] == req[*k])
        }
        _ => false,
    }
}
