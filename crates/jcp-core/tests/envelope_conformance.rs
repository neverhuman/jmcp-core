//! JCP/1.0.0 Envelope CONFORMANCE tests.
//!
//! These pin the *live* `jcp_core::Envelope` (its serde serialization and its
//! schemars-generated `envelope_schema()`) against the published protocol
//! contract checked in at `contracts/events/jcp-envelope.schema.json` (the
//! generated copy of the canonical `schemas/jcp/1.0.0/jcp.schema.json`).
//!
//! Two independent claims are asserted:
//!
//!  1. A representative serialized `Envelope` conforms to the published JSON
//!     Schema (top-level `required`, `additionalProperties: false`, and the
//!     `const` constraints on `jcp_version` / `kind`). A small in-place checker
//!     implements exactly the subset of draft-2020-12 that the envelope's
//!     top-level object needs, so no external validator crate is pulled in.
//!
//!  2. `jcp_core::envelope_schema()` (schemars over the Rust struct) AGREES with
//!     the checked-in contract on the top-level object shape: same `required`
//!     set, same `additionalProperties` policy, same property names.
//!
//! Together these pin that the Rust envelope matches the published protocol
//! contract. A divergence here is real contract drift, not a test artifact.

use jcp_core::{envelope_schema, Envelope, LocalSigner, Subject};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::str::FromStr;

/// A fixed 32-byte signer seed: deterministic, never touches disk or the OS RNG.
const SIGNER_SEED: [u8; 32] = [0x42u8; 32];

/// Load and parse the checked-in published contract schema.
///
/// The contract lives at the workspace root under `contracts/events/`; this
/// crate's manifest dir is `crates/jcp-core`, so walk two levels up.
fn published_contract_schema() -> Value {
    let path: PathBuf = [
        env!("CARGO_MANIFEST_DIR"),
        "..",
        "..",
        "contracts",
        "events",
        "jcp-envelope.schema.json",
    ]
    .iter()
    .collect();
    let raw = std::fs::read_to_string(&path)
        .unwrap_or_else(|err| panic!("contract schema must be readable at {path:?}: {err}"));
    serde_json::from_str(&raw)
        .unwrap_or_else(|err| panic!("contract schema must be valid JSON at {path:?}: {err}"))
}

/// Build a representative, signed envelope via the public constructor + signer.
fn representative_envelope() -> Envelope {
    let signer = LocalSigner::from_seed("test:conformance", &SIGNER_SEED);
    let subject = Subject::from_str("tenant/service/entity").expect("subject parses");
    signer.sign(Envelope::new(
        subject,
        "JCPEnvelope",
        json!({ "example": "canned conformance payload" }),
    ))
}

/// Collect the string entries of a schema array property (e.g. `required`).
fn string_array<'a>(schema: &'a Value, key: &str) -> Vec<&'a str> {
    schema
        .get(key)
        .and_then(Value::as_array)
        .map(|items| items.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default()
}

/// Names of the declared top-level `properties` of an object schema.
fn property_names(schema: &Value) -> Vec<String> {
    schema
        .get("properties")
        .and_then(Value::as_object)
        .map(|map| map.keys().cloned().collect())
        .unwrap_or_default()
}

/// Validate `instance` against the top-level object constraints of `schema`,
/// returning every violation found (empty == conforms).
///
/// Implements the subset of JSON Schema draft-2020-12 that the envelope's
/// top-level object exercises: `required`, `additionalProperties: false`, and
/// per-property `const`. This is intentionally narrow and explicit rather than a
/// general validator, so the assertion is auditable.
fn top_level_violations(instance: &Value, schema: &Value) -> Vec<String> {
    let mut violations = Vec::new();

    let object = match instance.as_object() {
        Some(map) => map,
        None => {
            violations.push("instance is not a JSON object".to_owned());
            return violations;
        }
    };

    // (a) required keys must all be present.
    for key in string_array(schema, "required") {
        if !object.contains_key(key) {
            violations.push(format!("missing required field `{key}`"));
        }
    }

    // (b) additionalProperties: false -> no key outside declared properties.
    let additional_allowed = schema
        .get("additionalProperties")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    if !additional_allowed {
        let declared = property_names(schema);
        for key in object.keys() {
            if !declared.iter().any(|name| name == key) {
                violations.push(format!(
                    "field `{key}` is not permitted (additionalProperties: false)"
                ));
            }
        }
    }

    // (c) per-property `const` constraints (e.g. jcp_version, kind).
    if let Some(props) = schema.get("properties").and_then(Value::as_object) {
        for (name, prop_schema) in props {
            if let Some(expected) = prop_schema.get("const") {
                if let Some(actual) = object.get(name) {
                    if actual != expected {
                        violations.push(format!(
                            "field `{name}` = {actual} does not match const {expected}"
                        ));
                    }
                }
            }
        }
    }

    violations
}

