//! Passive, bounded adapter facts for one computer. Never pass account IDs,
//! paths, identity fields or provider diagnostics to an adapter status card.
use super::{launchable, FleetEntry, MemberState, Profile};
use serde::Serialize;
use serde_json::Value;
use std::collections::BTreeMap;

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Inventory {
    pub reported: bool,
    pub stale: bool,
    pub providers: BTreeMap<String, Status>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Contract {
    major: u16,
    minor: u16,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Status {
    #[serde(skip_serializing_if = "Option::is_none")]
    contracts: Option<BTreeMap<String, Contract>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    installed: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    enabled: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    sign_in: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    catalog: Option<(&'static str, f64)>,
    blocked: bool,
}

fn name(key: &str) -> bool {
    !key.is_empty()
        && key.len() <= 32
        && key
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

fn contracts(report: &Value) -> Option<BTreeMap<String, Status>> {
    if report["schema"].as_u64() != Some(1) {
        return None;
    }
    let entries = report["adapters"].as_object().filter(|v| v.len() <= 32)?;
    let mut result = BTreeMap::new();
    for (provider, slots) in entries {
        let id = provider.strip_prefix("provider.").filter(|s| name(s))?;
        let mut versions = BTreeMap::new();
        for (slot, v) in slots
            .as_object()
            .filter(|s| !s.is_empty() && s.len() <= 16)?
        {
            if !name(slot) {
                return None;
            }
            let major = u16::try_from(v["major"].as_u64()?).ok()?;
            let minor = u16::try_from(v["minor"].as_u64()?).ok()?;
            if major == 0 {
                return None;
            }
            versions.insert(slot.clone(), Contract { major, minor });
        }
        result.insert(
            id.to_owned(),
            Status {
                contracts: Some(versions),
                ..Status::default()
            },
        );
    }
    Some(result)
}

impl Inventory {
    pub(super) fn project(entry: &FleetEntry, data: &Value, failed: bool) -> Self {
        let registered = contracts(&data["provider_adapters"]);
        let mut result = Self {
            reported: registered.is_some(),
            stale: failed
                || (!entry.computer.is_local()
                    && !matches!(entry.status.as_str(), "live" | "polled")),
            providers: registered.unwrap_or_default(),
        };
        if let Some(setup) = data["agent_setup"].as_object().filter(|o| o.len() <= 32) {
            for (provider, details) in setup {
                if !name(provider) || matches!(provider.as_str(), "cursor" | "grok") {
                    // Cursor's setup combines two executables. Only the exact
                    // native profile can attest to one executable.
                    continue;
                }
                let row = result.providers.entry(provider.clone()).or_default();
                row.enabled = details["enabled"].as_bool();
                row.installed = details["installed"].as_bool();
            }
        }
        if !launchable(entry, "opencode") {
            result
                .providers
                .entry("opencode".into())
                .or_default()
                .blocked = true;
        }
        result
    }

    pub(super) fn observe(&mut self, p: &Profile, raw: &Value) {
        let key = match (p.provider.as_str(), p.id.as_str()) {
            ("cursor", "native-cursor") => "cursor",
            ("cursor", "native-grok") => "grok",
            ("cursor" | "grok", _) => return,
            ("agy", "native-agy") => "agy",
            ("opencode", "native-opencode") => "opencode",
            (name, _) if self.providers.contains_key(name) => name,
            _ => return,
        };
        let row = self.providers.entry(key.to_owned()).or_default();
        if row.installed.is_none() {
            row.installed = raw["installed"].as_bool();
        }
        let date = |field: &str| {
            raw[field]
                .as_f64()
                .filter(|&t| t > 0.0 && t < 253_402_300_800.0)
        };
        match (key, p.id.as_str()) {
            ("agy", "native-agy") => {
                row.blocked |= !p.agy_terminal;
                row.catalog = date("model_cache_modified").map(|t| ("machine_file", t));
            }
            ("opencode", "native-opencode") => {
                row.blocked |= raw["installed"] == false && row.installed == Some(true);
                row.catalog = date("catalog_at").and_then(|t| {
                    match raw["model_catalog_source"].as_str()? {
                        "cache" => Some(("cache", t)),
                        "opencode_service" => Some(("service", t)),
                        _ => None,
                    }
                });
                return;
            }
            _ => {}
        }
        let auth = if !p.online || p.usage.refresh_error || p.usage.offline {
            "unknown"
        } else {
            match p.state {
                MemberState::Ready if p.signed_in && p.usage.auth_status != "signed_out" => "ready",
                MemberState::Apikey => "key",
                MemberState::SignedOut => "out",
                MemberState::Expired => "expired",
                _ => "unknown",
            }
        };
        row.sign_in = Some(match row.sign_in {
            Some(previous) if previous != auth => "varies",
            _ => auth,
        });
    }
}
