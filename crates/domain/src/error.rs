pub const DOMAIN_INVARIANT_FIXES: &[&str] = &[
    "repair the pure domain invariant",
    "add deterministic unit or property coverage",
    "route runtime, transport, or persistence behavior back to its owning boundary",
];

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DomainError {
    pub purpose: &'static str,
    pub reason: String,
    pub diagnostic_class: &'static str,
    pub common_fixes: &'static [&'static str],
    pub docs_url: &'static str,
    pub repair_hint: &'static str,
}

impl DomainError {
    pub fn invariant(
        aggregate: impl Into<String>,
        invariant: impl Into<String>,
        correlation_id: Option<&str>,
    ) -> Self {
        let aggregate = aggregate.into();
        let invariant = invariant.into();
        let reason = match correlation_id {
            Some(correlation_id) => format!(
                "domain invariant failed for {aggregate}: {invariant}; correlation_id={correlation_id}"
            ),
            None => format!("domain invariant failed for {aggregate}: {invariant}"),
        };
        Self {
            purpose: "describe pure domain-rule violations before I/O, transport, or persistence",
            reason,
            diagnostic_class: "domain.boundary.invariant",
            common_fixes: DOMAIN_INVARIANT_FIXES,
            docs_url: "docs/audit-rubric.md#boundary-and-data-review",
            repair_hint: "keep durable truth and side effects out of crates/domain; rerun the mapped fast or unit lane",
        }
    }
}

impl std::fmt::Display for DomainError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "domain error: purpose={}; reason={}; diagnostic_class={}; docs_url={}; repair_hint={}; common_fixes=[{}]",
            self.purpose,
            self.reason,
            self.diagnostic_class,
            self.docs_url,
            self.repair_hint,
            self.common_fixes.join(", ")
        )
    }
}

impl std::error::Error for DomainError {}

#[cfg(test)]
mod tests {
    use super::{DomainError, DOMAIN_INVARIANT_FIXES};

    #[test]
    fn invariant_error_carries_agent_repair_context() {
        let err = DomainError::invariant(
            "work_order",
            "submitted work cannot complete without approval",
            Some("corr-123"),
        );

        assert_eq!(
            err.purpose,
            "describe pure domain-rule violations before I/O, transport, or persistence"
        );
        assert!(err.reason.contains("work_order"));
        assert!(err.reason.contains("corr-123"));
        assert_eq!(err.diagnostic_class, "domain.boundary.invariant");
        assert_eq!(err.common_fixes, DOMAIN_INVARIANT_FIXES);
        assert_eq!(
            err.docs_url,
            "docs/audit-rubric.md#boundary-and-data-review"
        );
        assert!(err.repair_hint.contains("crates/domain"));

        let rendered = err.to_string();
        assert!(rendered.contains("diagnostic_class="));
        assert!(rendered.contains("common_fixes="));
        assert!(rendered.contains("docs_url="));
        assert!(rendered.contains("repair_hint="));
    }
}
