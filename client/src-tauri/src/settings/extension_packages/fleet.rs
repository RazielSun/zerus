//! Read-only comparison. Never resolve a device label as a host or a path.
//! The only file write uses the native export picker and a fresh local read.
use super::{operation::incident_reply, Packages};
use serde::Deserialize;
use serde_json::{json, Value};
use std::time::{SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, State};
use tokio::sync::Semaphore;
use zerus_client_core::extension_fleet::{self as fleet, MAX_FLEET_BYTES, MAX_PROFILE_BYTES};
use zerus_extension_contract::{incidents::verified_at, valid_publisher_key};

static REPORT: Semaphore = Semaphore::const_new(1);
type Result<T> = std::result::Result<T, &'static str>;

fn now() -> Result<u64> {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .map_err(|_| "clock")
}

fn capture(store: &Packages, device: &str, at: u64) -> Result<Value> {
    if !fleet::label(device) {
        return Err("usage");
    }
    let status =
        incident_reply(store.read().map_err(|_| "storage")?, "status").map_err(|_| "storage")?;
    fleet::snapshot(status, device, at, valid_publisher_key, verified_at)
}

fn export(store: &Packages, device: &str, at: u64, revision: u64) -> Result<Vec<u8>> {
    let value = capture(store, device, at)?;
    if value["inventory"]["revision"] != revision {
        return Err("stale");
    }
    serde_json::to_vec(&value).map_err(|_| "storage")
}

#[tauri::command]
pub async fn save_extension_fleet_snapshot(
    app: AppHandle,
    packages: State<'_, Packages>,
    device: String,
    revision: u64,
) -> std::result::Result<bool, String> {
    let store = packages.inner().clone();
    let at = now()?;
    super::super::profile_export::save(app, "zerus-device.json", move || {
        export(&store, &device, at, revision)
    })
    .await
}

#[derive(Deserialize)]
struct Identity {
    device: String,
}

