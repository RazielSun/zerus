//! Observe the TUI's own replies. Do not retain raw configuration or account information.
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
fn string<'a>(v: &'a Value, k: &str) -> &'a str {
    v[k].as_str().unwrap_or_default()
}

// This model/endpoint combination passed an actual synthetic spoken challenge.
// The model catalog alone can overstate support on a compatible gateway.
const QUALIFIED_MODEL: &str = "gpt-6.3-astra";
// Leave known custom endpoints, profiles and model choices on their original
// launcher. Only the server's reply can qualify an actual audio destination.
pub(crate) fn candidate(bytes: &[u8], model: Option<&str>) -> bool {
    let Some(doc) = std::str::from_utf8(bytes)
        .ok()
        .and_then(|s| s.parse::<toml_edit::DocumentMut>().ok())
    else {
        return false;
    };
    doc.get("model_provider")
        .is_none_or(|v| v.as_str() == Some("openai"))
        && model.map_or_else(
            || {
                doc.get("model")
                    .is_none_or(|v| v.as_str() == Some(QUALIFIED_MODEL))
            },
            |m| m == QUALIFIED_MODEL,
        )
        && doc.get("profile").is_none()
        && doc.get("openai_base_url").is_none()
        && doc.get("chatgpt_base_url").is_none()
        && doc
            .get("model_providers")
            .and_then(|p| p.get("openai"))
            .is_none()
}
#[derive(Default)]
pub(crate) struct Protocol {
    requests: HashMap<String, String>,
    account: Option<Vec<u8>>,
    native: bool,
    config: bool,
    audio: bool,
    model: String,
    pub thread: String,
    busy: bool,
    turn_seen: bool,
    retired: bool,
}

fn official(config: &Value) -> bool {
    config.is_object()
        && (config["model_provider"].is_null() || config["model_provider"] == "openai")
        && config["openai_base_url"].is_null()
        && config["model_providers"]["openai"].is_null()
        && (config["chatgpt_base_url"].is_null()
            || matches!(
                string(config, "chatgpt_base_url").trim_end_matches('/'),
                "https://chatgpt.com/backend-api"
            ))
}

impl Protocol {
    pub fn observe_client(&mut self, v: &Value) {
        let method = string(v, "method");
        let p = &v["params"];
        match method {
            "thread/start" if p["ephemeral"] == true => return,
            "thread/start" if self.thread.is_empty() => (),
            "thread/start" => {
                self.retired = true;
                return;
            }
            "model/list" | "account/read" | "modelProvider/list" | "config/read" => (),
            "turn/start" | "turn/steer" | "thread/compact/start" | "review/start"
                if p["threadId"] == self.thread =>
            {
                self.busy = true;
                self.turn_seen = true;
                if p["model"].is_string() && p["model"] != self.model {
                    self.retired = true;
                }
                return;
            }
            // The TUI persists the person's hook review during startup.
            // This changes no model or endpoint setting.
            "config/batchWrite"
                if self.thread.is_empty()
                    && p["edits"].as_array().is_some_and(|edits| {
                        !edits.is_empty()
                            && edits.iter().all(|edit| edit["keyPath"] == "hooks.state")
                    }) =>
            {
                return
            }
            "account/login/start"
            | "account/logout"
            | "config/value/write"
            | "config/batchWrite"
            | "thread/resume"
            | "thread/fork"
            | "thread/rollback"
            | "thread/settings/update" => {
                self.retired = true;
                return;
            }
            _ => return,
        }
        if self.requests.len() >= 64
            || !v["id"].is_number() && !v["id"].as_str().is_some_and(|id| id.len() <= 256)
        {
            self.retired = true;
            return;
        }
        if self
            .requests
            .insert(v["id"].to_string(), method.into())
            .is_some()
        {
            self.retired = true;
        }
    }
    pub fn observe_server(&mut self, v: &Value) {
        if v.get("method").is_some() {
            let p = &v["params"];
            match string(v, "method") {
                "turn/started" | "turn/completed" if p["threadId"] == self.thread => {
                    self.turn_seen = true;
                    self.busy = v["method"] == "turn/started";
                }
                "account/updated" if self.account.is_some() => self.retired = true,
                "model/rerouted" if p["threadId"] == self.thread => self.retired = true,
                "thread/closed" if p["threadId"] == self.thread => self.retired = true,
                _ => (),
            }
            return;
        }
        let Some(method) = self.requests.remove(&v["id"].to_string()) else {
            return;
        };
        let r = &v["result"];
        match method.as_str() {
            "thread/start" => {
                if !self.thread.is_empty()
                    || r["modelProvider"] != "openai"
                    || r["thread"]["modelProvider"] != "openai"
                    || r["thread"]["ephemeral"] != false
                    || !uuid::Uuid::parse_str(string(&r["thread"], "id"))
                        .is_ok_and(|id| !id.is_nil())
                {
                    self.retired = true;
                    return;
                }
                self.thread = string(&r["thread"], "id").into();
                self.model = string(r, "model").into();
            }
            "account/read" => {
                if r["account"]["type"] != "chatgpt"
                    || !r["userId"]
                        .as_str()
                        .is_some_and(|s| !s.is_empty() && s.len() <= 256)
                {
                    if self.account.is_some() {
                        self.retired = true;
                    }
                    return;
                }
                let identity = Sha256::digest(r["userId"].to_string()).to_vec();
                if self
                    .account
                    .as_ref()
                    .is_some_and(|previous| previous != &identity)
                {
                    self.retired = true;
                }
                self.account = Some(identity);
            }
            "config/read" => {
                self.config = official(&r["config"]);
                if !self.config {
                    self.retired = true;
                }
            }
            "modelProvider/list" => {
                self.native = r["defaultProviderId"] == "openai"
                    && r["data"].as_array().is_some_and(|rows| {
                        rows.iter().any(|entry| {
                            entry["id"] == "openai"
                                && entry["canEdit"] == false
                                && entry["settings"]["type"] == "openai"
                                && entry["baseUrl"].is_null()
                        })
                    });
                if !self.native {
                    self.retired = true;
                }
            }
            "model/list" => {
                self.audio = r["data"].as_array().is_some_and(|rows| {
                    rows.iter().any(|m| {
                        m["id"] == QUALIFIED_MODEL
                            && m["inputModalities"]
                                .as_array()
                                .is_some_and(|v| v.iter().any(|i| i == "audio"))
                    })
                })
            }
            _ => (),
        }
    }

