use super::*;
use serde_json::{json, Value};

const LEAD: &str = "owner";
const A: &str = "10000000-0000-4000-8000-000000000001";
const B: &str = "10000000-0000-4000-8000-000000000002";
const C: &str = "10000000-0000-4000-8000-000000000003";

struct Lab {
    plan: Plan,
    active: BTreeSet<String>,
    workflow: Workflow,
    engine: Engine,
}

impl Lab {
    fn new() -> Self {
        Self {
            plan: Plan::default(),
            active: [A, B, C].map(str::to_owned).into(),
            workflow: serde_json::from_value(json!({
                "api":"board.workflow/1","maxRounds":2,
                "stages":[{"id":"write","onReturn":"write"},{"id":"verify","onReturn":"write"}]
            }))
            .unwrap(),
            engine: serde_json::from_value(json!({
                "api":"team.engine/1","roles":["developer","reviewer"],"strategy":"fifo",
                "views":[{"id":"plan","kind":"graph","title":"Tasks"}]
            }))
            .unwrap(),
        }
    }

    fn send(&mut self, actor: &str, cmd: Value) -> Result<()> {
        self.dispatch(actor, cmd).map(drop)
    }

    fn dispatch(&mut self, actor: &str, cmd: Value) -> Result<Option<Vec<Assignment>>> {
        self.plan.apply(
            &serde_json::from_value(cmd).unwrap(),
            actor,
            actor == LEAD,
            &self.active,
            &self.workflow,
            &self.engine,
        )
    }

    fn reject(&mut self, actor: &str, cmd: Value, error: Error) {
        let before = json!(self.plan);
        assert_eq!(self.send(actor, cmd), Err(error));
        assert_eq!(json!(self.plan), before);
    }

    fn staff(&mut self, id: &str, roles: &[&str]) {
        self.send(LEAD, json!({"op":"staff","memberId":id,"roles":roles}))
            .unwrap();
    }

    fn create(&mut self, id: &str, deps: &[&str]) {
        self.send(
            LEAD,
            json!({"op":"create","task":id,"title":"Write docs","dependsOn":deps}),
        )
        .unwrap();
    }

    fn tick(&mut self) {
        self.send(LEAD, json!({"op":"tick"})).unwrap();
    }

    fn report(&mut self, task: &str, actor: &str, attempt: u32) {
        self.send(actor, json!({"op":"start","task":task,"attempt":attempt}))
            .unwrap();
        self.send(
            actor,
            json!({"op":"submit","task":task,"attempt":attempt,"note":"Done"}),
        )
        .unwrap();
    }

    fn approve(&mut self, task: &str, actor: &str, attempt: u32) {
        self.report(task, actor, attempt);
        self.send(LEAD, json!({"op":"accept","task":task,"attempt":attempt}))
            .unwrap();
    }
}

#[test]
fn the_writer_cannot_approve_or_verify_and_a_vacancy_needs_new_staff() {
    let mut l = Lab::new();
    l.staff(A, &["developer", "reviewer"]);
    l.create("docs", &[]);
    for cmd in [
        json!({"op":"staff","memberId":B,"roles":["developer"]}),
        json!({"op":"tick"}),
        json!({"op":"schedule","enabled":true}),
        json!({"op":"cancel","task":"docs"}),
    ] {
        l.reject(A, cmd, Error::Permissions);
    }
    l.tick();
    for actor in [B, LEAD] {
        l.reject(
            actor,
            json!({"op":"start","task":"docs","attempt":1}),
            Error::Permissions,
        );
    }
    l.report("docs", A, 1);
    let accept = json!({"op":"accept","task":"docs","attempt":1});
    l.reject(A, accept.clone(), Error::Permissions);
    l.send(LEAD, accept).unwrap();
    l.tick();
    let row = &l.plan.tasks[0];
    assert_eq!(
        (row.status, row.stage, row.member_id.as_ref()),
        (Vacant, 2, None)
    );
    l.staff(B, &["reviewer"]);
    l.tick();
    l.reject(
        A,
        json!({"op":"start","task":"docs","attempt":2}),
        Error::Permissions,
    );
    l.approve("docs", B, 2);
    assert_eq!(l.plan.tasks[0].status, Accepted);
}

