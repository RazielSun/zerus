//! The local owner may copy an exact board assignment into native Teams
//! and separately share a minimal status snapshot back. Packages, credentials
//! and background schedulers never acquire the native reader or writer.
use super::{board, Error, Packages, Result, MAX_REVISION};
use crate::desktop_service::team_person_actions::{self, TaskReview};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::Path;
use tauri::{Manager, State};
use zerus_client_core::{desktop::team_person_actions as wire, text::Text};
use zerus_extension_contract::board::{engine, uuid, Request, WORKSPACE};

mod ledger;
mod progress;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Source {
    id: String,
    digest: String,
    package_revision: u64,
    epoch: String,
    revision: u64,
    task: String,
    member_id: String,
    attempt: u32,
    stage: u32,
    round: u32,
    #[serde(default)]
    project: String,
    #[serde(default)]
    team: String,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Status {
    Queued,
    Created,
    Refused,
    Unknown,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct Record {
    installation: String,
    source: Source,
    title: String,
    original: wire::TaskOriginal,
    status: Status,
}

impl Source {
    // All reads start from the native owner entry point. Never accept a
    // renderer-supplied title, credential, service, workflow or native request ID.
    fn request(&self) -> Result<Request> {
        if !(1..=MAX_REVISION).contains(&self.package_revision)
            || !(1..=MAX_REVISION).contains(&self.revision)
            || !(1..=12).contains(&self.stage)
            || !(1..=8).contains(&self.round)
            || self.attempt == 0
            || !uuid(&self.member_id)
            || !engine::task_id(&self.task)
            || self.id.len() > zerus_extension_contract::MAX_ID_BYTES
            || self.digest.len() != 64
            || self.epoch.len() != 64
        {
            return Err(Error::Invalid);
        }
        Request::parse(
            &json!({"api":WORKSPACE,"action":"plan","id":self.id,
            "digest":self.digest,"packageRevision":self.package_revision,"epoch":self.epoch})
            .to_string(),
        )
        .map_err(|_| Error::Invalid)
    }

    fn draft(&self, title: &str, request_id: &str) -> wire::TaskDraft {
        wire::TaskDraft {
            request_id: request_id.to_owned(),
            team: self.team.clone(),
            action: wire::Action::NewTask {
                project: self.project.clone(),
                title: title.to_owned(),
                backlog: false,
                role: None,
                pipeline: None,
            },
        }
    }

    fn context(&self) -> Vec<Text> {
        vec![
            zerus_client_core::text!("From %1, task %2, stage %3, attempt %4.",
                self.id.as_str(), self.task.as_str(), i64::from(self.stage), i64::from(self.attempt)),
            zerus_client_core::text!("Board member %1. The native team chooses its own assignee. The board remains unchanged.", self.member_id.as_str())
        ]
    }
}

impl Record {
    fn valid(&self) -> bool {
        uuid(&self.installation)
            && self.source.request().is_ok()
            && self.original.valid()
            && valid_title(&self.source.task, &self.title)
            && self
                .source
                .draft(&self.title, &self.original.plan.request_id)
                .matches_plan(&self.original.plan)
    }
    // Never return the private original, installation key or intent to the renderer.
    fn public(&self) -> Value {
        json!({"requestId":self.original.plan.request_id,"source":self.source,"title":self.title,"status":self.status})
    }
}

fn valid_title(task: &str, title: &str) -> bool {
    title.len() <= 512
        && (engine::Command::Create {
            task: task.to_owned(),
            title: title.to_owned(),
            depends_on: vec![],
        })
        .validate()
        .is_ok()
}

struct Assignment {
    installation: String,
    title: String,
    prior: Option<Record>,
}

// Inspect once before the dialog, then again at the sole durable offer.
// The package writer lock serializes the whole final read and reservation
// with CLI, scheduler and package changes, including disable and removal.
fn inspect<T>(
    packages: &Packages,
    source: &Source,
    f: impl FnOnce(&Path, Assignment) -> Result<T>,
) -> Result<T> {
    let request = source.request()?;
    packages.with_board(|dir, snapshot| {
        let reply = board::execute(&request, dir, snapshot, true)?;
        if reply["protected"] != true
            || reply["role"] != "owner"
            || reply["actor"] != "owner"
            || reply["epoch"] != source.epoch
            || reply["revision"] != source.revision
        {
            return Err(Error::Stale);
        }
        let row = reply["plan"]["tasks"]
            .as_array()
            .and_then(|tasks| tasks.iter().find(|t| t["id"] == source.task))
            .ok_or(Error::Stale)?;
        if row["status"] != "assigned"
            || row["role"] != "developer"
            || row["memberId"] != source.member_id
            || row["attempt"] != source.attempt
            || row["round"] != source.round
            || row["stage"] != source.stage
        {
            return Err(Error::Stale);
        }
        let title = row["title"].as_str().ok_or(Error::Storage)?.to_owned();
        if !valid_title(&source.task, &title) {
            return Err(Error::Limit);
        }
        let key = snapshot
            .packages
            .iter()
            .find(|p| p.manifest.id() == source.id)
            .and_then(|p| p.board_key.as_deref())
            .ok_or(Error::Storage)?;
        let prior = ledger::find(dir, key, &source.task, source.attempt)?;
        if let Some(witness) = board::handoff_witness(dir, key, &source.task, source.attempt, None)?
        {
            if prior.as_ref().map(|r| &r.original.plan.request_id) != Some(&witness) {
                return Err(Error::Storage);
            }
        }
        f(
            dir,
            Assignment {
                installation: key.to_owned(),
                title,
                prior,
            },
        )
    })
}

fn admit(packages: &Packages, record: &Record) -> Result<()> {
    if !record.valid() || record.status != Status::Unknown {
        return Err(Error::Invalid);
    }
    let source = &record.source;
    inspect(packages, source, |dir, active| {
        if active.installation != record.installation || active.title != record.title {
            return Err(Error::Stale);
        }
        if active.prior.is_some() {
            return Err(Error::Conflict);
        }
        ledger::reserve(dir, record)?;
        // A failure between the two commits spends the slot conservatively.
        // Neither partial persistence nor checking a receipt admits a send.
        board::handoff_witness(
            dir,
            &active.installation,
            &source.task,
            source.attempt,
            Some(&record.original.plan.request_id),
        )?;
        Ok(())
    })
}

#[derive(Deserialize)]
#[serde(
    tag = "op",
    rename_all = "lowercase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub(crate) enum Operation {
    Send {
        source: Source,
    },
    Lookup {
        source: Source,
    },
    History {
        before: Option<u64>,
    },
    Check {
        request_id: String,
    },
    Work {
        request_id: String,
    },
    Share {
        source: Source,
        request_id: String,
        fingerprint: String,
    },
}

fn code(error: Error) -> String {
    match error {
        Error::Stale | Error::Permissions | Error::Incompatible => "stale",
        Error::Busy => "busy",
        Error::Limit => "invalidTitle",
        Error::Invalid => "invalid",
        Error::Conflict => "conflict",
        _ => "storage",
    }
    .into()
}

// The native reader already checks the exact request, person, project,
// Task UUID and team. A task may exist even when intake failed.
fn classified(reply: &serde_json::Map<String, Value>) -> Status {
    match reply
        .get("team")
        .and_then(|v| v.get("queued"))
        .and_then(Value::as_bool)
    {
        Some(true) => Status::Queued,
        Some(false) => Status::Created,
        None => Status::Unknown,
    }
}

fn complete(dir: &Path, record: Record, status: Status) -> Result<Value> {
    if status == Status::Unknown {
        // A parallel status read may already have settled this entry.
        return Ok(ledger::get(dir, &record.original.plan.request_id)?.public());
    }
    ledger::settle(dir, &record, status)?;
    Ok(Record { status, ..record }.public())
}

fn history(dir: &Path, before: Option<u64>) -> Result<Value> {
    let (page, next) = ledger::list(dir, before)?;
    let mut reply = json!({"items":page.iter().map(Record::public).collect::<Vec<_>>()});
    if let Some(cursor) = next {
        reply["next"] = json!(cursor);
    }
    Ok(reply)
}

fn operate(
    packages: &Packages,
    app: &tauri::AppHandle,
    request: Operation,
) -> std::result::Result<Value, String> {
    let dir = packages.live_directory().map_err(code)?;
    let (source, assignment, existing) = match request {
        Operation::History { before } => return history(dir, before).map_err(code),
        Operation::Work { request_id } => {
            return progress::check(dir, app, &request_id);
        }
        Operation::Share {
            source,
            request_id,
            fingerprint,
        } => {
            return progress::share(packages, app, &source, &request_id, &fingerprint);
        }
        Operation::Lookup { source } => {
            if !source.project.is_empty() || !source.team.is_empty() {
                return Err(code(Error::Invalid));
            }
            return inspect(packages, &source, |_, row| {
                Ok(row.prior.map_or(Value::Null, |r| r.public()))
            })
            .map_err(code);
        }
        Operation::Check { request_id } => {
            let record = ledger::get(dir, &request_id).map_err(code)?;
            if record.status != Status::Unknown {
                return Ok(record.public());
            }
            (record.source.clone(), None, Some(record))
        }
        Operation::Send { source } => {
            let row = inspect(packages, &source, |_, row| Ok(row)).map_err(code)?;
            if let Some(record) = row.prior {
                return if record.source == source {
                    Ok(record.public())
                } else {
                    Err(code(Error::Conflict))
                };
            }
            (source, Some(row), None)
        }
    };
    let actions = app.state::<crate::teams::Teams>().native_actions();
    let service = app.state::<crate::commands::AppState>().desktop_service();
    let (draft, original, mode) = if let Some(row) = &assignment {
        let draft = source.draft(&row.title, &uuid::Uuid::new_v4().to_string());
        if !draft.valid() {
            return Err(code(Error::Invalid));
        }
        (draft, None, TaskReview::Board(source.context()))
    } else {
        let record = existing.as_ref().ok_or("storage")?;
        (
            source.draft(&record.title, &record.original.plan.request_id),
            Some(record.original.clone()),
            TaskReview::Check,
        )
    };
    let mut saved = existing;
    let result =
        team_person_actions::run_task(app, service, &actions, &draft, original, mode, |original| {
            let row = assignment.as_ref().ok_or("storage")?;
            let record = Record {
                original: original.clone(),
                installation: row.installation.clone(),
                source: source.clone(),
                title: row.title.clone(),
                status: Status::Unknown,
            };
            admit(packages, &record).map_err(code)?;
            saved = Some(record);
            Ok(())
        });
    let outcome = match result {
        Ok(reply) => classified(&reply),
        Err(error) if saved.is_none() => return Err(error.message),
        Err(error) if error.closed_without_task => Status::Refused,
        Err(_) => Status::Unknown,
    };
    complete(dir, saved.ok_or("storage")?, outcome).map_err(code)
}

// No CLI dispatcher, extension job, provider or replay profile has this path.
#[tauri::command]
pub(crate) async fn extension_team_handoff(
    window: tauri::Webview,
    identity: State<'_, crate::identity::Identity>,
    packages: State<'_, Packages>,
    state: State<'_, crate::task_details::TaskWrites>,
    request: Operation,
) -> std::result::Result<Value, String> {
    if window.label() != crate::MAIN_WINDOW
        || !identity.is_switch()
        || crate::actions::blocked()
        || std::env::var_os("ZERUS_CLIENT_REPLAY").is_some_and(|s| !s.is_empty())
    {
        return Err("unavailable".into());
    }
    let permit = super::WORK.try_acquire().map_err(|_| "busy")?;
    let write = matches!(request, Operation::Send { .. } | Operation::Share { .. })
        .then(|| state.begin())
        .transpose()
        .map_err(|_| "busy")?;
    let packages = packages.inner().clone();
    let app = window.app_handle().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let (_permit, _write) = (permit, write);
        operate(&packages, &app, request)
    })
    .await
    .map_err(|_| "storage".to_owned())?
}

#[cfg(test)]
fn test_record() -> Record {
    let id = || uuid::Uuid::new_v4().to_string();
    let source = Source {
        id: "ember.studio".into(),
        digest: "d".repeat(64),
        epoch: "a".repeat(64),
        package_revision: 2,
        revision: 5,
        task: "release".into(),
        member_id: id(),
        stage: 1,
        attempt: 1,
        round: 1,
        project: "workshop".into(),
        team: id(),
    };
    let title = "Check the release";
    let plan = source.draft(title, &id()).plan(3).unwrap();
    let intent = wire::Intent {
        scope: zerus_client_core::desktop::creation_clone::Scope {
            configuration: "b".repeat(64),
            service_epoch: id(),
        },
        machine: id(),
        store: wire::StoreBinding::Existing {
            fingerprint: "a".repeat(64),
        },
        facts: "c".repeat(64),
        request: "e".repeat(64),
        plan: plan.reference().unwrap(),
    };
    Record {
        installation: id(),
        source,
        title: title.into(),
        original: wire::TaskOriginal { plan, intent },
        status: Status::Unknown,
    }
}

#[cfg(test)]
mod tests;
