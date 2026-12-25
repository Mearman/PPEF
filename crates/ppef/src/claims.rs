//! Claim types: testable assertions about a system under test, registered before the runs that adjudicate them.
//!
//! Each claim is decided by one rule, chosen by its `kind`: `interval` (the default), a bias-corrected bootstrap interval against a threshold; `point`, the measured value against a fixed reference; `documented`, a documented comparison with prior work. The computed kinds can be judged over several settings stated with the claim.

use serde::{Deserialize, Deserializer, Serialize, Serializer, de::Error};
use serde_json::Value;

pub use crate::renderers::ClaimStatus;
use crate::statistical::ConfidenceInterval;

/// Where a claim is expected to hold.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(
    feature = "wasm",
    derive(tsify::Tsify),
    tsify(hashmap_as_object, missing_as_null)
)]
pub enum ValidityScope {
    #[default]
    Global,
    CaseClass,
    ParameterRange,
    /// The claim depends on local graph structure.
    LocalStructure,
}

/// Asserted direction.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "lowercase")]
#[cfg_attr(
    feature = "wasm",
    derive(tsify::Tsify),
    tsify(hashmap_as_object, missing_as_null)
)]
pub enum ComparisonDirection {
    #[default]
    Greater,
    Less,
}

/// How the two sides of a comparison are related.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "lowercase")]
#[cfg_attr(
    feature = "wasm",
    derive(tsify::Tsify),
    tsify(hashmap_as_object, missing_as_null)
)]
pub enum Pairing {
    /// The two SUTs are matched case by case.
    #[default]
    Paired,
    /// Disjoint samples.
    Independent,
}

/// Selection of the runs a claim or setting covers.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(
    feature = "wasm",
    derive(tsify::Tsify),
    tsify(hashmap_as_object, missing_as_null)
)]
pub struct ScopeSelection {
    /// Allowed values (a primitive or an array of them) by key. The key `caseClass` matches the run's case class; every other key matches the run's configuration.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scope_constraints: Option<crate::json::JsonObject>,
    /// Inclusive `[minimum, maximum]` by configuration key.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parameter_ranges: Option<crate::json::Table<[f64; 2]>>,
}

/// One setting of a claim judged over several. It overrides the claim's SUT, baseline and selection keys that it names.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default, rename_all = "camelCase")]
#[cfg_attr(
    feature = "wasm",
    derive(tsify::Tsify),
    tsify(hashmap_as_object, missing_as_null)
)]
pub struct ClaimSetting {
    pub setting_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sut: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub baseline: Option<String>,
    #[serde(flatten)]
    pub selection: ScopeSelection,
}

/// Fields common to every claim.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default, rename_all = "camelCase")]
#[cfg_attr(
    feature = "wasm",
    derive(tsify::Tsify),
    tsify(hashmap_as_object, missing_as_null)
)]
pub struct ClaimBase {
    pub claim_id: String,
    pub description: String,
    pub scope: ValidityScope,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tags: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub citation: Option<String>,
}

/// Fields common to claims computed from runs.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default, rename_all = "camelCase")]
#[cfg_attr(
    feature = "wasm",
    derive(tsify::Tsify),
    tsify(hashmap_as_object, missing_as_null)
)]
pub struct MeasuredClaim {
    #[serde(flatten)]
    pub base: ClaimBase,
    #[serde(flatten)]
    pub selection: ScopeSelection,
    pub sut: String,
    pub metric: String,
    pub direction: ComparisonDirection,
    /// The claim is satisfied only if every setting is, violated only if every setting is, pending while any is, and otherwise inconclusive.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub settings: Option<Vec<ClaimSetting>>,
}

/// A claim decided by the interval rule: with a `baseline` it compares the two SUTs on the cases in scope, without one it is about the SUT's own values.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default, rename_all = "camelCase")]
#[cfg_attr(
    feature = "wasm",
    derive(tsify::Tsify),
    tsify(hashmap_as_object, missing_as_null)
)]
pub struct IntervalClaim {
    #[serde(flatten)]
    pub measured: MeasuredClaim,
    /// `interval` when stated.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub baseline: Option<String>,
    /// Value the interval must lie beyond (default 0).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub threshold: Option<f64>,
    /// The interval has confidence `1 - level` (default 0.05).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub significance_level: Option<f64>,
    /// Stricter level, reported beside the outcome without deciding it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub secondary_significance_level: Option<f64>,
    /// Benjamini-Hochberg family (default: the metric).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub family: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pairing: Option<Pairing>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pairing_rationale: Option<String>,
}

