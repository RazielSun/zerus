//! The only authority is the snapshot in this build. Commands that edit a
//! candidate return source data for review, never a runtime override.
use super::super::{CATALOG, MAX_CATALOG, MAX_RELEASES};
use super::{
    hex, input, issue, mismatch, pin, publish, sha, string, usage, version, Change, Package, Result,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::ffi::OsString;
use std::sync::OnceLock;

const SOURCE: &str = include_str!("../../../../examples/extensions/wasm-catalog.json");

#[derive(Clone, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct Release {
    title: String,
    digest: String,
    package: Package,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Catalog {
    schema: u8,
    kind: String,
    releases: Vec<Release>,
    withdrawn: Vec<String>,
    revoked: Vec<String>,
}

fn invalid() -> Value {
    issue("catalog", "Use a bounded, append-only metric catalog with matching package and module hashes and increasing versions.")
}

fn pins(items: &[String]) -> bool {
    items.len() <= MAX_RELEASES
        && items
            .iter()
            .enumerate()
            .all(|(i, v)| hex(v, 64) && !items[..i].contains(v))
}

impl Catalog {
    fn parse(text: &str) -> Result<Self> {
        if text.len() > MAX_CATALOG {
            return Err(invalid());
        }
        let catalog: Self = serde_json::from_str(text).map_err(|_| invalid())?;
        // Require the generated object representation, including nested records.
        if text.strip_suffix('\n').ok_or_else(invalid)? != catalog.encode()? {
            return Err(invalid());
        }
        Ok(catalog)
    }

    fn encode(&self) -> Result<String> {
        if self.schema != 1
            || self.kind != CATALOG
            || self.releases.len() > MAX_RELEASES
            || !pins(&self.withdrawn)
            || !pins(&self.revoked)
            || self
                .withdrawn
                .iter()
                .any(|d| !self.releases.iter().any(|r| r.digest == *d))
        {
            return Err(invalid());
        }
        for (i, r) in self.releases.iter().enumerate() {
            let p = &r.package;
            p.bytes()?;
            if r.title.is_empty()
                || r.title.len() > 64
                || r.title.trim() != r.title
                || !r
                    .title
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b' ' | b'-'))
                || sha(&p.canonical()?) != r.digest
            {
                return Err(invalid());
            }
            if let Some(old) = self.releases[..i]
                .iter()
                .rev()
                .find(|old| old.package.id == p.id)
            {
                if version(&old.package.version)? >= version(&p.version)? {
                    return Err(issue("version", "Publish a newer version of this metric."));
                }
            }
        }
        let text = serde_json::to_string_pretty(self).map_err(|_| invalid())?;
        if text.len() >= MAX_CATALOG {
            return Err(invalid());
        }
        Ok(text)
    }

    fn latest(&self, id: &str) -> Option<&Release> {
        self.releases.iter().rev().find(|r| r.package.id == id)
    }

    pub(super) fn blocked(&self, digest: &str, module: &str) -> Option<&'static str> {
        if self.revoked.iter().any(|s| s == module) {
            Some("revoked")
        } else if self.withdrawn.iter().any(|s| s == digest) {
            Some("withdrawn")
        } else {
            None
        }
    }

    pub(super) fn admit(&self, digest: &str, module: &str) -> Result<()> {
        match self.blocked(digest, module) {
            Some(code) => Err(issue(
                code,
                "This metric is blocked. Review a replacement or remove the installed copy.",
            )),
            None => Ok(()),
        }
    }

    fn offer(&self, id: &str, digest: &str) -> Result<Package> {
        let r = self
            .latest(id)
            .filter(|r| r.digest == digest)
            .ok_or_else(mismatch)?;
        self.admit(digest, &r.package.sha256)?;
        Ok(r.package.clone())
    }

    pub(super) fn report(&self) -> Result<Value> {
        let releases = self
            .releases
            .iter()
            .map(|r| {
                let p = &r.package;
                let mut item = p.summary(&r.digest);
                item["title"] = json!(r.title);
                let state = if let Some(block) = self.blocked(&r.digest, &p.sha256) {
                    block
                } else if self.latest(&p.id) == Some(r) {
                    item["link"] = json!(format!(
                        "zerus://extension/wasm?id={}&digest={}",
                        p.id, r.digest
                    ));
                    "available"
                } else {
                    "older"
                };
                item["state"] = json!(state);
                item
            })
            .collect::<Vec<_>>();
        Ok(
            json!({"apiVersion":1,"kind":self.kind,"catalogSha256":sha(&format!("{}\n",self.encode()?)),
            "releases":releases,"withdrawn":self.withdrawn,"revoked":self.revoked}),
        )
    }

    fn check_successor(&self, next: &Self) -> Result<()> {
        if !next.releases.starts_with(&self.releases)
            || !next.withdrawn.starts_with(&self.withdrawn)
            || !next.revoked.starts_with(&self.revoked)
        {
            return Err(invalid());
        }
        for release in &next.releases[self.releases.len()..] {
            next.admit(&release.digest, &release.package.sha256)?;
            release.package.validate()?;
        }
        Ok(())
    }
}

