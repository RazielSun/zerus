//! Google Antigravity (`agy`) executable discovery, quota inspection (`agy usage --json`),
//! and model catalog (`agy models`).
use super::*;
#[cfg(test)]
use crate::providers::agy::resolve_cli_model;
use crate::providers::agy::{clean_text, parse_models_output};
use std::io::Read;
use std::time::{Duration, Instant};

const CACHE_MAX_BYTES: u64 = 1024 * 1024;
const MODELS_CACHE_TTL_SECS: u64 = 10 * 60;
const COMMAND_TIMEOUT_SECS: u64 = 15;

/// Locate the `agy` executable on PATH or in standard per-user install locations.
pub(crate) fn executable() -> Option<PathBuf> {
    if let Some(found) = executable_on_path() {
        return Some(found);
    }
    fallback_candidates()
        .into_iter()
        .find(|candidate| candidate.is_file())
}

fn executable_on_path() -> Option<PathBuf> {
    let path = env::var_os("PATH")?;
    for dir in env::split_paths(&path) {
        #[cfg(windows)]
        let names = ["agy.exe", "agy.cmd"];
        #[cfg(not(windows))]
        let names = ["agy"];
        for name in names {
            let candidate = dir.join(name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

fn fallback_candidates() -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Some(home) = platform::home() {
        let local_bin = Path::new(&home).join(".local").join("bin");
        #[cfg(windows)]
        {
            out.push(local_bin.join("agy.exe"));
            out.push(local_bin.join("agy.cmd"));
        }
        #[cfg(not(windows))]
        {
            out.push(local_bin.join("agy"));
        }
    }
    #[cfg(windows)]
    if let Some(local_app_data) = env::var_os("LOCALAPPDATA").filter(|v| !v.is_empty()) {
        let agy_bin = PathBuf::from(local_app_data).join("agy").join("bin");
        out.push(agy_bin.join("agy.exe"));
        out.push(agy_bin.join("agy.cmd"));
    }
    out
}

fn capture_agy(
    program: &Path,
    args: &[&str],
    timeout_secs: u64,
) -> std::result::Result<(bool, Vec<u8>, Vec<u8>), String> {
    let mut argv = vec![program.to_string_lossy().into_owned()];
    argv.extend(args.iter().map(|s| (*s).to_owned()));
    let mut cmd =
        platform::agent_command(&argv).map_err(|_| "Antigravity CLI is unavailable.".to_owned())?;
    // One deadline covers both pipes, including inherited writers.
    let (status, out, err) = platform::run_bounded(
        &mut cmd,
        [CACHE_MAX_BYTES as usize, 256 * 1024],
        Instant::now() + Duration::from_secs(timeout_secs),
        &|| false,
    )
    .map_err(|_| "Antigravity CLI request failed or exceeded its limits.".to_owned())?;
    Ok((status.success(), out, err))
}

fn is_epoch_sentinel(reset_time: &str) -> bool {
    let trimmed = reset_time.trim();
    if trimmed.is_empty() {
        return true;
    }
    // `agy usage --json` reports "1970-01-01T00:00:00Z" for 100%-remaining unused buckets.
    if let Ok(parsed) = chrono::DateTime::parse_from_rfc3339(trimmed) {
        return parsed.timestamp() <= 86_400;
    }
    false
}

fn looks_signed_out(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    [
        "not logged in",
        "not logged into",
        "not signed in",
        "unauthenticated",
        "authenticate",
        "sign in",
        "login required",
        "no credentials",
    ]
    .iter()
    .any(|needle| lower.contains(needle))
}

/// Parse `agy usage --json` stdout/stderr into Zerus's account inspection payload.
pub(crate) fn parse_usage_json(stdout: &[u8], stderr: &[u8], exit_ok: bool) -> Value {
    let combined_text = format!(
        "{}\n{}",
        String::from_utf8_lossy(stdout),
        String::from_utf8_lossy(stderr)
    );
    let parsed: Option<Value> = serde_json::from_slice(stdout).ok();
    let status_field = parsed
        .as_ref()
        .and_then(|v| v["status"].as_str())
        .unwrap_or("");
    if !exit_ok || parsed.is_none() || status_field.eq_ignore_ascii_case("ERROR") {
        let error_text = parsed
            .as_ref()
            .and_then(|v| v["error"].as_str().or_else(|| v["response"].as_str()))
            .unwrap_or(&combined_text);
        if looks_signed_out(error_text) || looks_signed_out(&combined_text) {
            return json!({
                "identity": {},
                "windows": [],
                "source": "Antigravity CLI",
                "status": "signed_out",
                "auth_status": "signed_out",
                "reason": "Sign in to Google Antigravity to view quota usage.",
            });
        }
        return json!({
            "identity": {},
            "windows": [],
            "source": "Antigravity CLI",
            "status": "unavailable",
        });
    }

    let root = parsed.unwrap();
    let groups = root["command"]["data"]["groups"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or(&[]);

    let mut by_id: BTreeMap<String, Value> = BTreeMap::new();
    let mut extra: Vec<Value> = Vec::new();
    for group in groups {
        let group_name = group["name"].as_str().unwrap_or("");
        let buckets = group["buckets"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or(&[]);
        for bucket in buckets {
            let id = clean_text(bucket["id"].as_str().unwrap_or(""), 64);
            if id.is_empty() {
                continue;
            }
            let Some(remaining) = bucket["remaining_fraction"]
                .as_f64()
                .filter(|v| v.is_finite())
            else {
                continue;
            };
            let used_percent = ((1.0 - remaining) * 100.0).clamp(0.0, 100.0);
            let window_kind = bucket["window"].as_str().unwrap_or("");
            let minutes: Option<u64> = match (id.as_str(), window_kind) {
                (_, "5h") | ("gemini-5h" | "3p-5h", _) => Some(300),
                (_, "weekly") | ("gemini-weekly" | "3p-weekly", _) => Some(10_080),
                _ => None,
            };
            let label = match id.as_str() {
                "gemini-5h" | "gemini-weekly" => "Gemini".to_owned(),
                "3p-5h" | "3p-weekly" => "Claude/GPT".to_owned(),
                _ => {
                    let g = clean_text(group_name, 64);
                    if g.is_empty() {
                        clean_text(bucket["name"].as_str().unwrap_or(&id), 64)
                    } else {
                        g
                    }
                }
            };
            let reset_raw = bucket["reset_time"].as_str().unwrap_or("");
            let resets_at = if is_epoch_sentinel(reset_raw) {
                Value::Null
            } else {
                json!(clean_text(reset_raw, 64))
            };
            let Some(row) = inspection::window(&id, &label, Some(used_percent), minutes, resets_at)
            else {
                continue;
            };
            if matches!(
                id.as_str(),
                "gemini-5h" | "gemini-weekly" | "3p-5h" | "3p-weekly"
            ) {
                by_id.insert(id, row);
            } else {
                extra.push(row);
            }
        }
    }

    let mut windows = Vec::new();
    for key in ["gemini-5h", "gemini-weekly", "3p-5h", "3p-weekly"] {
        if let Some(row) = by_id.remove(key) {
            windows.push(row);
        }
    }
    windows.extend(extra);

    json!({
        "identity": {},
        "windows": windows,
        "source": "Antigravity CLI",
        "status": "ok",
        "auth_status": "signed_in",
    })
}

/// Read the latest identity observed from `agy_statusline` telemetry, if any.
pub(crate) fn cached_identity(state_root: &Path) -> Option<Value> {
    let path = state_root.join("agy-identity.json");
    let data = inspection::read_json(&path);
    let mut identity = json!({});
    let email = clean_text(data["email"].as_str().unwrap_or(""), 160);
    let plan = clean_text(
        data["plan_tier"]
            .as_str()
            .or_else(|| data["plan"].as_str())
            .unwrap_or(""),
        120,
    );
    if !email.is_empty() {
        identity["email"] = json!(email);
    }
    if !plan.is_empty() {
        identity["plan"] = json!(plan);
    }
    (!identity.as_object().is_none_or(serde_json::Map::is_empty)).then_some(identity)
}

/// Run `agy usage --json` and merge any cached statusLine identity.
pub(crate) fn inspect_usage(config: &Config) -> Value {
    let Some(program) = executable() else {
        return json!({
            "identity": {},
            "windows": [],
            "source": "Antigravity CLI",
            "status": "unavailable",
        });
    };
    let mut result = match capture_agy(&program, &["usage", "--json"], COMMAND_TIMEOUT_SECS) {
        Ok((exit_ok, stdout, stderr)) => parse_usage_json(&stdout, &stderr, exit_ok),
        Err(_) => json!({
            "identity": {},
            "windows": [],
            "source": "Antigravity CLI",
            "status": "unavailable",
        }),
    };
    if result["status"] == "ok" {
        let _ = models(config);
    }
    if result["status"] != "signed_out" {
        if let Some(identity) = cached_identity(&config.state) {
            result["identity"] = identity;
        }
    }
    result
}

fn models_cache_path(config: &Config) -> PathBuf {
    config.dir.join("account-status").join("agy-models.json")
}

// Do not accept a complete JSON prefix of an oversized file. The same
// bound applies to the picker and to the explicit refresh's cached fallback.
fn read_models_cache(path: &Path) -> Option<Value> {
    let mut bytes = Vec::new();
    fs::File::open(path)
        .ok()?
        .take(CACHE_MAX_BYTES + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() as u64 > CACHE_MAX_BYTES {
        return None;
    }
    serde_json::from_slice(&bytes).ok()
}

/// Return true if the cached `agy models` catalog exists and has at least one model.
pub(crate) fn has_models_cache(config: &Config) -> bool {
    cached_models_json(config).is_some()
}

// A file timestamp is presentation evidence only. Full account listings
// must not parse a model cache or invoke the binary to draw an adapter card.
pub(super) fn cache_modified(config: &Config) -> Option<u64> {
    let meta = fs::symlink_metadata(models_cache_path(config)).ok()?;
    if !meta.is_file() || meta.len() == 0 || meta.len() > CACHE_MAX_BYTES {
        return None;
    }
    let at = meta
        .modified()
        .ok()?
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?
        .as_secs();
    (at > 0 && at <= inspection::now()).then_some(at)
}

fn cached_projection(mut cached: Value, now: u64) -> Option<Value> {
    let at = cached["cached_at"].as_u64().filter(|&t| t > 0 && t <= now);
    let mut catalog = cached.get_mut("catalog")?.take();
    let models = catalog.get_mut("models")?.as_array_mut()?;
    if models.is_empty() {
        return None;
    }
    if models.len() > 64 {
        models.truncate(64);
        catalog["truncated"] = json!(true);
    }
    catalog["model_catalog_source"] = json!("cache");
    catalog["catalog_at"] = json!(at);
    catalog["catalog_stale"] = json!(at.is_none_or(|t| now - t >= MODELS_CACHE_TTL_SECS));
    Some(catalog)
}

/// Read the cached `agy models` catalog from disk without spawning `agy`.
pub(crate) fn cached_models_json(config: &Config) -> Option<Value> {
    cached_projection(
        read_models_cache(&models_cache_path(config))?,
        inspection::now(),
    )
}

/// Refresh the machine catalog on demand. A stale copy can answer an
/// unsuccessful refresh but must retain its age and source.
pub(crate) fn models(config: &Config) -> Value {
    let cache_path = models_cache_path(config);
    let now = inspection::now();
    let cached = read_models_cache(&cache_path).and_then(|v| cached_projection(v, now));
    if let Some(catalog) = cached.as_ref().filter(|v| v["catalog_stale"] == false) {
        return catalog.clone();
    }
    let refresh = executable()
        .and_then(|program| capture_agy(&program, &["models"], COMMAND_TIMEOUT_SECS).ok());
    let Some((true, stdout, _)) = refresh else {
        return cached.unwrap_or_else(|| {
            json!({"models": [], "truncated": false,
            "model_catalog_source":"unavailable","catalog_at":null,"catalog_stale":true})
        });
    };
    let text = String::from_utf8_lossy(&stdout);
    let mut catalog = parse_models_output(&text);
    if catalog["models"]
        .as_array()
        .is_some_and(|arr| !arr.is_empty())
    {
        let cache_dir = config.dir.join("account-status");
        if private_dir(&cache_dir).is_ok() {
            if let Ok(mut file) = tempfile::NamedTempFile::new_in(&cache_dir) {
                let _ = platform::make_private(file.as_file());
                let payload = json!({"cached_at": now, "catalog": catalog});
                if file.write_all(payload.to_string().as_bytes()).is_ok() {
                    let _ = platform::persist(file, &cache_path);
                }
            }
        }
    }
    catalog["model_catalog_source"] = json!("agy");
    catalog["catalog_at"] = json!(now);
    catalog["catalog_stale"] = json!(false);
    catalog
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_recent_machine_snapshot_can_avoid_refresh() {
        let cache = |at| {
            cached_projection(
                json!({"cached_at":at, "catalog":{"models":[{"id":"local"}]}}),
                1_000,
            )
            .unwrap()
        };
        assert_eq!(cache(401)["catalog_stale"], false);
        assert_eq!(cache(400)["catalog_stale"], true);
        assert_eq!(cache(400)["catalog_at"], 400);
        assert_eq!(cache(400)["model_catalog_source"], "cache");
        for at in [0, 1001] {
            assert_eq!(cache(at)["catalog_stale"], true);
            assert!(cache(at)["catalog_at"].is_null());
        }
        let rows = vec![json!({"id":"fixture"}); 65];
        let legacy = cached_projection(json!({"catalog":{"models":rows}}), 1_000).unwrap();
        assert_eq!(legacy["models"].as_array().unwrap().len(), 64);
        assert_eq!(legacy["truncated"], true);
        assert_eq!(legacy["catalog_stale"], true);
        assert!(cached_projection(json!({"catalog":{"models":[]}}), 1000).is_none());
    }

    #[test]
    fn a_valid_prefix_cannot_hide_oversized_machine_catalogs() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("agy-models.json");
        let mut bytes = br#"{"catalog":{"models":[{"id":"fixture"}]}}"#.to_vec();
        bytes.resize(CACHE_MAX_BYTES as usize, b' ');
        fs::write(&path, &bytes).unwrap();
        assert_eq!(
            read_models_cache(&path).unwrap()["catalog"]["models"][0]["id"],
            "fixture"
        );
        for suffix in *b" !" {
            bytes.push(suffix);
            fs::write(&path, &bytes).unwrap();
            assert!(read_models_cache(&path).is_none());
            bytes.pop();
        }
    }

    #[test]
    fn parses_usage_json_in_priority_order_and_clears_epoch_sentinel() {
        let sample = json!({
            "status": "SUCCESS",
            "command": {
                "name": "usage",
                "data": {
                    "groups": [
                        {
                            "name": "Gemini Models",
                            "buckets": [
                                {
                                    "id": "gemini-weekly",
                                    "name": "Weekly Limit Remaining",
                                    "window": "weekly",
                                    "remaining_fraction": 0.92,
                                    "reset_time": "2030-01-08T12:00:00Z"
                                },
                                {
                                    "id": "gemini-5h",
                                    "name": "Five Hour Limit Remaining",
                                    "window": "5h",
                                    "remaining_fraction": 0.75,
                                    "reset_time": "2030-01-01T18:00:00Z"
                                }
                            ]
                        },
                        {
                            "name": "Claude and GPT models",
                            "buckets": [
                                {
                                    "id": "3p-weekly",
                                    "name": "Weekly Limit Remaining",
                                    "window": "weekly",
                                    "remaining_fraction": 1.0,
                                    "reset_time": "1970-01-01T00:00:00Z"
                                },
                                {
                                    "id": "3p-5h",
                                    "name": "Five Hour Limit Remaining",
                                    "window": "5h",
                                    "remaining_fraction": 1.0,
                                    "reset_time": "1970-01-01T00:00:00Z"
                                }
                            ]
                        }
                    ]
                }
            }
        });
        let parsed = parse_usage_json(sample.to_string().as_bytes(), b"", true);
        assert_eq!(parsed["status"], "ok");
        let windows = parsed["windows"].as_array().unwrap();
        assert_eq!(windows.len(), 4);
        assert_eq!(windows[0]["id"], "gemini-5h");
        assert_eq!(windows[0]["label"], "Gemini");
        assert_eq!(windows[0]["window_minutes"], 300);
        assert!((windows[0]["used_percent"].as_f64().unwrap() - 25.0).abs() < 0.01);
        assert_eq!(windows[0]["resets_at"], "2030-01-01T18:00:00Z");

        assert_eq!(windows[1]["id"], "gemini-weekly");
        assert_eq!(windows[1]["window_minutes"], 10080);

        assert_eq!(windows[2]["id"], "3p-5h");
        assert_eq!(windows[2]["label"], "Claude/GPT");
        assert_eq!(windows[2]["used_percent"], 0.0);
        assert!(windows[2]["resets_at"].is_null());

        assert_eq!(windows[3]["id"], "3p-weekly");
        assert!(windows[3]["resets_at"].is_null());
    }

    #[test]
    fn detects_signed_out_usage_errors() {
        let parsed = parse_usage_json(
            b"",
            b"Error: You are not logged into Antigravity. Please authenticate first.",
            false,
        );
        assert_eq!(parsed["status"], "signed_out");
        assert_eq!(parsed["auth_status"], "signed_out");
    }

    #[test]
    fn parses_models_into_grouped_effort_catalog_and_resolves_cli_ids() {
        let output = "\
Fetching available models...
gemini-4-neon-high\tGemini 4 Neon (High)
gemini-4-neon-xhigh\tGemini 4 Neon (XHigh)
gemini-4-neon-medium\tGemini 4 Neon (Medium)
gemini-4-neon-low\tGemini 4 Neon (Low)
gemini-pro-orchestrator-neon\tOrchestrator (Neon)
claude-opus-5-5-high\tClaude Opus 5.5 (High)
claude-opus-5-5-low\tClaude Opus 5.5 (Low)
";
        let catalog = parse_models_output(output);
        let models = catalog["models"].as_array().unwrap();
        assert_eq!(models.len(), 3);
        assert_eq!(models[0]["id"], "gemini-4-neon");
        assert_eq!(models[0]["label"], "Gemini 4 Neon");
        assert_eq!(models[0]["default_effort"], "high");
        assert_eq!(
            models[0]["effort_options"],
            json!(["low", "medium", "high", "xhigh"])
        );
        assert_eq!(models[1]["id"], "gemini-pro-orchestrator-neon");
        assert_eq!(models[1]["effort_options"], json!([]));
        assert_eq!(
            resolve_cli_model("gemini-4-neon", "xhigh", Some(&catalog)),
            "gemini-4-neon-xhigh"
        );
        assert_eq!(
            resolve_cli_model("gemini-4-neon", "", Some(&catalog)),
            "gemini-4-neon-high"
        );
        assert_eq!(
            resolve_cli_model("gemini-pro-orchestrator-neon", "", Some(&catalog)),
            "gemini-pro-orchestrator-neon"
        );
    }
}
