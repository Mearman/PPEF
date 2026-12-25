//! What every evaluator takes and gives.

use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::Value;

use super::schema::ConfigError;
use crate::aggregation::AggregatedResult;
use crate::executor::platform::Clock;
use crate::host::HostError;
use crate::statistical::StatisticalError;
use crate::types::EvaluationResult;

/// Why an evaluation could not be made.
#[derive(Debug, Clone, thiserror::Error)]
pub enum EvaluatorError {
    #[error(
        "Claims are decided from paired observations: provide rawResults (a results file, not an aggregates file)"
    )]
    ClaimsNeedRawResults,
    #[error(
        "Pairwise comparisons are paired by case: provide rawResults (a results file, not an aggregates file)"
    )]
    ComparisonsNeedRawResults,
    #[error("Robustness evaluation requires raw results, but none found")]
    RobustnessNeedsRawResults,
    #[error("Threshold criterion must have threshold property")]
    MissingThreshold,
    #[error("Baseline criterion must have baseline property")]
    MissingBaseline,
    #[error("Target-range criterion must have targetRange property")]
    MissingTargetRange,
    #[error(transparent)]
    Statistical(#[from] StatisticalError),
    #[error(transparent)]
    Config(#[from] ConfigError),
    #[error("Unsupported evaluator type: {0}")]
    UnsupportedType(String),
    #[error("Evaluator not found for type: {0}")]
    NotFound(String),
    /// A JSON value given to the [`Evaluator`] trait does not have the shape the evaluator reads.
    #[error("Invalid evaluator {what}: {message}")]
    Shape { what: &'static str, message: String },
    /// An error raised by a host-language evaluator.
    #[error(transparent)]
    Host(#[from] HostError),
}

pub(super) fn shaped<T: DeserializeOwned>(
    what: &'static str,
    value: &Value,
) -> Result<T, EvaluatorError> {
    T::deserialize(value).map_err(|error| EvaluatorError::Shape {
        what,
        message: error.to_string(),
    })
}

/// Result of validating an evaluator configuration.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "wasm",
    derive(tsify::Tsify),
    tsify(hashmap_as_object, missing_as_null)
)]
pub struct ValidationResult {
    pub valid: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub errors: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub warnings: Option<Vec<String>>,
}

impl ValidationResult {
    pub(super) fn new(errors: Vec<String>, warnings: Vec<String>) -> Self {
        Self {
            valid: errors.is_empty(),
            errors: (!errors.is_empty()).then_some(errors),
            warnings: (!warnings.is_empty()).then_some(warnings),
        }
    }
}

/// Where an output came from.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(
    feature = "wasm",
    derive(tsify::Tsify),
    tsify(hashmap_as_object, missing_as_null)
)]
pub struct OutputMetadata {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input_source: Option<String>,
    /// The configuration used.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub config: Option<Value>,
}

/// The envelope of every evaluator's output.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EvaluationOutput<T> {
    #[serde(rename = "type")]
    pub evaluation_type: String,
    pub version: String,
    pub timestamp: String,
    pub data: T,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub metadata: Option<OutputMetadata>,
}

impl<T: Serialize> EvaluationOutput<T> {
    pub(super) fn new(
        evaluation_type: &str,
        version: &str,
        clock: &dyn Clock,
        data: T,
        metadata: OutputMetadata,
    ) -> Self {
        Self {
            evaluation_type: evaluation_type.to_owned(),
            version: version.to_owned(),
            timestamp: clock.timestamp(),
            data,
            metadata: Some(metadata),
        }
    }

    /// The same output with its data as a JSON value; non-finite numbers become `null`.
    ///
    /// # Errors
    /// Returns the serialisation error of the data.
    pub fn into_json(self) -> Result<EvaluationOutput<Value>, EvaluatorError> {
        let data = serde_json::to_value(self.data).map_err(|error| EvaluatorError::Shape {
            what: "output",
            message: error.to_string(),
        })?;
        Ok(EvaluationOutput {
            evaluation_type: self.evaluation_type,
            version: self.version,
            timestamp: self.timestamp,
            data,
            metadata: self.metadata,
        })
    }
}

/// Counts that describe an evaluation in a few lines.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(
    feature = "wasm",
    derive(tsify::Tsify),
    tsify(hashmap_as_object, missing_as_null)
)]
pub struct EvaluationSummary {
    pub total: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub passed: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub failed: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub inconclusive: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pass_rate: Option<f64>,
    /// Further numbers or strings.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub additional: Option<crate::json::Table<Value>>,
}

/// What evaluators of aggregates work on. In JSON: `aggregates`, `rawResults` and `metadata.source`.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(
    feature = "wasm",
    derive(tsify::Tsify),
    tsify(hashmap_as_object, missing_as_null)
)]
pub struct EvaluationContext {
    #[serde(default)]
    pub aggregates: Vec<AggregatedResult>,
    #[serde(default)]
    pub raw_results: Option<Vec<EvaluationResult>>,
    #[serde(default)]
    pub metadata: Option<ContextMetadata>,
}

/// Facts about an [`EvaluationContext`].
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[cfg_attr(
    feature = "wasm",
    derive(tsify::Tsify),
    tsify(hashmap_as_object, missing_as_null)
)]
pub struct ContextMetadata {
    #[serde(default)]
    pub source: Option<String>,
}

impl EvaluationContext {
    pub(super) fn source(&self) -> Option<String> {
        self.metadata.as_ref().and_then(|m| m.source.clone())
    }
}

/// An evaluator over JSON values: the form the registry holds and host languages implement.
///
/// The claims, metrics and exploratory built-ins read `input` as an [`EvaluationContext`]; the robustness built-in reads an array of results.
pub trait Evaluator {
    /// The identifier the evaluator is registered under.
    fn evaluation_type(&self) -> &str;

    /// Check a configuration before evaluation.
    fn validate_config(&self, config: &Value) -> ValidationResult;

    /// Evaluate `input`, stamping the output with `clock`.
    ///
    /// # Errors
    /// When the values do not have the evaluator's shape or the evaluation cannot be made.
    fn evaluate(
        &self,
        config: &Value,
        input: &Value,
        clock: &dyn Clock,
    ) -> Result<EvaluationOutput<Value>, EvaluatorError>;

    /// Summarise an output of this evaluator.
    ///
    /// # Errors
    /// When the output does not have the evaluator's shape.
    fn summarize(
        &self,
        output: &EvaluationOutput<Value>,
    ) -> Result<EvaluationSummary, EvaluatorError>;
}

/// Read a JSON field of an output's data.
pub(super) fn field<T: DeserializeOwned>(
    output: &EvaluationOutput<Value>,
    name: &str,
) -> Result<T, EvaluatorError> {
    shaped("output", output.data.get(name).unwrap_or(&Value::Null))
}

/// JavaScript truthiness, for configurations checked before they are typed.
pub(super) fn truthy(value: Option<&Value>) -> bool {
    match value {
        None | Some(Value::Null) => false,
        Some(Value::Bool(flag)) => *flag,
        Some(Value::Number(number)) => number.as_f64().is_some_and(|n| n != 0.0),
        Some(Value::String(text)) => !text.is_empty(),
        Some(Value::Array(_) | Value::Object(_)) => true,
    }
}
