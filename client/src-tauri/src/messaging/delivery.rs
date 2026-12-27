use super::*;

// Deadlines persist in whole seconds. Never shorten the provider's retry interval.
pub(super) fn retry_deadline(now: chrono::DateTime<chrono::Utc>, delay: i64) -> i64 {
    now.timestamp()
        .saturating_add(delay)
        .saturating_add(i64::from(now.timestamp_subsec_nanos() != 0))
}

// Poll only after the previous batch's cursor reached durable storage. A
// request that may have crossed a process/network boundary is never replayed.
impl<A: Adapter, H: Sessions> Worker<A, H> {
    pub(super) fn tick(&mut self) -> Result<()> {
        self.activation.check()?;
        let now = chrono::Utc::now().timestamp();
        if self.store.last_update > 0
            && A::OFFSET_TTL.is_some_and(|ttl| now.saturating_sub(self.store.last_update) >= ttl)
        {
            self.store.offset = 0;
        }
        let batch = self.api.as_ref().ok_or(LOCKED)?.poll(self.store.offset)?;
        self.activation.check()?;
        let mut dirty = false;
        for update in batch {
            if update.id < self.store.offset {
                continue;
            }
            let mut staged = false;
            let mut notice = None;
            let chat = match &update.event {
                Some(Event::Message { chat, .. }) => Some(*chat),
                Some(Event::Manage(c)) => Some(c.chat),
                _ => None,
            };
            if let Some(i) = chat.and_then(|chat| {
                self.store
                    .links
                    .iter()
                    .position(|l| l.chat.id == chat && !l.paused)
            }) {
                self.pin_access(i)?;
            }
            match update.event {
                Some(Event::PairOwner(key, owner)) => {
                    if let Some(Pending {
                        nonce,
                        pairing: Pairing::Owner { candidate, .. },
                        ..
                    }) = &mut self.pending
                    {
                        if key == *nonce && candidate.is_none() {
                            *candidate = Some(owner);
                        }
                    }
                }
                Some(Event::PairChat(key, actor, chat, forum)) => {
                    let owner = self
                        .store
                        .account
                        .as_ref()
                        .is_some_and(|a| a.owner.id == actor);
                    if let Some(p) = self.pending.as_mut().filter(|p| owner && key == p.nonce) {
                        let target = match &mut p.pairing {
                            Pairing::Group { candidate, .. } => Some((candidate, false)),
                            Pairing::Forum { candidate, .. } => Some((candidate, true)),
                            Pairing::Owner { .. } => None,
                        };
                        if let Some((candidate, wants_forum)) =
                            target.filter(|(candidate, _)| candidate.is_none())
                        {
                            if wants_forum == forum {
                                *candidate = Some(chat);
                                p.problem = None;
                            } else {
                                p.problem = Some(if wants_forum {
                                    "Choose a private Telegram group with topics enabled."
                                } else {
                                    "Choose a private Telegram group without topics."
                                });
                            }
                        }
                    }
                }
                Some(Event::SharedUser {
                    actor,
                    request,
                    person,
                }) => self.shared_user(actor, request, person),
                Some(Event::Manage(command)) => {
                    let chat = command.chat;
                    notice = self.manage(command)?.map(|value| (chat, value));
                }
                Some(Event::Message {
                    date,
                    forward,
                    chat,
                    actor,
                    message,
                    text,
                    file,
                }) => {
                    if let Some((i, (grant, header))) = self
                        .store
                        .accepts(chat, actor)
                        .filter(|&i| {
                            let link = &self.store.links[i];
                            message > link.input_after.max(link.chat.message)
                        })
                        .and_then(|i| {
                            self.store
                                .attribution(i, actor, date, forward)
                                .map(|from| (i, from))
                        })
                    {
                        // Keep a bounded private inbox while a machine or its
                        // catalog is offline. Leave overflow on the provider.
                        let queued: usize = self.store.links.iter().map(|l| l.inbox.len()).sum();
                        if queued >= MAX_INBOX || text.len() > MAX_TEXT_BYTES {
                            break;
                        }
                        let sealed = self
                            .api
                            .as_ref()
                            .ok_or(LOCKED)
                            .and_then(|api| api.inbox_key(&self.store.links[i]))
                            .and_then(|key| {
                                let key = key.for_grant(grant);
                                if file.as_ref().is_some_and(|f| f.voice_seconds.is_some()) {
                                    let consent = self
                                        .store
                                        .account
                                        .as_ref()
                                        .and_then(|a| a.voice.as_ref())
                                        .map(|c| c.key.clone());
                                    key.seal_voice(&voice::Note {
                                        header,
                                        consent,
                                        file,
                                        text,
                                        reservation: None,
                                    })
                                } else {
                                    key.seal_message(access::attributed(&header, text), file)
                                }
                            });
                        let pending = match sealed {
                            Ok(pending) => pending,
                            Err(e) => {
                                if dirty {
                                    self.persist()?;
                                }
                                return Err(e);
                            }
                        };
                        self.store.links[i].inbox.push_back(pending);
                        staged = true;
                    }
                }
                None => {}
            }
            // Only acknowledge consumed updates. A full inbox leaves the
            // blocked update on the provider without rewriting the same store.
            self.store.offset = update.id + 1;
            self.store.last_update = now;
            dirty = true;
            if let Some((chat, text)) = notice {
                // Commit the ACL with the update cursor before sending a receipt.
                self.persist()?;
                dirty = false;
                self.activation.check()?;
                let _ = self
                    .api
                    .as_ref()
                    .ok_or(LOCKED)?
                    .post(chat, text.as_str().into());
                break;
            }
            if staged {
                break;
            }
        }
        if self.store.account.is_none() {
            return Ok(());
        }
        // One input per cycle, rotating independently of output. Keep a
        // failed preflight local to its binding, with no change of recipient.
        for _ in 0..self.store.links.len() {
            let i = self.input_next % self.store.links.len();
            self.input_next = i + 1;
            if self.store.links[i].paused || self.store.links[i].inbox.is_empty() {
                continue;
            }
            match self.receive(i) {
                // receive durably reserved the update and the new offset.
                Ok(true) => dirty = false,
                Ok(false) => continue,
                Err(STATE) if self.stopped => return Err(STATE),
                Err(e) => {
                    let link = &mut self.store.links[i];
                    if self.voice_job.as_ref().is_some_and(|job| job.matches(link)) {
                        self.voice_job = None;
                    }
                    link.problem = Some(e);
                }
            }
            break;
        }
        if dirty {
            self.persist()?;
        }
        // Rotate to keep one busy session from starving quieter conversations.
        for _ in 0..self.store.links.len() {
            let i = self.next % self.store.links.len();
            self.next = i + 1;
            if self.store.links[i].paused {
                continue;
            }
            self.activation.check()?;
            match self.publish(i) {
                Ok(true) => break,
                Ok(false) => continue,
                Err(STATE) => return Err(STATE),
                Err(e) => {
                    let link = &mut self.store.links[i];
                    link.problem = Some(if e == activity::GAP && link.progress.is_some() {
                        "Sending stopped because the original message changed or is unavailable. Reconnect External Chat."
                    } else {
                        e
                    });
                    break;
                }
            }
        }
        Ok(())
    }

