//! Mann-Whitney U test for two independent samples, with Cohen's d and the default mean interval.

use indexmap::IndexMap;
use serde::{Deserialize, Serialize};

use super::{
    BootstrapOptions, StatisticalError, bootstrap_mean_interval, ecmascript, standard_normal_cdf,
};

/// Standard normal CDF by the Abramowitz and Stegun approximation pinned by the conformance vectors.
pub fn normal_cdf(z: f64) -> f64 {
    let sign = if z < 0.0 { -1.0 } else { 1.0 };
    let z = z.abs() / 2.0_f64.sqrt();
    let a1 = 0.254_829_592;
    let a2 = -0.284_496_736;
    let a3 = 1.421_413_741;
    let a4 = -1.453_152_027;
    let a5 = 1.061_405_429;
    let p = 0.327_591_1;

    let t = 1.0 / (1.0 + p * z);
    let y = 1.0 - ((((a5 * t + a4) * t + a3) * t + a2) * t + a1) * t * libm::exp(-z * z);
    0.5 * (1.0 + sign * y)
}

/// Result of [`mann_whitney_u_test`].
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(
    feature = "wasm",
    derive(tsify::Tsify),
    tsify(hashmap_as_object, missing_as_null)
)]
pub struct MannWhitneyResult {
    /// The smaller U statistic.
    pub u: f64,
    /// Two-sided p-value of the tie-corrected normal approximation.
    pub p_value: f64,
    /// Whether `p_value` is below 0.05.
    pub significant: bool,
}

/// Key under which `Map` treats numbers as the same: -0 equals 0 and every NaN equals every other.
fn rank_key(value: f64) -> u64 {
    if value == 0.0 {
        0
    } else if value.is_nan() {
        f64::NAN.to_bits()
    } else {
        value.to_bits()
    }
}

/// Mann-Whitney U test: whether two independent samples come from the same distribution, assuming no distribution.
pub fn mann_whitney_u_test(sample_a: &[f64], sample_b: &[f64]) -> MannWhitneyResult {
    let mut sorted: Vec<f64> = sample_a.iter().chain(sample_b).copied().collect();
    ecmascript::sort_by(&mut sorted, |a, b| ecmascript::compare_numbers(*a, *b));

    // Sum and count of the positions each distinct value occupies
    let mut ranks: IndexMap<u64, (f64, f64)> = IndexMap::new();
    for (index, value) in sorted.iter().enumerate() {
        let entry = ranks.entry(rank_key(*value)).or_insert((0.0, 0.0));
        entry.0 += index as f64 + 1.0;
        entry.1 += 1.0;
    }
    let rank_sum = |sample: &[f64]| {
        sample.iter().fold(0.0, |sum, value| {
            let (positions, count) = ranks[&rank_key(*value)];
            sum + positions / count
        })
    };

    let n1 = sample_a.len() as f64;
    let n2 = sample_b.len() as f64;
    let u1 = rank_sum(sample_a) - (n1 * (n1 + 1.0)) / 2.0;
    let u2 = rank_sum(sample_b) - (n2 * (n2 + 1.0)) / 2.0;
    let u = ecmascript::min(u1, u2);

    let mean_u = (n1 * n2) / 2.0;
    let total = n1 + n2;
    let tie_term = ranks
        .values()
        .fold(0.0, |sum, (_, t)| sum + (t * t * t - t));
    let std_u = (((n1 * n2) / 12.0) * (total + 1.0 - tie_term / (total * (total - 1.0)))).sqrt();
    let z = if std_u > 0.0 {
        (u - mean_u) / std_u
    } else {
        0.0
    };
    let p_value = ecmascript::min(1.0, 2.0 * standard_normal_cdf(-z.abs()));

    MannWhitneyResult {
        u,
        p_value,
        significant: p_value < 0.05,
    }
}

/// Cohen's d, the absolute difference of the means over the pooled standard deviation; 0 when that deviation is not positive.
pub fn cohens_d(sample_a: &[f64], sample_b: &[f64]) -> f64 {
    let n1 = sample_a.len() as f64;
    let n2 = sample_b.len() as f64;
    let sum = |sample: &[f64]| sample.iter().fold(0.0, |a, b| a + b);
    let mean1 = sum(sample_a) / n1;
    let mean2 = sum(sample_b) / n2;
    let squares = |sample: &[f64], centre: f64| {
        sample.iter().fold(0.0, |total, value| {
            total + (value - centre) * (value - centre)
        })
    };
    let variance1 = squares(sample_a, mean1) / (n1 - 1.0);
    let variance2 = squares(sample_b, mean2) / (n2 - 1.0);
    let pooled = (((n1 - 1.0) * variance1 + (n2 - 1.0) * variance2) / (n1 + n2 - 2.0)).sqrt();
    if pooled > 0.0 {
        (mean1 - mean2).abs() / pooled
    } else {
        0.0
    }
}

/// The bounds of an interval.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "wasm",
    derive(tsify::Tsify),
    tsify(hashmap_as_object, missing_as_null)
)]
pub struct Bounds {
    pub lower: f64,
    pub upper: f64,
}

/// The bias-corrected bootstrap 95% interval of the mean under the default resample count and seed.
///
/// # Errors
/// [`StatisticalError::EmptySample`] when `values` is empty.
pub fn confidence_interval(values: &[f64]) -> Result<Bounds, StatisticalError> {
    let interval = bootstrap_mean_interval(values, BootstrapOptions::default())?;
    Ok(Bounds {
        lower: interval.lower,
        upper: interval.upper,
    })
}
