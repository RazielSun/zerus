//! Use installed manifests, real credentials, transactions and reopen paths.
//! The wire intent is a data fixture. No test approves a person gesture.
use super::super::{operation::execute, Preview};
use super::*;
use uuid::Uuid;
const STUDIO: &str =
    include_str!("../../../../../../crates/extension-contract/examples/studio.json");
const NAME: &str = "ember.studio";
fn random() -> String {
    Uuid::new_v4().to_string()
}

struct Fixture {
    _home: tempfile::TempDir,
    store: Packages,
    record: Record,
}

impl Fixture {
    fn new() -> Self {
        let dir = tempfile::TempDir::new_in(std::env::temp_dir().canonicalize().unwrap()).unwrap();
        let store = Packages::new(dir.path(), false);
        let mut f = Self {
            _home: dir,
            store,
            record: test_record(),
        };
        f.install();
        f
    }

    fn change(&self, action: &str) {
        let snapshot = self.store.read().unwrap();
        let value = json!({"action":action,"id":NAME,"current":snapshot.packages[0].digest,"revision":snapshot.revision});
        self.store
            .change(serde_json::from_value(value).unwrap())
            .unwrap();
    }
    fn send(&self, mut input: Value) -> Value {
        let snapshot = self.store.read().unwrap();
        let row = &snapshot.packages[0];
        let body = json!({"api":WORKSPACE,"id":NAME,"digest":row.digest,"packageRevision":snapshot.revision});
        input
            .as_object_mut()
            .unwrap()
            .extend(body.as_object().unwrap().clone());
        self.store.board_request(&input.to_string(), true).unwrap()
    }
    fn engine(&self, revision: u64, cmd: Value) -> Value {
        self.send(json!({"action":"engine","requestId":random(),"revision":revision,"engine":cmd}))
    }
    fn install(&mut self) {
        let store = &self.store;
        let p = Preview::parse(STUDIO).unwrap();
        let install = json!({"action":"install","id":NAME,"revision":store.read().unwrap().revision,"text":STUDIO,"digest":p.digest});
        execute(install.to_string().as_bytes(), self._home.path()).unwrap();
        self.change("enable");
        self.send(json!({"action":"protect","requestId":random(),"revision":0}));
        let member = self
            .send(json!({"action":"grant","requestId":random(),"revision":1,"role":"member"}))
            ["credential"]["memberId"]
            .clone();
        self.engine(
            2,
            json!({"op":"staff","memberId":member,"roles":["developer"]}),
        );
        self.engine(
            3,
            json!({"op":"create","task":"release","title":self.record.title,"dependsOn":[]}),
        );
        let plan = self.engine(4, json!({"op":"tick"}));
        self.record.installation = store.read().unwrap().packages[0].board_key.clone().unwrap();
        self.record.source.digest = p.digest;
        self.record.source.member_id = member.as_str().unwrap().into();
        self.record.source.epoch = plan["epoch"].as_str().unwrap().into();
        self.record.source.package_revision = plan["packageRevision"].as_u64().unwrap();
        assert_eq!(self.record.source.revision, plan["revision"]);
        assert!(self.record.valid());
    }
}

#[test]
fn scope_cannot_be_chosen_by_a_board_message_or_a_credential() {
    let f = Fixture::new();
    let source = &f.record.source;
    let input = json!({"op":"send","source":source});
    assert!(serde_json::from_value::<Operation>(input.clone()).is_ok());
    assert_eq!(
        execute(input.to_string().as_bytes(), f._home.path()),
        Err(Error::Invalid)
    );
    for field in [
        "title",
        "api",
        "token",
        "binding",
        "requestId",
        "role",
        "workflow",
        "actor",
        "confirmed",
    ] {
        let mut bad = input.clone();
        bad["source"][field] = json!("controlled");
        assert!(serde_json::from_value::<Operation>(bad).is_err());
    }
    let body = json!({"api":WORKSPACE,"action":"plan","id":NAME,"digest":source.digest,"packageRevision":2,"epoch":source.epoch});
    assert_eq!(
        f.store.board_request(&body.to_string(), false),
        Err(Error::Permissions)
    );
    assert!(inspect(&Packages::new(f._home.path(), true), source, |_, _| Ok(())).is_err());
    assert!(inspect(&f.store, source, |_, a| Ok(a.prior.is_none())).unwrap());
    assert_eq!(history(f._home.path(), None).unwrap(), json!({"items":[]}));
}

