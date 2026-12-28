//! Commands for a package's protected plan, separate from ordinary board rows.
use super::{invalid, uuid, valid_text, Invalid};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(
    tag = "op",
    rename_all = "lowercase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum Command {
    Staff {
        member_id: String,
        roles: Vec<String>,
    },
    Create {
        task: String,
        title: String,
        depends_on: Vec<String>,
    },
    Edit {
        task: String,
        depends_on: Vec<String>,
    },
    Assign {
        task: String,
        member_id: String,
    },
    Tick {},
    Archive {},
    Schedule {
        enabled: bool,
    },
    Start {
        task: String,
        attempt: u32,
    },
    Submit {
        task: String,
        attempt: u32,
        note: String,
    },
    Accept {
        task: String,
        attempt: u32,
    },
    Return {
        task: String,
        attempt: u32,
        note: String,
    },
    Cancel {
        task: String,
    },
    Restart {
        task: String,
    },
}

pub fn task_id(s: &str) -> bool {
    (1..=64).contains(&s.len())
        && s.as_bytes()[0].is_ascii_alphanumeric()
        && s.bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, b'-' | b'_'))
}

impl Command {
    pub fn task(&self) -> Option<&str> {
        use Command::*;
        match self {
            Staff { .. } | Schedule { .. } | Tick {} | Archive {} => None,
            Create { task, .. }
            | Assign { task, .. }
            | Edit { task, .. }
            | Start { task, .. }
            | Submit { task, .. }
            | Accept { task, .. }
            | Return { task, .. }
            | Cancel { task }
            | Restart { task } => Some(task),
        }
    }
    pub fn validate(&self) -> Result<(), Invalid> {
        use Command::*;
        if self.task().is_some_and(|s| !task_id(s)) {
            return Err(invalid(
                "$.engine.task",
                "Use a 1–64 character lowercase task key.",
            ));
        }
        let unique = |ids: &[String]| ids.iter().collect::<BTreeSet<_>>().len() == ids.len();
        match self {
            Assign { member_id, .. } if !uuid(member_id) => {
                return Err(invalid("$.engine.memberId", "Use an active member ID."))
            }
            Staff { member_id, roles } => {
                if !uuid(member_id)
                    || roles.len() > 2
                    || !unique(roles)
                    || roles
                        .iter()
                        .any(|r| !crate::Engine::ROLES.contains(&r.as_str()))
                {
                    return Err(invalid("$.engine.roles","Use an active member ID and distinct developer or reviewer roles. Use [] to remove roles."));
                }
            }
            Create { title, .. } if !valid_text(title, 160, false) => {
                return Err(invalid(
                    "$.engine.title",
                    "Use a trimmed single line of up to 160 characters.",
                ))
            }
            Edit { task, depends_on }
            | Create {
                task, depends_on, ..
            } => {
                if depends_on.len() > 8
                    || !unique(depends_on)
                    || depends_on.iter().any(|s| !task_id(s) || s == task)
                {
                    return Err(invalid(
                        "$.engine.dependsOn",
                        "Choose at most eight distinct prerequisites, excluding this task.",
                    ));
                }
            }
            Submit { note, .. } | Return { note, .. } if !valid_text(note, 500, true) => {
                return Err(invalid(
                    "$.engine.note",
                    "Supply a trimmed note of up to 500 characters.",
                ))
            }
            Submit { attempt: 0, .. }
            | Return { attempt: 0, .. }
            | Start { attempt: 0, .. }
            | Accept { attempt: 0, .. } => {
                return Err(invalid(
                    "$.engine.attempt",
                    "Pin the positive assignment number from plan.",
                ))
            }
            _ => (),
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn duplicate_and_surplus_fields_are_rejected() {
        for s in [
            r#"{"op":"tick","actor":"owner"}"#,
            r#"{"op":"tick","op":"start"}"#,
            r#"{"op":"schedule","enabled":true,"enabled":false}"#,
            r#"{"op":"start","task":"x","attempt":1,"task":"y"}"#,
        ] {
            assert!(serde_json::from_str::<Command>(s).is_err());
        }
    }
}
