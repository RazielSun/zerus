//! Optional, user-visible progress lives in a rolling provider window, not
//! the sequential Activity journal. Its cursor is independent of replies.
use super::{field, list, proof, public_text, Cursor, Page, Publication, Result};
use crate::native_text;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

const LIMIT: usize = 100;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct Position {
    // A missing first provider snapshot must never cause history to be
    // broadcast when the index becomes available.
    at: Option<i64>,
    // Messages sharing a timestamp must still be distinct. Empty means the
    // entire timestamp was already visible at enablement or at a final reply.
    ids: Vec<String>,
}

impl Position {
    fn accepts(&self, row: &Update) -> bool {
        self.at
            .is_some_and(|at| row.at > at || (row.at == at && !self.ids.is_empty()))
            && !self.ids.contains(&row.id)
    }

    fn advance(&mut self, row: &Update) {
        self.at = Some(row.at);
        if self.ids.len() == LIMIT {
            self.ids.remove(0);
        }
        self.ids.push(row.id.clone());
    }
}

struct Update {
    at: i64,
    id: String,
    body: String,
}

#[derive(Default)]
pub(super) struct Window {
    end: Option<i64>,
    rows: Vec<Update>,
}

fn micros(value: &Value) -> i64 {
    (value.as_f64().unwrap_or_default() * 1_000_000.).round() as i64
}

fn at(row: &Value) -> i64 {
    micros(&row["at"])
}

fn visible(agent: &str, row: &Value) -> bool {
    if row["streaming"] == true
        || row["detail_truncated"] == true
        || row["message_text_truncated"] == true
        || !row["reported_turn_trigger"].is_null()
        || !row["question"].is_null()
        || !row["questions"].is_null()
        || field(row, "message_id").starts_with("codex-async:")
        || !public_text(field(row, "detail"))
    {
        return false;
    }
    // Match compact Activity's public commentary and Claude's explicitly
    // displayed Progress rows. Never expose generic thinking or analysis.
    match (agent, field(row, "source"), field(row, "type")) {
        ("codex", "codex_transcript", "AgentMessage") => row["message_phase"] == "commentary",
        ("kimi", "kimi_wire", "AgentMessage") => {
            // In older wire snapshots even an unfinished final is tagged
            // commentary. Only a completed public step has a stable phase.
            row["message_phase"] == "commentary"
                && row["kimi_turn_id"].is_u64()
                && (!field(row, "message_id").starts_with("kimi-step:")
                    || row["streaming"] == false)
        }
        ("claude", "claude_transcript", "AgentThinking") => {
            row["display"] == "updates" && row["message_phase"].is_null()
        }
        _ => false,
    }
}

// Compact Activity coalesces a Claude progress line with an adjacent,
// complete copy in the same turn. The journal Stop can arrive much later.
fn repeated_claude_update(
    d: &Value,
    messages: &[Value],
    index: usize,
    run: &str,
    conversation: &str,
) -> bool {
    let row = &messages[index];
    let body = field(row, "detail").trim();
    if row["type"] != "AgentThinking" || body.ends_with('…') {
        return false;
    }
    let from = at(row);
    let journal = list(d, "events").iter().chain(list(d, "message_events"));
    let reply = messages
        .get(index + 1)
        .filter(|m| m["type"] == "AgentMessage");
    let stop = journal
        .clone()
        .filter(|r| r["type"] == "Stop" && at(r) >= from)
        .min_by_key(|r| at(r));
    let Some(next) = reply.into_iter().chain(stop).min_by_key(|r| at(r)) else {
        return false;
    };
    if !proof::main_row(next, run, conversation)
        || field(next, "detail").trim() != body
        || next["message_text_truncated"] == true
        || !matches!(field(next, "message_phase"), "" | "final" | "final_answer")
        || !matches!(field(next, "source"), "" | "claude_transcript")
    {
        return false;
    }
    if next["type"] == "AgentMessage"
        && field(row, "message_id")
            .strip_suffix(":thinking")
            .is_some_and(|id| !id.is_empty() && next["message_id"] == id)
    {
        return true;
    }
    let end = at(next);
    if end < from
        || end - from > 60_000_000
        || (next["type"] == "Stop" && next["run_id"] != run)
        || messages.get(index + 1).is_some_and(|m| at(m) < end)
        || journal.clone().any(|r| at(r) > from && at(r) < end)
    {
        return false;
    }
    journal
        .filter(|r| {
            at(r) <= from
                && matches!(
                    field(r, "type"),
                    "UserPromptSubmit"
                        | "UserPromptQueued"
                        | "UserMessage"
                        | "TurnStarted"
                        | "SessionStart"
                        | "SessionEnd"
                        | "SessionCleared"
                        | "QuestionAnswered"
                        | "Stop"
                        | "StopFailure"
                        | "Interrupt"
                        | "LocalMessage"
                        | "AgentMessage"
                )
        })
        .max_by_key(|r| at(r))
        .is_some_and(|p| {
            p["type"] == "UserPromptSubmit"
                && p["run_id"] == run
                && at(p) > 0
                && at(p) < from
                && proof::main_row(p, run, conversation)
        })
}

