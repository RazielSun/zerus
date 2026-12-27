//! A local package always binds exactly one aggregate grant and the module
//! bytes. It is never a desktop manifest, publisher claim or launch request.
use super::{
    host, issue, Result, MAX_BYTES, MAX_INSTALLED, MAX_PACKAGE, METRICS, PACKAGE_HELP, TEAM, TOOLS,
};
use crate::extension_tools::{
    delivery::{hex, number, sha},
    input, package_identity as identity, publish,
};
use base64::{engine::general_purpose::STANDARD, Engine};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::ffi::{OsStr, OsString};

mod catalog;
mod store;
use store::Store;

// The compact serialization in this field order defines the package digest.
#[derive(Clone, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct Package {
    schema: u8,
    kind: String,
    id: String,
    version: String,
    grant: String,
    sha256: String,
    wasm: String,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    package: Package,
    digest: String,
    enabled: bool,
}

fn usage() -> Value {
    issue("usage", PACKAGE_HELP)
}

fn string(arg: &OsStr) -> Result<&str> {
    arg.to_str().ok_or_else(usage)
}

fn pin(arg: &OsStr) -> Result<&str> {
    arg.to_str().filter(|v| hex(v, 64)).ok_or_else(usage)
}

fn invalid() -> Value {
    issue("package", "Use a schema 1 Wasm metric with the declared fields and a canonical, padded base64 module.")
}

fn version(text: &str) -> Result<[u32; 3]> {
    let bad = || {
        issue(
            "version",
            "Use three decimal version components without leading zeros.",
        )
    };
    let mut fields = text.split('.');
    let mut parts = [0u32; 3];
    for n in &mut parts {
        let field = fields.next().ok_or_else(bad)?;
        *n = field.parse().map_err(|_| bad())?;
        if n.to_string() != field {
            return Err(bad());
        }
    }
    if fields.next().is_some() {
        return Err(bad());
    }
    Ok(parts)
}

impl Package {
    fn canonical(&self) -> Result<String> {
        serde_json::to_string(self).map_err(|_| invalid())
    }

    fn bytes(&self) -> Result<Vec<u8>> {
        if self.schema != 1 || self.kind != METRICS || !hex(&self.sha256, 64) {
            return Err(invalid());
        }
        identity(&self.id)?;
        version(&self.version)?;
        if !matches!(self.grant.as_str(), TEAM | TOOLS) {
            return Err(issue("grant", "Choose a single supported metric grant."));
        }
        let bytes = STANDARD.decode(&self.wasm).map_err(|_| invalid())?;
        if !(8..=MAX_BYTES).contains(&bytes.len()) || STANDARD.encode(&bytes) != self.wasm {
            return Err(invalid());
        }
        host::check_digest(&bytes, &self.sha256)?;
        Ok(bytes)
    }

    fn validate(&self) -> Result<()> {
        catalog::embedded()?.admit(&sha(&self.canonical()?), &self.sha256)?;
        host::validate(&self.grant, &self.sha256, self.bytes()?)
    }

    fn read(path: &OsStr) -> Result<Self> {
        let failed = || {
            issue(
                "input",
                "Use a regular UTF-8 package file up to 8192 bytes or - for stdin.",
            )
        };
        let text = if path == "-" {
            input::read(std::io::stdin().lock(), MAX_PACKAGE).map_err(|_| failed())?
        } else {
            let path = publish::local(path, false).map_err(|_| failed())?;
            publish::read_bounded(&path, MAX_PACKAGE).ok_or_else(failed)?
        };
        // Struct deserialization also accepts positional arrays by default.
        if !text.trim_start().starts_with('{') {
            return Err(invalid());
        }
        serde_json::from_str(&text).map_err(|_| invalid())
    }

    fn summary(&self, digest: &str) -> Value {
        json!({"id":self.id,"version":self.version,"grant":self.grant,
            "sha256":self.sha256,"digest":digest})
    }
}

impl Entry {
    fn summary(&self, policy: &catalog::Catalog) -> Value {
        let mut row = self.package.summary(&self.digest);
        row["enabled"] = json!(self.enabled);
        if let Some(reason) = policy.blocked(&self.digest, &self.package.sha256) {
            row["blocked"] = json!(reason);
        }
        row
    }
}

struct Change<'a> {
    id: &'a str,
    digest: &'a str,
    revision: u64,
}

impl<'a> Change<'a> {
    fn parse(args: &'a [OsString]) -> Result<Self> {
        let [id, d, digest, r, revision] = args else {
            return Err(usage());
        };
        if d != "--digest" || r != "--revision" {
            return Err(usage());
        }
        let id = string(id)?;
        identity(id)?;
        Ok(Self {
            id,
            digest: pin(digest)?,
            revision: number(revision).map_err(|_| usage())?,
        })
    }

    fn open(&self, install: bool) -> Result<Store> {
        let store = Store::open(install && self.revision == 0)?;
        if self.revision != store.revision() {
            return Err(issue(
                "stale",
                "Read wasm list and review the current revision and digests again.",
            ));
        }
        Ok(store)
    }