#[test]
fn all_earlier_writers_are_excluded_even_after_handoff_and_reopen() {
    let mut l = Lab::new();
    l.staff(A, &["developer"]);
    l.staff(B, &["reviewer"]);
    l.create("docs", &[]);
    l.tick();
    l.approve("docs", A, 1);
    l.tick();
    l.report("docs", B, 2);
    l.send(
        LEAD,
        json!({"op":"return","task":"docs","attempt":2,"note":"Add examples"}),
    )
    .unwrap();
    l.staff(A, &["reviewer"]);
    l.staff(B, &["developer", "reviewer"]);
    l.tick();
    l.approve("docs", B, 3);
    l.plan = serde_json::from_value(json!(l.plan)).unwrap();
    l.tick();
    let row = &l.plan.tasks[0];
    assert_eq!((row.status, row.round), (Vacant, 2));
    assert_eq!(row.implementers, [A, B]);
    l.staff(C, &["reviewer"]);
    l.tick();
    l.approve("docs", C, 4);
    assert_eq!(l.plan.tasks[0].status, Accepted);
}

#[test]
fn revoked_or_unstaffed_members_lose_even_pending_reports() {
    for revoke in [true, false] {
        let mut l = Lab::new();
        l.staff(A, &["developer"]);
        l.create("docs", &[]);
        l.tick();
        l.report("docs", A, 1);
        if revoke {
            l.active.remove(A);
            l.reject(
                LEAD,
                json!({"op":"staff","memberId":A,"roles":["developer"]}),
                Error::Permissions,
            );
        } else {
            l.staff(A, &[]);
        }
        let accept = json!({"op":"accept","task":"docs","attempt":1});
        l.reject(LEAD, accept.clone(), Error::Conflict);
        l.tick();
        assert_eq!(l.plan.tasks[0].status, Vacant);
        assert_eq!(l.plan.tasks[0].note, None);
        l.staff(B, &["developer"]);
        l.tick();
        l.report("docs", B, 2);
        l.reject(LEAD, accept, Error::Stale);
        assert_eq!(l.plan.tasks[0].implementers, [A, B]);
    }
}

#[test]
fn an_interrupted_writer_stays_excluded_and_old_starts_never_apply_twice() {
    let mut l = Lab::new();
    l.staff(A, &["developer"]);
    l.create("docs", &[]);
    l.tick();
    let start = json!({"op":"start","task":"docs","attempt":1});
    l.send(A, start.clone()).unwrap();
    l.reject(A, start.clone(), Error::Conflict);
    l.staff(A, &["reviewer"]);
    l.staff(B, &["developer"]);
    l.tick();
    l.reject(A, start.clone(), Error::Permissions);
    l.reject(B, start, Error::Stale);
    l.approve("docs", B, 2);
    l.tick();
    assert_eq!(l.plan.tasks[0].status, Vacant);
}

#[test]
fn exhausted_rounds_stop_until_lead_restart_and_do_not_reset_attempts() {
    let mut l = Lab::new();
    l.staff(A, &["developer"]);
    l.create("docs", &[]);
    for n in 1..=2 {
        l.tick();
        l.report("docs", A, n);
        l.send(
            LEAD,
            json!({"op":"return","task":"docs","attempt":n,"note":"Rework"}),
        )
        .unwrap();
    }
    l.tick();
    assert_eq!(l.plan.tasks[0].status, Escalated);
    let cmd = json!({"op":"restart","task":"docs"});
    l.reject(A, cmd.clone(), Error::Permissions);
    l.send(LEAD, cmd).unwrap();
    l.tick();
    let t = &l.plan.tasks[0];
    assert_eq!((t.stage, t.round, t.attempt), (1, 1, 3));
    assert_eq!(t.implementers, [A]);
}

#[test]
fn parallel_branches_wait_for_a_busy_reviewer_and_join_only_after_acceptance() {
    let mut l = Lab::new();
    l.staff(A, &["developer"]);
    l.staff(B, &["developer"]);
    l.staff(C, &["reviewer"]);
    l.create("a", &[]);
    l.create("b", &[]);
    l.create("join", &["a", "b"]);
    l.tick();
    let pinned = json!(l.plan);
    l.tick();
    assert_eq!(pinned, json!(l.plan));
    assert_eq!(
        l.plan.assignments().collect::<Vec<_>>(),
        [("a", A, 1, 1), ("b", B, 1, 1)]
    );
    assert_eq!(l.plan.tasks[2].status, Blocked);
    l.approve("a", A, 1);
    assert_eq!(l.plan.assignments().collect::<Vec<_>>(), [("b", B, 1, 1)]);
    l.approve("b", B, 1);
    l.tick();
    assert_eq!(l.plan.assignments().collect::<Vec<_>>(), [("a", C, 2, 2)]);
    assert_eq!(l.plan.tasks[1].status, Ready);
    l.approve("a", C, 2);
    l.tick();
    assert_eq!(l.plan.tasks[2].status, Blocked);
    l.approve("b", C, 2);
    assert_eq!(l.plan.tasks[2].status, Ready);
    l.tick();
    assert_eq!(l.plan.tasks[2].status, Assigned);
}

