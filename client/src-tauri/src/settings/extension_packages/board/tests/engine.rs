//! Run the same engine used by the desktop watch with independent package
//! handles. Closing the handle after each operation simulates a restart.
use super::*;
mod shared;

const STUDIO: &str =
    include_str!("../../../../../../../crates/extension-contract/examples/studio.json");
const NAME: &str = "ember.studio";

fn write(revision: u64, cmd: Value) -> Value {
    json!({"revision":revision,"action":"engine","requestId":Uuid::new_v4().to_string(),"engine":cmd})
}
fn create(task: &str) -> Value {
    json!({"op":"create","task":task,"title":"Render","dependsOn":[]})
}

struct Fixture {
    home: Home,
    pin: Value,
    lead: Value,
    member: Value,
}
impl Fixture {
    fn new() -> Self {
        let home = Home::new();
        home.install(STUDIO);
        home.change(NAME, "enable");
        let mut pin = home.pin(NAME);
        assert_eq!(
            home.board(&pin, write(0, create("one"))),
            Err(Error::Permissions)
        );
        let leader = home
            .board(
                &pin,
                json!({"action":"protect","requestId":Uuid::new_v4().to_string(),"revision":0}),
            )
            .unwrap()["credential"]
            .clone();
        pin["token"] = leader["token"].clone();
        let member=home.board(&pin,json!({"action":"grant","requestId":Uuid::new_v4().to_string(),"revision":1,"role":"member"})).unwrap()["credential"].clone();
        let staff = write(
            2,
            json!({"op":"staff","memberId":member["memberId"],"roles":["developer","reviewer"]}),
        );
        home.board(&pin, staff).unwrap();
        Self {
            home,
            pin,
            lead: leader,
            member,
        }
    }
    fn send(&self, revision: u64, cmd: Value) -> Value {
        self.home.board(&self.pin, write(revision, cmd)).unwrap()
    }
    fn schedule(&self, rev: u64, enabled: bool) {
        assert_eq!(
            self.send(rev, json!({"op":"schedule","enabled":enabled}))["scheduled"],
            enabled
        )
    }
    fn plan(&self) -> Value {
        self.home
            .board(&self.pin, json!({"action":"plan"}))
            .unwrap()
    }
    fn pump(&self) -> bool {
        self.home.store().drive(NAME).unwrap()
    }
}

#[test]
fn desktop_pump_is_opt_in_atomic_and_resumes_once() {
    let f = Fixture::new();
    f.send(3, create("one"));
    assert!(!f.pump());
    f.schedule(4, true);
    assert!(f.pump());
    assert!(!f.pump());
    let p = f.plan();
    assert_eq!(p["revision"], 6);
    assert_eq!(p["plan"]["tasks"][0]["memberId"], f.member["memberId"]);
    let log = f
        .home
        .board(&f.pin, json!({"action":"journal","after":0}))
        .unwrap();
    assert_eq!(log["next"], 6);
    let event = &log["events"][3];
    assert_eq!(event["background"], true);
    assert_eq!(event["actor"], f.lead["memberId"]);
    assert_eq!(event["assignments"][0]["attempt"], 1);
    assert_eq!(event["digest"], f.pin["digest"]);
    assert_eq!(
        f.home
            .board(
                &f.pin,
                json!({"action":"receipt","requestId":event["requestId"]})
            )
            .unwrap()["receipt"],
        *event
    );
    assert!(f.send(6, json!({"op":"tick"}))["receipt"]["assignments"]
        .as_array()
        .unwrap()
        .is_empty());
    f.schedule(7, false);
    f.send(8, json!({"op":"cancel","task":"one"}));
    f.send(9, create("two"));
    assert!(!f.pump());
    f.schedule(10, true);
    assert!(f.pump());
    assert_eq!(f.plan()["plan"]["tasks"][1]["attempt"], 1);
}

#[test]
fn revocation_and_package_change_end_delegated_dispatch() {
    let mut f = Fixture::new();
    f.schedule(3, true);
    f.send(4, create("test"));
    assert!(f.pump());
    f.home.board(&f.pin,json!({"action":"revoke","revision":6,"memberId":f.member["memberId"],"requestId":Uuid::new_v4().to_string()})).unwrap();
    assert!(f.plan()["plan"]["tasks"][0].get("memberId").is_none());
    assert!(f.pump());
    assert_eq!(f.plan()["plan"]["tasks"][0]["status"], "vacant");
    let mut owner = f.home.pin(NAME);
    let remove = json!({"action":"revoke","revision":8,"memberId":f.lead["memberId"],"requestId":Uuid::new_v4().to_string()});
    owner
        .as_object_mut()
        .unwrap()
        .extend(remove.as_object().unwrap().clone());
    f.home
        .store()
        .board_request(&owner.to_string(), true)
        .unwrap();
    assert!(!f.pump());
    assert_eq!(
        f.home.board(&f.pin, json!({"action":"plan"})),
        Err(Error::Permissions)
    );
    // Owner can grant fresh consent, but changing packages invalidates it.
    let mut request = f.home.pin(NAME);
    request.as_object_mut().unwrap().extend(
        write(9, json!({"op":"schedule","enabled":true}))
            .as_object()
            .unwrap()
            .clone(),
    );
    f.home
        .store()
        .board_request(&request.to_string(), true)
        .unwrap();
    f.home.change(NAME, "disable");
    assert_eq!(f.home.store().drive(NAME), Err(Error::Permissions));
    f.home.change(NAME, "enable");
    f.pin = f.home.pin(NAME);
    f.pin["action"] = json!("plan");
    let result = f
        .home
        .store()
        .board_request(&f.pin.to_string(), true)
        .unwrap();
    assert_eq!(result["scheduled"], false);
    assert_eq!(result["plan"]["tasks"][0]["id"], "test");
    assert!(!f.pump());
}

