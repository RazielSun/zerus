//! A single-use host worker. The board sees pins and receipts only. The local
//! launcher chooses the peer, draft file and expected digest outside the job.
use super::{
    author, board,
    delivery::{hex, issue, sha, Result},
    input, publish,
};
use serde_json::{json, Value};
use std::{ffi::OsString, time::Instant};
use uuid::Uuid;
use zerus_extension_contract::{
    board::{
        jobs::{LEASE_SECONDS, MAX_JOBS, MAX_OPEN, MAX_WORKERS, RECIPE},
        uuid, Request, MAX_BYTES as REQUEST_BYTES, MAX_REVISION,
    },
    Preview, MAX_BYTES,
};

const HELP: &str = "hgs extension runner [--remote ALIAS] --draft FILE --sha256 HEX\n\
Supply a board job claim on stdin. Use --describe for pins and outcome recovery.";

fn describe() -> Value {
    let digest = "a".repeat(64);
    let id = "134ac550-4235-466a-ad24-cd087bb7656e";
    json!({
        "apiVersion":1,"recipe":RECIPE,"command":HELP,
        "input":"Choose a trusted local draft. Pin SHA-256 of exact file bytes including newlines here and in the enqueue and claim requests.",
        "execution":"One claim, one admission, then offline compose and validation using the installed SDK. No scripts, network, checkout, signing, publication or installation by the recipe.",
        "transport":"Use a configured peer alias or omit --remote for the local board. Remote boards must be protected. Pass the board credential only in stdin token.",
        "limits":{"draftBytes":MAX_BYTES,"manifestBytes":MAX_BYTES,"stdinBytes":REQUEST_BYTES,"leaseSeconds":LEASE_SECONDS,
            "retainedPerBoard":MAX_JOBS,"openPerBoard":MAX_OPEN,"workersPerBoard":MAX_WORKERS,"openPerTask":1},
        "enqueue":{"op":"enqueue","recipe":RECIPE,"sha256":digest},
        "board":{
            "writes":"Use action job. Board revision pins the task and does not advance on job writes. The nested job revision advances on each job write and starts at 1. Supply stage, attempt and a fresh requestId for every write.",
            "reads":"Use action jobs with task. Omit revision and requestId. For a read pinned to the current attempt, also supply stage and attempt.",
            "readExamples":[{"op":"latest"},{"op":"status","id":id}],
            "leadExamples":[{"op":"cancel","id":id,"revision":3},{"op":"resolve","id":id,"revision":4}],
            "workerExamples":[{"op":"claim","id":id,"revision":1,"sha256":digest},
                {"op":"admit","id":id,"revision":2},{"op":"finish","id":id,"revision":3,"result":"passed","digest":"e".repeat(64)},
                {"op":"finish","id":id,"revision":3,"result":"failed"},{"op":"drain","id":id,"revision":4}],
            "cancel":"Cancel before admission ends the job. Once running it requests draining. Only the claiming actor confirms drain after work stops. Expiry never authorizes a retry."
        },
        "stdinExample":{"api":"board.tasks/1","id":"ember.board","digest":"b".repeat(64),
            "packageRevision":2,"task":"release","revision":2,"stage":1,"attempt":1,
            "action":"job","requestId":"c4721c71-f000-4a43-8136-1715e51d1491",
            "job":{"op":"claim","id":id,"revision":1,"sha256":digest}},
        "pins":"Replace examples with current package and board pins, exact working stage and attempt, enqueue requestId as job.id, and a fresh requestId for the claim.",
        "output":"Only a confirmed pass returns the manifest and canonical digest locally. A failed or cancelled job returns its receipt on stderr with exit 1 and discards the output.",
        "recovery":"Never repeat a mutation on unknown. Read action jobs with task and job {op:status,id}. Inspect receipts. Only the claiming actor may drain after work stops. A lead can resolve an expired lease as abandoned."
    })
}