/// A point check of the measured mean against a fixed reference value.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default)]
#[cfg_attr(
    feature = "wasm",
    derive(tsify::Tsify),
    tsify(hashmap_as_object, missing_as_null)
)]
pub struct PointClaim {
    #[serde(flatten)]
    pub measured: MeasuredClaim,
    pub threshold: Option<f64>,
}

/// The outcome a documented comparison records.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "lowercase")]
#[cfg_attr(
    feature = "wasm",
    derive(tsify::Tsify),
    tsify(hashmap_as_object, missing_as_null)
)]
pub enum DocumentedOutcome {
    Satisfied,
    Violated,
    Inconclusive,
}

impl From<DocumentedOutcome> for ClaimStatus {
    fn from(outcome: DocumentedOutcome) -> Self {
        match outcome {
            DocumentedOutcome::Satisfied => Self::Satisfied,
            DocumentedOutcome::Violated => Self::Violated,
            DocumentedOutcome::Inconclusive => Self::Inconclusive,
        }
    }
}

/// A documented comparison with prior work.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[cfg_attr(
    feature = "wasm",
    derive(tsify::Tsify),
    tsify(hashmap_as_object, missing_as_null)
)]
pub struct Documentation {
    pub outcome: DocumentedOutcome,
    pub comparison: String,
    #[serde(default)]
    pub citations: Vec<String>,
}

/// A claim adjudicated by documentation; pending without one.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default)]
#[cfg_attr(
    feature = "wasm",
    derive(tsify::Tsify),
    tsify(hashmap_as_object, missing_as_null)
)]
pub struct DocumentedClaim {
    #[serde(flatten)]
    pub base: ClaimBase,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub documentation: Option<Documentation>,
}

/// An evaluation claim (hypothesis). In JSON, `kind` selects the variant: `point`, `documented`, and otherwise `interval`.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "wasm", derive(tsify::Tsify), serde(untagged))]
pub enum EvaluationClaim {
    Interval(IntervalClaim),
    Point(PointClaim),
    Documented(DocumentedClaim),
}

impl EvaluationClaim {
    /// The fields every claim has.
    pub fn base(&self) -> &ClaimBase {
        match self {
            Self::Interval(claim) => &claim.measured.base,
            Self::Point(claim) => &claim.measured.base,
            Self::Documented(claim) => &claim.base,
        }
    }
}

/// The derived form would describe an externally tagged enum, which is not what is written.
impl schemars::JsonSchema for EvaluationClaim {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "EvaluationClaim".into()
    }

    fn json_schema(generator: &mut schemars::SchemaGenerator) -> schemars::Schema {
        let interval = generator.subschema_for::<IntervalClaim>();
        let point = generator.subschema_for::<PointClaim>();
        let documented = generator.subschema_for::<DocumentedClaim>();
        let tagged = |variant: schemars::Schema, kind: &str| {
            schemars::json_schema!({
                "allOf": [variant, {"properties": {"kind": {"const": kind}}, "required": ["kind"]}]
            })
        };
        schemars::json_schema!({
            "anyOf": [interval, tagged(point, "point"), tagged(documented, "documented")]
        })
    }
}

impl Serialize for EvaluationClaim {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        #[derive(Serialize)]
        struct Tagged<'a, T> {
            #[serde(flatten)]
            claim: &'a T,
            kind: &'static str,
        }
        match self {
            Self::Interval(claim) => claim.serialize(serializer),
            Self::Point(claim) => Tagged {
                claim,
                kind: "point",
            }
            .serialize(serializer),
            Self::Documented(claim) => Tagged {
                claim,
                kind: "documented",
            }
            .serialize(serializer),
        }
    }
}

impl<'de> Deserialize<'de> for EvaluationClaim {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = Value::deserialize(deserializer)?;
        let variant = match value.get("kind").and_then(Value::as_str) {
            Some("point") => serde_json::from_value(value).map(Self::Point),
            Some("documented") => serde_json::from_value(value).map(Self::Documented),
            _ => serde_json::from_value(value).map(Self::Interval),
        };
        variant.map_err(D::Error::custom)
    }
}

