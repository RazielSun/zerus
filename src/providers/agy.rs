//! Antigravity account defaults, launch dialect and machine catalog codec.
//! Only the host chooses a cache or invokes the provider.
use super::{defaults, launch::Options, Adapter, Provider};
use serde_json::{json, Value};
use std::collections::BTreeMap;

pub(super) const ADAPTER: Adapter = Adapter {
    voice: None,
    provider: Provider::AGY,
    defaults: Some(defaults::SETTINGS_JSON),
    launch: Some(Options::flag(EFFORT_ORDER)),
};

const EFFORT_ORDER: &[&str] = &["low", "medium", "high", "xhigh", "max"];

pub(crate) fn clean_text(value: &str, max_chars: usize) -> String {
    value
        .chars()
        .filter(|c| !c.is_control())
        .take(max_chars)
        .collect::<String>()
        .trim()
        .to_owned()
}

fn split_effort_suffix(id: &str, label: &str) -> Option<(String, String, String)> {
    for &effort in EFFORT_ORDER {
        let suffix = format!("-{effort}");
        if let Some(base_id) = id.strip_suffix(&suffix) {
            if base_id.is_empty() {
                continue;
            }
            let base_label = strip_label_effort(label, effort);
            return Some((base_id.to_owned(), base_label, effort.to_owned()));
        }
    }
    None
}

fn strip_label_effort(label: &str, effort: &str) -> String {
    let trimmed = label.trim();
    if let Some((head, tail)) = trimmed.rsplit_once(" (") {
        if let Some(inside) = tail.strip_suffix(')') {
            if inside.eq_ignore_ascii_case(effort) {
                return head.trim().to_owned();
            }
        }
    }
    trimmed.to_owned()
}

/// Parse `agy models` tab-separated output into Zerus's grouped model catalog shape.
pub(crate) fn parse_models_output(text: &str) -> Value {
    struct Entry {
        id: String,
        label: String,
        efforts: Vec<String>,
        default_effort: String,
        raw_ids: BTreeMap<String, String>,
    }

    let mut order: Vec<String> = Vec::new();
    let mut entries: BTreeMap<String, Entry> = BTreeMap::new();

    for line in text.lines() {
        let Some((raw_id, raw_label)) = line.split_once('\t') else {
            continue;
        };
        let id = clean_text(raw_id, 120);
        let label = clean_text(raw_label, 160);
        if id.is_empty() || id.starts_with('-') || label.is_empty() {
            continue;
        }
        if let Some((base_id, base_label, effort)) = split_effort_suffix(&id, &label) {
            if !entries.contains_key(&base_id) {
                order.push(base_id.clone());
                entries.insert(
                    base_id.clone(),
                    Entry {
                        id: base_id.clone(),
                        label: base_label,
                        efforts: Vec::new(),
                        default_effort: effort.clone(),
                        raw_ids: BTreeMap::new(),
                    },
                );
            }
            let entry = entries.get_mut(&base_id).unwrap();
            if !entry.efforts.contains(&effort) {
                entry.efforts.push(effort.clone());
            }
            entry.raw_ids.insert(effort, id);
        } else {
            if !entries.contains_key(&id) {
                order.push(id.clone());
                entries.insert(
                    id.clone(),
                    Entry {
                        id: id.clone(),
                        label,
                        efforts: Vec::new(),
                        default_effort: String::new(),
                        raw_ids: BTreeMap::new(),
                    },
                );
            }
        }
    }

    let mut models = Vec::new();
    for key in order.iter().take(64) {
        if let Some(mut entry) = entries.remove(key) {
            entry.efforts.sort_by_key(|e| {
                EFFORT_ORDER
                    .iter()
                    .position(|&known| known == e.as_str())
                    .unwrap_or(EFFORT_ORDER.len())
            });
            models.push(json!({
                "id": entry.id,
                "label": entry.label,
                "effort_options": entry.efforts,
                "default_effort": entry.default_effort,
                "raw_ids": entry.raw_ids,
            }));
        }
    }

    json!({
        "models": models,
        "truncated": order.len() > 64,
    })
}

/// Resolve a saved model/effort pair to an exact CLI `--model` identifier accepted by `agy`.
pub(crate) fn resolve_cli_model(model: &str, effort: &str, catalog: Option<&Value>) -> String {
    if let Some(entries) = catalog.and_then(|c| c["models"].as_array()) {
        if let Some(entry) = entries.iter().find(|e| e["id"].as_str() == Some(model)) {
            let chosen_effort = if !effort.is_empty() {
                effort
            } else {
                entry["default_effort"].as_str().unwrap_or("")
            };
            if let Some(raw) = entry["raw_ids"][chosen_effort].as_str() {
                if !raw.is_empty() {
                    return raw.to_owned();
                }
            }
        }
    }
    if !effort.is_empty()
        && !EFFORT_ORDER
            .iter()
            .any(|known| model.ends_with(&format!("-{known}")))
    {
        return format!("{model}-{effort}");
    }
    model.to_owned()
}
