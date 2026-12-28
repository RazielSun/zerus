use super::*;
use crate::teams::ops::tests::{service, COMMIT};
use wire::{WorkSnapshot, WorkState};
use zerus_replica::{
    execution::{NativeRequest, Origin, Receipt, ReportKind},
    Actor, ProjectStore, SessionKey, Settlement, Stage,
};

fn setup() -> (Harness, Runtime, Arc<platform::FileLock>, Value) {
    let draft = serde_json::from_str(include_str!(
        "../../../../../../tests/fixtures/extension-team-intake.json"
    ))
    .unwrap();
    verify_task_original(draft, Stage::Todo)
}

fn read(runtime: &mut Runtime, original: &Value) -> Value {
    let queue = Arc::new(Queue::default());
    runtime
        .query(
            &json!({"op":"team_person_action_result","intent":original["intent"],"work":true}),
            queue.clone(),
            1,
        )
        .unwrap();
    take(&queue)["value"].clone()
}

fn progress(runtime: &mut Runtime, original: &Value) -> WorkSnapshot {
    let mut result = read(runtime, original);
    let work = result
        .as_object_mut()
        .unwrap()
        .remove("work")
        .unwrap_or_else(|| panic!("no snapshot: {result}"));
    assert_eq!(&result, original);
    let snapshot: WorkSnapshot = serde_json::from_value(work).unwrap();
    assert!(snapshot.valid());
    snapshot
}

// The dispatch target and confirmed receipt are modeled. The task document,
// observation, report writer and handout receipt all use product code.
fn deliver(h: &mut Harness, node: u32, who: &str, session: &SessionKey, origin: Origin) -> String {
    let id = match origin {
        Origin::Send => h.intent(node, who),
        Origin::Handoff => h.reopen(node, who),
        _ => unreachable!(),
    };
    let task = h.node(node).task.unwrap();
    let project = ProjectStore::open(&h.temp.path().join("replica"), &task.project).unwrap();
    let mut doc = project.load(&task.uuid).unwrap();
    let native = NativeRequest {
        machine: session.machine.clone(),
        name: session.session.clone(),
        run_id: "fixture-run".into(),
        conversation_id: "fixture-conversation".into(),
        digest: "d".repeat(64),
    };
    let now = chrono::Utc::now().timestamp_millis();
    doc.floor().unwrap();
    let actor = if origin == Origin::Handoff {
        let lead = h
            .store
            .member(TEAM, "lead")
            .unwrap()
            .unwrap()
            .session
            .unwrap();
        let agent = Actor::Agent(SessionKey {
            machine: lead.machine,
            session: "codex/example/lead".into(),
            session_id: lead.session_id,
        });
        doc.reserve_team_handover(&id, session, native.clone(), &agent, now)
            .unwrap();
        agent
    } else {
        doc.reserve_attempt(&id, origin, session, native.clone(), &Actor::Person, now)
            .unwrap();
        Actor::Person
    };
    doc.settle_attempt(
        &id,
        Settlement::Receipt(&Receipt {
            request_id: id.clone(),
            name: native.name,
            run_id: native.run_id,
            conversation_id: native.conversation_id,
            first_message: false,
            digest: native.digest,
            submitted: true,
        }),
        &actor,
        now + 1,
    )
    .unwrap();
    doc.begin_attempt(&id, &Actor::Agent(session.clone()), now + 2)
        .unwrap();
    project.save(&mut doc).unwrap();
    drop(project);
    let result = ops::HandoutOutcome::Submitted {
        receipt: "original fixture receipt".into(),
    };
    match origin {
        Origin::Send => h.outcome(&id, result),
        Origin::Handoff => h.reopen_outcome(&id, result),
        _ => unreachable!(),
    }
    crate::teams::tasks::observe(h.temp.path(), &task).unwrap();
    id
}

fn member(h: &mut Harness, id: &str) -> SessionKey {
    let ops::Actor::Session { session, .. } = h.bind(id) else {
        unreachable!()
    };
    SessionKey {
        machine: session.machine,
        session: format!("codex/example/{id}"),
        session_id: session.session_id,
    }
}

