//! Only the explicit administrative CLI can admit a journal. The package
//! writer, rollback copy and signed notices all share its revision.
use super::{storage::checksum, Error, Result, Snapshot, MAX_REVISION};
use serde::{Deserialize, Serialize};
use zerus_extension_contract::incidents::SignedBulletin;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct Policy {
    pub operator: String,
    pub reviewer: String,
    pub checked_at: u64,
    pub document: SignedBulletin,
}

fn now() -> Result<u64> {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|t| t.as_secs())
        .map_err(|_| Error::Expired)
}

impl Policy {
    pub fn parse(text: &str, digest: &str, operator: String, reviewer: String) -> Result<Self> {
        if checksum(text.as_bytes()) != digest {
            return Err(Error::Stale);
        }
        let document =
            SignedBulletin::parse(text, &operator, &reviewer).map_err(|_| Error::Publisher)?;
        Ok(Self {
            operator,
            reviewer,
            document,
            checked_at: now()?,
        })
    }

    pub fn validate(&self) -> Result<()> {
        self.document
            .verify(&self.operator, &self.reviewer)
            .map_err(|_| Error::Storage)?;
        if !self.document.bulletin.is_current(self.checked_at) {
            return Err(Error::Storage);
        }
        Ok(())
    }

    pub fn check_time(&self) -> Result<()> {
        if !self.document.bulletin.is_current(now()?) {
            return Err(Error::Expired);
        }
        Ok(())
    }
}

impl Snapshot {
    pub(super) fn blocked(&self, manifest: &super::Manifest, digest: &str) -> bool {
        self.incidents
            .as_ref()
            .is_some_and(|p| p.document.bulletin.blocks(manifest, digest))
    }

    pub(super) fn admit(&mut self, revision: u64, mut next: Policy) -> Result<()> {
        if revision != self.revision || revision >= MAX_REVISION {
            return Err(Error::Stale);
        }
        if let Some(old) = &self.incidents {
            if old.operator != next.operator || old.reviewer != next.reviewer {
                return Err(Error::Publisher);
            }
            if !next.document.bulletin.extends(&old.document.bulletin) {
                return Err(Error::Sequence);
            }
        }
        next.checked_at = now()?;
        if !next.document.bulletin.is_current(next.checked_at) {
            return Err(Error::Expired);
        }
        self.incidents = Some(next);
        self.revision += 1;
        Ok(())
    }
}
