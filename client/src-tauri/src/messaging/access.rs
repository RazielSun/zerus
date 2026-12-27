//! Access belongs to one local bot. The owner's grant is implicit and cannot
//! be removed. Inherited lists are live references, never copied snapshots.
use super::*;
use crate::native_text::render;
use std::collections::BTreeMap;
use zerus_client_core::text;

const FULL: &str = "Remove a trusted account or access list before adding another.";
const DUPLICATE: &str = "This account already has access.";
const PICK_EXPIRED: &str = "Account selection expired. Choose the account again.";

#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Grant {
    pub key: String,
    person: Person,
    manager: bool,
    since: i64,
    // Telegram delegates can only create ordinary, session-local guests.
    delegate: Option<String>,
}

impl Grant {
    fn new(person: Person, manager: bool, delegate: Option<String>) -> Self {
        Self {
            key: Uuid::new_v4().to_string(),
            person,
            manager,
            delegate,
            since: chrono::Utc::now().timestamp(),
        }
    }
}

#[derive(Clone, Default, Serialize, Deserialize)]
pub(super) struct ForumAccess {
    pub members: Vec<Grant>,
    pub projects: BTreeMap<String, Vec<Grant>>,
}

#[derive(Clone, Serialize, Deserialize)]
struct Route {
    forum: String,
    project: String,
}

#[derive(Clone, Default, Serialize, Deserialize)]
pub(super) struct Session {
    parent: Option<Route>,
    members: Option<Vec<Grant>>,
    #[serde(default)]
    guests: Vec<Grant>,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Action {
    Status,
    Choose,
    Cancel { ticket: String },
    Confirm { ticket: String, manager: bool },
    Remove { key: String },
    Manage { key: String, enabled: bool },
    Inherit,
    Customize,
}

#[derive(Clone)]
pub(super) struct Management {
    pub chat: Address,
    pub actor: i64,
    pub date: i64,
    pub message: i64,
    pub bot: Option<String>,
    pub target: Person,
    pub allow: bool,
}

pub(super) struct Picker {
    scope: (String, Option<String>),
    pub request: i32,
    ticket: String,
    pub expires: Instant,
    candidate: Option<Person>,
}

#[derive(Serialize)]
pub(super) struct Panel {
    pub owner: Person,
    members: Vec<Row>,
    pub can_inherit: bool,
    pub inherited: bool,
    pub ticket: Option<String>,
    pub candidate: Option<Person>,
}

#[derive(Serialize)]
struct Row {
    key: String,
    person: Person,
    manager: bool,
    guest: bool,
}

pub(super) enum Target {
    Session(usize),
    Forum(usize, Option<String>),
}

impl Store {
    pub(super) fn access_target(&self, key: &str, project: Option<String>) -> Result<Target> {
        let i = self.forums.iter().position(|f| f.key == key).ok_or(STALE)?;
        if self.forums[i].project.is_some() && self.forums[i].project != project {
            return Err(STALE);
        }
        let override_id = project.filter(|_| self.forums[i].project.is_none());
        Ok(Target::Forum(i, override_id))
    }

    fn parent(&self, i: usize) -> Option<&Vec<Grant>> {
        let link = &self.links[i];
        let route = link.access.parent.as_ref()?;
        let f = self.forums.iter().find(|f| {
            f.key == route.forum
                && f.group == link.chat.id.group()
                && f.scope() == link.chat.scope
                && f.project.as_ref().is_none_or(|id| id == &route.project)
        })?;
        Some(
            f.access
                .projects
                .get(&route.project)
                .unwrap_or(&f.access.members),
        )
    }

    fn list(&self, t: &Target) -> (Option<&Vec<Grant>>, Option<&Vec<Grant>>) {
        match t {
            Target::Session(i) => (self.links[*i].access.members.as_ref(), self.parent(*i)),
            Target::Forum(i, project) => {
                let a = &self.forums[*i].access;
                match project {
                    Some(p) => (a.projects.get(p), Some(&a.members)),
                    None => (Some(&a.members), None),
                }
            }
        }
    }

    fn own(&mut self, t: &Target) -> Result<&mut Vec<Grant>> {
        match t {
            Target::Session(i) => {
                if self.parent(*i).is_some() && self.links[*i].access.members.is_none() {
                    return Err(STALE);
                }
                Ok(self.links[*i].access.members.get_or_insert_default())
            }
            Target::Forum(i, project) => {
                let a = &mut self.forums[*i].access;
                match project {
                    Some(p) => a.projects.get_mut(p).ok_or(STALE),
                    None => Ok(&mut a.members),
                }
            }
        }
    }