#[test]
fn every_pin_is_rechecked_after_the_dialog() {
    let f = Fixture::new();
    let r = &f.record;
    for (field, wrong) in [
        ("epoch", json!("f".repeat(64))),
        ("revision", json!(6)),
        ("packageRevision", json!(1)),
        ("digest", json!("e".repeat(64))),
        ("task", json!("other")),
        ("stage", json!(2)),
        ("round", json!(2)),
        ("attempt", json!(2)),
        ("memberId", json!(random())),
    ] {
        let mut copy = json!(r.source);
        copy[field] = wrong;
        let source = serde_json::from_value(copy).unwrap();
        assert_eq!(
            inspect(&f.store, &source, |_, _| Ok(())),
            Err(Error::Stale),
            "{field}"
        );
    }
    let mut invalid = r.clone();
    invalid.original.plan.team = random();
    assert_eq!(admit(&f.store, &invalid), Err(Error::Invalid));
    assert!(!valid_title("release", &"😀".repeat(129)));
    f.engine(5, json!({"op":"cancel","task":"release"}));
    assert_eq!(admit(&f.store, r), Err(Error::Stale));
    assert!(ledger::list(f._home.path(), None).unwrap().0.is_empty());
}

#[test]
fn disable_during_review_cannot_admit_and_history_survives_removal_after_admission() {
    let mut f = Fixture::new();
    let old = f.record.clone();
    f.change("disable");
    assert_eq!(admit(&f.store, &old), Err(Error::Stale));
    f.change("enable");
    assert_eq!(admit(&f.store, &old), Err(Error::Stale));
    let mut reviewed = old.clone();
    reviewed.source.package_revision = f.store.read().unwrap().revision;
    assert!(reviewed.valid());
    admit(&f.store, &reviewed).unwrap();
    assert_eq!(admit(&f.store, &reviewed), Err(Error::Conflict));
    let after = f.send(json!({"action":"plan"}));
    assert_eq!(after["revision"], 5);
    assert_eq!(after["plan"]["tasks"][0]["status"], "assigned");
    f.change("disable");
    f.change("remove");
    let dir = f._home.path();
    let id = &reviewed.original.plan.request_id;
    let row = ledger::get(dir, id).unwrap();
    assert_eq!(row, reviewed);
    assert_eq!(
        complete(dir, row.clone(), Status::Unknown).unwrap()["status"],
        "unknown"
    );
    let confirmed = complete(dir, row.clone(), Status::Queued).unwrap();
    assert_eq!(confirmed["status"], "queued");
    assert_eq!(confirmed["requestId"], *id);
    assert_eq!(confirmed.as_object().unwrap().len(), 4);
    assert_eq!(history(dir, None).unwrap(), json!({"items":[confirmed]}));
    assert!(complete(dir, row, Status::Created).is_err());
    f.install();
    assert_ne!(f.record.installation, old.installation);
    assert_ne!(f.record.source.epoch, old.source.epoch);
    assert!(inspect(&f.store, &f.record.source, |_, a| Ok(a.prior.is_none())).unwrap());
    assert_eq!(
        ledger::get(f._home.path(), id).unwrap().status,
        Status::Queued
    );
}

#[test]
fn lost_history_never_makes_a_live_assignment_sendable_again() {
    let f = Fixture::new();
    admit(&f.store, &f.record).unwrap();
    let dir = f._home.path();
    std::fs::rename(dir.join("extension-handoffs-v1"), dir.join("old-history")).unwrap();
    assert_eq!(admit(&f.store, &f.record), Err(Error::Storage));
}

