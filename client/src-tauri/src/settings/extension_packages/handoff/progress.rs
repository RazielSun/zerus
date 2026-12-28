//! Receipt-only access for the local owner. Showing work never publishes
//! it. A separate native review can copy a dated observation to the exact
//! source assignment, without granting the board a native capability.
use super::*;
use wire::{WorkSnapshot, WorkState};
use zerus_client_core::{desktop::team_confirmation::Prompt, text};

type Response<T> = std::result::Result<T, String>;

fn queued(dir: &Path, id: &str) -> Result<Record> {
    let record = ledger::get(dir, id)?;
    if record.status != Status::Queued {
        return Err(Error::Stale);
    }
    Ok(record)
}

fn read(app: &tauri::AppHandle, record: &Record) -> Response<WorkSnapshot> {
    let service = app.state::<crate::commands::AppState>().desktop_service();
    team_person_actions::read_work(service, &record.original).ok_or("unavailable".into())
}

pub(super) fn display(dir: &Path, record: &Record, work: &WorkSnapshot) -> Result<Value> {
    let changed = ledger::observe(dir, record, work)?;
    let mut result = json!({
        "requestId":work.task, "revision":work.revision, "node":work.node,
        "generation":work.generation, "state":work.state, "archived":work.archived,
        "report":!changed && work.report, "changed":changed,
        "fingerprint": wire::digest(work).ok_or(Error::Storage)?
    });
    if !changed && work.worker.is_some() {
        result["worker"] = json!(work.worker);
    }
    Ok(result)
}

pub(super) fn check(dir: &Path, app: &tauri::AppHandle, id: &str) -> Response<Value> {
    let record = queued(dir, id).map_err(code)?;
    display(dir, &record, &read(app, &record)?).map_err(code)
}

fn review(record: &Record, work: &WorkSnapshot) -> Prompt {
    let s = &record.source;
    // The title already passed the single-line board validator. Escape the
    // localized quote delimiters so its end is clear in the system dialog.
    let title = record
        .title
        .replace(['“', '”', '«', '»', '"'], "'")
        .replace(['\u{061c}', '\u{200e}', '\u{200f}'], "");
    Prompt {
        title: text!("Share team status"),
        body: vec![
            text!("Task #%1 “%2”", i64::from(work.node), title),
            text!("Board %1, task %2, attempt %3.",s.id.as_str(),s.task.as_str(),i64::from(s.attempt)),
            text!("Assigned board member %1.", s.member_id.as_str()),
            text!("Team %1, project task %2, team attempt %3.",s.team.as_str(),work.task.as_str(),i64::from(work.generation)),
            match work.state {
                WorkState::Waiting => text!("Team status: waiting."),
                WorkState::Pending => text!("Team status: pending."),
                WorkState::InProgress => text!("Team status: in progress."),
                WorkState::Reported => text!("Team status: in review."),
                WorkState::Accepted => text!("Team status: accepted."),
                WorkState::Cancelled => text!("Team status: cancelled."),
            },
            if work.report { text!("A verified report is available.") }
            else { text!("No verified report is available.") },
            text!("Board leads and the assigned member can see the status, report availability and check time. No report text or worker identity is shared. The board assignment stays unchanged."),
        ],
    }
}

fn bound(record: &Record, source: &Source, active: &Assignment) -> bool {
    let s = &record.source;
    source.team.is_empty()
        && source.project.is_empty()
        && s.id == source.id
        && s.epoch == source.epoch
        && s.task == source.task
        && s.attempt == source.attempt
        && s.member_id == source.member_id
        && s.stage == source.stage
        && s.round == source.round
        && record.installation == active.installation
        && record.title == active.title
        && active.prior.as_ref() == Some(record)
}

// The digest is only a comparison with what was displayed. It cannot
// authorize sharing. The host resolves the original, prompts without any
// package lock, then repeats both reads before saving the observation.
pub(super) fn publish(
    packages: &Packages,
    source: &Source,
    id: &str,
    fingerprint: &str,
    mut fetch: impl FnMut(&Record) -> Response<WorkSnapshot>,
    confirm: impl FnOnce(&Prompt) -> Response<()>,
) -> Response<Value> {
    let dir = packages.live_directory().map_err(code)?;
    let record = queued(dir, id).map_err(code)?;
    inspect(packages, source, |_, active| {
        if !bound(&record, source, &active) {
            return Err(Error::Stale);
        }
        Ok(())
    })
    .map_err(code)?;
    let before = fetch(&record)?;
    if ledger::observe(dir, &record, &before).map_err(code)?
        || before.worker.is_none()
        || wire::digest(&before).as_deref() != Some(fingerprint)
    {
        return Err("stale".into());
    }
    confirm(&review(&record, &before))?;
    let work = fetch(&record)?;
    let checked_at = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|_| "storage")?
        .as_millis()
        .try_into()
        .map_err(|_| "storage")?;
    inspect(packages, source, |dir, active| {
        if !bound(&record, source, &active)
            || ledger::observe(dir, &record, &work)?
            || work != before
        {
            return Err(Error::Stale);
        }
        let result = board::share_result(
            dir,
            &active.installation,
            board::TeamResult {
                id: &source.id,
                task: &source.task,
                member: &source.member_id,
                attempt: source.attempt,
                stage: source.stage,
                round: source.round,
                epoch: &source.epoch,
                revision: source.revision,
                request_id: id,
                work: &work,
                checked_at,
            },
        )?;
        Ok(json!({"requestId":id, "teamResult":result}))
    })
    .map_err(code)
}

pub(super) fn share(
    packages: &Packages,
    app: &tauri::AppHandle,
    source: &Source,
    id: &str,
    fingerprint: &str,
) -> Response<Value> {
    let actions = app.state::<crate::teams::Teams>().native_actions();
    publish(
        packages,
        source,
        id,
        fingerprint,
        |r| read(app, r),
        |prompt| team_person_actions::review_snapshot(app, &actions, prompt),
    )
}
