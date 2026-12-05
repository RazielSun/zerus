//! Frozen previous-main verifier for the deferred-send v1 compatibility control.
//!
//! Source: commit 97faada3a4f0f1c81b234970c4909c29d5bc1c7c,
//! `client/core/src/operation_recovery/deferred_input.rs` and
//! `client/core/src/desktop/deferred_send.rs`. The types and validation rules
//! are copied from that revision, without importing their current nested types.
//! The adapter accepts the producer's serialized intent and calls the frozen
//! `verify_original` path; service-only request sizing is outside that path.

mod deferred_input {
    use serde::{Deserialize, Serialize};
    use serde_json::json;
    use sha2::{Digest, Sha256};

    fn canonical_uuid(value: &str) -> bool {
        uuid::Uuid::parse_str(value).is_ok_and(|id| id.to_string() == value)
    }
    fn sha256(bytes: &[u8]) -> String {
        format!("{:x}", Sha256::digest(bytes))
    }

    pub const VERSION: u32 = 1;
    pub const COMPACT_TO_SEND_VERSION: u32 = 2;
    pub const SESSION_RESUME_VERSION: u32 = 3;
    pub const ACTION_RECEIPTS: &str = "action_receipts";
    const MAX_ID: usize = 512;

    #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
    #[serde(rename_all = "snake_case")]
    pub enum Kind {
        Send,
        Answer,
        CompactToSend,
        ResumeToSend,
    }

    impl Kind {
        pub fn receipts(self) -> &'static str {
            match self {
                Self::Send => "input_receipts",
                Self::Answer => "question_receipts",
                Self::CompactToSend => "compact_receipts",
                Self::ResumeToSend => "resume_input",
            }
        }
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
    #[serde(rename_all = "snake_case")]
    pub enum Start {
        Resume,
        ResumeCompact,
        Fresh,
    }

    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    #[serde(deny_unknown_fields)]
    pub struct Question {
        pub id: String,
        pub identity_sha256: String,
    }

    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    #[serde(deny_unknown_fields)]
    pub struct Checkpoint {
        pub version: u32,
        pub kind: Kind,
        pub request_id: String,
        pub receipts: String,
        pub draft_revision: u64,
        pub message_sha256: String,
        pub run_id: String,
        pub conversation_id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub question: Option<Question>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub start: Option<Start>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub retry_of: Option<String>,
        pub consent: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub send_request_id: Option<String>,
    }

    impl Checkpoint {
        pub fn receipt_family(&self) -> &'static str {
            if self.version == SESSION_RESUME_VERSION {
                ACTION_RECEIPTS
            } else {
                self.kind.receipts()
            }
        }

        pub fn valid(&self) -> bool {
            let id = |value: &str| value.len() <= MAX_ID && !value.chars().any(char::is_control);
            let paired = |send: &str| canonical_uuid(send) && send != self.request_id;
            let version = match (self.version, self.send_request_id.as_deref()) {
                (VERSION, None) => true,
                (COMPACT_TO_SEND_VERSION, Some(send)) => {
                    self.kind == Kind::CompactToSend && paired(send)
                }
                (SESSION_RESUME_VERSION, Some(send)) => {
                    self.kind == Kind::ResumeToSend && self.start == Some(Start::Resume) && paired(send)
                }
                _ => false,
            };
            version
                && canonical_uuid(&self.request_id)
                && self.receipts == self.receipt_family()
                && digest(&self.message_sha256)
                && id(&self.run_id)
                && id(&self.conversation_id)
                && self
                    .retry_of
                    .as_deref()
                    .is_none_or(|row| !row.is_empty() && id(row))
                && match (&self.question, self.kind) {
                    (Some(question), Kind::Answer) => {
                        !question.id.is_empty() && id(&question.id) && digest(&question.identity_sha256)
                    }
                    (None, Kind::Answer) | (Some(_), _) => false,
                    (None, _) => true,
                }
                && (self.start.is_some() == (self.kind == Kind::ResumeToSend))
        }
    }

    fn digest(value: &str) -> bool {
        value.len() == 64
            && value
                .bytes()
                .all(|b| b.is_ascii_digit() || b'a' <= b && b <= b'f')
    }

    pub fn message_sha256<'a>(
        text: &str,
        attachments: impl IntoIterator<Item = (&'a str, &'a str, &'a str, &'a [u8])>,
    ) -> String {
        let files: Vec<_> = attachments
            .into_iter()
            .map(|(name, mime, reference, bytes)| json!([name, mime, reference, sha256(bytes)]))
            .collect();
        let body = json!({"text": text, "attachments": files});
        sha256(
            &[
                b"zerus-deferred-input-message-v1\0".as_slice(),
                body.to_string().as_bytes(),
            ]
            .concat(),
        )
    }
}