#[test]
fn edits_are_atomic_cancel_is_terminal_and_does_not_unblock_dependents() {
    let mut l = Lab::new();
    l.staff(A, &["developer"]);
    l.create("a", &[]);
    l.create("b", &["a"]);
    l.create("c", &["b"]);
    for id in ["missing", "b", "c"] {
        l.reject(
            LEAD,
            json!({"op":"edit","task":"a","dependsOn":[id]}),
            Error::Conflict,
        );
    }
    l.reject(
        LEAD,
        json!({"op":"create","task":"a","dependsOn":[],"title":"Duplicate"}),
        Error::Conflict,
    );
    l.tick();
    l.reject(
        LEAD,
        json!({"op":"edit","task":"a","dependsOn":[]}),
        Error::Conflict,
    );
    l.send(A, json!({"op":"start","task":"a","attempt":1}))
        .unwrap();
    l.send(LEAD, json!({"op":"cancel","task":"a"})).unwrap();
    l.reject(
        A,
        json!({"op":"submit","task":"a","attempt":1,"note":"Late"}),
        Error::Permissions,
    );
    l.tick();
    assert_eq!(l.plan.tasks[1].status, Blocked);
    l.send(LEAD, json!({"op":"edit","task":"b","dependsOn":[]}))
        .unwrap();
    l.tick();
    assert_eq!(l.plan.tasks[0].status, Cancelled);
    assert_eq!(l.plan.tasks[1].status, Assigned);
}

#[test]
fn package_order_selects_different_ready_tasks_and_pins_their_return_routes() {
    let mut l = Lab::new();
    l.staff(A, &["developer"]);
    l.staff(B, &["reviewer"]);
    l.create("old", &[]);
    l.workflow.stages[1].on_return = "verify".to_owned();
    l.create("new", &[]);
    l.tick();
    assert_eq!(l.plan.tasks[0].status, Assigned);
    l.approve("old", A, 1);
    l.engine.strategy = "lifo".to_owned();
    l.tick();
    l.report("old", B, 2);
    l.send(
        LEAD,
        json!({"op":"return","task":"old","attempt":2,"note":"Add tests"}),
    )
    .unwrap();
    assert_eq!(l.plan.tasks[0].stage, 1);
    l.approve("new", A, 1);
    l.tick();
    l.report("new", B, 2);
    l.send(
        LEAD,
        json!({"op":"return","task":"new","attempt":2,"note":"Check again"}),
    )
    .unwrap();
    assert_eq!(l.plan.tasks[1].stage, 2);
}

#[test]
fn lifo_is_dispatch_order_not_preemption() {
    let mut l = Lab::new();
    l.staff(A, &["developer"]);
    l.create("old", &[]);
    l.create("new", &[]);
    l.engine.strategy = "lifo".to_owned();
    l.tick();
    assert_eq!(l.plan.tasks[1].status, Assigned);
    l.engine.strategy = "fifo".to_owned();
    l.tick();
    assert_eq!(l.plan.tasks[0].status, Ready);
}

#[test]
fn an_external_planner_obeys_the_same_independence_and_availability_checks() {
    let mut l = Lab::new();
    l.staff(A, &["developer", "reviewer"]);
    l.staff(B, &["reviewer"]);
    l.create("docs", &[]);
    l.create("peer", &[]);
    l.create("join", &["docs"]);
    let assign = |task: &str, id: &str| json!({"op":"assign","task":task,"memberId":id});
    l.reject(A, assign("docs", A), Error::Permissions);
    l.reject(LEAD, assign("docs", B), Error::Permissions);
    l.reject(LEAD, assign("docs", C), Error::Permissions);
    l.reject(LEAD, assign("join", A), Error::Conflict);
    l.send(LEAD, assign("docs", A)).unwrap();
    l.reject(LEAD, assign("docs", A), Error::Conflict);
    l.reject(LEAD, assign("peer", A), Error::Conflict);
    l.approve("docs", A, 1);
    l.reject(LEAD, assign("docs", A), Error::Permissions);
    l.send(LEAD, assign("docs", B)).unwrap();
    l.active.remove(B);
    l.tick();
    assert_eq!(l.plan.tasks[0].status, Vacant);
    l.reject(LEAD, assign("docs", B), Error::Permissions);
    l.staff(C, &["reviewer"]);
    l.send(LEAD, assign("docs", C)).unwrap();
    l.approve("docs", C, 3);
    assert_eq!(l.plan.tasks[2].status, Ready);
}

