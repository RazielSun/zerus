//! Ordered audio clips or a single round video. Only a live, explicit Send owns a continuation.
//! A saved speech job without a transcript can only be queried by ID.
use super::*;

const LIMIT: usize = 5; // Five full 120 s recordings fit the 20 MiB draft limit.
pub(super) const CHOOSE: &str = "Choose a transcription provider for a combined message.";
pub(super) const UNCONFIRMED: &str =
    "Delivery is unconfirmed. Check the conversation before discarding the saved recordings.";
const FAILED: &str = "Could not transcribe the recording. The whole draft is still here.";
const PENDING: &str = "Transcription is unconfirmed. Check the recording again before sending.";

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ClipView {
    pub id: String,
    pub duration_ms: usize,
    pub waveform: Vec<u8>,
    pub transcript: String,
    pub checking: bool,
}

#[derive(Clone, Debug)]
pub(super) struct Clip {
    pub view: ClipView,
    pub wav: Arc<[u8]>,
}

#[derive(Default)]
pub(super) struct Composition {
    pub earlier: Vec<Clip>,
    // Recording id -> speech job id. Never synthesize a fresh job on reload.
    pub jobs: HashMap<String, String>,
    pub active: Option<String>,
    pub(super) send: Option<Target>,
    pub handed: bool,
}

#[derive(Clone, Debug)]
pub(super) enum Step {
    Remove(Vec<Clip>, Option<(String, String)>),
    Recognize,
    Next,
    Deliver,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Composed {
    pub target: Target,
    pub recordings: Vec<(Attachment, String)>,
}

pub type Handoff = Arc<dyn Fn(Composed) -> Result<Map<String, Value>, String> + Send + Sync>;

impl VoiceComposer {
    fn latest(&self) -> ClipView {
        ClipView {
            id: self.id.clone(),
            duration_ms: self.pcm.len() / 32,
            waveform: self.waveform.clone(),
            transcript: self.transcript.clone(),
            checking: self.mix.active.as_ref() == Some(&self.id),
        }
    }

    pub(super) fn clips(&self) -> Vec<ClipView> {
        if self.target.draft_only {
            return vec![];
        }
        let mut clips: Vec<_> = self
            .mix
            .earlier
            .iter()
            .map(|clip| {
                let mut view = clip.view.clone();
                view.checking = self.mix.active.as_ref() == Some(&view.id);
                view
            })
            .collect();
        if !self.pcm.is_empty() {
            clips.push(self.latest());
        }
        clips
    }

    pub(super) fn combined(&self) -> bool {
        !self.target.draft_only
            && (self.current.draft_revision.is_some()
                || !self.mix.earlier.is_empty()
                || !self.transcript.is_empty()
                || !self.mix.jobs.is_empty())
    }

    pub(super) fn can_append(&self) -> bool {
        self.state == State::Preview
            && self.rejection.is_empty()
            && !self.needs_save()
            && !self.target.draft_only
            && !self.capture_video
            && self.mix.earlier.len() + 1 < LIMIT
            && self.current.same_conversation(&self.target)
            && !self.mix.handed
    }

    pub(super) fn park(&mut self) {
        self.countdown = None;
        self.effects.push(Effect::StopPlayback);
        self.mix.earlier.push(Clip {
            view: self.latest(),
            wav: voice::wav(&self.pcm).into(),
        });
        self.pcm.clear();
        self.waveform.clear();
        self.seconds = 0;
        self.id.clear();
        self.operation_id.clear();
    }

    pub(super) fn restore_previous(&mut self) {
        let Some(clip) = self.mix.earlier.pop() else {
            self.state = State::Idle;
            return;
        };
        self.id = clip.view.id;
        self.transcript = clip.view.transcript;
        self.waveform = clip.view.waveform;
        self.pcm = clip.wav[44..].to_vec();
        self.seconds = (self.pcm.len() / 32000) as u32;
        self.operation_id = self.id.clone();
        self.state = State::Preview;
    }

