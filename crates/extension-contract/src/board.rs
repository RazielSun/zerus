//! One strict request grammar for the native board and the offline agent linter.
//! Diagnostics use fixed paths and hints and never echo input values.
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const MAX_BYTES: usize = 8192;
pub const MAX_REVISION: u64 = (1 << 53) - 1;
pub const PAGE_SIZE: usize = 20;
pub const WORKSPACE: &str = "board.tasks/1";
pub const SESSION: &str = "board.assigned/1";

pub fn uuid(s: &str) -> bool {
    s.len() == 36
        && s != "00000000-0000-0000-0000-000000000000"
        && s.bytes().enumerate().all(|(i, b)| {
            if matches!(i, 8 | 13 | 18 | 23) {
                b == b'-'
            } else {
                b.is_ascii_hexdigit() && !b.is_ascii_uppercase()
            }
        })
}

#[derive(Debug)]
pub struct Invalid {
    pub path: &'static str,
    pub hint: &'static str,
}
fn invalid(path: &'static str, hint: &'static str) -> Invalid {
    Invalid { path, hint }
}
#[derive(Deserialize, Serialize, Clone, Debug, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Binding {
    pub machine: String,
    pub conversation: String,
}

#[derive(Deserialize, Serialize, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Action {
    List,
    Watch,
    History,
    Events,
    Receipt,
    Create,
    Start,
    Submit,
    Return,
    Reassign,
    Accept,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Request {
    pub api: String,
    pub id: String,
    pub digest: String,
    pub package_revision: u64,
    pub action: Action,
    pub binding: Option<Binding>,
    pub task: Option<String>,
    pub request_id: Option<String>,
    pub revision: Option<u64>,
    pub after: Option<u64>,
    pub cursor: Option<u64>,
    pub title: Option<String>,
    pub assignee: Option<String>,
    pub note: Option<String>,
}

fn valid_text(value: &str, limit: usize, multiline: bool) -> bool {
    !value.is_empty()
        && value == value.trim()
        && value.chars().count() <= limit
        && value.chars().all(|c| {
            (c == '\n' && multiline)
                || (!c.is_control()
                    && !matches!(c, '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}'))
        })
}

impl Request {
    pub fn parse(text: &str) -> Result<Self, Invalid> {
        if text.len() > MAX_BYTES {
            return Err(invalid("$", "Board requests must fit in 8192 UTF-8 bytes."));
        }
        let bad = || {
            invalid(
                "$",
                "Supply one JSON object. Use only the documented fields once each, with no nulls.",
            )
        };
        let raw: Value = serde_json::from_str(text).map_err(|_| bad())?;
        let obj = raw.as_object().ok_or_else(bad)?;
        for (field, path) in [
            ("api", "$.api"),
            ("id", "$.id"),
            ("digest", "$.digest"),
            ("action", "$.action"),
        ] {
            if !raw[field].is_string() {
                return Err(invalid(
                    path,
                    "Supply a string from the board API description.",
                ));
            }
        }
        for (field, path) in [
            ("packageRevision", "$.packageRevision"),
            ("revision", "$.revision"),
            ("after", "$.after"),
            ("cursor", "$.cursor"),
        ] {
            if (field == "packageRevision" || obj.contains_key(field))
                && raw[field].as_u64().is_none_or(|n| n > MAX_REVISION)
            {
                return Err(invalid(
                    path,
                    "Supply a nonnegative safe integer, at most 9007199254740991.",
                ));
            }
        }
        match raw["api"].as_str() {
            Some(WORKSPACE) if obj.contains_key("binding") => {
                return Err(invalid("$.binding", "Omit binding on the workspace API."))
            }
            Some(SESSION)
                if !raw["binding"].is_object()
                    || !["machine", "conversation"]
                        .iter()
                        .all(|k| raw["binding"][k].as_str().is_some_and(uuid)) =>
            {
                return Err(invalid(
                    "$.binding",
                    "Use canonical lowercase nonzero machine and conversation UUIDs.",
                ))
            }
            Some(WORKSPACE | SESSION) => (),
            _ => return Err(invalid("$.api", "Use board.tasks/1 or board.assigned/1.")),
        }
        if serde_json::from_value::<Action>(raw["action"].clone()).is_err() {
            return Err(invalid(
                "$.action",
                "Choose a read or write from hgs extension board --describe.",
            ));
        }
        if obj.values().any(Value::is_null) {
            return Err(bad());
        }
        // Deserialize the original text so duplicate fields never collapse.
        let req: Self = serde_json::from_str(text).map_err(|_| bad())?;
        req.validate()?;
        Ok(req)
    }

    fn validate(&self) -> Result<(), Invalid> {
        use Action::*;
        let a = self.action;
        let write = matches!(a, Create | Start | Submit | Return | Reassign | Accept);
        if self.id.len() > crate::MAX_ID_BYTES
            || !self.id.contains('.')
            || !self.id.split('.').all(crate::label)
        {
            return Err(invalid(
                "$.id",
                "Supply the installed package ID including publisher.",
            ));
        }
        if self.digest.len() != 64
            || !self
                .digest
                .bytes()
                .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
        {
            return Err(invalid(
                "$.digest",
                "Use the 64 lowercase hexadecimal digits from installed.",
            ));
        }
        for (field, has, needed) in [
            ("$.task", self.task.is_some(), write || a == History),
            (
                "$.requestId",
                self.request_id.is_some(),
                write || a == Receipt,
            ),
            ("$.revision", self.revision.is_some(), write || a == Watch),
            ("$.after", self.after.is_some(), a == Events),
            ("$.title", self.title.is_some(), a == Create),
            (
                "$.assignee",
                self.assignee.is_some(),
                matches!(a, Create | Reassign),
            ),
            ("$.note", self.note.is_some(), matches!(a, Submit | Return)),
        ] {
            if has != needed {
                return Err(invalid(
                    field,
                    if needed {
                        "Required for this action."
                    } else {
                        "Omit this field for this action."
                    },
                ));
            }
        }
        if self
            .cursor
            .is_some_and(|c| c == 0 || !matches!(a, List | History))
        {
            return Err(invalid(
                "$.cursor",
                "Use a positive next cursor for list or history only.",
            ));
        }
        if self.request_id.as_deref().is_some_and(|s| !uuid(s)) {
            return Err(invalid(
                "$.requestId",
                "Use a canonical lowercase nonzero UUID.",
            ));
        }
        if self.task.as_ref().is_some_and(|s| {
            !(1..=64).contains(&s.len())
                || !s.as_bytes()[0].is_ascii_alphanumeric()
                || !s.bytes().all(|c| {
                    c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, b'-' | b'_')
                })
        }) {
            return Err(invalid("$.task", "Expected ^[a-z0-9][a-z0-9_-]{0,63}$."));
        }
        for (field, value, limit, multiline) in [
            ("$.title", &self.title, 160, false),
            ("$.assignee", &self.assignee, 60, false),
            ("$.note", &self.note, 500, true),
        ] {
            if value
                .as_deref()
                .is_some_and(|s| !valid_text(s, limit, multiline))
            {
                return Err(invalid(
                    field,
                    "Use trimmed text within the field limit. Only notes may contain line feeds.",
                ));
            }
        }
        Ok(())
    }
}