mod deferred_send {
    use super::deferred_input;
    use serde::{Deserialize, Serialize};
    use sha2::{Digest, Sha256};

    fn canonical_uuid(value: &str) -> bool {
        uuid::Uuid::parse_str(value).is_ok_and(|id| id.to_string() == value)
    }
    fn decode_base64(value: &str) -> Option<Vec<u8>> {
        if value.len() % 4 != 0 {
            return None;
        }
        let mut output = Vec::with_capacity(value.len() / 4 * 3);
        for (index, chunk) in value.as_bytes().chunks(4).enumerate() {
            let last = index + 1 == value.len() / 4;
            let padding = chunk.iter().rev().take_while(|byte| **byte == b'=').count();
            if padding > 2 || (!last && padding != 0) || chunk[..chunk.len() - padding].contains(&b'=') {
                return None;
            }
            let mut values = [0u32; 4];
            for (slot, byte) in chunk.iter().enumerate() {
                if slot >= 2 && slot + padding >= 4 {
                    continue;
                }
                values[slot] = match byte {
                    b'A'..=b'Z' => (byte - b'A') as u32,
                    b'a'..=b'z' => (byte - b'a' + 26) as u32,
                    b'0'..=b'9' => (byte - b'0' + 52) as u32,
                    b'+' => 62,
                    b'/' => 63,
                    b'=' => 0,
                    _ => return None,
                };
            }
            if padding == 1 && values[2] & 3 != 0 || padding == 2 && values[1] & 15 != 0 {
                return None;
            }
            let packed = values[0] << 18 | values[1] << 12 | values[2] << 6 | values[3];
            output.push((packed >> 16) as u8);
            if padding < 2 {
                output.push((packed >> 8) as u8);
            }
            if padding == 0 {
                output.push(packed as u8);
            }
        }
        Some(output)
    }

    const MAX_TEXT: usize = 64 * 1024;
    const MAX_FILES: usize = 8;
    const MAX_FILE: usize = 10 * 1024 * 1024;
    const MAX_TOTAL: usize = 20 * 1024 * 1024;

    #[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
    #[serde(deny_unknown_fields)]
    pub struct Scope {
        pub configuration: String,
        pub service_epoch: String,
    }
    impl Scope {
        pub fn valid(&self) -> bool {
            digest(&self.configuration) && uuid(&self.service_epoch)
        }
    }

    #[derive(Clone, Deserialize, Serialize, PartialEq, Eq)]
    #[serde(deny_unknown_fields)]
    pub struct Intent {
        pub scope: Scope,
        pub session: String,
        pub request_id: String,
        pub checkpoint: String,
        pub original: String,
    }

    #[derive(Deserialize, Serialize)]
    #[serde(deny_unknown_fields)]
    struct Attachment {
        name: String,
        mime: String,
        data_base64: String,
        #[serde(default)]
        reference: String,
    }
    #[derive(Deserialize, Serialize)]
    #[serde(deny_unknown_fields)]
    struct Send {
        request_id: String,
        text: String,
        expected_run_id: String,
        #[serde(default)]
        expected_conversation_id: String,
        #[serde(default)]
        attachments: Vec<Attachment>,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        expected_compaction_id: String,
    }