#[test]
fn archive_preserves_request_and_task_identity_and_isolates_the_tab() {
    let f = Fixture::new();
    let event = f.send(3, create("saved"))["receipt"].clone();
    let archive = json!({"op":"archive"});
    assert_eq!(
        f.home.board(&f.pin, write(4, archive.clone())),
        Err(Error::Conflict)
    );
    f.send(4, json!({"op":"cancel","task":"saved"}));
    assert_eq!(f.send(5, archive)["plan"]["tasks"], json!([]));
    assert_eq!(
        f.home.board(&f.pin, write(6, create("saved"))),
        Err(Error::Conflict)
    );
    let mut reuse = write(6, create("fresh"));
    reuse["requestId"] = event["requestId"].clone();
    assert_eq!(f.home.board(&f.pin, reuse), Err(Error::Conflict));
    assert_eq!(
        f.home
            .board(
                &f.pin,
                json!({"action":"receipt","requestId":event["requestId"]})
            )
            .unwrap()["receipt"],
        event
    );
    let tab = linked(&f.pin, 1, 2);
    assert_eq!(
        f.home.board(&tab, json!({"action":"plan"})),
        Err(Error::Invalid)
    );
    assert_eq!(
        f.home.board(
            &tab,
            json!({"action":"receipt","requestId":event["requestId"]})
        ),
        Err(Error::Conflict)
    );
    f.send(6, create("fresh"));
    for rev in 7..29 {
        f.send(rev, json!({"op":"tick"}));
    }
    let events = f
        .home
        .board(&f.pin, json!({"action":"journal","after":0}))
        .unwrap();
    assert_eq!(events["events"].as_array().unwrap().len(), 20);
    let rest = f
        .home
        .board(
            &f.pin,
            json!({"action":"journal","after":events["next"],"epoch":events["epoch"]}),
        )
        .unwrap();
    assert_eq!(rest["events"].as_array().unwrap().len(), 7);
    assert_eq!(rest["next"], 29);
}

#[test]
fn failed_receipt_rolls_back_the_assignment_and_background_checkpoint() {
    let f = Fixture::new();
    f.schedule(3, true);
    f.send(4, create("build"));
    let file = path(&f.home);
    let inject = |sql| {
        rusqlite::Connection::open(&file)
            .unwrap()
            .execute_batch(sql)
            .unwrap()
    };
    inject("CREATE TRIGGER reject_receipt BEFORE INSERT ON team_events BEGIN SELECT RAISE(ABORT,'write failure'); END;");
    assert_eq!(f.home.store().drive(NAME), Err(Error::Storage));
    let before = f.plan();
    assert_eq!(before["revision"], 5);
    assert_eq!(before["plan"]["tasks"][0]["attempt"], 0);
    inject("DROP TRIGGER reject_receipt;");
    assert!(f.pump());
    assert!(!f.pump());
    let after = f.plan();
    assert_eq!(after["revision"], 6);
    assert_eq!(after["plan"]["tasks"][0]["attempt"], 1);
    assert_eq!(after["plan"]["tasks"][0]["status"], "assigned");
}

#[test]
fn uncommitted_upgrade_keeps_ordinary_rows_and_schema_readable() {
    let h = Home::new();
    h.install(STUDIO);
    h.change(NAME, "enable");
    let mut pin = h.pin(NAME);
    let old = json!({"action":"create","title":"Old task","assignee":"Writer","task":"ordinary",
        "stages":["implement","verify"],"revision":0,"requestId":Uuid::new_v4().to_string()});
    h.board(&pin, old).unwrap();
    let lead = h
        .board(
            &pin,
            json!({"action":"protect","requestId":Uuid::new_v4().to_string(),"revision":1}),
        )
        .unwrap();
    pin["token"] = lead["credential"]["token"].clone();
    let db = rusqlite::Connection::open(path(&h)).unwrap();
    let schema = || {
        db.query_row("PRAGMA user_version", [], |row| row.get::<_, u32>(0))
            .unwrap()
    };
    assert_eq!(schema(), 3);
    db.execute_batch("CREATE TABLE team_events(dummy TEXT);")
        .unwrap();
    assert_eq!(
        h.board(&pin, write(2, create("isolated"))),
        Err(Error::Storage)
    );
    assert_eq!(schema(), 3);
    assert_eq!(h.list(&pin)["tasks"][0]["task"], "ordinary");
    db.execute_batch("DROP TABLE team_events;").unwrap();
    h.board(&pin, write(2, create("isolated"))).unwrap();
    assert_eq!(schema(), 4);
    let list = h.list(&pin);
    assert_eq!(list["revision"], 3);
    assert_eq!(list["tasks"].as_array().unwrap().len(), 1);
    assert_eq!(list["tasks"][0]["task"], "ordinary");
}
