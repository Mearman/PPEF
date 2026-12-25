//! Hypothesis-free analysis: rankings per metric, every pairwise comparison, case-class effects and metric correlations.

use std::collections::HashSet;

use indexmap::IndexMap;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::claims::MINIMUM_OBSERVATIONS;
use super::comparison::{Correctable, compare_observations, correct_families};
use super::types::{
    EvaluationContext, EvaluationOutput, EvaluationSummary, Evaluator, EvaluatorError,
    OutputMetadata, ValidationResult, field, shaped,
};
use crate::aggregation::{AggregatedResult, values_by_case};
use crate::claims::Pairing;
use crate::executor::platform::Clock;
use crate::statistical::{BootstrapOptions, ecmascript, normal_cdf};
use crate::types::EvaluationResult;

const VERSION: &str = "1.0.0";
const DEFAULT_SIGNIFICANCE: f64 = 0.05;

/// Which end of a metric ranks first.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
#[cfg_attr(
    feature = "wasm",
    derive(tsify::Tsify),
    tsify(hashmap_as_object, missing_as_null)
)]
pub enum MetricDirection {
    #[default]
    HigherBetter,
    LowerBetter,
}

impl<'de> Deserialize<'de> for MetricDirection {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        // Anything but `higher-better` sorts ascending.
        Ok(match String::deserialize(deserializer)?.as_str() {
            "higher-better" => Self::HigherBetter,
            _ => Self::LowerBetter,
        })
    }
}

/// Configuration of the exploratory evaluator.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
#[cfg_attr(
    feature = "wasm",
    derive(tsify::Tsify),
    tsify(hashmap_as_object, missing_as_null)
)]
pub struct ExploratoryEvaluatorConfig {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub options: Option<crate::json::JsonObject>,
    /// All metrics when absent or empty.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub metrics: Option<Vec<String>>,
    /// All SUTs when absent or empty.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub suts: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub metric_directions: Option<crate::json::Table<MetricDirection>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub significance_level: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub compute_correlations: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub analyze_case_class_effects: Option<bool>,
}

/// Rank of one SUT on one metric.
#[derive(Debug, Clone, PartialEq, Serialize, schemars::JsonSchema)]
#[cfg_attr(
    feature = "wasm",
    derive(tsify::Tsify),
    tsify(hashmap_as_object, missing_as_null)
)]
pub struct SutMetricRanking {
    pub sut: String,
    /// Mean of the SUT's aggregate means.
    pub mean: f64,
    pub median: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub std: Option<f64>,
    /// 1 is best.
    pub rank: usize,
    pub n: usize,
}

/// Comparison of two SUTs on one metric.
#[derive(Debug, Clone, PartialEq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(
    feature = "wasm",
    derive(tsify::Tsify),
    tsify(hashmap_as_object, missing_as_null)
)]
pub struct PairwiseComparison {
    pub sut_a: String,
    pub sut_b: String,
    pub metric: String,
    /// `sut_a - sut_b`.
    pub delta: f64,
    /// `sut_a / sut_b`, infinite (`null` in JSON) for a zero divisor.
    pub ratio: f64,
    pub p_value: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub effect_size: Option<f64>,
    pub significant: bool,
    #[serde(rename = "adjustedPValue", skip_serializing_if = "Option::is_none")]
    pub adjusted_p_value: Option<f64>,
}

/// Effect of a case class on a SUT's metric.
#[derive(Debug, Clone, PartialEq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(
    feature = "wasm",
    derive(tsify::Tsify),
    tsify(hashmap_as_object, missing_as_null)
)]
pub struct CaseClassEffect {
    /// `undefined` for aggregates without a case class.
    pub case_class: String,
    pub sut: String,
    pub metric: String,
    pub deviation_from_mean: f64,
    pub percentage_deviation: f64,
    pub significant: bool,
}

/// Correlation of two metrics over the aggregates.
#[derive(Debug, Clone, PartialEq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(
    feature = "wasm",
    derive(tsify::Tsify),
    tsify(hashmap_as_object, missing_as_null)
)]
pub struct MetricCorrelation {
    pub metric_a: String,
    pub metric_b: String,
    pub pearson_r: f64,
    pub spearman_rho: f64,
    pub interpretation: String,
}

