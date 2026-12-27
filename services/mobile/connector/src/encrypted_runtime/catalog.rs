//! An authenticated catalog GET only schedules delivery. It cannot grant
//! membership, select native actions or supply keys for an envelope.
use super::{alerts, Value};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::time::{Duration, SystemTime};
use tokio::time::Instant;

pub(crate) const SESSIONS: u8 = 1;
pub(crate) const PROJECTS: u8 = 2;
pub(crate) const ACCOUNTS: u8 = 4;
pub(crate) const PREVIEW: u8 = 8;
pub(crate) const LEGACY: u8 = 15;
const CONTROL: Duration = Duration::from_secs(24);

#[derive(Clone, Copy)]
pub(crate) struct Stamp(Instant, SystemTime);
impl Stamp {
    pub fn new() -> Self {
        Self(Instant::now(), SystemTime::now())
    }
    fn live(self, lifetime: Duration) -> bool {
        self.0.elapsed() < lifetime && self.1.elapsed().is_ok_and(|age| age < lifetime)
    }
}

type Reader = (String, u8, u64, String);
#[derive(Default)]
pub(crate) struct Hints {
    pub idle: bool,
    pub invitations: bool,
    heartbeat: Duration,
    readers: Option<Vec<Reader>>,
}
impl Hints {
    pub fn parse(response: &Value, unchanged: bool) -> Option<Self> {
        let readers = if let Some(raw) = response.get("catalog_readers_v1") {
            if raw.as_array()?.len() > 4096 {
                return None;
            }
            let rows: Vec<Reader> = serde_json::from_value(raw.clone()).ok()?;
            let mut seen = HashSet::new();
            for (id, mask, ttl, token) in &rows {
                if !crate::pyvalue::canonical_uuid(id)
                    || !seen.insert(id)
                    || *mask > LEGACY
                    || !(1..=30000).contains(ttl)
                    || token.len() != 16
                    || !token.bytes().all(|b| b.is_ascii_hexdigit())
                {
                    return None;
                }
            }
            Some(rows)
        } else {
            None
        };
        Some(Self {
            invitations: false,
            heartbeat: response
                .get("catalog_heartbeat_seconds")
                .and_then(Value::as_u64)
                .map_or(CONTROL, Duration::from_secs)
                .min(CONTROL),
            idle: readers.is_none() && unchanged && response["snapshot_idle_v1"] == true,
            readers,
        })
    }
}

struct Schedule {
    stamp: Stamp,
    heartbeat: Duration,
    head: String,
    invitations: bool,
    readers: HashMap<String, (u8, Duration, String)>,
}

#[derive(Default)]
pub(super) struct Catalog {
    schedule: RefCell<Option<Schedule>>,
    // Fixed caps mirror the manifest's route limit, plus its own slot.
    controls: RefCell<HashMap<String, (String, Stamp)>>,
    pub wake: tokio::sync::Notify,
}
impl Catalog {
    pub fn update(&self, stamp: Stamp, head: &str, hints: Hints) -> HashSet<String> {
        let next = hints.readers.map(|rows| Schedule {
            stamp,
            invitations: hints.invitations,
            heartbeat: hints.heartbeat,
            head: head.into(),
            readers: rows
                .into_iter()
                .map(|(id, mask, ttl, generation)| {
                    (id, (mask, Duration::from_millis(ttl), generation))
                })
                .collect(),
        });
        // A tab can open between long polls. A membership fetch by the
        // request loop must also wake production, even if it already knows
        // the cursor it will send on the next poll.
        let mut changed = HashSet::new();
        if let Some(new) = &next {
            let previous = self.schedule.borrow();
            for (id, (mask, _, generation)) in &new.readers {
                if previous
                    .as_ref()
                    .and_then(|s| s.readers.get(id))
                    .is_none_or(|(part, _, old)| generation != old || mask != part)
                {
                    changed.insert(id.clone());
                }
            }
            if !changed.is_empty() {
                self.wake.notify_one();
            }
        }
        *self.schedule.borrow_mut() = next;
        changed
    }
    pub fn supported(&self) -> bool {
        self.schedule.borrow().is_some()
    }
    pub fn vacant(&self) -> bool {
        self.schedule
            .borrow()
            .as_ref()
            .is_some_and(|s| !s.readers.values().any(|(_, ttl, _)| s.stamp.live(*ttl)))
    }
    pub fn cached_empty(&self) -> bool {
        self.schedule
            .borrow()
            .as_ref()
            .is_some_and(|s| !s.invitations && s.readers.is_empty() && s.stamp.live(CONTROL))
    }
    pub fn poll_path(&self) -> String {
        let mut path = String::from("/v2/node/requests?wait=25");
        if let Some(schedule) = self.schedule.borrow().as_ref() {
            let cursor = schedule
                .readers
                .values()
                .filter(|(_, ttl, _)| schedule.stamp.live(*ttl))
                .map(|(_, _, generation)| generation.as_str())
                .max()
                .unwrap_or("idle");
            path.push_str("&catalog=");
            path.push_str(cursor);
        }
        path
    }
    pub fn sections(&self) -> u8 {
        self.schedule.borrow().as_ref().map_or(LEGACY, |s| {
            s.readers
                .values()
                .filter(|(_, ttl, _)| s.stamp.live(*ttl))
                .fold(0, |mask, (part, _, _)| mask | part)
        })
    }
    pub fn reader(&self, head: &str, id: &str) -> Option<(u8, Option<String>)> {
        let schedule = self.schedule.borrow();
        let Some(s) = schedule.as_ref() else {
            return Some((LEGACY, None));
        };
        let (mask, ttl, generation) = s.readers.get(id)?;
        (head == s.head && s.stamp.live(*ttl)).then(|| (*mask, Some(generation.clone())))
    }
    pub fn unchanged(&self, slot: &str, key: &str) -> bool {
        self.supported()
            && self
                .controls
                .borrow()
                .get(slot)
                .is_some_and(|(previous, _)| previous == key)
    }
    pub fn due(&self, slot: &str, key: &str) -> bool {
        let heartbeat = self
            .schedule
            .borrow()
            .as_ref()
            .map_or(CONTROL, |s| s.heartbeat);
        !self.vacant()
            || !self
                .controls
                .borrow()
                .get(slot)
                .is_some_and(|(previous, stamp)| previous == key && stamp.live(heartbeat))
    }
    pub fn sent(&self, slot: &str, key: String) {
        let mut controls = self.controls.borrow_mut();
        if controls.len() >= 257 && !controls.contains_key(slot) {
            controls.clear();
        }
        controls.insert(slot.into(), (key, Stamp::new()));
    }
    pub fn invalidate(&self) {
        self.controls.borrow_mut().clear();
    }
}

