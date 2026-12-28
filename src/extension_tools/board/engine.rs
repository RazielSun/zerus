//! Offline discovery and response admission for protected engine operations.
use super::{json, uuid, Value, PAGE_SIZE};
use zerus_extension_contract::{
    board::engine::{task_id, Command},
    Engine, Workflow,
};

pub(super) fn describe() -> Value {
    json!({
        "api":"team.engine/1","starter":["hgs","extension","create","ember.studio","studio"],
        "scope":"Use the board.tasks/1 workspace and normal installation pins. Protect it before writing. Tokens belong only in private stdin.",
        "reads":{"plan":"Read workflow, engine, scheduled, revision and plan.tasks and plan.members. Stage and attempt start at 1 on assignment.",
          "journal":"Use after:0, then next. Read until next equals revision. Only team events, not ordinary board tasks. Pin epoch on resume.",
          "receipt":"Use requestId after any lost response, never resubmit. An event records its command and actor without credentials."},
        "write":"Use action engine, revision from plan, fresh requestId and an engine object with op and the fields listed below. Lead except start and submit.",
        "operations":{"staff":["memberId","roles"],"create":["task","title","dependsOn"],"edit":["task","dependsOn"],
        "assign":["task","memberId"],"tick":[],"schedule":["enabled"],"start":["task","attempt"],"submit":["task","attempt","note"],
        "accept":["task","attempt"],"return":["task","attempt","note"],"cancel":["task"],"restart":["task"],"archive":[]},
        "limits":{"tasks":32,"members":32,"dependsOn":8,"roles":Engine::ROLES,"strategies":Engine::strategies(),"views":Engine::KINDS},
        "staff":"Use a granted member ID and one or both roles. Empty roles releases the member. Prior developers cannot review the same task.",
        "dispatch":"Create tasks after their prerequisites exist. Tick assigns eligible stages. Assign selects a specific eligible worker for a custom planner. Only the assigned token can start and submit.",
        "schedule":"Explicit opt-in to host-managed assignment in the desktop. Package store changes pause it. No shell, model access or session launch.",
        "nativeHandoff":{
            "surface":"desktop-owner","boardCommand":false,"role":"developer","status":"assigned",
            "titleMaxBytes":512,"requiresConfirmation":true,
            "effect":"The local owner can create a separate project task in a native team. The team chooses its worker. Board state and credentials stay separate.",
            "recovery":"Extensions > More > Team handoffs. Check the original result. Never resubmit or infer acceptance from the board.",
            "teamResult":{
                "api":"team.result/1","path":"plan.tasks[].teamResult","optional":true,
                "access":"The owner separately confirms sharing. Only leads and the assigned developer may read the snapshot through the CLI.",
                "fields":{"state":["waiting","pending","in_progress","reported","accepted","cancelled"],
                    "report":"Boolean. A verified report exists for this handout. This does not imply acceptance.",
                    "checkedAt":"Unix milliseconds at the last shared check."},
                "refresh":"Read plan explicitly. Sharing does not advance the board revision or journal. An absent field conveys no status.",
                "effect":"Informational only. No worker identity or report text. Never advance the board automatically."
            }
        },
        "lifecycle":"Accept advances a stage. Return follows the pinned rules. Restart requires escalation. Archive clears a settled plan, keeping the journal and reserving old IDs.",
        "example":{"action":"engine","engine":{"op":"create","task":"check","title":"Review","dependsOn":[]}}
    })
}