    pub(super) fn remove_clip(&mut self, id: String) {
        self.effects.push(Effect::StopPlayback);
        self.countdown = None;
        let mut previous = self.mix.earlier.clone();
        previous.push(Clip {
            view: self.latest(),
            wav: voice::wav(&self.pcm).into(),
        });
        if id == self.id {
            self.restore_previous();
        } else {
            self.mix.earlier.retain(|c| c.view.id != id);
        }
        let job = self.mix.jobs.remove_entry(&id);
        self.state = State::Saving;
        self.save(Then::Step(Step::Remove(previous, job)), false);
    }

    pub(super) fn persist_clips(
        &self,
        form: &mut Map<String, Value>,
        attachments: &mut Vec<Attachment>,
    ) {
        if self.target.draft_only {
            return;
        }
        if !self.mix.jobs.is_empty() {
            form.insert("clip_jobs".into(), json!(self.mix.jobs));
        }
        if self.mix.handed {
            form.insert("combined_handoff".into(), json!(true));
        }
        if self.capture_video || self.mix.earlier.is_empty() {
            return;
        }
        let mut meta = vec![];
        for clip in &self.mix.earlier {
            meta.push(json!({"id":clip.view.id,"text":clip.view.transcript}));
            attachments.push(Attachment {
                name: format!("voice-{}.wav", clip.view.id),
                mime: "audio/wav".into(),
                bytes: clip.wav.clone(),
                reference: String::new(),
            });
        }
        form.insert("earlier_clips".into(), json!(meta));
    }

    pub(super) fn restore_clips(&mut self, meta: &Value, files: &[Attachment]) -> bool {
        if self.target.draft_only {
            return true;
        }
        let items = meta["earlier_clips"]
            .as_array()
            .map_or(&[][..], Vec::as_slice);
        if self.capture_video {
            if !items.is_empty()
                || files.len() != 2
                || files[1].mime != "video/mp4"
                || files[1].name != "video.mp4"
                || !self.valid_video()
            {
                return false;
            }
        } else if meta.get("video").is_some()
            || items.len() + 1 != files.len()
            || files.len() > LIMIT
        {
            return false;
        }
        self.mix.handed = meta["combined_handoff"] == true;
        let mut ids = HashSet::from([self.id.clone()]);
        for (row, file) in items.iter().zip(&files[1..]) {
            let id = text(row, "id").to_owned();
            let wav = &file.bytes;
            if !canonical_uuid(&id)
                || !ids.insert(id.clone())
                || file.name != format!("voice-{id}.wav")
                || !(MIN_PCM_BYTES + 44..=MAX_PCM_BYTES + 44).contains(&wav.len())
                || !wav.starts_with(b"RIFF")
                || &wav[8..16] != b"WAVEfmt "
                || &wav[36..40] != b"data"
                || text(row, "text").len() > MAX_TRANSCRIPT_BYTES
            {
                return false;
            }
            self.mix.earlier.push(Clip {
                view: ClipView {
                    id,
                    duration_ms: (wav.len() - 44) / 32,
                    waveform: preview_waveform(&wav[44..]),
                    transcript: text(row, "text").into(),
                    checking: false,
                },
                wav: wav.clone(),
            });
        }
        if let Some(jobs) = meta.get("clip_jobs") {
            let Ok(saved) = serde_json::from_value::<HashMap<String, String>>(jobs.clone()) else {
                return false;
            };
            if !saved
                .iter()
                .all(|(id, job)| ids.contains(id) && canonical_uuid(job))
            {
                return false;
            }
            self.mix.jobs = saved;
        }
        true
    }

    // A mixed send bypasses the standalone video endpoint. Validate the
    // stored pair before using its audio or attaching the original MP4.
    fn valid_video(&self) -> bool {
        (1..=10 * 1024 * 1024).contains(&self.video.len())
            && (MIN_PCM_BYTES..=1_920_000).contains(&self.pcm.len())
            && self
                .video_meta
                .get("duration_ms")
                .and_then(Value::as_u64)
                .is_some_and(|ms| {
                    (100..=60_000).contains(&ms) && ms.abs_diff(self.pcm.len() as u64 / 32) <= 1000
                })
    }

    pub fn transcribe(&mut self, id: String) -> Vec<Effect> {
        self.cancel_countdown();
        self.begin_clips(Some(id));
        self.take()
    }

