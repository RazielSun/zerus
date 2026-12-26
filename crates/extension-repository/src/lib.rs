//! Fixed-source repository verification. No package installation authority.
mod local;
pub mod managed;
mod metadata;
pub use local::Details;
use serde::Serialize;
pub use storage::Checked;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Error {
    Unavailable,
    Metadata,
    Delegation,
    Limits,
    Publisher,
    Download,
    Storage,
    Busy,
    Changed,
    Clock,
    Configuration,
    Expired,
}

pub type Result<T> = std::result::Result<T, Error>;

mod storage;
mod transport;

use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::fs::File;
use std::path::{Path, PathBuf};
use storage::State;
use transport::{Session, MAX_METADATA};
use zerus_extension_contract::{valid_publisher_key, verify_catalog_target, MAX_CATALOG_BYTES};

pub const MAX_CONNECTION: usize = 2 * MAX_METADATA + 512;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Connection {
    schema: u32,
    port: u16,
    bootstrap: String,
    publisher_key: String,
}

pub struct Client {
    cache: PathBuf,
    port: u16,
    bootstrap: Vec<u8>,
    publisher_key: String,
    source: [u8; 32],
}

/// Keep the repository writer until the caller finishes checking the
/// reviewed file and committing any separately confirmed package change.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Review {
    pub text: String,
    pub public_key: String,
    pub source: String,
    pub saved: bool,
    pub revision: String,
    #[serde(skip)]
    authorization: Option<managed::Authorization>,
    #[serde(skip)]
    _writer: File,
    #[serde(skip)]
    _store: Option<File>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Saved {
    pub source: String,
    pub last_accepted: u32,
    pub revision: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Replacement {
    pub source: String,
    pub last_accepted: u32,
    pub digest: String,
    pub public_key: String,
}

impl Client {
    /// The caller provides a private directory and independent trust anchors.
    pub fn from_config(cache: &Path, bytes: &[u8]) -> Result<Self> {
        if bytes.len() > MAX_CONNECTION
            || bytes.iter().find(|c| !c.is_ascii_whitespace()) != Some(&b'{')
        {
            return Err(Error::Unavailable);
        }
        let conn: Connection = serde_json::from_slice(bytes).map_err(|_| Error::Unavailable)?;
        if conn.schema != 1
            || conn.port < 1024
            || !valid_publisher_key(&conn.publisher_key)
            || conn.bootstrap.is_empty()
            || conn.bootstrap.len() > 2 * MAX_METADATA
        {
            return Err(Error::Unavailable);
        }
        let bootstrap = hex::decode(conn.bootstrap).map_err(|_| Error::Unavailable)?;
        let source = Sha256::new()
            .chain_update(&bootstrap)
            .chain_update(conn.publisher_key.as_bytes())
            .finalize()
            .into();
        Ok(Self {
            cache: cache.to_owned(),
            port: conn.port,
            bootstrap,
            publisher_key: conn.publisher_key,
            source,
        })
    }

    pub fn last_accepted(&self) -> Result<Option<u32>> {
        Ok(State::load(&self.cache, self.source)?
            .checkpoint()
            .map(|p| p.sequence))
    }

    /// Run on a worker thread. Cache metadata independently of the result:
    /// failing a target check must not make an older timestamp admissible.
    pub fn refresh(&self) -> Result<Review> {
        let (writer, mut state) = State::writer(&self.cache, self.source)?;
        let (text, _) = self.verify(&mut state, &self.cache)?;
        Ok(self.review(text, false, state.revision()?, writer))
    }

    fn review(&self, text: String, saved: bool, revision: String, writer: File) -> Review {
        Review {
            text,
            public_key: self.publisher_key.clone(),
            source: hex::encode(self.source),
            saved,
            revision,
            authorization: None,
            _writer: writer,
            _store: None,
        }
    }

    fn verify(&self, state: &mut State, dir: &Path) -> Result<(String, Checked)> {
        let mut session = Session::new(self.port)?;
        let previous = state.history.clone();
        let result = metadata::resolve(&mut state.history, &self.bootstrap, "orbit", &mut |path| {
            session.get(path, MAX_METADATA).map_err(|err| {
                if err == Error::Download {
                    Error::Metadata
                } else {
                    err
                }
            })
        });
        if state.history != previous {
            state.save(dir)?;
        }
        let target = result?;
        let (text, checked, sequence) =
            download(&mut session, &target, "orbit", &self.publisher_key, state)?;
        if state.checkpoint().is_none_or(|p| p.sequence != sequence) {
            state.accept(sequence, target.sha256);
            state.save(dir)?;
        }
        Ok((text, checked))
    }
}

fn now() -> Result<u64> {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|_| Error::Clock)
        .map(|d| d.as_secs())
}

fn download(
    session: &mut Session,
    target: &metadata::Target,
    namespace: &str,
    publisher_key: &str,
    state: &State,
) -> Result<(String, Checked, u32)> {
    if target.length == 0 || target.length > MAX_CATALOG_BYTES {
        return Err(Error::Limits);
    }
    let path = format!(
        "/targets/{namespace}/{}.catalog.json",
        hex::encode(target.sha256)
    );
    let payload = session.get(&path, target.length)?.ok_or(Error::Download)?;
    if payload.len() != target.length || <[u8; 32]>::from(Sha256::digest(&payload)) != target.sha256
    {
        return Err(Error::Download);
    }
    let text = String::from_utf8(payload).map_err(|_| Error::Publisher)?;
    let now = now()?;
    if now as i64 >= target.expires_at {
        return Err(Error::Metadata);
    }
    let (_, edition) =
        verify_catalog_target(&text, namespace, publisher_key, now, state.checkpoint())
            .map_err(|_| Error::Publisher)?;
    Ok((
        text,
        Checked {
            verified_at: now,
            issued_at: edition.issued_at,
            expires_at: edition.expires_at,
            digest: hex::encode(target.sha256),
        },
        edition.sequence,
    ))
}
