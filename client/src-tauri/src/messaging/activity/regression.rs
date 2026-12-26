use super::*;
use serde_json::json;
use uuid::Uuid;

fn page(d: &Value) -> Page {
    Page::parse(d, "run", "conversation").unwrap()
}

#[test]
fn routed_questions_and_native_answers_are_private_with_legacy_and_wrapped_input() {
    let routed = "[Zerus child question]\nReference: zerus://session?example\n> private question";
    let reply="<send_user_message_question_reply>\n[{\"questionItemId\":\"q\",\"answer\":\"private\"}]\n</send_user_message_question_reply>";
    for message in [
        routed.into(),
        reply.into(),
        format!("# Context from my IDE setup:\nfixture\n## My request for Codex:\n{reply}"),
        format!("# Context from my IDE setup:\n## My request for Codex:\nexample\n## My request for Codex:\n{reply}"),
        format!("<pasted_content id=\"a\">\n{routed}\n</pasted_content id=\"a\">"),
        format!("<pasted_content>\n{routed}\n</pasted_content>"),
        reply[..48].into(),
    ] {
        let d = json!({"agent":"codex","cursor":3,"events":[
            {"seq":1,"type":"UserPromptSubmit","run_id":"run","message_text":message,"message_text_truncated":true},
            {"seq":2,"type":"UserPromptSubmit","run_id":"run","detail":message},
            {"seq":3,"type":"UserPromptSubmit","run_id":"run","detail":"Explain [Zerus child question]?"}
        ]});
        let mut c = Cursor::default();
        assert_eq!(
            page(&d).next(&mut c),
            Ok(Some("👤 You via Zerus\nExplain [Zerus child question]?".into()))
        );
        assert_eq!(c.seq, 3);
    }
}

#[test]
fn claude_attachment_requires_the_current_typed_body_and_no_competing_hook_or_request() {
    let id = Uuid::new_v4().to_string();
    let prompt = Uuid::new_v4().to_string();
    let row = json!({"run_id":"run","conversation_id":"conversation","type":"UserPromptSubmit","seq":5,
        "message_text":"caption\nRead the attached file at \"/private/test\"","message_text_truncated":false,
        "claude_prompt_id":prompt});
    let receipt = json!({"message_id":"old","run_id":"run","conversation_id":"conversation","source":"hgs_delivery",
        "detail":"caption","attachments":[{"request_id":"old","index":0}],"claude_terminal":true,
        "claude_native_input":{"uuid":id,"prompt_id":prompt}});
    let body = json!({"type":"UserMessageBody","source":"claude_transcript","conversation_id":"conversation",
        "message_id":id,"claude_prompt_id":prompt,"detail":row["message_text"],"message_text_truncated":false});
    let mut d = json!({"agent":"claude","cursor":5,"events":[row],"attachment_messages":[receipt],"user_message_bodies":[body]});
    let render = |d: &Value| page(d).next(&mut Cursor::default()).unwrap();
    assert_eq!(render(&d), Some("👤 You via Zerus\ncaption".into()));
    d["message_events"] = json!([row]);
    d["message_events"][0]["seq"] = json!(4);
    assert_eq!(render(&d), None);
    d["message_events"] = json!([]);
    d["user_message_bodies"][0]["message_id"] = json!(Uuid::new_v4().to_string());
    assert_eq!(render(&d), None);
    d["user_message_bodies"] = json!([body]);
    d["events"][0]["message_text"] = json!("new text");
    assert_eq!(render(&d), Some("👤 You via Zerus\nnew text".into()));
    d["events"][0]["claude_outbox_request_id"] = json!("new");
    let mut c = Cursor::default();
    c.remember(format!("claude:{prompt}"));
    assert_eq!(
        page(&d).next(&mut c),
        Ok(Some("👤 You via Zerus\nnew text".into()))
    );
    c.seq = 0;
    c.remember("new".into());
    c.remember(format!("claude:{prompt}"));
    assert_eq!(page(&d).next(&mut c), Ok(None));
    d["cursor"] = json!(6);
    d["events"][0]["seq"] = json!(6);
    d["events"][0]["claude_outbox_request_id"] = Value::Null;
    assert_eq!(
        page(&d).next(&mut c),
        Ok(Some("👤 You via Zerus\nnew text".into()))
    );
}

