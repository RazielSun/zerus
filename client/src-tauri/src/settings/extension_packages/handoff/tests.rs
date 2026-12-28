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
