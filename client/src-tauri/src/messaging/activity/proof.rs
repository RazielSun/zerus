//! Bound the joins to a single inspect response. A matching caption or a
//! reused turn identifier alone cannot identify a request.
use super::{field, list, Cursor, Value, REQUEST_FIELDS};

pub(super) fn main_row(row: &Value, run: &str, conversation: &str) -> bool {
    field(row, "origin").is_empty() && same_context(row, run, conversation)
}

fn same_context(row: &Value, run: &str, conversation: &str) -> bool {
    field(row, "agent_id").is_empty()
        && row["inherited_from"].is_null()
        && matches!(field(row, "turn_origin"), "" | "user")
        && (row["run_id"].is_null() || row["run_id"] == run)
        && (row["conversation_id"].is_null() || row["conversation_id"] == conversation)
}

fn uuid(value: &Value) -> bool {
    value
        .as_str()
        .and_then(|s| uuid::Uuid::parse_str(s).ok())
        .is_some_and(|id| !id.is_nil())
}

fn unique<'a>(mut matches: impl Iterator<Item = &'a Value>) -> Option<&'a Value> {
    let first = matches.next()?;
    matches.next().is_none().then_some(first)
}

// The recent journal window overlaps the incremental page. Check both so
// a second hook just before --after is not mistaken for a unique prompt.
fn unique_hook(d: &Value, row: &Value, key: &str) -> bool {
    row["seq"].is_i64()
        && list(d, "events")
            .iter()
            .chain(list(d, "message_events"))
            .filter(|e| e["type"] == "UserPromptSubmit" && e[key] == row[key])
            .all(|e| e["seq"] == row["seq"] && e["run_id"] == row["run_id"])
}

pub(super) fn claude_attachment(
    d: &Value,
    row: &Value,
    receipt: &Value,
    run: &str,
    conversation: &str,
) -> bool {
    let input = &receipt["claude_native_input"];
    if d["agent"] != "claude"
        || receipt["claude_terminal"] != true
        || receipt["run_id"] != run
        || receipt["conversation_id"] != conversation
        || row["type"] != "UserPromptSubmit"
        || row["conversation_id"] != conversation
        || REQUEST_FIELDS.iter().any(|k| !field(row, k).is_empty())
        || !uuid(&input["uuid"])
        || !uuid(&input["prompt_id"])
        || row["claude_prompt_id"] != input["prompt_id"]
        || !unique_hook(d, row, "claude_prompt_id")
    {
        return false;
    }
    unique(list(d, "user_message_bodies").iter().filter(|b| {
        b["message_id"] == input["uuid"] || b["claude_prompt_id"] == input["prompt_id"]
    }))
    .is_some_and(|b| {
        b["source"] == "claude_transcript"
            && b["type"] == "UserMessageBody"
            && main_row(b, run, conversation)
            && b["conversation_id"] == conversation
            && b["message_id"] == input["uuid"]
            && b["claude_prompt_id"] == input["prompt_id"]
            && row["message_text_truncated"] == false
            && b["message_text_truncated"] == false
            && row["message_text"].is_string()
            && row["message_text"] == b["detail"]
    })
}

pub(super) fn is_echo(c: &mut Cursor, row: &Value) -> bool {
    // A queued Claude hook can reuse the direct prompt's ID. Consume
    // this fallback even when the first hook also has an exact request.
    let prompt = row["claude_prompt_id"].as_str().and_then(|prompt| {
        let key = format!("claude:{prompt}");
        c.requests.iter().position(|k| k == &key)
    });
    if let Some(index) = prompt {
        c.requests.remove(index);
    }
    if REQUEST_FIELDS.iter().any(|k| !field(row, k).is_empty()) {
        return REQUEST_FIELDS
            .iter()
            .any(|k| c.requests.iter().any(|id| id == field(row, k)));
    }
    prompt.is_some()
}

