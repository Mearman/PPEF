//! The aggregation pipeline: raw results in, one aggregate per SUT (and case class) out.

use indexmap::{IndexMap, IndexSet};
use serde_json::Value;

use super::{
    AggregatedResult, AggregationMetadata, AggregationOutput, ComparisonMetrics,
    CorrectnessSummary, CoverageMetrics, GroupSummary, compute_comparison, compute_summary_stats,
};
use crate::statistical::ecmascript::property_order;
use crate::types::{EvaluationResult, SutRole};

/// Options of [`aggregate_results`].
#[derive(Debug, Clone, PartialEq)]
pub struct AggregationPipelineOptions {
    /// Aggregate each case class of a SUT separately.
    pub group_by_case_class: bool,
    /// Compare the primary SUT with the baselines.
    pub compute_comparisons: bool,
    /// Primary SUT ID; the first aggregate with the primary role when `None`.
    pub primary_sut: Option<String>,
    /// Baseline SUT IDs; every aggregate with the baseline role when `None`.
    pub baseline_suts: Option<Vec<String>>,
    /// Metrics to aggregate; all of them when `None`.
    pub metrics: Option<Vec<String>>,
}

impl Default for AggregationPipelineOptions {
    fn default() -> Self {
        Self {
            group_by_case_class: true,
            compute_comparisons: true,
            primary_sut: None,
            baseline_suts: None,
            metrics: None,
        }
    }
}

/// Aggregate results by SUT and, by default, case class, in order of first appearance.
///
/// A group key is `sut::caseClass` split at `::`, so a SUT ID or class containing `::` is truncated, as in the 2.x format.
pub fn aggregate_results(
    results: &[EvaluationResult],
    options: &AggregationPipelineOptions,
) -> Vec<AggregatedResult> {
    let mut groups: IndexMap<String, Vec<&EvaluationResult>> = IndexMap::new();
    for result in results {
        let key = match &result.run.case_class {
            Some(class) if options.group_by_case_class && !class.is_empty() => {
                format!("{}::{class}", result.run.sut)
            }
            _ => result.run.sut.clone(),
        };
        groups.entry(key).or_default().push(result);
    }
    let mut aggregates: Vec<AggregatedResult> = groups
        .iter()
        .map(|(key, group)| aggregate_group(key, group, options.metrics.as_deref()))
        .collect();
    if options.compute_comparisons {
        compute_all_comparisons(&mut aggregates, results, options);
    }
    aggregates
}

fn top_level_value(result: &EvaluationResult, metric: &str) -> Option<f64> {
    result.metrics.other.get(metric).and_then(Value::as_f64)
}

fn metric_of(result: &EvaluationResult, metric: &str) -> Option<f64> {
    top_level_value(result, metric).or_else(|| result.metrics.numeric.get(metric).copied())
}

fn all_metric_names(results: &[&EvaluationResult]) -> Vec<String> {
    let mut names = IndexSet::new();
    for result in results {
        let numeric = property_order(result.metrics.numeric.keys().map(|name| (name, ())));
        names.extend(numeric.into_iter().map(|(name, ())| name.clone()));
        let top = property_order(result.metrics.other.iter());
        names.extend(
            top.into_iter()
                .filter(|(_, value)| value.is_number())
                .map(|(name, _)| name.clone()),
        );
    }
    names.into_iter().collect()
}

fn aggregate_group(
    key: &str,
    results: &[&EvaluationResult],
    metric_names: Option<&[String]>,
) -> AggregatedResult {
    let mut parts = key.split("::");
    let sut = parts.next().unwrap_or_default().to_owned();
    let case_class = parts.next().map(str::to_owned);

    let case_count = results
        .iter()
        .map(|r| r.run.case_id.as_str())
        .collect::<IndexSet<_>>()
        .len();
    let run_count = results.len();
    // A group is made only for a result, so `run_count` is positive.
    let rate = |matches: &dyn Fn(&EvaluationResult) -> bool| {
        results.iter().filter(|r| matches(r)).count() as f64 / run_count as f64
    };

    let all;
    let names = match metric_names {
        Some(names) => names,
        None => {
            all = all_metric_names(results);
            &all
        }
    };
    let metrics = names.iter().filter_map(|name| {
        let values: Vec<f64> = results
            .iter()
            .filter_map(|r| metric_of(r, name))
            .filter(|v| !v.is_nan())
            .collect();
        (!values.is_empty()).then(|| (name.clone(), compute_summary_stats(&values)))
    });
    let metric_coverage = names
        .iter()
        .map(|name| (name.clone(), rate(&|r| metric_of(r, name).is_some())));

    AggregatedResult {
        sut,
        sut_role: results[0].run.sut_role,
        case_class,
        group: GroupSummary {
            run_count,
            case_count,
            config_hash: None,
        },
        correctness: CorrectnessSummary {
            valid_rate: rate(&|r| r.correctness.valid),
            produced_output_rate: rate(&|r| r.correctness.produced_output),
            matches_expected_rate: results
                .iter()
                .any(|r| r.correctness.expected_exists)
                .then(|| rate(&|r| r.correctness.matches_expected == Some(true))),
            failure_breakdown: None,
        },
        metrics: property_order(metrics).into_iter().collect(),
        coverage: Some(CoverageMetrics {
            case_coverage: 1.0,
            metric_coverage: property_order(metric_coverage).into_iter().collect(),
            missing_cases: None,
        }),
        comparisons: None,
        metadata: None,
    }
}

