//! Adversarial / edge-case coverage for the `jcp-core` signing envelope that
//! complements the existing `tests.rs`, `envelope_roundtrip.rs`, and
//! `red_team.rs` suites.
//!
//! Everything here is deterministic and offline: signers are built from fixed
//! 32-byte seeds via `LocalSigner::from_seed`, so no disk key file or OS RNG is
//! touched. Each test pins one specific authenticity / structural invariant.

use jcp_core::{
    payload_hash, CoreError, Envelope, LocalSigner, Signature, Subject, JCP_VERSION, SIGNATURE_ALG,
};
use serde_json::json;
use std::str::FromStr;

const SEED_A: [u8; 32] = [0x11u8; 32];
const SEED_B: [u8; 32] = [0x22u8; 32];

fn signer_a() -> LocalSigner {
    LocalSigner::from_seed("test:a", &SEED_A)
}

fn signed(signer: &LocalSigner) -> Envelope {
    signer.sign(Envelope::new(
        Subject::from_str("tenant/service/entity").expect("subject parses"),
        "work.submit",
        json!({ "command": "echo hi", "n": 1 }),
    ))
}

// ---------------------------------------------------------------------------
// Subject parsing / round-trip edges
// ---------------------------------------------------------------------------

#[test]
fn subject_rejects_malformed_segment_shapes() {
    // Too few segments, too many segments, and empty segments must all reject.
    let bad = [
        "",
        "only-one",
        "two/parts",
        "a/b/c/d",
        "/b/c",
        "a//c",
        "a/b/",
        "//",
        "a/b/c/",
    ];
    for input in bad {
        assert_eq!(
            Subject::from_str(input),
            Err(CoreError::InvalidSubject),
            "subject {input:?} must be rejected",
        );
    }
}

#[test]
fn subject_round_trips_through_wire_form() {
    // Whitespace-bearing and unicode segments are accepted as long as they are
    // non-empty and slash-free, and `as_wire` -> `from_str` must be lossless.
    for input in ["tenant/service/entity", "a b/c d/e f", "té/nö/üé", "1/2/3"] {
        let subject = Subject::from_str(input).expect("non-empty slash-free segments parse");
        assert_eq!(subject.as_wire(), input);
        let reparsed = Subject::from_str(&subject.as_wire()).expect("wire form re-parses");
        assert_eq!(reparsed, subject);
    }
}

// ---------------------------------------------------------------------------
// Structural validation edges
// ---------------------------------------------------------------------------

#[test]
fn validate_accepts_freshly_constructed_envelope() {
    let env = Envelope::new(
        Subject::from_str("t/s/e").unwrap(),
        "x",
        json!({ "deep": { "list": [1, 2, 3], "flag": true } }),
    );
    env.validate()
        .expect("a freshly built envelope is structurally valid");
    // The constructor must seed a hash that matches the payload it stored.
    assert_eq!(env.payload_hash, payload_hash(&env.payload));
}

#[test]
fn validate_rejects_subject_that_was_mutated_to_garbage() {
    let mut env = signed(&signer_a());
    env.subject = "broken-subject".to_owned();
    assert_eq!(env.validate(), Err(CoreError::InvalidSubject));
}

#[test]
fn validate_rejects_any_unsupported_version_string() {
    for version in ["0.9.0", "1.0.1", "2.0.0", "", "1.0.0-rc1"] {
        if version == JCP_VERSION {
            continue;
        }
        let mut env = signed(&signer_a());
        env.jcp_version = version.to_owned();
        assert_eq!(
            env.validate(),
            Err(CoreError::UnsupportedVersion(version.to_owned())),
            "version {version:?} must be rejected",
        );
    }
}

// ---------------------------------------------------------------------------
// Signature verification edges (publicly-verifiable path)
// ---------------------------------------------------------------------------

#[test]
fn verify_signature_rejects_absent_public_key() {
    // The `public_key` field defaults to an empty string. Without key material
    // there is nothing to verify against, so decoding the (empty) key must fail
    // rather than silently passing.
    let mut env = signed(&signer_a());
    if let Some(sig) = env.signature.as_mut() {
        sig.public_key = String::new();
    }
    assert_eq!(env.verify_signature(), Err(CoreError::InvalidSignature));
}

#[test]
fn verify_signature_rejects_non_hex_public_key() {
    let mut env = signed(&signer_a());
    if let Some(sig) = env.signature.as_mut() {
        sig.public_key = "not-hex-zz".to_owned();
    }
    assert_eq!(env.verify_signature(), Err(CoreError::InvalidSignature));
}

#[test]
fn verify_signature_rejects_truncated_signature_value() {
    // A 32-byte (rather than 64-byte) signature value cannot decode to an
    // ed25519 signature and must be rejected as an encoding error.
    let mut env = signed(&signer_a());
    if let Some(sig) = env.signature.as_mut() {
        sig.value = hex::encode([0u8; 32]);
    }
    assert_eq!(env.verify_signature(), Err(CoreError::InvalidSignature));
}