#[test]
fn malformed_projections_do_not_become_new_assignments() {
    let mut l = Lab::new();
    l.staff(A, &["developer", "reviewer"]);
    l.staff(B, &["reviewer"]);
    l.create("docs", &[]);
    l.create("a", &["docs"]);
    l.tick();
    l.approve("docs", A, 1);
    l.tick();
    let valid = json!(l.plan);
    for (field, invalid) in [
        ("stage", json!(0)),
        ("stage", json!(u32::MAX)),
        ("round", json!(u32::MAX)),
        ("attempt", json!(1)),
        ("roles", json!(["reviewer", "reviewer"])),
        ("role", json!("developer")),
        ("memberId", json!(A)),
        ("memberId", json!(C)),
        ("id", json!("a")),
        ("dependsOn", json!(["a"])),
        ("dependsOn", json!(["missing"])),
        ("implementers", json!([])),
        ("implementers", json!([A, A])),
        ("status", json!("accepted")),
    ] {
        let mut bad = valid.clone();
        bad["tasks"][0][field] = invalid;
        l.plan = serde_json::from_value(bad).unwrap();
        assert_eq!(l.plan.validate(), Err(Error::Storage), "{field}");
        l.reject(LEAD, json!({"op":"tick"}), Error::Storage);
    }
}

#[test]
fn a_full_plan_with_long_text_and_all_author_ids_fits_the_host_bound() {
    let mut l = Lab::new();
    l.workflow.stages = (0..12)
        .map(|i| {
            let id = format!("s{i:039}");
            zerus_extension_contract::WorkflowStage {
                id: id.clone(),
                on_return: id,
            }
        })
        .collect();
    l.engine.roles = vec!["developer".into(); 12];
    l.engine.roles[11] = "reviewer".into();
    let ids: Vec<String> = (0..32)
        .map(|i| format!("20000000-0000-4000-8000-{i:012}"))
        .collect();
    for id in &ids {
        l.active.insert(id.clone());
        l.staff(id, &["developer", "reviewer"]);
    }
    l.reject(
        LEAD,
        json!({"op":"staff","memberId":A,"roles":["developer"]}),
        Error::Limit,
    );
    for i in 0..MAX_TASKS {
        let task = format!("t{i:063}");
        let deps: Vec<_> = (0..i.min(8)).map(|d| format!("t{d:063}")).collect();
        l.send(
            LEAD,
            json!({"op":"create","task":task,"title":"𐀀".repeat(160),"dependsOn":deps}),
        )
        .unwrap();
        let row = &mut l.plan.tasks[i];
        row.stage = 12;
        row.role = "reviewer".into();
        row.status = Accepted;
        row.attempt = 33;
        row.note = Some("𐀀".repeat(500));
        row.implementers = ids.clone();
    }
    l.plan.validate().unwrap();
    let bytes = serde_json::to_vec(&l.plan).unwrap().len();
    assert!(bytes < 220 * 1024, "encoded {bytes} bytes");
    l.reject(
        LEAD,
        json!({"op":"create","task":"extra","title":"Additional","dependsOn":[]}),
        Error::Limit,
    );
}

#[test]
fn archive_only_clears_a_completed_plan_and_retains_the_roster() {
    let mut l = Lab::new();
    l.staff(A, &["developer"]);
    l.staff(B, &["reviewer"]);
    let archive = json!({"op":"archive"});
    l.reject(LEAD, archive.clone(), Error::Conflict);
    l.create("docs", &[]);
    l.create("peer", &["docs"]);
    l.tick();
    l.reject(LEAD, archive.clone(), Error::Conflict);
    l.approve("docs", A, 1);
    l.tick();
    l.approve("docs", B, 2);
    l.reject(LEAD, archive.clone(), Error::Conflict);
    l.send(LEAD, json!({"op":"cancel","task":"peer"})).unwrap();
    l.reject(A, archive.clone(), Error::Permissions);
    l.send(LEAD, archive).unwrap();
    assert!(l.plan.tasks.is_empty());
    assert_eq!(l.plan.members.len(), 2);
    l.create("new", &[]);
    l.tick();
    assert_eq!(l.plan.tasks[0].member_id.as_deref(), Some(A));
}

// Give each strategy the same waiting queue and exactly one free worker.
fn dispatch(lab: &mut Lab, strategy: &str) -> String {
    let before = lab.plan.clone();
    lab.engine.strategy = format!("priority:{strategy}");
    lab.tick();
    let mut ids: Vec<_> = lab
        .plan
        .assignments()
        .map(|(id, _, _, _)| id.to_owned())
        .collect();
    assert_eq!(ids.len(), 1);
    lab.plan = before;
    ids.pop().unwrap()
}