pub(super) fn codex_queue<'a>(
    d: &'a Value,
    row: &Value,
    run: &str,
    conversation: &str,
) -> Option<&'a str> {
    let turn = &row["codex_activity_turn"];
    if row["type"] != "UserPromptSubmit"
        || !uuid(turn)
        || REQUEST_FIELDS.iter().any(|k| !field(row, k).is_empty())
        || !row["codex_client_id"].is_null()
        || !row["message_id"].is_null()
        || !list(row, "attachments").is_empty()
        || row["message_text_truncated"] != false
        || !row["message_text"].is_string()
        || !unique_hook(d, row, "codex_activity_turn")
    {
        return None;
    }
    let bodies = list(d, "user_message_bodies");
    let body = unique(bodies.iter().filter(|b| b["codex_activity_turn"] == *turn))?;
    let client = &body["codex_client_id"];
    // Codex user_message rows use the client ID when there is no native item UUID.
    let client_message = field(body, "message_id").strip_prefix("codex-client:");
    if body["type"] != "UserMessageBody"
        || body["source"] != "codex_transcript"
        || !main_row(body, run, conversation)
        || body["conversation_id"] != conversation
        || !uuid(client)
        || (!uuid(&body["message_id"]) && client_message != client.as_str())
        || body["message_text_truncated"] != false
        || body["detail"] != row["message_text"]
        || !body["at"].as_f64().is_some_and(|at| at > 0.)
        || bodies
            .iter()
            .filter(|b| b["codex_client_id"] == *client)
            .count()
            != 1
    {
        return None;
    }
    let states = list(d, "codex_task_queue_states");
    let state = unique(states.iter().filter(|s| s["codex_client_id"] == *client))?;
    if state["native_queue_state"] != "consumed"
        || state["conversation_id"] != conversation
        || state["run_id"] != run
        || !uuid(&state["request_id"])
        || !uuid(&state["native_queued_message_id"])
        || states
            .iter()
            .filter(|s| {
                s["request_id"] == state["request_id"]
                    || s["native_queued_message_id"] == state["native_queued_message_id"]
            })
            .count()
            != 1
    {
        return None;
    }
    state["request_id"].as_str()
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub(super) struct ReplyTiming {
    at: f64,
    nearby_only: bool,
}

#[derive(Default)]
pub(super) struct ReplyWindow {
    visible: Option<(String, ReplyTiming)>,
    first_boundary: Option<(i64, Option<Stop>)>,
}

struct Stop {
    at: Option<f64>,
    evidence: Evidence,
}

enum Evidence {
    Exact(String),
    Excerpt(String),
    Unavailable { run: String, digest: String },
}

// Match the journal's character limit, including its single ellipsis.
// The full transcript version must also match the one pinned at pairing.
fn journal_excerpt(text: &str, full: &str) -> bool {
    text.strip_suffix('…').is_some_and(|prefix| {
        prefix.chars().count() == 32_000 && full.len() > prefix.len() && full.starts_with(prefix)
    })
}