#[test]
fn verify_signature_rejects_unsupported_algorithm() {
    let mut env = signed(&signer_a());
    if let Some(sig) = env.signature.as_mut() {
        sig.alg = "rsa-pss".to_owned();
    }
    assert_eq!(
        env.verify_signature(),
        Err(CoreError::UnsupportedSignatureAlg("rsa-pss".to_owned())),
    );
}

#[test]
fn verify_signature_rejects_subject_substitution() {
    // The subject is part of the signing input, so swapping it after signing
    // must break verification even though the structure stays valid.
    let mut env = signed(&signer_a());
    env.subject = "other/service/entity".to_owned();
    assert_eq!(env.verify_signature(), Err(CoreError::SignatureMismatch));
}

#[test]
fn verify_signature_rejects_kind_substitution() {
    let mut env = signed(&signer_a());
    env.kind = "work.cancel".to_owned();
    assert_eq!(env.verify_signature(), Err(CoreError::SignatureMismatch));
}

#[test]
fn verify_signature_rejects_a_hand_built_wrong_key_signature() {
    // Forge a structurally-valid Signature whose embedded public key is a real
    // key but NOT the one that produced `value`. Both decode cleanly, so this
    // exercises the cryptographic check itself (not the encoders).
    let a = signer_a();
    let b = LocalSigner::from_seed("test:b", &SEED_B);
    let mut env = signed(&a);
    let real = env
        .signature
        .clone()
        .expect("signed envelope has a signature");
    env.signature = Some(Signature {
        alg: real.alg,
        key_id: real.key_id,
        value: real.value,
        public_key: hex::encode(b.verifying_key().as_bytes()),
    });
    assert_eq!(env.verify_signature(), Err(CoreError::SignatureMismatch));
}

// ---------------------------------------------------------------------------
// Local (symmetric) verification edges
// ---------------------------------------------------------------------------

#[test]
fn verify_local_signature_reports_missing_signature() {
    let signer = signer_a();
    let env = Envelope::new(Subject::from_str("t/s/e").unwrap(), "x", json!({}));
    assert_eq!(
        env.verify_local_signature(&signer),
        Err(CoreError::MissingSignature),
    );
}

#[test]
fn verify_local_signature_rejects_a_different_signer() {
    let a = signer_a();
    let b = LocalSigner::from_seed("test:b", &SEED_B);
    let env = signed(&a);
    // The same bytes verify under the producing signer but not a foreign one.
    env.verify_local_signature(&a)
        .expect("authentic under its own signer");
    assert_eq!(
        env.verify_local_signature(&b),
        Err(CoreError::SignatureMismatch),
    );
}

// ---------------------------------------------------------------------------
// payload_hash + key/identity stability (idempotency)
// ---------------------------------------------------------------------------

#[test]
fn payload_hash_is_prefixed_and_stable_across_repeated_calls() {
    let payload = json!({ "a": 1, "b": [2, 3], "c": { "d": "x" } });
    let first = payload_hash(&payload);
    let second = payload_hash(&payload);
    assert_eq!(first, second, "hashing the same value twice is stable");
    assert!(
        first.starts_with("sha256:"),
        "hash carries its algorithm prefix: {first}",
    );
    assert_eq!(first.len(), "sha256:".len() + 64, "sha256 hex is 64 chars");
}

#[test]
fn payload_hash_diverges_for_distinct_payloads() {
    assert_ne!(
        payload_hash(&json!({ "a": 1 })),
        payload_hash(&json!({ "a": 2 })),
    );
    // Numeric vs string values for the same key must hash differently.
    assert_ne!(
        payload_hash(&json!({ "a": 1 })),
        payload_hash(&json!({ "a": "1" })),
    );
}

#[test]
fn from_seed_produces_a_stable_key_id_and_verifying_key() {
    // Same seed -> same identity, every time. This is the idempotency-key style
    // stability the protocol relies on for deterministic local signers.
    let one = LocalSigner::from_seed("fixed", &SEED_A);
    let two = LocalSigner::from_seed("fixed", &SEED_A);
    assert_eq!(one.key_id(), two.key_id());
    assert_eq!(
        one.verifying_key().as_bytes(),
        two.verifying_key().as_bytes(),
    );
    // A different seed yields a different verifying key.
    let other = LocalSigner::from_seed("fixed", &SEED_B);
    assert_ne!(
        one.verifying_key().as_bytes(),
        other.verifying_key().as_bytes(),
    );
}

#[test]
fn signed_envelope_advertises_the_expected_algorithm_and_embeds_its_key() {
    let signer = signer_a();
    let env = signed(&signer);
    let sig = env
        .signature
        .as_ref()
        .expect("signed envelope has a signature");
    assert_eq!(sig.alg, SIGNATURE_ALG);
    assert_eq!(
        sig.public_key,
        hex::encode(signer.verifying_key().as_bytes()),
        "the embedded public key is the signer's own verifying key",
    );
    // And that embedded key is exactly what makes verification self-contained.
    env.verify_signature()
        .expect("self-contained verification succeeds");
}
