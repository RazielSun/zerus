//! An extension contributes a place for a board. Only host UI and the local
//! desktop protocol can operate on its records. Nothing is sent to a provider.
use super::{background, Error, Manifest, Packages, Result, Snapshot, MAX_REVISION};

use serde_json::{json, Value};
use std::path::Path;
use tauri::State;

mod auth;
mod database;
mod engine;
mod jobs;
mod shared;
pub(super) use database::ensure_removable;
pub(super) use database::handoff_witness;
pub(super) use database::provision;
pub(super) use shared::{share_result, TeamResult};
#[cfg(test)]
mod tests;

pub(super) use zerus_extension_contract::board::uuid;
use zerus_extension_contract::board::{Action, Binding, Request, SESSION, WORKSPACE};

pub(super) fn contributed(manifest: &Manifest) -> bool {
    manifest
        .contributions()
        .iter()
        .any(|c| matches!(c.query.as_str(), WORKSPACE | SESSION))
}

#[tauri::command]
pub async fn extension_board(
    window: tauri::Webview,
    identity: State<'_, crate::identity::Identity>,
    packages: State<'_, Packages>,
    text: String,
) -> Result<Value> {
    if window.label() != crate::MAIN_WINDOW
        || !identity.is_switch()
        || std::env::var_os("ZERUS_CLIENT_REPLAY").is_some_and(|s| !s.is_empty())
    {
        return Err(Error::Permissions);
    }
    let packages = packages.inner().clone();
    background(move || packages.board_request(&text, true)).await
}

pub(super) fn execute(
    req: &Request,
    dir: &Path,
    snapshot: &Snapshot,
    window: bool,
) -> Result<Value> {
    if req.package_revision != snapshot.revision {
        return Err(Error::Stale);
    }
    let item = snapshot
        .packages
        .iter()
        .find(|p| p.manifest.id() == req.id && p.digest == req.digest)
        .ok_or(Error::Stale)?;
    // Do not accept delegated access if this version no longer provides
    // the workspace where the owner can inspect and revoke grants.
    if (req.token.is_some() || matches!(req.action, Action::Job | Action::Jobs))
        && !item
            .manifest
            .contributions()
            .iter()
            .any(|c| c.query == WORKSPACE)
    {
        return Err(Error::Permissions);
    }
    if !item.enabled
        || snapshot.blocked(&item.manifest, &item.digest)
        || !item
            .manifest
            .contributions()
            .iter()
            .any(|c| c.query == req.api)
    {
        return Err(Error::Permissions);
    }
    item.manifest.validate()?;
    let key = item
        .board_key
        .as_deref()
        .filter(|s| uuid(s))
        .ok_or(Error::Storage)?;
    let mut reply = json!({"apiVersion":1,"kind":"zerus-board","id":req.id,"api":req.api,"packageRevision":req.package_revision,
            "digest":req.digest,"action":req.action});
    if let Some(binding) = &req.binding {
        reply["binding"] = json!(binding)
    }
    if let Some(task) = &req.task {
        reply["task"] = json!(task)
    }
    if let Some(id) = &req.request_id {
        reply["requestId"] = json!(id)
    }
    // Both surfaces share a single policy, including when a task is
    // created on the session tab. The caller cannot supply this policy.
    let workflow = item
        .manifest
        .contributions()
        .iter()
        .find_map(|c| c.workflow.as_ref());
    let engine = item
        .manifest
        .contributions()
        .iter()
        .find_map(|c| c.engine.as_ref());
    database::exchange(dir, key, req, &mut reply, window, workflow, engine)?;
    Ok(reply)
}

// A background pass is admitted under the same package lock as a normal
// request. Even if more than one desktop process wakes, SQLite records a
// single checkpoint per revision and no external effect can escape it.
pub(super) fn pump(dir: &Path, snapshot: &Snapshot, id: &str) -> Result<bool> {
    let item = snapshot
        .packages
        .iter()
        .find(|p| p.manifest.id() == id)
        .ok_or(Error::Stale)?;
    if !item.enabled || snapshot.blocked(&item.manifest, &item.digest) {
        return Err(Error::Permissions);
    }
    item.manifest.validate()?;
    let policy = item
        .manifest
        .contributions()
        .iter()
        .find_map(|c| c.workflow.as_ref().zip(c.engine.as_ref()))
        .ok_or(Error::Permissions)?;
    let key = item
        .board_key
        .as_deref()
        .filter(|s| uuid(s))
        .ok_or(Error::Storage)?;
    let mut db = database::database(dir, key, false)?;
    engine::pump(&mut db, snapshot.revision, &item.digest, policy)
}
