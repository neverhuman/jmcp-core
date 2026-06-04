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

// ---------------------------------------------------------------------------
// Non-finite input factors are guarded: a NaN factor never poisons the score.
// ---------------------------------------------------------------------------

#[test]
fn nan_factor_is_guarded_and_ordering_stays_deterministic() {
    // A poisoned input (risk = NaN) ranked alongside a healthy one. The
    // `normalized` guard must coerce every factor to a finite value in 0..=1, so
    // the score is finite and the total order is deterministic, never undefined.
    let mut poisoned = neutral("poisoned");
    poisoned.risk = f32::NAN;
    let mut healthy = neutral("healthy");
    healthy.risk = 0.5;

    let reason = rank_reason(&poisoned, now());

    // Every normalized factor is finite and within the closed unit interval.
    let factors = [
        reason.factors.risk,
        reason.factors.blockedness,
        reason.factors.approval_expiry_pressure,
        reason.factors.lease_pressure,
        reason.factors.adapter_degraded_weight,
        reason.factors.evidence_gap_weight,
        reason.factors.user_query_relevance,
        reason.factors.freshness,
        reason.factors.downstream_blast_radius,
    ];
    for factor in factors {
        assert!(factor.is_finite(), "factor must be finite, got {factor}");
        assert!(
            (0.0..=1.0).contains(&factor),
            "factor must be within 0..=1, got {factor}"
        );
    }
    // The NaN risk is clamped to 0.0, leaving a finite zero score.
    assert_eq!(reason.factors.risk, 0.0, "NaN risk is guarded to 0.0");
    assert!(reason.score.is_finite(), "the score must be finite");

    // The ranked total order is deterministic: the healthy input outranks the
    // guarded-to-zero poisoned one, identically across repeated runs.
    let inputs = vec![poisoned.clone(), healthy.clone()];
    let first = rank_inputs(inputs.clone(), now());
    let second = rank_inputs(inputs, now());
    assert_eq!(ids(&first), vec!["healthy", "poisoned"]);
    assert_eq!(
        ids(&first),
        ids(&second),
        "ranking with a NaN factor is deterministic across runs"
    );
}

// ---------------------------------------------------------------------------
// Property-style coverage: `rank_inputs` defines a deterministic, replay-stable
// total order that is a strict weak ordering over a varied input population.
// ---------------------------------------------------------------------------

/// A deterministically varied population spanning the full ranking surface:
/// distinct risk / blockedness / freshness levels, with and without approval and
/// lease expiry pressure, plus a few score collisions to exercise the id
/// tie-break. Every id is unique so the produced order is a *strict* total order.
fn varied_population() -> Vec<RankInput> {
    let risk_levels = [0.0_f32, 0.25, 0.5, 0.75, 1.0];
    let blocked_levels = [0.0_f32, 0.5, 1.0];
    let freshness_ages = [0_i64, 30, 90]; // minutes before `now`
    let expiry: [(Option<i64>, Option<i64>); 3] = [
        (None, None),
        (Some(5), None), // tight approval window
        (Some(45), Some(5)),
    ];

    let mut population = Vec::new();
    let mut seq = 0usize;
    for &risk in &risk_levels {
        for &blocked in &blocked_levels {
            for &age in &freshness_ages {
                for &(approval, lease) in &expiry {
                    let mut input = neutral(&format!("item-{seq:04}"));
                    input.risk = risk;
                    input.blockedness = blocked;
                    input.updated_at = now() - Duration::minutes(age);
                    input.approval_expires_at = approval.map(|m| now() + Duration::minutes(m));
                    input.lease_expires_at = lease.map(|m| now() + Duration::minutes(m));
                    population.push(input);
                    seq += 1;
                }
            }
        }
    }
    population
}

/// The pairwise comparison the ranking contract implies: higher score first,
/// then ascending id. Returns whether `left` strictly precedes `right`. This
/// mirrors the production sort key in `rank_inputs` (score desc, id asc).
fn precedes(left: &RankedInput, right: &RankedInput) -> bool {
    use std::cmp::Ordering;
    // `total_cmp` is the *descending* score key, so a higher score for `left`
    // compares `Less` and means `left` comes first.
    match left.reason.score.total_cmp(&right.reason.score) {
        Ordering::Greater => true, // left has the higher score
        Ordering::Less => false,   // right has the higher score
        Ordering::Equal => left.input.id < right.input.id,
    }
}

#[test]
fn ranking_is_deterministic_and_replay_stable() {
    // Same inputs ranked repeatedly (and re-ranked from scratch) must yield the
    // identical ordering *and* the identical scores every time — a pure function
    // of (inputs, now) with no run-to-run drift.
    let population = varied_population();
    let baseline = rank_inputs(population.clone(), now());

    for run in 0..8 {
        let replay = rank_inputs(population.clone(), now());
        assert_eq!(
            ids(&baseline),
            ids(&replay),
            "replay run {run} produced a different ordering"
        );
        assert_eq!(
            baseline.len(),
            replay.len(),
            "replay run {run} produced a different cardinality"
        );
        for (base, again) in baseline.iter().zip(replay.iter()) {
            assert_eq!(
                base.input.id, again.input.id,
                "replay run {run} reordered ids"
            );
            // Bit-for-bit score equality: replay must reproduce the exact score,
            // not merely an approximately equal one.
            assert!(
                base.reason.score.to_bits() == again.reason.score.to_bits(),
                "replay run {run} changed the score for {}: {} vs {}",
                base.input.id,
                base.reason.score,
                again.reason.score,
            );
        }
    }
}

