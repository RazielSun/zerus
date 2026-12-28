//! A protected board's scheduler and host-rendered view declarations.
use super::{label, Error, Result, Workflow};
use serde::{Deserialize, Deserializer, Serialize};
use std::collections::BTreeSet;

#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Engine {
    pub api: String,
    pub roles: Vec<String>,
    pub strategy: String,
    pub views: Vec<EngineView>,
}

#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct EngineView {
    pub id: String,
    pub title: String,
    pub kind: String,
}

pub(super) fn present<'de, D: Deserializer<'de>>(
    input: D,
) -> std::result::Result<Option<Engine>, D::Error> {
    Engine::deserialize(input).map(Some)
}

impl Engine {
    pub const API: &'static str = "team.engine/1";
    pub const ROLES: [&'static str; 2] = ["developer", "reviewer"];
    pub const PRIORITIES: [&'static str; 4] = ["chain", "review", "rework", "unblocks"];
    pub const MAX_PRIORITIES: usize = 3;
    pub const KINDS: [&'static str; 4] = ["designer", "graph", "inbox", "member"];
    pub const MAX_TITLE_BYTES: usize = 40;

    pub fn valid_strategy(strategy: &str) -> bool {
        let Some(list) = strategy.strip_prefix("priority:") else {
            return matches!(strategy, "fifo" | "lifo");
        };
        let mut seen = BTreeSet::new();
        list.split(',').all(|name| {
            seen.len() < Self::MAX_PRIORITIES
                && Self::PRIORITIES.contains(&name)
                && seen.insert(name)
        })
    }

    /// Enumerate exact choices for editor completion and offline discovery.
    pub fn strategies() -> Vec<String> {
        let mut choices = vec![String::from("fifo"), String::from("lifo")];
        let mut prefixes = vec![String::from("priority:")];
        for _ in 0..Self::MAX_PRIORITIES {
            let mut next = Vec::new();
            for prefix in prefixes {
                for name in Self::PRIORITIES {
                    let choice = format!("{prefix}{name}");
                    if Self::valid_strategy(&choice) {
                        next.push(format!("{choice},"));
                        choices.push(choice);
                    }
                }
            }
            prefixes = next;
        }
        choices
    }

    pub fn validate(&self, workflow: &Workflow) -> Result<()> {
        workflow.validate()?;
        if self.api != Self::API {
            return Err(Error::Incompatible);
        }
        if self.roles.len() > Workflow::MAX_STAGES || self.views.len() > Self::KINDS.len() {
            return Err(Error::Limit);
        }
        if self.roles.len() != workflow.stages.len()
            || self.roles.first().map(String::as_str) != Some("developer")
            || self.roles.last().map(String::as_str) != Some("reviewer")
            || self
                .roles
                .iter()
                .any(|r| !Self::ROLES.contains(&r.as_str()))
            || !Self::valid_strategy(&self.strategy)
            || self.views.is_empty()
        {
            return Err(Error::Invalid);
        }
        let mut ids = BTreeSet::new();
        let mut kinds = BTreeSet::new();
        for view in &self.views {
            if !label(&view.id)
                || !ids.insert(&view.id)
                || !Self::KINDS.contains(&view.kind.as_str())
                || !kinds.insert(&view.kind)
                || !title(&view.title)
            {
                return Err(Error::Invalid);
            }
        }
        Ok(())
    }
}

fn title(text: &str) -> bool {
    text.len() <= Engine::MAX_TITLE_BYTES
        && text.starts_with(char::is_alphanumeric)
        && text.ends_with(char::is_alphanumeric)
        && text.chars().all(|c| match c {
            ' ' | '-' => true,
            // Hangul fillers count as letters but display as blank.
            '\u{115f}' | '\u{1160}' | '\u{3164}' | '\u{ffa0}' => false,
            _ => c.is_alphanumeric(),
        })
}
