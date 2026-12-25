//! Evaluates aggregated metrics against threshold, baseline and target-range criteria.

use indexmap::IndexMap;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::types::{
    EvaluationContext, EvaluationOutput, EvaluationSummary, Evaluator, EvaluatorError,
    OutputMetadata, ValidationResult, field, shaped, truthy,
};
use crate::aggregation::AggregatedResult;
use crate::executor::platform::Clock;
use crate::json::to_string;
use crate::statistical::ecmascript;

const VERSION: &str = "1.0.0";

/// Tolerance of the `eq` operator.
const EQUALITY_TOLERANCE: f64 = 0.0001;

const OPERATORS: [&str; 5] = ["gt", "gte", "lt", "lte", "eq"];

/// Kind of criterion.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "kebab-case")]
#[cfg_attr(
    feature = "wasm",
    derive(tsify::Tsify),
    tsify(hashmap_as_object, missing_as_null)
)]
pub enum MetricsCriterionType {
    #[default]
    Threshold,
    Baseline,
    TargetRange,
}

/// A comparison operator.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "lowercase")]
#[cfg_attr(
    feature = "wasm",
    derive(tsify::Tsify),
    tsify(hashmap_as_object, missing_as_null)
)]
pub enum ComparisonOperator {
    Gt,
    Gte,
    Lt,
    Lte,
    Eq,
    /// Not one of the operators; nothing satisfies it.
    Unknown,
}

impl<'de> Deserialize<'de> for ComparisonOperator {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(match String::deserialize(deserializer)?.as_str() {
            "gt" => Self::Gt,
            "gte" => Self::Gte,
            "lt" => Self::Lt,
            "lte" => Self::Lte,
            "eq" => Self::Eq,
            _ => Self::Unknown,
        })
    }
}

impl ComparisonOperator {
    fn holds(self, value: f64, threshold: f64) -> bool {
        match self {
            Self::Gt => value > threshold,
            Self::Gte => value >= threshold,
            Self::Lt => value < threshold,
            Self::Lte => value <= threshold,
            Self::Eq => (value - threshold).abs() < EQUALITY_TOLERANCE,
            Self::Unknown => false,
        }
    }
}

/// The operator and value of a threshold criterion.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[cfg_attr(
    feature = "wasm",
    derive(tsify::Tsify),
    tsify(hashmap_as_object, missing_as_null)
)]
pub struct ThresholdRule {
    pub operator: ComparisonOperator,
    pub value: f64,
}

/// The baseline SUT of a baseline criterion and how to compare with it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[cfg_attr(
    feature = "wasm",
    derive(tsify::Tsify),
    tsify(hashmap_as_object, missing_as_null)
)]
pub struct BaselineRule {
    pub sut: String,
    pub operator: ComparisonOperator,
}

/// The bounds of a target-range criterion; inclusive unless stated.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default, rename_all = "camelCase")]
#[cfg_attr(
    feature = "wasm",
    derive(tsify::Tsify),
    tsify(hashmap_as_object, missing_as_null)
)]
pub struct TargetRange {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min_inclusive: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_inclusive: Option<bool>,
}

/// A case class filter; accepted and echoed, not applied to aggregates.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default, rename_all = "camelCase")]
#[cfg_attr(
    feature = "wasm",
    derive(tsify::Tsify),
    tsify(hashmap_as_object, missing_as_null)
)]
pub struct CaseClassConstraint {
    /// A string or an array of strings.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub case_class: Option<Value>,
}

/// One criterion.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default, rename_all = "camelCase")]
#[cfg_attr(
    feature = "wasm",
    derive(tsify::Tsify),
    tsify(hashmap_as_object, missing_as_null)
)]
pub struct MetricsCriterion {
    pub criterion_id: String,
    pub description: String,
    #[serde(rename = "type")]
    pub kind: MetricsCriterionType,
    pub metric: String,
    /// A SUT identifier, or `*` for all SUTs, which must then all pass.
    pub sut: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub threshold: Option<ThresholdRule>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub baseline: Option<BaselineRule>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target_range: Option<TargetRange>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scope_constraints: Option<CaseClassConstraint>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tags: Option<Vec<String>>,
}

/// Configuration of the metrics evaluator.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
#[cfg_attr(
    feature = "wasm",
    derive(tsify::Tsify),
    tsify(hashmap_as_object, missing_as_null)
)]
pub struct MetricsEvaluatorConfig {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub options: Option<crate::json::JsonObject>,
    pub criteria: Vec<MetricsCriterion>,
}

