//! Signed roots bind a complete set of pages to one index edition. Consumers
//! separately check the requested pages and each publisher's signed targets.
use super::{
    catalog::entries, label, signed, CatalogCheckpoint, CatalogEdition, Error, Result,
    MAX_CATALOG_BYTES, MAX_EDITION_TIME,
};
use serde::{Deserialize, Serialize};
use serde_json::value::RawValue;
use std::collections::BTreeSet;

mod page;

pub const MAX_INDEX_BYTES: usize = MAX_CATALOG_BYTES;
pub const MAX_INDEX_PUBLISHERS: usize = 64;
pub const MAX_INDEX_ITEMS: usize = 8192;
pub const INDEX_PAGE_SIZE: usize = 16;
pub const MAX_INDEX_PAGE_BYTES: usize = 64 << 10;
const MAX_PAGES: usize = MAX_INDEX_ITEMS.div_ceil(INDEX_PAGE_SIZE);
const DOMAIN: &[u8] = b"zerus-extension-index/v1\n";
const KIND: &str = "zerus-signed-extension-index";

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Root<'a> {
    schema: u32,
    kind: String,
    sequence: u32,
    issued_at: u64,
    expires_at: u64,
    previous: String,
    #[serde(borrow, deserialize_with = "entries::<_, MAX_INDEX_PUBLISHERS>")]
    publishers: Vec<&'a RawValue>,
    #[serde(borrow)]
    offers: &'a RawValue,
    #[serde(borrow)]
    withdrawals: &'a RawValue,
    #[serde(borrow)]
    history: &'a RawValue,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Publisher {
    namespace: String,
    key: String,
    sequence: u32,
    sha256: String,
    expires_at: u64,
    status: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Section<'a> {
    count: u32,
    #[serde(borrow, deserialize_with = "entries::<_, MAX_PAGES>")]
    pages: Vec<&'a RawValue>,
}

#[derive(Clone, Debug)]
struct Collection {
    count: usize,
    pages: Vec<String>,
}

