//! An opt-in read of one original queue node in the receipt transaction.
//! No roster lookup, project access or recovery write. This is the team's
//! last observation, never admission to accept or advance a task.
use super::{ops, prepared, required, store, wire, Result};
use rusqlite::{params, OptionalExtension, Transaction};
use serde_json::json;
use store::person_actions::Original;
use wire::{WorkSnapshot, WorkState};

/// Only the exact title-only NewTask shape used by board handoffs. A task
/// with the same title or another intake of the same Task is not evidence.
fn queued_node(original: &Original) -> Result<u32> {
    let reply = original.result.as_ref().ok_or_else(required)?;
    let task = &original.task;
    let plan = wire::Plan {
        team: original.request.team.clone(),
        request_id: original.request.request_id.clone(),
        expected_revision: original.request.expected_revision,
        action: wire::Action::NewTask {
            project: task.project.clone(),
            title: reply["task"]["title"].as_str().ok_or_else(required)?.into(),
            backlog: false,
            role: None,
            pipeline: None,
        },
    };
    if plan.reference().as_ref() != Some(&original.intent.plan)
        || task.uuid != plan.request_id
        || reply["request_id"] != task.uuid
        || reply["ok"] != true
        || reply["actor"] != json!(prepared::actor())
        || reply["task_exists"] != true
        || reply["task"]["uuid"] != task.uuid
        || reply["task"]["project"] != task.project
        || reply["team"]["id"] != plan.team
        || reply["team"]["queued"] != true
    {
        return Err(required());
    }
    reply["team"]["node"]
        .as_u64()
        .and_then(|n| u32::try_from(n).ok())
        .filter(|&n| n != 0)
        .ok_or_else(required)
}

pub(super) fn snapshot(tx: &Transaction<'_>, original: &Original) -> Result<WorkSnapshot> {
    let node = queued_node(original)?;
    let task = &original.task;
    let team = &original.request.team;
    let (revision, archived): (u64, bool) = tx
        .query_row(
            "SELECT t.revision,t.status=?7 FROM teams t JOIN node_identity i ON i.team=t.id
             WHERE t.id=?1 AND i.id=?2 AND t.project=?3 AND i.task_project=?3 AND i.task_uuid=?4
             AND t.home=?5 AND t.owner='local' AND t.revision>?6",
            params![
                team,
                node,
                task.project,
                task.uuid,
                original.intent.machine,
                original.request.expected_revision,
                store::encode(&zerus_team_plan::model::TeamStatus::Archived)?
            ],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .map_err(store::storage)?;
    let mut statement = tx
        .prepare(
            "SELECT generation,node_state,0 FROM nodes WHERE team=?1 AND id=?2
             UNION ALL SELECT generation,node_state,1 FROM node_archive WHERE team=?1 AND id=?2",
        )
        .map_err(store::storage)?;
    let mut rows = statement
        .query(params![team, node])
        .map_err(store::storage)?;
    let row = rows.next().map_err(store::storage)?.ok_or_else(required)?;
    let mut snapshot = WorkSnapshot {
        project: task.project.clone(),
        team: team.clone(),
        task: task.uuid.clone(),
        revision,
        node,
        generation: row.get(0).map_err(store::storage)?,
        state: serde_json::from_value(json!(row.get::<_, String>(1).map_err(store::storage)?))
            .map_err(store::storage)?,
        archived: archived || row.get(2).map_err(store::storage)?,
        worker: None,
        binding: None,
        report: false,
    };
    if rows.next().map_err(store::storage)?.is_some() {
        return Err(required());
    }
    holder(tx, &mut snapshot)?;
    snapshot.valid().then_some(snapshot).ok_or_else(required)
}

// Take the newest effect *before* checking delivery. Cancellations, lost
// deliveries and unconfirmed reservations never fall back to an old holder.
// The attempt ID is immutable. A member can change sessions later.
const LATEST: &str = "
    SELECT CASE WHEN length(CAST(member AS BLOB)) BETWEEN 1 AND 128 THEN member END,
           CASE WHEN length(CAST(request_id AS BLOB))=36 THEN request_id END,
           CASE WHEN length(CAST(state AS BLOB)) BETWEEN 1 AND 32 THEN state END,
           coalesce(json_extract(outcome,'$.status')='submitted',0)
    FROM effects INDEXED BY effects_attempt
    WHERE team=?1 AND node=?2 AND generation=?3 ORDER BY seq DESC LIMIT 1";

fn holder(tx: &Transaction<'_>, snapshot: &mut WorkSnapshot) -> Result<()> {
    let team = &snapshot.team;
    let (node, generation) = (snapshot.node, snapshot.generation);
    let Some((member, id, state, submitted)) = tx
        .query_row(LATEST, params![team, node, generation], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, bool>(3)?,
            ))
        })
        .optional()
        .map_err(store::storage)?
    else {
        return Ok(());
    };
    // Completing a task also closes outstanding, unconfirmed effects as
    // observed_done. Only a submitted receipt proves such a delivery.
    if !(state == "reported"
        || (submitted && matches!(state.as_str(), "submitted" | "observed_done")))
    {
        return Ok(());
    }
    if !zerus_desktop_migration::canonical_uuid(&id) {
        return Err(required());
    }
    // Require the current, unambiguous managed task attempt. The holder
    // becomes visible only after Teams has observed that exact delivery.
    let current: bool = tx
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM task_observations WHERE team=?1 AND node=?2
             AND NOT released AND NOT attempt_conflict AND attempt_id=?3 AND last_attempt_id=?3 AND attempt>0)",
            params![team, node, id],
            |r| r.get(0),
        )
        .map_err(store::storage)?;
    if !current {
        return Ok(());
    }
    if state == "reported" && matches!(snapshot.state, WorkState::Reported | WorkState::Accepted) {
        // RecordReport is written by the service after checking the exact
        // executor against the frozen task attempt. A report's display copy
        // alone cannot establish that relationship. Never read its text.
        let actor = store::encode(&ops::Actor::Service {
            person: "local".into(),
            team: team.clone(),
        })?;
        snapshot.report = tx
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM reports r JOIN task_results t USING(team,node,generation)
                 WHERE r.team=?1 AND r.node=?2 AND r.generation=?3 AND r.actor=?4
                 AND t.attempt=?5 AND t.commit_id=r.commit_id)",
                params![team, node, generation, actor, id],
                |r| r.get(0),
            )
            .map_err(store::storage)?;
    }
    snapshot.binding = wire::digest(&("team-work/1", team, node, generation, &member, id));
    snapshot.worker = Some(member);
    Ok(())
}
