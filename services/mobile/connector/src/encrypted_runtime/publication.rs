//! A successful snapshot POST is evidence only for this process and this
//! route/recipient. The durable journal also contains unacknowledged sends.
use super::{encoded, Result, Value};
use std::collections::{HashMap, HashSet};
use std::time::Duration;
use tokio::time::Instant;
use zerus_relay::json::digest;

const REFRESH: Duration = Duration::from_secs(30);
const IDLE_REFRESH: Duration = Duration::from_secs(300);

struct Recent {
    key: String,
    sent: Instant,
    wall: u64,
}

impl Recent {
    fn new(key: String, wall: u64) -> Self {
        Self {
            key,
            sent: Instant::now(),
            wall,
        }
    }

    fn matches(&self, key: &str, now: u64, lifetime: Duration) -> bool {
        // Monotonic time covers clock corrections and wall time covers suspend.
        self.key == key
            && self.sent.elapsed() < lifetime
            && now
                .checked_sub(self.wall)
                .is_some_and(|age| age < lifetime.as_secs())
    }
}

#[derive(Default)]
pub(super) struct Acknowledgements {
    slots: HashMap<String, Recent>,
    idle_head: Option<Recent>,
}

impl Acknowledgements {
    pub(super) fn activity(&mut self, head: &str, idle: bool, now: u64) {
        self.idle_head = idle.then(|| Recent::new(head.into(), now));
    }

    pub(super) fn idle(&self, head: &str, now: u64) -> bool {
        self.idle_head
            .as_ref()
            .is_some_and(|hint| hint.matches(head, now, REFRESH))
    }

    pub(super) fn current(&mut self, slot: &str, key: &str, now: u64, idle: bool) -> bool {
        let lifetime = if idle { IDLE_REFRESH } else { REFRESH };
        if self
            .slots
            .get(slot)
            .is_some_and(|previous| previous.matches(key, now, lifetime))
        {
            return true;
        }
        // Invalidate before any new send. If B replaced A but its reply was
        // lost, changing back to A must publish again.
        self.slots.remove(slot);
        false
    }

    pub(super) fn acknowledged(&mut self, slot: String, key: String, now: u64) {
        if self.slots.len() < crate::journal::SNAPSHOT_SLOTS {
            self.slots.insert(slot, Recent::new(key, now));
        }
    }

    pub(super) fn retain(&mut self, slots: &HashSet<String>) {
        self.slots.retain(|slot, _| slots.contains(slot));
    }
}

// When every phone is away, coalesce listing churn. A changed alert or a
// withdrawal still publishes the current listing before signaling the phone.
// The order of the sessions is immaterial to the set of active alerts.
pub(super) fn idle_digest(
    machine: &str,
    name: &str,
    delivery: &str,
    signals: &[Value],
) -> Result<String> {
    let mut active: Vec<_> = signals
        .iter()
        .map(|s| {
            (
                s["scope_id"].as_str(),
                s["kind"].as_str(),
                s["change_id"].as_str(),
            )
        })
        .collect();
    active.sort_unstable();
    encoded(&(machine, name, delivery, active)).map(digest)
}

// Match the desktop watcher's observation fields. The connector already
// removes process_work.sampled_at and sends presence separately. Mask only
// the comparison, never the encrypted bytes or retained inventory rows.
pub(super) fn listing_digest(row: &mut Value) -> Result<String> {
    let metrics = row["snapshot"].get_mut("metrics").map(Value::take);
    let mut clocks = Vec::new();
    if let Some(rows) = row["snapshot"]
        .get_mut("sessions")
        .and_then(Value::as_array_mut)
    {
        for (index, item) in rows.iter_mut().enumerate() {
            if let Some(clock) = item.get_mut("goal_observed_at") {
                clocks.push((index, clock.take()));
            }
        }
    }
    let key = encoded(row).map(digest);
    if let Some(metrics) = metrics {
        row["snapshot"]["metrics"] = metrics;
    }
    for (index, clock) in clocks {
        row["snapshot"]["sessions"][index]["goal_observed_at"] = clock;
    }
    key
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[tokio::test(start_paused = true)]
    async fn only_recent_confirmations_for_the_same_slot_suppress_posts() {
        let mut sent = Acknowledgements::default();
        sent.acknowledged("a".into(), "x".into(), 10);
        assert!(sent.current("a", "x", 39, false));
        assert!(!sent.current("b", "x", 39, false));
        assert!(!sent.current("a", "x", 40, false));
        sent.acknowledged("a".into(), "x".into(), 40);
        assert!(!sent.current("a", "x", 39, false));
        sent.acknowledged("a".into(), "x".into(), 40);
        tokio::time::advance(REFRESH).await;
        assert!(!sent.current("a", "x", 40, false));
        sent.acknowledged("a".into(), "x".into(), 70);
        sent.retain(&HashSet::new());
        assert!(!sent.current("a", "x", 71, false));
    }

    #[test]
    fn only_observation_fields_are_masked_and_the_packet_is_preserved() {
        let mut row = json!({"snapshot":{"sessions":[{"goal_observed_at":1,"goal":"first",
            "last_event_at":1,"mobile_attention":[{"goal_observed_at":1}]}],"metrics":{"cpu":1}}});
        let key = listing_digest(&mut row).unwrap();
        row["snapshot"]["sessions"][0]["goal_observed_at"] = json!(2);
        row["snapshot"]["metrics"]["cpu"] = json!(2);
        let before = row.clone();
        assert_eq!(listing_digest(&mut row).unwrap(), key);
        assert_eq!(row, before);
        for path in [
            "/goal",
            "/last_event_at",
            "/mobile_attention/0/goal_observed_at",
        ] {
            let mut changed = row.clone();
            *changed["snapshot"]["sessions"][0]
                .pointer_mut(path)
                .unwrap() = json!("next");
            assert_ne!(listing_digest(&mut changed).unwrap(), key);
        }
    }

    #[tokio::test(start_paused = true)]
    async fn idle_requires_fresh_evidence_and_never_renews_a_snapshot_by_itself() {
        let mut sent = Acknowledgements::default();
        sent.activity("head", true, 10);
        assert!(sent.idle("head", 39));
        assert!(!sent.idle("other", 11));
        assert!(!sent.idle("head", 9));
        assert!(!sent.idle("head", 40));
        sent.acknowledged("a".into(), "x".into(), 10);
        tokio::time::advance(REFRESH).await;
        assert!(!sent.idle("head", 10));
        sent.activity("head", true, 309);
        assert!(sent.current("a", "x", 309, true));
        assert!(!sent.current("a", "x", 310, true));
        sent.acknowledged("a".into(), "x".into(), 310);
        tokio::time::advance(IDLE_REFRESH).await;
        assert!(!sent.current("a", "x", 310, true));
        sent.activity("head", false, 310);
        assert!(!sent.idle("head", 310));
    }
}