/// Counts over an exploratory analysis.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(
    feature = "wasm",
    derive(tsify::Tsify),
    tsify(hashmap_as_object, missing_as_null)
)]
pub struct ExploratoryTotals {
    pub suts_analyzed: usize,
    pub metrics_analyzed: usize,
    pub pairwise_comparisons_count: usize,
    pub significant_differences: usize,
    pub case_classes_analyzed: usize,
    pub best_sut_per_metric: crate::json::Texts,
}

/// Data of an exploratory evaluation.
#[derive(Debug, Clone, PartialEq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(
    feature = "wasm",
    derive(tsify::Tsify),
    tsify(hashmap_as_object, missing_as_null)
)]
pub struct ExploratoryEvaluationSummary {
    pub version: String,
    pub timestamp: String,
    /// By metric, in ECMAScript property order.
    pub rankings: crate::json::Table<Vec<SutMetricRanking>>,
    pub pairwise_comparisons: Vec<PairwiseComparison>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub case_class_effects: Option<Vec<CaseClassEffect>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub metric_correlations: Option<Vec<MetricCorrelation>>,
    pub summary: ExploratoryTotals,
}

fn unique<'a>(values: impl Iterator<Item = &'a str>) -> Vec<&'a str> {
    let mut seen = HashSet::new();
    values.filter(|v| seen.insert(*v)).collect()
}

/// Sum in order from 0, as `reduce` does.
fn total(values: &[f64]) -> f64 {
    values.iter().fold(0.0, |sum, v| sum + v)
}

fn average(values: &[f64]) -> f64 {
    total(values) / values.len() as f64
}

/// Mean squared deviation from `centre`, over all values.
fn variance_about(values: &[f64], centre: f64) -> f64 {
    let squares: Vec<f64> = values.iter().map(|v| (v - centre) * (v - centre)).collect();
    total(&squares) / values.len() as f64
}

fn mean_of(aggregate: &AggregatedResult, metric: &str) -> Option<f64> {
    aggregate.metrics.get(metric).map(|stats| stats.mean)
}

fn rank(
    aggregates: &[&AggregatedResult],
    metric: &str,
    direction: MetricDirection,
) -> Vec<SutMetricRanking> {
    let mut by_sut: IndexMap<&str, Vec<f64>> = IndexMap::new();
    for aggregate in aggregates {
        if let Some(mean) = mean_of(aggregate, metric) {
            by_sut.entry(&aggregate.sut).or_default().push(mean);
        }
    }
    let mut rankings: Vec<SutMetricRanking> = by_sut
        .into_iter()
        .map(|(sut, values)| {
            let mean = average(&values);
            let mut sorted = values.clone();
            ecmascript::sort_by(&mut sorted, |a, b| ecmascript::compare_numbers(*a, *b));
            let middle = sorted.len() / 2;
            let median = if sorted.len() % 2 == 0 {
                (sorted[middle - 1] + sorted[middle]) / 2.0
            } else {
                sorted[middle]
            };
            let std = variance_about(&values, mean).sqrt();
            SutMetricRanking {
                sut: sut.to_owned(),
                mean,
                median,
                std: (std > 0.0).then_some(std),
                rank: 0,
                n: values.len(),
            }
        })
        .collect();
    ecmascript::sort_by(&mut rankings, |a, b| match direction {
        MetricDirection::HigherBetter => ecmascript::compare_numbers(b.mean, a.mean),
        MetricDirection::LowerBetter => ecmascript::compare_numbers(a.mean, b.mean),
    });
    for (index, ranking) in rankings.iter_mut().enumerate() {
        ranking.rank = index + 1;
    }
    rankings
}

