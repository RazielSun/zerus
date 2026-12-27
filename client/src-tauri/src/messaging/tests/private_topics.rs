use super::*;

fn personal(w: &mut Worker<FakeAdapter, FakeHost>) -> Address {
    let id = w.store.links.remove(0).id;
    w.attach_destination(
        id,
        topics::Destination::private(w.store.account.as_ref().unwrap()),
        TopicTitle::new(Some("Design"), "Review"),
        None,
        Some(true),
        None,
    )
    .unwrap();
    w.host.title.replace("Review".into());
    w.host.working.set(true);
    w.store.links[0].chat.id
}

fn read(w: &mut Worker<FakeAdapter, FakeHost>, page: serde_json::Value) {
    w.host.page.replace(Some(page));
    w.store.links[0].polled = None;
    w.tick().unwrap();
}

#[test]
fn one_preview_per_new_activity_snapshot_no_timer_no_replay_and_normal_final() {
    let (_temp, mut w) = fixture();
    let chat = personal(&mut w);
    assert_eq!(
        chat,
        Address::Private {
            owner: 7,
            thread: 42
        }
    );
    let mut snapshot = json!({"agent":"codex","cursor":2,"events":[],
        "provider_messages":[commentary("a",3,"First"),commentary("b",4,"Second")]});
    read(&mut w, snapshot.clone());
    read(&mut w, snapshot.clone());
    w.tick().unwrap();
    let api = w.api.as_ref().unwrap();
    assert_eq!(api.drafts.borrow().len(), 1);
    let (to, id, body) = api.drafts.borrow()[0].clone();
    assert!(body.ends_with("Second") && !body.contains("First"));
    assert_eq!(to, chat);
    assert_ne!(id, 0);
    assert!(api.sent.borrow().is_empty());
    assert!(!std::fs::read_to_string(&w.file).unwrap().contains("Second"));
    snapshot["provider_messages"]
        .as_array_mut()
        .unwrap()
        .push(commentary("c", 5, "Third"));
    read(&mut w, snapshot.clone());
    let api = w.api.as_ref().unwrap();
    assert_eq!(api.drafts.borrow()[1].1, id);
    snapshot["provider_messages"]
        .as_array_mut()
        .unwrap()
        .push(commentary("d", 6, "Too late"));
    snapshot["events"] = json!([{"run_id":"run","type":"Stop","seq":3,"at":7,"detail":"Done"}]);
    snapshot["cursor"] = json!(3);
    w.host.working.set(false);
    read(&mut w, snapshot.clone());
    w.store = load(&w.file);
    w.store.recover();
    read(&mut w, snapshot.clone());
    read(&mut w, snapshot);
    let api = w.api.as_ref().unwrap();
    assert_eq!(api.drafts.borrow().len(), 2);
    assert_eq!(&*api.sent.borrow(), &[(7, "Done".into())]);
}

#[test]
fn ambiguous_or_limited_draft_never_blocks_a_final_or_creates_a_permanent_step() {
    for rate in [false, true] {
        let (_temp, mut w) = fixture();
        personal(&mut w);
        let api = w.api.as_ref().unwrap();
        api.rate_limit.set(rate);
        api.lost_ack.set(!rate);
        let snapshot = json!({"agent":"codex","cursor":2,"events":[],
            "provider_messages":[commentary("a",3,"First")]});
        read(&mut w, snapshot.clone());
        assert!(!w.store.links[0].uncertain);
        assert!(w.store.links[0].progress.is_none());
        let api = w.api.as_ref().unwrap();
        api.rate_limit.set(false);
        api.lost_ack.set(false);
        read(&mut w, snapshot);
        if rate {
            read(
                &mut w,
                json!({"agent":"codex","cursor":2,"events":[],
                "provider_messages":[commentary("b",4,"Suppressed during limit")]}),
            );
        }
        w.host.working.set(false);
        read(
            &mut w,
            json!({"agent":"codex","cursor":3,"events":[
            {"run_id":"run","type":"Stop","seq":3,"at":5,"detail":"Final"}]}),
        );
        let api = w.api.as_ref().unwrap();
        assert_eq!(api.drafts.borrow().len(), 1);
        assert_eq!(&*api.sent.borrow(), &[(7, "Final".into())]);
    }
}

