//! The canonical data types. Their JSON form is the cross-language interchange format described in `spec/README.md`.

use indexmap::IndexMap;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Role of a system under test in an evaluation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "lowercase")]
#[cfg_attr(
    feature = "wasm",
    derive(tsify::Tsify),
    tsify(hashmap_as_object, missing_as_null)
)]
pub enum SutRole {
    Primary,
    Baseline,
    Oracle,
}

/// Registration metadata of a system under test.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(
    feature = "wasm",
    derive(tsify::Tsify),
    tsify(hashmap_as_object, missing_as_null)
)]
pub struct SutRegistration {
    pub id: String,
    pub name: String,
    pub version: String,
    pub role: SutRole,
    #[serde(default)]
    pub config: crate::json::JsonObject,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

/// Reference to an external artefact.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[cfg_attr(
    feature = "wasm",
    derive(tsify::Tsify),
    tsify(hashmap_as_object, missing_as_null)
)]
pub struct ArtefactReference {
    /// One of `graph`, `path-set`, `subgraph`, `embedding` or `other`.
    #[serde(rename = "type")]
    pub kind: String,
    pub uri: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hash: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub metadata: Option<crate::json::JsonObject>,
}

/// A single evaluation case.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(
    feature = "wasm",
    derive(tsify::Tsify),
    tsify(hashmap_as_object, missing_as_null)
)]
pub struct EvaluationCase {
    pub case_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub case_class: Option<String>,
    /// `summary` and `artefacts`, or whatever the case declares.
    #[serde(default)]
    pub inputs: Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expected_output: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tags: Option<Vec<String>>,
}

/// Category of an evaluation failure.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(
    feature = "wasm",
    derive(tsify::Tsify),
    tsify(hashmap_as_object, missing_as_null)
)]
pub enum FailureType {
    NoOutput,
    InvalidStructure,
    ConstraintViolation,
    Exception,
    OracleMismatch,
    Timeout,
}

/// Run identity and context.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(
    feature = "wasm",
    derive(tsify::Tsify),
    tsify(hashmap_as_object, missing_as_null)
)]
pub struct RunContext {
    pub run_id: String,
    pub sut: String,
    pub sut_role: SutRole,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sut_version: Option<String>,
    pub case_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub case_class: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub config: Option<crate::json::JsonObject>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub seed: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub repetition: Option<f64>,
}

/// Correctness assessment. `matches_expected` is always serialised, `null` without an oracle.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(
    feature = "wasm",
    derive(tsify::Tsify),
    tsify(hashmap_as_object, missing_as_null)
)]
pub struct CorrectnessResult {
    pub expected_exists: bool,
    pub produced_output: bool,
    pub valid: bool,
    pub matches_expected: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub failure_type: Option<FailureType>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub notes: Option<Vec<String>>,
}

/// A ranked item of a ranking task.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(
    feature = "wasm",
    derive(tsify::Tsify),
    tsify(hashmap_as_object, missing_as_null)
)]
pub struct RankedItem {
    pub item_id: String,
    pub score: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub metadata: Option<crate::json::JsonObject>,
}

/// Output artefacts and summaries.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[cfg_attr(
    feature = "wasm",
    derive(tsify::Tsify),
    tsify(hashmap_as_object, missing_as_null)
)]
pub struct ResultOutputs {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub summary: Option<crate::json::JsonObject>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub labels: Option<crate::json::JsonObject>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ranking: Option<Vec<RankedItem>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub artefacts: Option<Vec<ArtefactReference>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub extra: Option<crate::json::JsonObject>,
}

/// `JSON.stringify` writes a non-finite metric as `null`; read it back as NaN so that a 2.x file still loads.
fn numbers_or_nan<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<IndexMap<String, f64>, D::Error> {
    let values = IndexMap::<String, Option<f64>>::deserialize(deserializer)?;
    Ok(values
        .into_iter()
        .map(|(name, value)| (name, value.unwrap_or(f64::NAN)))
        .collect())
}

fn optional_numbers_or_nan<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<IndexMap<String, f64>>, D::Error> {
    numbers_or_nan(deserializer).map(Some)
}

/// Numeric metrics of a run.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[cfg_attr(
    feature = "wasm",
    derive(tsify::Tsify),
    tsify(hashmap_as_object, missing_as_null)
)]
pub struct ResultMetrics {
    #[serde(default, deserialize_with = "numbers_or_nan")]
    pub numeric: crate::json::Numbers,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "optional_numbers_or_nan"
    )]
    pub extra: Option<crate::json::Numbers>,
    /// Scenario-specific properties beside `numeric` and `extra`.
    #[serde(flatten)]
    pub other: crate::json::JsonObject,
}

/// Provenance for reproducibility.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(
    feature = "wasm",
    derive(tsify::Tsify),
    tsify(hashmap_as_object, missing_as_null)
)]
pub struct Provenance {
    /// `platform` and `arch`, plus language-specific entries.
    #[serde(default)]
    pub runtime: crate::json::Texts,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub git_commit: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dirty: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dependency_lock_hash: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parent_run_ids: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timestamp: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub execution_time_ms: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub peak_memory_bytes: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub final_memory_bytes: Option<f64>,
}

/// The canonical evaluation result.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[cfg_attr(
    feature = "wasm",
    derive(tsify::Tsify),
    tsify(hashmap_as_object, missing_as_null)
)]
pub struct EvaluationResult {
    pub run: RunContext,
    pub correctness: CorrectnessResult,
    pub outputs: ResultOutputs,
    pub metrics: ResultMetrics,
    pub provenance: Provenance,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// A batch of evaluation results, the content of a results file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "wasm",
    derive(tsify::Tsify),
    tsify(hashmap_as_object, missing_as_null)
)]
pub struct ResultBatch {
    pub version: String,
    pub timestamp: String,
    pub results: Vec<EvaluationResult>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub metadata: Option<crate::json::JsonObject>,
}