pub(super) fn receipt(r: &Value) -> bool {
    let Ok(cmd) = serde_json::from_value::<Command>(r["command"].clone()) else {
        return false;
    };
    if cmd.validate().is_err()
        || !super::digest(&r["digest"])
        || r["action"] != "engine"
        || r["op"] != r["command"]["op"]
        || r.get("task") != r["command"].get("task")
        || !r["requestId"].as_str().is_some_and(uuid)
        || !r["actor"].as_str().is_some_and(|s| s == "owner" || uuid(s))
        || !r["background"].is_boolean()
        || r["background"] == true && r["op"] != "tick"
    {
        return false;
    }
    if matches!(cmd, Command::Tick {} | Command::Assign { .. }) {
        return r["assignments"].as_array().is_some_and(|rows| {
            let mut ids = std::collections::BTreeSet::new();
            let mut workers = std::collections::BTreeSet::new();
            let exact = match &cmd {
                Command::Assign { task, member_id } => {
                    rows.len() == 1 && rows[0]["task"] == *task && rows[0]["memberId"] == *member_id
                }
                _ => true,
            };
            exact
                && rows.len() <= 32
                && rows.iter().all(|row| {
                    row["task"]
                        .as_str()
                        .is_some_and(|id| task_id(id) && ids.insert(id))
                        && row["memberId"]
                            .as_str()
                            .is_some_and(|id| uuid(id) && workers.insert(id))
                        && row["attempt"].as_u64().is_some_and(|n| n > 0)
                        && row["stage"].as_u64().is_some_and(|n| (1..=12).contains(&n))
                })
        });
    }
    r.get("assignments").is_none()
}

fn shared_result(reply: &Value, task: &Value) -> bool {
    let Some(result) = task.get("teamResult") else {
        return true;
    };
    reply["protected"] == true
        && (reply["role"] == "lead"
            || (reply["role"] == "member" && reply["actor"] == task["memberId"]))
        && task["memberId"].as_str().is_some_and(uuid)
        && task["role"] == "developer"
        && matches!(task["status"].as_str(), Some("assigned" | "working"))
        && task["attempt"].as_u64().is_some_and(|n| n > 0)
        && result.as_object().is_some_and(|obj| obj.len() == 3)
        && matches!(
            result["state"].as_str(),
            Some("waiting" | "pending" | "in_progress" | "reported" | "accepted" | "cancelled")
        )
        && result["report"].is_boolean()
        && result["checkedAt"]
            .as_u64()
            .is_some_and(|n| (1..=8_640_000_000_000_000).contains(&n))
}

fn plan(r: &Value) -> bool {
    let Ok(workflow) = serde_json::from_value::<Workflow>(r["workflow"].clone()) else {
        return false;
    };
    let Ok(engine) = serde_json::from_value::<Engine>(r["engine"].clone()) else {
        return false;
    };
    engine.validate(&workflow).is_ok()
        && r["scheduled"].is_boolean()
        && r["plan"]["tasks"].as_array().is_some_and(|tasks| {
            tasks.len() <= 32
                && tasks.iter().all(|t| {
                    shared_result(r, t)
                        && t["id"].as_str().is_some_and(task_id)
                        && t["title"].is_string()
                        && t["attempt"].is_u64()
                        && t["dependsOn"].as_array().is_some_and(|deps| {
                            deps.len() <= 8 && deps.iter().all(|d| d.as_str().is_some_and(task_id))
                        })
                        && t["role"]
                            .as_str()
                            .is_some_and(|role| Engine::ROLES.contains(&role))
                        && t["stage"].as_u64().is_some_and(|n| (1..=12).contains(&n))
                        && matches!(
                            t["status"].as_str(),
                            Some(
                                "blocked"
                                    | "ready"
                                    | "vacant"
                                    | "assigned"
                                    | "working"
                                    | "review"
                                    | "escalated"
                                    | "accepted"
                                    | "cancelled"
                            )
                        )
                })
        })
        && r["plan"]["members"].as_array().is_some_and(|members| {
            members.len() <= 32
                && members
                    .iter()
                    .all(|m| m["memberId"].as_str().is_some_and(uuid) && m.get("token").is_none())
        })
}

