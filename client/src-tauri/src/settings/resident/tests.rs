use super::*;

const TOKEN: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa";
const OTHER: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaab";
const MESSAGE: &str = "Run 50% of <this> %s %1 %n";

fn pin() -> Value {
    json!({"generation":"12345678-0000-4000-8000-0123456789ab","revision":4})
}

fn entry() -> Value {
    json!({
        "pin":pin(), "id":"ember.review", "sha256":"f".repeat(64), "enabled":true,
        "status":"idle",
        "target":{
            "name":"codex/example/work",
            "sessionId":"12345678-1000-4000-8000-0123456789ab",
            "runId":"12345678-2000-4000-8000-0123456789ab",
            "conversationId":"12345678-3000-4000-8000-0123456789ab",
        },
        "page":{"title":"Progress","rows":[{"label":"Stage","value":"1"}],"actions":[]},
        "tab":{"title":"Steps","rows":[],"actions":[{"id":7,"label":"Run"}]},
        "pending":{"text":MESSAGE,"token":TOKEN}, "admitted":false, "last":null,
    })
}

fn list(item: &Value) -> Result<Reply> {
    reply(&serde_json::to_vec(&json!({"entries":[item]})).unwrap())
}

fn approval() -> Request {
    serde_json::from_value(json!({"op":"approve","pin":pin(),"token":TOKEN})).unwrap()
}

#[test]
fn the_webview_cannot_submit_a_review_a_module_or_ambient_confirmation() {
    for bad in [
        json!({"op":"list","path":"/tmp/example"}),
        json!({"op":"install","module":"example.wasm"}),
        json!({"op":"approve","pin":pin(),"review":{}}),
        json!({"op":"approve","pin":pin(),"token":TOKEN,"confirmed":true}),
        json!({"op":"approve","pin":pin(),"token":TOKEN,"text":"Changed"}),
        json!({"op":"approve","pin":pin(),"token":TOKEN,"target":entry()["target"]}),
        json!({"op":"act","pin":pin(),"id":1.5}),
        json!({"op":"reject","pin":{"generation":TOKEN,"revision":4,"session":OTHER}}),
        json!({"op":"retire","pin":pin()}),
    ] {
        assert!(serde_json::from_value::<Request>(bad).is_err());
    }
}

#[test]
fn noncanonical_or_unbounded_identifiers_never_reach_the_cli() {
    for bad in [
        json!({"op":"approve","pin":pin(),"token":TOKEN.to_uppercase()}),
        json!({"op":"approve","pin":pin(),"token":uuid::Uuid::nil().to_string()}),
        json!({"op":"act","pin":pin(),"id":0}),
        json!({"op":"act","pin":{"generation":TOKEN,"revision":0},"id":7}),
        json!({"op":"reject","pin":{"generation":TOKEN,"revision":1_u64<<53}}),
        json!({"op":"revoke","pin":{"generation":"bad","revision":1}}),
    ] {
        let request = serde_json::from_value(bad).unwrap();
        assert_eq!(
            execute(
                request,
                |_| panic!("unexpected exchange"),
                |_, _| panic!("unexpected dialog")
            )
            .err(),
            Some("invalid")
        );
    }
    assert!(invocation(&json!({"op":"approve","text":"x".repeat(8192)})).is_err());
}

#[test]
fn list_act_and_reject_are_bounded_data_on_stdin_only() {
    for req in [
        json!({"op":"list"}),
        json!({"op":"act","id":7,"pin":pin()}),
        json!({"op":"reject","pin":pin()}),
    ] {
        let mut calls = 0;
        execute(
            serde_json::from_value(req.clone()).unwrap(),
            |wire| {
                calls += 1;
                let call = invocation(&wire)?;
                assert_eq!(call.args, ["extension", "resident"]);
                assert_eq!(
                    serde_json::from_slice::<Value>(&call.stdin.unwrap()).unwrap(),
                    req
                );
                assert!(call.request_id.is_none());
                list(&entry())
            },
            |_, _| panic!("unexpected dialog"),
        )
        .unwrap();
        assert_eq!(calls, 1);
    }
}

