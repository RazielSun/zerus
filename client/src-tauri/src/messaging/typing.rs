//! Typing is transient. A slow upload, long poll or SSH read must not starve
//! refreshes, and a failed refresh must never delay actual message delivery.
use super::{runtime::Activation, Address, Binding, Host, Identity, Messenger};
use std::collections::HashMap;
use std::time::{Duration, Instant};
use tokio::sync::watch;

#[derive(Clone, PartialEq)]
struct Target {
    chat: Address,
    preview_until: Option<Instant>,
    id: Identity,
}

fn targets(links: &[Binding]) -> Vec<Target> {
    links
        .iter()
        .filter(|l| !l.paused)
        .map(|l| Target {
            chat: l.chat.id,
            preview_until: l.draft.visible_until,
            id: l.id.clone(),
        })
        .collect()
}

// One latest snapshot per enabled adapter. The receiver never owns the store,
// takes an Activity cursor or polls Telegram for incoming updates.
pub(super) struct Watch(watch::Sender<Vec<Target>>);

impl Watch {
    pub fn start<A: Messenger>(
        api: &A,
        host: &Host,
        activation: &Activation,
        links: &[Binding],
    ) -> Option<Self> {
        let (tx, mut rx) = watch::channel(targets(links));
        let (api, host, activation) = (api.clone(), host.clone(), activation.clone());
        std::thread::Builder::new()
            .name(format!("{}.typing", A::ID))
            .spawn(move || {
                let mut active = Vec::new();
                let mut due = HashMap::new();
                loop {
                    if activation.check().is_err() {
                        break;
                    }
                    match rx.has_changed() {
                        Err(_) => break,
                        Ok(changed) if changed || active.is_empty() => {
                            active = rx.borrow_and_update().clone();
                            due.retain(|chat, _| active.iter().any(|t| t.chat == *chat));
                        }
                        Ok(_) => {}
                    }
                    for target in &active {
                        let working = target
                            .preview_until
                            .is_none_or(|until| until <= Instant::now())
                            && host
                                .current(&target.id)
                                .is_ok_and(|row| row.status == "working");
                        if activation.check().is_err() || !matches!(rx.has_changed(), Ok(false)) {
                            break;
                        }
                        refresh(&mut due, target.chat, working, Instant::now(), || {
                            api.typing(target.chat)
                        });
                    }
                    std::thread::sleep(Duration::from_millis(400));
                }
            })
            .ok()?;
        Some(Self(tx))
    }

    pub fn update(&self, links: &[Binding]) -> bool {
        if self.0.is_closed() || !links.iter().any(|l| !l.paused) {
            return false;
        }
        let next = targets(links);
        self.0.send_if_modified(|current| {
            if *current == next {
                return false;
            }
            *current = next;
            true
        });
        true
    }
}

fn refresh(
    due: &mut HashMap<Address, Instant>,
    chat: Address,
    working: bool,
    now: Instant,
    send: impl FnOnce() -> Duration,
) {
    if !working {
        due.remove(&chat);
    } else if due.get(&chat).is_none_or(|&at| at <= now) {
        due.insert(chat, now + send());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn refreshes_only_active_chats_and_starts_a_new_turn_immediately() {
        let start = Instant::now();
        let mut due = HashMap::new();
        let mut calls = Vec::new();
        for (sec, chat, working) in [
            (0, -1, false),
            (0, -2, true),
            (1, -1, true),
            (2, -2, true),
            (3, -1, false),
            (4, -2, true),
            (4, -1, true),
            (5, -1, false),
            (8, -2, false),
        ] {
            refresh(
                &mut due,
                Address::Group(chat),
                working,
                start + Duration::from_secs(sec),
                || {
                    calls.push((sec, chat));
                    Duration::from_secs(4)
                },
            );
        }
        assert_eq!(calls, [(0, -2), (1, -1), (4, -2), (4, -1)]);
        assert!(due.is_empty());
    }
}