/// Every pair of SUTs on every metric, by the rule claims are reported with.
fn compare_pairs(
    results: Option<&[EvaluationResult]>,
    suts: &[&str],
    metrics: &[&str],
    significance: f64,
) -> Result<Vec<PairwiseComparison>, EvaluatorError> {
    if suts.len() < 2 || metrics.is_empty() {
        return Ok(Vec::new());
    }
    let results = results.ok_or(EvaluatorError::ComparisonsNeedRawResults)?;
    let options = BootstrapOptions {
        level: 1.0 - significance,
        ..BootstrapOptions::default()
    };
    let mut comparisons = Vec::new();
    let mut family = Vec::new();
    let mut members = Vec::new();
    for metric in metrics {
        let values: IndexMap<&str, IndexMap<String, f64>> = suts
            .iter()
            .map(|sut| {
                let runs = results.iter().filter(|r| r.run.sut == *sut);
                (*sut, values_by_case(runs, metric))
            })
            .collect();
        for (index, sut_a) in suts.iter().enumerate() {
            for sut_b in &suts[index + 1..] {
                let statistics =
                    compare_observations(&values[sut_a], &values[sut_b], Pairing::Paired, options)?;
                let (Some(primary), Some(baseline), Some(interval), Some(p_value)) = (
                    statistics.primary_value,
                    statistics.baseline_value,
                    statistics.interval,
                    statistics.p_value,
                ) else {
                    continue;
                };
                if statistics.n >= MINIMUM_OBSERVATIONS {
                    members.push(comparisons.len());
                    family.push(Correctable {
                        family: (*metric).to_owned(),
                        alpha: significance,
                        p_value,
                        interval,
                    });
                }
                comparisons.push(PairwiseComparison {
                    sut_a: (*sut_a).to_owned(),
                    sut_b: (*sut_b).to_owned(),
                    metric: (*metric).to_owned(),
                    delta: primary - baseline,
                    ratio: if baseline != 0.0 {
                        primary / baseline
                    } else {
                        f64::INFINITY
                    },
                    p_value,
                    effect_size: statistics.effect_size,
                    significant: false,
                    adjusted_p_value: None,
                });
            }
        }
    }
    for (member, (adjusted, significant)) in members.into_iter().zip(correct_families(&family)) {
        comparisons[member].adjusted_p_value = Some(adjusted);
        comparisons[member].significant = significant;
    }
    Ok(comparisons)
}

fn case_class_effects(
    aggregates: &[&AggregatedResult],
    metrics: &[&str],
    significance: f64,
) -> Vec<CaseClassEffect> {
    let mut effects = Vec::new();
    let suts = unique(aggregates.iter().map(|a| a.sut.as_str()));
    let mut seen = HashSet::new();
    let case_classes: Vec<Option<&str>> = aggregates
        .iter()
        .map(|a| a.case_class.as_deref())
        .filter(|c| seen.insert(*c))
        .collect();
    if case_classes.len() < 2 {
        return effects;
    }
    for metric in metrics {
        for sut in &suts {
            let of_sut: Vec<(Option<&str>, f64)> = aggregates
                .iter()
                .filter(|a| a.sut == *sut)
                .filter_map(|a| mean_of(a, metric).map(|m| (a.case_class.as_deref(), m)))
                .collect();
            if of_sut.is_empty() {
                continue;
            }
            let all: Vec<f64> = of_sut.iter().map(|(_, mean)| *mean).collect();
            let overall = average(&all);
            let overall_std = variance_about(&all, overall).sqrt();
            for case_class in &case_classes {
                let values: Vec<f64> = of_sut
                    .iter()
                    .filter(|(class, _)| class == case_class)
                    .map(|(_, mean)| *mean)
                    .collect();
                if values.is_empty() {
                    continue;
                }
                let deviation = average(&values) - overall;
                let percentage = if overall != 0.0 {
                    deviation / overall * 100.0
                } else {
                    0.0
                };
                // A z-score, given at least two values
                let significant = overall_std > 0.0 && values.len() >= 2 && {
                    let z = deviation.abs() / (overall_std / (values.len() as f64).sqrt());
                    2.0 * (1.0 - normal_cdf(z)) < significance
                };
                effects.push(CaseClassEffect {
                    case_class: case_class.unwrap_or("undefined").to_owned(),
                    sut: (*sut).to_owned(),
                    metric: (*metric).to_owned(),
                    deviation_from_mean: deviation,
                    percentage_deviation: percentage,
                    significant,
                });
            }
        }
    }
    effects
}

fn pearson(x: &[f64], y: &[f64]) -> f64 {
    let (mean_x, mean_y) = (average(x), average(y));
    let (mut numerator, mut sum_x, mut sum_y) = (0.0, 0.0, 0.0);
    for (a, b) in x.iter().zip(y) {
        let (dx, dy) = (a - mean_x, b - mean_y);
        numerator += dx * dy;
        sum_x += dx * dx;
        sum_y += dy * dy;
    }
    let denominator = f64::sqrt(sum_x * sum_y);
    if denominator == 0.0 {
        0.0
    } else {
        numerator / denominator
    }
}