#[test]
fn only_the_freshly_displayed_proposal_is_submitted_once_even_if_its_receipt_is_lost() {
    let source = entry();
    let mut calls = vec![];
    let displayed = std::cell::Cell::new(false);
    let result = execute(
        approval(),
        |wire| {
            calls.push(wire);
            if calls.len() == 1 {
                assert!(!displayed.get());
                list(&source)
            } else {
                assert!(displayed.get());
                Err("unknown")
            }
        },
        |service, message| {
            assert_eq!(message, Some(MESSAGE));
            let body = dialog_body(service, message);
            for field in ["name", "sessionId", "runId", "conversationId"] {
                assert!(body.contains(source["target"][field].as_str().unwrap()));
            }
            assert!(body.contains("ember.review"));
            assert!(body.contains(&"f".repeat(64)));
            assert!(body.ends_with("\nRun 50%% of <this> %%s %%1 %%n"));
            assert!(!displayed.replace(true));
            Ok(true)
        },
    );
    assert_eq!(result.err(), Some("unknown"));
    assert_eq!(
        calls,
        [
            json!({"op":"list"}),
            json!({"op":"approve","pin":pin(),"review":{
                "id":source["id"], "sha256":source["sha256"], "target":source["target"],
                "token":TOKEN, "text":MESSAGE,
            }}),
        ]
    );
}

#[test]
fn a_replaced_disabled_unsettled_or_unavailable_proposal_never_offers_confirmation() {
    for (field, value) in [
        ("pin", json!({"generation":TOKEN,"revision":4})),
        (
            "pin",
            json!({"generation":pin()["generation"],"revision":5}),
        ),
        ("pending", json!({"token":OTHER,"text":MESSAGE})),
        ("pending", Value::Null),
        ("admitted", json!(true)),
        ("last", json!({"token":OTHER,"outcome":"unknown"})),
        ("last", json!({"token":TOKEN,"outcome":"accepted"})),
        ("status", json!("busy")),
        ("status", json!("waiting")),
        ("status", json!("offline")),
        ("status", json!("paused")),
        ("status", json!("fault")),
        ("enabled", json!(false)),
    ] {
        let mut item = entry();
        item[field] = value;
        if item["enabled"] == false {
            item["status"] = json!("fault");
            item["pending"] = Value::Null;
        }
        let result = execute(
            approval(),
            |req| {
                assert_eq!(req, json!({"op":"list"}));
                list(&item)
            },
            |_, _| panic!("unexpected dialog"),
        );
        assert_eq!(result.err(), Some("stale"));
    }
}

#[test]
fn native_recovery_or_a_mode_change_can_veto_approval_but_never_prevent_revoke() {
    for ready in [false, true] {
        let allowed = std::cell::Cell::new(ready);
        let shown = std::cell::Cell::new(false);
        let result = execute(
            approval(),
            |request| {
                assert_eq!(request, json!({"op":"list"}));
                list(&entry())
            },
            |_, message| {
                guarded_confirmation(
                    message.is_some(),
                    || allowed.get(),
                    || {
                        shown.set(true);
                        allowed.set(false);
                        Ok(true)
                    },
                )
            },
        );
        assert_eq!(result.err(), Some("stale"));
        assert_eq!(shown.get(), ready);
    }
    assert_eq!(guarded_confirmation(true, || true, || Ok(true)), Ok(true));
    assert_eq!(guarded_confirmation(false, || false, || Ok(true)), Ok(true));
    assert_eq!(
        guarded_confirmation(false, || false, || Ok(false)),
        Ok(false)
    );
}

#[test]
fn terminal_commands_and_messages_that_would_be_trimmed_are_never_confirmed() {
    for text in ["/help", "!example", " leading", "trailing "] {
        let mut item = entry();
        item["pending"]["text"] = json!(text);
        let result = execute(
            approval(),
            |req| {
                assert_eq!(req, json!({"op":"list"}));
                list(&item)
            },
            |_, _| panic!("unexpected dialog"),
        );
        assert_eq!(result.err(), Some("invalid"));
    }
}

#[test]
fn cancelling_either_dialog_never_sends_or_revokes() {
    let revoke = json!({"op":"revoke","pin":pin()});
    for request in [approval(), serde_json::from_value(revoke.clone()).unwrap()] {
        let result = execute(
            request,
            |req| {
                assert_eq!(req, json!({"op":"list"}));
                list(&entry())
            },
            |_, _| Ok(false),
        );
        assert_eq!(result.err(), Some("cancelled"));
    }
}

