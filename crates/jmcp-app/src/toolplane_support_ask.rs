use jmcp_domain::{AskKind, AskRoute};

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