/// An interval together with the outcome it gives at a stricter level.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[cfg_attr(
    feature = "wasm",
    derive(tsify::Tsify),
    tsify(hashmap_as_object, missing_as_null)
)]
pub struct SecondaryOutcome {
    pub interval: ConfidenceInterval,
    pub status: ClaimStatus,
}

/// The significance test of a comparison.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "kebab-case")]
#[cfg_attr(
    feature = "wasm",
    derive(tsify::Tsify),
    tsify(hashmap_as_object, missing_as_null)
)]
pub enum SignificanceTest {
    WilcoxonSignedRank,
    MannWhitneyU,
}

/// Evidence supporting a claim evaluation.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(
    feature = "wasm",
    derive(tsify::Tsify),
    tsify(hashmap_as_object, missing_as_null)
)]
pub struct ClaimEvidence {
    /// Number of observations: paired cases, or cases of the SUT for an absolute or point claim (the smaller sample when independent).
    pub n: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub test: Option<SignificanceTest>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub primary_value: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub baseline_value: Option<f64>,
    /// Bias-corrected bootstrap interval of the mean difference, or of the mean for an absolute claim.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub interval: Option<ConfidenceInterval>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub p_value: Option<f64>,
    /// Cohen's d_z (Cohen's d when independent); descriptive only.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub effect_size: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub delta: Option<f64>,
    /// Absent when the baseline is zero.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ratio: Option<f64>,
    /// Cases in scope that have runs but give no observation.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub excluded_cases: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub secondary: Option<SecondaryOutcome>,
    #[serde(rename = "adjustedPValue", skip_serializing_if = "Option::is_none")]
    pub adjusted_p_value: Option<f64>,
    /// Whether the correction rejects the test and the interval of the difference excludes zero.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub significant: Option<bool>,
}

/// Result of one setting of a claim.
#[derive(Debug, Clone, PartialEq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(
    feature = "wasm",
    derive(tsify::Tsify),
    tsify(hashmap_as_object, missing_as_null)
)]
pub struct SettingEvaluation {
    pub setting_id: String,
    pub status: ClaimStatus,
    pub evidence: ClaimEvidence,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

/// Number of settings with each status.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema,
)]
#[cfg_attr(
    feature = "wasm",
    derive(tsify::Tsify),
    tsify(hashmap_as_object, missing_as_null)
)]
pub struct StatusTallies {
    pub satisfied: usize,
    pub violated: usize,
    pub inconclusive: usize,
    pub pending: usize,
}

/// Result of evaluating a single claim.
#[derive(Debug, Clone, PartialEq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(
    feature = "wasm",
    derive(tsify::Tsify),
    tsify(hashmap_as_object, missing_as_null)
)]
pub struct ClaimEvaluation {
    pub claim: EvaluationClaim,
    pub status: ClaimStatus,
    /// Absent for documented claims and claims judged over settings.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub evidence: Option<ClaimEvidence>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub settings: Option<Vec<SettingEvaluation>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tallies: Option<StatusTallies>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub inconclusive_reason: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pending_reason: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub notes: Option<Vec<String>>,
}

/// Counts over all claims.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(
    feature = "wasm",
    derive(tsify::Tsify),
    tsify(hashmap_as_object, missing_as_null)
)]
pub struct ClaimTotals {
    pub total: usize,
    pub satisfied: usize,
    pub violated: usize,
    pub inconclusive: usize,
    pub pending: usize,
    /// `satisfied / (satisfied + violated)`, 0 when neither.
    pub satisfaction_rate: f64,
}

/// Summary of all claim evaluations.
#[derive(Debug, Clone, PartialEq, Serialize, schemars::JsonSchema)]
#[cfg_attr(
    feature = "wasm",
    derive(tsify::Tsify),
    tsify(hashmap_as_object, missing_as_null)
)]
pub struct ClaimEvaluationSummary {
    pub version: String,
    pub timestamp: String,
    pub evaluations: Vec<ClaimEvaluation>,
    pub summary: ClaimTotals,
}