    fn receive(&mut self, i: usize) -> Result<bool> {
        let grant = self.store.links[i]
            .inbox
            .front()
            .ok_or(STATE)?
            .grant
            .clone();
        if grant.is_some() {
            if !self.pin_access(i)? {
                return Ok(false);
            }
            self.prune_access();
            if self.store.links[i]
                .inbox
                .front()
                .and_then(|p| p.grant.as_ref())
                != grant.as_ref()
            {
                self.persist()?;
                return Ok(true);
            }
        }
        let run = self.host.prepare(&self.store.links[i].id)?;
        self.activation.check()?;
        let request = Uuid::new_v4().to_string();
        let link = &mut self.store.links[i];
        let key = self
            .api
            .as_ref()
            .ok_or(LOCKED)?
            .inbox_key(link)?
            .for_grant(grant);
        let (text, attachment) = match key.open_message(link.inbox.front().ok_or(STATE)?)? {
            inbox::Input::Ordinary(text, file) => {
                let api = self.api.as_ref().ok_or(LOCKED)?;
                (
                    text,
                    file.as_ref().map(|file| api.download(file)).transpose(),
                )
            }
            inbox::Input::Voice(note) => match self.voice_step(i, &run, &key, note)? {
                voice::Step::Waiting => return Ok(false),
                voice::Step::Ready(text) => (text, Ok(None)),
                voice::Step::Refused(error) => (String::new(), Err(error)),
            },
        };
        self.activation.check()?;
        let link = &mut self.store.links[i];
        let pending = link.inbox.pop_front().ok_or(STATE)?;
        link.id.selection.run = run.clone();
        link.cursor.remember(request.clone());
        // Remove the input and reserve its exact request together. If the
        // process dies after this write, recovery must never submit it again.
        link.sending = true;
        self.persist()?;
        let link = &mut self.store.links[i];
        let result = match attachment {
            Ok(file) => {
                self.host
                    .deliver(&link.id, &run, &text, file.into_iter().collect(), request)
            }
            Err(error) => Err(InputFailure::Refused(error)),
        };
        link.polled = None;
        link.sending = false;
        let mut notice = None;
        // A successful new notice cannot acknowledge an older, unseen one.
        let previous_notice = link.missed_notice.clone();
        link.problem = match result {
            Ok(native) => {
                if let Some(native) = native {
                    link.cursor.remember(native);
                }
                None
            }
            Err(InputFailure::NotStarted(e)) => {
                link.inbox.push_front(pending);
                link.cursor.requests.pop();
                Some(e)
            }
            Err(InputFailure::Refused(e)) => {
                link.missed_notice = Some(Uuid::new_v4().to_string());
                notice = Some(e);
                Some(e)
            }
            Err(InputFailure::Unknown(e)) => {
                link.uncertain = true;
                notice = Some(e);
                Some(e)
            }
        };
        self.persist()?;
        if let Some(e) = notice {
            self.activation.check()?;
            let link = &mut self.store.links[i];
            if self
                .api
                .as_ref()
                .ok_or(LOCKED)?
                .post(link.chat.id, e.into())
                .is_ok()
                && link.missed_notice != previous_notice
            {
                link.missed_notice = previous_notice;
                self.persist()?;
            }
        }
        Ok(true)
    }