    pub(super) fn begin_clips(&mut self, only: Option<String>) {
        if self.state != State::Preview
            || (self.capture_video && (!self.video_supported || !self.combined()))
            || self.target.draft_only
            || !self.rejection.is_empty()
            || !self.current.available
            || self.mix.handed
            || !self.current.same_conversation(&self.target)
        {
            return;
        }
        if self.capture_video && !self.valid_video() {
            self.notice = INVALID_RECORDING.into();
            return;
        }
        let selected = self.selected_profile();
        if selected.is_empty() || direct_profile(&selected) {
            self.notice = CHOOSE.into();
            return;
        }
        if let Some(id) = only.as_ref() {
            if !self
                .clips()
                .iter()
                .any(|clip| &clip.id == id && clip.transcript.is_empty())
            {
                return;
            }
        }
        self.effects.push(Effect::StopPlayback);
        self.notice.clear();
        self.mix.send = only.is_none().then(|| self.current.clone());
        self.advance(only);
    }

    fn advance(&mut self, only: Option<String>) {
        if self.mix.send.as_ref().is_some_and(|target| {
            !self.current.available
                || !self.current.same_conversation(target)
                || self.current.draft_revision != target.draft_revision
        }) {
            self.abort_mix("The draft or session changed. Review the message and send again.");
            return;
        }
        self.state = State::Submitting;
        self.mix.active = only.or_else(|| {
            self.clips()
                .into_iter()
                .find(|c| c.transcript.is_empty())
                .map(|c| c.id)
        });
        if let Some(id) = self.mix.active.as_ref() {
            self.draft_polls = 0;
            if self.mix.jobs.contains_key(id) {
                self.request_clip(false);
            } else {
                self.mix.jobs.insert(id.clone(), (self.ids)());
                self.save(Then::Step(Step::Recognize), false);
            }
        } else if self.mix.send.is_some() {
            self.mix.handed = true;
            self.save(Then::Step(Step::Deliver), false);
        } else {
            self.state = State::Preview;
        }
    }

    fn abort_mix(&mut self, notice: &str) {
        self.mix.active = None;
        self.mix.send = None;
        self.state = State::Preview;
        notice.clone_into(&mut self.notice);
    }

    pub(super) fn step_saved(&mut self, step: Step, ok: bool) {
        if let Step::Remove(previous, job) = step {
            self.state = State::Preview;
            if !ok {
                self.mix.jobs.extend(job);
                self.mix.earlier = previous;
                self.restore_previous();
                self.notice = DISCARD_FAILED.into();
            }
            return;
        }
        if !ok {
            if matches!(step, Step::Recognize) {
                if let Some(id) = &self.mix.active {
                    self.mix.jobs.remove(id);
                }
            }
            self.mix.handed = false;
            self.abort_mix(SAVE_RECORDING_FAILED);
            return;
        }
        match step {
            Step::Recognize => self.request_clip(true),
            Step::Next if self.mix.send.is_some() => self.advance(None),
            Step::Next => self.abort_mix(""),
            Step::Deliver => {
                let Some(target) = self.mix.send.take() else {
                    return;
                };
                let mut recordings = vec![];
                for c in self.clips() {
                    if self.capture_video {
                        // Only the derived audio went to the speech service.
                        // The normal message carries the original once.
                        recordings.push((
                            Attachment {
                                name: format!(
                                    "zerus-video-{}-{}-{}.mp4",
                                    c.id,
                                    c.transcript.len(),
                                    self.video_meta["duration_ms"]
                                ),
                                mime: "video/mp4".into(),
                                bytes: self.video.clone().into(),
                                reference: String::new(),
                            },
                            c.transcript,
                        ));
                        continue;
                    }
                    let wav = if c.id == self.id {
                        voice::wav(&self.pcm).into()
                    } else {
                        self.mix
                            .earlier
                            .iter()
                            .find(|clip| clip.view.id == c.id)
                            .unwrap()
                            .wav
                            .clone()
                    };
                    // A plain file on older clients. Keep the display envelope
                    // below the CLI's 100-character safe filename limit.
                    let envelope: String = c
                        .waveform
                        .as_chunks::<2>()
                        .0
                        .iter()
                        .map(|pair| {
                            char::from_digit(u32::from(pair[0].max(pair[1]) >> 4), 16).unwrap()
                        })
                        .collect();
                    recordings.push((
                        Attachment {
                            name: format!(
                                "zerus-voice-{}-{}-{envelope}.wav",
                                c.id,
                                c.transcript.len()
                            ),
                            mime: "audio/wav".into(),
                            bytes: wav,
                            reference: String::new(),
                        },
                        c.transcript,
                    ));
                }
                let token = self.token(Pending::Handoff {
                    generation: self.generation,
                    key: self.storage_key(),
                    id: self.id.clone(),
                });
                self.effects.push(Effect::Call {
                    token,
                    call: Call::Compose(Box::new(Composed { target, recordings })),
                });
            }
            Step::Remove(..) => unreachable!(),
        }
    }

