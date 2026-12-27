use super::*;

#[test]
fn existing_groups_keep_every_step_unless_edits_are_explicitly_selected() {
    assert!(UpdateDefaults::default().separate_messages);
    let (_temp, mut w) = fixture();
    let legacy = json!({"enabled":true, "projects": {}});
    w.store.update_defaults = Some(serde_json::from_value(legacy).unwrap());
    w.store.recover();
    assert!(w.store.update_defaults.as_ref().unwrap().separate_messages);
    snapshot(&mut w, &[], false);
    snapshot(&mut w, &[], false);
    for _ in 0..3 {
        snapshot(&mut w, &["Step one", "Step two"], true);
    }
    let api = w.api.as_ref().unwrap();
    let sent = api.sent.borrow();
    assert_eq!(sent.len(), 4);
    assert!(sent[1].1.ends_with("Step one"));
    assert!(sent[2].1.ends_with("Step two"));
    assert_eq!(sent[3].1, "Final reply");
    assert!(api.previews.borrow().is_empty());
}

fn snapshot(w: &mut Worker<FakeAdapter, FakeHost>, steps: &[&str], done: bool) {
    let rows = steps
        .iter()
        .enumerate()
        .map(|(i, s)| commentary(&format!("step{i}"), 4 + i as i64, s))
        .collect::<Vec<_>>();
    let mut events = vec![
        json!({"type":"UserPromptSubmit","seq":3,"run_id":"run","at":3,"detail":"Review my prompt"}),
    ];
    if done {
        events.push(json!({"type":"Stop","seq":4,"run_id":"run","at":10,"detail":"Final reply"}));
    }
    w.host.working.set(!done);
    w.host.page.replace(Some(json!({"agent":"codex","cursor":if done {4} else {3},"events":events,"provider_messages":rows})));
    w.store.links[0].polled = None;
    w.tick().unwrap();
}

#[test]
fn group_progress_edits_only_the_exported_prompt_once_per_snapshot_and_restores_it_after_the_final()
{
    for topic in [false, true] {
        let (_temp, mut w) = fixture();
        w.store
            .update_defaults
            .get_or_insert_default()
            .separate_messages = false;
        if topic {
            w.store.links[0].chat.id = Address::Topic {
                group: -17,
                thread: 19,
            };
        }
        let chat = w.store.links[0].chat.id;
        w.set_updates(0, "binding", Some(true)).unwrap();
        snapshot(&mut w, &[], false);
        snapshot(&mut w, &["Skip", "Check A"], false);
        snapshot(&mut w, &["Skip", "Check A"], false);
        snapshot(&mut w, &["Skip", "Check A", "Check B"], false);
        assert!(w.store.links[0].draft.edited);
        let state = std::fs::read_to_string(&w.file).unwrap();
        assert!(!state.contains("Review my prompt") && !state.contains("Check A"));
        snapshot(&mut w, &["Skip", "Check A", "Check B", "Too late"], true);
        snapshot(&mut w, &[], true);
        let api = w.api.as_ref().unwrap();
        let edits = api.previews.borrow();
        assert_eq!(edits.len(), 3);
        assert!(edits
            .iter()
            .all(|(target, id, _)| *target == chat && *id == 1));
        assert!(edits[0].2.as_deref().unwrap().ends_with("Check A"));
        assert!(edits[1].2.as_deref().unwrap().ends_with("Check B"));
        assert!(edits[2].2.is_none());
        let sent = api.sent.borrow();
        assert_eq!(sent.len(), 2);
        assert!(sent[0].1.ends_with("Review my prompt"));
        assert_eq!(sent[1].1, "Final reply");
        assert!(api.drafts.borrow().is_empty());
        assert!(w.store.links[0].draft.prompt.is_none());
    }
}

#[test]
fn missing_prompt_rejected_edit_or_lost_reply_never_posts_progress_or_blocks_a_final() {
    for mode in ["restart", "rate", "unknown", "disable", "move"] {
        let (_temp, mut w) = fixture();
        w.store
            .update_defaults
            .get_or_insert_default()
            .separate_messages = false;
        w.set_updates(0, "binding", Some(true)).unwrap();
        snapshot(&mut w, &[], false);
        match mode {
            "restart" => {
                w.store = load(&w.file);
                w.store.recover();
            }
            "disable" => w.set_updates(0, "binding", Some(false)).unwrap(),
            "rate" => w.api.as_ref().unwrap().rate_limit.set(true),
            "unknown" => w.api.as_ref().unwrap().lost_ack.set(true),
            "move" => w.store.links[0].chat.id = Address::Group(-18),
            _ => unreachable!(),
        }
        snapshot(&mut w, &["Preview"], false);
        snapshot(&mut w, &["Preview"], false);
        assert!(w.store.links[0].progress.is_none() && !w.store.links[0].uncertain);
        let api = w.api.as_ref().unwrap();
        assert_eq!(
            api.previews.borrow().len(),
            usize::from(matches!(mode, "rate" | "unknown"))
        );
        api.rate_limit.set(false);
        api.lost_ack.set(false);
        snapshot(&mut w, &["Preview"], true);
        let api = w.api.as_ref().unwrap();
        let sent = api.sent.borrow();
        assert_eq!(sent.len(), 2);
        assert_eq!(sent[1].1, "Final reply");
        if mode == "rate" {
            assert_eq!(api.previews.borrow().len(), 1);
        }
    }
}
