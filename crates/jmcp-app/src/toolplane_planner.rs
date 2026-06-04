use chrono::{DateTime, Utc};
use jmcp_domain::{
    CapabilityCard, Evidence, PlanDAG, PlanEdge, PlanNode, PlanRequest, PlanStatus, PlanStepStatus,
    RiskTier,
};
use std::collections::BTreeSet;
use uuid::Uuid;

use crate::{AppError, AppResult};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct CapabilityChoice {
    id: &'static str,
    title: &'static str,
}

pub(super) fn build_plan_dag(
    request: PlanRequest,
    capabilities: &[CapabilityCard],
) -> AppResult<PlanDAG> {
    let objective = request.objective.trim().to_owned();
    if objective.is_empty() {
        return Err(AppError::State(
            "plan objective must not be empty".to_owned(),
        ));
    }

    let now = Utc::now();
    let base_risk = request.risk_tier.unwrap_or(RiskTier::R1);
    let choices = select_capabilities(&objective);
    let mut used = BTreeSet::new();
    let mut nodes = explicit_step_nodes(
        &request.steps,
        &objective,
        &choices,
        capabilities,
        base_risk,
        &mut used,
    );

    if request.steps.is_empty() {
        nodes = inferred_nodes(&choices, capabilities, base_risk, 0, &mut used);
    } else {
        let start_index = nodes.len();
        nodes.extend(inferred_nodes(
            &choices,
            capabilities,
            base_risk,
            start_index,
            &mut used,
        ));
    }

    if nodes.is_empty() {
        nodes.push(node(
            0,
            "Frame objective and collect evidence".to_owned(),
            None,
            base_risk,
            base_risk,
        ));
    }
    relink_nodes(&mut nodes);
    let edges = linear_edges(nodes.len());
    let risk_tier = nodes
        .iter()
        .map(|node| node.risk_tier)
        .chain(std::iter::once(base_risk))
        .max()
        .unwrap_or(RiskTier::R1);

    Ok(PlanDAG {
        id: Uuid::new_v4(),
        title: if request.title.trim().is_empty() {
            "JMCP governed plan".to_owned()
        } else {
            request.title
        },
        objective,
        status: PlanStatus::Ready,
        risk_tier,
        nodes,
        edges,
        evidence: vec![evidence("plan.created", "jmcp://plans/local", now)],
        created_at: now,
        updated_at: now,
    })
}

fn explicit_step_nodes(
    steps: &[String],
    objective: &str,
    choices: &[CapabilityChoice],
    capabilities: &[CapabilityCard],
    base_risk: RiskTier,
    used: &mut BTreeSet<&'static str>,
) -> Vec<PlanNode> {
    steps
        .iter()
        .enumerate()
        .map(|(index, step)| {
            let selected = select_for_step(step, choices).or_else(|| choices.get(index).copied());
            if let Some(choice) = selected {
                used.insert(choice.id);
            }
            let capability_id = selected.map(|choice| choice.id.to_owned());
            let risk = capability_id
                .as_deref()
                .map(|id| capability_risk(id, capabilities, base_risk))
                .unwrap_or_else(|| objective_risk(objective, base_risk));
            node(index, step.clone(), capability_id, risk, base_risk)
        })
        .collect()
}

fn inferred_nodes(
    choices: &[CapabilityChoice],
    capabilities: &[CapabilityCard],
    base_risk: RiskTier,
    start_index: usize,
    used: &mut BTreeSet<&'static str>,
) -> Vec<PlanNode> {
    let remaining = choices
        .iter()
        .filter(|choice| !used.contains(choice.id))
        .copied()
        .collect::<Vec<_>>();

    remaining
        .into_iter()
        .enumerate()
        .map(|(offset, choice)| {
            used.insert(choice.id);
            let risk = capability_risk(choice.id, capabilities, base_risk);
            node(
                start_index + offset,
                choice.title.to_owned(),
                Some(choice.id.to_owned()),
                risk,
                base_risk,
            )
        })
        .collect()
}

fn node(
    index: usize,
    title: String,
    capability_id: Option<String>,
    risk_tier: RiskTier,
    base_risk: RiskTier,
) -> PlanNode {
    let blocked = risk_tier.requires_lease() || risk_tier.requires_approval_gate();
    PlanNode {
        id: format!("step-{}", index + 1),
        title,
        capability_id,
        risk_tier,
        status: if blocked {
            PlanStepStatus::Blocked
        } else {
            PlanStepStatus::Ready
        },
        requires_approval: risk_tier.requires_approval_gate()
            || (base_risk.requires_approval_gate() && risk_tier == base_risk),
        depends_on: if index == 0 {
            Vec::new()
        } else {
            vec![format!("step-{index}")]
        },
    }
}

fn relink_nodes(nodes: &mut [PlanNode]) {
    for (index, plan_node) in nodes.iter_mut().enumerate() {
        plan_node.id = format!("step-{}", index + 1);
        plan_node.depends_on = if index == 0 {
            Vec::new()
        } else {
            vec![format!("step-{index}")]
        };
    }
}

fn linear_edges(len: usize) -> Vec<PlanEdge> {
    (1..len)
        .map(|index| PlanEdge {
            from: format!("step-{index}"),
            to: format!("step-{}", index + 1),
        })
        .collect()
}

