//! The local descriptor supplies the live port. A saved binding identifies
//! only the bootstrap and publisher key, independent of the test process.
use crate::{
    storage, Checked, Client, Error, Replacement, Result, Review, Saved, State, MAX_CONNECTION,
};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::fs::File;
use std::path::Path;
use zerus_extension_contract::MAX_CATALOG_BYTES;

/// A point-in-time comparison with the local descriptor. No reachability
/// check, trusted key selection or update decision is implied.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Details {
    pub saved: Option<Saved>,
    pub port: Option<u16>,
    pub matches: Option<bool>,
    pub publisher_key: Option<String>,
    pub checked: Option<Checked>,
}

impl State {
    pub(crate) fn saved(&self) -> Result<Saved> {
        Ok(Saved {
            source: hex::encode(self.source),
            revision: self.revision()?,
            last_accepted: self.checkpoint().ok_or(Error::Storage)?.sequence,
        })
    }

    fn enroll_checked(&mut self, store: &Path, checked: Checked) -> Result<Saved> {
        self.enroll(store)?;
        let saved = self.saved()?;
        checked.record(store, &saved);
        Ok(saved)
    }
}

impl Client {
    fn local(home: &Path) -> Result<Self> {
        let dir = home.join(".zerus-extension-lab");
        storage::private_directory(&dir).map_err(|_| Error::Unavailable)?;
        let bytes = storage::read(&dir.join("connection.json"), MAX_CONNECTION)
            .map_err(|_| Error::Unavailable)?;
        let mut client = Self::from_config(&dir, &bytes)?;
        client.cache = dir.join(format!(
            "session-{}",
            hex::encode(Sha256::digest(&client.bootstrap))
        ));
        Ok(client)
    }

    fn check_live(&self, home: &Path) -> Result<()> {
        let current = Self::local(home)?;
        if self.source != current.source || self.port != current.port {
            return Err(Error::Changed);
        }
        Ok(())
    }

    /// Only previews can initialize the application store. Hold its writer
    /// during the entire request, including a review of an unsaved source.
    fn begin(
        home: &Path,
        store: &Path,
        expected: Option<(&str, bool)>,
    ) -> Result<(Self, File, Option<State>)> {
        let (writer, saved) = storage::binding(store, expected.is_none())?.ok_or(Error::Changed)?;
        let client = Self::local(home)?;
        if saved.as_ref().is_some_and(|s| s.source != client.source)
            || expected.is_some_and(|(source, pinned)| {
                source != hex::encode(client.source) || pinned != saved.is_some()
            })
        {
            return Err(Error::Changed);
        }
        Ok((client, writer, saved))
    }

    fn refresh_bound(home: &Path, store: &Path, expected: Option<(&str, bool)>) -> Result<Review> {
        let (client, writer, saved) = Self::begin(home, store, expected)?;
        if let Some(mut state) = saved {
            let (text, checked) = client.verify(&mut state, store)?;
            let saved = state.saved()?;
            client.check_live(home)?;
            checked.record(store, &saved);
            return Ok(client.review(text, true, saved.revision, writer));
        }
        storage::private_directory(&client.cache).map_err(|_| Error::Unavailable)?;
        let mut review = client.refresh()?;
        review._store = Some(writer);
        client.check_live(home)?;
        Ok(review)
    }

    /// Preview only the local descriptor. No selection comes from the renderer.
    pub fn refresh_local(home: &Path, store: &Path) -> Result<Review> {
        Self::refresh_bound(home, store, None)
    }

    /// Check the exact preview's source and binding before issuing any request.
    pub fn refresh_reviewed(
        home: &Path,
        store: &Path,
        source: &str,
        saved: bool,
    ) -> Result<Review> {
        Self::refresh_bound(home, store, Some((source, saved)))
    }

    /// Inspect a saved source without opening the test descriptor or network.
    pub fn status(store: &Path) -> Result<Option<Saved>> {
        let Some((_writer, state)) = storage::binding(store, false)? else {
            return Ok(None);
        };
        state.as_ref().map(State::saved).transpose()
    }