#[test]
fn delayed_claude_stop_must_match_the_visible_reply_and_open_turn_at_pairing() {
    let prompt = json!({"seq":1,"type":"UserPromptSubmit","run_id":"run","at":10,"detail":"test"});
    let answer = json!({"type":"AgentMessage","source":"claude_transcript","at":12,"message_id":"old","detail":"OK"});
    let stop = json!({"seq":3,"run_id":"run","at":17,"type":"Stop","detail":"OK"});
    let before =
        page(&json!({"agent":"claude","cursor":1,"events":[prompt],"provider_messages":[answer]}))
            .baseline();
    let saved = serde_json::to_string(&before).unwrap();
    assert!(!saved.contains("OK"));
    let render = |events: Value, provider: Value| {
        page(&json!({"agent":"claude","cursor":3,"events":events,"provider_messages":[provider]}))
            .next(&mut serde_json::from_str(&saved).unwrap())
            .unwrap()
    };
    assert_eq!(render(json!([stop]), answer.clone()), None);
    let mut changed = answer.clone();
    changed["message_id"] = json!("new");
    assert_eq!(render(json!([stop]), changed), Some("OK".into()));
    let boundary =
        json!({"seq":2,"type":"UserPromptSubmit","run_id":"run","origin":"peer_message"});
    assert_eq!(
        render(json!([boundary, stop]), answer.clone()),
        Some("OK".into())
    );
    let mut distinct = stop;
    distinct["detail"] = json!("new reply");
    assert_eq!(
        render(json!([distinct]), answer.clone()),
        Some("new reply".into())
    );
    let mut edited = answer;
    edited["detail"] = distinct["detail"].clone();
    assert_eq!(render(json!([distinct]), edited), Some("new reply".into()));
}

#[test]
fn pairing_pins_the_visible_final_even_with_repeated_text_and_a_full_tool_window() {
    for agent in ["claude", "codex"] {
        let earlier = json!({"type":"AgentMessage","source":format!("{agent}_transcript"),
            "at":5,"message_id":"earlier","detail":"same","message_phase":"final_answer"});
        let mut current = earlier.clone();
        current["message_id"] = json!("current");
        current["at"] = json!(12);
        let tools = (2..=101)
            .map(|seq| json!({"seq":seq,"type":"PreToolUse","run_id":"run"}))
            .collect::<Vec<_>>();
        let mut before = json!({"agent":agent,"cursor":101,"events":tools,
            "message_events":[{"seq":1,"type":"UserPromptSubmit","run_id":"run","at":10}],
            "provider_messages":[earlier,current]});
        let mut after = json!({"agent":agent,"cursor":102,
            "events":[{"seq":102,"type":"Stop","run_id":"run","at":13,"detail":"same"}],
            "provider_messages":[earlier,current]});
        let read = |before: &Value, after: &Value| {
            let saved = serde_json::to_string(&page(before).baseline()).unwrap();
            assert!(!saved.contains("same"));
            page(after)
                .next(&mut serde_json::from_str(&saved).unwrap())
                .unwrap()
        };
        assert_eq!(read(&before, &after), None);
        let mut later = current.clone();
        later["message_id"] = json!("later");
        later["at"] = json!(12.5);
        after["provider_messages"] = json!([earlier, current, later]);
        assert_eq!(read(&before, &after).as_deref(), Some("same"));
        after["provider_messages"] = json!([earlier, current]);
        for field in ["streaming", "detail_truncated", "message_text_truncated"] {
            let mut partial = before.clone();
            partial["provider_messages"][1][field] = json!(true);
            assert_eq!(read(&partial, &after).as_deref(), Some("same"));
        }
        before["provider_messages"][1]["message_phase"] = json!("commentary");
        assert_eq!(read(&before, &after).as_deref(), Some("same"));
        if agent == "codex" {
            current["message_id"] = Value::Null;
            current["transcript_end"] = json!(1000);
            before["provider_messages"] = json!([current]);
            after["provider_messages"] = json!([current]);
            assert_eq!(read(&before, &after), None);
            after["provider_messages"][0]["transcript_end"] = json!(1200);
            assert_eq!(read(&before, &after).as_deref(), Some("same"));
        }
    }
}