#[test]
fn extension_team_handoff_follows_native_worker_and_report_after_restart() {
    let (mut h, mut runtime, _owner, original) = setup();
    assert_ne!(
        runtime.scope.service_epoch,
        original["intent"]["scope"]["service_epoch"]
    );
    let waiting = progress(&mut runtime, &original);
    let node = waiting.node;
    assert_eq!(waiting.state, WorkState::Pending);
    assert_eq!(waiting.worker, None);
    assert_eq!(waiting.team, TEAM);
    assert!(!waiting.report);
    let lead = h.bind("lead");
    let worker = member(&mut h, "m1");
    let second = member(&mut h, "m2");
    let id = deliver(&mut h, node, "m1", &worker, Origin::Send);
    let working = progress(&mut runtime, &original);
    assert_eq!(working.state, WorkState::InProgress);
    assert_eq!(working.worker.as_deref(), Some("m1"));
    assert!(!working.report);
    let task = h.node(node).task.unwrap();
    {
        let project = ProjectStore::open(&h.temp.path().join("replica"), &task.project).unwrap();
        let mut doc = project.load(&task.uuid).unwrap();
        let result = doc
            .report_attempt(
                &id,
                "Private report",
                ReportKind::Ready,
                None,
                &Actor::Agent(worker),
                chrono::Utc::now().timestamp_millis() + 4,
            )
            .unwrap();
        assert!(result.moves);
        project.save(&mut doc).unwrap();
    }
    crate::teams::tasks::observe(h.temp.path(), &task).unwrap();
    let reviewed = progress(&mut runtime, &original);
    assert_eq!(reviewed.state, WorkState::Reported);
    assert!(
        !reviewed.report,
        "task stage alone does not establish a report"
    );
    h.run(
        &service(),
        ops::Operation::RecordReport {
            node,
            generation: 1,
            member: "m1".into(),
            text: "Private report".into(),
            commit: COMMIT.into(),
            notes: vec![],
        },
    )
    .unwrap();
    let reported = progress(&mut runtime, &original);
    assert_eq!(reported.binding, working.binding);
    assert!(reported.report);
    assert!(reported.revision > working.revision);
    assert_eq!(
        reported.revision,
        h.store.team(TEAM).unwrap().unwrap().revision
    );
    let json = serde_json::to_string(&reported).unwrap();
    for private in [
        id.as_str(),
        COMMIT,
        "Private report",
        second.machine.as_str(),
    ] {
        assert!(!json.contains(private));
    }
    // Contradict one piece of proof in each read transaction and roll it
    // back. An old display report or another execution cannot supply proof.
    let intent = serde_json::from_value(original["intent"].clone()).unwrap();
    for sql in [
        "UPDATE task_results SET attempt='another'",
        "UPDATE reports SET actor='{}'",
        "UPDATE effects SET state='superseded'",
        "UPDATE task_observations SET attempt_conflict=1",
    ] {
        let tx = h
            .store
            .db
            .as_ref()
            .unwrap()
            .unchecked_transaction()
            .unwrap();
        let saved = store::person_actions::original(&tx, &intent).unwrap();
        assert_eq!(tx.execute(sql, []).unwrap(), 1);
        assert!(!work::snapshot(&tx, &saved).unwrap().report, "{sql}");
    }

    h.run(
        &lead,
        ops::Operation::Reassign {
            node,
            member: "m2".into(),
            reason: "Another attempt".into(),
        },
    )
    .unwrap();
    deliver(&mut h, node, "m2", &second, Origin::Handoff);
    let reopened = progress(&mut runtime, &original);
    assert_eq!(reopened.generation, 2);
    assert_eq!(reopened.worker.as_deref(), Some("m2"));
    assert_ne!(reopened.binding, working.binding);
    assert!(!reopened.report);
    assert_eq!(progress(&mut runtime, &original), reopened);
}

#[test]
fn extension_team_handoff_work_is_bound_to_the_exact_original_and_store() {
    let (mut h, mut runtime, _owner, original) = setup();
    let pending = progress(&mut runtime, &original);
    member(&mut h, "m1");
    h.intent(pending.node, "m1");
    assert_eq!(progress(&mut runtime, &original).worker, None);
    let mut foreign = original.clone();
    foreign["intent"]["request"] = json!("f".repeat(64));
    assert_eq!(read(&mut runtime, &foreign)["ok"], false);
    let preview = h.temp.path().join("teams/preview");
    std::fs::remove_file(&preview).unwrap();
    assert_eq!(read(&mut runtime, &original)["ok"], false);
    std::fs::write(&preview, "on").unwrap();
    assert!(read(&mut runtime, &original)["work"].is_object());
    let db = h.store.db.as_ref().unwrap();
    db.execute(
        "UPDATE node_identity SET task_uuid=?1 WHERE team=?2 AND id=?3",
        rusqlite::params![uuid::Uuid::new_v4().to_string(), TEAM, pending.node],
    )
    .unwrap();
    assert_eq!(read(&mut runtime, &original)["ok"], false);
}

#[test]
fn extension_team_handoff_observed_done_requires_the_original_delivery() {
    let (mut h, mut runtime, _owner, original) = setup();
    let node = progress(&mut runtime, &original).node;
    let worker = member(&mut h, "m1");
    deliver(&mut h, node, "m1", &worker, Origin::Send);
    let active = progress(&mut runtime, &original);
    h.cancel_fact(node);
    let cancelled = progress(&mut runtime, &original);
    assert_eq!(cancelled.state, WorkState::Cancelled);
    assert_eq!(cancelled.worker.as_deref(), Some("m1"));
    assert_eq!(cancelled.binding, active.binding);
    assert!(!cancelled.report);
    {
        let tx = h
            .store
            .db
            .as_ref()
            .unwrap()
            .unchecked_transaction()
            .unwrap();
        let intent = serde_json::from_value(original["intent"].clone()).unwrap();
        let saved = store::person_actions::original(&tx, &intent).unwrap();
        assert_eq!(
            tx.execute(
                "UPDATE effects SET outcome=NULL WHERE state='observed_done'",
                []
            )
            .unwrap(),
            1
        );
        assert!(work::snapshot(&tx, &saved).unwrap().worker.is_none());
    }
    for op in [ops::Operation::Stop, ops::Operation::Archive] {
        h.run(&prepared::actor(), op).unwrap();
    }
    let archived = progress(&mut runtime, &original);
    assert!(archived.archived);
    assert_eq!(archived.node, node);
}
