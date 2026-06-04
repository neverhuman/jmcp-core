use crate::util::{read_json, write_json};
use anyhow::Result;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

pub(crate) fn write_summary(input: &Path, output: &Path) -> Result<()> {
    let report = read_json(input)?;
    let mut counts = BTreeMap::<String, u64>::new();
    let findings = match report.get("findings").and_then(Value::as_array) {
        Some(findings) => findings.clone(),
        None => Vec::new(),
    };
    for finding in findings {
        let rule = finding
            .get("rule")
            .or_else(|| finding.get("rule_id"))
            .and_then(Value::as_str)
            .unwrap_or("unknown");
        *counts.entry(rule.to_owned()).or_default() += 1;
    }
    let caps_applied = match report.get("caps_applied") {
        Some(value) => value.clone(),
        None => json!([]),
    };
    let summary = json!({
        "score": numeric_score(&report),
        "raw_score": report.get("raw_score").cloned().unwrap_or(Value::Null),
        "caps_applied": caps_applied,
        "rule_counts": counts,
    });
    write_json(output, &summary)
}

pub(crate) fn compare(baseline_path: &Path, current_path: &Path) -> Result<()> {
    let baseline = read_json(baseline_path)?;
    let current = read_json(current_path)?;
    let baseline_fields = fields(&baseline);
    let current_fields = fields(&current);
    println!(
        "[ratchet] baseline: score={} caps={} findings={}  |  current: score={} caps={} findings={}",
        display_score(baseline_fields.score),
        baseline_fields.caps.len(),
        baseline_fields.findings,
        display_score(current_fields.score),
        current_fields.caps.len(),
        current_fields.findings
    );
    let regressions = regressions(&baseline_fields, &current_fields);
    let new_caps = current_fields
        .caps
        .difference(&baseline_fields.caps)
        .cloned()
        .collect::<Vec<_>>();
    if !new_caps.is_empty() && regressions.is_empty() {
        println!(
            "[ratchet] note: cap set changed (new: {}) but score/count/findings did not worsen - allowed; fix the new cap next.",
            new_caps.join(", ")
        );
    }
    if regressions.is_empty() {
        println!("[ratchet] OK - no jankurai regression");
        Ok(())
    } else {
        eprintln!("[ratchet] REGRESSION - rejected:");
        for regression in regressions {
            eprintln!("   - {regression}");
        }
        eprintln!(
            "[ratchet] fix it, or run `ops/ci/jankurai-ratchet.sh --accept` only if the audit improved."
        );
        std::process::exit(1);
    }
}

struct JankuraiFields {
    score: f64,
    caps: BTreeSet<String>,
    findings: u64,
}

fn fields(value: &Value) -> JankuraiFields {
    JankuraiFields {
        score: numeric_score(value),
        caps: caps(value),
        findings: finding_count(value),
    }
}

fn regressions(baseline: &JankuraiFields, current: &JankuraiFields) -> Vec<String> {
    let mut out = Vec::new();
    if current.score < baseline.score {
        out.push(format!(
            "score dropped {} -> {}",
            display_score(baseline.score),
            display_score(current.score)
        ));
    }
    if current.caps.len() > baseline.caps.len() {
        let added = current
            .caps
            .difference(&baseline.caps)
            .cloned()
            .collect::<Vec<_>>()
            .join(", ");
        out.push(format!(
            "cap count rose {} -> {} (added: {added})",
            baseline.caps.len(),
            current.caps.len()
        ));
    }
    if current.findings > baseline.findings {
        out.push(format!(
            "findings rose {} -> {}",
            baseline.findings, current.findings
        ));
    }
    out
}

fn caps(value: &Value) -> BTreeSet<String> {
    value
        .get("caps_applied")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(str::to_owned)
        .collect()
}

fn finding_count(value: &Value) -> u64 {
    if let Some(counts) = value.get("rule_counts").and_then(Value::as_object) {
        if !counts.is_empty() {
            return counts.values().filter_map(Value::as_u64).sum();
        }
    }
    if let Some(findings) = value.get("findings").and_then(Value::as_array) {
        return findings.len() as u64;
    }
    let Some(decision) = value.get("decision") else {
        return 0;
    };
    if let Some(count) = decision.get("finding_count").and_then(Value::as_u64) {
        return count;
    }
    decision
        .get("hard_findings")
        .and_then(Value::as_u64)
        .unwrap_or(0)
        + decision
            .get("soft_findings")
            .and_then(Value::as_u64)
            .unwrap_or(0)
}

fn numeric_score(value: &Value) -> f64 {
    match value.get("score") {
        Some(Value::Number(number)) => number.as_f64().unwrap_or(0.0),
        Some(Value::Object(score)) => match score
            .get("final")
            .or_else(|| score.get("value"))
            .and_then(Value::as_f64)
        {
            Some(score) => score,
            None => raw_score(value),
        },
        _ => raw_score(value),
    }
}

fn raw_score(value: &Value) -> f64 {
    value
        .get("raw_score")
        .and_then(Value::as_f64)
        .unwrap_or(0.0)
}

fn display_score(score: f64) -> String {
    if score.fract() == 0.0 {
        format!("{score:.0}")
    } else {
        format!("{score}")
    }
}
