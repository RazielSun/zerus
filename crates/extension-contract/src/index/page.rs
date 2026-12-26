use super::{
    entries, is_digest, signed, Error, ExtensionIndex, Result, INDEX_PAGE_SIZE,
    MAX_INDEX_PAGE_BYTES,
};
use crate::{label, version_parts, Withdrawal, MAX_ID_BYTES};
use serde::Deserialize;
use serde_json::value::RawValue;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Page<'a> {
    schema: u32,
    kind: String,
    #[serde(borrow, deserialize_with = "entries::<_, INDEX_PAGE_SIZE>")]
    items: Vec<&'a RawValue>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Offer {
    id: String,
    version: String,
    digest: String,
    name: String,
    description: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct History {
    id: String,
    version: String,
    digest: String,
    sequence: u32,
}

// Exclude separators other than space, Unicode format controls (Cf), private
// use and noncharacters. Combining marks are valid in multilingual labels.
fn hidden(c: char) -> bool {
    let n = c as u32;
    c.is_control()
        || (c != ' ' && c.is_whitespace())
        || n & 0xffff >= 0xfffe
        || matches!(n, 0xad | 0x600..=0x605 | 0x61c | 0x6dd | 0x70f | 0x890..=0x891
            | 0x8e2 | 0x180e | 0x200b..=0x200f | 0x202a..=0x202e | 0x2060..=0x206f
            | 0xe000..=0xf8ff | 0xfdd0..=0xfdef | 0xfeff | 0xfff9..=0xfffb
            | 0x110bd | 0x110cd | 0x13430..=0x1343f | 0x1bca0..=0x1bca3
            | 0x1d173..=0x1d17a | 0xe0001 | 0xe0020..=0xe007f | 0xf0000..)
}

// Keep display fields single-line and free of markup, as in catalog/listing.py.
fn plain(text: &str, max: usize) -> bool {
    if text.is_empty()
        || text.chars().count() > max
        || text.trim() != text
        || text.starts_with('#')
        || text.contains(['<', '>', '[', ']', '`', '*', '\\'])
        || ["__", "~~", "://"].iter().any(|s| text.contains(s))
    {
        return false;
    }
    !text.chars().any(hidden)
        && !text.split('&').skip(1).any(|s| {
            s.split_once(';').is_some_and(|(entity, _)| {
                !entity.is_empty()
                    && entity
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'#')
            })
        })
}

impl ExtensionIndex {
    fn page(&self, section: &str, page: u32) -> Result<(&str, usize)> {
        let collection = match section {
            "offers" => &self.offers,
            "withdrawals" => &self.withdrawals,
            "history" => &self.history,
            _ => return Err(Error::Invalid),
        };
        let offset = page.checked_sub(1).ok_or(Error::Invalid)? as usize;
        let hash = collection.pages.get(offset).ok_or(Error::Invalid)?;
        Ok((
            hash,
            (collection.count - offset * INDEX_PAGE_SIZE).min(INDEX_PAGE_SIZE),
        ))
    }

    /// The expected digest of a complete page file. Page numbers start at one.
    pub fn page_sha256(&self, section: &str, page: u32) -> Result<&str> {
        self.page(section, page).map(|(hash, _)| hash)
    }

    /// Validate one page against this root, including the exact file bytes.
    /// Listings can outlive an active publisher. Check publisher status and
    /// signed catalogs independently before treating an offer as installable.
    pub fn verify_page(&self, section: &str, page: u32, bytes: &[u8]) -> Result<()> {
        let (hash, count) = self.page(section, page)?;
        if bytes.len() > MAX_INDEX_PAGE_BYTES {
            return Err(Error::Limit);
        }
        if crate::digest(bytes) != hash {
            return Err(Error::Invalid);
        }
        let data: Page<'_> =
            signed::envelope(std::str::from_utf8(bytes).map_err(|_| Error::Invalid)?)?;
        if data.schema != 1 || data.kind != section || data.items.len() != count {
            return Err(Error::Invalid);
        }
        for item in data.items {
            let (id, version, digest, sequence) = match section {
                "offers" => {
                    let row: Offer = signed::envelope(item.get())?;
                    if !plain(&row.name, 64) || !plain(&row.description, 320) {
                        return Err(Error::Invalid);
                    }
                    (row.id, row.version, row.digest, None)
                }
                "withdrawals" => {
                    let row: Withdrawal = signed::envelope(item.get())?;
                    (row.id, row.version, row.digest, None)
                }
                "history" => {
                    let row: History = signed::envelope(item.get())?;
                    (row.id, row.version, row.digest, Some(row.sequence))
                }
                _ => return Err(Error::Invalid),
            };
            let (namespace, package) = id.split_once('.').ok_or(Error::Invalid)?;
            let publisher = self
                .publishers
                .binary_search_by(|row| row.namespace.as_str().cmp(namespace))
                .map_err(|_| Error::Invalid)?;
            if id.len() > MAX_ID_BYTES
                || !package.split('.').all(label)
                || !is_digest(&digest)
                || sequence.is_some_and(|n| n == 0 || n > self.publishers[publisher].sequence)
            {
                return Err(Error::Invalid);
            }
            version_parts(&version)?;
        }
        Ok(())
    }
}
