//! An operator supplies the trust bundle separately from the TLS endpoint.
//! The caller independently confirms its exact bytes and current signed target.
//! Neither the renderer nor the server can choose an endpoint or a trust key.
use super::{
    download, metadata, now, storage,
    transport::{valid_namespace, Mirror, Session, MAX_METADATA},
    Checked, Error, Replacement, Result, Review, Saved, State,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs::File;
use std::path::Path;
use std::time::Instant;
use zerus_extension_contract::{valid_publisher_key, MAX_CATALOG_BYTES};

const MAX_CONFIG: usize = 2 * MAX_METADATA + 1024;
const CACHE: [&str; 2] = ["catalog-a.json", "catalog-b.json"];

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Record {
    namespace: String,
    second: bool,
    clock: u64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Trust {
    schema: u32,
    namespace: String,
    bootstrap: String,
    publisher_key: String,
    sequence: u32,
    digest: String,
    valid_until: u64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Endpoint {
    schema: u32,
    host: String,
    ip: std::net::IpAddr,
    port: u16,
    ca_der: Option<String>,
}

struct Settings {
    trust: Trust,
    source: [u8; 32],
    root: Vec<u8>,
    mirror: Mirror,
    mirror_id: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Config {
    pub namespace: String,
    pub address: String,
    pub root_sha256: String,
    pub publisher_key: String,
    pub sequence: u32,
    pub digest: String,
    pub valid_until: u64,
    pub mirror_id: String,
    pub matches: Option<bool>,
}

#[derive(Serialize)]
pub struct Status {
    pub saved: Option<Saved>,
    pub config: Option<Config>,
    pub checked: Option<Checked>,
    pub cached: bool,
    pub issue: Option<Error>,
}

fn read_object<T: serde::de::DeserializeOwned>(dir: &Path, file: &str) -> Result<(T, [u8; 32])> {
    let bytes = storage::read(&dir.join(file), MAX_CONFIG).map_err(|_| Error::Configuration)?;
    if bytes.iter().find(|c| !c.is_ascii_whitespace()) != Some(&b'{') {
        return Err(Error::Configuration);
    }
    let value = serde_json::from_slice(&bytes).map_err(|_| Error::Configuration)?;
    Ok((value, Sha256::digest(&bytes).into()))
}

fn valid_digest(text: &str) -> bool {
    text.len() == 64
        && text
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}

impl Settings {
    fn read(home: &Path) -> Result<Option<Self>> {
        let dir = home.join(".config/hgs/extension-source");
        if matches!(std::fs::symlink_metadata(&dir),Err(e) if e.kind()==std::io::ErrorKind::NotFound)
        {
            return Ok(None);
        }
        storage::private_directory(&dir).map_err(|_| Error::Configuration)?;
        let (trust, source) = read_object::<Trust>(&dir, "trust.json")?;
        let (ep, mirror_id) = read_object::<Endpoint>(&dir, "mirror.json")?;
        if trust.schema != 1
            || ep.schema != 1
            || !valid_namespace(&trust.namespace)
            || !valid_publisher_key(&trust.publisher_key)
            || !valid_digest(&trust.digest)
            || trust.sequence == 0
            || !(1..=253_402_300_799).contains(&trust.valid_until)
            || trust.bootstrap.is_empty()
            || trust.bootstrap.len() > MAX_METADATA * 2
        {
            return Err(Error::Configuration);
        }
        let root = hex::decode(&trust.bootstrap).map_err(|_| Error::Configuration)?;
        let mirror = Mirror {
            host: ep.host,
            ip: ep.ip,
            port: ep.port,
            ca_der: ep
                .ca_der
                .map(hex::decode)
                .transpose()
                .map_err(|_| Error::Configuration)?,
        };
        mirror.validate().map_err(|_| Error::Configuration)?;
        Ok(Some(Self {
            trust,
            source,
            root,
            mirror,
            mirror_id: hex::encode(mirror_id),
        }))
    }

    fn selected(home: &Path, fingerprint: &str, mirror_id: &str) -> Result<Self> {
        let value = Self::read(home)?.ok_or(Error::Configuration)?;
        if hex::encode(value.source) != fingerprint || value.mirror_id != mirror_id {
            return Err(Error::Changed);
        }
        Ok(value)
    }

    fn confirm(&self, home: &Path) -> Result<()> {
        Self::selected(home, &hex::encode(self.source), &self.mirror_id).map(|_| ())
    }

    fn check_enrollment(&self, time: u64) -> Result<()> {
        if self.trust.valid_until <= time {
            return Err(Error::Expired);
        }
        if self.trust.valid_until - time > 30 * 86400 {
            return Err(Error::Clock);
        }
        Ok(())
    }

    fn config(self, state: Option<&State>) -> Config {
        Config {
            namespace: self.trust.namespace,
            address: format!("https://{}:{}", self.mirror.host, self.mirror.port),
            root_sha256: hex::encode(Sha256::digest(&self.root)),
            publisher_key: self.trust.publisher_key,
            sequence: self.trust.sequence,
            digest: self.trust.digest,
            valid_until: self.trust.valid_until,
            mirror_id: self.mirror_id,
            matches: state.map(|s| s.source == self.source),
        }
    }

    fn verify(&self, state: &mut State, store: Option<&Path>) -> Result<Verified> {
        let start = Instant::now();
        let clock = now()?;
        if state.managed.as_ref().is_some_and(|r| r.clock > clock) {
            return Err(Error::Clock);
        }
        let namespace = &self.trust.namespace;
        let mut session = Session::https(&self.mirror, namespace)?;
        let previous = state.history.clone();
        let result = metadata::resolve(&mut state.history, &self.root, namespace, &mut |path| {
            session.get(path, MAX_METADATA)
        });
        // Even a refused target can carry newer verified revocation metadata.
        // Never restore older floors or drop the last complete catalog.
        if let Some(dir) = store {
            if state.history != previous {
                state.save(dir)?;
            }
        }
        let target = result?;
        let (text, checked, sequence) = download(
            &mut session,
            &target,
            namespace,
            &self.trust.publisher_key,
            state,
        )?;
        if checked.verified_at < clock
            || (clock + start.elapsed().as_secs()).abs_diff(checked.verified_at) > 2
        {
            return Err(Error::Clock);
        }
        Ok(Verified {
            text,
            checked,
            sequence,
            hash: target.sha256,
            expires_at: target.expires_at,
        })
    }
}

struct Verified {
    text: String,
    checked: Checked,
    sequence: u32,
    hash: [u8; 32],
    expires_at: i64,
}

fn record(state: &State) -> Result<&Record> {
    state
        .managed
        .as_ref()
        .filter(|r| valid_namespace(&r.namespace) && r.clock > 0)
        .ok_or(Error::Storage)
}

fn cached(store: &Path, state: &State) -> Result<bool> {
    let expected = state.checkpoint().ok_or(Error::Storage)?;
    let path = store.join(CACHE[usize::from(record(state)?.second)]);
    Ok(storage::read(&path, MAX_CATALOG_BYTES)
        .is_ok_and(|bytes| <[u8; 32]>::from(Sha256::digest(bytes)) == expected.sha256))
}

pub fn status(home: &Path, store: &Path) -> Result<Status> {
    let binding = storage::binding(store, false)?;
    let state = binding.as_ref().and_then(|(_, s)| s.as_ref());
    let saved = state.map(State::saved).transpose()?;
    let checked = state
        .zip(saved.as_ref())
        .and_then(|(s, id)| Checked::read(store, id, s.checkpoint()?.sha256));
    let cached = state
        .map(|s| cached(store, s))
        .transpose()?
        .unwrap_or(false);
    let (config, mut issue) = match Settings::read(home) {
        Ok(Some(settings)) => (Some(settings.config(state)), None),
        Ok(None) if state.is_none() => (None, None),
        _ => (None, Some(Error::Configuration)),
    };
    if let Some(s) = state {
        if record(s)?.clock > now()? {
            issue = Some(Error::Clock)
        }
    }
    Ok(Status {
        saved,
        config,
        checked,
        cached,
        issue,
    })
}

fn lock(store: &Path, expected: Option<&Saved>, initialize: bool) -> Result<(File, Option<State>)> {
    let (guard, state) = storage::binding(store, initialize)?.ok_or(Error::Changed)?;
    if state.as_ref().map(State::saved).transpose()?.as_ref() != expected {
        return Err(Error::Changed);
    }
    if let Some(s) = &state {
        record(s)?;
    }
    Ok((guard, state))
}

// Write the inactive copy first. A crash before publishing the new
// checkpoint leaves the preceding copy intact. Cache bytes are never
// accepted as an installation proof or used for offline authorization.
fn publish(
    home: &Path,
    store: &Path,
    state: &mut State,
    settings: &Settings,
    verified: &Verified,
    old_slot: Option<bool>,
    ticket: Option<&Pending>,
) -> Result<Saved> {
    let same = state
        .checkpoint()
        .is_some_and(|c| c.sha256 == verified.hash)
        && cached(store, state)?;
    let enrolling = state.managed.is_none();
    let mut second = old_slot.unwrap_or(true);
    if !same {
        second = !second;
        storage::replace(store, CACHE[usize::from(second)], verified.text.as_bytes())?;
    }
    settings.confirm(home)?;
    let clock = now()?;
    if let Some(ticket) = ticket {
        ticket.unexpired(clock)?;
    }
    if clock < verified.checked.verified_at
        || clock >= verified.checked.expires_at
        || clock as i64 >= verified.expires_at
    {
        return Err(Error::Expired);
    }
    if enrolling {
        settings.check_enrollment(clock)?;
    }
    state.accept(verified.sequence, verified.hash);
    state.managed = Some(Record {
        namespace: settings.trust.namespace.clone(),
        second,
        clock,
    });
    if enrolling {
        state.enroll(store)?;
    } else {
        state.save(store)?;
    }
    let saved = state.saved()?;
    Ok(saved)
}

struct Proposed {
    state: State,
    settings: Settings,
    verified: Verified,
}

fn proposal(
    home: &Path,
    prior: Option<&State>,
    fingerprint: &str,
    mirror_id: &str,
) -> Result<Proposed> {
    let settings = Settings::selected(home, fingerprint, mirror_id)?;
    let clock = now()?;
    settings.check_enrollment(clock)?;
    if let Some(old) = prior {
        let data = record(old)?;
        if data.clock > clock {
            return Err(Error::Clock);
        }
        if old.source == settings.source
            || data.namespace != settings.trust.namespace
            || old.saved()?.last_accepted >= settings.trust.sequence
        {
            return Err(Error::Changed);
        }
    }
    let mut state = State::empty(settings.source);
    let verified = settings.verify(&mut state, None)?;
    if verified.sequence != settings.trust.sequence
        || verified.checked.digest != settings.trust.digest
    {
        return Err(Error::Changed);
    }
    settings.confirm(home)?;
    settings.check_enrollment(now()?)?;
    Ok(Proposed {
        state,
        settings,
        verified,
    })
}

// A review is valid for one confirmation of the exact source, prior
// enrollment and entire chain of verified roles, including rotated roots.
// Never put the independent fingerprint itself in the pending file.
const PENDING: &str = "pending.json";

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Pending {
    id: String,
    binding: String,
    history: String,
    reviewed_at: u64,
}

fn binding(current: Option<&Saved>, fingerprint: &str, mirror_id: &str) -> Result<String> {
    let encoded =
        serde_json::to_vec(&(current, fingerprint, mirror_id)).map_err(|_| Error::Storage)?;
    Ok(hex::encode(Sha256::digest(encoded)))
}

fn cancel(store: &Path) -> Result<()> {
    match std::fs::remove_file(store.join(PENDING)) {
        Ok(()) => File::open(store)
            .and_then(|f| f.sync_all())
            .map_err(|_| Error::Storage),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        _ => Err(Error::Storage),
    }
}

fn consume(
    store: &Path,
    current: Option<&Saved>,
    fingerprint: &str,
    mirror_id: &str,
    review_id: &str,
) -> Result<Pending> {
    let bytes = storage::read(&store.join(PENDING), 512).map_err(|_| Error::Changed)?;
    let ticket: Pending = serde_json::from_slice(&bytes).map_err(|_| Error::Changed)?;
    if !valid_digest(review_id) || ticket.id != review_id {
        return Err(Error::Changed);
    }
    cancel(store)?;
    if ticket.binding != binding(current, fingerprint, mirror_id)? || !valid_digest(&ticket.history)
    {
        return Err(Error::Changed);
    }
    ticket.unexpired(now()?)?;
    Ok(ticket)
}

impl Pending {
    fn unexpired(&self, clock: u64) -> Result<()> {
        let age = clock.checked_sub(self.reviewed_at).ok_or(Error::Clock)?;
        if age >= 600 {
            return Err(Error::Expired);
        }
        Ok(())
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Offer {
    pub review_id: String,
    pub root_sha256: String,
    pub valid_until: u64,
    pub namespace: String,
    #[serde(flatten)]
    pub proposal: Replacement,
}

pub struct Approval<'a> {
    pub edition: u32,
    pub digest: &'a str,
    pub review_id: &'a str,
}

pub fn check(
    home: &Path,
    store: &Path,
    current: Option<&Saved>,
    fingerprint: &str,
    mirror_id: &str,
) -> Result<Offer> {
    Settings::selected(home, fingerprint, mirror_id)?;
    let (_guard, prior) = lock(store, current, current.is_none())?;
    cancel(store)?;
    let p = proposal(home, prior.as_ref(), fingerprint, mirror_id)?;
    let mut random = [0; 32];
    getrandom::fill(&mut random).map_err(|_| Error::Storage)?;
    let ticket = Pending {
        id: hex::encode(random),
        binding: binding(current, fingerprint, mirror_id)?,
        history: p.state.revision()?,
        reviewed_at: now()?,
    };
    storage::replace(
        store,
        PENDING,
        &serde_json::to_vec(&ticket).map_err(|_| Error::Storage)?,
    )?;
    Ok(Offer {
        review_id: ticket.id,
        root_sha256: hex::encode(Sha256::digest(&p.settings.root)),
        valid_until: p.settings.trust.valid_until,
        namespace: p.settings.trust.namespace,
        proposal: Replacement {
            source: fingerprint.into(),
            last_accepted: p.verified.sequence,
            digest: p.verified.checked.digest,
            public_key: p.settings.trust.publisher_key,
        },
    })
}

pub fn apply(
    home: &Path,
    store: &Path,
    current: Option<&Saved>,
    fingerprint: &str,
    mirror_id: &str,
    approval: Approval<'_>,
) -> Result<Saved> {
    let Approval {
        edition,
        digest,
        review_id,
    } = approval;
    let (_guard, prior) = lock(store, current, false)?;
    let ticket = consume(store, current, fingerprint, mirror_id, review_id)?;
    let selected = Settings::selected(home, fingerprint, mirror_id)?;
    if selected.trust.sequence != edition || selected.trust.digest != digest {
        return Err(Error::Changed);
    }
    let mut p = proposal(home, prior.as_ref(), fingerprint, mirror_id)?;
    if ticket.history != p.state.revision()? {
        return Err(Error::Changed);
    }
    let saved = publish(
        home,
        store,
        &mut p.state,
        &p.settings,
        &p.verified,
        prior.as_ref().map(record).transpose()?.map(|r| r.second),
        Some(&ticket),
    )?;
    p.verified.checked.record(store, &saved);
    Ok(saved)
}

// A package proof pins the enrollment and verified metadata. Merely
// recording a later successful check of the same chain cannot invalidate
// the other package cards in that catalog.
fn proof_revision(state: &State) -> Result<String> {
    let mut copy = state.clone();
    let data = copy.managed.as_mut().ok_or(Error::Storage)?;
    data.clock = 0;
    data.second = false;
    copy.revision()
}

pub fn open(home: &Path, store: &Path, current: &Saved, mirror_id: &str) -> Result<Review> {
    let (writer, state) = lock(store, Some(current), false)?;
    let state = state.ok_or(Error::Changed)?;
    refresh(home, store, writer, state, &current.source, mirror_id)
}

pub fn recheck(
    home: &Path,
    store: &Path,
    source: &str,
    mirror_id: &str,
    revision: &str,
) -> Result<Review> {
    let (writer, Some(state)) = storage::binding(store, false)?.ok_or(Error::Changed)? else {
        return Err(Error::Changed);
    };
    if proof_revision(&state)? != revision || hex::encode(state.source) != source {
        return Err(Error::Changed);
    }
    let review = refresh(home, store, writer, state, source, mirror_id)?;
    if review.revision != revision {
        return Err(Error::Changed);
    }
    Ok(review)
}

#[derive(Debug)]
pub(crate) struct Authorization {
    home: std::path::PathBuf,
    mirror_id: String,
    verified_at: u64,
    expires_at: u64,
    since: Instant,
}

impl Authorization {
    fn check_time(&self, clock: u64) -> Result<()> {
        if clock < self.verified_at
            || (self.verified_at + self.since.elapsed().as_secs()).abs_diff(clock) > 2
        {
            return Err(Error::Clock);
        }
        if clock >= self.expires_at {
            return Err(Error::Expired);
        }
        Ok(())
    }
}

impl Review {
    /// Check locally at the package commit boundary. A disk stall or a busy
    /// package writer may have outlasted the shortest-lived delegated role.
    pub fn authorize_commit(&self) -> Result<()> {
        if let Some(grant) = &self.authorization {
            Settings::selected(&grant.home, &self.source, &grant.mirror_id)?;
            grant.check_time(now()?)?;
        }
        Ok(())
    }
}

fn refresh(
    home: &Path,
    store: &Path,
    writer: File,
    mut state: State,
    source: &str,
    mirror_id: &str,
) -> Result<Review> {
    let second = record(&state)?.second;
    let settings = Settings::selected(home, source, mirror_id)?;
    let verified = settings.verify(&mut state, Some(store))?;
    let authorization = Some(Authorization {
        home: home.to_owned(),
        mirror_id: mirror_id.into(),
        verified_at: verified.checked.verified_at,
        expires_at: verified.checked.expires_at.min(verified.expires_at as u64),
        since: Instant::now(),
    });
    let saved = publish(
        home,
        store,
        &mut state,
        &settings,
        &verified,
        Some(second),
        None,
    )?;
    verified.checked.record(store, &saved);
    Ok(Review {
        text: verified.text,
        public_key: settings.trust.publisher_key,
        source: saved.source,
        saved: true,
        revision: proof_revision(&state)?,
        authorization,
        _writer: writer,
        _store: None,
    })
}

pub fn forget(store: &Path, current: &Saved) -> Result<()> {
    let (_guard, _) = lock(store, Some(current), false)?;
    cancel(store)?;
    storage::clear(store)?;
    Checked::discard(store);
    for slot in CACHE {
        let _ = std::fs::remove_file(store.join(slot));
    }
    Ok(())
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::fs;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn a_cut_between_cache_and_checkpoint_publication_preserves_the_old_target() {
        let home = tempfile::tempdir().unwrap();
        fs::set_permissions(home.path(), fs::Permissions::from_mode(0o700)).unwrap();
        let store = home.path().join("store");
        let (writer, _) = storage::binding(&store, true).unwrap().unwrap();
        let mut state = State::empty([1; 32]);
        let hash: [u8; 32] = Sha256::digest(b"previous").into();
        state.accept(40, hash);
        state.managed = Some(Record {
            namespace: "kiln".into(),
            second: false,
            clock: now().unwrap() + 300,
        });
        storage::replace(&store, CACHE[0], b"previous").unwrap();
        state.enroll(&store).unwrap();
        storage::replace(&store, CACHE[1], b"staged").unwrap();
        drop(writer);

        let details = status(home.path(), &store).unwrap();
        assert!(details.cached);
        assert_eq!(details.saved, Some(state.saved().unwrap()));
        assert_eq!(details.issue, Some(Error::Clock));
        fs::remove_file(store.join(CACHE[0])).unwrap();
        assert!(!status(home.path(), &store).unwrap().cached);
    }

    #[test]
    fn approval_and_installation_are_time_bounded_at_commit() {
        let ticket = Pending {
            id: String::new(),
            binding: String::new(),
            history: String::new(),
            reviewed_at: 100,
        };
        assert_eq!(ticket.unexpired(99), Err(Error::Clock));
        assert_eq!(ticket.unexpired(699), Ok(()));
        assert_eq!(ticket.unexpired(700), Err(Error::Expired));
        let auth = Authorization {
            home: Default::default(),
            mirror_id: String::new(),
            verified_at: 100,
            expires_at: 101,
            since: Instant::now(),
        };
        assert_eq!(auth.check_time(99), Err(Error::Clock));
        assert_eq!(auth.check_time(100), Ok(()));
        assert_eq!(auth.check_time(101), Err(Error::Expired));
        assert_eq!(auth.check_time(1000), Err(Error::Clock));
    }
}