/// Ranks from 1, ties sharing their average rank.
fn ranks(values: &[f64]) -> Vec<f64> {
    let mut indexed: Vec<(usize, f64)> = values.iter().copied().enumerate().collect();
    ecmascript::sort_by(&mut indexed, |a, b| ecmascript::compare_numbers(a.1, b.1));
    let mut ranks = vec![f64::NAN; values.len()];
    let mut start = 0;
    while start < indexed.len() {
        let mut end = start + 1;
        while end < indexed.len() && indexed[end].1 == indexed[start].1 {
            end += 1;
        }
        let shared = (start + end + 1) as f64 / 2.0;
        for (index, _) in &indexed[start..end] {
            ranks[*index] = shared;
        }
        start = end;
    }
    ranks
}

fn interpret(r: f64) -> &'static str {
    match r.abs() {
        a if a >= 0.9 => "very strong",
        a if a >= 0.7 => "strong",
        a if a >= 0.5 => "moderate",
        a if a >= 0.3 => "weak",
        _ => "negligible",
    }
}

fn correlations(aggregates: &[&AggregatedResult], metrics: &[&str]) -> Vec<MetricCorrelation> {
    let mut correlations = Vec::new();
    for (index, metric_a) in metrics.iter().enumerate() {
        for metric_b in &metrics[index + 1..] {
            let (x, y): (Vec<f64>, Vec<f64>) = aggregates
                .iter()
                .filter_map(|a| mean_of(a, metric_a).zip(mean_of(a, metric_b)))
                .unzip();
            if x.len() < 3 {
                continue;
            }
            let pearson_r = pearson(&x, &y);
            correlations.push(MetricCorrelation {
                metric_a: (*metric_a).to_owned(),
                metric_b: (*metric_b).to_owned(),
                pearson_r,
                spearman_rho: pearson(&ranks(&x), &ranks(&y)),
                interpretation: interpret(pearson_r).to_owned(),
            });
        }
    }
    correlations
}

fn summary_counts(totals: &ExploratoryTotals) -> EvaluationSummary {
    EvaluationSummary {
        total: totals.pairwise_comparisons_count,
        passed: Some(totals.significant_differences),
        additional: Some(IndexMap::from([
            ("sutsAnalyzed".to_owned(), json!(totals.suts_analyzed)),
            ("metricsAnalyzed".to_owned(), json!(totals.metrics_analyzed)),
            (
                "significantDifferences".to_owned(),
                json!(totals.significant_differences),
            ),
        ])),
        ..EvaluationSummary::default()
    }
}

/// Hypothesis-free comparative analysis.
#[derive(Debug, Clone, Copy, Default)]
pub struct ExploratoryEvaluator;

impl ExploratoryEvaluator {
    /// Validate a configuration in its JSON form, as written by a user.
    pub fn validate_json(config: &Value) -> ValidationResult {
        let mut errors = Vec::new();
        let mut warnings = Vec::new();
        if let Some(level) = config.get("significanceLevel").and_then(Value::as_f64)
            && (level <= 0.0 || level >= 1.0)
        {
            errors.push("significanceLevel must be between 0 and 1 (exclusive)".to_owned());
        }
        if let Some(directions) = config.get("metricDirections").and_then(Value::as_object) {
            for (metric, direction) in ecmascript::property_order(directions) {
                if !matches!(direction.as_str(), Some("higher-better" | "lower-better")) {
                    errors.push(format!(
                        "Invalid direction for metric \"{metric}\": must be \"higher-better\" or \"lower-better\""
                    ));
                }
            }
        }
        for (key, label) in [("metrics", "metrics"), ("suts", "SUTs")] {
            let empty = config
                .get(key)
                .and_then(Value::as_array)
                .is_none_or(Vec::is_empty);
            if empty {
                warnings.push(format!(
                    "No {label} specified - will analyze all available {label}"
                ));
            }
        }
        ValidationResult::new(errors, warnings)
    }

    /// Validate a typed configuration.
    pub fn validate(&self, config: &ExploratoryEvaluatorConfig) -> ValidationResult {
        Self::validate_json(&json!(config))
    }

