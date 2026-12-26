use super::*;

fn package() -> Value {
    json!({"id":"ember.focus","version":"1.0.0","digest":"f".repeat(64),
           "permissions":["session.progress.render/1"]})
}

fn profile() -> String {
    json!({"schema":2,"name":"Studio","extensions":{},"launchers":{},"options":{},
           "launcherOrder":null,"planOrder":[],"overview":{"order":[],"wide":{},"hidden":{}},
           "packages":[package()]})
    .to_string()
}

fn devices(count: usize) -> String {
    let rows = (0..count)
        .map(|i| {
            json!({
                "device":format!("desk-{i}"),"client":"desktop",
                "group":if i == 0 {"trial"} else {"lab"}
            })
        })
        .collect::<Vec<_>>();
    json!({"schema":1,"maxAgeSeconds":60,"devices":rows}).to_string()
}

fn reject_key(_: &str) -> bool {
    false
}

#[test]
fn desktop_group_counts_cover_all_pages_and_preserve_cli_output() {
    let text = devices(18);
    let desired = profile();
    let first = report(&desired, &text, None, 1, None, 100, reject_key).unwrap();
    assert!(first.get("groups").is_none());
    assert_eq!(first["nextPage"], 2);
    let pin = first["sha256"].as_str();
    for (group, page, digest, selected, visible) in [
        (None, 1, None, 18, 16),
        (None, 2, pin, 18, 2),
        (Some("trial"), 1, None, 1, 1),
    ] {
        let mut desktop =
            report_with_groups(&desired, &text, group, page, digest, 100, reject_key).unwrap();
        assert_eq!(desktop["groups"], json!({"lab":17,"trial":1}));
        assert_eq!(desktop["selected"], selected);
        assert_eq!(desktop["pageCounts"]["hold"], visible);
        desktop.as_object_mut().unwrap().remove("groups");
        assert_eq!(
            desktop,
            report(&desired, &text, group, page, digest, 100, reject_key).unwrap()
        );
    }
}

#[test]
fn reports_enforce_limits_without_cli_parsing_or_file_io() {
    let text = devices(18);
    let desired = profile();
    let view =
        |group, page, pin| report_with_groups(&desired, &text, group, page, pin, 100, reject_key);
    let wrong = "1".repeat(64);
    assert_eq!(view(None, 0, None), Err("usage"));
    assert_eq!(view(None, 2, None), Err("usage"));
    assert_eq!(view(None, 2, Some("bad")), Err("usage"));
    assert_eq!(view(None, 2, Some(&wrong)), Err("digest_mismatch"));
    assert_eq!(view(Some(""), 1, None), Err("usage"));
    assert_eq!(view(Some("trial"), 2, Some(&wrong)), Err("usage"));
    assert_eq!(view(Some("trial"), 1, Some(&wrong)), Err("usage"));
    assert_eq!(view(Some("lab"), 1, None), Err("group"));
    assert_eq!(view(Some("none"), 1, None), Err("group"));
    let check = |p: &str, f: &str| report(p, f, None, 1, None, 100, reject_key);
    assert_eq!(check(&desired, &devices(257)), Err("fleet"));
    assert_eq!(
        check(&" ".repeat(MAX_PROFILE_BYTES + 1), &text),
        Err("input")
    );
    assert_eq!(
        check(&desired, &" ".repeat(MAX_FLEET_BYTES + 1)),
        Err("input")
    );
}

