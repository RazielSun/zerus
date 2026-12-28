use super::*;

const STARTER: &str =
    include_str!("../../../../../../../crates/extension-contract/examples/workflow.json");
const BENCHMARK: &str =
    include_str!("../../../../../../../examples/extensions/teams-benchmark.json");
const PACKAGE: &str = "ember.workflow";

fn enable(home: &Home, manifest: &str) -> Value {
    home.install(manifest);
    home.change(PACKAGE, "enable");
    home.pin(PACKAGE)
}

fn create(revision: u64, task: &str) -> Value {
    let mut request = write(revision, task, "create");
    request["stages"] = json!(["implement", "verify"]);
    request
}

fn act(home: &Home, pin: &Value, task: &str, verb: &str) -> Value {
    let page = home.list(pin);
    let current = page["tasks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["task"] == task)
        .unwrap();
    let mut req = write(page["revision"].as_u64().unwrap(), task, verb);
    req["stage"] = current["stage"].clone();
    req["attempt"] = current["attempt"].clone();
    let reply = home.board(pin, req).unwrap();
    let receipt = &reply["receipt"];
    assert_eq!(receipt["stage"], current["stage"]);
    assert_eq!(receipt["round"], current["round"]);
    let recovered = home
        .board(
            pin,
            json!({"action":"receipt","requestId":receipt["requestId"]}),
        )
        .unwrap();
    assert_eq!(recovered["receipt"], *receipt);
    receipt.clone()
}

// The native Teams pipeline reads this exact fixture in
// crates/team-plan/tests/extension_benchmark.rs. The second consumer drives
// the public board protocol with distinct worker and reviewer credentials.
#[test]
fn teams_verdict_destinations_match_an_installed_package() {
    let fixture: Value = serde_json::from_str(BENCHMARK).unwrap();
    assert_eq!(fixture["schema"], 1);
    let cases = fixture["cases"].as_array().unwrap();
    assert_eq!(cases.len(), 2);
    for case in cases {
        let home = Home::new();
        let original = enable(&home, STARTER);
        let mut lead = original.clone();
        lead["token"] =
            home.board(&original, access(0, "protect")).unwrap()["credential"]["token"].clone();
        let mut grant = access(1, "grant");
        grant["role"] = json!("member");
        let issued = home.board(&lead, grant).unwrap();
        let mut member = original;
        member["token"] = issued["credential"]["token"].clone();
        let name = case["task"].as_str().unwrap();
        let mut req = create(2, name);
        req["memberId"] = issued["credential"]["memberId"].clone();
        assert_eq!(home.list(&lead)["workflow"], fixture["workflow"]);
        home.board(&lead, req).unwrap();
        for step in case["steps"].as_array().unwrap() {
            let row = &home.list(&member)["tasks"][0];
            assert_eq!(row["round"], step["round"]);
            assert_eq!(row["stage"], 1);
            assert_eq!(row["status"], "todo");
            for stage in 1..=2 {
                let receipt = act(&home, &member, name, "start");
                assert_eq!(receipt["stage"], stage);
                act(&home, &member, name, "submit");
                if stage == 1 {
                    act(&home, &lead, name, "accept");
                }
            }
            let page = home.list(&lead);
            let mut verdict = write(
                page["revision"].as_u64().unwrap(),
                name,
                if step["verdict"] == "pass" {
                    "accept"
                } else {
                    "return"
                },
            );
            verdict["stage"] = json!(2);
            verdict["attempt"] = page["tasks"][0]["attempt"].clone();
            assert_eq!(
                home.board(&member, verdict.clone()),
                Err(Error::Permissions)
            );
            if step["round"] == 2 {
                let mut stale = verdict.clone();
                stale["attempt"] = json!(2);
                assert_eq!(home.board(&lead, stale), Err(Error::Stale));
            }
            let result = home.board(&lead, verdict.clone()).unwrap();
            let receipt = &result["receipt"];
            assert_eq!(receipt["round"], step["round"]);
            assert_eq!(receipt["stageName"], "verify");
            assert_eq!(receipt["nextRound"], step["nextRound"]);
            assert_eq!(home.board(&lead, verdict), Err(Error::Stale));
            let page = home.list(&member);
            let row = &page["tasks"][0];
            assert_eq!(row["stage"], receipt["nextStage"]);
            assert_eq!(row["round"], step["nextRound"]);
            assert_eq!(row["escalated"], receipt["escalated"]);
            match step["expect"].as_str().unwrap() {
                "implement" => {
                    assert_eq!(row["stage"], 1);
                    assert_eq!(row["status"], "todo");
                }
                "accepted" => assert_eq!(row["status"], "accepted"),
                "lead" => {
                    assert_eq!(row["status"], "review");
                    assert_eq!(row["escalated"], true);
                    for verb in ["accept", "return", "reassign"] {
                        let mut req = write(page["revision"].as_u64().unwrap(), name, verb);
                        req["stage"] = json!(2);
                        req["attempt"] = json!(4);
                        if verb == "reassign" {
                            req["memberId"] = row["memberId"].clone();
                        }
                        assert_eq!(home.board(&lead, req), Err(Error::Conflict));
                    }
                    let reassigned = act(&home, &lead, name, "reassign");
                    assert_eq!(reassigned["nextStage"], 1);
                    assert_eq!(reassigned["nextRound"], 1);
                    assert_eq!(reassigned["escalated"], false);
                    assert_eq!(act(&home, &lead, name, "start")["attempt"], 5);
                }
                _ => panic!("unrecognized benchmark case"),
            }
        }
    }
}

#[test]
fn workflow_is_pinned_per_task_and_tab_across_update_and_rollback() {
    let home = Home::new();
    let first = enable(&home, STARTER);
    let tab = linked(&first, 12, 34);
    let workflow = home.list(&first)["workflow"].clone();
    assert_eq!(home.list(&tab)["workflow"], workflow);
    for invalid in [write(0, "release", "create"), {
        let mut changed = create(0, "release");
        changed["stages"] = json!(["verify", "implement"]);
        changed
    }] {
        assert_eq!(home.board(&tab, invalid), Err(Error::Conflict));
    }
    home.board(&tab, create(0, "release")).unwrap();
    for op in ["start", "submit", "accept", "start", "submit"] {
        act(&home, &tab, "release", op);
    }
    let mut next: Value = serde_json::from_str(STARTER).unwrap();
    next["version"] = json!("1.1.0");
    next["contributes"][0]["workflow"]["stages"][1]["onReturn"] = json!("verify");
    let pin = enable(&home, &next.to_string());
    assert_eq!(
        home.board(&tab, decision(6, "return", 2, 2)),
        Err(Error::Stale)
    );
    assert_eq!(act(&home, &pin, "release", "return")["nextStage"], 1);
    home.board(&pin, create(7, "later")).unwrap();
    for op in ["start", "submit", "accept", "start", "submit"] {
        act(&home, &pin, "later", op);
    }
    home.change(PACKAGE, "rollback");
    home.change(PACKAGE, "enable");
    let pin = home.pin(PACKAGE);
    assert_eq!(home.list(&pin)["workflow"], workflow);
    assert_eq!(act(&home, &pin, "later", "return")["nextStage"], 2);
    let page = home
        .board(&pin, json!({"action":"sync","after":0}))
        .unwrap();
    assert_eq!(page["tasks"][0]["workflow"], workflow);
    assert_eq!(
        page["tasks"][1]["workflow"],
        next["contributes"][0]["workflow"]
    );
    assert_eq!(page["events"][6]["nextStage"], 1);
    assert_eq!(page["events"][13]["nextStage"], 2);
}

#[test]
fn a_protected_lead_assignment_cannot_reset_an_escalation_by_renaming_it() {
    let home = Home::new();
    let mut package: Value = serde_json::from_str(STARTER).unwrap();
    package["contributes"][0]["workflow"]["maxRounds"] = json!(1);
    let pin = enable(&home, &package.to_string());
    let mut lead = pin.clone();
    lead["token"] = home.board(&pin, access(0, "protect")).unwrap()["credential"]["token"].clone();
    let mut grant = access(1, "grant");
    grant["role"] = json!("lead");
    let mut other = pin;
    other["token"] = home.board(&lead, grant).unwrap()["credential"]["token"].clone();
    home.board(&lead, create(2, "release")).unwrap();
    act(&home, &lead, "release", "start");
    act(&home, &lead, "release", "submit");
    assert_eq!(act(&home, &other, "release", "return")["escalated"], true);
    assert_eq!(
        home.board(&other, decision(6, "reassign", 1, 1)),
        Err(Error::Conflict)
    );
    assert_eq!(home.list(&lead)["tasks"][0]["escalated"], true);
}

#[test]
fn migration_is_atomic_and_legacy_tasks_keep_their_own_stages() {
    let home = Home::new();
    let old = home.enabled();
    let version = || {
        rusqlite::Connection::open(path(&home))
            .unwrap()
            .query_row("PRAGMA user_version", [], |row| row.get::<_, u32>(0))
            .unwrap()
    };
    home.board(&old, create(0, "prior")).unwrap();
    let updated = STARTER.replace(PACKAGE, ID).replace("1.0.0", "2.0.0");
    home.install(&updated);
    home.change(ID, "enable");
    let pin = home.pin(ID);
    assert_eq!(home.board(&pin, create(1, "prior")), Err(Error::Conflict));
    assert_eq!(version(), 2);
    let db = rusqlite::Connection::open(path(&home)).unwrap();
    db.execute_batch(
        "CREATE TRIGGER interrupt BEFORE UPDATE ON events
        BEGIN SELECT RAISE(ABORT,'interrupted'); END;",
    )
    .unwrap();
    assert_eq!(home.board(&pin, create(1, "new")), Err(Error::Storage));
    db.execute_batch("DROP TRIGGER interrupt;").unwrap();
    assert_eq!(version(), 2);
    assert_eq!(home.list(&pin)["revision"], 1);
    assert_eq!(home.list(&pin)["tasks"].as_array().unwrap().len(), 1);
    home.board(&pin, create(1, "new")).unwrap();
    assert_eq!(version(), 3);
    for action in ["start", "submit", "accept", "start", "submit", "return"] {
        let event = act(&home, &pin, "prior", action);
        assert!(event.get("nextStage").is_none());
    }
    let page = home.list(&pin);
    assert_eq!(page["tasks"][1]["stage"], 2);
    assert!(page["tasks"][1].get("workflow").is_none());
}
