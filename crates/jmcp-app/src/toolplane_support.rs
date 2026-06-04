use chrono::Utc;
use jmcp_domain::{
    AskKind, AskRoute, CapabilityAuth, CapabilityCard, CapabilityExample, CapabilityTransport,
    EscalationPacket, EscalationRequirement, Evidence, HealthLevel, RiskTier, SideEffectClass,
};
use serde_json::{json, Value};
use std::path::Path;
use uuid::Uuid;

use crate::runtime_health::{command_available, jailgun_health, jeryu_health};

pub(super) fn builtin_capabilities() -> Vec<CapabilityCard> {
    let jeryu = jeryu_health();
    let jailgun = jailgun_health();
    let jankurai = command_available("jankurai");
    let jekko = command_available("jekko");
    let veox = if Path::new("/home/ubuntu/veox-split").exists() {
        HealthLevel::Watch
    } else {
        HealthLevel::Degraded
    };

    vec![
        card(
            "jmcp.capabilities.refresh",
            "JMCP Capability Refresh",
            "jmcp",
            "jmcp",
            "Publish JMCP's built-in governed capability graph into SQLite.",
            CapabilityTransport::Internal,
            RiskTier::R0,
            SideEffectClass::ReadOnly,
            HealthLevel::Nominal,
        ),
        card(
            "jmcp.ask",
            "JMCP Ask Router",
            "jmcp",
            "jmcp",
            "Route questions to the appropriate governed oracle and persist answer evidence.",
            CapabilityTransport::Internal,
            RiskTier::R0,
            SideEffectClass::ReadOnly,
            HealthLevel::Nominal,
        ),
        card(
            "jmcp.ask.code",
            "JMCP Code Ask Router",
            "jmcp",
            "jeryu",
            "Route code questions to Jeryu codegraph first, with JMCP memory and Jankurai secondary routing.",
            CapabilityTransport::Internal,
            RiskTier::R0,
            SideEffectClass::ReadOnly,
            jeryu.health,
        ),
        card(
            "jmcp.plan.create",
            "JMCP Plan Builder",
            "jmcp",
            "jmcp",
            "Create replayable governed plan DAGs before execution.",
            CapabilityTransport::Internal,
            RiskTier::R1,
            SideEffectClass::Scratch,
            HealthLevel::Nominal,
        ),
        card(
            "jmcp.memory.query",
            "JMCP Memory Query",
            "jmcp",
            "jmcp",
            "Read promoted, proposed, shadow, expired, and quarantined memory records.",
            CapabilityTransport::Internal,
            RiskTier::R0,
            SideEffectClass::ReadOnly,
            HealthLevel::Nominal,
        ),
        card(
            "jmcp.memory.propose",
            "JMCP Memory Proposal",
            "jmcp",
            "jmcp",
            "Create evidence-backed memory proposals; promotion remains JMCP-gated.",
            CapabilityTransport::Internal,
            RiskTier::R2,
            SideEffectClass::Scratch,
            HealthLevel::Nominal,
        ),
        card(
            "jmcp.process.observe",
            "JMCP Process Observer",
            "jmcp",
            "jmcp",
            "Record local process, PTY, and stuck-process observations.",
            CapabilityTransport::Internal,
            RiskTier::R0,
            SideEffectClass::ReadOnly,
            HealthLevel::Nominal,
        ),
        card(
            "jeryu.codegraph.query",
            "Jeryu Codegraph Query",
            "jeryu",
            "jeryu",
            "Answer code and repo graph questions through Jeryu as source of truth.",
            CapabilityTransport::Rest,
            RiskTier::R0,
            SideEffectClass::ReadOnly,
            jeryu.health,
        ),
        card(
            "jeryu.ci.evidence",
            "Jeryu CI Evidence",
            "jeryu",
            "jeryu",
            "Fetch CI run evidence from the local Jeryu forge.",
            CapabilityTransport::Rest,
            RiskTier::R0,
            SideEffectClass::ReadOnly,
            jeryu.health,
        ),
        card(
            "jankurai.proof.audit",
            "Jankurai Proof Audit",
            "jankurai",
            "jankurai",
            "Run or inspect local standards, proof, drift, risk, and repair-plan evidence.",
            CapabilityTransport::Cli,
            RiskTier::R0,
            SideEffectClass::ReadOnly,
            jankurai,
        ),
        card(
            "jankurai.risk.repair-plan",
            "Jankurai Risk Repair Plan",
            "jankurai",
            "jankurai",
            "Produce standards-backed risk and repair-plan observations.",
            CapabilityTransport::Cli,
            RiskTier::R0,
            SideEffectClass::ReadOnly,
            jankurai,
        ),
        card(
            "jekko.reason",
            "Jekko Reasoning",
            "jekko",
            "jekko",
            "Bounded heavy reasoning through Jekko or jnoccio-router.",
            CapabilityTransport::Rest,
            RiskTier::R1,
            SideEffectClass::ReadOnly,
            jekko,
        ),
        card(
            "zyal.run",
            "ZYAL Superworkflow Run",
            "jekko",
            "zyal",
            "Submit and observe ZYAL superworkflow runs through the Jekko adapter.",
            CapabilityTransport::Workflow,
            RiskTier::R4,
            SideEffectClass::ExternalMutation,
            jekko,
        ),
        card(
            "jailgun.run",
            "Jailgun Bounded Run",
            "jailgun",
            "jailgun",
            "Submit bounded Jailgun agent runs through JMCP leases and approval policy.",
            CapabilityTransport::Rest,
            RiskTier::R4,
            SideEffectClass::ExternalMutation,
            jailgun.health,
        ),
        card(
            "veox.submit",
            "VEOX Submit",
            "veox",
            "veox",
            "Submit encrypted warp processing work after explicit approval.",
            CapabilityTransport::Workflow,
            RiskTier::R4,
            SideEffectClass::ExternalMutation,
            veox,
        ),
        card(
            "veox.status",
            "VEOX Status",
            "veox",
            "veox",
            "Read VEOX split-repo and warp processing status.",
            CapabilityTransport::Filesystem,
            RiskTier::R0,
            SideEffectClass::ReadOnly,
            veox,
        ),
        card(
            "veox.results",
            "VEOX Results",
            "veox",
            "veox",
            "Read bounded VEOX proof/result artifacts for import review.",
            CapabilityTransport::Filesystem,
            RiskTier::R0,
            SideEffectClass::ReadOnly,
            veox,
        ),
        card(
            "veox.import",
            "VEOX Import",
            "veox",
            "veox",
            "Import selected VEOX results through JMCP approval and audit.",
            CapabilityTransport::Workflow,
            RiskTier::R4,
            SideEffectClass::RepoMutation,
            veox,
        ),
        card(
            "veox.publication-plan",
            "VEOX Publication Plan",
            "veox",
            "zyal",
            "Turn VEOX results into a ZYAL-backed publication plan without publishing.",
            CapabilityTransport::Workflow,
            RiskTier::R2,
            SideEffectClass::Scratch,
            veox,
        ),
        card(
            "local.pty.observe",
            "Local PTY Observer",
            "jmcp",
            "jmcp",
            "Observe local subprocess/PTY status and stuck-process signals.",
            CapabilityTransport::Pty,
            RiskTier::R0,
            SideEffectClass::ReadOnly,
            HealthLevel::Nominal,
        ),
    ]
}

