//! A separate, operator-managed safety journal. A package, catalog or
//! publisher never supplies trust roots. Expiry gates admission only.
use super::{
    label, signed, version_parts, Error, Result, MAX_EDITION_SPAN, MAX_EDITION_TIME, MAX_ID_BYTES,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const MAX_INCIDENT_BYTES: usize = 48 << 10;
const DOMAIN: &[u8] = b"zerus-extension-incidents/v1\n";

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Decision {
    pub case: u32,
    pub at: u64,
    pub id: String,
    pub version: String,
    pub digest: String,
    pub action: String,
    pub reason: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Bulletin {
    schema: u32,
    pub issued_at: u64,
    pub expires_at: u64,
    pub events: Vec<Decision>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct SignedBulletin {
    pub bulletin: Bulletin,
    pub operator_signature: String,
    pub reviewer_signature: String,
}

fn object<T: serde::de::DeserializeOwned + Serialize>(text: &str) -> Result<T> {
    if text.len() > MAX_INCIDENT_BYTES {
        return Err(Error::Limit);
    }
    let item: T = signed::envelope(text)?;
    // Serde also accepts positional arrays for nested structs.
    if serde_json::from_str::<serde_json::Value>(text).map_err(|_| Error::Invalid)?
        != serde_json::to_value(&item).map_err(|_| Error::Invalid)?
    {
        return Err(Error::Invalid);
    }
    Ok(item)
}

impl Bulletin {
    pub fn parse(text: &str) -> Result<Self> {
        let item: Self = object(text)?;
        item.validate()?;
        Ok(item)
    }

    fn validate(&self) -> Result<()> {
        if self.schema != 1
            || self.events.is_empty()
            || self.events.len() > 128
            || self.expires_at <= self.issued_at
            || self.expires_at > MAX_EDITION_TIME
            || self.expires_at - self.issued_at > MAX_EDITION_SPAN
        {
            return Err(Error::Invalid);
        }
        let mut last = 0;
        let mut active = BTreeMap::new();
        for row in &self.events {
            if row.case == 0
                || row.at == 0
                || row.at < last
                || row.at > self.issued_at
                || row.id.len() > MAX_ID_BYTES
                || !row.id.contains('.')
                || !row.id.split('.').all(label)
                || row.digest.len() != 64
                || !row
                    .digest
                    .bytes()
                    .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
            {
                return Err(Error::Invalid);
            }
            version_parts(&row.version)?;
            last = row.at;
            let scope = (&row.id, &row.version, row.case);
            match (row.action.as_str(), row.reason.as_str()) {
                ("block", "privacy" | "integrity" | "safety")
                    if active.insert(&row.digest, scope).is_none() =>
                {
                    ()
                }
                ("clear", "false-alarm" | "resolved")
                    if active.remove(&row.digest) == Some(scope) =>
                {
                    ()
                }
                _ => return Err(Error::Invalid),
            }
        }
        // A full journal must still allow every outstanding case to be cleared.
        if self.events.len() + active.len() > 128 {
            return Err(Error::Limit);
        }
        Ok(())
    }

    pub fn is_current(&self, now: u64) -> bool {
        self.issued_at <= now && now < self.expires_at
    }

    pub fn extends(&self, existing: &Self) -> bool {
        self.issued_at > existing.issued_at && self.events.starts_with(&existing.events)
    }

    pub fn blocks(&self, manifest: &super::Manifest, pin: &str) -> bool {
        self.events
            .iter()
            .rev()
            .find(|row| row.digest == pin)
            .is_some_and(|row| {
                row.action == "block"
                    && manifest.id() == row.id
                    && manifest.version() == version_parts(&row.version)
            })
    }

    pub fn signing_bytes(&self, operator: &str, reviewer: &str) -> Result<Vec<u8>> {
        self.validate()?;
        signed::publisher_key(operator)?;
        signed::publisher_key(reviewer)?;
        if operator == reviewer {
            return Err(Error::Invalid);
        }
        let bytes = signed::encode(&(operator, reviewer, self))?;
        Ok([DOMAIN, &bytes].concat())
    }
}

#[test]
fn reserve_a_correction_for_every_open_case() {
    let mut journal = Bulletin {
        schema: 1,
        issued_at: 5,
        expires_at: 10,
        events: (1..=64)
            .map(|case| Decision {
                case,
                at: 5,
                id: "ember.outcomes".into(),
                version: "1.0.0".into(),
                digest: format!("{case:064x}"),
                action: "block".into(),
                reason: "privacy".into(),
            })
            .collect(),
    };
    journal.validate().unwrap();
    journal.events.push(Decision {
        case: 65,
        digest: "a".repeat(64),
        ..journal.events[0].clone()
    });
    assert!(matches!(journal.validate(), Err(Error::Limit)));
    journal.events.pop();
    for mut row in journal.events.clone() {
        row.action = "clear".into();
        row.reason = "resolved".into();
        journal.events.push(row);
    }
    journal.validate().unwrap();
}

/// Validate a saved decision at admission time. An expired journal still
/// governs installed packages until an authorized successor replaces it.
pub fn verified_at(text: &str, operator: &str, reviewer: &str, checked_at: u64) -> bool {
    SignedBulletin::parse(text, operator, reviewer)
        .is_ok_and(|doc| doc.bulletin.is_current(checked_at))
}

impl SignedBulletin {
    pub fn parse(text: &str, operator: &str, reviewer: &str) -> Result<Self> {
        let item: Self = object(text)?;
        item.verify(operator, reviewer)?;
        Ok(item)
    }

    pub fn verify(&self, operator: &str, reviewer: &str) -> Result<()> {
        let data = self.bulletin.signing_bytes(operator, reviewer)?;
        signed::verify(
            &signed::publisher_key(operator)?,
            &data,
            &self.operator_signature,
        )?;
        signed::verify(
            &signed::publisher_key(reviewer)?,
            &data,
            &self.reviewer_signature,
        )?;
        if signed::encode(self)?.len() > MAX_INCIDENT_BYTES {
            return Err(Error::Limit);
        }
        Ok(())
    }
}