pub(super) fn project(row: &mut Value, mask: u8) {
    if mask == LEGACY {
        return;
    }
    let snapshot = row["snapshot"].as_object_mut().expect("checked listing");
    snapshot.insert("catalog_sections_v1".into(), Value::from(mask));
    if mask & ACCOUNTS == 0 {
        snapshot.remove("mobile_accounts");
    }
    if mask & (PROJECTS | SESSIONS) == 0 {
        snapshot.remove("mobile_projects");
    } else if mask & (PROJECTS | SESSIONS) != PROJECTS | SESSIONS {
        if let Some(groups) = snapshot
            .get_mut("mobile_projects")
            .and_then(|v| v.get_mut("projects"))
            .and_then(Value::as_array_mut)
        {
            // Session grouping needs membership and labels, never the folder catalog.
            for project in groups.iter_mut().filter_map(Value::as_object_mut) {
                if mask & SESSIONS == 0 {
                    // Task replication consumes only project IDs and digests.
                    project.retain(|key, _| matches!(key.as_str(), "id" | "tasks_digest"));
                } else {
                    project.remove("folders");
                    project.remove("archives");
                }
            }
        }
    }
    if mask & SESSIONS == 0 {
        snapshot.insert("sessions".into(), Value::Array(Vec::new()));
    } else if mask & PREVIEW == 0
        && snapshot
            .get("mobile_archive")
            .is_some_and(|v| v["available"] == true)
    {
        if let Some(rows) = snapshot.get_mut("sessions").and_then(Value::as_array_mut) {
            rows.retain(|row| !alerts::archived(row));
        }
        snapshot.get_mut("mobile_archive").unwrap()["loaded"] = Value::from(0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    const PHONE: &str = "00000000-0000-4000-8000-000000000001";
    #[tokio::test(start_paused = true)]
    async fn leases_expire_locally_without_a_successful_refresh() {
        let catalog = Catalog::default();
        let reply = json!({"catalog_readers_v1":[[PHONE,1,30000,"4000000000000000"]]});
        let started = Stamp::new();
        tokio::time::advance(Duration::from_secs(8)).await;
        catalog.update(started, "head", Hints::parse(&reply, true).unwrap());
        assert_eq!(catalog.sections(), SESSIONS);
        assert!(catalog.reader("old", PHONE).is_none());
        assert_eq!(
            catalog.poll_path(),
            "/v2/node/requests?wait=25&catalog=4000000000000000"
        );
        tokio::time::advance(Duration::from_secs(22)).await;
        assert!(catalog.reader("head", PHONE).is_none());
        assert!(catalog.vacant());
        assert_eq!(catalog.sections(), 0);
        assert!(catalog.poll_path().ends_with("catalog=idle"));
        assert!(Hints::parse(
            &json!({"catalog_readers_v1":[[PHONE,1,30001,"4000000000000000"]]}),
            true
        )
        .is_none());
        catalog.update(
            Stamp::new(),
            "head",
            Hints::parse(&json!({}), true).unwrap(),
        );
        assert_eq!(catalog.reader("head", PHONE), Some((LEGACY, None)));
        assert_eq!(catalog.poll_path(), "/v2/node/requests?wait=25");
    }

    #[test]
    fn projections_do_not_cross_readers() {
        let full = json!({"snapshot":{"sessions":[{"name":"only session"}],"mobile_projects":{"projects":[{"name":"label","folders":["path"]}]},"mobile_accounts":{"accounts":["private"]}}});
        let mut sessions = full.clone();
        project(&mut sessions, SESSIONS);
        assert!(!sessions.to_string().contains("private"));
        assert!(!sessions.to_string().contains("path"));
        assert!(sessions.to_string().contains("label"));
        let mut tasks = full.clone();
        project(&mut tasks, PROJECTS);
        assert!(!tasks.to_string().contains("path"));
        assert!(!tasks.to_string().contains("label"));
        let mut accounts = full.clone();
        project(&mut accounts, ACCOUNTS);
        assert!(!accounts.to_string().contains("only session"));
        assert!(!accounts.to_string().contains("label"));
        assert!(accounts.to_string().contains("private"));
        let mut legacy = full.clone();
        project(&mut legacy, LEGACY);
        assert_eq!(legacy, full);
    }
}
