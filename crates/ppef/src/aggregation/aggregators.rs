//! Pure functions computing aggregated statistics from values and results.

use indexmap::IndexMap;
use serde::Serialize;

use super::{ComparisonMetrics, SummaryStats, in_case_order, values_by_case};
use crate::statistical::{
    BootstrapOptions, bootstrap_mean_interval, cohens_dz, ecmascript, wilcoxon_signed_rank,
};
use crate::types::EvaluationResult;

/// Left-to-right sum from 0, without compensation.
fn sum(values: impl IntoIterator<Item = f64>) -> f64 {
    values.into_iter().fold(0.0, |total, value| total + value)
}

/// Summary statistics of `values`. With no values, `n` is 0, the mean, median, minimum and maximum are NaN and everything else is absent.
pub fn compute_summary_stats(values: &[f64]) -> SummaryStats {
    let n = values.len();
    if n == 0 {
        return SummaryStats {
            n: 0,
            mean: f64::NAN,
            median: f64::NAN,
            min: f64::NAN,
            max: f64::NAN,
            std: None,
            confidence95: None,
            sum: None,
            p25: None,
            p75: None,
        };
    }
    let mut sorted = values.to_vec();
    ecmascript::sort_by(&mut sorted, |a, b| ecmascript::compare_numbers(*a, *b));
    let total = sum(values.iter().copied());
    let mean = total / n as f64;
    let middle = n / 2;
    let median = if n.is_multiple_of(2) {
        (sorted[middle - 1] + sorted[middle]) / 2.0
    } else {
        sorted[middle]
    };
    let std = (n > 1)
        .then(|| (sum(values.iter().map(|v| (v - mean) * (v - mean))) / (n as f64 - 1.0)).sqrt());
    // Sorted, so the interval does not depend on input order
    let confidence95 = (n > 1).then(|| {
        let interval = bootstrap_mean_interval(&sorted, BootstrapOptions::default())
            .expect("a non-empty sample under the default options has an interval");
        [interval.lower, interval.upper]
    });
    SummaryStats {
        n,
        mean,
        median,
        min: sorted[0],
        max: sorted[n - 1],
        std,
        confidence95,
        sum: Some(total),
        p25: Some(sorted[(n as f64 * 0.25).floor() as usize]),
        p75: Some(sorted[(n as f64 * 0.75).floor() as usize]),
    }
}

/// Speedup of a treatment over a baseline, baseline time over treatment time; infinite when the treatment time is zero.
pub fn compute_speedup(baseline_time: f64, treatment_time: f64) -> f64 {
    if treatment_time == 0.0 {
        f64::INFINITY
    } else {
        baseline_time / treatment_time
    }
}

/// Largest speedup over `(baseline, treatment)` time pairs; 0 with no pairs, NaN if any speedup is NaN.
pub fn compute_max_speedup(pairs: &[(f64, f64)]) -> f64 {
    pairs
        .iter()
        .map(|&(baseline, treatment)| compute_speedup(baseline, treatment))
        .reduce(ecmascript::max)
        .unwrap_or(0.0)
}

/// Compare a metric between the runs of a primary and a baseline SUT, paired by case.
///
/// The deltas and ratios are keyed `default`. With no case in common they are 0 and 1 and nothing else is set.
pub fn compute_comparison<'a>(
    primary_results: impl IntoIterator<Item = &'a EvaluationResult>,
    baseline_results: impl IntoIterator<Item = &'a EvaluationResult>,
    metric_name: &str,
) -> ComparisonMetrics {
    let primary_by_case = values_by_case(primary_results, metric_name);
    let baseline_by_case = values_by_case(baseline_results, metric_name);
    let shared: Vec<&str> = primary_by_case
        .keys()
        .filter(|id| baseline_by_case.contains_key(*id))
        .map(String::as_str)
        .collect();
    let keyed = |value: f64| IndexMap::from([("default".to_owned(), value)]);
    if shared.is_empty() {
        return ComparisonMetrics {
            deltas: keyed(0.0),
            ratios: keyed(1.0),
            ..ComparisonMetrics::default()
        };
    }
    let primary = in_case_order(&primary_by_case, Some(&shared));
    let baseline = in_case_order(&baseline_by_case, Some(&shared));
    let differences: Vec<f64> = primary.iter().zip(&baseline).map(|(a, b)| a - b).collect();

    let primary_mean = sum(primary.iter().copied()) / primary.len() as f64;
    let baseline_mean = sum(baseline.iter().copied()) / baseline.len() as f64;
    let ratio = if baseline_mean == 0.0 {
        f64::INFINITY
    } else {
        primary_mean / baseline_mean
    };
    let test = wilcoxon_signed_rank(&differences);
    let better = differences.iter().filter(|d| **d > 0.0).count();

    ComparisonMetrics {
        deltas: keyed(primary_mean - baseline_mean),
        ratios: keyed(ratio),
        better_rate: Some(better as f64 / differences.len() as f64),
        tested_metric: Some(metric_name.to_owned()),
        w_statistic: Some(test.statistic),
        p_value: Some(test.p_value),
        effect_size: cohens_dz(&differences),
    }
}

/// A result's place in a ranking.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[cfg_attr(
    feature = "wasm",
    derive(tsify::Tsify),
    tsify(hashmap_as_object, missing_as_null)
)]
pub struct Ranking<'a> {
    pub result: &'a EvaluationResult,
    /// The ranked metric value.
    pub value: f64,
    /// Position, from 1.
    pub rank: usize,
}

/// Rank results by a metric of `metrics.numeric`, highest first unless `ascending`. Results without a value are left out and ties keep their input order.
pub fn compute_rankings<'a>(
    results: impl IntoIterator<Item = &'a EvaluationResult>,
    metric_name: &str,
    ascending: bool,
) -> Vec<Ranking<'a>> {
    let mut ranked: Vec<Ranking<'a>> = results
        .into_iter()
        .filter_map(|result| {
            let value = *result.metrics.numeric.get(metric_name)?;
            (!value.is_nan()).then_some(Ranking {
                result,
                value,
                rank: 0,
            })
        })
        .collect();
    ecmascript::sort_by(&mut ranked, |a, b| {
        if ascending {
            ecmascript::compare_numbers(a.value, b.value)
        } else {
            ecmascript::compare_numbers(b.value, a.value)
        }
    });
    for (index, item) in ranked.iter_mut().enumerate() {
        item.rank = index + 1;
    }
    ranked
}