#[test]
fn partial_history_and_unconfirmed_native_results_cannot_offer_a_second_task() {
    let f = Fixture::new();
    let dir = f._home.path();
    ledger::reserve(dir, &f.record).unwrap();
    assert_eq!(admit(&f.store, &f.record), Err(Error::Conflict));
    for (queued, status) in [
        (json!(true), Status::Queued),
        (json!(false), Status::Created),
        (Value::Null, Status::Unknown),
        (json!(1), Status::Unknown),
    ] {
        assert_eq!(
            classified(json!({"team":{"queued":queued}}).as_object().unwrap()),
            status
        );
    }
    assert_eq!(
        complete(dir, f.record, Status::Refused).unwrap()["status"],
        "refused"
    );
}

#[test]
fn assignment_yields_the_same_draft_consumed_by_the_native_service() {
    let f = Fixture::new();
    let expected: wire::TaskDraft = serde_json::from_str(include_str!(
        "../../../../../../tests/fixtures/extension-team-intake.json"
    ))
    .unwrap();
    let mut source = f.record.source;
    source.project = "example-project".into();
    source.team = expected.team.clone();
    let draft = inspect(&f.store, &source, |_, row| {
        Ok(source.draft(&row.title, &expected.request_id))
    })
    .unwrap();
    assert_eq!(draft, expected);
    let prompt = source
        .context()
        .iter()
        .map(Text::english)
        .collect::<Vec<_>>()
        .join(" ");
    for s in [&source.id, &source.task, &source.member_id] {
        assert!(prompt.contains(s));
    }
}

fn queued_work() -> (Fixture, Source, wire::WorkSnapshot) {
    let mut f = Fixture::new();
    let dir = f._home.path();
    admit(&f.store, &f.record).unwrap();
    ledger::settle(dir, &f.record, Status::Queued).unwrap();
    f.record.status = Status::Queued;
    let mut source = f.record.source.clone();
    let w = wire::WorkSnapshot {
        project: std::mem::take(&mut source.project),
        team: std::mem::take(&mut source.team),
        task: f.record.original.plan.request_id.clone(),
        revision: 10,
        node: 1,
        generation: 1,
        state: wire::WorkState::Reported,
        worker: Some("example-worker".into()),
        binding: Some("a".repeat(64)),
        report: true,
        archived: false,
    };
    (f, source, w)
}

#[test]
fn checking_retains_one_native_attempt_and_publishing_needs_fresh_consent() {
    let (f, source, w) = queued_work();
    let dir = f._home.path();
    let plan = || f.send(json!({"action":"plan"}));
    let before = plan();
    let view = progress::display(dir, &f.record, &w).unwrap();
    assert_eq!(view["worker"], "example-worker");
    assert_eq!(view["changed"], false);
    assert!(view.get("binding").is_none());
    assert_eq!(plan(), before);
    let pin = view["fingerprint"].as_str().unwrap();
    let read = |_: &Record| Ok(w.clone());
    let share = |approved: bool| {
        progress::publish(&f.store, &source, &w.task, pin, read, |prompt| {
            let message = prompt
                .body
                .iter()
                .map(Text::english)
                .collect::<Vec<_>>()
                .join(" ");
            for key in [&source.id, &source.task, &w.task, &w.team] {
                assert!(message.contains(key));
            }
            if approved {
                Ok(())
            } else {
                Err("cancelled".into())
            }
        })
    };
    assert!(progress::publish(
        &f.store,
        &source,
        &w.task,
        &"e".repeat(64),
        read,
        |_| panic!()
    )
    .is_err());
    assert_eq!(share(false).unwrap_err(), "cancelled");
    assert_eq!(plan(), before);
    let result = share(true).unwrap();
    assert_eq!(result["requestId"], w.task);
    let shared = &result["teamResult"];
    assert_eq!(shared["state"], "reported");
    assert_eq!(shared["report"], true);
    assert!(shared["checkedAt"].is_u64());
    assert_eq!(shared.as_object().unwrap().len(), 3);
    let mut expected = before;
    expected["plan"]["tasks"][0]["teamResult"] = shared.clone();
    assert_eq!(plan(), expected, "publishing never submits the assignment");
    let new_store = Packages::new(dir, false);
    let other = wire::WorkSnapshot {
        generation: 2,
        binding: Some("d".repeat(64)),
        revision: 11,
        ..w.clone()
    };
    let seen = progress::display(dir, &f.record, &other).unwrap();
    assert_eq!(seen["changed"], true);
    assert_eq!(seen["report"], false);
    assert!(seen.get("worker").is_none());
    assert_eq!(progress::display(dir, &f.record, &w), Err(Error::Stale));
    assert_eq!(
        progress::publish(
            &new_store,
            &source,
            &w.task,
            seen["fingerprint"].as_str().unwrap(),
            |_| Ok(other.clone()),
            |_| panic!()
        )
        .unwrap_err(),
        "stale"
    );
    assert_eq!(plan(), expected);
}

