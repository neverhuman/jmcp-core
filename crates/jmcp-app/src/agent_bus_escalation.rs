//! Bridge a rules-engine [`RuleHit`] into the effect ledger as an escalation.
//!
//! The bus and its [`RulesEngine`](jmcp_agent_bus::RulesEngine) are store-free
//! and deterministic; this is the one place a fired rule becomes a durable,
//! human-reviewable escalation packet so a failing tapped agent surfaces on the
//! same approval surface as every other R-tier event.

use chrono::Utc;
use jmcp_agent_bus::RuleHit;
use jmcp_domain::{EscalationPacket, Evidence, RiskTier};
use uuid::Uuid;

use crate::{AppResult, AppState};

impl AppState {
    /// Record a [`RuleHit`] as an escalation packet in the effect ledger.
    ///
    /// Bus rules watch operational health (non-zero exits, error bursts), so the
    /// escalation lands at [`RiskTier::R2`] and requests human review with a
    /// concrete rollback pointer back to the agent's live stream.
    pub fn escalate_agent_rule_hit(&self, hit: &RuleHit) -> AppResult<()> {
        let now = Utc::now();
        let packet = EscalationPacket {
            id: Uuid::new_v4(),
            title: hit.title.clone(),
            reason: format!(
                "agent {} run {}: {}",
                hit.agent_id, hit.run_id, hit.reason
            ),
            risk_tier: RiskTier::R2,
            requested_approval: true,
            rollback_plan: Some(format!(
                "Inspect the live stream at /agents/{}/stream and stop the run if the failure is real.",
                hit.agent_id
            )),
            evidence: vec![
                Evidence {
                    kind: "agent.rule".to_owned(),
                    uri: format!("jmcp://agent-bus/rule/{}", hit.rule_id),
                    captured_at: now,
                },
                Evidence {
                    kind: "agent.run".to_owned(),
                    uri: format!("jmcp://agents/{}/runs/{}", hit.agent_id, hit.run_id),
                    captured_at: now,
                },
            ],
            created_at: now,
        };
        let store = self.store.lock().expect("store lock");
        store.record_escalation_packet(&packet)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use jmcp_store::SqliteStore;

    #[test]
    fn rule_hit_records_one_escalation_packet() {
        let state = AppState::new(SqliteStore::in_memory().unwrap());
        let hit = RuleHit {
            rule_id: "agent.process.nonzero-exit".to_owned(),
            title: "Tapped agent exited non-zero".to_owned(),
            agent_id: "agent-1".to_owned(),
            run_id: "run-1".to_owned(),
            reason: "process exited with code 2".to_owned(),
            count: 1,
        };
        state.escalate_agent_rule_hit(&hit).unwrap();

        let calls = state.tool_calls().unwrap();
        let escalations = calls["escalations"].as_array().unwrap();
        assert_eq!(escalations.len(), 1);
        assert_eq!(escalations[0]["riskTier"], "r2");
        assert!(escalations[0]["reason"]
            .as_str()
            .unwrap()
            .contains("agent agent-1 run run-1"));
    }
}
