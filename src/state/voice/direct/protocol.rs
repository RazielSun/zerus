//! Observe the TUI's own replies. Do not retain raw configuration or account information.
use super::*;
use std::collections::HashMap;

#[derive(Default)]
pub(super) struct Protocol {
    requests: HashMap<String, String>,
    account: Option<Vec<u8>>,
    native: bool,
    config: bool,
    audio: bool,
    model: String,
    pub thread: String,
    busy: bool,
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
    pub fn from_client(&mut self, v: &Value) {
        let method = string(v, "method");
        let p = &v["params"];
        match method {
            "thread/start" if p["ephemeral"] != true && self.thread.is_empty() => (),
            "model/list" | "account/read" | "modelProvider/list" | "config/read" => (),
            "turn/start" | "turn/steer" | "thread/compact/start" | "review/start"
                if p["threadId"] == self.thread =>
            {
                self.busy = true;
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
        if self.requests.len() >= 64 {
            self.retired = true;
            return;
        }
        self.requests.insert(v["id"].to_string(), method.into());
    }
    pub fn from_server(&mut self, v: &Value) {
        if v.get("method").is_some() {
            let p = &v["params"];
            match string(v, "method") {
                "turn/started" if p["threadId"] == self.thread => self.busy = true,
                "turn/completed" if p["threadId"] == self.thread => self.busy = false,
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
                    || !uuid(&r["thread"]["id"])
                {
                    self.retired = true;
                    return;
                }
                self.thread = string(&r["thread"], "id").into();
                self.model = string(r, "model").into();
            }
            "account/read" => {
                if r["account"]["type"] != "chatgpt" || !bounded(&r["userId"], 256, false) {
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
                        m["id"] == "gpt-6.3-astra"
                            && m["inputModalities"]
                                .as_array()
                                .is_some_and(|v| v.iter().any(|i| i == "audio"))
                    })
                })
            }
            _ => (),
        }
    }

    pub fn route(&self, target: &Value) -> Option<Value> {
        if self.retired
            || !self.native
            || !self.config
            || !self.audio
            || self.account.is_none()
            || self.model != "gpt-6.3-astra"
            || self.thread.is_empty()
        {
            return None;
        }
        let account = target["account_id"]
            .as_str()
            .filter(|s| !s.is_empty())
            .unwrap_or("native-codex");
        let route = json!({"direct":target["codex_voice"]["generation"],"model":self.model,"account":account});
        rejection::direct_route(&route).then_some(route)
    }

    pub fn ready(&self) -> bool {
        !self.busy && !self.retired && self.requests.is_empty()
    }
    pub fn offered(&mut self) {
        self.busy = true;
    }
}