#[test]
fn move_fences_old_route_and_private_access_and_restores_verified_topic() {
    let (_temp, mut w) = fixture();
    let id = w.store.links[0].id.clone();
    let target = || TopicTitle::new(Some("Design"), "Review");
    let switch = |w: &mut Worker<FakeAdapter, FakeHost>| {
        w.attach_destination(
            id.clone(),
            topics::Destination::private(w.store.account.as_ref().unwrap()),
            target(),
            None,
            None,
            Some(0),
        )
    };
    w.host.working.set(true);
    assert!(w.check_move(0, &id).is_err());
    w.host.working.set(false);
    w.store.links[0].uncertain = true;
    assert!(w.check_move(0, &id).is_err());
    w.store.links[0].uncertain = false;
    w.api.as_ref().unwrap().no_network.set(true);
    assert!(switch(&mut w).is_err());
    assert_eq!(w.store.links[0].chat.id, Address::Group(-17));
    w.api.as_ref().unwrap().no_network.set(false);
    switch(&mut w).unwrap();
    let chat = w.store.links[0].chat.id;
    assert!(w.store.valid_topics());
    assert_eq!(w.store.accepts(chat, 7), Some(0));
    assert_eq!(w.store.accepts(chat, 8), None);
    assert_eq!(w.store.accepts(Address::Group(-17), 7), None);
    assert_eq!(
        w.store.accepts(
            Address::Private {
                owner: 7,
                thread: 43
            },
            7
        ),
        None
    );
    assert!(w
        .access(access::Target::Session(0), access::Action::Status)
        .is_err());
    let link = w.store.links.remove(0);
    w.store.remember_topic(link);
    w.attach_destination(
        id,
        topics::Destination::private(w.store.account.as_ref().unwrap()),
        target(),
        None,
        None,
        None,
    )
    .unwrap();
    assert_eq!(w.store.links[0].chat.id, chat);
    assert_eq!(w.api.as_ref().unwrap().topics.borrow().len(), 1);
    w.store.account.as_mut().unwrap().owner.id = 9;
    assert!(!w.store.valid_topics());
}

#[test]
fn private_launch_is_pinned_to_owner_not_auto_export_or_group_changes() {
    let (temp, fixture) = fixture();
    let host = Host {
        pump: Default::default(),
        actions: crate::actions::Actions::new(temp.path().join("marks")),
    };
    let mut w = Worker::<Telegram>::new(fixture.file, host, Default::default()).unwrap();
    w.store = fixture.store;
    let mut launch = fresh_launch();
    launch.private_account = Some("fixture".into());
    w.enqueue(launch.clone());
    w.discard_launches_for(Some("design"));
    assert_eq!(w.launches.len(), 1);
    w.store.account.as_mut().unwrap().key = "other".into();
    let mut public = forum(-21, Some("design"));
    public.automatic_since = Some(1);
    w.store.forums.push(public);
    w.advance_launch();
    assert!(w.launches.is_empty());
    w.enqueue(launch);
    assert!(w.launches.is_empty());
}

#[test]
fn disabling_progress_and_restarting_keep_private_history_out_of_drafts() {
    let (_temp, mut w) = fixture();
    personal(&mut w);
    let key = w.store.links[0].key.clone();
    w.set_updates(0, &key, Some(false)).unwrap();
    let mut snapshot = json!({"agent":"codex","cursor":2,"events":[],"provider_messages":[commentary("a",3,"Hidden")]});
    read(&mut w, snapshot.clone());
    w.set_updates(0, &key, Some(true)).unwrap();
    read(&mut w, snapshot.clone());
    w.store = load(&w.file);
    w.store.recover();
    snapshot["provider_messages"] = json!([commentary("b", 4, "While away")]);
    read(&mut w, snapshot.clone());
    read(&mut w, snapshot.clone());
    assert!(w.api.as_ref().unwrap().drafts.borrow().is_empty());
    snapshot["provider_messages"] = json!([commentary("c", 5, "Back")]);
    read(&mut w, snapshot);
    let drafts = w.api.as_ref().unwrap().drafts.borrow();
    assert_eq!(drafts.len(), 1);
    assert!(drafts[0].2.ends_with("Back"));
}
