//! Exercise sharing with a real installation, tokens and fresh readers.
//! Only the native handout and the confirmed handoff witness are fixtures.
use super::*;
use crate::settings::extension_packages::board::{handoff_witness, share_result, TeamResult};
use zerus_client_core::desktop::team_person_actions::{WorkSnapshot, WorkState};

const TIME: u64 = 1_767_225_600_000;

struct Case {
    f: Fixture,
    other: Value,
    key: String,
    epoch: String,
    work: WorkSnapshot,
}

fn owner(f: &Fixture) -> Value {
    let mut request = f.home.pin(NAME);
    request["action"] = json!("plan");
    f.home
        .store()
        .board_request(&request.to_string(), true)
        .unwrap()
}

impl Case {
    fn new() -> Self {
        let f = Fixture::new();
        f.send(3, create("one"));
        f.send(4, json!({"op":"tick"}));
        let grant = json!({
            "action":"grant", "requestId":Uuid::new_v4().to_string(),
            "revision":5, "role":"member"
        });
        let other = f.home.board(&f.pin, grant).unwrap()["credential"].clone();
        let key = key(f.home.store().read().unwrap());
        let work = WorkSnapshot {
            project: "example-project".into(),
            team: Uuid::new_v4().to_string(),
            task: Uuid::new_v4().to_string(),
            revision: 10,
            node: 1,
            generation: 1,
            state: WorkState::InProgress,
            worker: Some("member-1".into()),
            binding: Some("a".repeat(64)),
            report: false,
            archived: false,
        };
        let epoch = owner(&f)["epoch"].as_str().unwrap().to_owned();
        handoff_witness(f.home.0.path(), &key, "one", 1, Some(&work.task)).unwrap();
        Self {
            f,
            key,
            other,
            epoch,
            work,
        }
    }

    fn result(&self) -> TeamResult<'_> {
        TeamResult {
            id: NAME,
            task: "one",
            stage: 1,
            round: 1,
            attempt: 1,
            member: self.f.member["memberId"].as_str().unwrap(),
            epoch: &self.epoch,
            revision: 6,
            request_id: &self.work.task,
            work: &self.work,
            checked_at: TIME,
        }
    }

    fn share(&self, result: TeamResult<'_>) -> Result<Value> {
        self.f
            .home
            .store()
            .with_board(|dir, _| share_result(dir, &self.key, result))
    }

    fn member(&self, actor: &Value, op: Value) -> Result<Value> {
        let mut pin = self.f.pin.clone();
        pin["token"] = actor["token"].clone();
        self.f.home.board(&pin, op)
    }
}

#[test]
fn shared_result_has_only_three_fields_and_no_command_effect() {
    let c = Case::new();
    let f = &c.f;
    let journal = || {
        f.home
            .board(&f.pin, json!({"action":"journal","after":0}))
            .unwrap()
    };
    let before = journal();
    let mut plan = f.plan();
    let shared = json!({"state":"in_progress","report":false,"checkedAt":TIME});
    assert_eq!(c.share(c.result()).unwrap(), shared);
    assert_eq!(c.share(c.result()).unwrap(), shared);
    plan["plan"]["tasks"][0]["teamResult"] = shared.clone();
    assert_eq!(f.plan(), plan);
    assert_eq!(journal(), before);
    assert_eq!(owner(f)["plan"], plan["plan"]);
    assert_eq!(
        c.member(&f.member, json!({"action":"plan"})).unwrap()["plan"],
        plan["plan"]
    );
    let other = c.member(&c.other, json!({"action":"plan"})).unwrap();
    assert!(other["plan"]["tasks"][0].get("teamResult").is_none());
    assert_eq!(
        f.home
            .board(&f.pin, json!({"action":"plan","teamResult":shared})),
        Err(Error::Invalid)
    );

    let started = c
        .member(
            &f.member,
            write(6, json!({"op":"start","task":"one","attempt":1})),
        )
        .unwrap();
    assert_eq!(started["plan"]["tasks"][0]["teamResult"], shared);
    assert!(started["receipt"].get("teamResult").is_none());
    let submitted = c
        .member(
            &f.member,
            write(
                7,
                json!({"op":"submit","task":"one","attempt":1,"note":"Review this"}),
            ),
        )
        .unwrap();
    assert!(submitted["plan"]["tasks"][0].get("teamResult").is_none());
    assert!(owner(f)["plan"]["tasks"][0].get("teamResult").is_none());
}