#[test]
fn different_native_revision_or_assignment_during_share_cannot_publish() {
    let (f, source, w) = queued_work();
    let pin = wire::digest(&w).unwrap();
    let mut reads = 0;
    let changed = progress::publish(
        &f.store,
        &source,
        &w.task,
        &pin,
        |_| {
            let mut next = w.clone();
            next.revision += reads;
            reads += 1;
            Ok(next)
        },
        |_| Ok(()),
    );
    assert_eq!(changed.unwrap_err(), "stale");
    assert_eq!(reads, 2);
    assert!(f.send(json!({"action":"plan"}))["plan"]["tasks"][0]
        .get("teamResult")
        .is_none());
    let mut w = w;
    w.revision += 1;
    let pin = wire::digest(&w).unwrap();
    let result = progress::publish(
        &f.store,
        &source,
        &w.task,
        &pin,
        |_| Ok(w.clone()),
        |_| {
            f.engine(5, json!({"op":"cancel","task":source.task}));
            Ok(())
        },
    );
    assert_eq!(result.unwrap_err(), "stale");
    let task = &f.send(json!({"action":"plan"}))["plan"]["tasks"][0];
    assert_eq!(task["status"], "cancelled");
    assert!(task.get("teamResult").is_none());
}

#[test]
fn unknown_or_missing_worker_never_opens_consent_and_removal_separates_history() {
    let (mut f, source, w) = queued_work();
    let mut pending = w.clone();
    pending.worker = None;
    pending.report = false;
    pending.binding = None;
    pending.state = wire::WorkState::Waiting;
    pending.revision -= 1;
    let pin = wire::digest(&pending).unwrap();
    let result = progress::publish(
        &f.store,
        &source,
        &w.task,
        &pin,
        |_| Ok(pending.clone()),
        |_| panic!(),
    );
    assert_eq!(result.unwrap_err(), "stale");
    let pin = wire::digest(&w).unwrap();
    let result = progress::publish(
        &f.store,
        &source,
        &w.task,
        &pin,
        |_| Ok(w.clone()),
        |_| {
            f.change("disable");
            f.change("remove");
            Ok(())
        },
    );
    assert_eq!(result.unwrap_err(), "stale");
    let dir = f._home.path().to_owned();
    let old = ledger::get(&dir, &w.task).unwrap();
    assert_eq!(progress::display(&dir, &old, &w).unwrap()["report"], true);
    f.install();
    let mut live = f.record.source.clone();
    live.project.clear();
    live.team.clear();
    assert_eq!(
        progress::publish(&f.store, &live, &w.task, &pin, |_| panic!(), |_| panic!()).unwrap_err(),
        "stale"
    );
    assert!(f.send(json!({"action":"plan"}))["plan"]["tasks"][0]
        .get("teamResult")
        .is_none());
}

#[test]
fn work_and_sharing_have_no_delegated_or_caller_supplied_evidence_path() {
    let (f, source, w) = queued_work();
    for request in [
        json!({"op":"work","requestId":w.task}),
        json!({"op":"share","requestId":w.task,"fingerprint":wire::digest(&w),"source":source}),
    ] {
        assert!(serde_json::from_value::<Operation>(request.clone()).is_ok());
        assert_eq!(
            execute(request.to_string().as_bytes(), f._home.path()),
            Err(Error::Invalid)
        );
        for key in [
            "confirmed",
            "work",
            "token",
            "checkedAt",
            "worker",
            "report",
            "teamResult",
        ] {
            let mut r = request.clone();
            r[key] = json!(true);
            assert!(serde_json::from_value::<Operation>(r).is_err());
        }
    }
}