    fn install(self, package: Package, current: Option<&str>) -> Result<String> {
        if package.id != self.id || sha(&package.canonical()?) != self.digest {
            return Err(mismatch());
        }
        package.validate()?;
        let mut store = self.open(current.is_none())?;
        let entry = Entry {
            package,
            digest: self.digest.to_owned(),
            enabled: false,
        };
        if let Some(previous) = current {
            let old = store.find(self.id, previous)?;
            if version(&entry.package.version)? <= version(&old.package.version)? {
                return Err(issue(
                    "version",
                    "An update requires a higher package version.",
                ));
            }
            *old = entry;
        } else {
            let entries = store.entries();
            if entries.iter().any(|e| e.package.id == self.id) {
                return Err(issue(
                    "installed",
                    "Review the installed package before using update.",
                ));
            }
            if entries.len() >= MAX_INSTALLED {
                return Err(issue(
                    "limit",
                    "Remove an installed metric before adding another.",
                ));
            }
            entries.push(entry);
            entries.sort_by(|a, b| a.package.id.cmp(&b.package.id));
        }
        store.commit()
    }

    fn apply(self, command: &str) -> Result<String> {
        let mut store = self.open(false)?;
        let entry = store.find(self.id, self.digest)?;
        if command == "remove" {
            store.entries().retain(|e| e.package.id != self.id);
        } else {
            let enabled = command == "enable";
            if entry.enabled == enabled {
                return Err(issue("unchanged", "The metric already has this state."));
            }
            if enabled {
                entry.package.validate()?;
            }
            entry.enabled = enabled;
        }
        store.commit()
    }
}

fn mismatch() -> Value {
    issue(
        "digest",
        "Check the reviewed package ID and canonical digest.",
    )
}

fn run(id: &str, digest: &str, grant: &str, args: &[OsString]) -> Result<String> {
    identity(id)?;
    let counts = host::inputs(grant, args).map_err(|err| {
        if err["error"] == "usage" {
            usage()
        } else {
            err
        }
    })?;
    let mut store = Store::open(false)?;
    let entry = store.find(id, digest)?;
    catalog::embedded()?.admit(digest, &entry.package.sha256)?;
    if !entry.enabled {
        return Err(issue(
            "disabled",
            "Review and explicitly enable the installed metric.",
        ));
    }
    let package = &entry.package;
    if package.grant != grant {
        return Err(issue(
            "grant",
            "Use the reviewed package grant and its matching input flags.",
        ));
    }
    let mut result = host::measure(grant, &package.sha256, package.bytes()?, counts)?;
    result["id"] = json!(id);
    result["version"] = json!(package.version);
    result["digest"] = json!(digest);
    Ok(result.to_string())
}

pub(super) fn admit_module(module: &str) -> Result<()> {
    catalog::embedded()?.admit("", module)
}

pub(super) fn dispatch(args: &[OsString]) -> Result<String> {
    if args.iter().any(|arg| arg.len() > 4096) {
        return Err(usage());
    }
    if let [flag, expected, rest @ ..] = args {
        if flag == "--catalog-pin" {
            catalog::verify_pin(pin(expected)?)?;
            let reply = dispatch_inner(rest)?;
            let mut value: Value = serde_json::from_str(&reply).map_err(|_| invalid())?;
            if value.get("packages").is_some() {
                value["catalog"] = catalog::embedded()?.report()?;
                return Ok(value.to_string());
            }
            return Ok(reply);
        }
    }
    dispatch_inner(args)
}

fn dispatch_inner(args: &[OsString]) -> Result<String> {
    match args {
        [cmd, rest @ ..] if cmd == "catalog" => catalog::dispatch(rest),
        [cmd, id, v, file, s, hash, g, grant]
            if cmd == "pack" && s == "--sha256" && g == "--grant" =>
        {
            let path = publish::local(file, false)
                .map_err(|_| issue("input", "Use a regular local Wasm file without links."))?;
            let package = Package {
                schema: 1,
                kind: METRICS.to_owned(),
                id: string(id)?.to_owned(),
                version: string(v)?.to_owned(),
                grant: string(grant)?.to_owned(),
                sha256: pin(hash)?.to_owned(),
                wasm: STANDARD.encode(host::read(path.as_os_str())?),
            };
            package.validate()?;
            package.canonical()
        }
        [cmd, file] if cmd == "check" => {
            let package = Package::read(file)?;
            package.validate()?;
            let mut report = package.summary(&sha(&package.canonical()?));
            report["apiVersion"] = json!(1);
            Ok(report.to_string())
        }
        [cmd] if cmd == "list" => Store::open(false)?.snapshot(),
        [cmd, path, rest @ ..] if cmd == "install" => {
            Change::parse(rest)?.install(Package::read(path)?, None)
        }
        [cmd, path, rest @ .., c, old] if cmd == "update" && c == "--current" => {
            let change = Change::parse(rest)?;
            let previous = pin(old)?;
            change.install(Package::read(path)?, Some(previous))
        }
        [cmd, rest @ ..] if matches!(cmd.to_str(), Some("enable" | "disable" | "remove")) => {
            Change::parse(rest)?.apply(string(cmd)?)
        }
        [cmd, id, d, digest, g, grant, rest @ ..]
            if cmd == "run" && d == "--digest" && g == "--grant" =>
        {
            run(string(id)?, pin(digest)?, string(grant)?, rest)
        }
        _ => Err(usage()),
    }
}