#[test]
fn timers_cannot_starve_revoke_and_reinstalls_never_inherit_it() {
    for (field, value) in [
        ("/pin/revision", json!(5)),
        ("/pin/revision", json!(3)),
        ("/pin/generation", json!(OTHER)),
        ("/id", json!("ember.another")),
        ("/sha256", json!("b".repeat(64))),
        ("/target/runId", json!(OTHER)),
    ] {
        let advancing = field == "/pin/revision" && value == 5;
        let mut current = entry();
        *current.pointer_mut(field).unwrap() = value;
        let mut calls = vec![];
        let result = execute(
            serde_json::from_value(json!({"op":"revoke","pin":pin()})).unwrap(),
            |req| {
                calls.push(req);
                if calls.len() == 1 {
                    list(&entry())
                } else {
                    list(&current)
                }
            },
            |_, message| {
                assert!(message.is_none());
                Ok(true)
            },
        );
        let read = json!({"op":"list"});
        if advancing {
            assert!(result.is_ok());
            assert_eq!(
                calls,
                [
                    read.clone(),
                    read,
                    json!({"op":"revoke","pin":current["pin"]})
                ]
            );
        } else {
            assert_eq!(result.err(), Some("stale"));
            assert_eq!(calls, [read.clone(), read]);
        }
    }
}

#[test]
fn malformed_or_ambiguous_cli_data_cannot_supply_native_consent() {
    for (field, value) in [
        ("/pending/text", json!("A\nnew line")),
        ("/pending/text", json!("ы".repeat(257))),
        ("/target/name", json!("name\u{202e}reversed")),
        ("/target/sessionId", json!(TOKEN.to_uppercase())),
        ("/target/runId", json!("not a run")),
        (
            "/target/conversationId",
            json!(uuid::Uuid::nil().to_string()),
        ),
        ("/id", json!("zerus.role")),
        ("/sha256", json!("F".repeat(64))),
        ("/tab/actions/0/id", json!(0)),
    ] {
        let mut item = entry();
        *item.pointer_mut(field).unwrap() = value;
        assert!(list(&item).is_err(), "{field}");
    }
    let mut item = entry();
    item["page"]["html"] = json!("<b>test</b>");
    assert!(list(&item).is_err());
    let mut entries = vec![entry(), entry()];
    let read = |items: &[Value]| reply(&serde_json::to_vec(&json!({"entries":items})).unwrap());
    assert!(read(&entries).is_err());
    entries.resize(5, entry());
    for (i, item) in entries.iter_mut().enumerate() {
        item["pin"]["generation"] = json!(uuid::Uuid::from_u128((i + 1) as u128).to_string());
    }
    assert_eq!(read(&entries[..4]).unwrap().entries.len(), 4);
    assert!(read(&entries).is_err());
}

#[cfg(unix)]
#[test]
fn only_native_profile_paths_and_a_fixed_search_path_reach_the_child() {
    let profile = |key: &str| match key {
        "HOME" => Some(OsString::from("/home/example")),
        "HGS_STATE_DIR" => Some("/srv/state".into()),
        "HGS_CONFIG_DIR" => Some("/srv/config".into()),
        "XDG_STATE_HOME" => Some("/srv/xdg".into()),
        "TMUX_TMPDIR" => Some("/srv/socket".into()),
        "PATH" | "TMUX" | "LD_PRELOAD" => Some("/not/forwarded".into()),
        _ => None,
    };
    let env = environment(profile).unwrap();
    assert_eq!(env.len(), 6);
    assert!(env.contains(&("PATH", SEARCH_PATH.to_owned())));
    for key in [
        "HOME",
        "HGS_STATE_DIR",
        "HGS_CONFIG_DIR",
        "XDG_STATE_HOME",
        "TMUX_TMPDIR",
    ] {
        assert!(env.contains(&(key, profile(key).unwrap().into_string().unwrap())));
        assert!(environment(|k| if k == key {
            Some("relative".into())
        } else {
            profile(k)
        })
        .is_err());
    }
    for key in [
        "HGS_SESSION",
        "HGS_SESSION_ID",
        "HGS_RUN_ID",
        "HGS_AGENT",
        "ZERUS_CLIENT_REPLAY",
        "ZERUS_CLIENT_HGS",
    ] {
        assert!(environment(|k| if k == key {
            Some("/tmp/example".into())
        } else {
            profile(k)
        })
        .is_err());
    }
    assert!(environment(|_| None).is_err());
}
