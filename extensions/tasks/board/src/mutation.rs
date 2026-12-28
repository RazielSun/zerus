//! A board action becomes one write after the adapter reads the exact task.
//! The adapter checks identities and supplies a fresh anchor for reordering.
use crate::quick_review::{team_routed, uses_report_review};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// A task's stage on the board.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    Backlog,
    Todo,
    Done,
}

impl Stage {
    pub fn word(self) -> &'static str {
        match self {
            Self::Backlog => "backlog",
            Self::Todo => "todo",
            Self::Done => "done",
        }
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Action {
    ToBacklog,
    ToTodo,
    BackToTodo,
    Accept,
    Top,
    Reorder {
        anchor: String,
        before: bool,
    },
    /// Sends the task into a team's queue (`task target REF team TEAM`).
    SendToTeam {
        team: String,
    },
}

const CHANGED: &str = "The task changed. Nothing was changed. Refresh the task.";

/// The team's reason a queue refused the task, in its own words.
fn team_reason(error: &Value) -> String {
    if let Some(text) = error.as_str() {
        return text.to_owned();
    }
    error
        .get("message")
        .and_then(Value::as_str)
        .filter(|text| !text.is_empty())
        .unwrap_or("The team refused the task.")
        .to_owned()
}
const UNCONFIRMED: &str = "Task change unconfirmed. Refresh the task before changing it again.";

/// A decision for one task. The transport carries out only this operation.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Write<'a> {
    Stage(Stage),
    Top,
    Reorder { anchor: &'a str, before: bool },
    SendToTeam { team: &'a str },
}

pub fn check_stage(stage: &str) -> Result<(), String> {
    if !crate::STAGES.contains(&stage) {
        return Err(CHANGED.into());
    }
    Ok(())
}

pub fn check_writable(detail: &Value, stage: &str) -> Result<(), String> {
    if detail["stage"].as_str() != Some(stage) || detail["writable"] == false {
        return Err(CHANGED.into());
    }
    Ok(())
}

impl Action {
    pub fn resolve(&self, detail: &Value, expected_stage: &str) -> Result<Write<'_>, String> {
        check_writable(detail, expected_stage)?;
        match (self, expected_stage) {
            (Self::ToBacklog, "todo") => Ok(Write::Stage(Stage::Backlog)),
            (Self::ToTodo, "backlog") => Ok(Write::Stage(Stage::Todo)),
            (Self::BackToTodo, "review" | "done")
                if !team_routed(detail) && detail["quick_review_status"] != "unresolved" =>
            {
                Ok(Write::Stage(Stage::Todo))
            }
            (Self::Accept, "review") if !uses_report_review(detail) => {
                Ok(Write::Stage(Stage::Done))
            }
            (Self::Top, "todo") => Ok(Write::Top),
            (Self::SendToTeam { team }, "todo" | "backlog") if !team.is_empty() => {
                Ok(Write::SendToTeam { team })
            }
            (Self::Reorder { anchor, before }, _) if detail["uuid"] != anchor.as_str() => {
                check_stage(expected_stage)?;
                Ok(Write::Reorder {
                    anchor,
                    before: *before,
                })
            }
            _ => Err(CHANGED.into()),
        }
    }
}

impl Write<'_> {
    pub fn check_receipt(
        self,
        project: &str,
        task: &str,
        previous_stage: &str,
        receipt: &Map<String, Value>,
    ) -> Result<(), String> {
        if let Self::SendToTeam { team } = self {
            if receipt.get("task_exists").and_then(Value::as_bool) != Some(true) {
                return Err(UNCONFIRMED.into());
            }
            let queue = receipt.get("team").ok_or(UNCONFIRMED)?;
            if queue["id"].as_str() != Some(team) {
                return Err(UNCONFIRMED.into());
            }
            if let Some(error) = queue.get("error").filter(|error| !error.is_null()) {
                return Err(team_reason(error));
            }
            return Ok(());
        }

        let result_stage = match self {
            Self::Stage(stage) => stage.word(),
            _ => previous_stage,
        };
        let returned = receipt.get("task").ok_or(UNCONFIRMED)?;
        if returned["uuid"].as_str() != Some(task)
            || returned["project"].as_str() != Some(project)
            || returned["stage"].as_str() != Some(result_stage)
        {
            return Err(UNCONFIRMED.into());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_a_current_ordinary_review_can_transition_to_done() {
        let mut detail = json!({"uuid":"t", "stage":"review", "writable":true});
        let write = Action::Accept.resolve(&detail, "review").unwrap();
        assert_eq!(write, Write::Stage(Stage::Done));
        let receipt = json!({"task": {"uuid":"t", "project":"p", "stage":"done"}});
        assert!(write
            .check_receipt("p", "t", "review", receipt.as_object().unwrap())
            .is_ok());
        assert!(write
            .check_receipt("p", "u", "review", receipt.as_object().unwrap())
            .is_err());
        assert!(Action::Accept.resolve(&detail, "active").is_err());
        detail["quick_review_status"] = json!("ready");
        assert!(Action::Accept.resolve(&detail, "review").is_err());
        detail["team_invalid"] = json!(true);
        assert!(Action::BackToTodo.resolve(&detail, "review").is_err());
    }
}
