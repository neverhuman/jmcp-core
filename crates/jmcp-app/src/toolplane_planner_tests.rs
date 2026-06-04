use super::*;
use crate::toolplane::support::builtin_capabilities;
use jmcp_domain::{PlanRequest, PlanStepStatus, RiskTier};

fn plan(objective: &str, steps: Vec<&str>) -> PlanDAG {
    build_plan_dag(
        PlanRequest {
            title: String::new(),
            objective: objective.to_owned(),
            steps: steps.into_iter().map(str::to_owned).collect(),
            risk_tier: None,
        },
        &builtin_capabilities(),
    )
    .unwrap()
}

fn capability_ids(plan: &PlanDAG) -> Vec<&str> {
    plan.nodes
        .iter()
        .filter_map(|node| node.capability_id.as_deref())
        .collect()
}

#[test]
fn code_repo_objective_preserves_steps_and_appends_required_capabilities() {
    let plan = plan(
        "Trace repo code ownership for dispatch",
        vec!["Collect context", "Ask Jeryu codegraph"],
    );

    assert_eq!(plan.nodes[0].title, "Collect context");
    assert_eq!(plan.nodes[1].title, "Ask Jeryu codegraph");
    assert_eq!(
        capability_ids(&plan),
        vec![
            "jmcp.memory.query",
            "jeryu.codegraph.query",
            "jankurai.proof.audit"
        ]
    );
    assert!(plan
        .nodes
        .iter()
        .all(|node| node.status == PlanStepStatus::Ready));
}

#[test]
fn standards_ci_objective_includes_ci_evidence() {
    let plan = plan(
        "Apply Jankurai standards to GitHub CI test failures",
        Vec::new(),
    );

    assert_eq!(
        capability_ids(&plan),
        vec![
            "jankurai.proof.audit",
            "jmcp.memory.query",
            "jeryu.ci.evidence"
        ]
    );
    assert_eq!(plan.nodes[2].risk_tier, RiskTier::R0);
}

#[test]
fn synthesis_keeps_zyal_as_blocked_escalation() {
    let plan = plan("Synthesize a release strategy across evidence", Vec::new());

    assert_eq!(
        capability_ids(&plan),
        vec!["jmcp.memory.query", "jekko.reason", "zyal.run"]
    );
    let zyal = plan.nodes.last().unwrap();
    assert_eq!(zyal.capability_id.as_deref(), Some("zyal.run"));
    assert_eq!(zyal.risk_tier, RiskTier::R4);
    assert_eq!(zyal.status, PlanStepStatus::Blocked);
    assert!(zyal.requires_approval);
    assert_eq!(plan.risk_tier, RiskTier::R4);
}

#[test]
fn mutation_objective_blocks_only_mutation_node() {
    let plan = plan("Deploy a repo-write mutation after proof", Vec::new());

    assert_eq!(
        capability_ids(&plan),
        vec!["jmcp.memory.query", "jankurai.proof.audit", "zyal.run"]
    );
    assert_eq!(plan.nodes[0].status, PlanStepStatus::Ready);
    assert_eq!(plan.nodes[1].status, PlanStepStatus::Ready);
    assert_eq!(plan.nodes[2].status, PlanStepStatus::Blocked);
    assert!(plan.nodes[2].requires_approval);
}
