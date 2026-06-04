use jmcp_broker::JankuraiAudit;
use jmcp_domain::CapabilityCard;
use serde_json::json;
use std::path::Path;

use super::BrokerExecution;
use crate::toolplane::support::evidence;

pub(super) fn execute_jankurai_report(capability: &CapabilityCard) -> BrokerExecution {
    let report_path = Path::new("target/jankurai/repo-score.json");
    let bytes = match std::fs::read(report_path) {
        Ok(bytes) => bytes,
        Err(err) => {
            return BrokerExecution::failed(
                "artifact_missing",
                json!({
                    "accepted": false,
                    "operation": capability.id,
                    "report": report_path.display().to_string(),
                    "reason": format!("Jankurai report artifact is unavailable: {err}"),
                }),
                vec![evidence(
                    "jankurai.report.missing",
                    "jmcp://jankurai/report",
                )],
            );
        }
    };
    match JankuraiAudit::from_report_bytes(&report_path.display().to_string(), &bytes) {
        Ok(audit) => BrokerExecution::completed(
            json!({
                "accepted": true,
                "operation": capability.id,
                "report": report_path.display().to_string(),
                "score": audit.score,
                "rawScore": audit.raw_score,
                "capCount": audit.cap_count(),
                "findingCount": audit.findings.len(),
                "hardFinding": audit.has_hard_finding(),
                "decision": audit.decision,
            }),
            vec![evidence("jankurai.report", "jmcp://jankurai/report")],
        ),
        Err(err) => BrokerExecution::failed(
            "artifact_malformed",
            json!({
                "accepted": false,
                "operation": capability.id,
                "report": report_path.display().to_string(),
                "reason": err.to_string(),
            }),
            vec![evidence(
                "jankurai.report.malformed",
                "jmcp://jankurai/report",
            )],
        ),
    }
}