fn card(
    id: &str,
    name: &str,
    owner: &str,
    provider: &str,
    description: &str,
    transport: CapabilityTransport,
    risk_tier: RiskTier,
    side_effects: SideEffectClass,
    health: HealthLevel,
) -> CapabilityCard {
    CapabilityCard {
        id: id.to_owned(),
        name: name.to_owned(),
        owner: owner.to_owned(),
        provider: provider.to_owned(),
        description: description.to_owned(),
        transport,
        risk_tier,
        schema: json!({
            "type": "object",
            "additionalProperties": true,
        }),
        cost: match risk_tier {
            RiskTier::R0 => "local read budget".to_owned(),
            RiskTier::R1 => "bounded model/read budget".to_owned(),
            RiskTier::R2 => "local scratch budget".to_owned(),
            RiskTier::R3 => "repo mutation budget after lease".to_owned(),
            RiskTier::R4 => "external durable mutation budget after approval".to_owned(),
            RiskTier::R5 => "privileged operation budget after explicit approval".to_owned(),
        },
        latency: "local-first".to_owned(),
        health,
        auth: match transport {
            CapabilityTransport::Internal | CapabilityTransport::Filesystem => CapabilityAuth::None,
            CapabilityTransport::Cli | CapabilityTransport::Pty => CapabilityAuth::LocalConfig,
            CapabilityTransport::Rest
            | CapabilityTransport::Mcp
            | CapabilityTransport::Workflow => {
                if risk_tier.requires_explicit_human_approval() {
                    CapabilityAuth::HumanApproval
                } else {
                    CapabilityAuth::LocalConfig
                }
            }
        },
        side_effects,
        escalation: EscalationRequirement::for_risk(risk_tier),
        examples: vec![CapabilityExample {
            label: "dry run".to_owned(),
            input: json!({ "dryRun": true }),
            expected_evidence: vec![format!("jmcp://capability/{id}")],
        }],
        source: "jmcp-app builtin registry".to_owned(),
        updated_at: Utc::now(),
    }
}

pub(super) fn merge_capability(cards: &mut Vec<CapabilityCard>, card: CapabilityCard) {
    if let Some(existing) = cards.iter_mut().find(|existing| existing.id == card.id) {
        *existing = card;
    } else {
        cards.push(card);
    }
}

