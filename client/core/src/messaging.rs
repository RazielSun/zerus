//! Built-in messaging adapter identity. This describes how a message arrived.
//! It never grants access, proves authorship or controls the send route.
pub const TELEGRAM: &str = "messaging.telegram";
pub const SOURCE_MARKER: &str = "messaging-source-v1";
pub const SOURCE_FLAG: &str = "--via-messenger=";

pub fn registered(id: &str) -> Option<&'static str> {
    match id {
        TELEGRAM => Some(TELEGRAM),
        _ => None,
    }
}