pub(super) fn run(args: &[OsString]) -> Result<String> {
    let usage = || issue("usage", HELP);
    let (remote, args) = match args {
        [one] if one == "--describe" => return Ok(describe().to_string()),
        [one] if one == "-h" || one == "--help" => return Ok(HELP.to_owned()),
        [key, peer, rest @ ..] if key == "--remote" => {
            (Some(peer.to_str().ok_or_else(usage)?), rest)
        }
        _ => (None, args),
    };
    let [draft_flag, path, sha_flag, digest] = args else {
        return Err(usage());
    };
    let pin = digest.to_str().ok_or_else(usage)?;
    if draft_flag != "--draft" || sha_flag != "--sha256" || !hex(pin, 64) {
        return Err(usage());
    }
    let draft = publish::local(path, false)
        .ok()
        .and_then(|path| publish::read_bounded(&path, MAX_BYTES))
        .ok_or_else(|| {
            issue(
                "input",
                "Supply a regular local UTF-8 draft up to 64 KiB without links.",
            )
        })?;
    let text = input::read(std::io::stdin().lock(), REQUEST_BYTES)
        .map_err(|_| issue("input", "Supply a claim on stdin up to 8 KiB."))?;
    if remote.is_some() && Request::parse(&text).is_ok_and(|r| r.token.is_none()) {
        return Err(issue(
            "permissions",
            "Remote claims require a protected board credential in stdin token.",
        ));
    }
    execute(&text, &draft, pin, |message| {
        board::send_to(message, remote)
    })
    .map(|r| r.to_string())
}

// Use the same compose command as authors. Only the fixed, private snapshot
// crosses the SDK's file boundary. Never reopen the original after checking it.
fn build(draft: &str) -> Option<Preview> {
    let mut builder = tempfile::Builder::new();
    builder.prefix("zerus-manifest-");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        builder.permissions(std::fs::Permissions::from_mode(0o700));
    }
    let dir = builder.tempdir().ok()?;
    let path = dir.path().join("draft.json");
    std::fs::write(&path, draft).ok()?;
    let (text, compatible) = author::evaluate(&["compose".into(), path.into_os_string()]).ok()?;
    dir.close().ok()?;
    if !compatible || text.len() > MAX_BYTES {
        return None;
    }
    let preview = Preview::parse(&text).ok()?;
    preview.verify().ok()?;
    Some(preview)
}

fn unknown(request: &Value) -> Value {
    let mut error = issue(
        "unknown",
        "Do not replay. Inspect this job's status and receipts on the board.",
    );
    error["jobId"] = request["job"]["id"].clone();
    error["op"] = request["job"]["op"].clone();
    error["requestId"] = request["requestId"].clone();
    error
}