    fn members(&self, t: &Target) -> impl Iterator<Item = &Grant> {
        let (own, parent) = self.list(t);
        let guests = match t {
            Target::Session(i) => self.links[*i].access.guests.as_slice(),
            Target::Forum(..) => &[],
        };
        let base = own.or(parent).into_iter().flatten();
        let managers = base.clone();
        base.chain(guests.iter().filter(move |g| {
            !managers.clone().any(|m| m.person.id == g.person.id)
                && managers
                    .clone()
                    .any(|m| m.manager && Some(&m.key) == g.delegate.as_ref())
        }))
    }

    pub(super) fn accepts(&self, chat: Address, actor: i64) -> Option<usize> {
        let i = self
            .links
            .iter()
            .position(|l| l.chat.id == chat && !l.paused)?;
        (actor == self.account.as_ref()?.owner.id
            || (!chat.private() && self.grant(i, actor).is_some()))
        .then_some(i)
    }

    pub(super) fn menu_grant(&self, i: usize, actor: i64, date: i64) -> Option<bool> {
        self.grant(i, actor)
            .filter(|grant| date > grant.since)
            .map(|grant| grant.manager)
    }

    pub(super) fn trusted_count(&self, i: usize) -> usize {
        self.members(&Target::Session(i)).count()
    }

    pub(super) fn grant(&self, i: usize, actor: i64) -> Option<&Grant> {
        if self.links[i].chat.id.private() {
            return None;
        }
        self.members(&Target::Session(i))
            .find(|g| g.person.id == actor)
    }

    // Bound serialized storage across all lists as well as within each list.
    fn capacity(&self) -> Result<()> {
        let forums: usize = self
            .forums
            .iter()
            .map(|f| {
                f.access.members.len()
                    + f.access.projects.values().map(Vec::len).sum::<usize>()
                    + f.access.projects.len()
            })
            .sum();
        let sessions: usize = self
            .links
            .iter()
            .map(|l| l.access.members.as_ref().map_or(0, Vec::len) + l.access.guests.len())
            .sum();
        if forums + sessions >= 512 {
            return Err(FULL);
        }
        Ok(())
    }

    pub(super) fn attribution(
        &self,
        i: usize,
        actor: i64,
        date: i64,
        forward: Option<String>,
    ) -> Option<(Option<String>, String)> {
        let owner = &self.account.as_ref()?.owner;
        let (grant, who) = if actor == owner.id {
            if forward.is_none() {
                return Some((None, String::new()));
            }
            (
                None,
                if owner.name.is_empty() {
                    actor.to_string()
                } else {
                    format!("@{}", owner.name)
                },
            )
        } else {
            let g = self.grant(i, actor).filter(|g| date > g.since)?;
            (Some(g.key.clone()), format!("{} ({actor})", g.person.name))
        };
        let header = match forward {
            None => render(&text!("Telegram message from %1", who)),
            Some(author) => {
                let mut header = render(&text!("Forwarded via Telegram by %1", who));
                if !author.is_empty() {
                    header.push('\n');
                    header.push_str(&render(&text!("Original author: %1", author)));
                }
                header.push_str("\n>");
                header
            }
        };
        Some((grant, header))
    }
}

pub(super) fn attributed(header: &str, body: String) -> String {
    if header.is_empty() {
        return body;
    }
    if header.ends_with("\n>") {
        format!("{header} {}", body.replace('\n', "\n> "))
    } else {
        format!("{header}\n{body}")
    }
}

impl<A: Adapter, H: Sessions> Worker<A, H> {
    // Resolve a legacy export only against the verified session and its exact
    // group. Once pinned, changing a destination never grants the new list.
    pub(super) fn pin_access(&mut self, i: usize) -> Result<bool> {
        let link = &self.store.links[i];
        if link.chat.scope == Scope::Session
            || (link.access.parent.is_none() && link.access.members.is_some())
        {
            return Ok(true);
        }
        let Some((project, _)) = self.host.project(&link.id) else {
            // An offline session can retain its encrypted inbox, but cannot
            // use project grants for a new effect until verified again.
            return Ok(link.access.members.is_some());
        };
        if let Some(route) = &link.access.parent {
            if route.project != project {
                // A move keeps the topic. It neither carries along members
                // of the old project nor admits members of the new one.
                let access = &mut self.store.links[i].access;
                access.parent = None;
                access.members.get_or_insert_default();
                self.prune_access();
                self.persist()?;
            }
            return Ok(true);
        }
        if let Some(f) = self.store.forums.iter().find(|f| {
            f.group == link.chat.id.group()
                && f.scope() == link.chat.scope
                && f.project.as_ref().is_none_or(|id| id == &project)
        }) {
            self.store.links[i].access.parent = Some(Route {
                forum: f.key.clone(),
                project,
            });
        }
        Ok(true)
    }