    pub fn qualified_model(&self) -> Option<&str> {
        if self.retired
            || !self.native
            || !self.config
            || !self.audio
            || self.account.is_none()
            || self.model != QUALIFIED_MODEL
            || self.thread.is_empty()
        {
            return None;
        }
        Some(&self.model)
    }

    pub fn ready(&self) -> bool {
        !self.busy && !self.retired && self.requests.is_empty()
    }
    pub fn first_prompt(&self) -> bool {
        !self.turn_seen && !self.thread.is_empty() && !self.retired
    }
    pub fn offered(&mut self) {
        self.turn_seen = true;
        self.busy = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    const THREAD: &str = "b159d20f-431f-4076-b17f-4f4aaaba86ad";

    fn exchange(observer: &mut Protocol, method: &str, result: Value) {
        observer.observe_client(&json!({"id":8,"method":method,"params":{}}));
        observer.observe_server(&json!({"id":8,"result":result}));
    }
    fn native() -> Protocol {
        let mut p = Protocol::default();
        p.observe_client(
            &json!({"method":"config/batchWrite","params":{"edits":[{"keyPath":"hooks.state"}]}}),
        );
        exchange(&mut p, "config/read", json!({"config":{}}));
        exchange(
            &mut p,
            "modelProvider/list",
            json!({"defaultProviderId":"openai","data":[{"id":"openai","canEdit":false,"settings":{"type":"openai"},"baseUrl":null}]}),
        );
        exchange(
            &mut p,
            "model/list",
            json!({"data":[{"id":QUALIFIED_MODEL,"inputModalities":["audio"]}]}),
        );
        exchange(
            &mut p,
            "account/read",
            json!({"account":{"type":"chatgpt"},"userId":"fixture"}),
        );
        exchange(
            &mut p,
            "thread/start",
            json!({"thread":{"modelProvider":"openai","ephemeral":false,"id":THREAD},"modelProvider":"openai","model":QUALIFIED_MODEL}),
        );
        p
    }

    #[test]
    fn configured_gateways_do_not_change_launch_or_acquire_audio() {
        let candidate = |bytes: &[u8]| super::candidate(bytes, None);
        assert!(candidate(b""));
        assert!(!candidate(b"model='other'"));
        assert!(super::candidate(b"model='other'", Some(QUALIFIED_MODEL)));
        assert!(!super::candidate(b"", Some("other")));
        assert!(!candidate(b"model_provider='third_party'"));
        assert!(!candidate(
            b"[model_providers.openai]\nbase_url='https://gateway.invalid'"
        ));
        assert!(!candidate(b"[broken"));
        let mut p = native();
        assert_eq!(p.qualified_model(), Some(QUALIFIED_MODEL));
        for (method, result) in [
            (
                "config/read",
                json!({"config":{"openai_base_url":"https://gateway.invalid"}}),
            ),
            (
                "modelProvider/list",
                json!({"defaultProviderId":"gateway","data":[]}),
            ),
            (
                "model/list",
                json!({"data":[{"id":QUALIFIED_MODEL,"inputModalities":["text"]}]}),
            ),
            (
                "account/read",
                json!({"account":{"type":"chatgpt"},"userId":"new"}),
            ),
        ] {
            p = native();
            exchange(&mut p, method, result);
            assert!(p.qualified_model().is_none());
        }
    }

    #[test]
    fn turn_serialization_and_authority_change() {
        let mut p = native();
        assert!(p.ready());
        assert!(p.first_prompt());
        p.observe_client(&json!({"method":"turn/start","params":{"threadId":THREAD}}));
        assert!(!p.ready());
        p.observe_server(&json!({"method":"turn/completed","params":{"threadId":"unrelated"}}));
        assert!(!p.ready());
        p.observe_server(&json!({"method":"turn/completed","params":{"threadId":THREAD}}));
        assert!(p.ready());
        assert!(!p.first_prompt());
        for method in [
            "account/logout",
            "thread/resume",
            "config/batchWrite",
            "thread/settings/update",
        ] {
            let mut p = native();
            p.observe_client(&json!({"method":method,"params":{}}));
            assert!(p.qualified_model().is_none());
            assert!(!p.ready());
        }
    }
}