fn select_capabilities(objective: &str) -> Vec<CapabilityChoice> {
    let lower = objective.to_lowercase();
    if is_mutation(&lower) {
        return vec![
            choice("jmcp.memory.query", "Query JMCP memory context"),
            choice("jankurai.proof.audit", "Run Jankurai proof audit"),
            choice(mutation_capability(&lower), "Hold mutation for approval"),
        ];
    }
    if is_standards(&lower) {
        let mut choices = vec![
            choice("jankurai.proof.audit", "Run Jankurai proof audit"),
            choice("jmcp.memory.query", "Query JMCP memory context"),
        ];
        if has_ci_context(&lower) {
            choices.push(choice("jeryu.ci.evidence", "Fetch Jeryu CI evidence"));
        }
        return choices;
    }
    if is_synthesis(&lower) {
        return vec![
            choice("jmcp.memory.query", "Query JMCP memory context"),
            choice("jekko.reason", "Synthesize with Jekko"),
            choice("zyal.run", "Escalate through approval-gated ZYAL"),
        ];
    }
    if is_code_or_repo(&lower) {
        let mut choices = vec![
            choice("jmcp.memory.query", "Query JMCP memory context"),
            choice("jeryu.codegraph.query", "Query Jeryu codegraph"),
            choice("jankurai.proof.audit", "Run Jankurai proof audit"),
        ];
        if needs_deep_reasoning(&lower) {
            choices.push(choice("jekko.reason", "Synthesize with Jekko"));
        }
        return choices;
    }
    vec![choice("jmcp.memory.query", "Query JMCP memory context")]
}

fn select_for_step(step: &str, choices: &[CapabilityChoice]) -> Option<CapabilityChoice> {
    let lower = step.to_lowercase();
    let id = if lower.contains("memory") || lower.contains("context") {
        "jmcp.memory.query"
    } else if lower.contains("codegraph") || lower.contains("jeryu") || lower.contains("symbol") {
        "jeryu.codegraph.query"
    } else if lower.contains("ci") || lower.contains("check") || lower.contains("workflow") {
        "jeryu.ci.evidence"
    } else if lower.contains("proof") || lower.contains("audit") || lower.contains("standard") {
        "jankurai.proof.audit"
    } else if lower.contains("jekko") || lower.contains("reason") || lower.contains("synth") {
        "jekko.reason"
    } else if lower.contains("zyal")
        || lower.contains("deploy")
        || lower.contains("mutat")
        || lower.contains("write")
    {
        "zyal.run"
    } else if lower.contains("jailgun") {
        "jailgun.run"
    } else {
        return None;
    };
    choices.iter().find(|choice| choice.id == id).copied()
}

fn capability_risk(id: &str, capabilities: &[CapabilityCard], base_risk: RiskTier) -> RiskTier {
    capabilities
        .iter()
        .find(|card| card.id == id)
        .map(|card| card.risk_tier)
        .unwrap_or(base_risk)
}

fn objective_risk(objective: &str, base_risk: RiskTier) -> RiskTier {
    if is_mutation(&objective.to_lowercase()) {
        RiskTier::R4
    } else {
        base_risk
    }
}

fn choice(id: &'static str, title: &'static str) -> CapabilityChoice {
    CapabilityChoice { id, title }
}

fn is_mutation(lower: &str) -> bool {
    lower.contains("deploy")
        || lower.contains("repo-write")
        || lower.contains("repo write")
        || lower.contains("write to repo")
        || lower.contains("mutat")
        || lower.contains("publish")
}

fn is_standards(lower: &str) -> bool {
    lower.contains("standard")
        || lower.contains("proof")
        || lower.contains("audit")
        || lower.contains("jankurai")
        || lower.contains("contract")
        || lower.contains("security")
        || lower.contains("compliance")
        || has_ci_context(lower)
}

fn is_synthesis(lower: &str) -> bool {
    lower.contains("synthesis")
        || lower.contains("synthesize")
        || lower.contains("strategy")
        || lower.contains("reason across")
        || lower.contains("compare approaches")
}

fn is_code_or_repo(lower: &str) -> bool {
    lower.contains("code")
        || lower.contains("repo")
        || lower.contains("crate")
        || lower.contains("module")
        || lower.contains("function")
        || lower.contains("symbol")
        || lower.contains("rust")
}

fn has_ci_context(lower: &str) -> bool {
    lower.contains(" ci")
        || lower.contains("ci ")
        || lower.contains("github action")
        || lower.contains("workflow")
        || lower.contains("check")
        || lower.contains("test")
        || lower.contains("build")
}

fn needs_deep_reasoning(lower: &str) -> bool {
    lower.contains("architecture")
        || lower.contains("design")
        || lower.contains("synthesize")
        || lower.contains("reason")
}

fn mutation_capability(lower: &str) -> &'static str {
    if lower.contains("jailgun") {
        "jailgun.run"
    } else {
        "zyal.run"
    }
}

fn evidence(kind: &str, uri: &str, captured_at: DateTime<Utc>) -> Evidence {
    Evidence {
        kind: kind.to_owned(),
        uri: uri.to_owned(),
        captured_at,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::toolplane::support::builtin_capabilities;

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
}