#[test]
fn pairing_matches_only_the_nearby_copy_of_an_already_visible_reply() {
    let prefix = "Ж".repeat(32_000);
    for (agent, origin, phase, long) in [
        ("codex", "", "", false),
        ("codex", "peer_message", "final_answer", false),
        ("claude", "peer_message", "", false),
        ("codex", "", "final_answer", true),
        ("claude", "", "", true),
    ] {
        let body = if long {
            format!("{prefix}A")
        } else {
            "previous answer".into()
        };
        let excerpt = if long {
            format!("{prefix}…")
        } else {
            body.clone()
        };
        let reply = json!({"type":"AgentMessage","message_id":"old","source":format!("{agent}_transcript"),
            "at":11,"message_phase":phase,"detail":body});
        let before = page(&json!({"agent":agent,"cursor":1,"events":[
            {"seq":1,"type":"UserPromptSubmit","run_id":"run","at":10,"origin":origin}
        ],"provider_messages":[reply]}));
        let saved = serde_json::to_string(&before.baseline()).unwrap();
        assert!(!saved.contains(&body));
        let read = |at, messages: Value| {
            let after = page(&json!({"agent":agent,"cursor":2,"events":[
                {"seq":2,"type":"Stop","run_id":"run","at":at,"detail":excerpt}
            ],"provider_messages":messages}));
            after
                .next(&mut serde_json::from_str(&saved).unwrap())
                .unwrap()
        };
        assert_eq!(read(11.5, json!([reply])), None);
        assert_eq!(read(24., json!([reply])), Some(excerpt.clone()));
        let mut next = reply.clone();
        next["message_id"] = json!("new");
        next["message_phase"] = Value::Null;
        next["at"] = json!(11.2);
        assert_eq!(read(11.5, json!([reply, next])), Some(excerpt.clone()));
        if long {
            let mut revised = reply;
            revised["detail"] = json!(format!("{prefix}B"));
            assert_eq!(read(11.5, json!([revised])), Some(excerpt));
        }
    }
}

#[test]
fn missing_transcript_matches_only_a_complete_nearby_stop_in_the_open_turn() {
    let base = page(&json!({"agent":"codex","cursor":1,
        "events":[{"seq":1,"run_id":"run","at":1,"type":"UserPromptSubmit"}],
        "provider_messages":[{"type":"AgentMessage","source":"codex_transcript","message_id":"a",
            "at":2,"message_phase":"final_answer","detail":"previous"}]}))
    .baseline();
    let read = |run: &str, at: f64, text: &str, cursor: &mut Cursor| {
        let after = json!({"agent":"codex","cursor":3,"provider_messages_error":"offline",
            "events":[{"seq":3,"run_id":run,"at":at,"type":"Stop","detail":text}]});
        Page::parse(&after, run, "conversation")
            .unwrap()
            .next(cursor)
            .unwrap()
    };
    assert_eq!(read("run", 2.2, "previous", &mut base.clone()), None);
    for (run, at, text) in [
        ("other", 2.2, "previous"),
        ("run", 6., "previous"),
        ("run", 2.2, "new"),
    ] {
        assert_eq!(
            read(run, at, text, &mut base.clone()).as_deref(),
            Some(text)
        );
    }
    let mut later = base;
    let prompt = page(&json!({"agent":"codex","cursor":2,
        "events":[{"seq":2,"run_id":"run","type":"UserPromptSubmit","origin":"peer_message"}]}));
    assert_eq!(prompt.next(&mut later), Ok(None));
    assert_eq!(
        read("run", 2.2, "previous", &mut later),
        Some("previous".into())
    );
}