/// Outcome of a criterion.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "lowercase")]
#[cfg_attr(
    feature = "wasm",
    derive(tsify::Tsify),
    tsify(hashmap_as_object, missing_as_null)
)]
pub enum CriterionStatus {
    Pass,
    Fail,
    Inconclusive,
}

/// The observed mean of one aggregate.
#[derive(Debug, Clone, PartialEq, Serialize, schemars::JsonSchema)]
#[cfg_attr(
    feature = "wasm",
    derive(tsify::Tsify),
    tsify(hashmap_as_object, missing_as_null)
)]
pub struct ObservedMetric {
    pub sut: String,
    pub value: f64,
}

/// What a criterion expected.
#[derive(Debug, Clone, PartialEq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(
    feature = "wasm",
    derive(tsify::Tsify),
    tsify(hashmap_as_object, missing_as_null)
)]
pub struct ExpectedOutcome {
    #[serde(rename = "type")]
    pub kind: MetricsCriterionType,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub threshold: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub baseline_value: Option<f64>,
    /// Only `min` and `max` are set.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target_range: Option<TargetRange>,
}

/// Result of one criterion.
#[derive(Debug, Clone, PartialEq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(
    feature = "wasm",
    derive(tsify::Tsify),
    tsify(hashmap_as_object, missing_as_null)
)]
pub struct MetricsCriterionResult {
    pub criterion: MetricsCriterion,
    pub status: CriterionStatus,
    pub observed: Vec<ObservedMetric>,
    pub expected: ExpectedOutcome,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub inconclusive_reason: Option<String>,
}

/// Counts over all criteria.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(
    feature = "wasm",
    derive(tsify::Tsify),
    tsify(hashmap_as_object, missing_as_null)
)]
pub struct MetricsSummaryTotals {
    pub total: usize,
    pub passed: usize,
    pub failed: usize,
    pub inconclusive: usize,
    pub pass_rate: f64,
    /// Fraction of the criteria observing each SUT that passed, in ECMAScript property order.
    pub pass_rate_by_sut: crate::json::Numbers,
}

/// Data of a metrics evaluation.
#[derive(Debug, Clone, PartialEq, Serialize, schemars::JsonSchema)]
#[cfg_attr(
    feature = "wasm",
    derive(tsify::Tsify),
    tsify(hashmap_as_object, missing_as_null)
)]
pub struct MetricsEvaluationSummary {
    pub version: String,
    pub timestamp: String,
    pub results: Vec<MetricsCriterionResult>,
    pub summary: MetricsSummaryTotals,
}

/// The mean of a metric of an aggregate. A NaN mean is how a `null` in an aggregates file reads, and counts as absent.
fn mean_of(aggregate: &AggregatedResult, metric: &str) -> Option<f64> {
    aggregate
        .metrics
        .get(metric)
        .map(|stats| stats.mean)
        .filter(|mean| !mean.is_nan())
}

fn pass_when(passed: bool) -> CriterionStatus {
    if passed {
        CriterionStatus::Pass
    } else {
        CriterionStatus::Fail
    }
}

