//! Wilcoxon signed-rank test for paired samples (Wilcoxon, 1945).

use serde::{Deserialize, Serialize};

use super::{ecmascript, standard_normal_cdf};

/// Largest number of non-zero differences for which the p-value is computed exactly.
pub const WILCOXON_EXACT_LIMIT: usize = 50;

/// How a p-value was computed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[cfg_attr(
    feature = "wasm",
    derive(tsify::Tsify),
    tsify(hashmap_as_object, missing_as_null)
)]
pub enum WilcoxonMethod {
    Exact,
    Normal,
}

/// Result of a Wilcoxon signed-rank test.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(
    feature = "wasm",
    derive(tsify::Tsify),
    tsify(hashmap_as_object, missing_as_null)
)]
pub struct WilcoxonResult {
    /// Smaller of the positive and negative rank sums.
    pub statistic: f64,
    /// Two-sided p-value.
    pub p_value: f64,
    /// Number of non-zero differences ranked.
    pub n: usize,
    /// How the p-value was computed.
    pub method: WilcoxonMethod,
}

/// Two-sided p-value over all 2^n assignments of signs to the observed, possibly tied, ranks. Ranks and the observed positive rank sum are doubled so that mid-ranks are integers.
fn exact_p_value(doubled_ranks: &[usize], observed: usize) -> f64 {
    let total: usize = doubled_ranks.iter().sum();
    let mut probability = vec![0.0; total + 1];
    probability[0] = 1.0;
    for &rank in doubled_ranks {
        for sum in (0..=total).rev() {
            let shifted = if sum >= rank {
                probability[sum - rank]
            } else {
                0.0
            };
            probability[sum] = (probability[sum] + shifted) / 2.0;
        }
    }
    let (mut lower, mut upper) = (0.0, 0.0);
    for (sum, p) in probability.iter().enumerate() {
        if sum <= observed {
            lower += p;
        }
        if sum >= observed {
            upper += p;
        }
    }
    ecmascript::min(1.0, 2.0 * ecmascript::min(lower, upper))
}

/// Two-sided Wilcoxon signed-rank test on one difference per matched pair.
///
/// Zero differences are dropped and tied absolute differences share their mean rank. The p-value is exact up to [`WILCOXON_EXACT_LIMIT`] non-zero differences and otherwise uses the normal approximation with a tie correction and no continuity correction. It is 1 when every difference is zero. A NaN difference gives a NaN statistic and p-value.
pub fn wilcoxon_signed_rank(differences: &[f64]) -> WilcoxonResult {
    let mut ranked: Vec<f64> = differences.iter().copied().filter(|d| *d != 0.0).collect();
    let n = ranked.len();
    if n == 0 {
        return WilcoxonResult {
            statistic: 0.0,
            p_value: 1.0,
            n: 0,
            method: WilcoxonMethod::Exact,
        };
    }
    let method = if n <= WILCOXON_EXACT_LIMIT {
        WilcoxonMethod::Exact
    } else {
        WilcoxonMethod::Normal
    };
    if ranked.iter().any(|d| d.is_nan()) {
        return WilcoxonResult {
            statistic: f64::NAN,
            p_value: f64::NAN,
            n,
            method,
        };
    }
    ecmascript::sort_by(&mut ranked, |a, b| {
        ecmascript::compare_numbers(a.abs(), b.abs())
    });

    let mut doubled_ranks = Vec::with_capacity(n);
    let mut tie_term = 0.0;
    let mut start = 0;
    while start < n {
        let size = ranked[start..]
            .iter()
            .take_while(|d| d.abs() == ranked[start].abs())
            .count();
        let end = start + size;
        let size = size as f64;
        tie_term += size * size * size - size;
        doubled_ranks.extend((start..end).map(|_| start + end + 1));
        start = end;
    }

    let doubled_positive: usize = ranked
        .iter()
        .zip(&doubled_ranks)
        .filter(|(difference, _)| **difference > 0.0)
        .map(|(_, rank)| rank)
        .sum();
    let positive = doubled_positive as f64 / 2.0;
    let count = n as f64;
    let rank_total = (count * (count + 1.0)) / 2.0;
    let statistic = ecmascript::min(positive, rank_total - positive);

    let p_value = match method {
        WilcoxonMethod::Exact => exact_p_value(&doubled_ranks, doubled_positive),
        WilcoxonMethod::Normal => {
            let variance = (count * (count + 1.0) * (2.0 * count + 1.0)) / 24.0 - tie_term / 48.0;
            let z = (statistic - rank_total / 2.0) / variance.sqrt();
            ecmascript::min(1.0, 2.0 * standard_normal_cdf(z))
        }
    };
    WilcoxonResult {
        statistic,
        p_value,
        n,
        method,
    }
}
