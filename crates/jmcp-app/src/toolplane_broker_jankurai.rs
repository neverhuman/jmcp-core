use jmcp_broker::JankuraiAudit;
use jmcp_domain::CapabilityCard;
use serde_json::json;
use std::path::Path;
use std::process::Command;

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

pub(super) fn execute_jankurai_cli_surface(capability: &CapabilityCard) -> BrokerExecution {
    let args = match capability.id.as_str() {
        "jankurai.rules.list" => vec!["rules", "--help"],
        "jankurai.lane.list" => vec!["lane", "--help"],
        "jankurai.security.audit" => vec!["security", "--help"],
        "jankurai.coverage.audit" => vec!["coverage", "--help"],
        _ => {
            return BrokerExecution::failed(
                "runtime_not_wired",
                json!({
                    "accepted": false,
                    "operation": capability.id,
                    "reason": "no read-only Jankurai CLI surface is mapped for this capability",
                }),
                vec![evidence("jankurai.cli.missing", "jmcp://jankurai/cli")],
            );
        }
    };
    match Command::new("jankurai").args(&args).output() {
        Ok(output) if output.status.success() => {
            let stdout = String::from_utf8_lossy(&output.stdout);
            BrokerExecution::completed(
                json!({
                    "accepted": true,
                    "operation": capability.id,
                    "command": format!("jankurai {}", args.join(" ")),
                    "stdout": truncate(&stdout, 4000),
                }),
                vec![evidence("jankurai.cli", "jmcp://jankurai/cli")],
            )
        }
        Ok(output) => {
            let stderr = String::from_utf8_lossy(&output.stderr);
            BrokerExecution::failed(
                "jankurai_cli_failed",
                json!({
                    "accepted": false,
                    "operation": capability.id,
                    "command": format!("jankurai {}", args.join(" ")),
                    "status": output.status.code(),
                    "stderr": truncate(&stderr, 2000),
                }),
                vec![evidence("jankurai.cli.failed", "jmcp://jankurai/cli")],
            )
        }
        Err(err) => BrokerExecution::failed(
            "jankurai_cli_unavailable",
            json!({
                "accepted": false,
                "operation": capability.id,
                "reason": err.to_string(),
            }),
            vec![evidence("jankurai.cli.unavailable", "jmcp://jankurai/cli")],
        ),
    }
}

fn truncate(value: &str, max: usize) -> String {
    if value.len() <= max {
        return value.to_owned();
    }
    let end = (0..=max)
        .rev()
        .find(|index| value.is_char_boundary(*index))
        .unwrap_or(0);
    format!("{}...", &value[..end])
}
