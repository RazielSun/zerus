//! Optional display attribution for one authorized desktop send. This never
//! changes the send payload, the input route, sender identity or permissions.
use super::*;
use serde::Deserialize;
use std::cell::RefCell;
use zerus_client_core::messaging::{registered, SOURCE_FLAG};

#[derive(Debug)]
struct Source {
    machine: String,
    name: String,
    session: Option<String>,
    provider: &'static str,
    request: String,
}

thread_local! {
    static SOURCE: RefCell<Option<Source>> = const { RefCell::new(None) };
}

pub(crate) struct Scope(Option<Source>);
impl Drop for Scope {
    fn drop(&mut self) {
        SOURCE.with(|slot| slot.replace(self.0.take()));
    }
}

// Consume only an exact guarded send. Removing an unverified hint before
// normal CLI dispatch preserves every ordinary agent, peer and input guard.
pub(crate) fn prepare(config: &crate::config::Config, args: &mut Vec<String>) -> Option<Scope> {
    prepare_with(args, |peer| {
        if peer {
            std::env::var_os("SSH_CONNECTION").is_some_and(|s| !s.is_empty())
                && !crate::cli::agent_caller()
        } else {
            crate::desktop::messaging_frontend(config)
        }
    })
}

fn prepare_with(args: &mut Vec<String>, verified: impl FnOnce(bool) -> bool) -> Option<Scope> {
    let (forward, argv) = match args.as_slice() {
        [first, rest @ ..] if first.starts_with('@') => (true, rest),
        argv => (false, argv),
    };
    let [guard, machine, tail @ ..] = argv else {
        return None;
    };
    if guard != "--expect-machine" {
        return None;
    }
    let (peer, tail) = match tail {
        [client, host, rest @ ..] if client == "--client" && !host.is_empty() => (true, rest),
        tail => (false, tail),
    };
    let (send, name, session, json, hint) = match tail {
        [send, name, json, hint] => (send, name, None, json, hint),
        [send, name, flag, id, json, hint]
            if flag == "--session-id" && session_id::canonical(id) =>
        {
            (send, name, Some(id.clone()), json, hint)
        }
        _ => return None,
    };
    if send != "send" || json != "--json" {
        return None;
    }
    let (id, request) = hint.strip_prefix(SOURCE_FLAG)?.split_once(':')?;
    let provider = registered(id)?;
    if !session_id::canonical(request) || !session_id::canonical(machine) {
        return None;
    }
    let trusted = !(peer && forward) && verified(peer);
    if forward && trusted {
        // The receiving CLI checks --expect-machine before reserving input.
        return None;
    }
    let source = trusted.then(|| Source {
        machine: machine.clone(),
        name: name.clone(),
        session,
        provider,
        request: request.into(),
    });
    args.pop();
    Some(Scope(SOURCE.with(|slot| slot.replace(source))))
}

/// Only the live, durable pre-input refusal can call this. No historic
/// receipt, diagnostic text or terminal output can authorize another offer.
pub(super) fn pending_input(
    request: &str,
    name: &str,
    run: &str,
    conversation: &str,
    digest: &str,
) -> Option<Value> {
    SOURCE.with(|slot| {
        let binding = slot.borrow();
        let source = binding.as_ref()?;
        (source.request == request
            && source.name == name
            && !conversation.is_empty()
            && !run.is_empty())
        .then(|| {
            json!({
                "schema": 1, "proof":"native_input_lock", "status":"previous_input_pending",
                "machine":source.machine, "session_id":source.session, "provider":source.provider,
                "request_id":request, "name":name, "run_id":run, "conversation_id":conversation,
                "input_sha256":digest
            })
        })
    })
}

impl Source {
    fn stamp(&self, receipt: &mut Value, record: &Value, machine: &str) {
        if self.machine == machine
            && receipt["request_id"] == self.request
            && receipt["name"] == self.name
            && self
                .session
                .as_ref()
                .is_none_or(|id| record["session_id"] == *id)
            && receipt["name"] == record["name"]
            && receipt["run_id"] == record["run_id"]
            && receipt["conversation_id"] == record["conversation_id"]
            && !string(record, "conversation_id").is_empty()
            && receipt.get("sender").is_none()
            && receipt.get("origin").is_none()
            && string(receipt, "agent_id").is_empty()
        {
            receipt["messaging_provider"] = json!(self.provider);
        }
    }
}

