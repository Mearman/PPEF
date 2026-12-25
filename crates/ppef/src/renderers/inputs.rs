//! The parts of each evaluator's output that rendering reads. Each type deserialises from the evaluator's full JSON output and ignores the rest.

use serde::{Deserialize, Deserializer, Serialize};

/// Status of a claim evaluation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "lowercase")]
#[cfg_attr(
    feature = "wasm",
    derive(tsify::Tsify),
    tsify(hashmap_as_object, missing_as_null)
)]
pub enum ClaimStatus {
    Satisfied,
    Violated,
    Inconclusive,
    /// The runs that would adjudicate the claim have not been made.
    Pending,
}

/// The described claim.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(
    feature = "wasm",
    derive(tsify::Tsify),
    tsify(hashmap_as_object, missing_as_null)
)]
pub struct ClaimDescription {
    pub claim_id: String,
    pub description: String,
    pub pairing: Option<String>,
    pub pairing_rationale: Option<String>,
}

/// Evidence shown for a claim.
#[derive(Debug, Clone, Copy, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(
    feature = "wasm",
    derive(tsify::Tsify),
    tsify(hashmap_as_object, missing_as_null)
)]
pub struct ClaimEvidenceRow {
    pub delta: Option<f64>,
    pub adjusted_p_value: Option<f64>,
}

/// One claim evaluation.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[cfg_attr(
    feature = "wasm",
    derive(tsify::Tsify),
    tsify(hashmap_as_object, missing_as_null)
)]
pub struct ClaimRow {
    pub claim: ClaimDescription,
    pub status: ClaimStatus,
    pub evidence: Option<ClaimEvidenceRow>,
}

#[derive(Debug, Deserialize)]
pub(super) struct ClaimsData {
    pub evaluations: Vec<ClaimRow>,
}

/// Robustness measures of one result.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(
    feature = "wasm",
    derive(tsify::Tsify),
    tsify(hashmap_as_object, missing_as_null)
)]
pub struct RobustnessMeasures {
    pub variance_under_perturbation: Option<f64>,
    pub std_under_perturbation: Option<f64>,
    pub coefficient_of_variation: Option<f64>,
}

/// One robustness result.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(
    feature = "wasm",
    derive(tsify::Tsify),
    tsify(hashmap_as_object, missing_as_null)
)]
pub struct RobustnessRow {
    pub sut: String,
    pub perturbation: String,
    pub metric: String,
    pub robustness: RobustnessMeasures,
    pub baseline_value: Option<f64>,
}

/// What was analysed.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[cfg_attr(
    feature = "wasm",
    derive(tsify::Tsify),
    tsify(hashmap_as_object, missing_as_null)
)]
pub struct RobustnessConfigSummary {
    pub perturbations: Vec<String>,
    pub metrics: Vec<String>,
}

/// Data of a robustness evaluation.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[cfg_attr(
    feature = "wasm",
    derive(tsify::Tsify),
    tsify(hashmap_as_object, missing_as_null)
)]
pub struct RobustnessData {
    pub results: Vec<RobustnessRow>,
    pub config: RobustnessConfigSummary,
}

/// The evaluated criterion.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(
    feature = "wasm",
    derive(tsify::Tsify),
    tsify(hashmap_as_object, missing_as_null)
)]
pub struct CriterionRow {
    pub criterion_id: String,
    #[serde(rename = "type")]
    pub kind: String,
}

/// Distinguishes an absent bound (infinite) from a `null` one (not finite, shown as `--`).
fn present<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<Option<f64>>, D::Error> {
    Option::<f64>::deserialize(deserializer).map(Some)
}

/// A target range; an outer `None` is an absent bound, an inner `None` a `null` one.
#[derive(Debug, Clone, Copy, Default, PartialEq, Deserialize)]
#[cfg_attr(
    feature = "wasm",
    derive(tsify::Tsify),
    tsify(hashmap_as_object, missing_as_null)
)]
pub struct TargetRangeRow {
    #[serde(default, deserialize_with = "present")]
    pub min: Option<Option<f64>>,
    #[serde(default, deserialize_with = "present")]
    pub max: Option<Option<f64>>,
}