    // A grant's random identity also authenticates its pending messages. A
    // revoke/re-add, inheritance change or manager removal cannot resurrect them.
    pub(super) fn prune_access(&mut self) {
        let mut retired = Vec::new();
        for i in 0..self.store.links.len() {
            let keys: Vec<_> = self
                .store
                .members(&Target::Session(i))
                .map(|g| g.key.clone())
                .collect();
            let link = &mut self.store.links[i];
            link.access.guests.retain(|g| keys.contains(&g.key));
            let keep =
                |p: &inbox::PendingText| p.grant.as_ref().is_none_or(|key| keys.contains(key));
            if link.inbox.front().is_some_and(|p| !keep(p))
                && self.voice_job.as_ref().is_some_and(|j| j.matches(link))
            {
                self.voice_job = None;
            }
            link.inbox.retain(keep);
            link.batches.retain(|b| {
                if b.grant.as_ref().is_some_and(|key| !keys.contains(key)) {
                    retired.push((link.chat.id, b.card));
                    false
                } else {
                    true
                }
            });
        }
        for (chat, card) in retired {
            self.store
                .receipt(chat, card, collect::ResultKind::Cancelled)
        }
    }

    pub(super) fn shared_user(&mut self, actor: i64, request: i32, person: Person) {
        if self
            .store
            .account
            .as_ref()
            .is_none_or(|a| actor != a.owner.id)
        {
            return;
        }
        if let Some(p) = self
            .picker
            .as_mut()
            .filter(|p| p.request == request && p.expires > Instant::now() && p.candidate.is_none())
        {
            p.candidate = Some(person);
        }
    }

    pub(super) fn access(&mut self, t: Target, action: Action) -> Result<Panel> {
        self.activation.check()?;
        let owner = self.store.account.as_ref().ok_or(STALE)?.owner.clone();
        let (scope, group) = match &t {
            Target::Session(i) => (
                (self.store.links[*i].key.clone(), None),
                self.store.links[*i].chat.id.group(),
            ),
            Target::Forum(i, p) => (
                (self.store.forums[*i].key.clone(), p.clone()),
                self.store.forums[*i].group,
            ),
        };
        if group >= 0 {
            return Err(STALE);
        }
        let matching = |p: &&Picker| p.scope == scope && p.expires > Instant::now();
        let (own, parent) = self.store.list(&t);
        let change = !matches!(
            action,
            Action::Status | Action::Choose | Action::Cancel { .. }
        );
        match action {
            Action::Status => {}
            Action::Choose => {
                if parent.is_some() && own.is_none() {
                    return Err(STALE);
                }
                self.store.capacity()?;
                let request =
                    i32::from_be_bytes(Uuid::new_v4().as_bytes()[..4].try_into().unwrap());
                self.api
                    .as_ref()
                    .ok_or(LOCKED)?
                    .request_user(owner.id, request)?;
                self.activation.check()?;
                self.picker = Some(Picker {
                    scope: scope.clone(),
                    request,
                    ticket: Uuid::new_v4().to_string(),
                    expires: Instant::now() + Duration::from_secs(300),
                    candidate: None,
                });
            }
            Action::Cancel { ticket } => {
                if self
                    .picker
                    .as_ref()
                    .filter(matching)
                    .is_some_and(|p| p.ticket == ticket)
                {
                    self.picker = None
                }
            }
            Action::Confirm { ticket, manager } => {
                let person = self
                    .picker
                    .as_ref()
                    .filter(matching)
                    .filter(|p| p.ticket == ticket)
                    .and_then(|p| p.candidate.clone())
                    .ok_or(PICK_EXPIRED)?;
                if person.id == owner.id || self.store.members(&t).any(|g| g.person.id == person.id)
                {
                    self.picker = None;
                    return Err(DUPLICATE);
                }
                self.store.capacity()?;
                if manager {
                    self.api
                        .as_ref()
                        .ok_or(LOCKED)?
                        .check_admin(group, person.id)?;
                    self.activation.check()?;
                    if self.picker.as_ref().filter(matching).is_none() {
                        return Err(PICK_EXPIRED);
                    }
                }
                let list = self.store.own(&t)?;
                if list.len() >= LIMIT {
                    return Err(FULL);
                }
                list.push(Grant::new(person, manager, None));
                self.picker = None;
            }
            Action::Manage { key, enabled } => {
                let id = own
                    .into_iter()
                    .flatten()
                    .find(|g| g.key == key && g.manager != enabled)
                    .ok_or(STALE)?
                    .person
                    .id;
                if enabled {
                    self.api.as_ref().ok_or(LOCKED)?.check_admin(group, id)?;
                    self.activation.check()?;
                }
                let grant = self
                    .store
                    .own(&t)?
                    .iter_mut()
                    .find(|g| g.key == key)
                    .ok_or(STALE)?;
                grant.manager = enabled;
                if enabled {
                    grant.since = chrono::Utc::now().timestamp();
                }
            }
            Action::Remove { key } => {
                let has_list = own.is_some();
                if let Target::Session(i) = t {
                    self.store.links[i].access.guests.retain(|g| g.key != key);
                }
                if has_list {
                    self.store.own(&t)?.retain(|g| g.key != key);
                }
            }
            Action::Customize | Action::Inherit => {
                let customize = matches!(action, Action::Customize);
                if parent.is_none() || customize == own.is_some() {
                    return Err(STALE);
                }
                if customize {
                    self.store.capacity()?
                }
                match &t {
                    Target::Session(i) => {
                        self.store.links[*i].access.members = customize.then(Vec::new)
                    }
                    Target::Forum(i, Some(p)) => {
                        let map = &mut self.store.forums[*i].access.projects;
                        if customize {
                            if map.len() >= LIMIT {
                                return Err(FULL);
                            }
                            map.insert(p.clone(), Vec::new());
                        } else {
                            map.remove(p);
                        }
                    }
                    _ => return Err(STALE),
                }
                if self.picker.as_ref().filter(matching).is_some() {
                    self.picker = None
                }
            }
        }
        if change {
            self.prune_access();
            self.persist()?;
        }
        let picker = self.picker.as_ref().filter(matching);
        let (own, parent) = self.store.list(&t);
        Ok(Panel {
            owner,
            inherited: own.is_none() && parent.is_some(),
            can_inherit: parent.is_some(),
            members: self
                .store
                .members(&t)
                .map(|g| Row {
                    key: g.key.clone(),
                    person: g.person.clone(),
                    manager: g.manager,
                    guest: g.delegate.is_some(),
                })
                .collect(),
            ticket: picker.map(|p| p.ticket.clone()),
            candidate: picker.and_then(|p| p.candidate.clone()),
        })
    }