impl ReplyWindow {
    // At pairing remember only the last already visible transcript row of
    // the open turn. The first subsequent main boundary closes this window.
    pub(super) fn read(d: &Value, run: &str, conversation: &str, cursor: i64) -> Self {
        let source = match field(d, "agent") {
            "claude" => "claude_transcript",
            "codex" => "codex_transcript",
            _ => return Self::default(),
        };
        let boundary = |r: &&Value| {
            field(r, "agent_id").is_empty()
                && matches!(
                    field(r, "type"),
                    "UserPromptSubmit"
                        | "UserPromptQueued"
                        | "UserMessage"
                        | "TurnStarted"
                        | "Stop"
                        | "StopFailure"
                        | "Interrupt"
                        | "SessionStart"
                        | "SessionEnd"
                        | "SessionCleared"
                        | "QuestionAnswered"
                )
        };
        let replies = list(d, "provider_messages").iter().filter(|m| {
            m["source"] == source
                && m["type"] == "AgentMessage"
                && main_row(m, run, conversation)
                && m["streaming"] != true
                && m["message_text_truncated"] != true
                && m["detail_truncated"] != true
                && matches!(field(m, "message_phase"), "" | "final" | "final_answer")
                && !field(m, "detail").is_empty()
        });
        let identity = |m: &Value| {
            use sha2::{Digest, Sha256};
            // A provider can finish a row in place. Match exactly the
            // version already visible at pairing without retaining text.
            let digest = Sha256::digest(field(m, "detail"));
            match field(m, "message_id") {
                "" if d["agent"] == "codex" => {
                    // Some Codex response items have only a transcript position.
                    let end = m["transcript_end"].as_u64()?;
                    let at = m["at"].as_f64()?;
                    Some(format!("{run}/codex:{end}:{at}/{digest:x}"))
                }
                id if !id.is_empty() && id.len() <= 160 => Some(format!("{run}/{id}/{digest:x}")),
                _ => None,
            }
        };
        // Tool events can push the prompt out of the incremental window.
        // Only consult the overlapping history up to this snapshot's cursor.
        let events = list(d, "events");
        let latest = list(d, "message_events")
            .iter()
            .chain(events)
            .filter(boundary)
            .filter(|r| r["seq"].as_i64().is_some_and(|seq| seq <= cursor))
            .max_by_key(|r| r["seq"].as_i64());
        let visible = latest.and_then(|r| {
            // A peer prompt can start the open turn without being public input.
            if r["type"] != "UserPromptSubmit"
                || r["run_id"] != run
                || !matches!(field(r, "origin"), "" | "peer_message")
                || !same_context(r, run, conversation)
            {
                return None;
            }
            let start = r["at"].as_f64()?;
            let reply = replies.clone().next_back()?;
            let at = reply["at"].as_f64().filter(|at| *at > start)?;
            let nearby_only = r["origin"] == "peer_message"
                || (d["agent"] == "codex" && field(reply, "message_phase").is_empty());
            Some((identity(reply)?, ReplyTiming { at, nearby_only }))
        });
        let stop = |r: &Value| {
            if r["type"] != "Stop" || r["run_id"] != run || !main_row(r, run, conversation) {
                return None;
            }
            let text = r["message_text"]
                .as_str()
                .unwrap_or_else(|| field(r, "detail"));
            let at = r["at"].as_f64();
            let evidence = if d["provider_messages_error"].is_string()
                && list(d, "provider_messages").is_empty()
            {
                use sha2::{Digest, Sha256};
                Evidence::Unavailable {
                    run: run.into(),
                    digest: format!("{:x}", Sha256::digest(text)),
                }
            } else {
                // Pick the last version first. An earlier row with identical
                // text cannot replace a different or edited final reply.
                let m = replies.rev().find(|m| {
                    at.is_none_or(|stop| m["at"].as_f64().is_some_and(|at| at <= stop))
                })?;
                let full = field(m, "detail");
                if full == text {
                    Evidence::Exact(identity(m)?)
                } else if journal_excerpt(text, full) {
                    Evidence::Excerpt(identity(m)?)
                } else {
                    return None;
                }
            };
            Some(Stop { at, evidence })
        };
        let first_boundary = events
            .iter()
            .find(boundary)
            .and_then(|r| Some((r["seq"].as_i64()?, stop(r))));
        Self {
            visible,
            first_boundary,
        }
    }

    pub(super) fn pin(&self, c: &mut Cursor) {
        if let Some((id, timing)) = &self.visible {
            c.visible_reply = Some(id.clone());
            c.reply_timing = Some(timing.clone());
        }
    }

    pub(super) fn paired_stop(&self, c: &mut Cursor) -> Option<i64> {
        let (seq, stop) = self.first_boundary.as_ref()?;
        if *seq <= c.seq {
            return None;
        }
        let visible = c.visible_reply.take()?;
        let timing = c.reply_timing.take();
        let stop = stop.as_ref()?;
        // Use Activity's two-second window only for the extra matches.
        // Ordinary delayed hooks retain the existing exact-version check.
        let nearby = timing
            .as_ref()
            .is_some_and(|t| stop.at.is_some_and(|at| (0.0..=2.0).contains(&(at - t.at))));
        let same = match &stop.evidence {
            Evidence::Exact(id) => {
                *id == visible && (nearby || !timing.is_some_and(|t| t.nearby_only))
            }
            Evidence::Excerpt(id) => nearby && *id == visible,
            // Missing transcript: only the same run's first nearby Stop with
            // the complete pinned body can be the duplicate. Never wait for I/O.
            Evidence::Unavailable { run, digest } => {
                nearby
                    && visible.split_once('/').is_some_and(|(r, _)| r == run)
                    && visible
                        .rsplit_once('/')
                        .is_some_and(|(_, hash)| hash == digest)
            }
        };
        same.then_some(*seq)
    }
}
