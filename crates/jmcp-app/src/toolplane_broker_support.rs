use jmcp_domain::MemoryQuery;
use serde_json::{json, Value};

use super::BrokerExecution;
use crate::toolplane::support::evidence;

pub(super) fn memory_query_from_input(input: &Value) -> Result<MemoryQuery, String> {
    let mut query = match serde_json::from_value::<MemoryQuery>(input.clone()) {
        Ok(query) => query,
        Err(_) => MemoryQuery::default(),
    };
    if query.query.trim().is_empty() {
        query.query = match first_string(
            input,
            &["query", "question", "objective", "subject", "title"],
        ) {
            Some(query) => query,
            None => String::new(),
        };
    }
    if query.scope.is_none() {
        query.scope = first_string(input, &["scope"]);
    }
    if query.limit.is_none() {
        query.limit = input
            .get("limit")
            .and_then(|value| value.as_u64())
            .and_then(|value| usize::try_from(value).ok());
    }
    query.query = query.query.trim().to_owned();
    if query.query.is_empty() {
        return Err(
            "memory query requires query, question, objective, subject, or title".to_owned(),
        );
    }
    Ok(query)
}

pub(super) fn invalid_input(operation: &str, message: String) -> BrokerExecution {
    BrokerExecution::failed(
        "invalid_input",
        json!({
            "accepted": false,
            "operation": operation,
            "reason": message,
        }),
        vec![evidence("broker.invalid_input", "jmcp://broker/input")],
    )
}

pub(super) fn provider_error(operation: &str, err: impl std::fmt::Display) -> BrokerExecution {
    BrokerExecution::failed(
        "provider_error",
        json!({
            "accepted": false,
            "operation": operation,
            "reason": err.to_string(),
        }),
        vec![evidence("broker.provider_error", "jmcp://broker/provider")],
    )
}

fn first_string(input: &Value, keys: &[&str]) -> Option<String> {
    keys.iter().find_map(|key| {
        input
            .get(*key)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(ToOwned::to_owned)
    })
}
