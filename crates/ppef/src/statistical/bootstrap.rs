//! Bias-corrected percentile bootstrap confidence intervals (Efron and Tibshirani, An Introduction to the Bootstrap, 1993).

use std::cmp::Ordering;

use serde::{Deserialize, Serialize};

use super::{
    StatisticalError, create_random, ecmascript, mean, random::Random, sorted_quantile,
    standard_normal_cdf, standard_normal_quantile,
};

/// Default number of bootstrap resamples.
pub const DEFAULT_BOOTSTRAP_ITERATIONS: usize = 10_000;

/// Default seed of the resampling generator.
pub const DEFAULT_BOOTSTRAP_SEED: f64 = 42.0;

/// Default confidence level.
pub const DEFAULT_CONFIDENCE_LEVEL: f64 = 0.95;

/// Settings of a bootstrap interval.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BootstrapOptions {
    /// Confidence level in (0, 1).
    pub level: f64,
    /// Number of resamples.
    pub iterations: usize,
    /// Seed of the resampling generator, as for [`create_random`].
    pub seed: f64,
}

impl Default for BootstrapOptions {
    fn default() -> Self {
        Self {
            level: DEFAULT_CONFIDENCE_LEVEL,
            iterations: DEFAULT_BOOTSTRAP_ITERATIONS,
            seed: DEFAULT_BOOTSTRAP_SEED,
        }
    }
}

/// A confidence interval.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[cfg_attr(
    feature = "wasm",
    derive(tsify::Tsify),
    tsify(hashmap_as_object, missing_as_null)
)]
pub struct ConfidenceInterval {
    pub lower: f64,
    pub upper: f64,
    /// Confidence level in (0, 1).
    pub level: f64,
}

/// Fill `target` with draws from `values` with replacement.
fn resample(values: &[f64], next: &mut Random, target: &mut [f64]) {
    for slot in target {
        let position = f64::from(next.next_u32()) / 4_294_967_296.0 * values.len() as f64;
        *slot = values[position.floor() as usize];
    }
}

/// The order of `Float64Array.prototype.sort`: -0 before 0 and every NaN last.
fn typed_array_order(a: &f64, b: &f64) -> Ordering {
    match (a.is_nan(), b.is_nan()) {
        (false, false) => a.total_cmp(b),
        (a_nan, b_nan) => a_nan.cmp(&b_nan),
    }
}

fn bias_corrected(
    mut statistics: Vec<f64>,
    observed: f64,
    level: f64,
) -> Result<ConfidenceInterval, StatisticalError> {
    let count = statistics.len() as f64;
    let below = statistics.iter().filter(|s| **s < observed).count() as f64;
    // Clamped away from 0 and 1 so the quantile stays finite
    let proportion = ecmascript::min(
        ecmascript::max(below / count, 1.0 / (2.0 * count)),
        1.0 - 1.0 / (2.0 * count),
    );
    let bias = standard_normal_quantile(proportion)?;
    let tail = (1.0 - level) / 2.0;
    statistics.sort_by(typed_array_order);
    let at = |p: f64| -> Result<f64, StatisticalError> {
        Ok(sorted_quantile(
            &statistics,
            standard_normal_cdf(2.0 * bias + standard_normal_quantile(p)?),
        ))
    };
    Ok(ConfidenceInterval {
        lower: at(tail)?,
        upper: at(1.0 - tail)?,
        level,
    })
}

/// Bias-corrected bootstrap interval of the mean.
///
/// For a paired comparison pass the paired differences in a stable order: the resamples depend on the order of the values. Both bounds are the mean when the values are all equal or there is only one.
///
/// # Errors
/// [`StatisticalError::EmptySample`] when `values` is empty, and [`StatisticalError::Probability`] when the level is not in (0, 1) or no resamples are asked for (neither is checked for a constant sample).
pub fn bootstrap_mean_interval(
    values: &[f64],
    options: BootstrapOptions,
) -> Result<ConfidenceInterval, StatisticalError> {
    let BootstrapOptions {
        level,
        iterations,
        seed,
    } = options;
    let Some(&first) = values.first() else {
        return Err(StatisticalError::EmptySample);
    };
    if values.iter().all(|v| *v == first) {
        return Ok(ConfidenceInterval {
            lower: first,
            upper: first,
            level,
        });
    }
    let mut next = create_random(seed);
    let mut sample = vec![0.0; values.len()];
    let statistics = (0..iterations)
        .map(|_| {
            resample(values, &mut next, &mut sample);
            mean(&sample)
        })
        .collect();
    bias_corrected(statistics, mean(values), level)
}

/// Bias-corrected bootstrap interval of mean(first) - mean(second) for two independent samples, each resampled on its own.
///
/// # Errors
/// [`StatisticalError::EmptySample`] when either sample is empty, and [`StatisticalError::Probability`] when the level is not in (0, 1) or no resamples are asked for.
pub fn bootstrap_independent_difference_interval(
    first: &[f64],
    second: &[f64],
    options: BootstrapOptions,
) -> Result<ConfidenceInterval, StatisticalError> {
    let BootstrapOptions {
        level,
        iterations,
        seed,
    } = options;
    if first.is_empty() || second.is_empty() {
        return Err(StatisticalError::EmptySample);
    }
    let mut next = create_random(seed);
    let mut sample_first = vec![0.0; first.len()];
    let mut sample_second = vec![0.0; second.len()];
    let statistics = (0..iterations)
        .map(|_| {
            resample(first, &mut next, &mut sample_first);
            let a = mean(&sample_first);
            resample(second, &mut next, &mut sample_second);
            a - mean(&sample_second)
        })
        .collect();
    bias_corrected(statistics, mean(first) - mean(second), level)
}