#[test]
fn shared_result_cannot_move_to_another_worker_or_generation_or_regress() {
    let c = Case::new();
    c.share(c.result()).unwrap();
    let work = WorkSnapshot {
        state: WorkState::Reported,
        report: true,
        revision: 11,
        ..c.work.clone()
    };
    let update = || TeamResult {
        work: &work,
        checked_at: TIME + 1,
        ..c.result()
    };
    let published = c.share(update()).unwrap();
    assert_eq!(
        published,
        json!({"state":"reported","report":true,"checkedAt":TIME+1})
    );
    assert_eq!(c.share(c.result()), Err(Error::Stale));
    assert_eq!(
        c.share(TeamResult {
            checked_at: TIME,
            ..update()
        }),
        Err(Error::Stale)
    );

    for changed in [
        WorkSnapshot {
            generation: 2,
            ..work.clone()
        },
        WorkSnapshot {
            worker: Some("member-2".into()),
            ..work.clone()
        },
        WorkSnapshot {
            binding: Some("b".repeat(64)),
            ..work.clone()
        },
        WorkSnapshot {
            node: 3,
            ..work.clone()
        },
        WorkSnapshot {
            team: Uuid::new_v4().to_string(),
            ..work.clone()
        },
        WorkSnapshot {
            revision: 10,
            ..work.clone()
        },
        WorkSnapshot {
            state: WorkState::Accepted,
            ..work.clone()
        },
        WorkSnapshot {
            report: false,
            revision: 12,
            ..work.clone()
        },
    ] {
        assert_eq!(
            c.share(TeamResult {
                work: &changed,
                checked_at: TIME + 2,
                ..c.result()
            }),
            Err(Error::Stale)
        );
    }
    assert_eq!(c.f.plan()["plan"]["tasks"][0]["teamResult"], published);
    let no_worker = WorkSnapshot {
        worker: None,
        binding: None,
        ..c.work.clone()
    };
    assert_eq!(
        c.share(TeamResult {
            work: &no_worker,
            ..c.result()
        }),
        Err(Error::Invalid)
    );
    let cancelled = WorkSnapshot {
        state: WorkState::Cancelled,
        revision: 12,
        report: false,
        ..work
    };
    let status = c
        .share(TeamResult {
            work: &cancelled,
            checked_at: TIME + 2,
            ..c.result()
        })
        .unwrap();
    assert_eq!(
        status,
        json!({"state":"cancelled","report":false,"checkedAt":TIME+2})
    );
}

#[test]
fn sharing_rechecks_the_witness_epoch_and_exact_assignment() {
    let c = Case::new();
    let wrong = WorkSnapshot {
        task: Uuid::new_v4().to_string(),
        ..c.work.clone()
    };
    for stale in [
        TeamResult {
            epoch: "wrong",
            ..c.result()
        },
        TeamResult {
            revision: 5,
            ..c.result()
        },
        TeamResult {
            member: c.other["memberId"].as_str().unwrap(),
            ..c.result()
        },
        TeamResult {
            request_id: &wrong.task,
            work: &wrong,
            ..c.result()
        },
        TeamResult {
            stage: 2,
            ..c.result()
        },
        TeamResult {
            round: 2,
            ..c.result()
        },
        TeamResult {
            attempt: 2,
            ..c.result()
        },
    ] {
        assert_eq!(c.share(stale), Err(Error::Stale));
    }
    assert!(c.f.plan()["plan"]["tasks"][0].get("teamResult").is_none());

    c.share(c.result()).unwrap();
    let f = &c.f;
    let revoke = json!({
        "action":"revoke", "revision":6,
        "memberId":f.member["memberId"], "requestId":Uuid::new_v4().to_string()
    });
    let revoked = f.home.board(&f.pin, revoke).unwrap();
    assert_eq!(revoked["revision"], 7);
    assert_eq!(
        c.member(&f.member, json!({"action":"plan"})),
        Err(Error::Permissions)
    );
    f.send(
        7,
        json!({"op":"staff","memberId":c.other["memberId"],"roles":["developer"]}),
    );
    let reassigned = f.send(8, json!({"op":"tick"}));
    assert_eq!(reassigned["plan"]["tasks"][0]["attempt"], 2);
    assert!(reassigned["plan"]["tasks"][0].get("teamResult").is_none());
    assert_eq!(c.share(c.result()), Err(Error::Stale));
    let next = || TeamResult {
        revision: 9,
        attempt: 2,
        member: c.other["memberId"].as_str().unwrap(),
        request_id: &wrong.task,
        work: &wrong,
        ..c.result()
    };
    assert_eq!(c.share(next()), Err(Error::Stale));
    handoff_witness(f.home.0.path(), &c.key, "one", 2, Some(&wrong.task)).unwrap();
    assert_eq!(
        c.share(next()).unwrap(),
        f.plan()["plan"]["tasks"][0]["teamResult"]
    );
}

#[test]
fn a_changed_board_witness_cannot_attest_to_another_report() {
    let c = Case::new();
    c.share(c.result()).unwrap();
    let db = rusqlite::Connection::open(path(&c.f.home)).unwrap();
    db.execute(
        "UPDATE native_handoffs SET request=?",
        [Uuid::new_v4().to_string()],
    )
    .unwrap();
    assert_eq!(
        c.f.home.board(&c.f.pin, json!({"action":"plan"})),
        Err(Error::Storage)
    );
}
