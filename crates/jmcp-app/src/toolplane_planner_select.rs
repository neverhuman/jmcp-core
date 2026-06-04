use jmcp_domain::{CapabilityCard, RiskTier};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct CapabilityChoice {
    pub(super) id: &'static str,
    pub(super) title: &'static str,
}

pub(super) fn select_capabilities(objective: &str) -> Vec<CapabilityChoice> {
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

pub(super) fn select_for_step(
    step: &str,
    choices: &[CapabilityChoice],
) -> Option<CapabilityChoice> {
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

pub(super) fn capability_risk(
    id: &str,
    capabilities: &[CapabilityCard],
    base_risk: RiskTier,
) -> RiskTier {
    capabilities
        .iter()
        .find(|card| card.id == id)
        .map(|card| card.risk_tier)
        .unwrap_or(base_risk)
}

pub(super) fn objective_risk(objective: &str, base_risk: RiskTier) -> RiskTier {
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