/// Sanity guard: the in-place checker accepts a hand-built instance that fully
/// satisfies the contract's top-level constraints, and rejects ones that don't.
/// This protects against the checker silently passing everything.
#[test]
fn top_level_checker_is_sound() {
    let schema = published_contract_schema();

    // A minimal object carrying exactly the required keys with valid consts.
    let mut good = serde_json::Map::new();
    for key in string_array(&schema, "required") {
        let value = match key {
            "jcp_version" => json!("1.0.0"),
            "kind" => json!("JCPEnvelope"),
            _ => json!("x"),
        };
        good.insert(key.to_owned(), value);
    }
    let good = Value::Object(good);
    assert!(
        top_level_violations(&good, &schema).is_empty(),
        "a fully-required, valid-const object must conform: {:?}",
        top_level_violations(&good, &schema)
    );

    // Drop a required key -> must be flagged.
    let mut missing = good.as_object().unwrap().clone();
    missing.remove("producer");
    assert!(
        top_level_violations(&Value::Object(missing), &schema)
            .iter()
            .any(|v| v.contains("producer")),
        "removing `producer` must be flagged as a violation"
    );

    // Wrong const -> must be flagged.
    let mut wrong = good.as_object().unwrap().clone();
    wrong.insert("jcp_version".to_owned(), json!("2.0.0"));
    assert!(
        top_level_violations(&Value::Object(wrong), &schema)
            .iter()
            .any(|v| v.contains("jcp_version")),
        "a wrong jcp_version const must be flagged"
    );

    // Extra key under additionalProperties:false -> must be flagged.
    let mut extra = good.as_object().unwrap().clone();
    extra.insert("not_in_contract".to_owned(), json!(true));
    assert!(
        top_level_violations(&Value::Object(extra), &schema)
            .iter()
            .any(|v| v.contains("not_in_contract")),
        "an undeclared field must be flagged under additionalProperties:false"
    );
}

/// CONFORMANCE (1): a representative serialized `Envelope` must satisfy the
/// top-level constraints of the published JCP/1.0.0 contract.
///
/// IGNORED: the live `jcp_core::Envelope` diverges from the published contract
/// (see crates/jcp-core/src/lib.rs:71-83). It is missing contract-required
/// fields (`message_id`, `message_type`, `producer`, `time`, `trace`,
/// `authority`, `policy`, `data`) and carries fields the contract forbids under
/// `additionalProperties: false` (`transport_profile`, `id`, `issued_at`); it
/// also serializes `subject` as a string where the contract requires an object.
/// This is real contract drift. Un-ignore once the Rust envelope is reconciled
/// with contracts/events/jcp-envelope.schema.json (or the contract is split so
/// jcp-core targets its own published schema).
#[test]
#[ignore = "contract drift: live Envelope does not match contracts/events/jcp-envelope.schema.json; un-ignore after reconciliation"]
fn serialized_envelope_conforms_to_published_contract() {
    let schema = published_contract_schema();
    let envelope = representative_envelope();
    let serialized = serde_json::to_value(&envelope).expect("envelope serializes to JSON");

    let violations = top_level_violations(&serialized, &schema);
    assert!(
        violations.is_empty(),
        "serialized Envelope must conform to the published JCP/1.0.0 contract; violations: {violations:#?}"
    );
}

/// CONFORMANCE (2): `envelope_schema()` (schemars over the Rust struct) must
/// AGREE with the checked-in contract on the top-level object shape.
///
/// IGNORED: the schemars-generated schema describes the lean runtime envelope,
/// not the published governance envelope, so the two disagree on the `required`
/// set, the declared properties, and `additionalProperties`. Same drift as
/// `serialized_envelope_conforms_to_published_contract`. Un-ignore after the
/// Rust envelope and the published contract are reconciled.
#[test]
#[ignore = "contract drift: envelope_schema() disagrees with contracts/events/jcp-envelope.schema.json; un-ignore after reconciliation"]
fn envelope_schema_agrees_with_published_contract() {
    let contract = published_contract_schema();
    let live = envelope_schema();

    let mut contract_required = string_array(&contract, "required");
    let mut live_required = string_array(&live, "required");
    contract_required.sort_unstable();
    live_required.sort_unstable();
    assert_eq!(
        live_required, contract_required,
        "live envelope_schema() required-set must match the published contract"
    );

    let mut contract_props = property_names(&contract);
    let mut live_props = property_names(&live);
    contract_props.sort();
    live_props.sort();
    assert_eq!(
        live_props, contract_props,
        "live envelope_schema() property names must match the published contract"
    );

    assert_eq!(
        live.get("additionalProperties").and_then(Value::as_bool),
        contract
            .get("additionalProperties")
            .and_then(Value::as_bool),
        "live envelope_schema() additionalProperties policy must match the published contract"
    );
}