// Preserve each untrusted document exactly, including duplicate fields.
// The shared reader validates the full snapshot and marks bad rows as held.
// Only a supplied roster can describe offline devices or trusted key pins.
fn roster(mut files: Vec<String>) -> Result<String> {
    if files.is_empty()
        || files.len() > 256
        || files.iter().map(String::len).sum::<usize>() > MAX_FLEET_BYTES
    {
        return Err("input");
    }
    if files.len() == 1 && serde_json::from_str::<Identity>(&files[0]).is_err() {
        return Ok(files.remove(0));
    }
    let mut rows = Vec::with_capacity(files.len());
    for text in &files {
        if text.len() > 64 << 10 || !text.trim_start().starts_with('{') {
            return Err("input");
        }
        let id = serde_json::from_str::<Identity>(text).map_err(|_| "fleet")?;
        if !fleet::label(&id.device) {
            return Err("fleet");
        }
        // Only ASCII labels are permitted. Deserializing Identity checked
        // that text is a single well-formed JSON object with no trailing data.
        rows.push(format!(
            r#"{{"device":"{}","group":"imported","client":"desktop","snapshot":{text}}}"#,
            id.device
        ));
    }
    Ok(format!(
        r#"{{"schema":1,"maxAgeSeconds":3600,"devices":[{}]}}"#,
        rows.join(",")
    ))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Comparison {
    profile: String,
    files: Option<Vec<String>>,
    page: usize,
    pin: Option<String>,
    group: Option<String>,
}

fn compare(store: &Packages, request: Comparison) -> Result<Value> {
    let at = now()?;
    let data = match request.files {
        Some(files) => roster(files)?,
        None => {
            if request.page != 1 || request.pin.is_some() || request.group.is_some() {
                return Err("usage");
            }
            let snapshot = capture(store, "local", at)?;
            json!({"schema":1,"maxAgeSeconds":3600,"devices":[
                {"device":"local","group":"local","client":"desktop","snapshot":snapshot}
            ]})
            .to_string()
        }
    };
    fleet::report_with_groups(
        &request.profile,
        &data,
        request.group.as_deref(),
        request.page,
        request.pin.as_deref(),
        at,
        valid_publisher_key,
    )
}

#[tauri::command]
pub async fn extension_fleet_report(
    packages: State<'_, Packages>,
    request: Comparison,
) -> Result<Value> {
    if request.profile.len() > MAX_PROFILE_BYTES
        || request.group.as_ref().is_some_and(|s| s.len() > 40)
        || request.pin.as_ref().is_some_and(|s| s.len() != 64)
    {
        return Err("input");
    }
    let store = packages.inner().clone();
    let permit = REPORT.try_acquire().map_err(|_| "busy")?;
    tauri::async_runtime::spawn_blocking(move || {
        let _permit = permit;
        compare(&store, request)
    })
    .await
    .map_err(|_| "storage")?
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    const PROFILE: &str = include_str!("../../../../src/extensions/examples/profiles/studio.json");
    const ITEM: &str = include_str!("../../../../src/extensions/examples/inspector.json");

    fn request(files: Option<Vec<String>>) -> Comparison {
        Comparison {
            profile: PROFILE.to_owned(),
            files,
            page: 1,
            pin: None,
            group: None,
        }
    }

    #[test]
    fn local_review_exports_only_the_selected_revision_and_uses_cli_results() {
        let home = TempDir::new().unwrap();
        let store = Packages::new(home.path(), false);
        let empty = compare(&store, request(None)).unwrap();
        assert_eq!(empty["pageReview"]["missing"], 2);
        let at = now().unwrap();
        let before = export(&store, "desk", at, 0).unwrap();
        let preview = zerus_extension_contract::Preview::parse(ITEM).unwrap();
        let change = json!({"revision":0,"id":"studio.inspector","action":"install","digest":preview.digest,"text":ITEM});
        store
            .change(serde_json::from_value(change).unwrap())
            .unwrap();
        assert_eq!(export(&store, "desk", at, 0).unwrap_err(), "stale");
        assert_eq!(export(&store, "bad/name", at, 1).unwrap_err(), "usage");
        let text = String::from_utf8(export(&store, "desk", now().unwrap(), 1).unwrap()).unwrap();
        assert!(!text.contains("contributes") && !text.contains("manifest"));
        let row = compare(&store, request(Some(vec![text.clone()]))).unwrap();
        assert_eq!(row["devices"][0]["device"], "desk");
        assert_eq!(row["pageReview"]["disabled"], 1);
        assert_eq!(row["pageReview"]["missing"], 1);
        assert_eq!(
            compare(
                &store,
                request(Some(vec![String::from_utf8(before).unwrap(), text]))
            )
            .unwrap_err(),
            "fleet"
        );
        assert_eq!(store.read().unwrap().revision, 1);
    }

    #[test]
    fn imported_reports_keep_offline_rows_and_never_look_up_a_local_package() {
        let home = TempDir::new().unwrap();
        let store = Packages::new(&home.path().join("absent"), false);
        let rows: Vec<_> = (0..17)
            .map(|id| {
                json!({"device":format!("desk-{id}"),"client":"desktop",
            "group":if id<16 {"first"} else {"later"}})
            })
            .collect();
        let file = json!({"schema":1,"maxAgeSeconds":1800,"devices":rows}).to_string();
        let mut req = request(Some(vec![file]));
        let first = compare(&store, request(req.files.clone())).unwrap();
        assert_eq!(first["pageCounts"]["hold"], 16);
        assert_eq!(first["groups"], json!({"first":16,"later":1}));
        req.page = 2;
        req.pin = Some(first["sha256"].as_str().unwrap().into());
        let next = compare(&store, req).unwrap();
        assert_eq!(next["devices"][0]["reason"], "unavailable");
        assert!(!home.path().join("absent").exists());
    }

    #[test]
    fn direct_import_preserves_unknown_flags_and_rejects_mixed_or_oversized_files() {
        let home = TempDir::new().unwrap();
        let store = Packages::new(home.path(), false);
        let raw = r#"{"device":"desk","apiVersion":1,"apiVersion":1,"incidents":null,"capturedAt":1,"inventory":{"apiVersion":1,"revision":0,"packages":[]}}"#;
        let result = compare(&store, request(Some(vec![raw.into()]))).unwrap();
        assert_eq!(
            result["devices"][0]["reason"],
            "invalidOrUnsupportedSnapshot"
        );
        assert_eq!(roster(vec![raw.into(), "{}".into()]).unwrap_err(), "fleet");
        assert!(roster(vec![raw.into(); 257]).is_err());
        assert!(roster(vec!["x".repeat(MAX_FLEET_BYTES + 1)]).is_err());
        assert!(roster(vec![format!("{raw},{{}}"), raw.into()]).is_err());
    }
}
