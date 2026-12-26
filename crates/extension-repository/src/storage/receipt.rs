//! Optional display metadata. No trust operation reads this file. Only a
//! successful verification against the saved source can issue a receipt.
use super::{permissions, private_directory, read};
use crate::Saved;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::io::Write;
use std::path::{Path, PathBuf};
use zerus_extension_contract::CatalogEdition;

const FILE: &str = "last-check.json";
const LIMIT: usize = 512;

fn destination(dir: &Path) -> Option<PathBuf> {
    private_directory(dir).ok()?;
    let path = dir.join(FILE);
    match std::fs::symlink_metadata(&path) {
        Ok(m) if m.is_file() && m.len() <= LIMIT as u64 && permissions(&m).is_ok() => Some(path),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Some(path),
        _ => None,
    }
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Checked {
    pub verified_at: u64,
    pub issued_at: u64,
    pub expires_at: u64,
    pub digest: String,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Receipt {
    checked: Checked,
    checksum: String,
}

impl Checked {
    // Include the complete revision, including the enrollment generation
    // and the metadata history, even when the edition number is unchanged.
    fn checksum(&self, saved: &Saved) -> Option<String> {
        let bytes = serde_json::to_vec(&(saved, self)).ok()?;
        Some(hex::encode(Sha256::digest(bytes)))
    }

    pub(crate) fn read(dir: &Path, saved: &Saved, digest: [u8; 32]) -> Option<Self> {
        let data = read(&dir.join(FILE), LIMIT).ok()?;
        let Receipt { checked, checksum } = serde_json::from_slice(&data).ok()?;
        let edition = CatalogEdition {
            sequence: saved.last_accepted,
            issued_at: checked.issued_at,
            expires_at: checked.expires_at,
            next_key: None,
        };
        (checked.digest == hex::encode(digest)
            && checked.checksum(saved)? == checksum
            && edition.is_current(checked.verified_at))
        .then_some(checked)
    }

    // The caller holds the saved writer. Failure must not turn a verified
    // refresh or completed enrollment into an ambiguous trust operation.
    pub(crate) fn record(self, dir: &Path, saved: &Saved) {
        let Some(checksum) = self.checksum(saved) else {
            return;
        };
        let Ok(bytes) = serde_json::to_vec(&Receipt {
            checked: self,
            checksum,
        }) else {
            return;
        };
        let Some(path) = destination(dir) else {
            return;
        };
        // Atomic visibility suffices. Avoid a second durability barrier
        // while holding the repository writer for a package operation.
        let Ok(mut temp) = tempfile::NamedTempFile::new_in(dir) else {
            return;
        };
        if bytes.len() <= LIMIT && temp.write_all(&bytes).is_ok() {
            let _ = temp.persist(path);
        }
    }

    pub(crate) fn discard(dir: &Path) {
        if let Some(path) = destination(dir) {
            let _ = std::fs::remove_file(path);
        }
    }
}
