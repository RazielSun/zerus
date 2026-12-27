//! Finish an armed send at an explicit session switch. Keep the original
//! state until the last transcription, delivery and receipt save settle.
use super::{Effect, Pending, State, Target, Then, VoiceComposer, TARGET_CHANGED};

const MAX_SENDING: usize = 4;

impl Target {
    /// Fresh native facts must still match the approved session and editor.
    pub fn permits_send_to(&self, original: &Self) -> bool {
        self.available
            && self.same_conversation(original)
            && self.session_id == original.session_id
            && self.draft_revision == original.draft_revision
            && (self.warning.is_empty() || !original.warning.is_empty())
    }
}

impl VoiceComposer {
    /// Called by the desktop selection handler, never by profile discovery,
    /// focus changes, restoring a draft or an arbitrary target update.
    pub fn leaving_session(&mut self, current: &Target) -> Vec<Effect> {
        if current.key != self.loaded_key || self.current.draft_only {
            return Vec::new();
        }
        let Some(send) = self.countdown.take() else {
            return Vec::new();
        };
        if !current.permits_send_to(&send.target) {
            self.notice = TARGET_CHANGED.into();
        } else {
            let effects = self.finish_countdown(send);
            if !effects.is_empty() || self.notice.is_empty() {
                return effects;
            }
        }
        vec![self.background_failure()]
    }

    fn background_failure(&self) -> Effect {
        Effect::BackgroundFailure {
            session: self.target.session.clone(),
            detail: self.notice.clone(),
        }
    }

    fn send_in_progress(&self) -> bool {
        self.mix.send.is_some()
            || (self.mix.handed && matches!(self.state, State::Submitting | State::Saving))
            || self.pending.values().any(|pending| match pending {
                Pending::Save {
                    generation,
                    then: Then::Send { .. } | Then::Accepted | Then::Refusal,
                    ..
                } => *generation == self.generation,
                Pending::Voice {
                    generation,
                    request,
                    ..
                } => {
                    *generation == self.generation
                        && request.get("action").and_then(|v| v.as_str()) == Some("submit")
                }
                _ => false,
            })
    }

    // Only the foreground slot runs code. Its ID generator and token sequence
    // are shared by all sessions, so even late replies cannot alias another job.
    fn swap_session(&mut self, other: &mut Self) {
        use std::mem::swap;
        swap(self, other);
        swap(&mut self.ids, &mut other.ids);
        swap(&mut self.tokens, &mut other.tokens);
        swap(&mut self.sending, &mut other.sending);
    }

    pub(super) fn select_session(&mut self, key: &str) {
        if key == self.loaded_key {
            return;
        }
        let sending = self.send_in_progress();
        let returning = self.sending.iter().position(|c| c.loaded_key == key);
        if !sending && returning.is_none() {
            return;
        }
        let mut next = match returning {
            Some(i) => self.sending.swap_remove(i),
            None => Self::new(|| unreachable!("only the active slot generates request IDs")),
        };
        if !sending {
            // Complete the usual recorder teardown when returning to a send
            // that is still in progress. Never reload its stale disk snapshot.
            self.effects.push(Effect::CancelRecorder);
            self.effects.push(Effect::StopPlayback);
        }
        self.swap_session(&mut next);
        self.effects.append(&mut next.effects);
        if sending {
            self.sending.push(next);
        }
    }

    pub(super) fn has_send_capacity(&self) -> bool {
        self.sending.len() < MAX_SENDING
    }

    pub(super) fn reply(
        &mut self,
        token: u64,
        apply: impl FnOnce(&mut Self) -> Vec<Effect>,
    ) -> Vec<Effect> {
        let Some(index) = self
            .sending
            .iter()
            .position(|c| c.pending.contains_key(&token))
        else {
            return apply(self);
        };
        let mut job = self.sending.swap_remove(index);
        self.swap_session(&mut job);
        let mut effects = apply(self);
        self.swap_session(&mut job);
        if job.send_in_progress() {
            self.sending.push(job);
        } else if !job.notice.is_empty() && matches!(job.state, State::Preview | State::Uncertain) {
            effects.push(job.background_failure());
        }
        effects
    }
}
