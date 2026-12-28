//! Only the native messaging host joins a verified voice note to a speech
//! profile. The adapter owns the download. Speech never receives bot credentials.
use super::*;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    mpsc, Arc,
};
use zerus_client_core::voice::{
    transcription::{self, Failure, Provider},
    MAX_SECONDS,
};

pub(super) const OFF: &str =
    "Voice notes are off. Choose a provider in Telegram settings in Zerus.";
pub(super) const CHANGED: &str = "The voice provider or session changed. Check Telegram settings in Zerus and resend the voice note.";
pub(super) const FAILED: &str =
    "Could not transcribe the voice note. Check the voice provider in Zerus or send text.";
pub(super) const INVALID: &str =
    "Send a Telegram voice note in Ogg Opus format, up to 2 minutes long.";
pub(super) const EMPTY: &str = "No speech was recognized. Record another voice note or send text.";
pub(super) const UNSAFE: &str =
    "Zerus could not send this transcript as a message. Please send text.";

#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Consent {
    pub key: String,
    pub provider: Provider,
}

#[derive(Serialize, Deserialize)]
pub(super) struct Note {
    #[serde(default)]
    pub header: String,
    pub consent: Option<String>,
    pub file: Option<RemoteFile>,
    pub text: String,
    pub reservation: Option<Reservation>,
}

#[derive(Serialize, Deserialize)]
pub(super) struct Reservation {
    request: String,
    run: String,
}

pub(super) fn same_run(note: &Note, run: &str) -> bool {
    note.reservation.as_ref().is_some_and(|r| r.run == run)
}

pub(super) enum Step {
    Waiting,
    Ready(String),
    Refused(&'static str),
}

pub(super) type Download = Box<dyn FnOnce() -> Result<Attachment> + Send>;
pub(super) type Recognize =
    Box<dyn FnOnce(&Provider, &str, Option<Download>, &dyn Fn() -> bool) -> Result<String> + Send>;

pub(super) fn recognizer(host: Host, id: Identity, run: String) -> Recognize {
    Box::new(move |provider, request, download, enabled| {
        let active = || {
            enabled()
                && host
                    .current(&id)
                    .is_ok_and(|row| row.run_id.as_ref() == Some(&run))
        };
        if !active() {
            return Err(CHANGED);
        }
        let pcm = match download {
            Some(download) => {
                let file = download()?;
                if !active() {
                    return Err(CHANGED);
                }
                Some(transcription::decode_ogg(&file.bytes).map_err(|_| INVALID)?)
            }
            None => None,
        };
        transcription::transcribe(
            &zerus_client_core::default_hgs(),
            provider,
            request,
            pcm.as_deref(),
            active,
        )
        .map_err(|error| match error {
            Failure::Changed => CHANGED,
            Failure::NoSpeech => EMPTY,
            _ => FAILED,
        })
    })
}

// At most one speech job per bot. Other threads keep polling and delivering
// while this binding's head waits for its own result.
pub(super) struct Job {
    binding: String,
    pub batch: Option<String>,
    request: String,
    result: mpsc::Receiver<Result<String>>,
    cancelled: Arc<AtomicBool>,
}

impl Drop for Job {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Release);
    }
}

impl Job {
    pub(super) fn matches(&self, link: &Binding) -> bool {
        !link.paused && self.binding == link.key && link.inbox.iter().any(|p| p.batch == self.batch)
    }
}

