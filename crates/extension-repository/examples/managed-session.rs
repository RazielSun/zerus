//! Exercise the same native HTTPS verification in a disposable profile.
use serde::Deserialize;
use serde_json::{json, Value};
use std::io::{self, Read};
use std::path::Path;
use zerus_extension_repository::{managed, Result, Saved};

#[derive(Deserialize)]
#[serde(
    tag = "action",
    rename_all = "lowercase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
enum Request {
    Status,
    Check {
        current: Option<Saved>,
        fingerprint: String,
        mirror_id: String,
    },
    Apply {
        current: Option<Saved>,
        fingerprint: String,
        mirror_id: String,
        edition: u32,
        digest: String,
        review_id: String,
    },
    Recheck {
        source: String,
        mirror_id: String,
        revision: String,
    },
    Open {
        current: Saved,
        mirror_id: String,
    },
    Forget {
        current: Saved,
    },
}

fn perform(home: &Path, request: Request) -> Result<Value> {
    let store = home.join("managed-source");
    Ok(match request {
        Request::Status => json!(managed::status(home, &store)?),
        Request::Check {
            current,
            fingerprint,
            mirror_id,
        } => json!(managed::check(
            home,
            &store,
            current.as_ref(),
            &fingerprint,
            &mirror_id
        )?),
        Request::Apply {
            current,
            fingerprint,
            mirror_id,
            edition,
            digest,
            review_id,
        } => json!(managed::apply(
            home,
            &store,
            current.as_ref(),
            &fingerprint,
            &mirror_id,
            managed::Approval {
                edition,
                digest: &digest,
                review_id: &review_id
            }
        )?),
        Request::Recheck {
            source,
            mirror_id,
            revision,
        } => json!(managed::recheck(
            home, &store, &source, &mirror_id, &revision
        )?),
        Request::Open { current, mirror_id } => {
            json!(managed::open(home, &store, &current, &mirror_id)?)
        }
        Request::Forget { current } => {
            managed::forget(&store, &current)?;
            Value::Null
        }
    })
}

fn main() {
    let home = std::env::args_os().nth(1).expect("fixture home");
    let mut buffer = vec![];
    io::stdin()
        .lock()
        .take(4097)
        .read_to_end(&mut buffer)
        .unwrap();
    assert!(buffer.len() <= 4096);
    let response = perform(
        Path::new(&home),
        serde_json::from_slice(&buffer).expect("invalid request"),
    );
    println!(
        "{}",
        response.unwrap_or_else(|error| json!({"error":error}))
    );
}
