//! Telegram identities come from the sender or a private user picker. Origin
//! labels on forwarded messages are untrusted presentation data only.
use super::*;
use crate::native_text::render;
use zerus_client_core::text;

pub(super) fn label(value: &Value) -> String {
    if let Some(name) = value["username"].as_str().filter(|s| {
        !s.is_empty() && s.len() <= 64 && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
    }) {
        return format!("@{name}");
    }
    clean(&format!(
        "{} {}",
        value["first_name"].as_str().unwrap_or_default(),
        value["last_name"].as_str().unwrap_or_default()
    ))
}

fn clean(name: &str) -> String {
    name.chars()
        .filter(|c| {
            !c.is_control() && !matches!(*c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        })
        .take(96)
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

pub(super) fn forward(m: &Value) -> Option<String> {
    let source = &m["forward_origin"];
    if !source.is_null() {
        return Some(match source["type"].as_str() {
            Some("user") => label(&source["sender_user"]),
            Some("hidden_user") => clean(source["sender_user_name"].as_str().unwrap_or_default()),
            Some("channel") => clean(source["chat"]["title"].as_str().unwrap_or_default()),
            Some("chat") => clean(source["sender_chat"]["title"].as_str().unwrap_or_default()),
            _ => String::new(),
        });
    }
    if !m["forward_from"].is_null() {
        Some(label(&m["forward_from"]))
    } else if let Some(title) = m["forward_from_chat"]["title"]
        .as_str()
        .or(m["forward_sender_name"].as_str())
    {
        Some(clean(title))
    } else {
        (!m["forward_date"].is_null() || !m["forward_from_chat"].is_null()).then(String::new)
    }
}

pub(super) fn human(m: &Value) -> Option<i64> {
    if m["from"]["is_bot"] != false
        || !m["sender_chat"].is_null()
        || !m["via_bot"].is_null()
        || !matches!(m["is_automatic_forward"], Value::Null | Value::Bool(false))
    {
        return None;
    }
    m["from"]["id"].as_i64().filter(|x| *x > 0)
}

pub(super) fn shared(actor: i64, data: &Value) -> Option<Event> {
    let [user] = data["users"].as_array()?.as_slice() else {
        return None;
    };
    let id = user["user_id"].as_i64().filter(|x| *x > 0)?;
    Some(Event::SharedUser {
        actor,
        request: data["request_id"].as_i64()?.try_into().ok()?,
        person: Person {
            id,
            name: label(user),
        },
    })
}

pub(super) fn management(m: &Value, chat: Address, actor: i64) -> Option<Event> {
    let command = m["text"].as_str()?.trim();
    let (verb, bot) = command
        .split_once('@')
        .map_or((command, None), |(verb, bot)| (verb, Some(bot.to_owned())));
    let allow = match verb {
        "/allow" => true,
        "/revoke" => false,
        _ => return None,
    };
    let reply = &m["reply_to_message"];
    if reply["chat"]["id"] != chat.group()
        || forward(reply).is_some()
        || chat
            .thread()
            .is_some_and(|t| reply["message_thread_id"] != t || reply["is_topic_message"] != true)
    {
        return None;
    }
    Some(Event::Manage(crate::messaging::access::Management {
        chat,
        actor,
        allow,
        bot,
        message: m["message_id"].as_i64()?,
        date: m["date"].as_i64()?,
        target: Person {
            id: human(reply)?,
            name: label(&reply["from"]),
        },
    }))
}

impl Telegram {
    pub(super) fn choose_user(&self, owner: i64, request: i32) -> Result<()> {
        self.call(
            "sendMessage",
            json!({
                "chat_id":owner,
                "text":render(&text!("Choose one account, then confirm access in Zerus.")),
                "reply_markup": {"keyboard":[[{
                    "text":render(&text!("Choose account")),
                    "request_users":{"request_id":request,"user_is_bot":false,"max_quantity":1,
                        "request_name":true,"request_username":true}
                }]],"one_time_keyboard":true,"resize_keyboard":true}
            }),
        )?;
        Ok(())
    }

    pub(super) fn verify_admin(&self, group: i64, actor: i64) -> Result<()> {
        for id in [self.bot_id, actor] {
            let member = self.call("getChatMember", json!({"chat_id":group,"user_id":id}))?;
            if member["user"]["id"] != id
                || member["user"]["is_bot"] != (id == self.bot_id)
                || !matches!(member["status"].as_str(), Some("creator" | "administrator"))
            {
                return Err("Both the bot and this account must be Telegram group administrators.");
            }
        }
        Ok(())
    }
}
