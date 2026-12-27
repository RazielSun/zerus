//! Voice uses this composer's current authoritative target and local-row owner.
//! Recording locks edits and text sends, without persisting any recording flag.
use super::Composers;
use zerus_client_core::voice_composer::Target;

/// A live host must explicitly support the pre-conversation voice contract.
/// Reuse the text composer's exact first-input checks after every reconnect.
pub(super) fn first_ready(ctx: &super::send::Context, composer: &super::Composer) -> bool {
    let Some(details) = ctx.details.as_deref() else { return false };
    ctx.row.agent == "codex"
        && details["first_voice_can_send"] == true
        && ctx.session.subagent.is_none()
        && !composer.uncertain
        && composer.handed.is_none()
        && ctx.session.name == ctx.row.name
        && ctx.session.session_id.as_deref().is_some_and(|id| !id.is_empty() && details["session_id"] == id)
        && super::send::first_input_details(&ctx.row, details)
}

impl Composers {
    pub(crate) fn voice_target(&self, handle: u64) -> Option<Target> {
        let hub = self.lock();
        let ctx = self.context(&hub)?;
        let (_, input_visible) = self.question_part(&hub);
        let composer = hub.composers.get(&ctx.key).filter(|c| c.handle == handle)?;
        let unsupported = cfg!(windows) && ctx.session.computer.is_empty()
            && !matches!(ctx.row.agent.as_str(), "codex" | "claude" | "kimi");
        let reason = if unsupported {
            "Voice messages are available for local Codex, Claude and Kimi sessions.".into()
        } else {
            ctx.reason().unwrap_or_default()
        };
        let details = ctx.details.as_deref().unwrap_or(&serde_json::Value::Null);
        let warning = if zerus_client_core::cache::expired(details, self.now()) {
            format!(
                "{}\n\nSend this voice message with the full conversation context?",
                zerus_client_core::cache::warning(details, self.now())
            )
        } else {
            String::new()
        };
        let (run, conversation) = (ctx.run(), ctx.conversation());
        let archived = ctx.session.archived();
        let first_message = conversation.is_empty()
            && first_ready(&ctx, composer)
            && matches!(self.manual_send(&hub, &ctx, composer), super::outbox::ManualSend::Direct);
        Some(Target {
            legacy_key: super::legacy_draft_key(&ctx.session).unwrap_or_default(),
            key: ctx.key,
            host: ctx.session.computer,
            session: ctx.session.name,
            run,
            conversation,
            first_message,
            session_id: ctx.session.session_id.unwrap_or_default(),
            available: ctx.online
                && !archived
                && reason.is_empty()
                && input_visible
                && composer.loaded
                && !composer.sending
                && composer.waiting.is_none()
                && !composer.renaming
                && !composer.attaching,
            reason,
            warning,
            draft_only: false,
            draft_revision: None,
        })
    }

    pub(crate) fn voice_recording(&self, owner: &str, key: Option<&str>) {
        let mut hub = self.lock();
        let mut changed = false;
        for composer in hub.composers.values_mut() {
            let next = if Some(composer.key.as_str()) == key {
                Some(owner.to_owned())
            } else if composer.recording_owner.as_deref() == Some(owner) {
                None
            } else {
                continue;
            };
            if composer.recording_owner != next {
                composer.recording_owner = next;
                changed = true;
            }
        }
        drop(hub);
        if changed {
            self.changed();
        }
    }

    pub(crate) fn voice_message(&self, key: &str, message: &serde_json::Value) {
        self.lock().local.voice_message(key, message);
        self.changed();
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Composer, Hub};
    use super::*;

    #[test]
    fn recording_is_an_in_memory_edit_and_send_lock() {
        let mut composer = Composer::new(1, "peer\ncodex/example/review".into());
        composer.loaded = true;
        assert!(!composer.busy());
        composer.recording_owner = Some("private-voice-owner".into());
        assert!(composer.busy());
        assert!(!composer.stored().sending);
        let mut hub = Hub::default();
        hub.composers.insert(composer.key.clone(), composer);
        assert!(Composers::editable(&mut hub, 1).is_none());
        hub.composers.values_mut().next().unwrap().recording_owner = None;
        assert!(Composers::editable(&mut hub, 1).is_some());
    }
}
