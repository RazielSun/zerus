//! Offline comparison of package references on desktop profiles. A device
//! label never identifies an SSH target or authorizes a package operation.
use super::{
    delivery::{hex, issue, number, sha, string, Result},
    desktop, publish,
};
use serde::{
    de::{SeqAccess, Visitor},
    Deserialize, Deserializer, Serialize,
};
use serde_json::{json, value::RawValue, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::ffi::{OsStr, OsString};
use std::time::{SystemTime, UNIX_EPOCH};
use zerus_client_core::settings::ExtensionPackageRef;
use zerus_extension_contract::{incidents::SignedBulletin, valid_publisher_key};

const PAGE: usize = 16;
const MAX_DEVICES: usize = 256;
const MAX_PACKAGES: usize = 16;
const HELP: &str = include_str!("../agent_guide/extension-fleet.md");

fn usage() -> Value {
    issue(
        "usage",
        "See hgs extension fleet --help for the offline report format.",
    )
}

fn invalid() -> Value {
    issue(
        "fleet",
        "Check the fleet schema, device labels, publisher pins and limits.",
    )
}

fn label(s: &str) -> bool {
    (1..=40).contains(&s.len())
        && s.as_bytes()[0].is_ascii_lowercase()
        && !s.ends_with('-')
        && s.bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
}

fn read(path: &OsStr, limit: usize) -> Result<String> {
    publish::local(path, false)
        .ok()
        .and_then(|path| publish::read_bounded(&path, limit))
        .ok_or_else(|| issue("input", "Use a bounded, regular UTF-8 file without links."))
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
                    && hex(&b.digest, 64)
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
fn project_incidents(policy: &Value) -> Option<Incidents> {
    if policy.as_object()?.len() != 4 {
        return None;
    }
    let doc = SignedBulletin::parse(
        &policy["document"].to_string(),
        policy["operator"].as_str()?,
        policy["reviewer"].as_str()?,
    )
    .ok()?;
    let checked_at = policy["checkedAt"].as_u64()?;
    if !doc.bulletin.is_current(checked_at) {
        return None;
    }
    let mut active = BTreeMap::new();
    for event in doc.bulletin.events {
        if event.action == "block" {
            active.insert(
                event.digest.clone(),
                Block {
                    id: event.id,
                    version: event.version,
                    digest: event.digest,
                },
            );
        } else {
            active.remove(&event.digest);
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
    fn valid(&self) -> bool {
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
            (None, None) => !self.rollback_blocked,
            (Some(d), Some(v)) => {
                hex(d, 64)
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

    fn valid(&self) -> bool {
        let mut ids = BTreeSet::new();
        self.api_version == 1
            && self.revision < (1u64 << 53)
            && self.packages.len() <= MAX_PACKAGES
            && self.revision >= self.packages.len() as u64
            && self
                .packages
                .iter()
                .all(|row| row.valid() && ids.insert(&row.package.id))
    }
}

// Validation uses the recorded admission time. An expired journal still
// governs both copies until the operator admits an authorized successor.
fn incident_inventory(mut reply: Value) -> Option<(Inventory, Option<Incidents>)> {
    let data = reply.as_object_mut()?;
    data.remove("mode")?;
    let policy = data.remove("incidents")?;
    let incidents = if policy.is_null() {
        None
    } else {
        Some(project_incidents(&policy)?)
    };
    let inventory: Inventory = serde_json::from_value(reply.clone()).ok()?;
    (inventory.valid()
        && inventory.consistent(incidents.as_ref())
        && serde_json::to_value(&inventory).ok()? == reply)
        .then_some((inventory, incidents))
}

pub(super) fn valid_incident_reply(reply: &Value) -> bool {
    incident_inventory(reply.clone()).is_some()
}

// Older helpers may omit incident flags. Never default an absent decision
// to "unblocked". Round-trip comparison excludes positional arrays and null
// placeholders. Typed decoding runs first to reject duplicate input fields.
fn parse_snapshot(raw: &str) -> Option<Snapshot> {
    if raw.len() > 64 << 10 {
        return None;
    }
    let snapshot: Snapshot = serde_json::from_str(raw).ok()?;
    (snapshot.api_version == 1
        && snapshot.inventory.valid()
        && snapshot.inventory.consistent(snapshot.incidents.as_ref())
        && snapshot
            .incidents
            .as_ref()
            .is_none_or(|policy| policy.valid(snapshot.captured_at))
        && serde_json::to_value(&snapshot).ok()? == serde_json::from_str::<Value>(raw).ok()?)
    .then_some(snapshot)
}

fn snapshot(device: &str, now: u64) -> Result<Value> {
    if !label(device) {
        return Err(usage());
    }
    let reply = desktop::dispatch(json!({"action":"incidentstatus"}))?;
    let (inventory, incidents) = incident_inventory(reply).ok_or_else(invalid)?;
    let result = json!({"apiVersion":1,"device":device,"capturedAt":now,
        "inventory":inventory,"incidents":incidents});
    parse_snapshot(&result.to_string()).ok_or_else(|| {
        issue(
            "unsupported",
            "Use a desktop that reports current and rollback incident decisions.",
        )
    })?;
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
    fn assess(&self, device: &Device<'_>, now: u64, max_age: u64) -> Value {
        let mut out = json!({"device":device.device,"group":device.group,"client":device.client,
            "state":"hold","reason":"unsupportedClient"});
        if device.client != "desktop" {
            return out;
        }
        let Some(raw) = &device.snapshot else {
            out["reason"] = json!("unavailable");
            return out;
        };
        let Some(snapshot) = parse_snapshot(raw.get()) else {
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
            .any(|p| p.blocked || p.rollback_blocked || p.withdrawn)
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

fn report(
    profile: &str,
    text: &str,
    pilot: Option<&str>,
    page: usize,
    pin: Option<&str>,
    now: u64,
) -> Result<Value> {
    let profile_sha = sha(profile);
    let fleet_sha = sha(text);
    let digest = sha(&format!(
        "zerus-extension-fleet/1\n{profile_sha}\n{fleet_sha}\n"
    ));
    if pin.is_some_and(|input| input != digest) {
        return Err(issue(
            "digest_mismatch",
            "The inputs changed. Restart at page 1.",
        ));
    }
    let packages = ExtensionPackageRef::from_profile(profile).ok_or_else(|| {
        issue(
            "profile",
            "Use a single exported schema 2 profile with exact package references.",
        )
    })?;
    let fleet: Fleet<'_> = serde_json::from_str(text).map_err(|_| invalid())?;
    if !text.trim_start().starts_with('{')
        || fleet.schema != 1
        || !(1..=MAX_DEVICES).contains(&fleet.devices.len())
        || !(1..=86400).contains(&fleet.max_age_seconds)
        || fleet.publishers.len() > packages.len()
    {
        return Err(invalid());
    }
    let mut pins = BTreeMap::new();
    for raw in fleet.publishers {
        let p: Pin = serde_json::from_str(raw.get()).map_err(|_| invalid())?;
        if !packages.iter().any(|r| r.id == p.id)
            || !valid_publisher_key(&p.key)
            || pins.insert(p.id, p.key).is_some()
        {
            return Err(invalid());
        }
    }
    let target = Target { packages, pins };
    let mut ids = BTreeSet::new();
    let mut devices = Vec::new();
    for raw in fleet.devices {
        let device: Device<'_> = serde_json::from_str(raw.get()).map_err(|_| invalid())?;
        if !label(&device.device)
            || !label(&device.group)
            || !label(&device.client)
            || !ids.insert(device.device.clone())
        {
            return Err(invalid());
        }
        if pilot.is_none_or(|group| device.group == group) {
            devices.push(device);
        }
    }
    if pilot.is_some() && !(1..=PAGE).contains(&devices.len()) {
        return Err(issue(
            "group",
            "Select an existing pilot group with 1 to 16 clients.",
        ));
    }
    let start = page
        .checked_sub(1)
        .and_then(|n| n.checked_mul(PAGE))
        .filter(|&n| n < devices.len())
        .ok_or_else(usage)?;
    let rows: Vec<_> = devices
        .iter()
        .skip(start)
        .take(PAGE)
        .map(|d| target.assess(d, now, fleet.max_age_seconds))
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
        "selected":devices.len(), "page":page, "nextPage":next,
        "pageCounts":{"match":count("match"),"review":count("review"),"hold":count("hold")},
        "pageReview":{"missing":pending("missing"),"older":pending("older"),"disabled":pending("disabled")},
        "devices":rows
    }))
}

pub(super) fn run(args: &[OsString]) -> Result<String> {
    if args.iter().any(|a| a.len() > 4096) {
        return Err(usage());
    }
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| issue("clock", "Check the reporting computer clock."))?
        .as_secs();
    let (profile, fleet, pilot, page, pin) = match args {
        [cmd] if cmd == "--help" || cmd == "-h" => return Ok(HELP.trim_end().to_owned()),
        [cmd, id] if cmd == "snapshot" => return snapshot(string(id)?, now).map(|v| v.to_string()),
        [cmd, p, f] if cmd == "compare" => (p, f, None, 1, None),
        [cmd, p, f, flag, n, hash]
            if cmd == "compare" && flag == "--page" && hex(string(hash)?, 64) =>
        {
            (p, f, None, number(n)?, Some(string(hash)?))
        }
        [cmd, p, f, group] if cmd == "plan" && label(string(group)?) => {
            (p, f, Some(string(group)?), 1, None)
        }
        _ => return Err(usage()),
    };
    report(
        &read(profile, 16 << 10)?,
        &read(fleet, 4 << 20)?,
        pilot,
        page,
        pin,
        now,
    )
    .map(|v| v.to_string())
}
