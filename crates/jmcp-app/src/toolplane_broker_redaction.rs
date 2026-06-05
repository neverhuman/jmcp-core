use serde_json::Value;

/// Marker substituted for any credential value scrubbed out of runtime output.
const REDACTED_MARKER: &str = "<redacted>";
/// `Authorization: Bearer ...` prefix used to detect reflected bearer tokens.
const BEARER_PREFIX: &str = "Bearer ";
/// Environment variable holding the jeryu-mcp bearer token (mirrors the value the
/// broker resolves so a reflected token can be matched exactly, not just by shape).
const JERYU_MCP_BEARER_ENV: &str = "JMCP_JERYU_MCP_TOKEN";

pub(in crate::toolplane) fn scrub_runtime_output_for_broker(value: &mut Value) {
    scrub_runtime_output(value, resolved_bearer().as_deref());
}

/// Resolve the bearer token the broker would attach, if one is configured.
///
/// Returns `None` when the variable is unset or empty; callers then rely on
/// prefix-based scrubbing only.
fn resolved_bearer() -> Option<String> {
    match std::env::var(JERYU_MCP_BEARER_ENV) {
        Ok(value) if !value.is_empty() => Some(value),
        _ => None,
    }
}

/// Recursively scrub credential material from runtime output before it is wrapped
/// into a persisted observation.
///
/// Every string that equals the resolved bearer token, or that carries a
/// `Bearer ` prefix over a plausibly-credential suffix, is replaced with
/// `<redacted>`. Ordinary prose beginning with "Bearer " is preserved. Object
/// keys are left intact; only values are inspected.
fn scrub_runtime_output(value: &mut Value, bearer: Option<&str>) {
    match value {
        Value::String(text) => {
            if is_secret_value(text, bearer) {
                *text = REDACTED_MARKER.to_owned();
            }
        }
        Value::Array(items) => {
            for item in items {
                scrub_runtime_output(item, bearer);
            }
        }
        Value::Object(map) => {
            for entry in map.values_mut() {
                scrub_runtime_output(entry, bearer);
            }
        }
        _ => {}
    }
}

/// Minimum length for a `Bearer ` suffix to be treated as a plausible credential
/// rather than ordinary prose. Short, spaced, or punctuated suffixes (e.g.
/// "Bearer of the message") fall below this bar and are preserved.
const MIN_TOKEN_LEN: usize = 16;

/// Whether `text` should be redacted: it either equals the resolved bearer token,
/// or is shaped like an `Authorization: Bearer <token>` value whose suffix is
/// plausibly a credential.
///
/// A bare `Bearer ` prefix is no longer sufficient: an ordinary English sentence
/// that happens to begin with "Bearer " (e.g. "Bearer of the message") must not
/// be corrupted. The suffix is redacted only when it equals the resolved token or
/// is token-shaped - no whitespace, at least [`MIN_TOKEN_LEN`] characters, and
/// drawn from a credential charset (alphanumerics plus `-`, `_`, `.`, `+`, `/`,
/// `=`).
fn is_secret_value(text: &str, bearer: Option<&str>) -> bool {
    if let Some(bearer) = bearer {
        if text == bearer {
            return true;
        }
    }
    match text.strip_prefix(BEARER_PREFIX) {
        Some(suffix) => is_credential_suffix(suffix, bearer),
        None => false,
    }
}

/// Whether the suffix following a `Bearer ` prefix looks like a credential: it
/// matches the resolved bearer/token, or is token-shaped (no whitespace, long
/// enough, credential charset only).
fn is_credential_suffix(suffix: &str, bearer: Option<&str>) -> bool {
    if let Some(bearer) = bearer {
        // The full reflected header (`Bearer <token>`) or the bare token alone.
        if suffix == bearer || format!("{BEARER_PREFIX}{suffix}") == bearer {
            return true;
        }
    }
    is_token_shaped(suffix)
}

/// Whether `candidate` is plausibly a raw credential token: no whitespace, at
/// least [`MIN_TOKEN_LEN`] characters, and composed solely of credential-charset
/// bytes.
fn is_token_shaped(candidate: &str) -> bool {
    candidate.len() >= MIN_TOKEN_LEN
        && candidate
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.' | '+' | '/' | '='))
}

#[cfg(test)]
mod is_secret_value_tests {
    use super::*;
    use serde_json::json;

    /// A token-shaped sentinel: no whitespace, comfortably over the length bar,
    /// drawn from the credential charset.
    const TOKEN: &str = "SENTINEL-REDACT-xyz789abcdef";

    #[test]
    fn exact_resolved_bearer_is_secret() {
        assert!(is_secret_value(TOKEN, Some(TOKEN)));
    }

    #[test]
    fn reflected_bearer_header_is_secret() {
        let header = format!("{BEARER_PREFIX}{TOKEN}");
        // Matches whether or not the env token is resolved, because the suffix is
        // token-shaped on its own.
        assert!(is_secret_value(&header, Some(TOKEN)));
        assert!(is_secret_value(&header, None));
    }

    #[test]
    fn token_shaped_suffix_is_secret_without_env() {
        assert!(is_secret_value("Bearer abcdef0123456789", None));
    }

    #[test]
    fn legit_bearer_prose_is_preserved() {
        // The whole point of the tightening: ordinary English beginning with
        // "Bearer " must survive untouched.
        assert!(!is_secret_value("Bearer of the message", None));
        assert!(!is_secret_value(
            "Bearer token format: <scheme> <token>",
            None
        ));
        assert!(!is_secret_value("Bearer of the message", Some(TOKEN)));
    }

    #[test]
    fn short_bearer_suffix_is_preserved() {
        // Below the length bar and so treated as prose, not a credential.
        assert!(!is_secret_value("Bearer short", None));
    }

    #[test]
    fn bare_token_without_match_is_preserved() {
        // A token-shaped string with no `Bearer ` prefix and no env match is left
        // alone; only key/text heuristics elsewhere may touch it.
        assert!(!is_secret_value(TOKEN, None));
    }

    #[test]
    fn scrub_preserves_legit_bearer_prose() {
        let mut value = json!({
            "note": "Bearer of the message",
            "header": format!("{BEARER_PREFIX}{TOKEN}"),
        });
        scrub_runtime_output(&mut value, None);
        assert_eq!(value["note"], "Bearer of the message");
        assert_eq!(value["header"], REDACTED_MARKER);
    }
}
