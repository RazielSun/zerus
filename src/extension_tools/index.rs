//! A pinned root is the cursor. Only its hashes can select a cached page.
//! Index authority never replaces an independently pinned publisher.
use super::{
    delivery::{hex, issue, number, sha, signature, string, Result},
    publish,
};
use serde_json::{json, Value};
use std::ffi::{OsStr, OsString};
use std::time::{SystemTime, UNIX_EPOCH};
use zerus_extension_contract::{
    verify_index, verify_index_history, CatalogCheckpoint, ExtensionIndex, MAX_INDEX_BYTES,
};

const HELP: &str = "hgs extension index sign ROOT --key PUB --expect-sha256 SHA --signer ABS
hgs extension index verify FILE PUB [LAST_SEQUENCE LAST_SHA]
hgs extension index prior FILE PUB SEQUENCE SHA      recover a trusted history only
hgs extension index page FILE PUB SEQUENCE SHA offers|withdrawals|history PAGE

Sign an unsigned root with a trusted, separate index signer. Pin its exact input file.
Verify an initial signed root (sequence 1), a pinned root or its immediate successor.
Keep the verified sequence and file SHA-256 together. A page requires this exact pin.
Pages start at 1, with 16 entries per page. Store pages beside FILE in pages/SHA.json.
Obtain the index public key and first checkpoint independently. Always verify publisher
signatures separately before installation. See hgs guide extension-index.";

fn invalid() -> Value {
    issue(
        "invalid",
        "Check the index schema, sequence, validity window, key and trusted checkpoint.",
    )
}

fn usage() -> Value {
    issue(
        "usage",
        "See hgs extension index --help for the required pins.",
    )
}

fn read(path: &OsStr) -> Result<String> {
    publish::read(&publish::local(path, false)?)
        .ok_or_else(|| issue("input", "Use a bounded, regular UTF-8 file without links."))
}

fn now() -> Result<u64> {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .map_err(|_| invalid())
}

fn checkpoint(sequence: &OsStr, digest: &OsStr) -> Result<CatalogCheckpoint> {
    let digest = string(digest)?;
    if !hex(digest, 64) {
        return Err(usage());
    }
    let mut sha256 = [0; 32];
    hex::decode_to_slice(digest, &mut sha256).map_err(|_| usage())?;
    Ok(CatalogCheckpoint {
        sequence: number(sequence)?,
        sha256,
    })
}

fn sign(path: &OsStr, key: &OsStr, pin: &OsStr, signer: &OsStr) -> Result<String> {
    let raw = read(path)?;
    if sha(&raw) != string(pin)? {
        return Err(issue("digest_mismatch", "The reviewed index root changed."));
    }
    let key = string(key)?;
    let index = ExtensionIndex::parse(&raw).map_err(|_| invalid())?;
    if !index.is_current(now()?) {
        return Err(invalid());
    }
    let payload = index.signing_bytes(key).map_err(|_| invalid())?;
    let sig = signature(signer, payload)?;
    let bytes = index.seal(key, &sig).map_err(|_| {
        issue(
            "signature",
            "The signer was invoked. Verify its log and the index public key before retrying.",
        )
    })?;
    if !index.is_current(now()?) || bytes.len() >= MAX_INDEX_BYTES {
        return Err(issue(
            "unknown",
            "The helper signed but the result cannot be published. Check its log.",
        ));
    }
    String::from_utf8(bytes).map_err(|_| invalid())
}

pub(super) fn run(args: &[OsString]) -> Result<String> {
    if args.iter().any(|arg| arg.len() > 4096) {
        return Err(usage());
    }
    let (file, key, prior, page) = match args {
        [cmd] if cmd == "--help" || cmd == "-h" => return Ok(HELP.to_owned()),
        [cmd, root, k, key, h, pin, s, signer]
            if cmd == "sign" && k == "--key" && h == "--expect-sha256" && s == "--signer" =>
        {
            return sign(root, key, pin, signer)
        }
        [cmd, file, key] if cmd == "verify" => (file, key, None, None),
        [cmd, file, key, seq, hash] if cmd == "prior" => {
            let raw = read(file)?;
            let index = verify_index_history(&raw, string(key)?, checkpoint(seq, hash)?)
                .map_err(|_| invalid())?;
            let root: Value = serde_json::from_str(index.json()).map_err(|_| invalid())?;
            return Ok(
                json!({"apiVersion":1,"historyOnly":true,"index":root,"sha256":sha(&raw)})
                    .to_string(),
            );
        }
        [cmd, file, key, seq, hash] if cmd == "verify" => {
            (file, key, Some(checkpoint(seq, hash)?), None)
        }
        [cmd, file, key, seq, hash, group, n] if cmd == "page" => {
            let group = string(group)?;
            let n: u32 = number(n)?;
            if !matches!(group, "offers" | "withdrawals" | "history") || n == 0 {
                return Err(usage());
            }
            (file, key, Some(checkpoint(seq, hash)?), Some((group, n)))
        }
        _ => return Err(usage()),
    };
    let raw = read(file)?;
    let index = verify_index(&raw, string(key)?, now()?, prior).map_err(|_| invalid())?;
    let root: Value = serde_json::from_str(index.json()).map_err(|_| invalid())?;
    let hash = sha(&raw);
    let Some((group, n)) = page else {
        return Ok(json!({"apiVersion":1,"index":root,"sha256":hash}).to_string());
    };
    if prior.is_none_or(|pin| pin.sequence != index.sequence() || hex::encode(pin.sha256) != hash) {
        return Err(issue(
            "stale",
            "Open the exact snapshot for this page, or start a new view.",
        ));
    }
    let digest = index.page_sha256(group, n).map_err(|_| usage())?;
    let dir = std::path::Path::new(file).parent().ok_or_else(usage)?;
    let path = dir.join("pages").join(format!("{digest}.json"));
    let bytes = read(path.as_os_str())?;
    index.verify_page(group, n, bytes.as_bytes()).map_err(|_| {
        issue(
            "page",
            "The page differs from the signed snapshot. Restore the exact cached file.",
        )
    })?;
    let data: Value = serde_json::from_str(&bytes).map_err(|_| invalid())?;
    let next = if n as usize == root[group]["pages"].as_array().ok_or_else(invalid)?.len() {
        None
    } else {
        Some(n + 1)
    };
    let publishers: Vec<_> = root["publishers"]
        .as_array()
        .ok_or_else(invalid)?
        .iter()
        .filter(|publisher| {
            data["items"].as_array().is_some_and(|rows| {
                rows.iter().any(|row| {
                    row["id"]
                        .as_str()
                        .and_then(|id| id.split_once('.'))
                        .is_some_and(|(ns, _)| publisher["namespace"] == ns)
                })
            })
        })
        .collect();
    let notices: Vec<_> = publishers
        .iter()
        .filter_map(|row| {
            let (code, message) = match row["status"].as_str()? {
                "retired" => (
                    "supportEnded",
                    "This publisher has ended support. Keep the listing for reference only.",
                ),
                "frozen" => (
                    "publisherFrozen",
                    "This publisher is suspended. Do not install or update from this listing.",
                ),
                _ => return None,
            };
            Some(json!({"namespace":row["namespace"],"code":code,"message":message}))
        })
        .collect();
    Ok(
        json!({"apiVersion":1,"sha256":hash,"sequence":index.sequence(),"page":n,"next":next,
        "kind":group,"items":data["items"],"total":root[group]["count"],"publishers":publishers,"notices":notices})
        .to_string(),
    )
}
