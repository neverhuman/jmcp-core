use jmcp_broker::RuntimeOutcome;
use jmcp_domain::{CapabilityCard, Evidence, ToolCallStatus};
use serde_json::{json, Value};

use super::redaction::scrub_runtime_output_for_broker;
use crate::toolplane::support::{dry_run_output, evidence};

pub(in crate::toolplane) struct BrokerExecution {
    pub(in crate::toolplane) status: ToolCallStatus,
    pub(in crate::toolplane) output: Value,
    pub(in crate::toolplane) evidence: Vec<Evidence>,
    pub(in crate::toolplane) redacted: bool,
    pub(in crate::toolplane) diagnostic_class: Option<String>,
}

impl BrokerExecution {
    pub(in crate::toolplane) fn dry_run(capability: &CapabilityCard) -> Self {
        Self {
            status: ToolCallStatus::DryRunReady,
            output: dry_run_output(capability),
            evidence: Vec::new(),
            redacted: true,
            diagnostic_class: None,
        }
    }

    pub(in crate::toolplane) fn denied(capability: &CapabilityCard) -> Self {
        Self::denied_for(
            capability,
            "capability requires JMCP lease or explicit approval before invocation",
            "approval_required",
        )
    }

    pub(in crate::toolplane) fn denied_for(
        capability: &CapabilityCard,
        reason: impl Into<String>,
        diagnostic_class: impl Into<String>,
    ) -> Self {
        Self {
            status: ToolCallStatus::Denied,
            output: json!({
                "accepted": false,
                "reason": reason.into(),
                "riskTier": capability.risk_tier,
                "escalation": capability.escalation,
            }),
            evidence: vec![evidence("policy.gate", "jmcp://policy/escalation-model")],
            redacted: true,
            diagnostic_class: Some(diagnostic_class.into()),
        }
    }

    pub(in crate::toolplane) fn completed(output: Value, evidence: Vec<Evidence>) -> Self {
        Self {
            status: ToolCallStatus::Completed,
            output,
            evidence,
            redacted: false,
            diagnostic_class: None,
        }
    }

    /// Map a runtime [`RuntimeOutcome`] into the same `BrokerExecution` shape the
    /// internal providers produce. A provider-side tool failure (carried as a
    /// `diagnostic_class` on the outcome) is preserved as a `Failed` observation
    /// rather than reported as success.
    ///
    /// A misbehaving upstream can reflect the Authorization bearer back into its
    /// own output. Before the output is wrapped into an observation (and later
    /// persisted), it is scrubbed so a leaked credential never lands in the store.
    pub(in crate::toolplane) fn from_runtime_outcome(
        operation: &str,
        outcome: RuntimeOutcome,
    ) -> Self {
        let mut outcome = outcome;
        scrub_runtime_output_for_broker(&mut outcome.output);
        match outcome.diagnostic_class {
            Some(diagnostic_class) => Self {
                status: ToolCallStatus::Failed,
                output: json!({
                    "accepted": false,
                    "operation": operation,
                    "runtime": "mcp",
                    "result": outcome.output,
                }),
                evidence: outcome.evidence,
                redacted: outcome.redacted,
                diagnostic_class: Some(diagnostic_class),
            },
            None => Self {
                status: ToolCallStatus::Completed,
                output: json!({
                    "accepted": true,
                    "operation": operation,
                    "runtime": "mcp",
                    "result": outcome.output,
                }),
                evidence: outcome.evidence,
                redacted: outcome.redacted,
                diagnostic_class: None,
            },
        }
    }

    pub(in crate::toolplane) fn failed(
        diagnostic_class: &str,
        output: Value,
        evidence: Vec<Evidence>,
    ) -> Self {
        Self {
            status: ToolCallStatus::Failed,
            output,
            evidence,
            redacted: true,
            diagnostic_class: Some(diagnostic_class.to_owned()),
        }
    }
}
