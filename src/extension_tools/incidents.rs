//! Helpers receive only the domain-separated bulletin. They never come from
//! the file. The two public keys are administrative inputs on every operation.
use super::{
    delivery::{hex, issue, number, sha, signature, string, Result},
    desktop, input,
};
use serde_json::{json, Value};
use std::ffi::OsString;
use zerus_extension_contract::incidents::{Bulletin, SignedBulletin, MAX_INCIDENT_BYTES};

const HELP: &str = "hgs extension incidents status
hgs extension incidents sign DRAFT --operator KEY --reviewer KEY --expect-sha256 SHA --signer PATH
hgs extension incidents seal DRAFT --operator KEY --reviewer KEY --expect-sha256 SHA --operator-signature HEX --reviewer-signature HEX
hgs extension incidents review SIGNED --operator KEY --reviewer KEY --expect-sha256 SHA --revision R
hgs extension incidents apply SIGNED --operator KEY --reviewer KEY --expect-sha256 SHA --revision R

Use hgs extension digest FILE to pin reviewed bytes. Obtain keys and the current file digest independently.
Each signer reads the same payload. Use separate custodians. Seal writes the signed JSON.
Review predicts the result without saving. Apply enrolls both keys on first use and
commits one exact journal at the reviewed package revision. Check status after any uncertain result.
A block prevents installation, replacement with the blocked copy, enabling and rollback.
Already enabled copies keep running. A clear decision needs both signatures.";

fn usage() -> Value {
    issue(
        "usage",
        "See hgs extension incidents --help for the exact command and trust requirements.",
    )
}

pub(super) fn run(args: &[OsString]) -> Result<String> {
    if matches!(args, [flag] if flag=="--help" || flag=="-h") {
        return Ok(HELP.to_owned());
    }
    if matches!(args, [cmd] if cmd=="status") {
        return Ok(desktop::dispatch(json!({"action":"incidentstatus"}))?.to_string());
    }
    let [cmd, path, o, operator, r, reviewer, h, digest, rest @ ..] = args else {
        return Err(usage());
    };
    let (operator, reviewer, digest) = (string(operator)?, string(reviewer)?, string(digest)?);
    if args.iter().any(|a| a.len() > 4096)
        || o != "--operator"
        || r != "--reviewer"
        || h != "--expect-sha256"
        || !hex(operator, 64)
        || !hex(reviewer, 64)
        || !hex(digest, 64)
        || operator == reviewer
    {
        return Err(usage());
    }
    let text = input::file(path, MAX_INCIDENT_BYTES)
        .map_err(|_| issue("input", "Supply a local incident journal up to 48 KiB."))?;
    if sha(&text) != digest {
        return Err(issue(
            "digest_mismatch",
            "Check the exact reviewed file before proceeding.",
        ));
    }
    let invalid = || {
        issue(
            "invalid",
            "Check the ordered decisions, reason, time window and both independent signatures.",
        )
    };
    let draft = || Bulletin::parse(&text).map_err(|_| invalid());
    match (string(cmd)?, rest) {
        ("sign", [s, signer]) if s == "--signer" => {
            let bytes = draft()?
                .signing_bytes(operator, reviewer)
                .map_err(|_| invalid())?;
            let sig = signature(signer, bytes)?;
            Ok(json!({"apiVersion":1,"sha256":digest,"signature":sig}).to_string())
        }
        ("seal", [a, op, b, re]) if a == "--operator-signature" && b == "--reviewer-signature" => {
            let signed = SignedBulletin {
                bulletin: draft()?,
                operator_signature: string(op)?.into(),
                reviewer_signature: string(re)?.into(),
            };
            signed.verify(operator, reviewer).map_err(|_| invalid())?;
            serde_json::to_string(&signed).map_err(|_| invalid())
        }
        (verb @ ("review" | "apply"), [flag, revision]) if flag == "--revision" => {
            let revision: u64 = number(revision)?;
            if revision >= (1u64 << 53) - 1 {
                return Err(usage());
            }
            SignedBulletin::parse(&text, operator, reviewer).map_err(|_| invalid())?;
            Ok(desktop::dispatch(
                json!({"action":"incidents","apply":verb=="apply","revision":revision,
                "operator":operator,"reviewer":reviewer,"sha256":digest,"text":text}),
            )?
            .to_string())
        }
        _ => Err(usage()),
    }
}

pub(super) fn confirms(request: &Value, reply: &Value) -> bool {
    if !super::fleet::valid_incident_reply(reply) {
        return false;
    }
    if request["action"] == "incidentstatus" {
        return reply["mode"] == "status";
    }
    if request["action"] != "incidents" || !request["apply"].is_boolean() {
        return false;
    }
    let applied = request["apply"] == true;
    let policy = &reply["incidents"];
    let Some(document) = request["text"]
        .as_str()
        .and_then(|s| serde_json::from_str::<Value>(s).ok())
    else {
        return false;
    };
    reply["mode"] == if applied { "applied" } else { "review" }
        && reply["revision"]
            .as_u64()
            .and_then(|r| r.checked_sub(u64::from(applied)))
            == request["revision"].as_u64()
        && policy["operator"] == request["operator"]
        && policy["reviewer"] == request["reviewer"]
        && policy.is_object()
        && policy["document"] == document
}
