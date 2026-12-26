//! Offline comparison of package references on desktop profiles. A device
//! label never identifies an SSH target or authorizes a package operation.
//!
//! Callers supply the extension contract's publisher and bulletin verifiers.
//! No filesystem access, desktop settings, private journal or transport is
//! needed to compare a roster of redacted snapshots.
use crate::settings::ExtensionPackageRef;
use serde::{
    de::{SeqAccess, Visitor},
    Deserialize, Deserializer, Serialize,
};
use serde_json::{json, value::RawValue, Value};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};

pub const MAX_PROFILE_BYTES: usize = 16 << 10;
pub const MAX_FLEET_BYTES: usize = 4 << 20;
type VerifyKey = fn(&str) -> bool;
type VerifyBulletin = fn(&str, &str, &str, u64) -> bool;
const PAGE: usize = 16;
const MAX_DEVICES: usize = 256;
const MAX_PACKAGES: usize = 16;

#[cfg(test)]
mod tests;

fn sha(text: &str) -> String {
    format!("{:x}", Sha256::digest(text.as_bytes()))
}

fn fingerprint(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}

pub fn label(s: &str) -> bool {
    (1..=40).contains(&s.len())
        && s.as_bytes()[0].is_ascii_lowercase()
        && !s.ends_with('-')
        && s.bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
}

