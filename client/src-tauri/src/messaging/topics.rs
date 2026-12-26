//! A forum is a destination for future exports. A live binding pins a single
//! thread. Changes to project membership or defaults never redirect a live feed.
use super::*;

// Preserve the v1 integer and inbox key for direct groups. Older builds must
// reject topic records instead of accidentally publishing them to General.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(untagged)]
pub(super) enum Address {
    Group(i64),
    Topic { group: i64, thread: i64 },
}

impl Address {
    pub fn group(self) -> i64 {
        match self {
            Self::Group(id) | Self::Topic { group: id, .. } => id,
        }
    }
    pub fn thread(self) -> Option<i64> {
        match self {
            Self::Group(_) => None,
            Self::Topic { thread, .. } => Some(thread),
        }
    }
    pub fn conflicts(self, other: Self) -> bool {
        self.group() == other.group()
            && (self == other || self.thread().is_none() || other.thread().is_none())
    }
}

#[derive(Clone, Copy, Default, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Scope {
    #[default]
    Session,
    Project,
    Global,
}

#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Forum {
    pub key: String,
    pub group: i64,
    pub title: String,
    pub project: Option<String>,
}

#[derive(Serialize)]
pub(super) struct ForumView {
    key: String,
    title: String,
    project: Option<String>,
}

impl From<&Forum> for ForumView {
    fn from(f: &Forum) -> Self {
        Self {
            key: f.key.clone(),
            title: f.title.clone(),
            project: f.project.clone(),
        }
    }
}

#[derive(Serialize, Deserialize)]
pub(super) struct Inactive {
    id: Identity,
    pub chat: Chat,
}

impl Inactive {
    fn matches(&self, id: &Identity) -> bool {
        self.id.machine == id.machine
            && self.id.selection.session == id.selection.session
            && self.id.selection.conversation == id.selection.conversation
    }
}

impl Store {
    pub(super) fn valid_topics(&self) -> bool {
        self.forums.len() <= LIMIT
            && self.inactive_topics.len() <= LIMIT
            && (self.account.is_some()
                || (self.links.is_empty()
                    && self.forums.is_empty()
                    && self.inactive_topics.is_empty()))
            && (self.automatic_since.is_none() || !self.forums.is_empty())
            && self.forums.iter().enumerate().all(|(i, f)| {
                f.group < 0
                    && !f.key.is_empty()
                    && !self.forums[..i]
                        .iter()
                        .any(|g| g.key == f.key || f.project == g.project)
            })
            && self
                .links
                .iter()
                .map(|l| &l.chat)
                .chain(self.inactive_topics.iter().map(|l| &l.chat))
                .all(|chat| match chat.id {
                    Address::Group(id) => {
                        chat.scope == Scope::Session && !self.forums.iter().any(|f| f.group == id)
                    }
                    Address::Topic { group, thread } => {
                        group < 0 && thread > 1 && chat.large && chat.scope != Scope::Session
                    }
                })
    }

    pub(super) fn forum(&self, project: &str) -> Option<&Forum> {
        self.forums
            .iter()
            .find(|f| f.project.as_deref() == Some(project))
            .or_else(|| self.forums.iter().find(|f| f.project.is_none()))
    }

    pub(super) fn remember_topic(&mut self, link: Binding) {
        // Keep only the address, never the inbox or an interrupted delivery.
        if self.inactive_topics.len() >= LIMIT {
            self.inactive_topics.pop_front();
        }
        self.inactive_topics.push_back(Inactive {
            id: link.id,
            chat: link.chat,
        });
    }
}

pub(super) fn topic_name(project: Option<&str>, session: &str) -> String {
    let clean = |name: &str| name.split_whitespace().collect::<Vec<_>>().join(" ");
    let session = clean(session);
    match project {
        Some(project) => {
            let project = clean(project);
            // Leave room for both names under Telegram's 128-character limit.
            let n = project
                .chars()
                .count()
                .min(126 - session.chars().count().min(63));
            format!(
                "{}: {}",
                project.chars().take(n).collect::<String>(),
                session.chars().take(126 - n).collect::<String>()
            )
        }
        None => session.chars().take(128).collect(),
    }
}

impl<A: Adapter, H: Sessions> Worker<A, H> {
    pub(super) fn configure_forum(&mut self, project: Option<String>, chat: Chat) -> Result<()> {
        let group = chat.id.group();
        if self
            .store
            .links
            .iter()
            .any(|l| l.chat.id == Address::Group(group))
        {
            return Err(LINKED);
        }
        if self.store.forums.len() >= LIMIT
            && !self.store.forums.iter().any(|f| f.project == project)
        {
            return Err("Remove a topic group before adding another.");
        }
        self.activation.check()?;
        self.api.as_ref().ok_or(LOCKED)?.check_forum(group)?;
        self.activation.check()?;
        self.store.forums.retain(|f| f.project != project);
        self.store.forums.push(Forum {
            key: Uuid::new_v4().to_string(),
            project,
            group,
            title: chat.title,
        });
        self.launches.clear();
        self.auto_error = None;
        self.persist()
    }