    #[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
    #[serde(deny_unknown_fields)]
    pub struct Plan {
        pub session: String,
        pub request_id: String,
        pub run_id: String,
        pub conversation_id: String,
        pub message_sha256: String,
        pub input_sha256: String,
    }
    impl Plan {
        pub fn valid(&self) -> bool {
            local_session(&self.session)
                && uuid(&self.request_id)
                && identity(&self.run_id)
                && !self.run_id.is_empty()
                && identity(&self.conversation_id)
                && digest(&self.message_sha256)
                && digest(&self.input_sha256)
        }
        pub fn fingerprint(&self) -> Option<String> {
            self.valid()
                .then(|| hash(&serde_json::to_vec(self).expect("fixed send plan")))
        }
    }

    #[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
    #[serde(rename_all = "snake_case")]
    pub enum Kind {
        DeferredSend,
        RouteQuestion,
    }

    #[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
    #[serde(deny_unknown_fields)]
    pub struct Binding {
        pub kind: Kind,
        pub schema: u32,
        pub configuration: String,
        pub session: String,
        pub request_id: String,
        pub run_id: String,
        pub conversation_id: String,
        pub source_sha256: String,
        pub checkpoint_sha256: String,
        pub message_sha256: String,
        pub input_sha256: String,
        pub plan_sha256: String,
        pub consent_sha256: String,
    }

    pub struct Verified {
        pub intent: Intent,
        pub plan: Plan,
        pub binding: Binding,
    }

    fn recorded_tag_problem(tag: &str) -> bool {
        tag.is_empty()
            || tag.trim() != tag
            || tag.chars().any(|c| matches!(c, '/' | ':' | '.') || c.is_control())
    }
    fn session_name(value: &str) -> bool {
        let parts: Vec<_> = value.split('/').collect();
        value.len() <= 512
            && (2..=3).contains(&parts.len())
            && parts.iter().all(|part| !recorded_tag_problem(part))
    }
    fn local_name(value: &str) -> bool {
        session_name(value) && !value.contains('@')
    }
    fn terminal_agent(value: &str) -> bool {
        value
            .split('/')
            .next()
            .is_some_and(|agent| ["codex", "claude", "kimi"].contains(&agent))
    }
    fn local_session(value: &str) -> bool {
        local_name(value) && terminal_agent(value)
    }
    fn uuid(value: &str) -> bool {
        canonical_uuid(value) && value != "00000000-0000-0000-0000-000000000000"
    }
    fn identity(value: &str) -> bool {
        value.len() <= 128 && !value.chars().any(char::is_control)
    }
    fn digest(value: &str) -> bool {
        value.len() == 64
            && value.bytes().all(|b| b.is_ascii_digit() || b.is_ascii_lowercase())
    }
    fn hash(bytes: &[u8]) -> String {
        format!("{:x}", Sha256::digest(bytes))
    }

    fn cli_rules(send: &Send) -> Option<Vec<Vec<u8>>> {
        let text = &send.text;
        if send.expected_run_id.is_empty()
            || send.expected_run_id.len() > 128
            || text.len() > MAX_TEXT
            || text
                .chars()
                .any(|c| c.is_control() && c != '\n' && c != '\t')
        {
            return None;
        }
        let start = text.trim_start();
        let first = start.split_whitespace().next().unwrap_or("");
        if first
            .strip_prefix('/')
            .is_some_and(|name| !name.contains('/'))
            || start.starts_with('!')
        {
            return None;
        }
        if send.attachments.len() > MAX_FILES || (text.trim().is_empty() && send.attachments.is_empty())
        {
            return None;
        }
        let mut references = std::collections::HashSet::new();
        let mut total = 0;
        let mut files = Vec::with_capacity(send.attachments.len());
        for attachment in &send.attachments {
            let reference = attachment.reference.as_str();
            if !reference.is_empty() && (!reference_label(reference) || !references.insert(reference)) {
                return None;
            }
            if attachment.name.is_empty()
                || attachment.name.len() > 255
                || attachment.name.chars().any(char::is_control)
                || attachment.mime.len() > 100
                || attachment.mime.chars().any(char::is_control)
                || attachment.data_base64.len() > MAX_FILE.div_ceil(3) * 4
            {
                return None;
            }
            let bytes = decode_base64(&attachment.data_base64)?;
            if bytes.is_empty() || bytes.len() > MAX_FILE {
                return None;
            }
            total += bytes.len();
            if total > MAX_TOTAL {
                return None;
            }
            files.push(bytes);
        }
        Some(files)
    }