    /// Analyse the context's aggregates, pairing its raw results for the comparisons.
    ///
    /// # Errors
    /// [`EvaluatorError::ComparisonsNeedRawResults`] when there are SUTs to compare and no raw results, and a statistical error for an invalid level.
    pub fn evaluate_typed(
        &self,
        config: &ExploratoryEvaluatorConfig,
        input: &EvaluationContext,
        clock: &dyn Clock,
    ) -> Result<EvaluationOutput<ExploratoryEvaluationSummary>, EvaluatorError> {
        let aggregates = &input.aggregates;
        let significance = config.significance_level.unwrap_or(DEFAULT_SIGNIFICANCE);
        let suts: Vec<&str> = match config.suts.as_deref() {
            Some(suts) if !suts.is_empty() => suts.iter().map(String::as_str).collect(),
            _ => unique(aggregates.iter().map(|a| a.sut.as_str())),
        };
        let metrics: Vec<&str> = match config.metrics.as_deref() {
            Some(metrics) if !metrics.is_empty() => metrics.iter().map(String::as_str).collect(),
            _ => unique(aggregates.iter().flat_map(|a| {
                ecmascript::property_order(a.metrics.keys().map(|k| (k.as_str(), ())))
                    .into_iter()
                    .map(|(name, ())| name)
            })),
        };
        let filtered: Vec<&AggregatedResult> = aggregates
            .iter()
            .filter(|a| suts.contains(&a.sut.as_str()))
            .collect();

        let rankings: IndexMap<String, Vec<SutMetricRanking>> =
            ecmascript::property_order(metrics.iter().map(|metric| {
                let direction = config
                    .metric_directions
                    .as_ref()
                    .and_then(|d| d.get(*metric))
                    .copied()
                    .unwrap_or_default();
                ((*metric).to_owned(), rank(&filtered, metric, direction))
            }))
            .into_iter()
            .collect();
        let pairwise = compare_pairs(input.raw_results.as_deref(), &suts, &metrics, significance)?;
        let effects = (config.analyze_case_class_effects != Some(false))
            .then(|| case_class_effects(&filtered, &metrics, significance));
        let correlated = (config.compute_correlations != Some(false) && metrics.len() >= 2)
            .then(|| correlations(&filtered, &metrics));

        let best = rankings
            .iter()
            .filter_map(|(metric, ranking)| {
                ranking.first().map(|r| (metric.clone(), r.sut.clone()))
            })
            .collect();
        let case_classes: HashSet<Option<&str>> =
            filtered.iter().map(|a| a.case_class.as_deref()).collect();
        let summary = ExploratoryTotals {
            suts_analyzed: suts.len(),
            metrics_analyzed: metrics.len(),
            pairwise_comparisons_count: pairwise.len(),
            significant_differences: pairwise.iter().filter(|c| c.significant).count(),
            case_classes_analyzed: case_classes.len(),
            best_sut_per_metric: best,
        };
        let data = ExploratoryEvaluationSummary {
            version: VERSION.to_owned(),
            timestamp: clock.timestamp(),
            rankings,
            pairwise_comparisons: pairwise,
            case_class_effects: effects,
            metric_correlations: correlated,
            summary,
        };
        let metadata = OutputMetadata {
            input_source: input.source(),
            config: Some(json!(config)),
        };
        Ok(EvaluationOutput::new(
            "exploratory",
            VERSION,
            clock,
            data,
            metadata,
        ))
    }

    /// Summarise an output.
    pub fn summarize_typed(
        &self,
        output: &EvaluationOutput<ExploratoryEvaluationSummary>,
    ) -> EvaluationSummary {
        summary_counts(&output.data.summary)
    }

    /// [`Self::evaluate_typed`] with the configuration echoed as `raw` wrote it.
    pub(super) fn evaluate_echoing(
        &self,
        raw: &Value,
        input: &EvaluationContext,
        clock: &dyn Clock,
    ) -> Result<EvaluationOutput<Value>, EvaluatorError> {
        let config = shaped("configuration", raw)?;
        let mut output = self.evaluate_typed(&config, input, clock)?.into_json()?;
        if let Some(metadata) = output.metadata.as_mut() {
            metadata.config = Some(raw.clone());
        }
        Ok(output)
    }
}

impl Evaluator for ExploratoryEvaluator {
    fn evaluation_type(&self) -> &str {
        "exploratory"
    }

    fn validate_config(&self, config: &Value) -> ValidationResult {
        Self::validate_json(config)
    }

    fn evaluate(
        &self,
        config: &Value,
        input: &Value,
        clock: &dyn Clock,
    ) -> Result<EvaluationOutput<Value>, EvaluatorError> {
        self.evaluate_echoing(config, &shaped("input", input)?, clock)
    }

    fn summarize(
        &self,
        output: &EvaluationOutput<Value>,
    ) -> Result<EvaluationSummary, EvaluatorError> {
        Ok(summary_counts(&field(output, "summary")?))
    }
}