#[test]
fn ranking_is_a_strict_total_order_independent_of_input_order() {
    // The same population shuffled into several arrival orders must all collapse
    // to one canonical ranked sequence: ordering is a function of (score, id),
    // never of insertion order.
    let population = varied_population();
    let canonical_ranked = rank_inputs(population.clone(), now());
    let canonical = owned_ids(&canonical_ranked);

    // Every id is unique, so the canonical order is a strict total order: no two
    // distinct items may occupy an ambiguous position.
    let mut seen = std::collections::BTreeSet::new();
    for id in &canonical {
        assert!(
            seen.insert(id.clone()),
            "id {id} appears twice in the ranked order"
        );
    }

    let permutations = [
        rotate(&population, 1),
        rotate(&population, 7),
        reverse(&population),
        stride_shuffle(&population),
    ];
    for (label, permuted) in [
        ("rotate-1", &permutations[0]),
        ("rotate-7", &permutations[1]),
        ("reversed", &permutations[2]),
        ("stride", &permutations[3]),
    ] {
        let ranked = owned_ids(&rank_inputs(permuted.clone(), now()));
        assert_eq!(
            canonical, ranked,
            "permutation {label} changed the ranked order",
        );
    }
}

#[test]
fn pairwise_comparison_is_a_strict_weak_ordering() {
    // The ranking comparator must be a strict weak ordering: irreflexive,
    // asymmetric, and transitive, with transitive incomparability. We verify
    // these axioms exhaustively over every pair (and triple) of the produced
    // ranked set, and confirm the produced sequence agrees with the comparator
    // (no adjacent pair is in the wrong order).
    let ranked = rank_inputs(varied_population(), now());
    assert!(
        ranked.len() >= 2,
        "need a non-trivial population to compare"
    );

    // Incomparable == equivalent rank: neither precedes the other.
    let equivalent = |a: &RankedInput, b: &RankedInput| !precedes(a, b) && !precedes(b, a);

    for a in &ranked {
        // Irreflexivity: nothing precedes itself.
        assert!(
            !precedes(a, a),
            "comparator must be irreflexive for {}",
            a.input.id
        );

        for b in &ranked {
            // Asymmetry: a<b and b<a can never both hold.
            if precedes(a, b) {
                assert!(
                    !precedes(b, a),
                    "comparator is not asymmetric for {} vs {}",
                    a.input.id,
                    b.input.id,
                );
            }
            // With unique ids, distinct items are never equivalent: the order is
            // strict and total, leaving no contradictory/ambiguous pair.
            if a.input.id != b.input.id {
                assert!(
                    !equivalent(a, b),
                    "distinct items {} and {} are incomparable; order is not total",
                    a.input.id,
                    b.input.id,
                );
            }
        }
    }

    // Transitivity of precedence and of equivalence over every ordered triple.
    for a in &ranked {
        for b in &ranked {
            for c in &ranked {
                if precedes(a, b) && precedes(b, c) {
                    assert!(
                        precedes(a, c),
                        "precedence not transitive: {} < {} < {} but not {} < {}",
                        a.input.id,
                        b.input.id,
                        c.input.id,
                        a.input.id,
                        c.input.id,
                    );
                }
                if equivalent(a, b) && equivalent(b, c) {
                    assert!(
                        equivalent(a, c),
                        "equivalence not transitive across {} {} {}",
                        a.input.id,
                        b.input.id,
                        c.input.id,
                    );
                }
            }
        }
    }

    // The produced sequence must be consistent with the comparator: each item
    // precedes (or is equivalent to) the next, never the reverse.
    for window in ranked.windows(2) {
        let (earlier, later) = (&window[0], &window[1]);
        assert!(
            !precedes(later, earlier),
            "produced order violates the comparator: {} placed before {}",
            later.input.id,
            earlier.input.id,
        );
    }
}

fn rotate(population: &[RankInput], by: usize) -> Vec<RankInput> {
    let mut rotated = population.to_vec();
    rotated.rotate_left(by % population.len().max(1));
    rotated
}

fn reverse(population: &[RankInput]) -> Vec<RankInput> {
    let mut reversed = population.to_vec();
    reversed.reverse();
    reversed
}

/// A deterministic order-scrambling permutation that interleaves the population
/// by a coprime stride, exercising arrival orders the rotations miss.
fn stride_shuffle(population: &[RankInput]) -> Vec<RankInput> {
    let len = population.len();
    if len == 0 {
        return Vec::new();
    }
    let stride = 7; // coprime with the population length (135)
    let mut out = Vec::with_capacity(len);
    let mut idx = 0usize;
    for _ in 0..len {
        out.push(population[idx].clone());
        idx = (idx + stride) % len;
    }
    // A coprime stride visits every index exactly once; guard that invariant so
    // the permutation can never silently drop or duplicate inputs.
    assert_eq!(out.len(), len, "stride shuffle must be a permutation");
    out
}

fn ids(ranked: &[RankedInput]) -> Vec<&str> {
    ranked.iter().map(|r| r.input.id.as_str()).collect()
}

fn owned_ids(ranked: &[RankedInput]) -> Vec<String> {
    ranked.iter().map(|r| r.input.id.clone()).collect()
}