fn evaluate_criterion(
    criterion: &MetricsCriterion,
    aggregates: &[AggregatedResult],
) -> Result<MetricsCriterionResult, EvaluatorError> {
    let mut result = MetricsCriterionResult {
        criterion: criterion.clone(),
        status: CriterionStatus::Inconclusive,
        observed: Vec::new(),
        expected: ExpectedOutcome {
            kind: criterion.kind,
            threshold: None,
            baseline_value: None,
            target_range: None,
        },
        inconclusive_reason: None,
    };
    let wildcard = criterion.sut == "*";
    let relevant: Vec<&AggregatedResult> = aggregates
        .iter()
        .filter(|a| wildcard || a.sut == criterion.sut)
        .collect();
    if relevant.is_empty() {
        result.inconclusive_reason =
            Some(format!("No aggregates found for SUT: {}", criterion.sut));
        return Ok(result);
    }
    result.observed = relevant
        .iter()
        .filter_map(|a| {
            mean_of(a, &criterion.metric).map(|value| ObservedMetric {
                sut: a.sut.clone(),
                value,
            })
        })
        .collect();
    if result.observed.is_empty() {
        result.inconclusive_reason = Some(format!(
            "Metric {} not found in aggregates",
            criterion.metric
        ));
        return Ok(result);
    }
    // A named SUT passes if any of its aggregates does; the wildcard requires every one.
    let judge = |observed: &[ObservedMetric], holds: &dyn Fn(f64) -> bool| {
        pass_when(if wildcard {
            observed.iter().all(|o| holds(o.value))
        } else {
            observed.iter().any(|o| holds(o.value))
        })
    };

    match criterion.kind {
        MetricsCriterionType::Threshold => {
            let rule = criterion
                .threshold
                .ok_or(EvaluatorError::MissingThreshold)?;
            result.status = judge(&result.observed, &|v| rule.operator.holds(v, rule.value));
            result.expected.threshold = Some(rule.value);
        }
        MetricsCriterionType::Baseline => {
            let rule = criterion
                .baseline
                .as_ref()
                .ok_or(EvaluatorError::MissingBaseline)?;
            let Some(baseline) = aggregates.iter().find(|a| a.sut == rule.sut) else {
                result.inconclusive_reason = Some(format!("Baseline SUT not found: {}", rule.sut));
                return Ok(result);
            };
            let Some(value) = mean_of(baseline, &criterion.metric) else {
                result.inconclusive_reason =
                    Some(format!("Baseline metric not found: {}", criterion.metric));
                return Ok(result);
            };
            result.status = pass_when(
                result
                    .observed
                    .iter()
                    .any(|o| o.sut != rule.sut && rule.operator.holds(o.value, value)),
            );
            result.expected.baseline_value = Some(value);
        }
        MetricsCriterionType::TargetRange => {
            let range = criterion
                .target_range
                .ok_or(EvaluatorError::MissingTargetRange)?;
            let min_inclusive = range.min_inclusive.unwrap_or(true);
            let max_inclusive = range.max_inclusive.unwrap_or(true);
            result.status = judge(&result.observed, &|v| {
                range
                    .min
                    .is_none_or(|min| if min_inclusive { v >= min } else { v > min })
                    && range
                        .max
                        .is_none_or(|max| if max_inclusive { v <= max } else { v < max })
            });
            result.expected.target_range = Some(TargetRange {
                min: range.min,
                max: range.max,
                ..TargetRange::default()
            });
        }
    }
    Ok(result)
}

fn totals(results: &[MetricsCriterionResult]) -> MetricsSummaryTotals {
    let count = |status| results.iter().filter(|r| r.status == status).count();
    let total = results.len();
    let passed = count(CriterionStatus::Pass);
    let mut by_sut: IndexMap<&str, (usize, usize)> = IndexMap::new();
    for result in results {
        for observed in &result.observed {
            let (passes, all) = by_sut.entry(&observed.sut).or_default();
            *passes += usize::from(result.status == CriterionStatus::Pass);
            *all += 1;
        }
    }
    MetricsSummaryTotals {
        total,
        passed,
        failed: count(CriterionStatus::Fail),
        inconclusive: count(CriterionStatus::Inconclusive),
        pass_rate: if total > 0 {
            passed as f64 / total as f64
        } else {
            0.0
        },
        pass_rate_by_sut: ecmascript::property_order(
            by_sut
                .into_iter()
                .map(|(sut, (passes, all))| (sut.to_owned(), passes as f64 / all as f64)),
        )
        .into_iter()
        .collect(),
    }
}

fn summary_counts(totals: &MetricsSummaryTotals) -> Result<EvaluationSummary, EvaluatorError> {
    let by_sut = to_string(&totals.pass_rate_by_sut).map_err(|error| EvaluatorError::Shape {
        what: "output",
        message: error.to_string(),
    })?;
    Ok(EvaluationSummary {
        total: totals.total,
        passed: Some(totals.passed),
        failed: Some(totals.failed),
        inconclusive: Some(totals.inconclusive),
        pass_rate: Some(totals.pass_rate),
        additional: Some(IndexMap::from([(
            "passRateBySut".to_owned(),
            Value::String(by_sut),
        )])),
    })
}

fn operator_valid(rule: &Value) -> bool {
    rule.get("operator")
        .and_then(Value::as_str)
        .is_some_and(|o| OPERATORS.contains(&o))
}

