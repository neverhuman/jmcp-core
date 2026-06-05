use jmcp_domain::{AskKind, AskRoute, ToolCallStatus, ToolObservation};

pub(in crate::toolplane) fn ask_route(kind: AskKind, question: &str) -> AskRoute {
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
            if lower.contains("code")
                || lower.contains("repo")
                || lower.contains("symbol")
                || lower.contains("file")
                || lower.contains("crate")
            {
                ask_route(AskKind::Code, question)
            } else if lower.contains("proof")
                || lower.contains("standard")
                || lower.contains("security")
                || lower.contains("release")
            {
                ask_route(AskKind::Standards, question)
            } else if lower.contains("process")
                || lower.contains("tty")
                || lower.contains("agent")
                || lower.contains("session")
                || lower.contains("stream")
                || lower.contains("kafka")
            {
                AskRoute {
                    primary: "jmcp.agent.sessions".to_owned(),
                    alternates: vec![
                        "jmcp.process.observe".to_owned(),
                        "jmcp.kafka.outbox".to_owned(),
                        "jmcp.memory.query".to_owned(),
                    ],
                    reason: "live agent and stream questions use JMCP's normalized session surface"
                        .to_owned(),
                }
            } else if lower.contains("brain")
                || lower.contains("memory")
                || lower.contains("cognition")
                || lower.contains("zyal")
                || lower.contains("jekko")
            {
                AskRoute {
                    primary: "jmcp.memory.query".to_owned(),
                    alternates: vec![
                        "jmcp.memory.contradiction-check".to_owned(),
                        "jekko.context_pack".to_owned(),
                    ],
                    reason: "memory and cognition questions start with JMCP memory before Jekko/ZYAL escalation"
                        .to_owned(),
                }
            } else {
                AskRoute {
                    primary: "jmcp.memory.query".to_owned(),
                    alternates: vec![
                        "jmcp.process.observe".to_owned(),
                        "jankurai.proof.audit".to_owned(),
                    ],
                    reason:
                        "general questions use local memory first, then live process and proof evidence"
                            .to_owned(),
                }
            }
        }
    }
}

pub(in crate::toolplane) fn ask_answer_from_observations(
    kind: AskKind,
    route: &AskRoute,
    observations: &[ToolObservation],
) -> String {
    if observations.is_empty() {
        return ask_answer(kind, route);
    }
    let completed = observations
        .iter()
        .filter(|observation| observation.status == ToolCallStatus::Completed)
        .count();
    let failed = observations
        .iter()
        .filter(|observation| observation.status == ToolCallStatus::Failed)
        .count();
    let dry_runs = observations
        .iter()
        .filter(|observation| observation.status == ToolCallStatus::DryRunReady)
        .count();
    let routes = observations
        .iter()
        .map(|observation| observation.capability_id.as_str())
        .collect::<Vec<_>>()
        .join(", ");
    format!(
        "Primary route: {}. Evidence gathered from {}. Completed: {completed}; dry-run: {dry_runs}; failed: {failed}. {}",
        route.primary, routes, route.reason
    )
}

pub(in crate::toolplane) fn ask_answer(kind: AskKind, route: &AskRoute) -> String {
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