#[test]
fn kimi_late_turn_started_skips_only_turns_completed_at_pairing_in_this_run() {
    let before = page(&json!({"agent":"kimi","cursor":4,
        "message_events":[{"seq":1,"type":"Stop","run_id":"run","kimi_turn_id":0}],
        "events":[
            {"seq":2,"type":"Stop","run_id":"run","kimi_turn_id":1,"kimi_conversation_id":"conversation"},
            {"seq":3,"type":"Stop","run_id":"run","kimi_turn_id":2,"kimi_conversation_id":"other"},
            {"seq":4,"type":"Stop","run_id":"old","kimi_turn_id":3}
        ]})).baseline();
    let saved = serde_json::to_string(&before).unwrap();
    let input = |turn, run, conversation| {
        let d = json!({"agent":"kimi","cursor":5,"events":[
            {"seq":5,"type":"TurnStarted","turn_origin":"user","run_id":run,
                "kimi_conversation_id":conversation,"kimi_turn_id":turn,"detail":"same"}
        ]});
        let p = Page::parse(&d, run, conversation).unwrap();
        let mut c = serde_json::from_str(&saved).unwrap();
        let text = p.next(&mut c).unwrap();
        assert_eq!(c.seq, 5);
        text
    };
    for turn in [0, 1] {
        assert_eq!(input(turn, "run", "conversation"), None);
    }
    for (turn, run, conversation) in [
        (0, "new", "conversation"),
        (1, "run", "new"),
        (2, "run", "conversation"),
        (3, "run", "conversation"),
        (4, "run", "conversation"),
    ] {
        assert_eq!(
            input(turn, run, conversation).as_deref(),
            Some("👤 You via Zerus\nsame")
        );
    }
}

#[test]
fn opencode_queued_before_a_later_stable_row_is_published_once() {
    let stable = json!({"at":10,"message_id":"A","type":"AgentMessage","detail":"old"});
    let stop = json!({"at":12,"message_id":"B","type":"Stop","detail":"interrupted"});
    let mut queued = json!({"at":11,"message_id":"Q","type":"UserPromptSubmit","delivery_state":"queued","detail":"input"});
    let read =
        |rows: Value| page(&json!({"agent":"opencode","history_truncated":true,"events":rows}));
    let mut c = read(json!([stable])).baseline();
    let mut legacy = serde_json::to_value(&c).unwrap();
    legacy.as_object_mut().unwrap().remove("queue_since");
    let mut legacy = serde_json::from_value(legacy).unwrap();
    let pending = read(json!([stable, stop, queued]));
    assert_eq!(pending.next(&mut c), Ok(Some("interrupted".into())));
    let mut c = serde_json::from_slice(&serde_json::to_vec(&c).unwrap()).unwrap();
    assert_eq!(
        pending.next(&mut c),
        Ok(Some("👤 You via Zerus\ninput".into()))
    );
    assert_eq!(pending.next(&mut c), Ok(None));
    let mut old = pending.baseline();
    queued["delivery_state"] = json!("not_delivered");
    let failed = read(json!([stable, stop, queued]));
    assert_eq!(failed.next(&mut legacy), Ok(Some("interrupted".into())));
    assert_eq!(
        failed.next(&mut legacy),
        Ok(Some("👤 You via Zerus\ninput".into()))
    );
    assert_eq!(failed.next(&mut c), Ok(None));
    assert_eq!(failed.next(&mut old), Ok(None));
    queued.as_object_mut().unwrap().remove("delivery_state");
    queued["at"] = json!(14);
    let delivered = read(json!([stable, stop, queued]));
    assert_eq!(delivered.next(&mut c), Ok(None));
    assert_eq!(delivered.next(&mut old), Ok(None));
    assert_eq!(delivered.next(&mut legacy), Ok(None));
}