impl Window {
    pub(super) fn read(d: &Value, run: &str, conversation: &str) -> Self {
        let messages = list(d, "provider_messages");
        let messages = &messages[messages.len().saturating_sub(LIMIT)..];
        // inspect can append question cards even when the transcript read
        // failed. An inherited-history notice alone leaves this run usable.
        if !d["provider_messages_error"].is_null()
            && d["provider_messages_error"] != d["provider_history_notice"]
        {
            return Self::default();
        }
        let journal = list(d, "events").iter().chain(list(d, "message_events"));
        let end = messages
            .iter()
            .chain(journal.clone())
            .map(at)
            .fold(micros(&d["last_event_at"]), i64::max);
        let stops: Vec<_> = journal
            .filter(|r| r["type"] == "Stop" && proof::main_row(r, run, conversation))
            .collect();
        // Older hosts can expose both an optional question and its tool call.
        let questions: std::collections::HashSet<_> = messages
            .iter()
            .filter(|m| m["source"] == "codex_transcript" && proof::main_row(m, run, conversation))
            .filter_map(|m| {
                field(m, "message_id")
                    .strip_prefix("codex-async:")?
                    .rsplit_once(':')
                    .map(|(call, _)| call)
            })
            .collect();
        let mut rows = Vec::new();
        for (index, row) in messages.iter().enumerate() {
            if !proof::main_row(row, run, conversation)
                || !visible(field(d, "agent"), row)
                || at(row) <= 0
            {
                continue;
            }
            let body = field(row, "detail").trim();
            let id = field(row, "message_id");
            if questions.contains(id)
                || (row["type"] == "AgentMessage"
                    && stops.iter().any(|stop| {
                        let text = field(stop, "detail").trim().trim_end_matches('…');
                        !text.is_empty()
                            && at(stop).abs_diff(at(row)) <= 2_000_000
                            && body.starts_with(text)
                    }))
            {
                continue;
            }
            if repeated_claude_update(d, messages, index, run, conversation) {
                continue;
            }
            let at = at(row);
            let identity = if id.is_empty() {
                format!(
                    "{}:{at}:{}:{body}",
                    field(row, "source"),
                    row["transcript_end"]
                )
            } else {
                format!("{}:{id}", field(row, "source"))
            };
            rows.push(Update {
                at,
                id: format!("{:x}", Sha256::digest(identity)),
                body: body.into(),
            });
        }
        rows.sort_by_key(|row| row.at);
        Self {
            end: Some(end),
            rows,
        }
    }
}

impl Cursor {
    pub(in crate::messaging) fn updates_enabled(&self) -> bool {
        self.updates.is_some()
    }

    pub(in crate::messaging) fn stop_updates(&mut self) {
        self.updates = None;
    }
}

impl Page {
    pub(in crate::messaging) fn updates_available(&self) -> bool {
        self.updates.end.is_some()
    }

    pub(in crate::messaging) fn link_cursor(&self, updates: bool) -> Cursor {
        let mut cursor = self.baseline();
        if updates {
            self.start_updates(&mut cursor);
        }
        cursor
    }

    pub(in crate::messaging) fn start_updates(&self, cursor: &mut Cursor) {
        cursor.updates = Some(Position {
            at: self.updates.end,
            ids: Vec::new(),
        });
    }

    // A private preview is a snapshot, never a backlog. Consume the eligible
    // window together and let a regular publication win immediately. A row
    // newer than that publication belongs to a later snapshot.
    pub(in crate::messaging) fn preview_delivery(
        &self,
        prior: &Cursor,
        resume: Option<&super::super::Progress>,
    ) -> Result<(Cursor, Option<Publication>)> {
        let mut next = prior.clone();
        let normal = self.outgoing(&mut next, resume.map(|p| (prior, p.digest.as_str())))?;
        let Some(position) = &mut next.updates else {
            return Ok((next, normal));
        };
        if position.at.is_none() {
            position.at = self.updates.end;
            return Ok((next, normal));
        }
        if normal.is_some() {
            if let Some(boundary) = self
                .rows
                .iter()
                .find(|(row, _)| row["seq"].as_i64() == Some(next.seq))
                .map(|(row, _)| at(row))
                .filter(|t| Some(*t) > position.at)
            {
                *position = Position {
                    at: Some(boundary),
                    ids: Vec::new(),
                };
            }
            return Ok((next, normal));
        }
        if self.more_journal {
            return Ok((next, None));
        }
        let mut latest = None;
        for row in &self.updates.rows {
            if position.accepts(row) {
                position.advance(row);
                latest = Some(row);
            }
        }
        Ok((
            next,
            latest
                .map(|row| self.update_message(row, None))
                .transpose()?,
        ))
    }

