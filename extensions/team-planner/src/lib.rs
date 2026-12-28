//! Bundled reducer for existing `team.engine/1` boards. A package supplies
//! routing and dispatch order. The host authenticates the actor and supplies
//! the active member IDs. This reducer never launches work or writes storage.
#![forbid(unsafe_code)]

use serde::{Deserialize, Serialize};
use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};
use zerus_extension_contract::{
    board::{engine::Command, process::Process, Action},
    Engine, Workflow,
};

mod validation;

#[cfg(test)]
mod tests;

const MAX_TASKS: usize = 32;
const MAX_MEMBERS: usize = 32;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    Contract(zerus_extension_contract::Error),
    Invalid,
    Conflict,
    Stale,
    Permissions,
    Limit,
    Storage,
}

type Result<T> = std::result::Result<T, Error>;

/// One new handoff in a dispatch receipt, identified by task and attempt.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Assignment {
    task: String,
    member_id: String,
    attempt: u32,
    stage: u32,
}

/// The legacy board projection. Validate it after loading persisted data.
#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Plan {
    tasks: Vec<Task>,
    members: Vec<Member>,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Member {
    member_id: String,
    roles: Vec<String>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
enum Status {
    Blocked,
    Ready,
    Assigned,
    Working,
    Review,
    Accepted,
    Cancelled,
    Vacant,
    Escalated,
}

use Status::*;

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Task {
    id: String,
    title: String,
    depends_on: Vec<String>,
    // Changing the active package must never change an existing task's
    // stages, role checks or return destinations.
    workflow: Workflow,
    roles: Vec<String>,
    status: Status,
    stage: u32,
    role: String,
    round: u32,
    // Assigned by the scheduler, before the worker gets a chance to start.
    // Survives a restart, role removal and the cancellation of a handoff.
    attempt: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    member_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    note: Option<String>,
    implementers: Vec<String>,
}

impl Task {
    fn eligible(&self, member: &Member) -> bool {
        let author = self.implementers.contains(&member.member_id);
        member.roles.contains(&self.role)
            && match self.role.as_str() {
                "reviewer" => !author,
                // Never evict an older author to make space for a new one.
                "developer" => author || self.implementers.len() < MAX_MEMBERS,
                _ => false,
            }
    }

    fn assign(&mut self, member: &Member, busy: &mut BTreeSet<String>) -> Result<()> {
        if !matches!(self.status, Ready | Vacant) {
            return Err(Error::Conflict);
        }
        if !self.eligible(member) {
            return Err(Error::Permissions);
        }
        if !busy.insert(member.member_id.clone()) {
            return Err(Error::Conflict);
        }
        self.attempt = self.attempt.checked_add(1).ok_or(Error::Limit)?;
        self.status = Assigned;
        self.member_id = Some(member.member_id.clone());
        Ok(())
    }

    fn release(&mut self, status: Status) {
        self.member_id = None;
        self.status = status;
    }

    fn advance(&mut self, stage: u32, round: u32) -> Result<()> {
        self.role = self
            .roles
            .get(stage as usize - 1)
            .ok_or(Error::Storage)?
            .clone();
        self.stage = stage;
        self.round = round;
        self.release(Ready);
        Ok(())
    }

    fn decide(&mut self, action: Action) -> Result<()> {
        let mut process = Process {
            workflow: self.workflow.clone(),
            round: self.round,
            escalated: false,
        };
        let outcome = process
            .route(self.stage, action)
            .map_err(|_| Error::Storage)?;
        if outcome.escalated {
            self.release(Escalated);
        } else if action == Action::Accept && self.stage == outcome.next_stage {
            self.release(Accepted);
        } else {
            self.advance(outcome.next_stage, outcome.next_round)?;
        }
        Ok(())
    }

    fn pin(&self, attempt: u32, expected: Status) -> Result<()> {
        if self.attempt != attempt {
            return Err(Error::Stale);
        }
        if self.status != expected {
            return Err(Error::Conflict);
        }
        Ok(())
    }
}

impl Plan {
    // At most 32 vertices. A pass removes all tasks with resolved edges.
    // A missing dependency, duplicate ID or cycle leaves a nonempty residue.
    fn dag(&self) -> bool {
        let mut resolved = BTreeSet::new();
        while resolved.len() < self.tasks.len() {
            let before = resolved.len();
            for task in &self.tasks {
                if task.depends_on.iter().all(|id| resolved.contains(id)) {
                    resolved.insert(&task.id);
                }
            }
            if before == resolved.len() {
                return false;
            }
        }
        true
    }

    fn task(&mut self, id: &str) -> Result<&mut Task> {
        self.tasks
            .iter_mut()
            .find(|t| t.id == id)
            .ok_or(Error::Conflict)
    }

    /// Drop even a submitted report if its assignment is no longer authorized.
    /// A subsequent handoff gets a fresh attempt and retains the author history.
    pub fn reconcile(&mut self, active: &BTreeSet<String>) {
        self.members
            .retain(|member| active.contains(&member.member_id));
        let done: BTreeSet<_> = self
            .tasks
            .iter()
            .filter(|t| t.status == Accepted)
            .map(|t| t.id.clone())
            .collect();
        for task in &mut self.tasks {
            if task.member_id.as_ref().is_some_and(|id| {
                !self
                    .members
                    .iter()
                    .any(|m| m.member_id == *id && task.eligible(m))
            }) {
                task.release(Ready);
                task.note = None;
            }
            if matches!(task.status, Ready | Blocked | Vacant) {
                if !task.depends_on.iter().all(|id| done.contains(id)) {
                    task.status = Blocked;
                } else if task.status != Vacant || self.members.iter().any(|m| task.eligible(m)) {
                    task.status = Ready;
                }
            }
        }
    }

    fn busy(&self) -> BTreeSet<String> {
        self.tasks
            .iter()
            .filter(|t| matches!(t.status, Assigned | Working))
            .filter_map(|t| t.member_id.clone())
            .collect()
    }

    /// Assigned handoffs that the worker has not started yet.
    fn assignments(&self) -> impl Iterator<Item = (&str, &str, u32, u32)> {
        self.tasks
            .iter()
            .filter(|t| t.status == Assigned)
            .filter_map(|t| Some((t.id.as_str(), t.member_id.as_deref()?, t.attempt, t.stage)))
    }

    // Work back from the leaves of the validated DAG. Each unfinished edge
    // contributes once to the direct count and once to the longest path.
    // Removing terminal vertices also cuts off their downstream branches.
    fn downstream(&self) -> ([u32; MAX_TASKS], [u32; MAX_TASKS]) {
        let live: BTreeMap<_, _> = self
            .tasks
            .iter()
            .enumerate()
            .filter(|(_, t)| !matches!(t.status, Accepted | Cancelled))
            .map(|(i, t)| (t.id.as_str(), i))
            .collect();
        let parents = |index: usize| {
            self.tasks[index]
                .depends_on
                .iter()
                .filter_map(|id| live.get(id.as_str()).copied())
        };
        let mut direct = [0; MAX_TASKS];
        for &i in live.values() {
            for parent in parents(i) {
                direct[parent] += 1;
            }
        }
        let mut remaining = direct;
        let mut chain = [0; MAX_TASKS];
        let mut leaves: Vec<_> = live.values().copied().filter(|&i| direct[i] == 0).collect();
        while let Some(i) = leaves.pop() {
            for parent in parents(i) {
                chain[parent] = chain[parent].max(chain[i] + 1);
                remaining[parent] -= 1;
                if remaining[parent] == 0 {
                    leaves.push(parent);
                }
            }
        }
        (chain, direct)
    }

    fn dispatch_order(&self, strategy: &str) -> Result<Vec<usize>> {
        let mut order: Vec<_> = (0..self.tasks.len())
            .filter(|&i| matches!(self.tasks[i].status, Ready | Vacant))
            .collect();
        if strategy == "lifo" {
            order.reverse();
        } else if strategy != "fifo" {
            let criteria = strategy.strip_prefix("priority:").ok_or(Error::Invalid)?;
            let (chain, direct) = self.downstream();
            let mut scores = [[0; Engine::MAX_PRIORITIES]; MAX_TASKS];
            for (position, key) in criteria.split(',').enumerate() {
                for &i in &order {
                    let score = scores[i].get_mut(position).ok_or(Error::Invalid)?;
                    *score = match key {
                        "chain" => chain[i],
                        "unblocks" => direct[i],
                        "review" => u32::from(self.tasks[i].role == "reviewer"),
                        "rework" => self.tasks[i].round,
                        _ => return Err(Error::Invalid),
                    };
                }
            }
            // Stable sorting preserves creation order for equal priorities.
            order.sort_by_key(|&i| Reverse(scores[i]));
        }
        Ok(order)
    }

    fn tick(&mut self, engine: &Engine) -> Result<()> {
        let mut busy = self.busy();
        for index in self.dispatch_order(&engine.strategy)? {
            let task = &mut self.tasks[index];
            // Distinguish a temporarily busy member from an actual staffing
            // gap. Prefer a specialist to preserve flexibility for other work.
            let mut candidates = self.members.iter().filter(|m| task.eligible(m)).peekable();
            if candidates.peek().is_none() {
                task.status = Vacant;
                continue;
            }
            if let Some(worker) = candidates
                .filter(|m| !busy.contains(&m.member_id))
                .min_by_key(|m| m.roles.len())
            {
                task.assign(worker, &mut busy)?;
            }
        }
        Ok(())
    }

    /// Apply one transition atomically. Dispatch commands return only new
    /// handoffs, including an empty list if no worker became available.
    /// Other commands omit the assignments field from the receipt.
    pub fn apply(
        &mut self,
        cmd: &Command,
        actor: &str,
        lead: bool,
        active: &BTreeSet<String>,
        workflow: &Workflow,
        engine: &Engine,
    ) -> Result<Option<Vec<Assignment>>> {
        self.validate()?;
        cmd.validate().map_err(|_| Error::Invalid)?;
        engine.validate(workflow).map_err(Error::Contract)?;
        // A failed command must not partially repair the roster or install
        // invalid edges. Commit only the complete, valid transition.
        let mut next = self.clone();
        next.reconcile(active);
        match cmd {
            Command::Start { task, attempt } | Command::Submit { task, attempt, .. } => {
                let task = next.task(task)?;
                if lead || task.member_id.as_deref() != Some(actor) {
                    return Err(Error::Permissions);
                }
                if let Command::Submit { note, .. } = cmd {
                    task.pin(*attempt, Working)?;
                    task.status = Review;
                    task.note = Some(note.clone());
                } else {
                    task.pin(*attempt, Assigned)?;
                    if task.role == "developer" && !task.implementers.iter().any(|id| id == actor) {
                        if task.implementers.len() == MAX_MEMBERS {
                            return Err(Error::Limit);
                        }
                        task.implementers.push(actor.to_owned());
                    }
                    task.status = Working;
                }
            }
            _ if !lead => return Err(Error::Permissions),
            Command::Staff { member_id, roles } => {
                if !active.contains(member_id) {
                    return Err(Error::Permissions);
                }
                if roles.is_empty() {
                    next.members.retain(|m| m.member_id != *member_id);
                } else if let Some(m) = next.members.iter_mut().find(|m| m.member_id == *member_id)
                {
                    m.roles = roles.clone();
                } else {
                    if next.members.len() == MAX_MEMBERS {
                        return Err(Error::Limit);
                    }
                    next.members.push(Member {
                        member_id: member_id.clone(),
                        roles: roles.clone(),
                    });
                }
            }
            Command::Create {
                task,
                title,
                depends_on,
            } => {
                if next.tasks.iter().any(|t| t.id == *task) {
                    return Err(Error::Conflict);
                }
                if next.tasks.len() == MAX_TASKS {
                    return Err(Error::Limit);
                }
                next.tasks.push(Task {
                    id: task.clone(),
                    title: title.clone(),
                    depends_on: depends_on.clone(),
                    workflow: workflow.clone(),
                    roles: engine.roles.clone(),
                    role: engine.roles[0].clone(),
                    stage: 1,
                    attempt: 0,
                    round: 1,
                    status: Ready,
                    member_id: None,
                    note: None,
                    implementers: Vec::new(),
                });
                if !next.dag() {
                    return Err(Error::Conflict);
                }
            }
            Command::Edit { task, depends_on } => {
                let t = next.task(task)?;
                if !matches!(t.status, Blocked | Ready | Vacant) {
                    return Err(Error::Conflict);
                }
                t.depends_on = depends_on.clone();
                if !next.dag() {
                    return Err(Error::Conflict);
                }
            }
            Command::Assign { task, member_id } => {
                let mut busy = next.busy();
                let member = next
                    .members
                    .iter()
                    .find(|m| m.member_id == *member_id)
                    .ok_or(Error::Permissions)?;
                let target = next
                    .tasks
                    .iter_mut()
                    .find(|t| t.id == *task)
                    .ok_or(Error::Conflict)?;
                target.assign(member, &mut busy)?;
            }
            Command::Tick {} => next.tick(engine)?,
            Command::Archive {} => {
                if next.tasks.is_empty()
                    || next
                        .tasks
                        .iter()
                        .any(|t| !matches!(t.status, Accepted | Cancelled))
                {
                    return Err(Error::Conflict);
                }
                // The host keeps permanent task IDs and receipts across plans.
                next.tasks.clear();
            }
            Command::Schedule { .. } => (), // The host owns the durable scheduler switch.
            Command::Accept { task, attempt } | Command::Return { task, attempt, .. } => {
                let task = next.task(task)?;
                task.pin(*attempt, Review)?;
                if task.member_id.as_deref() == Some(actor) {
                    return Err(Error::Permissions);
                }
                if let Command::Return { note, .. } = cmd {
                    task.note = Some(note.clone());
                    task.decide(Action::Return)?;
                } else {
                    task.decide(Action::Accept)?;
                }
            }
            Command::Cancel { task } => {
                let task = next.task(task)?;
                if matches!(task.status, Accepted | Cancelled) {
                    return Err(Error::Conflict);
                }
                task.release(Cancelled);
            }
            Command::Restart { task } => {
                let task = next.task(task)?;
                if task.status != Escalated {
                    return Err(Error::Conflict);
                }
                task.advance(1, 1)?;
            }
        }
        next.reconcile(active);
        next.validate()?;
        let assignments = matches!(cmd, Command::Tick {} | Command::Assign { .. }).then(|| {
            let before: BTreeSet<_> = self
                .assignments()
                .map(|(id, _, attempt, _)| (id, attempt))
                .collect();
            next.assignments()
                .filter(|(id, _, attempt, _)| !before.contains(&(*id, *attempt)))
                .map(|(task, member_id, attempt, stage)| Assignment {
                    task: task.to_owned(),
                    member_id: member_id.to_owned(),
                    attempt,
                    stage,
                })
                .collect()
        });
        *self = next;
        Ok(assignments)
    }
}