fn compute_all_comparisons(
    aggregates: &mut [AggregatedResult],
    results: &[EvaluationResult],
    options: &AggregationPipelineOptions,
) {
    let primary = options.primary_sut.clone().or_else(|| {
        aggregates
            .iter()
            .find(|a| a.sut_role == SutRole::Primary)
            .map(|a| a.sut.clone())
    });
    let baselines = options.baseline_suts.clone().unwrap_or_else(|| {
        aggregates
            .iter()
            .filter(|a| a.sut_role == SutRole::Baseline)
            .map(|a| a.sut.clone())
            .collect()
    });
    let Some(primary) = primary.filter(|sut| !sut.is_empty()) else {
        return;
    };
    if baselines.is_empty() {
        return;
    }
    for index in 0..aggregates.len() {
        if aggregates[index].sut != primary {
            continue;
        }
        let comparisons = compare_with(&aggregates[index], aggregates, results, &baselines);
        aggregates[index].comparisons = Some(comparisons);
    }
}

fn compare_with(
    primary: &AggregatedResult,
    aggregates: &[AggregatedResult],
    results: &[EvaluationResult],
    baselines: &[String],
) -> IndexMap<String, ComparisonMetrics> {
    let mut comparisons = IndexMap::new();
    for baseline_sut in baselines {
        let Some(baseline) = aggregates
            .iter()
            .find(|a| &a.sut == baseline_sut && a.case_class == primary.case_class)
        else {
            continue;
        };
        // A metric the baseline has no value of cannot be compared
        let shared: Vec<&String> = primary
            .metrics
            .keys()
            .filter(|name| baseline.metrics.contains_key(*name))
            .collect();
        let mut deltas = IndexMap::new();
        let mut ratios = IndexMap::new();
        for &name in &shared {
            let ours = primary.metrics[name].mean;
            let theirs = baseline.metrics[name].mean;
            deltas.insert(name.clone(), ours - theirs);
            let ratio = if theirs == 0.0 {
                f64::INFINITY
            } else {
                ours / theirs
            };
            ratios.insert(name.clone(), ratio);
        }
        let runs_of = |sut: &str| {
            results
                .iter()
                .filter(|r| r.run.sut == sut && r.run.case_class == primary.case_class)
                .collect::<Vec<_>>()
        };
        // The statistical comparison uses the first shared metric
        let tested = shared
            .first()
            .map(|name| compute_comparison(runs_of(&primary.sut), runs_of(baseline_sut), name));
        comparisons.insert(
            baseline_sut.clone(),
            ComparisonMetrics {
                deltas,
                ratios,
                ..tested.unwrap_or_default()
            },
        );
    }
    property_order(comparisons).into_iter().collect()
}

/// The aggregation output document for `aggregates` of `results`, generated at `timestamp`, an ISO 8601 string such as [`crate::executor::platform::iso_timestamp`] gives.
pub fn create_aggregation_output(
    aggregates: Vec<AggregatedResult>,
    results: &[EvaluationResult],
    timestamp: String,
) -> AggregationOutput {
    let suts: IndexSet<&String> = aggregates.iter().map(|a| &a.sut).collect();
    let classes: IndexSet<&String> = aggregates
        .iter()
        .filter_map(|a| a.case_class.as_ref())
        .collect();
    let cases: IndexSet<&String> = results.iter().map(|r| &r.run.case_id).collect();
    let metadata = AggregationMetadata {
        total_runs: results.len(),
        total_cases: cases.len(),
        suts_included: suts.into_iter().cloned().collect(),
        case_classes_included: (!classes.is_empty())
            .then(|| classes.into_iter().cloned().collect()),
    };
    AggregationOutput {
        version: "1.0.0".to_owned(),
        timestamp,
        aggregates,
        metadata: Some(metadata),
    }
}
