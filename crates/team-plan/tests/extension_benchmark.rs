//! Both engines read the same verdicts and expected destinations. Teams
//! implements the work on a task and verifies it on a separate stage node.
//! A board has two explicit stages and its own review and permission checks.
use serde_json::{json, Value};
use zerus_team_plan::{
    builtin,
    pipeline::{after_report, after_verdict, Step},
    Node, NodeId, NodeKind, Pipeline, StageKind,
};

fn docs_pipeline() -> Pipeline {
    builtin()
        .pipelines
        .into_iter()
        .find(|p| p.id == "docs")
        .unwrap()
}

fn report(id: NodeId) -> Node {
    serde_json::from_value(json!({
        "id": id, "phase": 1, "title": "Write instructions", "role": "developer",
        "state": "reported", "implementer": "writer", "pipeline": "docs", "round": 1
    }))
    .unwrap()
}

fn verification(task: &Node, pipeline: &Pipeline) -> Node {
    let Step::Stage { index, kind, role } = after_report(task, pipeline) else {
        panic!("every implementation report must enter verification");
    };
    assert_eq!(
        (index, kind, role.as_str()),
        (0, StageKind::Review, "reviewer")
    );
    Node {
        id: 100 * task.id + task.round,
        kind: NodeKind::Stage,
        title: "Check instructions".into(),
        stage_of: Some(task.id),
        stage_index: index,
        role,
        ..task.clone()
    }
}

#[test]
fn shared_board_cases_match_the_builtin_docs_pipeline_with_two_rounds() {
    let fixture: Value = serde_json::from_str(include_str!(
        "../../../examples/extensions/teams-benchmark.json"
    ))
    .unwrap();
    assert_eq!(fixture["schema"], 1);
    let workflow = &fixture["workflow"];
    assert_eq!(workflow["api"], "board.workflow/1");
    assert_eq!(
        workflow["stages"],
        json!([
            {"id":"implement","onReturn":"implement"},
            {"id":"verify","onReturn":"implement"}
        ])
    );
    let mut pipeline = docs_pipeline();
    pipeline.max_rounds = serde_json::from_value(workflow["maxRounds"].clone()).unwrap();
    assert_eq!(pipeline.rounds(), 2);

    let mut destinations = Vec::new();
    for (id, case) in (1..).zip(fixture["cases"].as_array().unwrap()) {
        let mut task = report(id);
        let mut destination = "implement";
        let steps = case["steps"].as_array().unwrap();
        assert_eq!(steps.len(), 2, "each case must exercise rework");
        for step in steps {
            assert_eq!(destination, "implement", "unexpected extra round in {case}");
            assert_eq!(step["round"], task.round);
            let stage = verification(&task, &pipeline);
            let pass = match step["verdict"].as_str() {
                Some("return") => false,
                Some("pass") => true,
                _ => panic!("unknown verdict in {step}"),
            };
            destination = match after_verdict(&task, &stage, pass, &pipeline) {
                Step::ReturnToImplementer { round } => {
                    task.round = round;
                    "implement"
                }
                Step::Accept => "accepted",
                Step::ToLead { .. } => "lead",
                other => panic!("unexpected destination {other:?} in {case}"),
            };
            assert_eq!(step["expect"], destination, "{case}");
            assert_eq!(step["nextRound"], task.round, "{case}");
        }
        destinations.push(destination);
    }
    // Both branches must actually run, including the path to the lead.
    destinations.sort_unstable();
    assert_eq!(destinations, ["accepted", "lead"]);
}

#[test]
fn previous_round_and_other_task_verdicts_go_to_the_lead() {
    // Keep the native third round available to distinguish a stale return
    // from a valid return that has exhausted its budget. The ops layer
    // rejects stale attempts even before this fallback in the pure rule.
    let pipeline = docs_pipeline();
    let mut task = report(1);
    let old = verification(&task, &pipeline);
    let Step::ReturnToImplementer { round } = after_verdict(&task, &old, false, &pipeline) else {
        panic!("the first return must request rework");
    };
    task.round = round;
    let mut other = report(2);
    other.round = round;
    for invalid in [old, verification(&other, &pipeline)] {
        for pass in [true, false] {
            assert!(matches!(
                after_verdict(&task, &invalid, pass, &pipeline),
                Step::ToLead { .. }
            ));
        }
    }
    let current = verification(&task, &pipeline);
    assert_eq!(
        after_verdict(&task, &current, true, &pipeline),
        Step::Accept
    );
    assert_eq!(
        after_verdict(&task, &current, false, &pipeline),
        Step::ReturnToImplementer { round: 3 }
    );
}