#[test]
fn rollback_withdrawal_survives_export_and_holds_a_matching_device() {
    let mut row = package();
    row.as_object_mut().unwrap().extend(
        json!({"compatible":true,"enabled":true,"blocked":false,"rollbackBlocked":false,
               "withdrawn":false,"rollbackDigest":"a".repeat(64),"rollbackVersion":"0.9.0"})
        .as_object()
        .unwrap()
        .clone(),
    );
    let mut reply = json!({"mode":"status","apiVersion":1,"revision":3,"packages":[row],
                           "incidents":null});
    let capture = |r| snapshot(r, "desk", 100, reject_key, |_, _, _, _| false);
    let device = |saved: &Value| {
        let text = json!({"schema":1,"maxAgeSeconds":60,"devices":[
            {"device":"desk","client":"desktop","group":"trial","snapshot":saved}]})
        .to_string();
        report(&profile(), &text, None, 1, None, 101, reject_key).unwrap()["devices"][0].clone()
    };
    let legacy = capture(reply.clone()).unwrap();
    assert_eq!(legacy["inventory"]["packages"], reply["packages"]);
    assert_eq!(device(&legacy)["state"], "match");

    reply["packages"][0]["rollbackWithdrawn"] = json!(true);
    let saved = capture(reply.clone()).unwrap();
    let result = device(&saved);
    assert_eq!(result["state"], "hold");
    assert_eq!(result["reason"], "incident");
    assert_eq!(result["packages"][0]["status"], "match");
    let current = &result["packages"][0]["installed"];
    assert_eq!(current["rollbackWithdrawn"], true);
    assert_eq!(current["withdrawn"], false);
    assert_eq!(current["rollbackBlocked"], false);

    let mut extra = saved.clone();
    extra["inventory"]["packages"][0]["id"] = json!("ember.extra");
    let other = device(&extra);
    assert_eq!(other["reason"], "incident");
    assert_eq!(other["extra"][0]["rollbackWithdrawn"], true);

    for bad in [Value::Null, json!(false), json!("yes")] {
        let mut malformed = saved.clone();
        malformed["inventory"]["packages"][0]["rollbackWithdrawn"] = bad;
        assert_eq!(device(&malformed)["reason"], "invalidOrUnsupportedSnapshot");
    }
    let item = reply["packages"][0].as_object_mut().unwrap();
    item.remove("rollbackDigest");
    item.remove("rollbackVersion");
    assert_eq!(capture(reply), Err("fleet"));
}

#[test]
fn only_verified_status_can_supply_the_active_block_list() {
    // The actual signature checks live in the extension contract. Use a
    // deterministic verifier here to exercise all of its input bindings.
    let verify = |text: &str, operator: &str, reviewer: &str, at: u64| {
        text.contains("privacy") && operator == "one" && reviewer == "two" && at == 99
    };
    let mut row = package();
    let event = json!({"action":"block","reason":"privacy","id":row["id"],
                       "version":row["version"],"digest":row["digest"]});
    row.as_object_mut().unwrap().extend(
        json!({"compatible":true,"enabled":true,
        "withdrawn":false,"blocked":true,"rollbackBlocked":false})
        .as_object()
        .unwrap()
        .clone(),
    );
    let mut native = json!({"mode":"status","apiVersion":1,"revision":3,"packages":[row],
        "incidents":{"operator":"one","reviewer":"two","checkedAt":99,
        "document":{"bulletin":{"events":[event]}}}});
    let capture = |reply: Value| snapshot(reply, "desk", 100, reject_key, verify);
    let saved = capture(native.clone()).unwrap();
    assert_eq!(saved["incidents"]["blocks"].as_array().unwrap().len(), 1);
    assert!(!saved.to_string().contains("privacy"));
    let text = json!({"schema":1,"maxAgeSeconds":60,"devices":[
        {"device":"desk","client":"desktop","group":"trial","snapshot":saved}]})
    .to_string();
    let report = report(&profile(), &text, None, 1, None, 101, reject_key).unwrap();
    assert_eq!(
        report["devices"][0]["packages"][0]["status"],
        "targetBlocked"
    );
    native["mode"] = json!("review");
    assert_eq!(capture(native.clone()), Err("fleet"));
    native["mode"] = json!("status");
    native["incidents"]["checkedAt"] = json!(100);
    assert_eq!(capture(native.clone()), Err("fleet"));
    native["incidents"] = Value::Null;
    assert_eq!(capture(native), Err("fleet"));
}