fn validate_criterion(criterion: &Value, prefix: &str, errors: &mut Vec<String>) {
    let mut fail = |message: &str| errors.push(format!("{prefix}: {message}"));
    let text = |value: &Value, key: &str| {
        value
            .get(key)
            .and_then(Value::as_str)
            .is_some_and(|s| !s.is_empty())
    };
    for key in ["criterionId", "description", "metric", "sut"] {
        if !text(criterion, key) {
            fail(&format!("{key} is required"));
        }
    }
    let block = |key: &str| criterion.get(key).filter(|v| truthy(Some(v)));
    match criterion.get("type").and_then(Value::as_str) {
        Some("threshold") => match block("threshold") {
            None => fail("threshold required for threshold type"),
            Some(rule) => {
                if !operator_valid(rule) {
                    fail("threshold.operator must be valid");
                }
                if !rule.get("value").is_some_and(Value::is_number) {
                    fail("threshold.value must be a number");
                }
            }
        },
        Some("baseline") => match block("baseline") {
            None => fail("baseline required for baseline type"),
            Some(rule) => {
                if !text(rule, "sut") {
                    fail("baseline.sut is required");
                }
                if !operator_valid(rule) {
                    fail("baseline.operator must be valid");
                }
            }
        },
        Some("target-range") => match block("targetRange") {
            None => fail("targetRange required for target-range type"),
            Some(range) => {
                let (min, max) = (range.get("min"), range.get("max"));
                if min.is_none() && max.is_none() {
                    fail("targetRange must have min or max");
                }
                if let (Some(min), Some(max)) = (min, max)
                    && min.as_f64() > max.as_f64()
                {
                    fail("targetRange.min must be <= targetRange.max");
                }
            }
        },
        _ => {}
    }
}

/// Evaluates metrics against criteria.
#[derive(Debug, Clone, Copy, Default)]
pub struct MetricsEvaluator;

impl MetricsEvaluator {
    /// Validate a configuration in its JSON form, as written by a user.
    pub fn validate_json(config: &Value) -> ValidationResult {
        let mut errors = Vec::new();
        let mut warnings = Vec::new();
        match config.get("criteria").and_then(Value::as_array) {
            None => errors.push("criteria must be an array".to_owned()),
            Some(criteria) if criteria.is_empty() => warnings
                .push("No criteria provided - evaluation will produce empty results".to_owned()),
            Some(criteria) => {
                for (index, criterion) in criteria.iter().enumerate() {
                    validate_criterion(criterion, &format!("Criterion[{index}]"), &mut errors);
                }
            }
        }
        ValidationResult::new(errors, warnings)
    }

    /// Validate a typed configuration.
    pub fn validate(&self, config: &MetricsEvaluatorConfig) -> ValidationResult {
        Self::validate_json(&json!(config))
    }

    /// Evaluate the criteria against the context's aggregates.
    ///
    /// # Errors
    /// When a criterion lacks the block its type requires.
    pub fn evaluate_typed(
        &self,
        config: &MetricsEvaluatorConfig,
        input: &EvaluationContext,
        clock: &dyn Clock,
    ) -> Result<EvaluationOutput<MetricsEvaluationSummary>, EvaluatorError> {
        let results = config
            .criteria
            .iter()
            .map(|criterion| evaluate_criterion(criterion, &input.aggregates))
            .collect::<Result<Vec<_>, _>>()?;
        let summary = totals(&results);
        let data = MetricsEvaluationSummary {
            version: VERSION.to_owned(),
            timestamp: clock.timestamp(),
            results,
            summary,
        };
        let metadata = OutputMetadata {
            input_source: input.source(),
            config: Some(json!(config)),
        };
        Ok(EvaluationOutput::new(
            "metrics", VERSION, clock, data, metadata,
        ))
    }

    /// Summarise an output.
    ///
    /// # Errors
    /// When the per-SUT rates cannot be serialised.
    pub fn summarize_typed(
        &self,
        output: &EvaluationOutput<MetricsEvaluationSummary>,
    ) -> Result<EvaluationSummary, EvaluatorError> {
        summary_counts(&output.data.summary)
    }

    /// [`Self::evaluate_typed`] with the criteria and configuration echoed as `raw` wrote them.
    pub(super) fn evaluate_echoing(
        &self,
        raw: &Value,
        input: &EvaluationContext,
        clock: &dyn Clock,
    ) -> Result<EvaluationOutput<Value>, EvaluatorError> {
        let config: MetricsEvaluatorConfig = shaped("configuration", raw)?;
        let mut output = self.evaluate_typed(&config, input, clock)?.into_json()?;
        if let Some(results) = output.data.get_mut("results").and_then(Value::as_array_mut) {
            let criteria = raw.get("criteria").and_then(Value::as_array);
            for (result, criterion) in results.iter_mut().zip(criteria.into_iter().flatten()) {
                result["criterion"] = criterion.clone();
            }
        }
        if let Some(metadata) = output.metadata.as_mut() {
            metadata.config = Some(raw.clone());
        }
        Ok(output)
    }
}

impl Evaluator for MetricsEvaluator {
    fn evaluation_type(&self) -> &str {
        "metrics"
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
        summary_counts(&field(output, "summary")?)
    }
}
