//! Flat, closed job protocol shared by request linting, host and worker.
use super::{invalid, uuid, Action, Invalid, Request};
use serde::Deserialize;
use serde_json::Value;

pub const RECIPE: &str = "manifest/1";
pub const LEASE_SECONDS: i64 = 120;
pub const MAX_JOBS: i64 = 256;
pub const MAX_OPEN: i64 = 32;
pub const MAX_WORKERS: i64 = 4;

#[derive(Debug, Deserialize, PartialEq, Eq, Clone, Copy)]
#[serde(rename_all = "lowercase")]
pub enum Op {
    Enqueue,
    Claim,
    Admit,
    Finish,
    Cancel,
    Drain,
    Resolve,
    Status,
    Latest,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Command {
    pub op: Op,
    pub id: Option<String>,
    pub revision: Option<u64>,
    pub recipe: Option<String>,
    pub sha256: Option<String>,
    pub result: Option<String>,
    pub digest: Option<String>,
}

pub fn command(req: &Request) -> Result<Command, Invalid> {
    let bad = || {
        invalid(
            "$.job",
            "Supply the documented job operation, pins and fields only.",
        )
    };
    use Op::*;
    let raw = req.job.as_ref().ok_or_else(bad)?;
    if raw
        .as_object()
        .is_none_or(|o| o.values().any(Value::is_null))
    {
        return Err(bad());
    }
    let cmd: Command = serde_json::from_value(raw.clone()).map_err(|_| bad())?;
    let op = cmd.op;
    let hex = |s: &str| {
        s.len() == 64
            && s.bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
    };
    if req.action
        != (if matches!(op, Status | Latest) {
            Action::Jobs
        } else {
            Action::Job
        })
        || cmd.id.is_none() != matches!(op, Enqueue | Latest)
        || cmd.id.as_deref().is_some_and(|id| !uuid(id))
        || cmd.revision.is_none() != matches!(op, Enqueue | Status | Latest)
        || cmd.revision.is_some_and(|r| !(1..=5).contains(&r))
        || cmd.recipe.as_deref() != (op == Enqueue).then_some(RECIPE)
        || cmd.sha256.is_some() != matches!(op, Enqueue | Claim)
        || cmd.sha256.as_deref().is_some_and(|h| !hex(h))
        || cmd.result.is_some() != (op == Finish)
        || cmd
            .result
            .as_deref()
            .is_some_and(|s| !matches!(s, "passed" | "failed"))
        || cmd.digest.is_some() != (cmd.result.as_deref() == Some("passed"))
        || cmd.digest.as_deref().is_some_and(|h| !hex(h))
    {
        return Err(bad());
    }
    Ok(cmd)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn host_job_protocol_rejects_programs_credentials_and_ambiguous_pins() {
        let id = "134ac550-4235-466a-ad24-cd087bb7656e";
        let pin = "d".repeat(64);
        let mut req = json!({"api":"board.tasks/1","id":"ember.board","digest":pin,
            "packageRevision":2,"task":"release","revision":2,"stage":1,"attempt":1,
            "action":"job","requestId":"c4721c71-f000-4a43-8136-1715e51d1491",
            "job":{"op":"enqueue","recipe":RECIPE,"sha256":pin}});
        let valid = req.to_string();
        Request::parse(&valid).unwrap();
        assert!(Request::parse(
            &valid.replace("\"op\":\"enqueue\"", "\"op\":\"claim\",\"op\":\"enqueue\"")
        )
        .is_err());
        for job in [
            json!({"op":"enqueue","recipe":RECIPE,"sha256":pin,"command":"run"}),
            json!({"op":"enqueue","recipe":RECIPE,"sha256":pin,"file":"draft"}),
            json!({"op":"enqueue","recipe":RECIPE,"sha256":pin,"token":pin}),
            json!({"op":"enqueue","recipe":RECIPE,"sha256":pin,"revision":null}),
            json!({"op":"enqueue","recipe":"manifest/2","sha256":pin}),
            json!({"op":"claim","id":id,"revision":0,"sha256":pin}),
            json!({"op":"claim","id":id,"revision":1,"sha256":"D".repeat(64)}),
            json!({"op":"claim","id":id,"revision":1,"sha256":[pin]}),
            json!({"op":"claim","id":"task","revision":1,"sha256":pin}),
            json!({"op":"finish","id":id,"revision":3,"result":"passed"}),
            json!({"op":"finish","id":id,"revision":3,"result":"failed","digest":pin}),
            json!({"op":"latest"}),
            json!({"op":"status","id":id}),
        ] {
            req["job"] = job;
            assert!(Request::parse(&req.to_string()).is_err());
        }
    }
}
