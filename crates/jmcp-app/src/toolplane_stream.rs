use jmcp_domain::{EscalationPacket, PlanDAG, ToolObservation};
use serde_json::{json, Value};

#[derive(Clone, Debug, PartialEq)]
pub(super) struct PlanStreamEvent {
    pub name: String,
    pub data: Value,
}

pub(super) fn plan_stream_events_from_parts(
    plan: &PlanDAG,
    observations: &[ToolObservation],
    escalations: &[EscalationPacket],
) -> Vec<PlanStreamEvent> {
    let mut events = Vec::new();
    events.push(event("jmcp.plan.snapshot", json!(plan)));
    for node in &plan.nodes {
        events.push(event(
            "jmcp.plan.node",
            json!({
                "planId": plan.id,
                "nodeId": &node.id,
                "capabilityId": &node.capability_id,
                "status": node.status,
                "riskTier": node.risk_tier,
                "requiresApproval": node.requires_approval,
            }),
        ));
    }
    let mut observations = observations
        .iter()
        .filter(|observation| observation.plan_id == Some(plan.id))
        .collect::<Vec<_>>();
    observations.sort_by_key(|observation| observation.observed_at);
    for observation in observations {
        events.push(event("jmcp.plan.observation", json!(observation)));
    }
    let plan_id = plan.id.to_string();
    let mut escalations = escalations
        .iter()
        .filter(|packet| packet.reason.contains(&plan_id))
        .collect::<Vec<_>>();
    escalations.sort_by_key(|packet| packet.created_at);
    for packet in escalations {
        events.push(event("jmcp.plan.escalation", json!(packet)));
    }
    events.push(event(
        "jmcp.plan.terminal",
        json!({
            "planId": plan.id,
            "status": plan.status,
        }),
    ));
    events
}

pub(super) fn tuple_events(events: Vec<PlanStreamEvent>) -> Vec<(String, Value)> {
    events
        .into_iter()
        .map(|event| (event.name, event.data))
        .collect()
}

fn event(name: &str, data: Value) -> PlanStreamEvent {
    PlanStreamEvent {
        name: name.to_owned(),
        data,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Utc;
    use jmcp_domain::{
        Evidence, PlanNode, PlanStatus, PlanStepStatus, RiskTier, ToolCallMode, ToolCallStatus,
    };
    use uuid::Uuid;

    fn sample_plan() -> PlanDAG {
        let now = Utc::now();
        PlanDAG {
            id: Uuid::parse_str("cccccccc-cccc-4ccc-8ccc-cccccccccccc").unwrap(),
            title: "Plan".to_owned(),
            objective: "Objective".to_owned(),
            status: PlanStatus::Completed,
            risk_tier: RiskTier::R1,
            nodes: vec![PlanNode {
                id: "step-1".to_owned(),
                title: "Query".to_owned(),
                capability_id: Some("jmcp.memory.query".to_owned()),
                risk_tier: RiskTier::R0,
                status: PlanStepStatus::Completed,
                requires_approval: false,
                depends_on: Vec::new(),
            }],
            edges: Vec::new(),
            evidence: Vec::new(),
            created_at: now,
            updated_at: now,
        }
    }

    #[test]
    fn stream_events_include_snapshot_node_observation_escalation_and_terminal() {
        let plan = sample_plan();
        let now = Utc::now();
        let observation = ToolObservation {
            id: Uuid::new_v4(),
            call_id: Uuid::new_v4(),
            capability_id: "jmcp.memory.query".to_owned(),
            mode: ToolCallMode::Invoke,
            status: ToolCallStatus::Completed,
            output: json!({"accepted": true}),
            evidence: vec![Evidence {
                kind: "test".to_owned(),
                uri: "jmcp://test".to_owned(),
                captured_at: now,
            }],
            redacted: true,
            replay_safe: true,
            diagnostic_class: None,
            plan_id: Some(plan.id),
            plan_node_id: Some("step-1".to_owned()),
            observed_at: now,
        };
        let packet = EscalationPacket {
            id: Uuid::new_v4(),
            title: "Gate".to_owned(),
            reason: format!("Plan {} stopped before high-risk node", plan.id),
            risk_tier: RiskTier::R4,
            requested_approval: true,
            rollback_plan: None,
            evidence: Vec::new(),
            created_at: now,
        };

        let events = plan_stream_events_from_parts(&plan, &[observation], &[packet]);
        let names = events
            .iter()
            .map(|event| event.name.as_str())
            .collect::<Vec<_>>();

        assert_eq!(
            names,
            vec![
                "jmcp.plan.snapshot",
                "jmcp.plan.node",
                "jmcp.plan.observation",
                "jmcp.plan.escalation",
                "jmcp.plan.terminal"
            ]
        );
        assert_eq!(events[1].data["nodeId"], "step-1");
        assert_eq!(events[2].data["planNodeId"], "step-1");
        assert_eq!(events[4].data["status"], "completed");
    }

    #[test]
    fn stream_filters_observations_and_escalations_to_plan() {
        let plan = sample_plan();
        let now = Utc::now();
        let unrelated = ToolObservation {
            id: Uuid::new_v4(),
            call_id: Uuid::new_v4(),
            capability_id: "jmcp.memory.query".to_owned(),
            mode: ToolCallMode::Invoke,
            status: ToolCallStatus::Completed,
            output: json!({}),
            evidence: Vec::new(),
            redacted: true,
            replay_safe: true,
            diagnostic_class: None,
            plan_id: Some(Uuid::new_v4()),
            plan_node_id: Some("step-1".to_owned()),
            observed_at: now,
        };
        let unrelated_packet = EscalationPacket {
            id: Uuid::new_v4(),
            title: "Other".to_owned(),
            reason: "other plan".to_owned(),
            risk_tier: RiskTier::R4,
            requested_approval: true,
            rollback_plan: None,
            evidence: Vec::new(),
            created_at: now,
        };

        let events = plan_stream_events_from_parts(&plan, &[unrelated], &[unrelated_packet]);

        assert!(events
            .iter()
            .all(|event| event.name != "jmcp.plan.observation"));
        assert!(events
            .iter()
            .all(|event| event.name != "jmcp.plan.escalation"));
    }
}