impl<A: Adapter, H: Sessions> Worker<A, H> {
    pub(super) fn voice_step(
        &mut self,
        i: usize,
        index: usize,
        run: &str,
        key: &inbox::Key,
        mut note: Note,
    ) -> Result<Step> {
        let link = &self.store.links[i];
        let batch = link.inbox[index].batch.clone();
        if self
            .voice_job
            .as_ref()
            .is_some_and(|job| !job.matches(link) || job.batch != batch)
        {
            return Ok(Step::Waiting);
        }
        let Some(expected) = &note.consent else {
            return Ok(Step::Refused(OFF));
        };
        let Some(consent) = self
            .store
            .account
            .as_ref()
            .and_then(|a| a.voice.as_ref())
            .filter(|c| &c.key == expected)
        else {
            return Ok(Step::Refused(CHANGED));
        };
        if note.reservation.as_ref().is_some_and(|r| r.run != run) {
            if self.voice_job.as_ref().is_some_and(|j| j.matches(link)) {
                self.voice_job = None;
            }
            return Ok(Step::Refused(CHANGED));
        }
        let Some(file) = &note.file else {
            // The transcript is already sealed. A failed delivery preflight
            // may revisit this item, but must never resubmit its audio.
            return Ok(Step::Ready(access::attributed(&note.header, note.text)));
        };
        if file
            .voice_seconds
            .is_none_or(|s| s > u64::from(MAX_SECONDS))
        {
            return Ok(Step::Refused(INVALID));
        }
        if let Some(job) = &self.voice_job {
            if !job.matches(link) {
                return Ok(Step::Waiting);
            }
            if note
                .reservation
                .as_ref()
                .is_none_or(|r| r.request != job.request)
            {
                return Err(STATE);
            }
            let result = match job.result.try_recv() {
                Ok(result) => result,
                Err(mpsc::TryRecvError::Empty) => return Ok(Step::Waiting),
                Err(mpsc::TryRecvError::Disconnected) => Err(FAILED),
            };
            self.voice_job = None;
            let transcript = match result {
                Ok(text) => text,
                Err(error) => return Ok(Step::Refused(error)),
            };
            let transcript = transcript.trim();
            if transcript.is_empty() {
                return Ok(Step::Refused(EMPTY));
            }
            if !note.text.is_empty() {
                note.text.push('\n');
            }
            note.text.push_str(transcript);
            if note
                .text
                .chars()
                .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
                || zerus_client_core::send::is_terminal_command(&note.text)
            {
                return Ok(Step::Refused(UNSAFE));
            }
            if note.text.len() > MAX_TEXT_BYTES {
                return Ok(Step::Refused(UNSAFE));
            }
            note.file = None;
            let Ok(mut saved) = key.seal_voice(&note) else {
                return Ok(Step::Refused(UNSAFE));
            };
            saved.reply_to = self.store.links[i].inbox[index].reply_to;
            self.store.links[i].inbox[index] = saved;
            self.persist()?;
            return Ok(Step::Ready(access::attributed(&note.header, note.text)));
        }

        let provider = consent.provider.clone();
        let recognize = self.host.recognizer(&link.id, run);
        let binding = link.key.clone();
        let mut download = None;
        let request = match &note.reservation {
            Some(reserved) => reserved.request.clone(),
            None => {
                let request = Uuid::new_v4().to_string();
                download = Some(
                    self.api
                        .as_ref()
                        .ok_or(LOCKED)?
                        .deferred_download(file.clone()),
                );
                note.reservation = Some(Reservation {
                    request: request.clone(),
                    run: run.into(),
                });
                // prepare() already verified this run, including any resume.
                // Keep subsequent polling on the cheap catalog check.
                self.store.links[i].id.selection.run = run.to_owned();
                let mut saved = key.seal_voice(&note)?;
                saved.reply_to = self.store.links[i].inbox[index].reply_to;
                self.store.links[i].inbox[index] = saved;
                self.persist()?;
                request
            }
        };
        self.activation.check()?;
        let activation = self.activation.clone();
        let (tx, result) = mpsc::sync_channel(1);
        let cancelled = Arc::<AtomicBool>::default();
        let job = Job {
            binding,
            batch,
            request: request.clone(),
            result,
            cancelled: cancelled.clone(),
        };
        let started = std::thread::Builder::new()
            .name("voice-note".into())
            .spawn(move || {
                let active = || !cancelled.load(Ordering::Acquire) && activation.check().is_ok();
                let _ = tx.send(recognize(&provider, &request, download, &active));
            });
        if started.is_err() {
            return Ok(Step::Refused(FAILED));
        }
        self.voice_job = Some(job);
        Ok(Step::Waiting)
    }
}