// Reject excess input while decoding. A byte cap alone would permit a few
// million empty entries, with a separate allocation for every item.
fn entries<'de, D: Deserializer<'de>, const MAX: usize>(
    input: D,
) -> std::result::Result<Vec<&'de RawValue>, D::Error> {
    struct Objects(usize);
    impl<'de> Visitor<'de> for Objects {
        type Value = Vec<&'de RawValue>;
        fn expecting(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            out.write_str("a bounded list of objects")
        }
        fn visit_seq<A: SeqAccess<'de>>(
            self,
            mut seq: A,
        ) -> std::result::Result<Self::Value, A::Error> {
            let mut rows = Vec::new();
            while let Some(value) = seq.next_element::<&RawValue>()? {
                if rows.len() == self.0 || !value.get().starts_with('{') {
                    return Err(serde::de::Error::custom("invalid list"));
                }
                rows.push(value);
            }
            Ok(rows)
        }
    }
    input.deserialize_seq(Objects(MAX))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Fleet<'a> {
    schema: u8,
    max_age_seconds: u64,
    #[serde(default, borrow, deserialize_with = "entries::<_, MAX_PACKAGES>")]
    publishers: Vec<&'a RawValue>,
    #[serde(borrow, deserialize_with = "entries::<_, MAX_DEVICES>")]
    devices: Vec<&'a RawValue>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Pin {
    id: String,
    key: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Device<'a> {
    device: String,
    client: String,
    group: String,
    #[serde(borrow)]
    snapshot: Option<&'a RawValue>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Snapshot {
    api_version: u8,
    device: String,
    captured_at: u64,
    inventory: Inventory,
    incidents: Option<Incidents>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Incidents {
    checked_at: u64,
    blocks: Vec<Block>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Block {
    id: String,
    version: String,
    digest: String,
}

impl Incidents {
    fn blocks(&self, id: &str, version: &str, digest: &str) -> bool {
        self.blocks
            .iter()
            .any(|b| b.id == id && b.version == version && b.digest == digest)
    }

    fn valid(&self, captured_at: u64) -> bool {
        let mut seen = BTreeSet::new();
        (1..=captured_at).contains(&self.checked_at)
            && self.blocks.len() <= 128
            && self.blocks.iter().all(|b| {
                b.id.len() <= 96
                    && b.id.contains('.')
                    && b.id.split('.').all(label)
                    && parts(&b.version).is_some()
                    && fingerprint(&b.digest)
                    && seen.insert(&b.digest)
            })
    }

    fn consistent(&self, inventory: &Inventory) -> bool {
        inventory.packages.iter().all(|p| {
            let current = &p.package;
            let previous = p.rollback_version.as_ref().zip(p.rollback_digest.as_ref());
            p.blocked == self.blocks(&current.id, &current.version, &current.digest)
                && p.rollback_blocked
                    == previous
                        .is_some_and(|(version, digest)| self.blocks(&current.id, version, digest))
        })
    }
}

// Read the journal and package list at one revision. Keep active blocks so
// the comparison also catches a forbidden version that is not installed yet.

fn project_incidents(policy: &Value, verify: VerifyBulletin) -> Option<Incidents> {
    let checked_at = policy["checkedAt"].as_u64()?;
    let document = &policy["document"];
    if policy.as_object()?.len() != 4
        || !verify(
            &document.to_string(),
            policy["operator"].as_str()?,
            policy["reviewer"].as_str()?,
            checked_at,
        )
    {
        return None;
    }
    let mut active = BTreeMap::new();
    for event in document["bulletin"]["events"].as_array()? {
        let digest = event["digest"].as_str()?;
        match event["action"].as_str()? {
            "block" => {
                active.insert(
                    digest,
                    Block {
                        id: event["id"].as_str()?.to_owned(),
                        version: event["version"].as_str()?.to_owned(),
                        digest: digest.to_owned(),
                    },
                );
            }
            "clear" => {
                active.remove(digest)?;
            }
            _ => return None,
        }
    }
    Some(Incidents {
        checked_at,
        blocks: active.into_values().collect(),
    })
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Inventory {
    api_version: u8,
    revision: u64,
    packages: Vec<Installed>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Installed {
    #[serde(flatten)]
    package: ExtensionPackageRef,
    compatible: bool,
    enabled: bool,
    withdrawn: bool,
    blocked: bool,
    rollback_blocked: bool,
    // Older inventories did not report publisher notices for the backup.
    // Only positive evidence is transmitted, independently of safety blocks.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    rollback_withdrawn: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    rollback_digest: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    rollback_version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    publisher_key: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    publisher_sequence: Option<u32>,
}

fn parts(version: &str) -> Option<[u32; 3]> {
    let mut fields = version.split('.');
    let mut out = [0; 3];
    for n in &mut out {
        let field = fields.next()?;
        *n = field.parse().ok()?;
        if n.to_string() != field {
            return None;
        }
    }
    fields.next().is_none().then_some(out)
}

impl Installed {
    fn valid(&self, valid_publisher_key: VerifyKey) -> bool {
        if !self.package.valid()
            || (self.enabled && !self.compatible)
            || self
                .publisher_sequence
                .is_some_and(|n| n == 0 || self.publisher_key.is_none())
            || self.publisher_key.as_deref().is_some_and(|key| {
                self.package.id.starts_with("studio.")
                    || self.package.id.starts_with("zerus.")
                    || !valid_publisher_key(key)
            })
        {
            return false;
        }
        match (&self.rollback_digest, &self.rollback_version) {
            (None, None) => !self.rollback_blocked && !self.rollback_withdrawn,
            (Some(d), Some(v)) => {
                fingerprint(d)
                    && d != &self.package.digest
                    && parts(v).is_some_and(|old| Some(old) < parts(&self.package.version))
            }
            _ => false,
        }
    }
}

impl Inventory {
    fn consistent(&self, incidents: Option<&Incidents>) -> bool {
        match incidents {
            Some(policy) => policy.consistent(self),
            None => self
                .packages
                .iter()
                .all(|p| !p.blocked && !p.rollback_blocked),
        }
    }

    fn valid(&self, valid_publisher_key: VerifyKey) -> bool {
        let mut ids = BTreeSet::new();
        self.api_version == 1
            && self.revision < (1u64 << 53)
            && self.packages.len() <= MAX_PACKAGES
            && self.revision >= self.packages.len() as u64
            && self
                .packages
                .iter()
                .all(|row| row.valid(valid_publisher_key) && ids.insert(&row.package.id))
    }
}

// Validation uses the recorded admission time. An expired journal still
// governs both copies until the operator admits an authorized successor.
fn incident_inventory(
    mut reply: Value,
    valid_publisher_key: VerifyKey,
    verify: VerifyBulletin,
) -> Option<(Inventory, Option<Incidents>)> {
    let data = reply.as_object_mut()?;
    data.remove("mode")?;
    let policy = data.remove("incidents")?;
    let incidents = if policy.is_null() {
        None
    } else {
        Some(project_incidents(&policy, verify)?)
    };
    let inventory: Inventory = serde_json::from_value(reply.clone()).ok()?;
    (inventory.valid(valid_publisher_key)
        && inventory.consistent(incidents.as_ref())
        && serde_json::to_value(&inventory).ok()? == reply)
        .then_some((inventory, incidents))
}

/// Check an incident status, review or apply receipt before matching it to a request.
pub fn valid_incident_reply(
    reply: &Value,
    valid_publisher_key: VerifyKey,
    verify: VerifyBulletin,
) -> bool {
    incident_inventory(reply.clone(), valid_publisher_key, verify).is_some()
}

// Older helpers may omit incident flags. Never default an absent decision
// to "unblocked". Round-trip comparison excludes positional arrays and null
// placeholders. Typed decoding runs first to reject duplicate input fields.
fn parse_snapshot(raw: &str, valid_publisher_key: VerifyKey) -> Option<Snapshot> {
    if raw.len() > 64 << 10 {
        return None;
    }
    let snapshot: Snapshot = serde_json::from_str(raw).ok()?;
    (snapshot.api_version == 1
        && snapshot.inventory.valid(valid_publisher_key)
        && snapshot.inventory.consistent(snapshot.incidents.as_ref())
        && snapshot
            .incidents
            .as_ref()
            .is_none_or(|policy| policy.valid(snapshot.captured_at))
        && serde_json::to_value(&snapshot).ok()? == serde_json::from_str::<Value>(raw).ok()?)
    .then_some(snapshot)
}

/// Capture one native incidentstatus response. Only active blocks and
/// public package metadata enter the snapshot. Supply valid_publisher_key
/// and incidents::verified_at from the extension contract.
pub fn snapshot(
    reply: Value,
    device: &str,
    now: u64,
    valid_publisher_key: VerifyKey,
    verify: VerifyBulletin,
) -> Result<Value, &'static str> {
    if !label(device) {
        return Err("usage");
    }
    if now == 0 {
        return Err("clock");
    }
    if reply["mode"] != "status" {
        return Err("fleet");
    }
    let (inventory, incidents) =
        incident_inventory(reply, valid_publisher_key, verify).ok_or("fleet")?;
    let result = json!({"apiVersion":1,"device":device,"capturedAt":now,
        "inventory":inventory,"incidents":incidents});
    parse_snapshot(&result.to_string(), valid_publisher_key).ok_or("unsupported")?;
    Ok(result)
}

struct Target {
    packages: Vec<ExtensionPackageRef>,
    pins: BTreeMap<String, String>,
}

fn compare_package(
    want: &ExtensionPackageRef,
    installed: Option<&Installed>,
    pin: Option<&String>,
) -> Value {
    let mut item = json!({"id":want.id,"desiredVersion":want.version,"desiredDigest":want.digest,
        "desiredPermissions":want.permissions});
    let Some(row) = installed else {
        item["status"] = json!("missing");
        return item;
    };
    let got = &row.package;
    let status = if row.blocked {
        "blocked"
    } else if row.withdrawn {
        "withdrawn"
    } else if pin.is_some() && pin != row.publisher_key.as_ref() {
        "publisherMismatch"
    } else if !row.compatible {
        "incompatible"
    } else if got.version != want.version {
        if parts(&got.version) < parts(&want.version) {
            "older"
        } else {
            "newer"
        }
    } else if got.permissions != want.permissions {
        "permissions"
    } else if got.digest != want.digest {
        "different"
    } else if !row.enabled {
        "disabled"
    } else {
        "match"
    };
    item["status"] = json!(status);
    item["installed"] = json!(row);
    item
}

impl Target {
    fn assess(
        &self,
        device: &Device<'_>,
        now: u64,
        max_age: u64,
        valid_publisher_key: VerifyKey,
    ) -> Value {
        let mut out = json!({"device":device.device,"group":device.group,"client":device.client,
            "state":"hold","reason":"unsupportedClient"});
        if device.client != "desktop" {
            return out;
        }
        let Some(raw) = &device.snapshot else {
            out["reason"] = json!("unavailable");
            return out;
        };
        let Some(snapshot) = parse_snapshot(raw.get(), valid_publisher_key) else {
            out["reason"] = json!("invalidOrUnsupportedSnapshot");
            return out;
        };
        if snapshot.device != device.device {
            out["reason"] = json!("wrongDevice");
            return out;
        }
        out["capturedAt"] = json!(snapshot.captured_at);
        if snapshot.captured_at == 0 || snapshot.captured_at > now {
            out["reason"] = json!("clock");
            return out;
        }
        if now - snapshot.captured_at > max_age {
            out["reason"] = json!("stale");
            return out;
        }
        out["incidentCheckedAt"] = json!(snapshot.incidents.as_ref().map(|p| p.checked_at));
        let inventory = snapshot.inventory;
        let mut actual: BTreeMap<_, _> = inventory
            .packages
            .iter()
            .map(|p| (&p.package.id, p))
            .collect();
        let rows: Vec<_> = self
            .packages
            .iter()
            .map(|want| {
                let mut row =
                    compare_package(want, actual.remove(&want.id), self.pins.get(&want.id));
                if snapshot
                    .incidents
                    .as_ref()
                    .is_some_and(|p| p.blocks(&want.id, &want.version, &want.digest))
                {
                    row["status"] = json!("targetBlocked");
                }
                row
            })
            .collect();
        let missing = rows.iter().filter(|row| row["status"] == "missing").count();
        let slots = MAX_PACKAGES - inventory.packages.len();
        let hold = if missing > slots {
            Some("capacity")
        } else if inventory
            .packages
            .iter()
            .any(|p| p.blocked || p.rollback_blocked || p.withdrawn || p.rollback_withdrawn)
            || rows.iter().any(|row| row["status"] == "targetBlocked")
        {
            Some("incident")
        } else if inventory.packages.iter().any(|p| !p.compatible) {
            Some("incompatible")
        } else if rows.iter().any(|row| {
            !matches!(
                row["status"].as_str(),
                Some("match" | "disabled" | "missing" | "older")
            )
        }) {
            Some("conflict")
        } else {
            None
        };
        let state = if hold.is_some() {
            "hold"
        } else if rows.iter().all(|row| row["status"] == "match") {
            "match"
        } else {
            "review"
        };
        out["state"] = json!(state);
        out["reason"] = json!(hold);
        out["revision"] = json!(inventory.revision);
        out["freeSlots"] = json!(slots);
        out["packages"] = json!(rows);
        out["extra"] = json!(actual.values().collect::<Vec<_>>());
        out
    }
}

/// Compare at most one page against exact profile and roster bytes. A
/// pilot must fit one page. Pass the extension contract's valid_publisher_key.
pub fn report(
    profile: &str,
    text: &str,
    pilot: Option<&str>,
    page: usize,
    pin: Option<&str>,
    now: u64,
    valid_publisher_key: VerifyKey,
) -> Result<Value, &'static str> {
    let mut result = report_with_groups(profile, text, pilot, page, pin, now, valid_publisher_key)?;
    result.as_object_mut().ok_or("fleet")?.remove("groups");
    Ok(result)
}

/// Desktop variant including the size of every group in the validated
/// roster, even when the visible rows belong to one page or pilot.
pub fn report_with_groups(
    profile: &str,
    text: &str,
    pilot: Option<&str>,
    page: usize,
    pin: Option<&str>,
    now: u64,
    valid_publisher_key: VerifyKey,
) -> Result<Value, &'static str> {
    if profile.len() > MAX_PROFILE_BYTES || text.len() > MAX_FLEET_BYTES {
        return Err("input");
    }
    if now == 0 {
        return Err("clock");
    }
    if page == 0
        || (page > 1 && pin.is_none())
        || pin.is_some_and(|p| !fingerprint(p))
        || pilot.is_some_and(|g| !label(g) || page != 1 || pin.is_some())
    {
        return Err("usage");
    }
    let profile_sha = sha(profile);
    let fleet_sha = sha(text);
    let digest = sha(&format!(
        "zerus-extension-fleet/1\n{profile_sha}\n{fleet_sha}\n"
    ));
    if pin.is_some_and(|input| input != digest) {
        return Err("digest_mismatch");
    }
    let packages = ExtensionPackageRef::from_profile(profile).ok_or("profile")?;
    let fleet: Fleet<'_> = serde_json::from_str(text).map_err(|_| "fleet")?;
    if !text.trim_start().starts_with('{')
        || fleet.schema != 1
        || !(1..=MAX_DEVICES).contains(&fleet.devices.len())
        || !(1..=86400).contains(&fleet.max_age_seconds)
        || fleet.publishers.len() > packages.len()
    {
        return Err("fleet");
    }
    let mut pins = BTreeMap::new();
    for raw in fleet.publishers {
        let p: Pin = serde_json::from_str(raw.get()).map_err(|_| "fleet")?;
        if !packages.iter().any(|r| r.id == p.id)
            || !valid_publisher_key(&p.key)
            || pins.insert(p.id, p.key).is_some()
        {
            return Err("fleet");
        }
    }
    let target = Target { packages, pins };
    let mut groups = BTreeMap::new();
    let mut ids = BTreeSet::new();
    let mut devices = Vec::new();
    for raw in fleet.devices {
        let device: Device<'_> = serde_json::from_str(raw.get()).map_err(|_| "fleet")?;
        if !label(&device.device)
            || !label(&device.group)
            || !label(&device.client)
            || !ids.insert(device.device.clone())
        {
            return Err("fleet");
        }
        *groups.entry(device.group.clone()).or_insert(0usize) += 1;
        if pilot.is_none_or(|group| device.group == group) {
            devices.push(device);
        }
    }
    if pilot.is_some() && !(1..=PAGE).contains(&devices.len()) {
        return Err("group");
    }
    let start = page
        .checked_sub(1)
        .and_then(|n| n.checked_mul(PAGE))
        .filter(|&n| n < devices.len())
        .ok_or("usage")?;
    let rows: Vec<_> = devices
        .iter()
        .skip(start)
        .take(PAGE)
        .map(|d| target.assess(d, now, fleet.max_age_seconds, valid_publisher_key))
        .collect();
    let count = |state: &str| rows.iter().filter(|r| r["state"] == state).count();
    let next = (start + rows.len() < devices.len()).then_some(page + 1);
    let pending = |status: &str| {
        rows.iter()
            .filter(|device| device["state"] == "review")
            .filter_map(|device| device["packages"].as_array())
            .flatten()
            .filter(|row| row["status"] == status)
            .count()
    };
    Ok(json!({
        "apiVersion":1, "readOnly":true, "scope":"packageReferences", "pilot":pilot,
        "evaluatedAt":now, "profileSha256":profile_sha, "fleetSha256":fleet_sha, "sha256":digest,
        "maxAgeSeconds":fleet.max_age_seconds, "publisherPins":target.pins,
        "groups":groups, "selected":devices.len(), "page":page, "nextPage":next,
        "pageCounts":{"match":count("match"),"review":count("review"),"hold":count("hold")},
        "pageReview":{"missing":pending("missing"),"older":pending("older"),"disabled":pending("disabled")},
        "devices":rows
    }))
}
