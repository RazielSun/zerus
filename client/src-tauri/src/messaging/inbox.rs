//! Only unattempted inputs can wait on disk. A per-binding key is derived
//! from the high-entropy bot credential held in the system credential store.
//! Neither that key nor the credential is serialized with the queue.
use super::{Binding, RemoteFile, Result, MAX_TEXT_BYTES, STATE};
use ring::{
    aead, hkdf,
    rand::{SecureRandom, SystemRandom},
};
use serde::{Deserialize, Serialize};

#[derive(Clone, Serialize, Deserialize)]
pub(super) struct PendingText {
    nonce: [u8; aead::NONCE_LEN],
    sealed: Vec<u8>,
}

pub(super) enum Input {
    Ordinary(String, Option<RemoteFile>),
    Voice(super::voice::Note),
}

pub(super) struct Key(aead::LessSafeKey);

impl Key {
    pub fn derive(credential: &[u8], link: &Binding) -> Result<Self> {
        let salt = hkdf::Salt::new(hkdf::HKDF_SHA256, link.key.as_bytes());
        let prk = salt.extract(credential);
        let scope = serde_json::to_vec(&(
            link.chat.id,
            &link.id.machine,
            &link.id.selection.session,
            &link.id.selection.conversation,
        ))
        .map_err(|_| STATE)?;
        let info: &[&[u8]] = &[b"zerus/external-chat/inbox/v1", &scope];
        let key = prk.expand(info, &aead::AES_256_GCM).map_err(|_| STATE)?;
        Ok(Self(aead::LessSafeKey::new(key.into())))
    }

    // Keep v1 text entries byte-for-byte compatible. The provider cannot
    // supply a NUL in an ordinary message. The tag is inside the ciphertext.
    pub fn seal_message(&self, text: String, file: Option<RemoteFile>) -> Result<PendingText> {
        match file {
            Some(file) => self.seal(format!(
                "\0{}",
                serde_json::to_string(&(text, file)).map_err(|_| STATE)?
            )),
            None if text.starts_with('\0') => Err(STATE),
            None => self.seal(text),
        }
    }

    pub fn seal_voice(&self, note: &super::voice::Note) -> Result<PendingText> {
        self.seal(format!(
            "\0voice:{}",
            serde_json::to_string(note).map_err(|_| STATE)?
        ))
    }

    pub fn open_message(&self, pending: &PendingText) -> Result<Input> {
        let text = self.open(pending)?;
        if let Some(payload) = text.strip_prefix("\0voice:") {
            return Ok(Input::Voice(
                serde_json::from_str(payload).map_err(|_| STATE)?,
            ));
        }
        if let Some(payload) = text.strip_prefix('\0') {
            let (caption, file) = serde_json::from_str(payload).map_err(|_| STATE)?;
            return Ok(Input::Ordinary(caption, Some(file)));
        }
        Ok(Input::Ordinary(text, None))
    }

    pub fn seal(&self, text: String) -> Result<PendingText> {
        if text.is_empty() || text.len() > MAX_TEXT_BYTES {
            return Err(STATE);
        }
        let mut nonce = [0; aead::NONCE_LEN];
        SystemRandom::new().fill(&mut nonce).map_err(|_| STATE)?;
        let mut sealed = text.into_bytes();
        self.0
            .seal_in_place_append_tag(
                aead::Nonce::assume_unique_for_key(nonce),
                aead::Aad::empty(),
                &mut sealed,
            )
            .map_err(|_| STATE)?;
        Ok(PendingText { nonce, sealed })
    }

    pub fn open(&self, pending: &PendingText) -> Result<String> {
        if pending.sealed.len() > MAX_TEXT_BYTES + aead::AES_256_GCM.tag_len() {
            return Err(STATE);
        }
        let mut bytes = pending.sealed.clone();
        let text = self
            .0
            .open_in_place(
                aead::Nonce::assume_unique_for_key(pending.nonce),
                aead::Aad::empty(),
                &mut bytes,
            )
            .map_err(|_| STATE)?;
        std::str::from_utf8(text)
            .map(str::to_owned)
            .map_err(|_| STATE)
    }
}
