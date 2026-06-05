#![forbid(unsafe_code)]

mod error;

pub use error::DomainError;

pub type DomainResult<T> = Result<T, DomainError>;

pub fn require_non_empty_identifier(
    aggregate: &str,
    identifier: &str,
    correlation_id: Option<&str>,
) -> DomainResult<()> {
    if identifier.trim().is_empty() {
        return Err(DomainError::invariant(
            aggregate,
            "identifier must not be empty",
            correlation_id,
        ));
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::require_non_empty_identifier;

    #[test]
    fn identifier_validation_uses_domain_error_pattern() {
        let err = require_non_empty_identifier("work_order", "   ", Some("corr-123"))
            .expect_err("blank identifiers should fail a pure domain invariant");

        assert_eq!(err.diagnostic_class, "domain.boundary.invariant");
        assert!(err.reason.contains("work_order"));
        assert!(err.reason.contains("identifier must not be empty"));
        assert!(err.reason.contains("corr-123"));
    }

    #[test]
    fn identifier_validation_accepts_non_empty_values() {
        require_non_empty_identifier("work_order", "wo_123", None)
            .expect("non-empty identifiers are valid");
    }
}
