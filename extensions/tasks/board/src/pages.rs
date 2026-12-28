//! Bounded task page checks shared by session, project and review views.
use serde_json::{json, Map, Value};

/// The longest project ID the task store accepts.
pub const PROJECT_BYTES: usize = 128;
/// Whether `project` can name a project in a subscription.
pub fn valid_project(project: &str) -> bool {
    !project.is_empty() && project.len() <= PROJECT_BYTES && !project.chars().any(char::is_control)
}

/// One session's view of a stage: the tasks its identity owns and, in To do
/// and Backlog, those for any session. The session is its identity
/// (`launch_id:...` or `run_id:...`), never its name, on the computer `host`
/// names (empty: this computer).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PageScope<'a> {
    pub host: &'a str,
    pub session_id: &'a str,
}

/// The reply of an hgs that cannot read one session's view.
pub const UPDATE_FOR_SESSION_PAGES: &str = "Update hgs to read one session's tasks.";
pub const UPDATE_FOR_TASK_SEARCH: &str = "Update hgs to search tasks.";

pub fn checked_queried_page(
    reply: &Map<String, Value>,
    project: &str,
    stage: &str,
    limit: usize,
    scope: Option<PageScope>,
    query: Option<&str>,
) -> Result<Value, String> {
    let query = query.map(str::trim).filter(|q| !q.is_empty());
    if query.is_some() && reply.get("query").and_then(Value::as_str) != query {
        return Err(UPDATE_FOR_TASK_SEARCH.into());
    }
    let mut out = checked_scoped_page(reply, project, stage, limit, scope)?;
    if let Some(query) = query {
        out["query"] = json!(query);
    }
    Ok(out)
}

pub const REVIEW_GROUPS: [&str; 4] = ["person", "technical", "triage", "team"];

pub const QUICK_REVIEW_LANES: [&str; 8] = [
    "all",
    "work",
    "ready",
    "check",
    "rework",
    "parked",
    "unclassified",
    "unresolved",
];

/// Old task lists omit these counts. Only a complete bounded counter set
/// advertises quick-review queues to the renderer.
pub fn add_quick_review_counts(reply: &Map<String, Value>, page: &mut Value) -> bool {
    let Some(counts) = reply.get("quick_review_counts").and_then(Value::as_object) else {
        return false;
    };
    let count = |lane| counts.get(lane).and_then(Value::as_u64);
    if !QUICK_REVIEW_LANES
        .iter()
        .all(|lane| count(*lane).is_some_and(|n| n < (1u64 << 53)))
        || count("check")
            .and_then(|n| n.checked_add(count("rework")?))
            .and_then(|n| n.checked_add(count("unclassified")?))
            != count("work")
    {
        return false;
    }
    page["quick_review_counts"] = Value::Object(
        QUICK_REVIEW_LANES
            .into_iter()
            .map(|lane| (lane.to_owned(), counts[lane].clone()))
            .collect(),
    );
    true
}

pub fn check_quick_review_lane(
    reply: &Map<String, Value>,
    mut page: Value,
    lane: &str,
) -> Result<Value, String> {
    let invalid = || "Invalid quick review queue response.".to_owned();
    if reply.get("quick_review_lane").and_then(Value::as_str) != Some(lane)
        || !add_quick_review_counts(reply, &mut page)
    {
        return Err(invalid());
    }
    let total = page["quick_review_counts"][lane]
        .as_u64()
        .ok_or_else(invalid)?;
    let position = page["page"]["position"].as_u64().ok_or_else(invalid)?;
    let rows = page["tasks"].as_array().ok_or_else(invalid)?;
    if page["page"]["total"] != total
        || !page["page"]["previous"].is_null() && !page["page"]["previous"].is_string()
        || position
            .checked_add(rows.len() as u64)
            .is_none_or(|end| end > total)
        || rows.iter().any(|row| {
            !row["team"].is_null()
                || row["team_invalid"] == true
                || row["review_lane"] == "team"
                || !match lane {
                    "all" => row["quick_review_status"]
                        .as_str()
                        .is_some_and(crate::quick_review::ordinary_status),
                    "work" => {
                        matches!(
                            row["quick_review_status"].as_str(),
                            Some("check" | "rework" | "unclassified")
                        ) && row["review_report_id"].is_string()
                    }
                    kind => row["quick_review_status"] == kind,
                }
        })
        || !page["revision"]
            .as_str()
            .is_some_and(|rev| !rev.is_empty() && rev.len() <= 128)
    {
        return Err(invalid());
    }
    page["quick_review_lane"] = json!(lane);
    page["damaged_total"] = json!(reply
        .get("damaged_total")
        .and_then(Value::as_u64)
        .ok_or_else(invalid)?);
    Ok(page)
}