pub(super) fn dry_run_output(capability: &CapabilityCard) -> Value {
    json!({
        "accepted": true,
        "dryRun": true,
        "capabilityId": capability.id,
        "riskTier": capability.risk_tier,
        "leaseRequired": capability.escalation.lease_required,
        "approvalRequired": capability.escalation.approval_required,
        "explicitHumanApproval": capability.escalation.explicit_human_approval,
        "sideEffects": capability.side_effects,
    })
}

pub(super) fn invoke_output(capability: &CapabilityCard, input: Value) -> Value {
    match capability.id.as_str() {
        "jmcp.capabilities.refresh" => json!({
            "accepted": true,
            "operation": "capabilities.refresh",
            "note": "Use /capabilities/refresh to persist the latest registry snapshot.",
        }),
        "jmcp.memory.query" => json!({
            "accepted": true,
            "operation": "memory.query",
            "input": input,
        }),
        "veox.status" => json!({
            "accepted": true,
            "root": "/home/ubuntu/veox-split",
            "available": Path::new("/home/ubuntu/veox-split").exists(),
        }),
        _ => json!({
            "accepted": true,
            "operation": capability.id,
            "mode": "brokered-read-only",
        }),
    }
}

pub(super) fn ask_route(kind: AskKind, question: &str) -> AskRoute {
    match kind {
        AskKind::Code => AskRoute {
            primary: "jeryu.codegraph.query".to_owned(),
            alternates: vec![
                "jmcp.memory.query".to_owned(),
                "jankurai.proof.audit".to_owned(),
            ],
            reason: "code questions default to Jeryu code/repo truth".to_owned(),
        },
        AskKind::Standards => AskRoute {
            primary: "jankurai.proof.audit".to_owned(),
            alternates: vec![
                "jmcp.memory.query".to_owned(),
                "jeryu.ci.evidence".to_owned(),
            ],
            reason: "standards and proof questions default to Jankurai".to_owned(),
        },
        AskKind::Plan => AskRoute {
            primary: "jmcp.plan.create".to_owned(),
            alternates: vec!["jankurai.risk.repair-plan".to_owned()],
            reason: "planning requests must produce a governed plan before execution".to_owned(),
        },
        AskKind::Synthesis => AskRoute {
            primary: "jekko.reason".to_owned(),
            alternates: vec!["zyal.run".to_owned(), "jmcp.memory.query".to_owned()],
            reason: "heavy synthesis uses Jekko first and escalates to ZYAL only behind policy"
                .to_owned(),
        },
        AskKind::General => {
            let lower = question.to_lowercase();
            if lower.contains("code") || lower.contains("repo") {
                ask_route(AskKind::Code, question)
            } else if lower.contains("proof") || lower.contains("standard") {
                ask_route(AskKind::Standards, question)
            } else {
                AskRoute {
                    primary: "jmcp.ask".to_owned(),
                    alternates: vec!["jmcp.memory.query".to_owned()],
                    reason: "general questions stay in the JMCP router unless a specialist route is clear"
                        .to_owned(),
                }
            }
        }
    }
}

pub(super) fn ask_answer(kind: AskKind, route: &AskRoute) -> String {
    match kind {
        AskKind::Code => format!(
            "Routed to {} for codegraph-backed evidence; alternate route order is {}.",
            route.primary,
            route.alternates.join(", ")
        ),
        AskKind::Standards => format!(
            "Routed to {} for standards and proof evidence; alternate route order is {}.",
            route.primary,
            route.alternates.join(", ")
        ),
        AskKind::Plan => {
            "Created an evidence-backed planning route; execution remains gated by risk tier."
                .to_owned()
        }
        AskKind::Synthesis => {
            "Routed to bounded Jekko synthesis; ZYAL remains an approval-gated escalation path."
                .to_owned()
        }
        AskKind::General => format!(
            "Routed through {} with persisted broker evidence.",
            route.primary
        ),
    }
}

pub(super) fn escalation_for(risk_tier: RiskTier, title: &str, reason: String) -> EscalationPacket {
    EscalationPacket {
        id: Uuid::new_v4(),
        title: title.to_owned(),
        reason,
        risk_tier,
        requested_approval: risk_tier.requires_approval_gate() || risk_tier.requires_lease(),
        rollback_plan: if risk_tier >= RiskTier::R4 {
            Some(
                "Do not run the external mutation; keep the request as an audit-only packet."
                    .to_owned(),
            )
        } else {
            None
        },
        evidence: vec![evidence("policy.gate", "jmcp://policy/escalation-model")],
        created_at: Utc::now(),
    }
}

pub(super) fn evidence(kind: &str, uri: &str) -> Evidence {
    Evidence {
        kind: kind.to_owned(),
        uri: uri.to_owned(),
        captured_at: Utc::now(),
    }
}