#[test]
fn opencode_queued_text_can_be_removed_or_promoted_without_replay_or_false_gap() {
    let stable = json!({"at":10,"message_id":"A","type":"AgentMessage","detail":"old"});
    let mut queue = json!({"at":11,"message_id":"Q","type":"UserPromptSubmit","delivery_state":"queued","detail":"input"});
    let answer = json!({"at":14,"message_id":"B","type":"AgentMessage","detail":"reply"});
    let read =
        |rows: Value| page(&json!({"agent":"opencode","history_truncated":true,"events":rows}));
    let mut c = read(json!([stable])).baseline();
    let pending = read(json!([stable, queue]));
    assert_eq!(
        pending.next(&mut c),
        Ok(Some("👤 You via Zerus\ninput".into()))
    );
    queue["delivery_state"] = json!("not_delivered");
    let baseline = read(json!([stable, queue])).baseline();
    assert_eq!(c, baseline);
    assert_eq!(
        read(json!([stable, answer])).next(&mut c),
        Ok(Some("reply".into()))
    );
    queue.as_object_mut().unwrap().remove("delivery_state");
    queue["at"] = json!(13);
    let mut promoted = baseline;
    assert_eq!(read(json!([stable, queue])).next(&mut promoted), Ok(None));
    assert_eq!(
        read(json!([queue, answer])).next(&mut promoted),
        Ok(Some("reply".into()))
    );
    assert_eq!(read(json!([stable])).next(&mut promoted), Err(GAP));
}

#[test]
fn consumed_codex_queue_suppresses_only_an_unambiguous_hook_in_the_same_turn() {
    let guid = || Uuid::new_v4().to_string();
    let (turn, client, request) = (guid(), guid(), guid());
    let row = json!({"seq":10,"type":"UserPromptSubmit","run_id":"run","message_text":"Check","message_text_truncated":false,
        "codex_activity_turn":turn});
    let body = json!({"type":"UserMessageBody","source":"codex_transcript","conversation_id":"conversation",
        "at":10,"message_id":guid(),"detail":"Check","message_text_truncated":false,"codex_client_id":client,"codex_activity_turn":turn});
    let state = json!({"request_id":request,"run_id":"run","conversation_id":"conversation","native_queue_state":"consumed",
        "native_queued_message_id":guid(),"codex_client_id":client});
    let d = json!({"agent":"codex","cursor":10,"events":[row],"user_message_bodies":[body],"codex_task_queue_states":[state]});
    let render = |d: &Value| {
        let mut c = Cursor::default();
        c.remember(request.clone());
        page(d).next(&mut c).unwrap()
    };
    assert_eq!(render(&d), None);
    let mut paired = d.clone();
    paired["user_message_bodies"][0]["message_id"] = json!(format!("codex-client:{client}"));
    assert_eq!(render(&paired), None);
    paired["codex_task_queue_states"][0]["request_id"] = json!(guid());
    assert_eq!(render(&paired), Some("👤 You via Zerus\nCheck".into()));
    paired["codex_task_queue_states"][0]["request_id"] = json!(request);
    paired["user_message_bodies"][0]["message_id"] = json!(format!("codex-client:{}", guid()));
    assert_eq!(render(&paired), Some("👤 You via Zerus\nCheck".into()));
    for pointer in [
        "/events/0/codex_activity_turn",
        "/user_message_bodies/0/codex_client_id",
        "/user_message_bodies/0/codex_activity_turn",
        "/user_message_bodies/0/detail",
        "/codex_task_queue_states/0/native_queue_state",
        "/codex_task_queue_states/0/run_id",
    ] {
        let mut changed = d.clone();
        *changed.pointer_mut(pointer).unwrap() = json!(guid());
        assert_eq!(
            render(&changed),
            Some("👤 You via Zerus\nCheck".into()),
            "{pointer}"
        );
    }
    let mut ambiguous = d.clone();
    ambiguous["codex_busy_activity_matches"] = json!([
        {"native_seq":10,"request_id":guid()},
        {"native_seq":10,"request_id":guid()}
    ]);
    assert_eq!(render(&ambiguous), Some("👤 You via Zerus\nCheck".into()));
    let mut ambiguous = d;
    ambiguous["message_events"] = json!([row]);
    ambiguous["message_events"][0]["seq"] = json!(9);
    assert_eq!(render(&ambiguous), Some("👤 You via Zerus\nCheck".into()));
}

