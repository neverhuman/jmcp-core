use jmcp_domain::Evidence;
use serde_json::Value;

const REDACTED: &str = "[REDACTED]";

pub(super) fn redact_value(value: Value) -> (Value, bool) {
    match value {
        Value::Array(values) => {
            let mut redacted = false;
            let values = values
                .into_iter()
                .map(|value| {
                    let (value, changed) = redact_value(value);
                    redacted |= changed;
                    value
                })
                .collect();
            (Value::Array(values), redacted)
        }
        Value::Object(map) => {
            let mut redacted = false;
            let mut out = serde_json::Map::new();
            for (key, value) in map {
                if is_secret_key(&key) {
                    out.insert(key, Value::String(REDACTED.to_owned()));
                    redacted = true;
                } else {
                    let (value, changed) = redact_value(value);
                    redacted |= changed;
                    out.insert(key, value);
                }
            }
            (Value::Object(out), redacted)
        }
        Value::String(value) if contains_secret_text(&value) => {
            (Value::String(REDACTED.to_owned()), true)
        }
        other => (other, false),
    }
}

pub(super) fn redact_evidence(evidence: Vec<Evidence>) -> (Vec<Evidence>, bool) {
    let mut redacted = false;
    let evidence = evidence
        .into_iter()
        .map(|mut item| {
            if contains_secret_text(&item.uri) {
                item.uri = "redacted://secret".to_owned();
                redacted = true;
            }
            item
        })
        .collect();
    (evidence, redacted)
}

fn is_secret_key(key: &str) -> bool {
    let key = key.to_ascii_lowercase();
    key.contains("authorization")
        || key == "auth"
        || key.ends_with("_auth")
        || key.contains("token")
        || key.contains("secret")
        || key.contains("cookie")
        || key.contains("api_key")
        || key.contains("apikey")
        || key.contains("password")
        || key.contains("passwd")
}

fn contains_secret_text(value: &str) -> bool {
    let value = value.to_ascii_lowercase();
    [
        "bearer ",
        "authorization:",
        "authorization=",
        "x-api-key",
        "api_key=",
        "apikey=",
        "token=",
        "secret=",
        "password=",
        "passwd=",
        "cookie:",
        "cookie=",
        "set-cookie:",
    ]
    .iter()
    .any(|marker| value.contains(marker))
}