    pub(super) fn request_clip(&mut self, submit: bool) {
        let Some(id) = self.mix.active.clone() else {
            return;
        };
        let job = &self.mix.jobs[&id];
        let machine = &self.selected_profile["machine_id"];
        let payload = if submit {
            let pcm = if id == self.id {
                &self.pcm[..]
            } else {
                &self
                    .mix
                    .earlier
                    .iter()
                    .find(|c| c.view.id == id)
                    .unwrap()
                    .wav[44..]
            };
            let mut payload = self.selected_profile.clone();
            payload.insert("action".into(), json!("draft_submit"));
            payload.insert("request_id".into(), json!(job));
            payload.insert("audio".into(), voice::audio(pcm));
            Value::Object(payload)
        } else {
            json!({"action":"draft_status","machine_id":machine,"job_id":job})
        };
        let token = self.token(Pending::Clip {
            generation: self.generation,
            id,
        });
        self.effects.push(Effect::Call {
            token,
            call: Call::Clip {
                host: self.target.host.clone(),
                payload,
            },
        });
    }

    pub(super) fn clip_answer(&mut self, id: &str, reply: Result<Map<String, Value>, String>) {
        if self.mix.active.as_deref() != Some(id) {
            return;
        }
        let reply = Value::Object(reply.unwrap_or_default());
        if reply["schema"] != 1 || reply["job_id"] != self.mix.jobs[id] {
            self.abort_mix(PENDING);
            return;
        }
        let transcript = text(&reply, "text").trim();
        match text(&reply, "state") {
            "queued" | "running" if self.draft_polls < DRAFT_POLLS => {
                self.draft_polls += 1;
                let token = self.token(Pending::Poll {
                    generation: self.generation,
                });
                self.effects.push(Effect::PollLater { token });
            }
            "completed" if !transcript.is_empty() && transcript.len() <= MAX_TRANSCRIPT_BYTES => {
                if id == self.id {
                    transcript.clone_into(&mut self.transcript);
                } else if let Some(c) = self.mix.earlier.iter_mut().find(|c| c.view.id == id) {
                    transcript.clone_into(&mut c.view.transcript);
                }
                self.save(Then::Step(Step::Next), false);
            }
            "failed" | "cancelled" | "completed" => {
                self.mix.jobs.remove(id);
                self.abort_mix(FAILED);
                self.save(Then::Selection, false);
            }
            _ => self.abort_mix(PENDING),
        }
    }

    pub(super) fn handoff_answer(
        &mut self,
        generation: u64,
        key: String,
        id: String,
        reply: Result<Map<String, Value>, String>,
    ) {
        let accepted = reply
            .as_ref()
            .is_ok_and(|r| r.get("accepted") == Some(&Value::Bool(true)));
        if generation != self.generation
            && !(self.storage_key() == key && self.id == id && self.mix.handed)
        {
            if accepted && self.storage_key() != key {
                self.effects.push(Effect::Save {
                    token: 0,
                    key,
                    draft: Box::new(StoredDraft::default()),
                });
            }
            return;
        }
        if accepted {
            self.clear(Some(Then::Accepted));
        } else if let Err(error) = reply {
            self.mix.handed = false;
            self.abort_mix(&error);
            self.save(Then::Selection, false);
        } else {
            self.state = State::Uncertain;
            self.notice = UNCONFIRMED.into();
        }
    }
}
