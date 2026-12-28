//! A package may route a reviewed task, never authorize an action. This
//! evaluator has no I/O. It takes the policy captured when the task was born.
use super::Action;
use crate::{Error, Workflow};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Process {
    pub workflow: Workflow,
    pub round: u32,
    pub escalated: bool,
}

/// The event's stage and round describe the decision, even if it sent work
/// to another stage. Keep the outcome for receipts and offline history.
#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Transition {
    pub round: u32,
    pub next_round: u32,
    pub next_stage: u32,
    pub escalated: bool,
}

impl Process {
    pub fn new(workflow: Workflow) -> Self {
        Self {
            workflow,
            round: 1,
            escalated: false,
        }
    }

    pub fn matches(&self, task: &Value) -> bool {
        let w = &self.workflow;
        w.validate().is_ok()
            && (1..=w.max_rounds).contains(&self.round)
            && (!self.escalated || (self.round == w.max_rounds && task["status"] == "review"))
            && (task["status"] != "accepted" || task["stage"] == w.stages.len())
            && task["stage"]
                .as_u64()
                .is_some_and(|s| (1..=w.stages.len() as u64).contains(&s))
            && task["stages"].as_array().is_some_and(|names| {
                names
                    .iter()
                    .map(Value::as_str)
                    .eq(w.stages.iter().map(|s| Some(s.id.as_str())))
            })
    }

    /// Validate the complete projection, including the association between
    /// the task's stage list and the pinned policy. Legacy tasks have none.
    pub fn from_task(task: &Value) -> Result<Option<Self>, Error> {
        if ["workflow", "round", "escalated"]
            .iter()
            .all(|k| task.get(k).is_none())
        {
            return Ok(None);
        }
        let state: Self = serde_json::from_value(json!({
            "workflow":task["workflow"],"round":task["round"],"escalated":task["escalated"]
        }))
        .map_err(|_| Error::Invalid)?;
        if !state.matches(task) || json!(state.workflow) != task["workflow"] {
            return Err(Error::Invalid);
        }
        Ok(Some(state))
    }

    /// The caller checks role, task status, attempt, revision and any live
    /// jobs. Only an explicit reassignment can resume an exhausted review.
    pub fn route(&mut self, stage: u32, action: Action) -> Result<Transition, Error> {
        let w = &self.workflow;
        w.validate()?;
        let index = stage.checked_sub(1).ok_or(Error::Invalid)? as usize;
        let spec = w.stages.get(index).ok_or(Error::Invalid)?;
        let round = self.round;
        if !(1..=w.max_rounds).contains(&round) || self.escalated && round != w.max_rounds {
            return Err(Error::Invalid);
        }
        let next_stage = match action {
            Action::Link | Action::Unlink => stage,
            Action::Reassign if self.escalated => {
                self.escalated = false;
                self.round = 1;
                1
            }
            _ if self.escalated => return Err(Error::Invalid),
            Action::Return if round == w.max_rounds => {
                self.escalated = true;
                stage
            }
            Action::Return => {
                self.round += 1;
                let target = w.stages[..=index]
                    .iter()
                    .position(|s| s.id == spec.on_return);
                target.ok_or(Error::Invalid)? as u32 + 1
            }
            Action::Accept if index + 1 < w.stages.len() => stage + 1,
            Action::Create | Action::Start | Action::Submit | Action::Reassign | Action::Accept => {
                stage
            }
            _ => return Err(Error::Invalid),
        };
        Ok(Transition {
            round,
            next_round: self.round,
            next_stage,
            escalated: self.escalated,
        })
    }
}
