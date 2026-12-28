//! A declarative routing policy. The host owns all state and decisions.
use super::{label, Error, Result};
use serde::{Deserialize, Deserializer, Serialize};
use std::collections::BTreeSet;

#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Workflow {
    pub api: String,
    pub max_rounds: u32,
    pub stages: Vec<WorkflowStage>,
}

#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct WorkflowStage {
    pub id: String,
    pub on_return: String,
}

// An explicit null cannot acquire the digest of a package without a policy.
pub(super) fn present<'de, D: Deserializer<'de>>(
    input: D,
) -> std::result::Result<Option<Workflow>, D::Error> {
    Workflow::deserialize(input).map(Some)
}

impl Workflow {
    pub const API: &'static str = "board.workflow/1";
    pub const MAX_STAGES: usize = 12;
    pub const MAX_ROUNDS: u32 = 8;

    pub fn validate(&self) -> Result<()> {
        if self.api != Self::API {
            return Err(Error::Incompatible);
        }
        if self.max_rounds > Self::MAX_ROUNDS || self.stages.len() > Self::MAX_STAGES {
            return Err(Error::Limit);
        }
        if self.max_rounds == 0 || self.stages.is_empty() {
            return Err(Error::Invalid);
        }
        let mut seen = BTreeSet::new();
        for stage in &self.stages {
            // Return can repeat this stage or revisit an earlier one. Only
            // acceptance can advance work beyond the current review.
            if !label(&stage.id) || !seen.insert(&stage.id) || !seen.contains(&stage.on_return) {
                return Err(Error::Invalid);
            }
        }
        Ok(())
    }
}