fn is_digest(text: &str) -> bool {
    text.len() == 64
        && text
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn collection(raw: &RawValue) -> Result<Collection> {
    // Decode every nested record as an object, rejecting the positional
    // arrays that serde ordinarily accepts for structs.
    let collection: Section<'_> = signed::envelope(raw.get())?;
    let count = collection.count as usize;
    if count > MAX_INDEX_ITEMS || collection.pages.len() > MAX_PAGES {
        return Err(Error::Limit);
    }
    if collection.pages.len() != count.div_ceil(INDEX_PAGE_SIZE) {
        return Err(Error::Invalid);
    }
    let pages: Vec<String> = collection
        .pages
        .iter()
        .map(|page| serde_json::from_str(page.get()).map_err(|_| Error::Invalid))
        .collect::<Result<_>>()?;
    let mut seen = BTreeSet::new();
    if pages
        .iter()
        .any(|hash| !is_digest(hash) || !seen.insert(hash))
    {
        return Err(Error::Invalid);
    }
    Ok(Collection { count, pages })
}

fn publishers(rows: &[&RawValue], expires_at: u64) -> Result<Vec<Publisher>> {
    if rows.len() > MAX_INDEX_PUBLISHERS {
        return Err(Error::Limit);
    }
    if rows.is_empty() {
        return Err(Error::Invalid);
    }
    let mut publishers: Vec<Publisher> = Vec::with_capacity(rows.len());
    for row in rows {
        let item: Publisher = signed::envelope(row.get())?;
        if !label(&item.namespace)
            || matches!(item.namespace.as_str(), "review" | "studio" | "zerus")
            || publishers
                .last()
                .is_some_and(|previous| previous.namespace >= item.namespace)
            || item.sequence == 0
            || !is_digest(&item.sha256)
            || !(1..=MAX_EDITION_TIME).contains(&item.expires_at)
            || !matches!(item.status.as_str(), "active" | "frozen" | "retired")
            || (item.status == "active" && item.expires_at < expires_at)
        {
            return Err(Error::Invalid);
        }
        signed::publisher_key(&item.key)?;
        publishers.push(item);
    }
    Ok(publishers)
}

// The payload includes the independently configured key. Field order, domain
// prefix and the verbatim bytes of the inner object are part of the protocol.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Payload<'a> {
    public_key: &'a str,
    index: &'a RawValue,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Envelope<'a> {
    schema: u32,
    kind: &'a str,
    #[serde(borrow)]
    index: &'a RawValue,
    signature: &'a str,
}

/// An immutable, structurally checked index. Use [`verify_index`] for admission.
#[derive(Clone, Debug)]
pub struct ExtensionIndex {
    index: Box<RawValue>,
    edition: CatalogEdition,
    previous: String,
    publishers: Vec<Publisher>,
    offers: Collection,
    withdrawals: Collection,
    history: Collection,
}

impl ExtensionIndex {
    /// Keep the exact root object, excluding only surrounding JSON whitespace.
    pub fn parse(text: &str) -> Result<Self> {
        let raw: &RawValue = signed::envelope(text)?;
        let root: Root<'_> = signed::envelope(raw.get())?;
        if root.schema != 1 {
            return Err(Error::Incompatible);
        }
        let edition = CatalogEdition {
            sequence: root.sequence,
            issued_at: root.issued_at,
            expires_at: root.expires_at,
            next_key: None,
        };
        if root.kind != "zerus-extension-index"
            || root.sequence == 0
            || !edition.is_current(root.issued_at)
            || !is_digest(&root.previous)
            || (root.sequence == 1) != root.previous.bytes().all(|b| b == b'0')
        {
            return Err(Error::Invalid);
        }
        Ok(Self {
            index: raw.to_owned(),
            edition,
            previous: root.previous,
            publishers: publishers(&root.publishers, root.expires_at)?,
            offers: collection(root.offers)?,
            withdrawals: collection(root.withdrawals)?,
            history: collection(root.history)?,
        })
    }

    pub fn json(&self) -> &str {
        self.index.get()
    }

    pub fn sequence(&self) -> u32 {
        self.edition.sequence
    }

    pub fn issued_at(&self) -> u64 {
        self.edition.issued_at
    }

    pub fn expires_at(&self) -> u64 {
        self.edition.expires_at
    }

    pub fn previous(&self) -> &str {
        &self.previous
    }

    pub fn is_current(&self, now: u64) -> bool {
        self.edition.is_current(now)
    }

    fn payload(&self, public_key: &str) -> Result<Vec<u8>> {
        // Every publisher, including inactive ones, needs a key independent
        // of the index signer. Enforce this for both signing and verification.
        if self
            .publishers
            .iter()
            .any(|publisher| publisher.key == public_key)
        {
            return Err(Error::Invalid);
        }
        let mut bytes = DOMAIN.to_vec();
        serde_json::to_writer(
            &mut bytes,
            &Payload {
                public_key,
                index: &self.index,
            },
        )
        .map_err(|_| Error::Invalid)?;
        Ok(bytes)
    }

    /// The exact payload for an external index signer.
    pub fn signing_bytes(&self, key: &str) -> Result<Vec<u8>> {
        signed::publisher_key(key)?;
        // Check the final file size before invoking a signer. The CLI writes
        // one LF after the envelope and Ed25519 signatures take 128 hex bytes.
        if self.encode(&"0".repeat(128))?.len() >= MAX_INDEX_BYTES {
            return Err(Error::Limit);
        }
        self.payload(key)
    }

    fn verify(&self, key: &str, signature: &str) -> Result<()> {
        signed::verify(&signed::publisher_key(key)?, &self.payload(key)?, signature)
    }

    fn encode(&self, signature: &str) -> Result<Vec<u8>> {
        signed::encode(&Envelope {
            schema: 1,
            kind: KIND,
            index: &self.index,
            signature,
        })
    }

    /// Emit a verified envelope without a line ending. Check time separately.
    pub fn seal(&self, key: &str, signature: &str) -> Result<Vec<u8>> {
        self.verify(key, signature)?;
        self.encode(signature)
    }
}

fn authenticate(text: &str, key: &str) -> Result<ExtensionIndex> {
    let envelope: Envelope<'_> = signed::envelope(text)?;
    if envelope.schema != 1 {
        return Err(Error::Incompatible);
    }
    if envelope.kind != KIND {
        return Err(Error::Invalid);
    }
    let index = ExtensionIndex::parse(envelope.index.get())?;
    index.verify(key, envelope.signature)?;
    Ok(index)
}

/// Recover a previously accepted snapshot for offline history checks only.
/// The exact file, key and sequence must still match. This deliberately
/// omits the clock check and grants no authority to advance a checkpoint.
pub fn verify_index_history(
    text: &str,
    key: &str,
    pin: CatalogCheckpoint,
) -> Result<ExtensionIndex> {
    if pin.sequence == 0
        || text.len() > MAX_INDEX_BYTES
        || super::digest(text.as_bytes()) != hex::encode(pin.sha256)
    {
        return Err(Error::Invalid);
    }
    let index = authenticate(text, key)?;
    if index.sequence() != pin.sequence {
        return Err(Error::Invalid);
    }
    Ok(index)
}

/// Authenticate an index under a separately trusted key. First enrollment
/// accepts sequence one. Subsequent reads accept only the same file or the
/// next edition linked to the exact previous file (including its line ending).
/// Store checkpoints per source and key after verifying the required pages.
pub fn verify_index(
    text: &str,
    key: &str,
    now: u64,
    previous: Option<CatalogCheckpoint>,
) -> Result<ExtensionIndex> {
    let index = authenticate(text, key)?;
    if !index.is_current(now) {
        return Err(Error::Invalid);
    }
    let linked = match previous {
        None => index.sequence() == 1,
        Some(last) if last.sequence == 0 => false,
        Some(last) if index.sequence() == last.sequence => {
            super::digest(text.as_bytes()) == hex::encode(last.sha256)
        }
        Some(last) => {
            last.sequence.checked_add(1) == Some(index.sequence())
                && index.previous() == hex::encode(last.sha256)
        }
    };
    if !linked {
        return Err(Error::Invalid);
    }
    Ok(index)
}

#[cfg(test)]
mod tests;