    // Merge by native time without consuming an answer when an earlier
    // update wins. A partial regular publication always resumes first.
    pub(in crate::messaging) fn delivery(
        &self,
        prior: &Cursor,
        resume: Option<&super::super::Progress>,
    ) -> Result<(Cursor, Option<Publication>)> {
        let mut next = prior.clone();
        let normal = resume
            .filter(|p| !p.update)
            .map(|p| (prior, p.digest.as_str()));
        let message = self.outgoing(&mut next, normal)?;
        let Some(position) = &mut next.updates else {
            return Ok((next, message));
        };
        if position.at.is_none() {
            position.at = self.updates.end;
            return Ok((next, message));
        }
        // A page full of tool events says nothing about the order of the
        // next prompt and the newest provider messages. Drain it first.
        if self.more_journal && message.is_none() && resume.is_none() {
            return Ok((next, None));
        }
        let boundary = message.as_ref().and_then(|_| {
            self.rows
                .iter()
                .find(|(r, _)| r["seq"].as_i64() == Some(next.seq))
                .map(|(r, _)| at(r))
        });
        if normal.is_none() {
            let expected = resume.map(|p| p.digest.as_str());
            for row in &self.updates.rows {
                // Acknowledged first parts have already advanced the cursor.
                // Only an exact pending digest may resume one of those rows.
                let fresh = position.accepts(row);
                if !fresh && (expected.is_none() || position.ids.last() != Some(&row.id)) {
                    continue;
                }
                if expected.is_none() && boundary.is_some_and(|t| t < row.at) {
                    break;
                }
                let item = self.update_message(row, expected)?;
                if expected.is_some_and(|digest| digest != item.digest) {
                    continue;
                }
                let mut advance = prior.clone();
                if let Some(updates) = advance.updates.as_mut().filter(|_| fresh) {
                    updates.advance(row);
                }
                return Ok((advance, Some(item)));
            }
        }
        if boundary > position.at {
            *position = Position {
                at: boundary,
                ids: Vec::new(),
            };
        }
        Ok((next, message))
    }