    fn reference_label(value: &str) -> bool {
        let Some(inner) = value.strip_prefix('[').and_then(|v| v.strip_suffix(']')) else {
            return false;
        };
        let Some(number) = inner
            .strip_prefix("Image #")
            .or_else(|| inner.strip_prefix("File #"))
        else {
            return false;
        };
        (1..=9).contains(&number.len())
            && number.bytes().all(|b| b.is_ascii_digit())
            && !number.starts_with('0')
    }

    impl Intent {
        pub fn verify_original(self) -> Result<Verified, &'static str> {
            if !self.scope.valid()
                || !local_name(&self.session)
                || !uuid(&self.request_id)
                || self.checkpoint.is_empty()
                || self.original.is_empty()
            {
                return Err("invalid_deferred_send_intent");
            }
            if !terminal_agent(&self.session) {
                return Err("deferred_send_agent_refused");
            }
            let checkpoint: deferred_input::Checkpoint = serde_json::from_str(&self.checkpoint)
                .map_err(|_| "invalid_deferred_send_checkpoint")?;
            if !checkpoint.valid()
                || checkpoint.kind != deferred_input::Kind::Send
                || checkpoint.request_id != self.request_id
            {
                return Err("invalid_deferred_send_checkpoint");
            }
            let send: Send =
                serde_json::from_str(&self.original).map_err(|_| "invalid_deferred_send_original")?;
            if send.request_id != self.request_id
                || send.expected_run_id != checkpoint.run_id
                || send.expected_conversation_id != checkpoint.conversation_id
            {
                return Err("deferred_send_intent_changed");
            }
            if !send.expected_compaction_id.is_empty() {
                return Err("deferred_send_kind_refused");
            }
            let files = cli_rules(&send).ok_or("deferred_send_message_refused")?;
            let message = deferred_input::message_sha256(
                &send.text,
                send.attachments.iter().zip(&files).map(|(a, bytes)| {
                    (
                        a.name.as_str(),
                        a.mime.as_str(),
                        a.reference.as_str(),
                        bytes.as_slice(),
                    )
                }),
            );
            if message != checkpoint.message_sha256 {
                return Err("deferred_send_message_changed");
            }
            let plan = Plan {
                session: self.session.clone(),
                request_id: self.request_id.clone(),
                run_id: checkpoint.run_id.clone(),
                conversation_id: checkpoint.conversation_id.clone(),
                message_sha256: message,
                input_sha256: hash(self.original.as_bytes()),
            };
            if !plan.valid() {
                return Err("invalid_deferred_send_plan");
            }
            let encoded = serde_json::to_vec(&plan).map_err(|_| "invalid_deferred_send_plan")?;
            let mut consent = b"desktop-deferred-send-consent-v1\0".to_vec();
            consent.extend_from_slice(self.checkpoint.as_bytes());
            consent.push(0);
            consent.extend_from_slice(self.original.as_bytes());
            let binding = Binding {
                kind: Kind::DeferredSend,
                schema: 1,
                configuration: self.scope.configuration.clone(),
                session: self.session.clone(),
                request_id: self.request_id.clone(),
                run_id: plan.run_id.clone(),
                conversation_id: plan.conversation_id.clone(),
                source_sha256: hash(self.original.as_bytes()),
                checkpoint_sha256: hash(self.checkpoint.as_bytes()),
                message_sha256: plan.message_sha256.clone(),
                input_sha256: plan.input_sha256.clone(),
                plan_sha256: hash(&encoded),
                consent_sha256: hash(&consent),
            };
            Ok(Verified {
                intent: self,
                plan,
                binding,
            })
        }
    }

    pub fn verify_offered(bytes: &[u8]) -> Result<Verified, &'static str> {
        let intent: Intent = serde_json::from_slice(bytes).map_err(|_| "invalid_deferred_send_intent")?;
        intent.verify_original()
    }
}

pub fn verify_offered(bytes: &[u8]) -> Result<deferred_send::Verified, &'static str> {
    deferred_send::verify_offered(bytes)
}