pub(super) fn embedded() -> Result<&'static Catalog> {
    static CATALOG: OnceLock<Result<Catalog>> = OnceLock::new();
    CATALOG
        .get_or_init(|| Catalog::parse(SOURCE))
        .as_ref()
        .map_err(Clone::clone)
}

pub(super) fn verify_pin(expected: &str) -> Result<()> {
    if sha(SOURCE) != expected {
        return Err(issue("catalog-pin", "Update the desktop and CLI together."));
    }
    embedded().map(|_| ())
}

pub(super) fn dispatch(args: &[OsString]) -> Result<String> {
    let source = embedded()?;
    let mut next = source.clone();
    match args {
        [] => return Ok(source.report()?.to_string()),
        [cmd] if cmd == "list" => return Ok(source.report()?.to_string()),
        [cmd] if cmd == "--help" || cmd == "-h" => return Ok(super::PACKAGE_HELP.into()),
        [cmd, rest @ ..] if cmd == "install" => {
            let change = Change::parse(rest)?;
            let package = source.offer(change.id, change.digest)?;
            return change.install(package, None);
        }
        [cmd, rest @ .., c, old] if cmd == "update" && c == "--current" => {
            let change = Change::parse(rest)?;
            let package = source.offer(change.id, change.digest)?;
            return change.install(package, Some(pin(old)?));
        }
        [cmd, path] if cmd == "check" => {
            let text = if path == "-" {
                input::read(std::io::stdin().lock(), MAX_CATALOG).map_err(|_| invalid())?
            } else {
                let file = publish::local(path, false).map_err(|_| invalid())?;
                publish::read_bounded(&file, MAX_CATALOG).ok_or_else(invalid)?
            };
            let candidate = Catalog::parse(&text)?;
            source.check_successor(&candidate)?;
            return Ok(candidate.report()?.to_string());
        }
        [cmd, path, d, digest, s, module, t, title]
            if cmd == "publish" && d == "--digest" && s == "--sha256" && t == "--title" =>
        {
            let package = Package::read(path)?;
            if package.sha256 != pin(module)? || sha(&package.canonical()?) != pin(digest)? {
                return Err(mismatch());
            }
            next.releases.push(Release {
                title: string(title)?.to_owned(),
                digest: string(digest)?.to_owned(),
                package,
            });
        }
        [cmd, id, d, digest] if cmd == "withdraw" && d == "--digest" => {
            let (id, digest) = (string(id)?, pin(digest)?);
            if !source
                .releases
                .iter()
                .any(|r| r.package.id == id && r.digest == digest)
            {
                return Err(mismatch());
            }
            next.withdrawn.push(digest.to_owned());
        }
        [cmd, s, module] if cmd == "revoke" && s == "--sha256" => {
            next.revoked.push(pin(module)?.to_owned())
        }
        _ => return Err(usage()),
    }
    let text = next.encode()?;
    source.check_successor(&next)?;
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::super::Entry;
    use super::*;
    #[test]
    fn blocking_keeps_inventory_and_never_resurrects_an_older_offer() {
        let mut policy = embedded().unwrap().clone();
        let original = policy.releases[0].clone();
        let mut newer = original.clone();
        newer.package.version = "2.0.0".into();
        newer.digest = sha(&newer.package.canonical().unwrap());
        policy.releases.push(newer.clone());
        policy.withdrawn.push(newer.digest.clone());
        let installed = Entry {
            package: newer.package.clone(),
            digest: newer.digest.clone(),
            enabled: true,
        };
        assert_eq!(installed.summary(&policy)["blocked"], "withdrawn");
        assert_eq!(installed.summary(&policy)["digest"], newer.digest);
        assert!(policy
            .offer(&original.package.id, &original.digest)
            .is_err());
        assert!(policy.offer(&newer.package.id, &newer.digest).is_err());
        assert!(policy.admit(&newer.digest, &newer.package.sha256).is_err());
        assert!(policy
            .admit(&original.digest, &original.package.sha256)
            .is_ok());
        let mut revoked = policy.clone();
        revoked.revoked.push(newer.package.sha256.clone());
        assert_eq!(installed.summary(&revoked)["blocked"], "revoked");
        assert!(revoked.admit("", &original.package.sha256).is_err());
        assert!(revoked
            .admit(&original.digest, &original.package.sha256)
            .is_err());
        assert!(revoked.check_successor(&policy).is_err());
        assert!(policy.check_successor(embedded().unwrap()).is_err());
        assert_eq!(revoked.report().unwrap()["releases"][0]["state"], "revoked");
    }
}