    fn update_message(&self, row: &Update, expected: Option<&str>) -> Result<Publication> {
        const LABEL: zerus_client_core::text::Text = zerus_client_core::text!("Progress");
        let render = |label: String| -> Result<Publication> {
            let text = format!("💭 {label}\n{}", row.body);
            let mut item = self.publication(row.at, Some(&row.id), text, None)?;
            item.heading = true;
            item.update = true;
            Ok(item)
        };
        let current = render(native_text::render(&LABEL))?;
        if expected.is_some_and(|digest| digest != current.digest) {
            for russian in [false, true] {
                let prior = render(native_text::render_in(&LABEL, russian))?;
                if expected == Some(&prior.digest) {
                    return Ok(prior);
                }
            }
        }
        Ok(current)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn page(agent: &str, messages: Value) -> Page {
        Page::parse(
            &json!({"agent":agent, "cursor":0, "events":[], "provider_messages":messages}),
            "r",
            "c",
        )
        .unwrap()
    }

    #[test]
    fn only_compact_public_progress_enters_the_chat() {
        let good = json!({"type":"AgentMessage","message_phase":"commentary","source":"codex_transcript",
            "message_id":"progress","at":1,"detail":"Visible"});
        let mut messages = vec![good.clone()];
        for (field, value) in [
            ("type", json!("PreToolUse")),
            ("type", json!("AgentThinking")),
            ("message_phase", json!("analysis")),
            ("message_phase", json!("final_answer")),
            ("message_phase", Value::Null),
            ("origin", json!("peer")),
            ("turn_origin", json!("automatic")),
            ("agent_id", json!("child")),
            ("run_id", json!("old")),
            ("conversation_id", json!("other")),
            ("streaming", json!(true)),
            ("inherited_from", json!("parent")),
            ("detail", json!("  ")),
            ("message_id", json!("codex-async:call:0")),
            ("message_id", json!("call")),
            ("detail", json!("Inspect the attached image at /example")),
            ("question", json!("Choose")),
        ] {
            let mut other = good.clone();
            other[field] = value;
            messages.push(other);
        }
        let p = page("codex", json!(messages));
        assert_eq!(p.updates.rows.len(), 1);
        assert!(p.delivery(&Cursor::default(), None).unwrap().1.is_none());
        assert!(p.delivery(&p.link_cursor(true), None).unwrap().1.is_none());
        let mut enabled = page("codex", json!([])).link_cursor(true);
        let (next, message) = p.delivery(&enabled, None).unwrap();
        let message = message.unwrap();
        assert!(message.heading && message.update && message.files.is_none());
        assert!(message.text.ends_with("\nVisible"));
        assert!(p.delivery(&next, None).unwrap().1.is_none());
        enabled.stop_updates();
        assert!(p.delivery(&enabled, None).unwrap().1.is_none());
    }

    #[test]
    fn claude_requires_the_public_display_hint_and_skips_a_repeated_answer() {
        let p = page(
            "claude",
            json!([
                {"type":"AgentThinking","source":"claude_transcript","at":1,"detail":"Hidden"},
                {"type":"AgentThinking","source":"claude_transcript","at":2,"display":"updates","detail":"Visible"},
                {"type":"AgentThinking","source":"claude_transcript","at":3,"display":"updates","message_id":"a:thinking","detail":"Answer"},
                {"type":"AgentMessage","source":"claude_transcript","at":3,"message_id":"a","detail":"Answer"}
            ]),
        );
        assert_eq!(p.updates.rows.len(), 1);
        assert_eq!(p.updates.rows[0].body, "Visible");
    }

    #[test]
    fn only_a_matching_adjacent_claude_answer_in_this_turn_replaces_progress() {
        let prompt =
            json!({"run_id":"r","type":"UserPromptSubmit","seq":1,"at":1,"detail":"Check"});
        let stop = json!({"run_id":"r","type":"Stop","seq":2,"at":15,"detail":"Ready"});
        let update = json!({"source":"claude_transcript","type":"AgentThinking","display":"updates","at":2,"detail":"Ready"});
        let answer =
            json!({"source":"claude_transcript","type":"AgentMessage","at":3,"detail":"Ready"});
        for (events, messages, count) in [
            (json!([prompt, stop]), json!([update]), 0),
            (json!([prompt, stop]), json!([update, answer]), 0),
            (json!([stop]), json!([update]), 1),
            (
                json!([prompt,{"type":"Interrupt","at":4},stop]),
                json!([update]),
                1,
            ),
        ] {
            let p = Page::parse(
                &json!({"agent":"claude","cursor":2,"events":events,"provider_messages":messages}),
                "r",
                "c",
            )
            .unwrap();
            assert_eq!(p.updates.rows.len(), count);
        }
    }

    #[test]
    fn kimi_commentary_and_a_nearby_journal_reply_do_not_duplicate_the_answer() {
        let p = Page::parse(&json!({"agent":"kimi","cursor":1,
            "events":[{"run_id":"r","type":"Stop","seq":1,"at":5,"detail":"Answer"}],
            "provider_messages":[
                {"source":"kimi_wire","type":"AgentMessage","message_phase":"commentary","at":1,"detail":"Background"},
                {"source":"kimi_wire","type":"AgentMessage","message_phase":"commentary","kimi_turn_id":0,
                    "at":1,"message_id":"kimi-step:a","streaming":false,"detail":"Visible"},
                {"source":"kimi_wire","type":"AgentMessage","message_phase":"commentary","kimi_turn_id":0,
                    "at":2,"message_id":"kimi-step:b","streaming":true,"detail":"Draft"},
                {"source":"kimi_wire","type":"AgentMessage","message_phase":"commentary","kimi_turn_id":0,
                    "at":3,"message_id":"kimi-step:c","detail":"Legacy draft"},
                {"source":"kimi_wire","type":"AgentMessage","message_phase":"commentary","kimi_turn_id":0,"at":4,"detail":"Answer"},
                {"source":"kimi_wire","type":"AgentMessage","message_phase":"final","kimi_turn_id":0,"at":4,"detail":"Answer"}
            ]}),"r","c").unwrap();
        assert_eq!(p.updates.rows.len(), 1);
        assert_eq!(p.updates.rows[0].body, "Visible");
    }

    #[test]
    fn recovering_the_initial_provider_window_does_not_send_history() {
        let first = Page::parse(
            &json!({"cursor":0,"events":[],"provider_messages_error":"offline"}),
            "r",
            "c",
        )
        .unwrap();
        let old = json!({"source":"codex_transcript","type":"AgentMessage","message_phase":"commentary","at":4,"detail":"Old"});
        let now = page("codex", json!([old]));
        let (next, message) = now.delivery(&first.link_cursor(true), None).unwrap();
        assert!(message.is_none());
        let mut fresh = old.clone();
        fresh["at"] = json!(5);
        fresh["detail"] = json!("New");
        let p = page("codex", json!([old, fresh]));
        assert!(p
            .delivery(&next, None)
            .unwrap()
            .1
            .unwrap()
            .text
            .ends_with("\nNew"));
    }
}
