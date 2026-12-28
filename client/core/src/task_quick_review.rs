//! Report-bound ordinary task review commands.
use crate::task_view::quick_review::{read_disposition, valid_report, valid_revision};
pub use crate::task_view::quick_review::{Assignee, Disposition, ReportGuard};
use crate::{creation::canonical_uuid, tasks::valid_project, tasks_write::TaskCall};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Change {
    Set {
        history_revision: String,
        report_id: String,
        disposition: Disposition,
    },
    Accept {
        history_revision: String,
        report_id: String,
    },
}

impl Change {
    fn report(&self) -> (&str, &str) {
        match self {
            Self::Set {
                history_revision,
                report_id,
                ..
            }
            | Self::Accept {
                history_revision,
                report_id,
            } => (history_revision, report_id),
        }
    }

    pub fn call(&self, project: &str, task: &str) -> Result<TaskCall, String> {
        let (revision, report) = self.report();
        if !valid_project(project)
            || !canonical_uuid(task)
            || !valid_revision(revision)
            || !valid_report(report)
            || matches!(self, Self::Set { disposition, .. } if !disposition.valid())
        {
            return Err("Invalid quick review request.".into());
        }
        Ok(TaskCall {
            args: ["quick-review", task, "--project", project, "--json"]
                .map(str::to_owned)
                .into(),
            input: serde_json::to_string(self).map_err(|err| err.to_string())?,
        })
    }

    pub fn check_reply(
        &self,
        reply: &Map<String, Value>,
        project: &str,
        task: &str,
    ) -> Result<(), String> {
        let saved = reply.get("task").unwrap_or(&Value::Null);
        let matches = match self {
            Self::Set {
                disposition,
                report_id,
                ..
            } => {
                reply.get("op") == Some(&json!("set"))
                    && saved["stage"] == "review"
                    && saved["review_report_id"] == report_id.as_str()
                    && read_disposition(&saved["quick_review"]).as_ref() == Some(disposition)
            }
            Self::Accept { .. } => {
                reply.get("op") == Some(&json!("accept")) && saved["stage"] == "done"
            }
        };
        if !matches
            || reply.get("report_id").and_then(Value::as_str) != Some(self.report().1)
            || reply.get("task_uuid").and_then(Value::as_str) != Some(task)
            || reply.get("project_uuid").and_then(Value::as_str) != Some(project)
            || saved["uuid"] != task
            || saved["project"] != project
        {
            return Err("The review outcome could not be verified. Refresh the task.".into());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PROJECT: &str = "pilot";
    const TASK: &str = "11111111-1111-4111-8111-111111111111";
    const REPORT: &str = "pilot:report@2";

    #[test]
    fn a_named_assignee_is_presented_but_never_becomes_write_authority() {
        let disposition = Disposition::Check {
            criterion: "Verify this response\nagainst the logs.".into(),
            assignee: Assignee {
                machine: TASK.into(),
                session_id: "run_id:candidate".into(),
            },
        };
        let change = Change::Set {
            history_revision: "a".repeat(64),
            report_id: REPORT.into(),
            disposition: disposition.clone(),
        };
        let call = change.call(PROJECT, TASK).unwrap();
        assert_eq!(
            call.args,
            ["quick-review", TASK, "--project", PROJECT, "--json"]
        );
        let input: Value = serde_json::from_str(&call.input).unwrap();
        assert_eq!(
            input["disposition"]["assignee"],
            json!({
                "machine": TASK, "session_id": "run_id:candidate"
            })
        );
        let mut result = json!({
            "task_uuid": TASK, "project_uuid": PROJECT, "report_id": REPORT, "op": "set",
            "task": { "uuid": TASK, "project": PROJECT, "stage": "review",
                "review_report_id": REPORT, "quick_review_status": "check", "quick_review": disposition }
        });
        result["task"]["quick_review"]["assignee"]["session"] = json!("codex/reviewer");
        result["task"]["quick_review"]["assignee"]["host"] = json!("arch");
        assert!(change
            .check_reply(result.as_object().unwrap(), PROJECT, TASK)
            .is_ok());
        assert!(serde_json::from_value::<Change>(json!({
            "op": "set", "history_revision": "a".repeat(64), "report_id": REPORT,
            "disposition": result["task"]["quick_review"]
        }))
        .is_err());
        result["task"]["history_revision"] = json!("a".repeat(64));
        crate::task_view::present_review(result["task"].as_object_mut().unwrap());
        assert_eq!(
            result["task"]["quick_review"]["assignee"]["session"],
            "codex/reviewer"
        );
        result["task"]["quick_review"]["assignee"]["session_id"] = json!("run_id:different");
        assert!(change
            .check_reply(result.as_object().unwrap(), PROJECT, TASK)
            .is_err());
    }

    #[test]
    fn exact_reports_are_only_actionable_with_matching_native_status() {
        for (status, disposition, team, actionable) in [
            (
                "ready",
                json!({"kind":"ready","evidence":"Existing proof"}),
                false,
                true,
            ),
            ("unclassified", Value::Null, false, true),
            (
                "unclassified",
                json!({"kind":"ready","evidence":"Prior report"}),
                false,
                false,
            ),
            ("unresolved", Value::Null, false, false),
            (
                "ready",
                json!({"kind":"parked","reopen_when":"Fresh repro"}),
                false,
                false,
            ),
            (
                "team",
                json!({"kind":"ready","evidence":"Team proof"}),
                true,
                false,
            ),
        ] {
            let mut task = json!({"quick_review_status":status,"quick_review":disposition,"review_report_id":REPORT});
            task["stage"] = json!("review");
            task["history_revision"] = json!("a".repeat(64));
            if team {
                task["review_lane"] = json!("team");
            }
            crate::task_view::present_review(task.as_object_mut().unwrap());
            assert_eq!(task["review_report_id"] == REPORT, actionable);
        }
        let accept = Change::Accept {
            history_revision: "a".repeat(64),
            report_id: REPORT.into(),
        };
        let mut reply = json!({
            "task_uuid":TASK, "project_uuid":PROJECT, "report_id":REPORT, "op":"accept",
            "task":{"uuid":TASK,"project":PROJECT,"stage":"done"}
        });
        assert!(accept
            .check_reply(reply.as_object().unwrap(), PROJECT, TASK)
            .is_ok());
        reply["report_id"] = json!("different-report");
        assert!(accept
            .check_reply(reply.as_object().unwrap(), PROJECT, TASK)
            .is_err());
    }
}