pub(super) fn stamp(receipt: &mut Value, record: &Value, machine: &str) {
    SOURCE.with(|slot| {
        if let Some(source) = slot.borrow().as_ref() {
            source.stamp(receipt, record, machine);
        }
    });
}

pub(super) fn provider(receipt: &Value, record: &Value) -> Option<&'static str> {
    let provider = registered(string(receipt, "messaging_provider"))?;
    let binding = receipt_index::DeliveryBinding::deserialize(&receipt["delivery_binding"]).ok()?;
    (receipt["status"] == "submitted"
        && receipt.get("sender").is_none()
        && receipt.get("origin").is_none()
        && string(receipt, "agent_id").is_empty()
        && session_id::canonical(string(receipt, "request_id"))
        && binding.valid()
        && binding.session_id == string(record, "session_id")
        && binding.provider == string(record, "agent")
        && receipt.get("graph_target").is_none_or(|target| {
            target["run_id"] == receipt["run_id"]
                && target["endpoint"]["machine"] == binding.machine_id
                && target["endpoint"]["namespace"] == binding.namespace
                && target["endpoint"]["provider"] == binding.provider
        })
        && !string(receipt, "run_id").is_empty()
        && !string(receipt, "conversation_id").is_empty()
        && receipt["conversation_id"] == record["conversation_id"])
        .then_some(provider)
}

pub(super) fn project(row: &mut Value, receipt: &Value, record: &Value) {
    if let Some(provider) = provider(receipt, record) {
        row["messaging_provider"] = json!(provider);
    }
}

// A hook already bound the exact request to the native prompt. Neither the
// hook body nor a caller-supplied source name can establish this binding.
pub(super) fn project_hook(record: &Value, request: &str, data: &mut Value) {
    if request != string(record, "input_pending_request") {
        return;
    }
    if let Some(receipt) = input::acceptance::pending_receipt_of(record) {
        if receipt["request_id"] == request && receipt["run_id"] == record["run_id"] {
            project(data, &receipt, record);
        }
    }
}

// Claude can run the hook before its terminal submission is confirmed.
// Retain only a lookup key until the final receipt proves BOTH native IDs.
pub(super) fn note_claude_candidate(record: &Value, data: &mut Value) {
    if let Some(receipt) = input::acceptance::pending_receipt_of(record) {
        if registered(string(&receipt, "messaging_provider")).is_some()
            && (receipt["status"] == "in_progress"
                || (receipt["status"] == "submitted"
                    && receipt["native_input"]["prompt_id"] == data["claude_prompt_id"]))
        {
            data["messenger_candidate"] = receipt["request_id"].clone();
        }
    }
}

pub(super) fn project_claude(record: &Value, output: &mut Value) {
    project_claude_with(record, output, |request| {
        attachments::message_receipt(record, request)
    });
}

