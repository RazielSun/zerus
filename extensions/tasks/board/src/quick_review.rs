//! Ordinary task review rules and bounded renderer data.
use crate::canonical_uuid;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

const REPORT_BYTES: usize = 512;
const DETAIL_BYTES: usize = 1024;

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Assignee {
    pub machine: String,
    pub session_id: String,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Disposition {
    Ready {
        evidence: String,
    },
    Check {
        criterion: String,
        assignee: Assignee,
    },
    Rework {
        defect: String,
    },
    Parked {
        reopen_when: String,
    },
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ReportGuard {
    pub history_revision: String,
    pub report_id: String,
}

impl ReportGuard {
    pub fn valid(&self) -> bool {
        valid_revision(&self.history_revision) && valid_report(&self.report_id)
    }

    pub fn matches(&self, task: &Value) -> bool {
        self.valid()
            && task["stage"] == "review"
            && task["review_report_id"] == self.report_id
            && task["history_revision"] == self.history_revision
            && !team_routed(task)
    }
}

pub fn valid_revision(revision: &str) -> bool {
    revision.len() == 64
        && revision
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
}

fn visible(text: &str) -> bool {
    !text.chars().any(|ch| {
        ch.is_control() || matches!(ch, '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
    })
}
fn detail(text: &str) -> bool {
    !text.trim().is_empty()
        && text.len() <= DETAIL_BYTES
        && !text.chars().any(|ch| {
            (ch.is_control() && !matches!(ch, '\n' | '\t'))
                || matches!(ch, '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        })
}
pub fn valid_report(report: &str) -> bool {
    !report.is_empty()
        && report.len() <= REPORT_BYTES
        && visible(report)
        && !report.chars().any(char::is_whitespace)
}

impl Disposition {
    pub fn valid(&self) -> bool {
        match self {
            Self::Ready { evidence } => detail(evidence),
            Self::Check {
                criterion,
                assignee,
            } => {
                detail(criterion)
                    && canonical_uuid(&assignee.machine)
                    && assignee.session_id.len() <= 200
                    && assignee
                        .session_id
                        .split_once(':')
                        .is_some_and(|(kind, id)| {
                            valid_report(id)
                                && (kind == "run_id" || kind == "launch_id" && canonical_uuid(id))
                        })
            }
            Self::Rework { defect } => detail(defect),
            Self::Parked { reopen_when } => detail(reopen_when),
        }
    }
}

pub fn team_routed(task: &Value) -> bool {
    !task["team"].is_null()
        || task["team_invalid"] == true
        || task["review_lane"] == "team"
        || task["quick_review_status"] == "team"
}

pub fn uses_report_review(task: &Value) -> bool {
    task["stage"] == "review"
        && (team_routed(task)
            || task["quick_review_status"]
                .as_str()
                .is_some_and(ordinary_status))
}

pub(crate) fn ordinary_status(status: &str) -> bool {
    matches!(
        status,
        "unresolved" | "unclassified" | "ready" | "check" | "rework" | "parked"
    )
}

/// Native reads may resolve the assignee's display name and host. Keep these
/// hints out of the typed write request and compare only the immutable key.
pub fn read_disposition(value: &Value) -> Option<Disposition> {
    let mut raw = value.clone();
    if let Some(assignee) = raw.get_mut("assignee").and_then(Value::as_object_mut) {
        assignee.remove("session");
        assignee.remove("host");
        assignee.remove("resolved");
    }
    serde_json::from_value::<Disposition>(raw)
        .ok()
        .filter(Disposition::valid)
}

fn present_disposition(raw: &Value) -> Option<Value> {
    let mut shown = serde_json::to_value(read_disposition(raw)?).ok()?;
    if raw["kind"] == "check" {
        let good_hint = |key| {
            raw["assignee"][key]
                .as_str()
                .filter(|hint| !hint.is_empty() && hint.len() <= 200 && visible(hint))
        };
        if let Some(session) = good_hint("session") {
            shown["assignee"]["session"] = json!(session);
            if let Some(host) = good_hint("host") {
                shown["assignee"]["host"] = json!(host);
            }
        }
    }
    Some(shown)
}

pub fn present_history(entry: &mut Map<String, Value>) {
    let Some(raw) = entry.remove("quick_review") else {
        return;
    };
    if entry.get("kind").and_then(Value::as_str) != Some("quick_review") {
        return;
    }
    let Some(report) = raw["report_id"].as_str().filter(|id| valid_report(id)) else {
        return;
    };
    if let Some(disposition) = present_disposition(&raw["disposition"]) {
        entry.insert(
            "quick_review".into(),
            json!({ "report_id": report, "disposition": disposition }),
        );
    }
}

pub(crate) fn present(task: &mut Map<String, Value>, eligible: bool, team: bool) {
    let status = task.remove("quick_review_status");
    let report = task.remove("review_report_id");
    let raw_disposition = task.remove("quick_review").filter(|v| !v.is_null());
    let Some(status) = status.as_ref().and_then(Value::as_str) else {
        return;
    };
    if team {
        if status == "team" {
            task.insert("quick_review_status".into(), json!(status));
        }
        return;
    }
    if !ordinary_status(status) {
        return;
    }
    task.insert("quick_review_status".into(), json!(status));
    if !eligible || status == "unresolved" {
        return;
    }
    let Some(report) = report.filter(|id| id.as_str().is_some_and(valid_report)) else {
        return;
    };
    let disposition = raw_disposition.as_ref().and_then(present_disposition);
    if status == "unclassified" {
        if raw_disposition.is_some() {
            return;
        }
    } else if disposition
        .as_ref()
        .is_none_or(|value| value["kind"] != status)
    {
        return;
    }
    task.insert("review_report_id".into(), report);
    if let Some(disposition) = disposition {
        task.insert("quick_review".into(), disposition);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const REPORT: &str = "pilot:report@2";

    #[test]
    fn history_outcomes_keep_their_exact_report_and_only_bounded_public_fields() {
        let mut entry = json!({"kind":"quick_review","quick_review":{
            "report_id":REPORT,"supersedes":["old"],"detail":"unprojected",
            "disposition":{"kind":"parked","reopen_when":"Review the next report."}
        }});
        present_history(entry.as_object_mut().unwrap());
        assert_eq!(
            entry["quick_review"],
            json!({
                "report_id":REPORT,"disposition":{"kind":"parked","reopen_when":"Review the next report."}
            })
        );
        entry["kind"] = json!("report");
        present_history(entry.as_object_mut().unwrap());
        assert!(entry.get("quick_review").is_none());
    }
}
