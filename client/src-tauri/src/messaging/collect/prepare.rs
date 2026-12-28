use super::*;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    mpsc::{self, Receiver, TryRecvError},
    Arc,
};

use zerus_client_core::attachments::{MAX_ATTACHMENT_BYTES, MAX_TOTAL_BYTES};

// One bounded in-memory cache per adapter. File bytes and URLs never enter
// the store. A download can complete out of order without reordering input.
pub(in crate::messaging) struct Transfers {
    pub(super) id: String,
    files: Vec<Download>,
    total: usize,
    cancelled: Arc<AtomicBool>,
}
impl Drop for Transfers {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Release);
    }
}

enum Download {
    Pending(Receiver<Result<Attachment>>),
    Ready(Attachment),
}

impl Transfers {
    fn fetch<A: Adapter>(
        &mut self,
        api: &A,
        files: &[RemoteFile],
        activation: &runtime::Activation,
        downloads: &Arc<tokio::sync::Semaphore>,
    ) -> Result<Option<Vec<Attachment>>> {
        let mut running = 0;
        for slot in &mut self.files {
            let Download::Pending(rx) = slot else {
                continue;
            };
            match rx.try_recv() {
                Ok(Ok(file)) => {
                    self.total += file.bytes.len();
                    if file.bytes.len() > MAX_ATTACHMENT_BYTES || self.total > MAX_TOTAL_BYTES {
                        return Err(cards::TOO_LARGE);
                    }
                    *slot = Download::Ready(file);
                }
                Ok(Err(e)) => return Err(e),
                Err(TryRecvError::Disconnected) => return Err(UNAVAILABLE),
                Err(TryRecvError::Empty) => running += 1,
            }
        }
        for file in files.iter().skip(self.files.len()).take(3 - running) {
            let Ok(permit) = downloads.clone().try_acquire_owned() else {
                break;
            };
            let cancelled = self.cancelled.clone();
            let get = api.deferred_download(file.clone());
            let (tx, rx) = mpsc::sync_channel(1);
            let active = activation.clone();
            std::thread::Builder::new()
                .name("chat-download".into())
                .spawn(move || {
                    let _permit = permit;
                    if !cancelled.load(Ordering::Acquire) && active.check().is_ok() {
                        let _ = tx.send(get());
                    }
                })
                .map_err(|_| UNAVAILABLE)?;
            self.files.push(Download::Pending(rx));
            running += 1;
        }
        if running > 0 || self.files.len() != files.len() {
            return Ok(None);
        }
        Ok(Some(
            self.files
                .iter()
                .filter_map(|s| match s {
                    Download::Ready(a) => Some(a.clone()),
                    _ => None,
                })
                .collect(),
        ))
    }
}

pub(in crate::messaging) enum Prepared {
    Wait,
    Reject(ResultKind),
    Send(String, Vec<Attachment>),
}

impl<A: Adapter, H: Sessions> Worker<A, H> {
    pub(in crate::messaging) fn prepare_collection(
        &mut self,
        i: usize,
        j: usize,
        run: &str,
        key: &inbox::Key,
        positions: &[usize],
    ) -> Result<Prepared> {
        let b = &self.store.links[i].batches[j];
        if b.phase == Phase::Retry {
            return Ok(Prepared::Wait);
        }
        let id = b.id.clone();
        let ready = b.phase == Phase::Ready;
        if positions.len() != b.count {
            return Err(STATE);
        }
        let mut files = Vec::new();
        let mut parts = Vec::new();
        let mut voice = None;
        for &idx in positions {
            match key.open_message(&self.store.links[i].inbox[idx])? {
                inbox::Input::Ordinary(mut text, file) => {
                    if let Some(file) = file {
                        files.push(file);
                        if positions.len() > 1 {
                            text = format!(
                                "{}\n{text}",
                                render(&text!("Attachment %1", files.len() as i64))
                            );
                        }
                    }
                    parts.push(text);
                }
                inbox::Input::Voice(note) if note.file.is_some() => {
                    if voice.is_none() {
                        voice = Some((idx, note));
                    }
                }
                inbox::Input::Voice(note) => {
                    if note.consent.as_ref()
                        != self
                            .store
                            .account
                            .as_ref()
                            .and_then(|a| a.voice.as_ref())
                            .map(|c| &c.key)
                        || note.consent.is_none()
                        || !voice::same_run(&note, run)
                    {
                        return Ok(Prepared::Reject(ResultKind::Voice));
                    }
                    parts.push(access::attributed(&note.header, note.text));
                }
            }
        }
        if files
            .iter()
            .map(|f| f.size.unwrap_or(0).min(MAX_TOTAL_BYTES as u64 + 1))
            .sum::<u64>()
            > MAX_TOTAL_BYTES as u64
            || files
                .iter()
                .any(|f| f.size.is_some_and(|s| s > MAX_ATTACHMENT_BYTES as u64))
        {
            return Ok(Prepared::Reject(ResultKind::TooLarge));
        }
        let attachments = if files.is_empty() {
            Some(Vec::new())
        } else {
            if self.transfers.as_ref().is_some_and(|t| t.id != id) {
                // A submitted message takes priority over an idle draft.
                let other = self.transfers.as_ref().unwrap();
                if !ready
                    || self.store.links.iter().enumerate().any(|(idx, l)| {
                        idx != i
                            && l.batches.iter().any(|b| {
                                b.id == other.id
                                    && b.phase == Phase::Ready
                                    && b.waiting_run.is_none()
                                    && !b.unavailable
                            })
                    })
                {
                    return Ok(Prepared::Wait);
                }
                self.transfers = None;
            }
            let cache = self.transfers.get_or_insert_with(|| Transfers {
                id: id.clone(),
                files: Vec::new(),
                total: 0,
                cancelled: Arc::default(),
            });
            match cache.fetch(
                self.api.as_ref().ok_or(LOCKED)?,
                &files,
                &self.activation,
                &self.downloads,
            ) {
                Ok(files) => files,
                Err(cards::TOO_LARGE) => return Ok(Prepared::Reject(ResultKind::TooLarge)),
                Err(_) => {
                    self.transfers = None;
                    let b = &mut self.store.links[i].batches[j];
                    b.resume = Some(b.phase);
                    b.phase = Phase::Retry;
                    if self
                        .voice_job
                        .as_ref()
                        .is_some_and(|job| job.batch.as_ref() == Some(&id))
                    {
                        self.voice_job = None;
                    }
                    b.next_edit = 0;
                    self.persist()?;
                    return Ok(Prepared::Wait);
                }
            }
        };
        if let Some((idx, note)) = voice {
            return match self.voice_step(i, idx, run, key, note)? {
                voice::Step::Waiting | voice::Step::Ready(_) => Ok(Prepared::Wait),
                voice::Step::Refused(_) => Ok(Prepared::Reject(ResultKind::Voice)),
            };
        }
        if attachments.is_some() {
            self.store.links[i].batches[j].warmed = true;
        }
        let Some(files) = attachments.filter(|_| ready) else {
            return Ok(Prepared::Wait);
        };
        let body = parts
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join("\n\n");
        if body.len() > 4 * MAX_TEXT_BYTES {
            return Ok(Prepared::Reject(ResultKind::TooLarge));
        }
        Ok(Prepared::Send(body, files))
    }
}
