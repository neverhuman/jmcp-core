//! Adversarial / edge-case coverage for the `jmcp-now` ranking API that
//! complements `ranking_mock.rs`.
//!
//! Everything runs against the real `rank_inputs` / `rank_reason` API at a fixed
//! `now`, so the tests are deterministic and offline. They pin the ranking
//! contract the deck depends on: an empty queue ranks to an empty set, ordering
//! is stable regardless of input order, ties break deterministically by id, and
//! every weighted factor moves the final ranked score in the expected direction.

use chrono::{DateTime, Duration, TimeZone, Utc};
use jmcp_now::{rank_inputs, rank_reason, RankInput, RankedInput};

fn now() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2025, 1, 1, 12, 0, 0)
        .single()
        .expect("valid fixed time")
}

/// A neutral input: every scalar factor is zero, no expiry pressure, and an
/// `updated_at` older than the freshness window so freshness is also zero. Its
/// score is exactly 0.0, which makes "raising one factor must raise the score"
/// assertions unambiguous.
fn neutral(id: &str) -> RankInput {
    RankInput {
        id: id.to_owned(),
        subject: format!("subject {id}"),
        risk: 0.0,
        blockedness: 0.0,
        approval_expires_at: None,
        lease_expires_at: None,
        adapter_degraded_weight: 0.0,
        evidence_gap_weight: 0.0,
        user_query_relevance: 0.0,
        updated_at: now() - Duration::minutes(120),
        downstream_blast_radius: 0.0,
    }
}

fn score_of(input: &RankInput) -> f32 {
    rank_reason(input, now()).score
}

// ---------------------------------------------------------------------------
// Empty queue.
// ---------------------------------------------------------------------------

#[test]
fn empty_input_yields_empty_ranked_set() {
    let ranked = rank_inputs(Vec::new(), now());
    assert!(ranked.is_empty(), "an empty queue ranks to an empty set");
}

// ---------------------------------------------------------------------------
// Every weighted factor moves the final ranked score upward.
// ---------------------------------------------------------------------------

#[test]
fn each_weighted_factor_raises_the_ranked_score() {
    let baseline = score_of(&neutral("base"));
    assert_eq!(baseline, 0.0, "the neutral input scores exactly zero");

    // Scalar factors: raising any one of them must raise the score.
    let scalar_setters: [(&str, fn(&mut RankInput)); 6] = [
        ("risk", |i| i.risk = 1.0),
        ("blockedness", |i| i.blockedness = 1.0),
        ("adapter_degraded_weight", |i| {
            i.adapter_degraded_weight = 1.0
        }),
        ("evidence_gap_weight", |i| i.evidence_gap_weight = 1.0),
        ("user_query_relevance", |i| i.user_query_relevance = 1.0),
        ("downstream_blast_radius", |i| {
            i.downstream_blast_radius = 1.0
        }),
    ];
    for (label, set) in scalar_setters {
        let mut input = neutral("x");
        set(&mut input);
        assert!(
            score_of(&input) > baseline,
            "raising {label} must raise the ranked score",
        );
    }

    // Approval expiry pressure: a tighter window scores higher than none.
    let mut approval = neutral("approval");
    approval.approval_expires_at = Some(now() + Duration::minutes(2));
    assert!(
        score_of(&approval) > baseline,
        "approval pressure raises score"
    );

    // Lease pressure: same shape.
    let mut lease = neutral("lease");
    lease.lease_expires_at = Some(now() + Duration::minutes(2));
    assert!(score_of(&lease) > baseline, "lease pressure raises score");

    // Freshness: a recent update scores higher than an aged one.
    let mut fresh = neutral("fresh");
    fresh.updated_at = now();
    assert!(score_of(&fresh) > baseline, "freshness raises score");
}

#[test]
fn raising_a_factor_is_strictly_monotonic_across_the_range() {
    // For the headline factor (risk), the ranked score must be strictly
    // increasing as the factor climbs 0.0 -> 0.5 -> 1.0.
    let mut low = neutral("m");
    low.risk = 0.0;
    let mut mid = neutral("m");
    mid.risk = 0.5;
    let mut high = neutral("m");
    high.risk = 1.0;
    assert!(score_of(&low) < score_of(&mid));
    assert!(score_of(&mid) < score_of(&high));
}

// ---------------------------------------------------------------------------
// Ordering is stable and tie-breaks are deterministic by id (ascending).
// ---------------------------------------------------------------------------

#[test]
fn ordering_is_independent_of_input_order() {
    // Three inputs with distinct scores. Whatever order they arrive in, the
    // ranked output is identical (score desc).
    let mut high = neutral("zzz-high");
    high.risk = 1.0;
    let mut mid = neutral("mmm-mid");
    mid.risk = 0.5;
    let low = neutral("aaa-low"); // score 0.0

    let expected = vec!["zzz-high", "mmm-mid", "aaa-low"];

    for order in [
        vec![high.clone(), mid.clone(), low.clone()],
        vec![low.clone(), high.clone(), mid.clone()],
        vec![mid.clone(), low.clone(), high.clone()],
        vec![low.clone(), mid.clone(), high.clone()],
    ] {
        let ranked = rank_inputs(order, now());
        assert_eq!(ids(&ranked), expected, "ranking is order-independent");
    }
}

#[test]
fn equal_scores_break_ties_by_id_ascending_and_deterministically() {
    // All inputs share an identical (zero) score, so ordering is decided purely
    // by the id tie-break, which must be ascending and stable across runs.
    let inputs = vec![neutral("d"), neutral("a"), neutral("c"), neutral("b")];
    let first_ranked = rank_inputs(inputs.clone(), now());
    let second_ranked = rank_inputs(inputs, now());
    let first = ids(&first_ranked);
    let second = ids(&second_ranked);
    assert_eq!(
        first,
        vec!["a", "b", "c", "d"],
        "ties break by id ascending"
    );
    assert_eq!(first, second, "the same input ranks identically every run");
}

#[test]
fn tie_break_applies_only_within_equal_scores() {
    // A high-score item with a large id must still outrank a low-score item with
    // a small id: the score is the primary key, id is only the tie-break.
    let mut high = neutral("zzz");
    high.risk = 1.0;
    let low = neutral("aaa");
    let ranked = rank_inputs(vec![low, high], now());
    assert_eq!(ids(&ranked), vec!["zzz", "aaa"]);
}

fn ids(ranked: &[RankedInput]) -> Vec<&str> {
    ranked.iter().map(|r| r.input.id.as_str()).collect()
}