    /// Read local files only. Keep the writer guard until the receipt and
    /// descriptor have been compared with the same saved checkpoint.
    pub fn details(home: Option<&Path>, store: &Path) -> Result<Details> {
        let binding = storage::binding(store, false)?;
        let state = binding.as_ref().and_then(|(_, state)| state.as_ref());
        let saved = state.map(State::saved).transpose()?;
        let local = home.and_then(|home| Self::local(home).ok());
        let matches = state.zip(local.as_ref()).map(|(s, c)| s.source == c.source);
        let checked = saved
            .as_ref()
            .zip(state)
            .and_then(|(saved, state)| Checked::read(store, saved, state.checkpoint()?.sha256));
        Ok(Details {
            saved,
            port: local.as_ref().map(|client| client.port),
            matches,
            publisher_key: local
                .filter(|_| matches == Some(true))
                .map(|client| client.publisher_key),
            checked,
        })
    }

    /// Require both the prior successful review and the same live target.
    /// Persist the complete verified history, never a renderer-supplied key.
    pub fn remember(home: &Path, store: &Path, source: &str, text: &str) -> Result<Saved> {
        if text.len() > MAX_CATALOG_BYTES {
            return Err(Error::Limits);
        }
        let (client, _store, _) = Self::begin(home, store, Some((source, false)))?;
        let (_writer, mut state) = State::writer(&client.cache, client.source)?;
        let previous = state.checkpoint().ok_or(Error::Changed)?;
        if previous.sha256 != <[u8; 32]>::from(Sha256::digest(text.as_bytes())) {
            return Err(Error::Changed);
        }
        let (verified, checked) = client.verify(&mut state, &client.cache)?;
        if verified != text {
            return Err(Error::Changed);
        }
        client.check_live(home)?;
        state.enroll_checked(store, checked)
    }

    fn reviewed(store: &Path, expected: &Saved) -> Result<File> {
        let Some((writer, Some(state))) = storage::binding(store, false)? else {
            return Err(Error::Changed);
        };
        if state.saved()? != *expected {
            return Err(Error::Changed);
        }
        Ok(writer)
    }

    /// Forget the exact binding the person reviewed, without opening a mirror.
    pub fn forget(store: &Path, expected: &Saved) -> Result<()> {
        let _writer = Self::reviewed(store, expected)?;
        storage::clear(store)?;
        Checked::discard(store);
        Ok(())
    }

    /// An independent, manually supplied fingerprint is mandatory. The
    /// previous source cannot authorize its own emergency replacement.
    /// The new history stays separate until the person confirms the swap.
    fn candidate(
        home: &Path,
        expected: &Saved,
        replacement: &str,
        reviewed: Option<(u32, &str)>,
    ) -> Result<(File, State, Replacement, Checked)> {
        let client = Self::local(home)?;
        if replacement == expected.source || hex::encode(client.source) != replacement {
            return Err(Error::Changed);
        }
        let (writer, mut state) = State::writer(&client.cache, client.source)?;
        if let Some((edition, digest)) = reviewed {
            let previous = state.checkpoint().ok_or(Error::Changed)?;
            if previous.sequence != edition || hex::encode(previous.sha256) != digest {
                return Err(Error::Changed);
            }
        }
        let (_, checked) = client.verify(&mut state, &client.cache)?;
        client.check_live(home)?;
        let checkpoint = state.checkpoint().ok_or(Error::Changed)?;
        if checkpoint.sequence <= expected.last_accepted {
            return Err(Error::Changed);
        }
        Ok((
            writer,
            state,
            Replacement {
                source: replacement.to_owned(),
                last_accepted: checkpoint.sequence,
                digest: hex::encode(checkpoint.sha256),
                public_key: client.publisher_key,
            },
            checked,
        ))
    }

    pub fn recovery_preview(
        home: &Path,
        store: &Path,
        expected: &Saved,
        replacement: &str,
    ) -> Result<Replacement> {
        let _writer = Self::reviewed(store, expected)?;
        let (_, _, offer, _) = Self::candidate(home, expected, replacement, None)?;
        Ok(offer)
    }

    /// Revalidate the replacement on the worker, holding both writers.
    /// Installed packages retain their own publisher and edition pins.
    pub fn recover(
        home: &Path,
        store: &Path,
        expected: &Saved,
        replacement: &str,
        edition: u32,
        digest: &str,
    ) -> Result<Saved> {
        let _writer = Self::reviewed(store, expected)?;
        let (_fixture, mut state, offer, checked) =
            Self::candidate(home, expected, replacement, Some((edition, digest)))?;
        if offer.last_accepted != edition || offer.digest != digest {
            return Err(Error::Changed);
        }
        state.enroll_checked(store, checked)
    }
}
