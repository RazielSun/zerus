//! Translate a portable, untrusted workflow into a reviewable Teams draft.
//! No lookup, route selection, execution identity, journal or delivery.
use super::{
    delivery::{issue, number, Result},
    input,
};
use serde::Deserialize;
use serde_json::json;
use std::{collections::BTreeSet, ffi::OsString};
use zerus_team_plan::{
    draft::DraftInput, forbidden_char, graph, id_problem, name_problem, NodeKind,
};

const HELP: &str = "hgs extension plan FILE --next-node N
Read teams.plan/1 from FILE or - and print a draft and dependency layers.
Use local IDs 1..N. Get next_node from hgs team phases. Review every field.
Only the Teams service may validate live routes and admit a draft.";
const API: &str = "teams.plan/1";
const LIMIT: usize = 128 * 1024;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Proposal {
    api: String,
    draft: DraftInput,
}

fn path_ok(path: &str) -> bool {
    !path.is_empty()
        && path.len() <= 4096
        && forbidden_char(path).is_none()
        && !path.contains(':')
        && !path
            .split(['/', '\\'])
            .any(|s| matches!(s, "" | "." | ".."))
}

fn prepare(text: &str, first: u32) -> Result<String> {
    let bad = |hint: &str| issue("invalid_plan", hint);
    let Proposal { api, mut draft } = serde_json::from_str(text)
        .map_err(|_| bad("Supply a teams.plan/1 draft without extra or runtime fields."))?;
    let count = draft.nodes.len();
    let named = |s: &str, max| !s.trim().is_empty() && name_problem(s, "text", max).is_none();
    if api != API
        || !named(&draft.title, 200)
        || !(1..=200).contains(&count)
        || first == 0
        || first.checked_add(count as u32).is_none()
    {
        return Err(bad(
            "Use teams.plan/1, a phase title, 1 to 200 nodes and a valid next_node.",
        ));
    }
    for (i, node) in draft.nodes.iter_mut().enumerate() {
        if node.id as usize != i + 1
            || node.kind == NodeKind::Stage
            || node.assignee.is_some()
            || id_problem(&node.role, "role").is_some()
            || id_problem(&node.pipeline, "pipeline").is_some()
        {
            return Err(bad(
                "Use ordered IDs from 1, task or check, a role and pipeline, and no assignee.",
            ));
        }
        if !named(&node.title, 200)
            || node.text.len() > 16384
            || forbidden_char(&node.text.replace(['\n', '\t'], "")).is_some()
            || !(1..=32).contains(&node.criteria.len())
            || !node.criteria.iter().all(|c| named(c, 2048))
            || node.writes.len() > 200
            || !node.writes.iter().all(|p| path_ok(p))
            || node.estimate_minutes > 525600
        {
            return Err(bad(
                "Check task text, estimate, acceptance criteria and project-relative write paths.",
            ));
        }
        let mut seen = BTreeSet::new();
        for dep in &mut node.deps {
            if dep.node == node.id
                || dep.node == 0
                || dep.node as usize > count
                || !seen.insert(dep.node)
            {
                return Err(bad(
                    "Use each local dependency once. Self and external dependencies are invalid.",
                ));
            }
            dep.node += first - 1;
        }
        node.id += first - 1;
    }
    let nodes: Vec<_> = draft.nodes.iter().map(|n| n.node(1)).collect();
    if !graph::cycles(&nodes).is_empty() {
        return Err(bad("Resolve cyclic dependencies."));
    }
    let layers = graph::layers(&nodes);
    Ok(
        json!({"apiVersion":1,"kind":"zerus-team-plan-preview","api":API,
        "requiresReview":true,"submitted":false,"firstNode":first,"layers":layers,"draft":draft})
        .to_string(),
    )
}

pub(super) fn run(args: &[OsString]) -> Result<String> {
    match args {
        [flag] if flag=="--help" || flag=="-h" => Ok(HELP.to_owned()),
        [flag] if flag=="--describe" => Ok(json!({"api":API,"usage":HELP,
            "limitBytes":LIMIT,"maxNodes":200,"liveReads":false,"writes":false,
            "example":serde_json::from_str::<serde_json::Value>(include_str!("../../examples/extensions/team-plan.json")).map_err(|_|issue("example","Invalid example."))?}).to_string()),
        [path,flag,value] if flag=="--next-node" => {
            let first=number(value)?;
            let raw=if path=="-" {input::read(std::io::stdin().lock(),LIMIT)}
                else {input::file(path,LIMIT)}.map_err(|_|issue("input","Use a local UTF-8 plan up to 128 KiB."))?;
            prepare(&raw,first)
        }
        _=>Err(issue("usage",HELP)),
    }
}