pub(super) fn confirms(req: &Value, r: &Value, rev: u64) -> bool {
    match req["action"].as_str() {
        Some("plan") => plan(r),
        Some("journal") if r["protected"] == true => {
            let Some(mut last) = req["after"].as_u64().filter(|n| *n <= rev) else {
                return false;
            };
            let Some(events) = r["events"].as_array().filter(|v| v.len() <= PAGE_SIZE) else {
                return false;
            };
            for e in events {
                let Some(n) = e["revision"].as_u64().filter(|n| *n > last && *n <= rev) else {
                    return false;
                };
                if !receipt(e) {
                    return false;
                }
                last = n;
            }
            r["next"] == if events.len() == PAGE_SIZE { last } else { rev }
        }
        Some("engine") => {
            let x = &r["receipt"];
            r["protected"] == true
                && req["revision"].as_u64().and_then(|n| n.checked_add(1)) == Some(rev)
                && x["revision"] == rev
                && x["requestId"] == req["requestId"]
                && x["actor"] == r["actor"]
                && x["digest"] == r["digest"]
                && x["background"] == false
                && x["assignments"].as_array().is_none_or(|rows| {
                    rows.iter().all(|row| {
                        r["plan"]["tasks"].as_array().is_some_and(|tasks| {
                            tasks.iter().any(|t| {
                                t["status"] == "assigned"
                                    && t["id"] == row["task"]
                                    && ["memberId", "attempt", "stage"]
                                        .iter()
                                        .all(|k| t[*k] == row[*k])
                            })
                        })
                    })
                })
                && x["command"] == req["engine"]
                && receipt(x)
                && plan(r)
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_handoff_is_discoverable_but_has_no_board_command() {
        let guide = describe();
        let handoff = &guide["nativeHandoff"];
        assert_eq!(handoff["boardCommand"], false);
        assert_eq!(handoff["requiresConfirmation"], true);
        assert_eq!(handoff["role"], "developer");
        assert_eq!(handoff["teamResult"]["api"], "team.result/1");
        assert!(guide["operations"].get("handoff").is_none());
        assert!(serde_json::from_value::<Command>(json!({"op":"handoff"})).is_err());
    }

    #[test]
    fn shared_status_is_optional_closed_and_scoped_to_the_assignment() {
        let id = "00000000-1111-4444-aaaa-000000000001";
        let member = json!({"protected":true,"actor":id,"role":"member"});
        let lead =
            json!({"protected":true,"actor":"00000000-1111-4444-aaaa-000000000002","role":"lead"});
        let task = json!({"memberId":id,"status":"working","role":"developer","attempt":1,
                          "teamResult":{"state":"reported","report":true,"checkedAt":42}});
        assert!(shared_result(&member, &task));
        assert!(shared_result(&lead, &task));
        assert!(shared_result(&lead, &json!({})));
        let mut other = lead.clone();
        other["role"] = json!("member");
        assert!(!shared_result(&other, &task));
        for (key, bad) in [
            ("report", json!("yes")),
            ("state", json!("done")),
            ("checkedAt", json!(0)),
            ("worker", json!(id)),
        ] {
            let mut changed = task.clone();
            changed["teamResult"][key] = bad;
            assert!(!shared_result(&member, &changed));
        }
        for (key, bad) in [
            ("role", json!("reviewer")),
            ("status", json!("cancelled")),
            ("attempt", json!(0)),
        ] {
            let mut changed = task.clone();
            changed[key] = bad;
            assert!(!shared_result(&lead, &changed));
        }
    }

    #[test]
    fn assignment_receipt_requires_the_selected_worker_exactly_once() {
        let id = "00000000-1111-4444-aaaa-000000000001";
        let a = json!({"task":"review","memberId":id,"attempt":1,"stage":1});
        let mut r = json!({"background":false,"digest":"a".repeat(64),"requestId":id,"actor":"owner","action":"engine","task":"review","op":"assign",
            "command":{"op":"assign","task":"review","memberId":id},"assignments":[a]});
        assert!(receipt(&r));
        for rows in [
            json!([]),
            json!([a, a]),
            json!([{"task":"other","memberId":id,"attempt":1,"stage":1}]),
        ] {
            r["assignments"] = rows;
            assert!(!receipt(&r));
        }
    }
}
