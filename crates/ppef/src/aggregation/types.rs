//! Aggregated results: the intermediate format between raw results and rendered output.
//!
//! JSON writes NaN and the infinities as `null`, so reading a `null` statistic back gives NaN.

use indexmap::IndexMap;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

use crate::types::SutRole;

fn number<'de, D: Deserializer<'de>>(deserializer: D) -> Result<f64, D::Error> {
    Ok(Option::<f64>::deserialize(deserializer)?.unwrap_or(f64::NAN))
}

fn optional_number<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<f64>, D::Error> {
    number(deserializer).map(Some)
}

fn optional_pair<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<[f64; 2]>, D::Error> {
    let pair = Option::<[Option<f64>; 2]>::deserialize(deserializer)?;
    Ok(pair.map(|values| values.map(|value| value.unwrap_or(f64::NAN))))
}

fn numbers<'de, D: Deserializer<'de>>(deserializer: D) -> Result<IndexMap<String, f64>, D::Error> {
    let map = IndexMap::<String, Option<f64>>::deserialize(deserializer)?;
    Ok(map
        .into_iter()
        .map(|(key, value)| (key, value.unwrap_or(f64::NAN)))
        .collect())
}

/// Summary statistics of a numeric metric.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[cfg_attr(
    feature = "wasm",
    derive(tsify::Tsify),
    tsify(hashmap_as_object, missing_as_null)
)]
pub struct SummaryStats {
    /// Number of observations.
    pub n: usize,
    /// Arithmetic mean.
    #[serde(deserialize_with = "number")]
    pub mean: f64,
    /// Median.
    #[serde(deserialize_with = "number")]
    pub median: f64,
    /// Minimum.
    #[serde(deserialize_with = "number")]
    pub min: f64,
    /// Maximum.
    #[serde(deserialize_with = "number")]
    pub max: f64,
    /// Sample standard deviation.
    #[serde(
        default,
        deserialize_with = "optional_number",
        skip_serializing_if = "Option::is_none"
    )]
    pub std: Option<f64>,
    /// 95% bias-corrected bootstrap interval of the mean, `[lower, upper]`.
    #[serde(
        default,
        deserialize_with = "optional_pair",
        skip_serializing_if = "Option::is_none"
    )]
    pub confidence95: Option<[f64; 2]>,
    /// Sum of the values.
    #[serde(
        default,
        deserialize_with = "optional_number",
        skip_serializing_if = "Option::is_none"
    )]
    pub sum: Option<f64>,
    /// 25th percentile.
    #[serde(
        default,
        deserialize_with = "optional_number",
        skip_serializing_if = "Option::is_none"
    )]
    pub p25: Option<f64>,
    /// 75th percentile.
    #[serde(
        default,
        deserialize_with = "optional_number",
        skip_serializing_if = "Option::is_none"
    )]
    pub p75: Option<f64>,
}

/// Comparison of a primary SUT with a baseline.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(
    feature = "wasm",
    derive(tsify::Tsify),
    tsify(hashmap_as_object, missing_as_null)
)]
pub struct ComparisonMetrics {
    /// Primary minus baseline, by metric.
    #[serde(deserialize_with = "numbers")]
    pub deltas: crate::json::Numbers,
    /// Primary over baseline, by metric.
    #[serde(deserialize_with = "numbers")]
    pub ratios: crate::json::Numbers,
    /// Fraction of cases where the primary beats the baseline.
    #[serde(
        default,
        deserialize_with = "optional_number",
        skip_serializing_if = "Option::is_none"
    )]
    pub better_rate: Option<f64>,
    /// Metric the test and effect size refer to.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tested_metric: Option<String>,
    /// Wilcoxon signed-rank statistic.
    #[serde(
        default,
        deserialize_with = "optional_number",
        skip_serializing_if = "Option::is_none"
    )]
    pub w_statistic: Option<f64>,
    /// p-value of the test.
    #[serde(
        default,
        deserialize_with = "optional_number",
        skip_serializing_if = "Option::is_none"
    )]
    pub p_value: Option<f64>,
    /// Cohen's d_z of the paired differences.
    #[serde(
        default,
        deserialize_with = "optional_number",
        skip_serializing_if = "Option::is_none"
    )]
    pub effect_size: Option<f64>,
}

/// Size of an aggregate.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(
    feature = "wasm",
    derive(tsify::Tsify),
    tsify(hashmap_as_object, missing_as_null)
)]
pub struct GroupSummary {
    /// Number of runs.
    pub run_count: usize,
    /// Number of distinct cases.
    pub case_count: usize,
    /// Hash of the configuration.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub config_hash: Option<String>,
}

/// Correctness rates of an aggregate.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(
    feature = "wasm",
    derive(tsify::Tsify),
    tsify(hashmap_as_object, missing_as_null)
)]
pub struct CorrectnessSummary {
    /// Fraction of runs with valid output.
    pub valid_rate: f64,
    /// Fraction of runs with any output.
    pub produced_output_rate: f64,
    /// Fraction of runs matching the expected output, when any run had one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub matches_expected_rate: Option<f64>,
    /// Counts by failure type.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub failure_breakdown: Option<crate::json::Numbers>,
}

/// Coverage of an aggregate.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(
    feature = "wasm",
    derive(tsify::Tsify),
    tsify(hashmap_as_object, missing_as_null)
)]
pub struct CoverageMetrics {
    /// Fraction of cases covered.
    pub case_coverage: f64,
    /// Fraction of runs that have each metric.
    pub metric_coverage: crate::json::Numbers,
    /// Cases without runs.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub missing_cases: Option<Vec<String>>,
}

/// Aggregate of one SUT, optionally of one case class.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(
    feature = "wasm",
    derive(tsify::Tsify),
    tsify(hashmap_as_object, missing_as_null)
)]
pub struct AggregatedResult {
    pub sut: String,
    pub sut_role: SutRole,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub case_class: Option<String>,
    pub group: GroupSummary,
    pub correctness: CorrectnessSummary,
    /// Summary statistics by metric.
    pub metrics: crate::json::Table<SummaryStats>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub coverage: Option<CoverageMetrics>,
    /// Comparisons by baseline SUT ID.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub comparisons: Option<crate::json::Table<ComparisonMetrics>>,
    /// Additional scalar metadata.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub metadata: Option<crate::json::Table<Value>>,
}

/// Totals of an aggregation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(
    feature = "wasm",
    derive(tsify::Tsify),
    tsify(hashmap_as_object, missing_as_null)
)]
pub struct AggregationMetadata {
    pub total_runs: usize,
    pub total_cases: usize,
    pub suts_included: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub case_classes_included: Option<Vec<String>>,
}

/// The content of an aggregates file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[cfg_attr(
    feature = "wasm",
    derive(tsify::Tsify),
    tsify(hashmap_as_object, missing_as_null)
)]
pub struct AggregationOutput {
    pub version: String,
    pub timestamp: String,
    pub aggregates: Vec<AggregatedResult>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub metadata: Option<AggregationMetadata>,
}