#[test]
fn chain_and_direct_fanout_prioritize_different_roots_without_counting_cancelled_paths() {
    let mut l = Lab::new();
    l.staff(A, &["developer"]);
    l.create("wide", &[]);
    l.create("deep", &[]);
    l.create("left", &["wide"]);
    l.create("right", &["wide"]);
    l.create("level1", &["deep"]);
    l.create("level2", &["level1"]);
    l.create("level3", &["level2"]);
    l.create("join", &["level3", "right"]);
    // The cancelled branch would give wide the longest path. The remaining
    // cancelled edges would make deep the root with the most direct work.
    l.create("cut", &["wide"]);
    l.create("tail1", &["cut"]);
    l.create("tail2", &["tail1"]);
    l.create("tail3", &["tail2"]);
    l.create("tail4", &["tail3"]);
    for id in ["leaf1", "leaf2", "leaf3"] {
        l.create(id, &["deep"]);
    }
    for id in ["cut", "leaf1", "leaf2", "leaf3"] {
        l.send(LEAD, json!({"op":"cancel","task":id})).unwrap();
    }
    let (chain, direct) = l.plan.downstream();
    assert_eq!((&chain[..2], &direct[..2]), (&[2, 4][..], &[2, 1][..]));
    assert_eq!(dispatch(&mut l, "chain,unblocks"), "deep");
    assert_eq!(dispatch(&mut l, "unblocks,chain"), "wide");
    assert_eq!(dispatch(&mut l, "review,rework,chain"), "deep");
    assert_eq!(dispatch(&mut l, "review,rework"), "wide"); // FIFO tie
}

#[test]
fn an_independent_review_can_outrank_rework_or_yield_to_it() {
    let mut l = Lab::new();
    l.staff(A, &["developer"]);
    l.create("check", &[]);
    l.tick();
    l.approve("check", A, 1);
    l.create("revise", &[]);
    l.tick();
    l.report("revise", A, 1);
    l.send(
        LEAD,
        json!({"op":"return","task":"revise","attempt":1,"note":"Fix docs"}),
    )
    .unwrap();
    l.staff(A, &[]);
    l.staff(B, &["developer", "reviewer"]);
    assert_eq!(dispatch(&mut l, "rework,review"), "revise");
    assert_eq!(dispatch(&mut l, "review,rework"), "check");
    assert_eq!(dispatch(&mut l, "chain,review,rework"), "check");
}

#[test]
fn stored_handoffs_survive_upgrade_and_only_new_ones_reach_receipts() {
    let mut l = Lab::new();
    let saved = json!({
        "tasks": [{
            "id":"old","title":"Write docs","dependsOn":[],"workflow":l.workflow,
            "roles":["developer","reviewer"],"stage":1,"role":"developer","round":1,
            "status":"assigned","attempt":1,"memberId":A,"implementers":[]
        }],
        "members":[{"memberId":A,"roles":["developer"]}]
    });
    l.plan = serde_json::from_value(saved.clone()).unwrap();
    l.plan.validate().unwrap();
    assert_eq!(json!(l.plan), saved);

    let tick = || json!({"op":"tick"});
    assert_eq!(json!(l.dispatch(LEAD, tick()).unwrap()), json!([]));
    let staff = json!({"op":"staff","memberId":B,"roles":["developer"]});
    assert!(l.dispatch(LEAD, staff).unwrap().is_none());
    l.create("new", &[]);
    let assign = json!({"op":"assign","task":"new","memberId":B});
    assert_eq!(
        json!(l.dispatch(LEAD, assign).unwrap()),
        json!([{"task":"new","memberId":B,"attempt":1,"stage":1}])
    );

    l.active.remove(A);
    l.staff(C, &["developer"]);
    assert_eq!(
        json!(l.dispatch(LEAD, tick()).unwrap()),
        json!([{"task":"old","memberId":C,"attempt":2,"stage":1}])
    );
    assert_eq!(json!(l.dispatch(LEAD, tick()).unwrap()), json!([]));
}

#[test]
fn a_newer_engine_contract_leaves_the_existing_plan_unchanged() {
    let mut l = Lab::new();
    l.staff(A, &["developer"]);
    l.create("old", &[]);
    l.engine.api = "team.engine/2".to_owned();
    l.reject(
        LEAD,
        json!({"op":"tick"}),
        Error::Contract(zerus_extension_contract::Error::Incompatible),
    );
}