    pub(super) fn attach_topic(
        &mut self,
        id: Identity,
        forum: &Forum,
        name: &str,
        automatic: bool,
    ) -> Result<()> {
        if self.store.index(&id.selection, Some(&id.machine)).is_some()
            || self
                .store
                .links
                .iter()
                .any(|l| l.chat.id == Address::Group(forum.group))
        {
            return Err(LINKED);
        }
        if self.store.links.len() >= LIMIT {
            return Err("Disconnect an external chat before adding another.");
        }
        let api = self.api.as_ref().ok_or(LOCKED)?;
        self.activation.check()?;
        api.check_forum(forum.group)?;
        self.activation.check()?;
        if let Some(i) = self
            .store
            .inactive_topics
            .iter()
            .position(|old| old.matches(&id) && old.chat.id.group() == forum.group)
        {
            let mut chat = self.store.inactive_topics[i].chat.clone();
            chat.scope = forum.scope();
            chat.title = forum.title.clone();
            // The thread already exists. Fence both directions just like a
            // direct pair so messages sent while disabled cannot leak through.
            return self.attach(id, chat);
        }
        let page = self.host.read(&id, 0)?;
        if page.run != id.selection.run {
            return Err(STALE);
        }
        // Fresh desktop launches can already have an initial prompt. Existing
        // sessions start at the current end of their public Activity.
        let cursor = if automatic {
            Cursor::default()
        } else {
            page.baseline()
        };
        self.activation.check()?;
        let thread = api.create_topic(forum.group, name)?;
        let address = Address::Topic {
            group: forum.group,
            thread,
        };
        if self
            .store
            .links
            .iter()
            .any(|l| l.chat.id.conflicts(address))
            || self
                .store
                .inactive_topics
                .iter()
                .any(|l| l.chat.id == address)
        {
            return Err(LINKED);
        }
        // Telegram assigns the topic's service message ID as the thread
        // root. No earlier input can belong to a newly-created thread.
        let chat = Chat {
            id: address,
            scope: forum.scope(),
            large: true,
            title: forum.title.clone(),
            message: thread,
        };
        self.save_link(id, chat, thread, cursor)
    }
}

impl Forum {
    fn scope(&self) -> Scope {
        if self.project.is_some() {
            Scope::Project
        } else {
            Scope::Global
        }
    }
}

impl<A: Messenger> Worker<A> {
    pub(super) fn validate_project(&self, project: Option<&str>) -> Result<()> {
        if project.is_some_and(|p| self.host.pump.project_name(p).is_none()) {
            return Err(STALE);
        }
        Ok(())
    }

    pub(super) fn suggestion(&self, s: &Selection) -> Result<(&Forum, String)> {
        let (project, label, title) = self
            .host
            .pump
            .topic_context(&s.computer, &s.run)
            .ok_or(STALE)?;
        let forum = self.store.forum(&project).ok_or(STALE)?;
        Ok((
            forum,
            topic_name(forum.project.is_none().then_some(&label), &title),
        ))
    }

    pub(super) fn export(&mut self, s: &Selection, key: &str, automatic: bool) -> Result<()> {
        let id = self.host.capture(s)?;
        let (forum, name) = self.suggestion(s)?;
        if forum.key != key || name.trim().is_empty() {
            return Err(STALE);
        }
        let forum = forum.clone();
        self.attach_topic(id, &forum, &name, automatic)?;
        self.auto_error = None;
        Ok(())
    }
}

#[derive(Clone)]
pub(super) struct Launch {
    pub changed: std::sync::Arc<dyn Fn() + Send + Sync>,
    pub computer: String,
    pub launch: String,
    pub project: String,
    pub created: i64,
    pub expires: Instant,
}

impl<A: Messenger> Worker<A> {
    pub(super) fn enqueue(&mut self, launch: Launch) {
        if self
            .store
            .automatic_since
            .is_some_and(|since| launch.created >= since)
            && self.store.forum(&launch.project).is_some()
            && !self.launches.iter().any(|l| l.launch == launch.launch)
        {
            if self.launches.len() < LIMIT {
                self.launches.push_back(launch);
            } else {
                self.auto_error =
                    Some("Automatic export is busy. Add the session to export manually.");
            }
        }
    }

    // Only the native creation coordinator can enqueue a fresh launch. A
    // reconnect, a catalog refresh or an old run never triggers enrollment.
    pub(super) fn advance_launch(&mut self) {
        let Some(launch) = self.launches.pop_front() else {
            return;
        };
        if Instant::now() >= launch.expires {
            self.auto_error = Some("Session setup timed out. Add the session to export manually.");
            (launch.changed)();
            return;
        }
        let Some(s) = self.launched_session(&launch) else {
            self.launches.push_back(launch);
            return;
        };
        if self.index(&s).is_some()
            || self
                .store
                .inactive_topics
                .iter()
                .any(|old| old.id.launch.as_ref() == Some(&launch.launch))
            || self.pending.as_ref().is_some_and(|p| p.matches(Some(&s)))
        {
            return;
        }
        let Some(forum) = self.store.forum(&launch.project) else {
            return;
        };
        let key = forum.key.clone();
        // Consume before any network call. An unknown createForumTopic
        // result must never be retried by the worker.
        if let Err(e) = self.export(&s, &key, true) {
            self.auto_error = Some(e);
        }
        (launch.changed)();
    }

    pub(super) fn launched_session(&self, l: &Launch) -> Option<Selection> {
        let row = self.host.pump.row_for_launch(&l.computer, &l.launch)?;
        let run = row.run_id?;
        let (project, _, _) = self.host.pump.topic_context(&l.computer, &run)?;
        if row.launch_id.as_ref() != Some(&l.launch) || project != l.project {
            return None;
        }
        let selection = Selection {
            computer: l.computer.clone(),
            session: row.session_id?,
            run,
            conversation: row.conversation_id?,
        };
        self.host.capture(&selection).ok()?;
        Some(selection)
    }
}