fn execute(
    text: &str,
    draft: &str,
    pin: &str,
    mut send: impl FnMut(&str) -> Result<Value>,
) -> Result<Value> {
    let invalid = || {
        issue(
            "invalid",
            "Use a fresh claim for a queued manifest/1 job with the pinned draft digest.",
        )
    };
    Request::parse(text).map_err(|_| invalid())?;
    let mut req: Value = serde_json::from_str(text).map_err(|_| invalid())?;
    let id = req["job"]["id"]
        .as_str()
        .filter(|s| uuid(s))
        .ok_or_else(invalid)?
        .to_owned();
    if req["action"] != "job"
        || req["attempt"] == 0
        || req["job"] != json!({"op":"claim","id":id,"revision":1,"sha256":pin})
    {
        return Err(invalid());
    }
    if sha(draft) != pin {
        return Err(issue(
            "digest_mismatch",
            "Review the selected local draft before claiming a job.",
        ));
    }

    // Only the original request's allowlisted fields and locally generated
    // transitions travel to the board. No response can supply a new operation.
    let mut exchange = |r: &Value| -> Result<Value> {
        let reply = send(&r.to_string()).map_err(|e| {
            let mut error = unknown(r);
            if let Some(
                code @ ("stale" | "busy" | "permissions" | "invalid" | "limit" | "conflict"),
            ) = e["error"].as_str()
            {
                error["error"] = json!(code);
                error["hint"] =
                    json!("Operation refused. Review job status and pins before any new decision.");
            }
            error
        })?;
        let job = &reply["job"];
        if reply.get("error").is_some()
            || reply["kind"] != "zerus-board"
            || ![
                "id",
                "digest",
                "api",
                "action",
                "task",
                "packageRevision",
                "binding",
                "requestId",
            ]
            .iter()
            .all(|k| reply.get(*k) == r.get(*k))
            || !reply["epoch"].as_str().is_some_and(|s| hex(s, 64))
            || r.get("epoch").is_some_and(|v| v != &reply["epoch"])
            || job["id"] != id
            || job["recipe"] != RECIPE
            || job["sha256"] != pin
            || !["task", "stage", "attempt"]
                .iter()
                .all(|k| job[*k] == r[*k])
            || (r["action"] == "job"
                && (reply["revision"] != r["revision"]
                    || job["revision"].as_u64()
                        != r["job"]["revision"].as_u64().and_then(|v| v.checked_add(1))
                    || job["requestId"] != r["requestId"]))
        {
            return Err(unknown(r));
        }
        Ok(reply)
    };
    let started = Instant::now();
    let claim = exchange(&req)?;
    if claim["job"]["state"] != "claimed"
        || !claim["job"]["leaseUntil"].is_u64()
        || !claim["actor"]
            .as_str()
            .is_some_and(|s| matches!(s, "local" | "owner") || uuid(s))
    {
        return Err(unknown(&req));
    }
    req["epoch"] = claim["epoch"].clone();
    req["job"] = json!({"op":"admit","id":id,"revision":2});
    req["requestId"] = json!(Uuid::new_v4());
    let admitted = exchange(&req)?;
    if admitted["job"]["state"] != "running"
        || admitted["actor"] != claim["actor"]
        || admitted["job"]["leaseUntil"] != claim["job"]["leaseUntil"]
        || started.elapsed().as_secs() >= LEASE_SECONDS as u64
    {
        return Err(unknown(&req));
    }
    let built = build(draft);

    // Check once for a cancellation after the recipe settles. A concurrent
    // cancellation after this check makes finish stale and cannot commit it.
    let mut status = req.clone();
    status["action"] = json!("jobs");
    status["job"] = json!({"op":"status","id":id});
    let obj = status.as_object_mut().ok_or_else(invalid)?;
    obj.remove("requestId");
    obj.remove("revision");
    let current = exchange(&status).map_err(|_| unknown(&req))?;
    let job = &current["job"];
    // Unrelated task updates can advance the board while the recipe runs.
    // Refresh only this pin, before any finish/drain attempt and only for
    // our exact admission under the same authenticated actor and epoch.
    let admission = &job["receipts"][2];
    let initial_revision = req["revision"].as_u64().ok_or_else(invalid)?;
    if current["actor"] != admitted["actor"]
        || admission["actor"] != admitted["actor"]
        || admission["requestId"] != req["requestId"]
        || admission["revision"] != 3
        || admission["state"] != "running"
        || !current["revision"]
            .as_u64()
            .is_some_and(|n| (initial_revision..=MAX_REVISION).contains(&n))
        || job["leaseUntil"] != admitted["job"]["leaseUntil"]
        || started.elapsed().as_secs() >= LEASE_SECONDS as u64
    {
        return Err(unknown(&req));
    }
    req["revision"] = current["revision"].clone();
    let result = if job["state"] == "draining" && job["revision"] == 4 {
        req["job"] = json!({"op":"drain","id":id,"revision":4});
        "cancelled"
    } else if job["state"] == "running"
        && job["revision"] == 3
        && job["requestId"] == req["requestId"]
    {
        let result = if built.is_some() { "passed" } else { "failed" };
        req["job"] = json!({"op":"finish","id":id,"revision":3,"result":result});
        if let Some(preview) = &built {
            req["job"]["digest"] = json!(preview.digest);
        }
        result
    } else {
        return Err(unknown(&req));
    };
    req["requestId"] = json!(Uuid::new_v4());
    let done = exchange(&req)?;
    if done["actor"] != admitted["actor"]
        || done["job"]["state"] != result
        || done["job"].get("digest") != req["job"].get("digest")
    {
        return Err(unknown(&req));
    }
    let mut output = json!({"apiVersion":1,"jobId":id,"requestId":req["requestId"],"state":result,
        "revision":done["job"]["revision"],"sha256":pin});
    if result == "passed" {
        let preview = built.ok_or_else(|| unknown(&req))?;
        output["manifest"] = json!(preview.manifest);
        output["digest"] = json!(preview.digest);
    } else {
        output["error"] = json!(result);
        output["hint"] =
            json!("No artifact. Inspect the job receipt and validate the approved draft locally.");
        return Err(output);
    }
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;
    const DRAFT: &str = r#"{"id":"ember.board","version":"1.0.0","contributes":[{"id":"tasks","query":"board.tasks/1"},{"id":"assigned","query":"board.assigned/1"}]}"#;

    fn claim(draft: &str) -> String {
        let mut req = describe()["stdinExample"].clone();
        req["job"]["sha256"] = json!(sha(draft));
        req["token"] = json!("c".repeat(64));
        req.to_string()
    }

    fn exercise(
        draft: &str,
        cancel: bool,
        lose_at: usize,
        edit_status: impl Fn(&mut Value),
    ) -> (Result<Value>, Vec<String>) {
        let mut ops = vec![];
        let mut admission = Value::Null;
        let result = execute(&claim(draft), draft, &sha(draft), |text| {
            assert!(!text.contains("contributes"));
            let parsed = Request::parse(text).unwrap();
            let req: Value = serde_json::from_str(text).unwrap();
            let op = req["job"]["op"].as_str().unwrap();
            ops.push(op.to_owned());
            if ops.len() == lose_at {
                return Err(json!({"error":"unknown","token":parsed.token}));
            }
            let (state, revision) = match op {
                "claim" => ("claimed", 2),
                "admit" => {
                    admission = req["requestId"].clone();
                    ("running", 3)
                }
                "status" if cancel => ("draining", 4),
                "status" => ("running", 3),
                "finish" => (req["job"]["result"].as_str().unwrap(), 4),
                "drain" => ("cancelled", 5),
                _ => panic!(),
            };
            let mut reply = req.clone();
            reply.as_object_mut().unwrap().remove("token");
            reply["epoch"] = json!("d".repeat(64));
            reply["kind"] = json!("zerus-board");
            reply["actor"] = json!("134ac550-4235-466a-ad24-cd087bb7656e");
            reply["revision"] = json!(if matches!(op, "claim" | "admit") {
                2
            } else {
                6
            });
            if matches!(op, "finish" | "drain") {
                assert_eq!(req["revision"], 6);
            }
            reply["job"] = json!({"state":state,"id":req["job"]["id"],"task":req["task"],
                "recipe":RECIPE,"revision":revision,"attempt":1,"stage":1,"sha256":sha(draft),
                "leaseUntil":1800000000,
                "requestId":if op=="status"{ &admission }else{ &req["requestId"] }});
            if op == "status" {
                reply["job"]["receipts"] = json!([{}, {}, {"actor":reply["actor"],"revision":3,"state":"running","requestId":admission}]);
                edit_status(&mut reply);
            }
            if state == "passed" {
                reply["job"]["digest"] = req["job"]["digest"].clone();
            }
            Ok(reply)
        });
        (result, ops)
    }

    #[test]
    fn only_a_confirmed_finish_releases_the_compiled_manifest() {
        let (result, ops) = exercise(DRAFT, false, 0, |_| {});
        let receipt = result.unwrap();
        assert_eq!(ops, ["claim", "admit", "status", "finish"]);
        let expected = Preview::parse(include_str!(
            "../../crates/extension-contract/examples/board.json"
        ))
        .unwrap();
        assert_eq!(receipt["manifest"], json!(expected.manifest));
        assert_eq!(receipt["digest"], expected.digest);
        assert!(!receipt.to_string().contains(&"c".repeat(64)));
        let (result, ops) = exercise(DRAFT, true, 0, |_| {});
        assert_eq!(ops, ["claim", "admit", "status", "drain"]);
        let error = result.unwrap_err();
        assert_eq!(error["state"], "cancelled");
        assert!(error.get("manifest").is_none());
        let (result, ops) = exercise("{}", false, 0, |_| {});
        assert_eq!(ops, ["claim", "admit", "status", "finish"]);
        assert_eq!(result.unwrap_err()["state"], "failed");
    }

    #[test]
    fn mismatches_stay_local_and_no_lost_reply_is_retried() {
        let error = execute(&claim(DRAFT), "{}", &sha(DRAFT), |_| panic!()).unwrap_err();
        assert_eq!(error["error"], "digest_mismatch");
        for i in 1..=4 {
            let (result, ops) = exercise(DRAFT, false, i, |_| {});
            let error = result.unwrap_err();
            assert_eq!(ops.len(), i);
            assert_eq!(error["error"], "unknown");
            assert!(error.get("manifest").is_none());
            assert!(!error.to_string().contains(&"c".repeat(64)));
        }
        for field in ["actor", "epoch", "revision"] {
            let (result, ops) = exercise(DRAFT, false, 0, |reply| reply[field] = json!(1));
            assert_eq!(result.unwrap_err()["error"], "unknown");
            assert_eq!(ops.len(), 3);
        }
        let (result, ops) = exercise(DRAFT, true, 0, |reply| {
            reply["job"]["receipts"][2]["requestId"] = json!(Uuid::new_v4())
        });
        assert_eq!(result.unwrap_err()["error"], "unknown");
        assert_eq!(ops.len(), 3);
    }
}