fn project_claude_with(record: &Value, output: &mut Value, read: impl Fn(&str) -> Option<Value>) {
    let mut sources = std::collections::HashMap::new();
    let bodies = output["user_message_bodies"]
        .as_array()
        .into_iter()
        .flatten();
    for event in output["message_events"]
        .as_array()
        .into_iter()
        .flatten()
        .rev()
        .filter(|e| e["messenger_candidate"].is_string())
        .take(64)
    {
        let Some(seq) = event["seq"].as_i64() else {
            continue;
        };
        let request = string(event, "messenger_candidate");
        let Some(receipt) = read(request) else {
            continue;
        };
        let input = &receipt["native_input"];
        if event["type"] != "UserPromptSubmit"
            || event["run_id"] != record["run_id"]
            || event["conversation_id"] != record["conversation_id"]
            || receipt["request_id"] != request
            || receipt["run_id"] != record["run_id"]
            || receipt["native"] != "transcript"
            || receipt["transport"] != "terminal"
            || !receipt_index::claude_prompt_uuid(string(input, "uuid"))
            || !receipt_index::claude_prompt_uuid(string(input, "prompt_id"))
            || input["prompt_id"] != event["claude_prompt_id"]
        {
            continue;
        }
        let mut matches = bodies.clone().filter(|body| {
            body["type"] == "UserMessageBody"
                && body["source"] == "claude_transcript"
                && body["conversation_id"] == record["conversation_id"]
                && (body["message_id"] == input["uuid"]
                    || body["claude_prompt_id"] == input["prompt_id"])
        });
        if matches.next().is_some_and(|body| {
            body["message_id"] == input["uuid"] && body["claude_prompt_id"] == input["prompt_id"]
        }) && matches.next().is_none()
        {
            if let Some(id) = provider(&receipt, record) {
                sources.insert(seq, id);
            }
        }
    }
    for field in ["events", "message_events"] {
        for event in output[field].as_array_mut().into_iter().flatten() {
            if let Some(row) = event.as_object_mut() {
                row.remove("messenger_candidate");
            }
            if let Some(id) = event["seq"].as_i64().and_then(|seq| sources.get(&seq)) {
                event["messaging_provider"] = json!(id);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zerus_client_core::messaging::TELEGRAM;

    #[test]
    fn claude_hook_waits_for_the_exact_native_pair_and_confirmed_receipt() {
        let id = || uuid::Uuid::new_v4().to_string();
        let (session, request, prompt, uuid) = (id(), id(), id(), id());
        let record = json!({"agent":"claude","session_id":session,"run_id":"run","conversation_id":"thread"});
        let receipt = json!({"request_id":request,"run_id":"run","conversation_id":"thread",
            "status":"submitted","native":"transcript","transport":"terminal","messaging_provider":TELEGRAM,
            "delivery_binding":{"schema":1,"namespace":format!("account:{}", "a".repeat(64)),"provider":"claude","session_id":session,"machine_id":id()},
            "native_input":{"uuid":uuid,"prompt_id":prompt}});
        let hook = json!({"type":"UserPromptSubmit","seq":7,"run_id":"run","conversation_id":"thread",
            "messenger_candidate":request,"claude_prompt_id":prompt});
        let body = json!({"source":"claude_transcript","type":"UserMessageBody","message_id":uuid,
            "claude_prompt_id":prompt,"conversation_id":"thread"});
        for outcome in ["submitted", "conflict", "pending", "wrong_uuid"] {
            let mut rows =
                json!({"events":[hook],"message_events":[hook],"user_message_bodies":[body]});
            let mut original = receipt.clone();
            match outcome {
                "conflict" => rows["user_message_bodies"]
                    .as_array_mut()
                    .unwrap()
                    .push(body.clone()),
                "pending" => original["status"] = json!("in_progress"),
                "wrong_uuid" => original["native_input"]["uuid"] = json!(id()),
                _ => (),
            }
            project_claude_with(&record, &mut rows, |_| Some(original.clone()));
            for field in ["events", "message_events"] {
                assert!(rows[field][0].get("messenger_candidate").is_none());
                assert_eq!(
                    rows[field][0]["messaging_provider"] == TELEGRAM,
                    outcome == "submitted"
                );
            }
        }
    }

    #[test]
    fn guarded_source_is_scoped_to_the_verified_invocation_and_optional_session_selector() {
        let session = uuid::Uuid::new_v4().to_string();
        let machine = uuid::Uuid::new_v4().to_string();
        let request = uuid::Uuid::new_v4().to_string();
        for selected in [true, false] {
            let mut plain = vec![
                "--expect-machine".to_owned(),
                machine.clone(),
                "send".into(),
                "codex/p/s".into(),
            ];
            if selected {
                plain.extend(["--session-id".into(), session.clone()]);
            }
            plain.push("--json".into());
            let mut tagged = plain.clone();
            tagged.push(format!("{SOURCE_FLAG}{TELEGRAM}:{request}"));
            let mut remote = tagged.clone();
            remote.insert(0, "@peer".into());
            assert!(prepare_with(&mut remote, |peer| !peer).is_none());
            assert_eq!(remote[1..], tagged);
            for peer in [false, true] {
                for verified in [true, false] {
                    let mut args = tagged.clone();
                    if peer {
                        args.splice(2..2, ["--client".into(), "host".into()]);
                    }
                    let guard = prepare_with(&mut args, |forwarded| {
                        assert_eq!(peer, forwarded);
                        verified
                    })
                    .unwrap();
                    if peer {
                        args.drain(2..4);
                    }
                    assert_eq!(args, plain);
                    let wait = pending_input(&request, "codex/p/s", "run", "thread", "hash");
                    assert_eq!(wait.is_some(), verified);
                    if let Some(wait) = wait {
                        assert_eq!(
                            wait["session_id"],
                            if selected {
                                json!(session)
                            } else {
                                Value::Null
                            }
                        );
                        assert_eq!(wait["provider"], TELEGRAM);
                        assert_eq!(wait["machine"], machine);
                        assert_eq!(wait["status"], "previous_input_pending");
                    }
                    assert!(pending_input("other", "codex/p/s", "run", "thread", "hash").is_none());
                    assert!(pending_input(&request, "other", "run", "thread", "hash").is_none());
                    let mut receipt = json!({"request_id":request,"name":"codex/p/s","run_id":"run","conversation_id":"thread"});
                    let mut record = receipt.clone();
                    record["session_id"] = json!(session);
                    record["agent"] = json!("codex");
                    let target = json!({"schema":1,"run_id":"run","endpoint":{"machine":machine,
                        "provider":"codex","namespace":format!("account:{}", "a".repeat(64))}});
                    delivery::bind(&mut receipt, &record, &target);
                    receipt["graph_target"] = target;
                    receipt["status"] = json!("submitted");
                    assert_eq!(provider(&receipt, &record).is_some(), verified);
                    receipt["graph_target"]["endpoint"]["machine"] = json!(session);
                    assert!(provider(&receipt, &record).is_none());
                    assert_eq!(receipt["messaging_provider"] == TELEGRAM, verified);
                    if selected {
                        record["session_id"] = json!(uuid::Uuid::new_v4().to_string());
                        receipt
                            .as_object_mut()
                            .unwrap()
                            .remove("messaging_provider");
                        stamp(&mut receipt, &record, &machine);
                        assert!(receipt.get("messaging_provider").is_none());
                    }
                    drop(guard);
                    assert!(SOURCE.with(|slot| slot.borrow().is_none()));
                }
            }
        }
    }

    #[test]
    fn only_a_bound_submission_can_contribute_display_metadata() {
        let session = uuid::Uuid::new_v4().to_string();
        let request = uuid::Uuid::new_v4().to_string();
        let machine = uuid::Uuid::new_v4().to_string();
        let record = json!({"agent":"codex","session_id":session,"run_id":"run","conversation_id":"conversation","name":"codex/p/s"});
        let source = Source {
            machine: machine.clone(),
            request: request.clone(),
            name: "codex/p/s".into(),
            session: None,
            provider: TELEGRAM,
        };
        let mut receipt = json!({"name":"codex/p/s","request_id":request,"run_id":"run","status":"in_progress",
            "conversation_id":"conversation","delivery_binding":{"schema":1,"namespace":format!("account:{}", "a".repeat(64)),"provider":"codex","session_id":session,"machine_id":machine}});
        source.stamp(&mut receipt, &record, "wrong");
        assert!(receipt.get("messaging_provider").is_none());
        for key in [
            "name",
            "run_id",
            "conversation_id",
            "request_id",
            "agent_id",
            "sender",
            "origin",
        ] {
            let mut other = receipt.clone();
            other[key] = json!("foreign");
            source.stamp(&mut other, &record, &machine);
            assert!(other.get("messaging_provider").is_none(), "{key}");
        }
        source.stamp(&mut receipt, &record, &machine);
        assert!(provider(&receipt, &record).is_none());
        receipt["status"] = json!("submitted");
        let mut event = json!({});
        project(&mut event, &receipt, &record);
        assert_eq!(event, json!({"messaging_provider":"messaging.telegram"}));
        for key in ["session_id", "agent", "conversation_id"] {
            let mut other = record.clone();
            other[key] = json!("changed");
            assert!(provider(&receipt, &other).is_none());
        }
        for key in ["origin", "sender", "messaging_provider", "status"] {
            let mut other = receipt.clone();
            other[key] = json!("changed");
            assert!(provider(&other, &record).is_none());
        }
    }
}
