//! Amortize the extra map I/O over one bounded foreground scan. The shared
//! file is disposable. Concurrent queries may replace each other's maps.
use super::{decode, save, Digest, Directory, Read, Sha256, MAP_BYTES};
use std::collections::BTreeMap;

const NAME: &str = "codex-scan-bundle-v1";
// 256 MiB / 8 KiB spans, plus a digest, length and checksum for each
// of the 500 possible histories. Charge the limits even for corrupt input.
const MAX_BYTES: usize = 576 << 10;
const MAX_MAPS: usize = super::super::MAX_SESSIONS;
type Id = [u8; 32];

#[derive(Default)]
pub(super) struct Bundle {
    saved: BTreeMap<Id, Vec<u8>>,
    next: Vec<u8>,
    changed: bool,
}

impl Bundle {
    pub fn open(dir: &Directory) -> Self {
        let mut raw = Vec::new();
        if let Ok(Some(file)) = dir.read_private_optional(NAME) {
            if file
                .take(MAX_BYTES as u64 + 1)
                .read_to_end(&mut raw)
                .is_ok()
            {
                return Self::parse(&raw).unwrap_or_default();
            }
        }
        Self::default()
    }

    fn parse(mut raw: &[u8]) -> Option<Self> {
        if raw.len() > MAX_BYTES {
            return None;
        }
        let mut bundle = Self::default();
        while !raw.is_empty() {
            if bundle.saved.len() >= MAX_MAPS {
                return None;
            }
            let (id, rest) = raw.split_first_chunk::<32>()?;
            let (length, rest) = rest.split_first_chunk::<2>()?;
            let length = usize::from(u16::from_le_bytes(*length));
            if !(48..=MAP_BYTES).contains(&length) || !length.is_multiple_of(16) {
                return None;
            }
            let (map, rest) = rest.split_at_checked(length)?;
            if bundle.saved.insert(*id, map.to_vec()).is_some() {
                return None;
            }
            raw = rest;
        }
        Some(bundle)
    }

    pub fn lookup(&mut self, key: &Sha256, size: u64) -> Option<Vec<(u64, u64)>> {
        let id: Id = key.clone().finalize().into();
        let raw = self.saved.get(&id)?;
        // The lookup digest alone never authorizes a skip. Verify the map
        // against the independently derived binding and open file version.
        let ranges = decode(raw, key, size)?;
        Self::append(&mut self.next, id, raw);
        Some(ranges)
    }

    fn append(next: &mut Vec<u8>, id: Id, raw: &[u8]) {
        if next.len() + 34 + raw.len() <= MAX_BYTES {
            next.extend_from_slice(&id);
            next.extend_from_slice(&(raw.len() as u16).to_le_bytes());
            next.extend_from_slice(raw);
        }
    }

    pub fn add(&mut self, id: Id, raw: &[u8]) {
        Self::append(&mut self.next, id, raw);
        self.changed = true;
    }

    pub fn publish(self, dir: &Directory) {
        // Retain only the maps used or built by this scan. A read-only hit
        // or a scan without any qualifying gaps never writes the file.
        if self.changed {
            let _ = save(dir, NAME, &self.next);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn malformed_frames_and_excess_entries_are_misses() {
        let mut one = Vec::new();
        Bundle::append(&mut one, [1; 32], &[0; 48]);
        assert!(Bundle::parse(&one).is_some());
        for end in 1..one.len() {
            assert!(Bundle::parse(&one[..end]).is_none());
        }
        assert!(Bundle::parse(&one.repeat(2)).is_none());
        let mut many = Vec::new();
        for n in 0..MAX_MAPS {
            Bundle::append(&mut many, Sha256::digest(n.to_le_bytes()).into(), &[0; 48]);
        }
        assert!(Bundle::parse(&many).is_some());
        many.extend_from_slice(&one);
        assert!(Bundle::parse(&many).is_none());
        assert!(Bundle::parse(&vec![0; MAX_BYTES + 1]).is_none());
    }

    #[test]
    fn a_valid_map_under_another_digest_cannot_suppress_a_row() {
        let key = Sha256::new().chain_update(b"original");
        let other = Sha256::new().chain_update(b"replacement");
        let mut raw = [0u64.to_le_bytes(), 8192u64.to_le_bytes()].concat();
        let checksum = key.clone().chain_update(&raw).finalize();
        raw.extend_from_slice(&checksum);
        let mut bundle = Bundle::default();
        bundle.add(other.clone().finalize().into(), &raw);
        let mut saved = Bundle::parse(&bundle.next).unwrap();
        assert!(saved.lookup(&other, 8192).is_none());
        assert!(saved.lookup(&key, 8192).is_none());
        assert!(saved.next.is_empty());
    }
}