    // Only named managers may change guest access by replying inside the
    // selected session. The owner and owner-managed entries are immutable here.
    pub(super) fn manage(&mut self, c: Management) -> Result<Option<String>> {
        let Some(i) = self.store.accepts(c.chat, c.actor) else {
            return Ok(None);
        };
        if !self.pin_access(i)? {
            return Ok(None);
        }
        let account = self.store.account.as_ref().ok_or(STALE)?;
        let link = &self.store.links[i];
        if c.message <= link.input_after.max(link.chat.message)
            || c.target.id == account.owner.id
            || c.bot
                .as_ref()
                .is_some_and(|b| !account.bot.name.eq_ignore_ascii_case(b))
        {
            return Ok(None);
        }
        let Some(manager) = self
            .store
            .grant(i, c.actor)
            .filter(|g| g.manager && c.date > g.since)
        else {
            return Ok(None);
        };
        let delegate = manager.key.clone();
        self.activation.check()?;
        let checked = self
            .api
            .as_ref()
            .ok_or(LOCKED)?
            .check_admin(c.chat.group(), c.actor);
        self.activation.check()?;
        if checked.is_err() {
            return Ok(Some(render(&text!(
                "Access unchanged. Could not verify Telegram administrator rights."
            ))));
        }
        if c.allow {
            if self.store.grant(i, c.target.id).is_some() {
                return Ok(Some(render(&text!("This account already has access."))));
            }
            if self.store.capacity().is_err() || link.access.guests.len() >= LIMIT {
                return Ok(Some(render(&text!("The guest list is full."))));
            }
            self.store.links[i]
                .access
                .guests
                .push(Grant::new(c.target, false, Some(delegate)));
            Ok(Some(render(&text!(
                "Guest access granted for this session."
            ))))
        } else {
            let guests = &mut self.store.links[i].access.guests;
            let Some(index) = guests.iter().position(|g| g.person.id == c.target.id) else {
                return Ok(Some(render(&text!(
                    "Only guests added in this session can be removed here."
                ))));
            };
            guests.remove(index);
            self.prune_access();
            Ok(Some(render(&text!(
                "Guest access removed for this session."
            ))))
        }
    }
}