pub fn check_review_lane(
    reply: &Map<String, Value>,
    mut page: Value,
    lane: &str,
) -> Result<Value, String> {
    if reply.get("review_lane").and_then(Value::as_str) != Some(lane) {
        return Err("Update hgs to use review queues.".into());
    }
    let invalid = || "Invalid review queue response.".to_owned();
    let counts = reply.get("review_counts").ok_or_else(invalid)?;
    let mut total = 0u64;
    for group in REVIEW_GROUPS {
        let count = counts[group].as_u64().ok_or_else(invalid)?;
        if matches!(lane, "all") || lane == group {
            total = total.checked_add(count).ok_or_else(invalid)?;
        }
    }
    let position = page["page"]["position"].as_u64().ok_or_else(invalid)?;
    let rows = page["tasks"].as_array().ok_or_else(invalid)?;
    if page["page"]["total"].as_u64() != Some(total)
        || !page["page"]["previous"].is_null() && !page["page"]["previous"].is_string()
        || position
            .checked_add(rows.len() as u64)
            .is_none_or(|end| end > total)
        || rows.iter().any(|row| {
            !row["review_lane"].as_str().is_some_and(|group| {
                REVIEW_GROUPS.contains(&group) && (lane == "all" || lane == group)
            })
        })
        || !page["revision"]
            .as_str()
            .is_some_and(|rev| !rev.is_empty() && rev.len() <= 128)
    {
        return Err(invalid());
    }
    page["review_counts"] = counts.clone();
    page["review_lane"] = json!(lane);
    page["damaged_total"] = json!(reply
        .get("damaged_total")
        .and_then(Value::as_u64)
        .ok_or_else(invalid)?);
    Ok(page)
}

/// A page reply, only when it is the requested page of this project's stage:
/// `{tasks, page, counts, revision}`. An hgs without paged lists is refused.
pub fn checked_page(
    reply: &Map<String, Value>,
    project: &str,
    stage: &str,
    limit: usize,
) -> Result<Value, String> {
    checked_scoped_page(reply, project, stage, limit, None)
}

/// [`checked_page`], and when `scope` is set, only the view of that session:
/// an hgs that does not echo it read another view and is refused.
pub fn checked_scoped_page(
    reply: &Map<String, Value>,
    project: &str,
    stage: &str,
    limit: usize,
    scope: Option<PageScope>,
) -> Result<Value, String> {
    if let Some(scope) = scope {
        let echo = reply.get("session");
        if echo.and_then(|e| e["host"].as_str()) != Some(scope.host)
            || echo.and_then(|e| e["session_id"].as_str()) != Some(scope.session_id)
        {
            return Err(UPDATE_FOR_SESSION_PAGES.into());
        }
    }
    if reply.get("project").and_then(|p| p["id"].as_str()) != Some(project) {
        return Err("The task page did not match the selected project.".into());
    }
    let page = reply.get("page").ok_or("Update hgs to read task pages.")?;
    let tasks = reply
        .get("tasks")
        .and_then(Value::as_array)
        .ok_or("Invalid task page.")?;
    if page["schema"] != 1
        || page["stage"].as_str() != Some(stage)
        || tasks.len() > limit
        || tasks.iter().any(|t| t["stage"].as_str() != Some(stage))
        || !page["next"].is_null() && !page["next"].is_string()
    {
        return Err("Invalid task page.".into());
    }
    let mut tasks = tasks.clone();
    present_rows(&mut tasks);
    let mut out = json!({
        "tasks": tasks,
        "page": page,
        "counts": reply.get("counts").cloned().unwrap_or(Value::Null),
        "revision": reply.get("revision").cloned().unwrap_or(Value::Null),
    });
    if scope.is_some() {
        out["session"] = reply["session"].clone();
    }
    Ok(out)
}

/// The bounded page and the batched subscription publish the same task rows.
pub fn present_rows(rows: &mut [Value]) {
    for task in rows {
        if let Some(task) = task.as_object_mut() {
            crate::present_review(task);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn subscriptions_and_requested_pages_publish_the_same_bounded_evidence() {
        let reply = json!({
            "project": {"id": "p"},
            "session": {"host": "build", "session_id": "run_id:s"},
            "page": {"schema": 1, "stage": "review"},
            "query": "fix",
            "tasks": [{
                "stage": "review", "history_revision": "a".repeat(64),
                "review_report_id": "report", "quick_review_status": "ready",
                "quick_review": {"kind": "ready", "evidence": "checked"},
                "execution": {"attempts": 2, "requirement": 4, "unknown": ["private"]}
            }]
        });
        let mut rows = reply["tasks"].as_array().unwrap().clone();
        present_rows(&mut rows);
        let scope = PageScope {
            host: "build",
            session_id: "run_id:s",
        };
        let page = |scope, query| {
            checked_queried_page(
                reply.as_object().unwrap(),
                "p",
                "review",
                1,
                Some(scope),
                Some(query),
            )
        };
        let result = page(scope, "fix").unwrap();
        assert_eq!(result["tasks"], json!(rows));
        assert_eq!(rows[0]["execution"]["has_unknown"], true);
        assert!(rows[0]["execution"].get("unknown").is_none());
        assert_eq!(rows[0]["review_report_id"], "report");
        assert!(page(
            PageScope {
                host: "other",
                ..scope
            },
            "fix"
        )
        .is_err());
        assert!(page(scope, "different").is_err());
    }
}
