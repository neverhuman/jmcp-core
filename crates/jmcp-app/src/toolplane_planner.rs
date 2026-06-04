use chrono::{DateTime, Utc};
use jmcp_domain::{
    CapabilityCard, Evidence, PlanDAG, PlanEdge, PlanNode, PlanRequest, PlanStatus, PlanStepStatus,
    RiskTier,
};
use std::collections::BTreeSet;
use uuid::Uuid;

use crate::{AppError, AppResult};

#[path = "toolplane_planner_select.rs"]
mod select;

#[cfg(test)]
#[path = "toolplane_planner_tests.rs"]
mod tests;

use select::{
    capability_risk, objective_risk, select_capabilities, select_for_step, CapabilityChoice,
};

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

fn evidence(kind: &str, uri: &str, captured_at: DateTime<Utc>) -> Evidence {
    Evidence {
        kind: kind.to_owned(),
        uri: uri.to_owned(),
        captured_at,
    }
}
