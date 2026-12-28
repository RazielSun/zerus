//! Validate persisted scheduler state independently of the current manifest.
//! An older task keeps the policy it was created with.
use super::*;
use zerus_extension_contract::board::uuid;

impl Task {
    fn valid_fields(&self) -> bool {
        let create = Command::Create {
            task: self.id.clone(),
            title: self.title.clone(),
            depends_on: self.depends_on.clone(),
        };
        let valid_note = self.note.as_ref().is_none_or(|note| {
            Command::Submit {
                task: self.id.clone(),
                note: note.clone(),
                attempt: self.attempt,
            }
            .validate()
            .is_ok()
        });
        create.validate().is_ok()
            && valid_note
            && self.workflow.validate().is_ok()
            && self.roles.len() == self.workflow.stages.len()
            && self.roles.first().is_some_and(|r| r == "developer")
            && self.roles.last().is_some_and(|r| r == "reviewer")
            && self
                .roles
                .iter()
                .all(|role| Engine::ROLES.contains(&role.as_str()))
            && self.stage > 0
            && self.roles.get(self.stage as usize - 1) == Some(&self.role)
            && (1..=self.workflow.max_rounds).contains(&self.round)
            && (self.status != Escalated || self.round == self.workflow.max_rounds)
            && (self.status != Accepted || self.stage as usize == self.roles.len())
            && (!matches!(self.status, Review | Accepted | Escalated) || self.note.is_some())
            && self.implementers.len() <= MAX_MEMBERS
            && self.implementers.len() <= self.attempt as usize
            && self.implementers.iter().all(|id| uuid(id))
            && self.implementers.iter().collect::<BTreeSet<_>>().len() == self.implementers.len()
            && (self.stage == 1 && self.round == 1 && self.status != Escalated
                || !self.implementers.is_empty())
            // After one report for each previous stage and each return,
            // an assigned or completed stage needs a further attempt.
            && self.attempt >= self.stage - 1 + self.round - 1
                + u32::from(matches!(self.status, Assigned | Working | Review | Accepted | Escalated))
    }
}

impl Plan {
    pub(in super::super) fn validate(&self) -> Result<()> {
        if self.tasks.len() > MAX_TASKS || self.members.len() > MAX_MEMBERS {
            return Err(Error::Storage);
        }
        let mut members = BTreeSet::new();
        for m in &self.members {
            let staff = Command::Staff {
                member_id: m.member_id.clone(),
                roles: m.roles.clone(),
            };
            if m.roles.is_empty() || staff.validate().is_err() || !members.insert(&m.member_id) {
                return Err(Error::Storage);
            }
        }
        let mut busy = BTreeSet::new();
        for t in &self.tasks {
            if !t.valid_fields() || !self.valid_dependencies(t) {
                return Err(Error::Storage);
            }
            if matches!(t.status, Assigned | Working | Review) != t.member_id.is_some() {
                return Err(Error::Storage);
            }
            if t.status == Vacant && self.members.iter().any(|m| t.eligible(m)) {
                return Err(Error::Storage);
            }
            if let Some(id) = &t.member_id {
                if t.attempt == 0
                    || !self
                        .members
                        .iter()
                        .any(|m| m.member_id == *id && t.eligible(m))
                    || (t.status != Review && !busy.insert(id))
                    || (t.status != Assigned
                        && t.role == "developer"
                        && !t.implementers.contains(id))
                {
                    return Err(Error::Storage);
                }
            }
        }
        if !self.dag() {
            return Err(Error::Storage);
        }
        Ok(())
    }

    fn valid_dependencies(&self, task: &Task) -> bool {
        let blocked = task.depends_on.iter().any(|id| {
            !self
                .tasks
                .iter()
                .any(|d| d.id == *id && d.status == Accepted)
        });
        task.status == Cancelled || blocked == (task.status == Blocked)
    }
}