/// What a criterion expected.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(
    feature = "wasm",
    derive(tsify::Tsify),
    tsify(hashmap_as_object, missing_as_null)
)]
pub struct ExpectedValue {
    #[serde(rename = "type")]
    pub kind: String,
    pub threshold: Option<f64>,
    pub baseline_value: Option<f64>,
    pub target_range: Option<TargetRangeRow>,
}

/// An observed value of one SUT.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[cfg_attr(
    feature = "wasm",
    derive(tsify::Tsify),
    tsify(hashmap_as_object, missing_as_null)
)]
pub struct ObservedValue {
    pub sut: String,
    pub value: Option<f64>,
}

/// One criterion result.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[cfg_attr(
    feature = "wasm",
    derive(tsify::Tsify),
    tsify(hashmap_as_object, missing_as_null)
)]
pub struct MetricsResultRow {
    pub criterion: CriterionRow,
    /// `pass`, `fail` or `inconclusive`.
    pub status: String,
    pub observed: Vec<ObservedValue>,
    pub expected: ExpectedValue,
}

/// Totals of a metrics evaluation.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(
    feature = "wasm",
    derive(tsify::Tsify),
    tsify(hashmap_as_object, missing_as_null)
)]
pub struct MetricsTotals {
    pub total: f64,
    pub passed: f64,
    pub pass_rate: Option<f64>,
}

/// Data of a metrics evaluation.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[cfg_attr(
    feature = "wasm",
    derive(tsify::Tsify),
    tsify(hashmap_as_object, missing_as_null)
)]
pub struct MetricsData {
    pub results: Vec<MetricsResultRow>,
    pub summary: MetricsTotals,
}

/// A SUT's ranking for a metric.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[cfg_attr(
    feature = "wasm",
    derive(tsify::Tsify),
    tsify(hashmap_as_object, missing_as_null)
)]
pub struct RankingRow {
    pub sut: String,
    pub mean: Option<f64>,
    pub median: Option<f64>,
    pub std: Option<f64>,
    pub rank: f64,
    pub n: f64,
}

/// A pairwise comparison.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(
    feature = "wasm",
    derive(tsify::Tsify),
    tsify(hashmap_as_object, missing_as_null)
)]
pub struct PairwiseRow {
    pub sut_a: String,
    pub sut_b: String,
    pub metric: String,
    pub delta: Option<f64>,
    pub p_value: Option<f64>,
    pub effect_size: Option<f64>,
    pub significant: bool,
}

/// A case-class effect.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(
    feature = "wasm",
    derive(tsify::Tsify),
    tsify(hashmap_as_object, missing_as_null)
)]
pub struct CaseClassEffectRow {
    pub case_class: String,
    pub sut: String,
    pub metric: String,
    pub deviation_from_mean: Option<f64>,
    pub percentage_deviation: Option<f64>,
    pub significant: bool,
}

/// A correlation of two metrics.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(
    feature = "wasm",
    derive(tsify::Tsify),
    tsify(hashmap_as_object, missing_as_null)
)]
pub struct CorrelationRow {
    pub metric_a: String,
    pub metric_b: String,
    pub pearson_r: Option<f64>,
    pub spearman_rho: Option<f64>,
    pub interpretation: String,
}

/// Data of an exploratory evaluation.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(
    feature = "wasm",
    derive(tsify::Tsify),
    tsify(hashmap_as_object, missing_as_null)
)]
pub struct ExploratoryData {
    pub rankings: crate::json::Table<Vec<RankingRow>>,
    pub pairwise_comparisons: Vec<PairwiseRow>,
    pub case_class_effects: Option<Vec<CaseClassEffectRow>>,
    pub metric_correlations: Option<Vec<CorrelationRow>>,
}