    fn publish(&mut self, i: usize) -> Result<bool> {
        let now = chrono::Utc::now().timestamp();
        let link = &mut self.store.links[i];
        if link.progress.as_ref().is_some_and(|p| p.retry_at > now) {
            return Ok(false);
        }
        let Stamp {
            updated_at,
            working,
            title,
        } = self.host.stamp(&link.id)?;
        // A rename need not change the Activity timestamp.
        if self.sync_topic_title(i, &title, now)? {
            return Ok(true);
        }
        let link = &mut self.store.links[i];
        let pending_update = link.progress.as_ref().is_some_and(|p| p.update);
        let poll_seconds = if pending_update || (working && link.cursor.updates_enabled()) {
            3
        } else {
            20
        };
        if (link.progress.is_none() || pending_update)
            && link.polled.is_some_and(|(t, updated)| {
                updated == updated_at && t.elapsed() < Duration::from_secs(poll_seconds)
            })
        {
            return Ok(false);
        }
        let page = self
            .host
            .read(&link.id, link.cursor.seq, link.cursor.updates_enabled())?;
        let (next, message) = page.delivery(&link.cursor, link.progress.as_ref())?;
        // A failed transcript read is not proof of expiry. Keep the confirmed
        // offset until the window recovers or a regular message needs to go.
        let expired = pending_update
            && match &message {
                Some(m) => !m.update,
                None => page.updates_available(),
            };
        if expired {
            link.progress = None;
        }
        let Some(activity::Publication {
            text,
            digest,
            files,
            heading,
            update,
        }) = message
        else {
            if link.progress.as_ref().is_some_and(|p| !p.update) {
                return Err(activity::GAP);
            }
            let catching_up = page.more_journal && next.seq > link.cursor.seq;
            link.polled = (!catching_up).then(|| (Instant::now(), updated_at));
            if link.inbox.is_empty() {
                link.problem = None;
            }
            if expired || next != link.cursor || link.id.selection.run != page.run {
                link.cursor = next;
                link.id.selection.run = page.run;
                self.persist()?;
            }
            return Ok(true);
        };
        let (sent, file_index) = match &link.progress {
            Some(p) if p.digest == digest => (p.sent, p.file_index),
            Some(_) => return Err(activity::GAP),
            None => (0, 0),
        };
        let rest = text.get(sent..).ok_or(activity::GAP)?;
        let api = self.api.as_ref().ok_or(LOCKED)?;
        let count = files.as_ref().map_or(0, activity::Files::len);
        if file_index > count {
            return Err(activity::GAP);
        }
        let mut file_digest = None;
        let (first, file, start) = if let Some(files) = files.filter(|_| file_index < count) {
            let read = match files {
                activity::Files::Receipt { request, .. } => self
                    .host
                    .attachment(&link.id, &page.run, &request, file_index)
                    .map(Some),
                activity::Files::Reply(files) => {
                    let expected = link
                        .progress
                        .as_ref()
                        .and_then(|p| p.file_digest.as_deref());
                    match self
                        .host
                        .reply_file(&link.id, &page.run, &files[file_index])
                    {
                        Ok(file) => {
                            let hash = reply_files::digest(&file);
                            let unchanged = expected.is_none_or(|old| old == hash);
                            file_digest = Some(expected.map_or(hash, str::to_owned));
                            Ok(unchanged.then_some(file))
                        }
                        Err(FILE_READ) => {
                            // A removed or unsupported reply file must not block later messages.
                            file_digest = Some(String::new());
                            Ok(None)
                        }
                        Err(e) => Err(e),
                    }
                }
            };
            match read {
                Ok(Some(file)) => (
                    if sent == 0 { api.caption(rest) } else { "" },
                    Some(file),
                    sent,
                ),
                Ok(None) => (
                    "Zerus could not send this attachment. Check the original file in Activity.",
                    None,
                    sent,
                ),
                Err(error) => {
                    link.progress = Some(Progress {
                        update,
                        digest,
                        sent,
                        file_index,
                        file_digest: link.progress.as_ref().and_then(|p| p.file_digest.clone()),
                        retry_at: retry_deadline(chrono::Utc::now(), 30),
                    });
                    return Err(error);
                }
            }
        } else {
            // Skip complete blank parts, counting their original bytes for retries.
            let mut parts = api.parts(rest).into_iter();
            let mut consumed = sent;
            let first = parts.find(|part| {
                consumed += part.len();
                !part.trim().is_empty()
            });
            let Some(first) = first else {
                if consumed != text.len() {
                    return Err(STATE);
                }
                link.cursor = next;
                link.id.selection.run = page.run;
                link.progress = None;
                link.polled = None;
                if link.inbox.is_empty() {
                    link.problem = None;
                }
                self.persist()?;
                return Ok(true);
            };
            (first, None, consumed - first.len())
        };
        // Last local check before reserving the send. Preflight failure
        // leaves both the cursor and the last confirmed part intact.
        self.host.stamp(&link.id)?;
        self.activation.check()?;
        let prior = std::mem::replace(&mut link.cursor, next);
        link.id.selection.run = page.run;
        link.posting = true;
        link.progress = None;
        link.polled = None;
        self.persist()?;

        let link = &mut self.store.links[i];
        let api = self.api.as_ref().ok_or(LOCKED)?;
        let part = Part {
            text: first,
            heading: heading && start == 0 && file_index == 0,
            update,
        };
        let result = match &file {
            Some(file) => api.post_file(link.chat.id, file, part).map(|_| first.len()),
            // An attachment failure notice advances just that file, not the caption.
            None if file_index < count => api.post(link.chat.id, first.into()).map(|_| 0),
            None => api.post(link.chat.id, part),
        };
        link.posting = false;
        let outcome = match result {
            Ok(bytes) => {
                let consumed = start + bytes;
                let file_index = file_index + usize::from(file_index < count);
                if file_index < count || !text[consumed..].trim().is_empty() {
                    // Progress has its own cursor. Once Telegram has accepted
                    // a part, losing the source must never restart it at zero.
                    if !update {
                        link.cursor = prior;
                    }
                    link.progress = Some(Progress {
                        update,
                        digest,
                        sent: consumed,
                        file_index,
                        file_digest: None,
                        retry_at: 0,
                    });
                }
                if link.inbox.is_empty() {
                    link.problem = None;
                }
                Ok(true)
            }
            Err(PostFailure::Rejected(e, delay)) => {
                link.cursor = prior;
                link.progress = Some(Progress {
                    update,
                    digest,
                    sent,
                    file_index,
                    file_digest,
                    retry_at: retry_deadline(chrono::Utc::now(), delay),
                });
                Err(e)
            }
            Err(PostFailure::Unknown(e)) => {
                link.uncertain = true;
                Err(e)
            }
        };
        self.persist()?;
        outcome
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn retry_deadline_covers_the_entire_requested_delay() {
        let at = |ns| chrono::DateTime::from_timestamp(100, ns).unwrap();
        assert_eq!(retry_deadline(at(0), 1), 101);
        assert_eq!(retry_deadline(at(734_000_000), 1), 102);
        assert_eq!(retry_deadline(at(999_999_999), 33), 134);
        assert_eq!(retry_deadline(at(1), i64::MAX), i64::MAX);
    }

    #[test]
    fn owner_pairing_is_scoped_and_expires() {
        let p = Pending::new(Pairing::Owner {
            bot: Person {
                id: 4,
                name: "agent".into(),
            },
            candidate: None,
        });
        assert!(p.matches(None));
        assert!(!p.matches(Some(&Selection {
            computer: "".into(),
            session: "s".into(),
            run: "r".into(),
            conversation: "c".into()
        })));
        assert!(p.expires > Instant::now());
        assert_ne!(p.nonce, p.ticket);
    }
}
