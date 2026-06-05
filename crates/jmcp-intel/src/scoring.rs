//! The shared weighted-factor scorer. Reuses [`jmcp_now::ranking::normalized`] so
//! intel scoring and deck ranking normalize factors identically.

use jmcp_now::ranking::normalized;
use serde::{Deserialize, Serialize};

/// One named, weighted contribution to an item's score.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WeightedFactor {
    pub name: String,
    pub weight: f32,
    pub value: f32,
}

impl WeightedFactor {
    pub fn new(name: impl Into<String>, weight: f32, value: f32) -> Self {
        Self {
            name: name.into(),
            weight,
            value,
        }
    }

    /// The normalized contribution this factor makes to the final score.
    pub fn contribution(&self) -> f32 {
        self.weight * normalized(self.value)
    }
}

/// Weighted sum (clamped to the unit interval) plus the name of the dominant
/// factor — the same `score` + `dominant -> explanation` shape the deck ranker
/// uses ([`jmcp_now::ranking`]).
pub fn weighted_intel_score(factors: &[WeightedFactor]) -> (f32, String) {
    let score: f32 = factors.iter().map(WeightedFactor::contribution).sum();
    let dominant = match factors
        .iter()
        .max_by(|a, b| a.contribution().total_cmp(&b.contribution()))
    {
        Some(factor) => factor.name.clone(),
        None => String::new(),
    };
    (normalized(score), dominant)
}

#[cfg(test)]
mod scoring_tests {
    use super::*;

    #[test]
    fn weighted_sum_and_dominant_factor() {
        let factors = vec![
            WeightedFactor::new("belowThreshold", 0.30, 1.0),
            WeightedFactor::new("hardFindings", 0.25, 0.4),
            WeightedFactor::new("freshness", 0.05, 1.0),
        ];
        let (score, dominant) = weighted_intel_score(&factors);
        let expected = 0.30 * 1.0 + 0.25 * 0.4 + 0.05 * 1.0;
        assert!((score - expected).abs() < f32::EPSILON);
        assert_eq!(dominant, "belowThreshold");
    }

    #[test]
    fn clamps_and_handles_empty() {
        let (score, dominant) = weighted_intel_score(&[]);
        assert_eq!(score, 0.0);
        assert_eq!(dominant, "");
        let over = vec![WeightedFactor::new("a", 1.0, 5.0)];
        assert_eq!(weighted_intel_score(&over).0, 1.0);
    }
}