#[test]
fn old_text_progress_keeps_its_original_markdown_offsets_after_upgrade() {
    let text = "Original reply\n\n![Screen](screenshot.png)";
    let page = page(&json!({"agent":"codex","cursor":1,"events":[
        {"type":"Stop","seq":1,"run_id":"run","message_text":text}]}));
    let old = page.publication(1, None, text.into(), None).unwrap();
    let before = Cursor::default();
    let resumed = page
        .outgoing(&mut before.clone(), Some((&before, &old.digest)))
        .unwrap()
        .unwrap();
    assert_eq!(resumed.digest, old.digest);
    assert_eq!(resumed.text, text);
    assert!(resumed.files.is_none());
    let fresh = page.outgoing(&mut before.clone(), None).unwrap().unwrap();
    assert_eq!(fresh.text, "Original reply");
    assert!(matches!(fresh.files, Some(Files::Reply(_))));
}

#[test]
fn snapshot_and_delayed_kimi_finals_share_the_same_picture_path() {
    let text = "[Screenshot](screen.jpg)";
    let snapshot = page(&json!({"agent":"opencode","events":[
        {"type":"AgentMessage","message_id":"first","at":1,"detail":text}]}));
    let stop = page(&json!({"agent":"kimi","cursor":1,"events":[
        {"type":"Stop","run_id":"run","seq":1,"kimi_turn_id":10}]}));
    let mut cursor = Cursor::default();
    assert!(stop.outgoing(&mut cursor, None).unwrap().is_none());
    let delayed = page(
        &json!({"agent":"kimi","cursor":1,"events":[],"provider_messages":[
        {"type":"AgentMessage","source":"kimi_wire","message_phase":"final","detail":text,"kimi_turn_id":10}]}),
    );
    for (page, mut cursor) in [(snapshot, Cursor::default()), (delayed, cursor)] {
        let reply = page.outgoing(&mut cursor, None).unwrap().unwrap();
        assert_eq!(reply.text, "Screenshot");
        assert!(matches!(reply.files, Some(Files::Reply(_))));
        assert!(page.outgoing(&mut cursor, None).unwrap().is_none());
    }
}

#[test]
fn language_or_version_change_does_not_invalidate_owner_progress() {
    let p = page(&json!({"cursor":1,"events":[
        {"type":"UserPromptSubmit","run_id":"run","seq":1,"detail":"Hello"}
    ]}));
    let cursor = Cursor::default();
    let fresh = p.outgoing(&mut cursor.clone(), None).unwrap().unwrap();
    assert_eq!(fresh.text, "👤 You via Zerus\nHello");
    assert!(fresh.heading);
    for (heading, marked) in [("👤 Вы через Zerus", true), ("Zerus →", false)] {
        let old = p
            .publication(1, None, format!("{heading}\nHello"), None)
            .unwrap();
        let resumed = p
            .outgoing(&mut cursor.clone(), Some((&cursor, &old.digest)))
            .unwrap()
            .unwrap();
        assert_eq!(resumed.digest, old.digest);
        assert_eq!(resumed.text, old.text);
        assert_eq!(resumed.heading, marked);
    }
}
