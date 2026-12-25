//! Perturbations of evaluation cases, and the types of a robustness analysis.

use indexmap::IndexMap;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::executor::run_id::sha256_hex_prefix;
use crate::statistical::ecmascript;
use crate::types::EvaluationCase;

/// Broad kind of a perturbation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "lowercase")]
#[cfg_attr(
    feature = "wasm",
    derive(tsify::Tsify),
    tsify(hashmap_as_object, missing_as_null)
)]
pub enum PerturbationKind {
    Structural,
    Seed,
    Noise,
    Parameter,
}

/// A built-in perturbation: a controlled modification of an evaluation case. Applying it marks the case; the change to the data happens when the case is loaded.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Perturbation {
    /// One of the identifiers in [`PERTURBATIONS`].
    pub id: &'static str,
    pub name: &'static str,
    pub description: &'static str,
    #[serde(rename = "type")]
    pub kind: PerturbationKind,
    /// Fraction of the data affected (all seeds for `seed-shift`, which does not record it).
    pub intensity: Option<f64>,
}

/// Randomly removes a fraction of edges.
pub const EDGE_REMOVAL: Perturbation = Perturbation {
    id: "edge-removal",
    name: "Edge Removal",
    description: "Randomly remove a fraction of edges",
    kind: PerturbationKind::Structural,
    intensity: Some(0.1),
};

/// Shifts seed nodes to their neighbours.
pub const SEED_SHIFT: Perturbation = Perturbation {
    id: "seed-shift",
    name: "Seed Shift",
    description: "Shift seed nodes to random neighbors",
    kind: PerturbationKind::Seed,
    intensity: Some(1.0),
};

/// Randomly removes non-seed nodes.
pub const NODE_REMOVAL: Perturbation = Perturbation {
    id: "node-removal",
    name: "Node Removal",
    description: "Randomly remove non-seed nodes",
    kind: PerturbationKind::Structural,
    intensity: Some(0.05),
};

/// Adds Gaussian noise to edge weights.
pub const WEIGHT_NOISE: Perturbation = Perturbation {
    id: "weight-noise",
    name: "Weight Noise",
    description: "Add Gaussian noise to edge weights",
    kind: PerturbationKind::Noise,
    intensity: Some(0.1),
};

/// All built-in perturbations.
pub const PERTURBATIONS: [Perturbation; 4] = [EDGE_REMOVAL, SEED_SHIFT, NODE_REMOVAL, WEIGHT_NOISE];

/// The built-in perturbation with identifier `id`.
pub fn get_perturbation(id: &str) -> Option<Perturbation> {
    PERTURBATIONS.into_iter().find(|p| p.id == id)
}

/// Configuration of a perturbation.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "wasm",
    derive(tsify::Tsify),
    tsify(hashmap_as_object, missing_as_null)
)]
pub struct PerturbationConfig {
    /// A perturbation identifier.
    #[serde(rename = "type")]
    pub kind: String,
    pub intensity: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub seed: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub params: Option<crate::json::JsonObject>,
}

/// No built-in perturbation has the requested identifier.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("Unknown perturbation type: {0}")]
pub struct UnknownPerturbation(pub String);

/// The built-in perturbation `config.kind` with `config.intensity`.
///
/// # Errors
/// [`UnknownPerturbation`] when there is no such built-in.
pub fn create_perturbation(
    config: &PerturbationConfig,
) -> Result<Perturbation, UnknownPerturbation> {
    let base =
        get_perturbation(&config.kind).ok_or_else(|| UnknownPerturbation(config.kind.clone()))?;
    Ok(Perturbation {
        intensity: Some(config.intensity),
        ..base
    })
}

fn object_of(value: Option<&Value>) -> Map<String, Value> {
    value
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default()
}

impl Perturbation {
    /// The perturbed copy of `case`, with a case ID derived from the original ID, the perturbation, its intensity (where it has one) and the seed (default 42).
    ///
    /// `inputs` gains `summary.perturbation*` entries; edge removal also marks every entry of `inputs.artefacts`.
    pub fn apply(&self, case: &EvaluationCase, seed: Option<f64>) -> EvaluationCase {
        let seed = seed.unwrap_or(42.0);
        let shifts_seeds = self.id == SEED_SHIFT.id;
        let intensity = self.intensity.unwrap_or(if self.id == NODE_REMOVAL.id {
            0.05
        } else {
            0.1
        });
        let seed_text = ecmascript::number_to_string(seed);
        let key = if shifts_seeds {
            format!("{}-seed-shift-{seed_text}", case.case_id)
        } else {
            format!(
                "{}-{}-{}-{seed_text}",
                case.case_id,
                self.id,
                ecmascript::number_to_string(intensity)
            )
        };
        let percent = ecmascript::number_to_string(ecmascript::round(intensity * 100.0));
        let suffix = match self.id {
            "edge-removal" => format!("{percent}% edges removed"),
            "node-removal" => format!("{percent}% nodes removed"),
            "weight-noise" => format!("{percent}% weight noise"),
            _ => "seeds shifted".to_owned(),
        };

        let mut marks = IndexMap::new();
        marks.insert("perturbation", json!(self.id));
        if !shifts_seeds {
            marks.insert("perturbationIntensity", json!(intensity));
        }
        marks.insert("perturbationSeed", json!(seed));
        let mark = |target: &mut Map<String, Value>| {
            for (name, value) in &marks {
                target.insert((*name).to_owned(), value.clone());
            }
        };

        let mut inputs = object_of(Some(&case.inputs));
        let mut summary = object_of(inputs.get("summary"));
        mark(&mut summary);
        inputs.insert("summary".to_owned(), Value::Object(summary));
        if self.id == EDGE_REMOVAL.id {
            let artefacts: Vec<Value> = inputs
                .get("artefacts")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .map(|artefact| {
                    let mut artefact = object_of(Some(artefact));
                    let mut metadata = object_of(artefact.get("metadata"));
                    mark(&mut metadata);
                    artefact.insert("metadata".to_owned(), Value::Object(metadata));
                    Value::Object(artefact)
                })
                .collect();
            inputs.insert("artefacts".to_owned(), Value::Array(artefacts));
        }

        let mut tags = case.tags.clone().unwrap_or_default();
        tags.extend(["perturbed".to_owned(), self.id.to_owned()]);
        EvaluationCase {
            case_id: sha256_hex_prefix(&key, 16),
            name: Some(format!(
                "{} ({suffix})",
                case.name.as_deref().unwrap_or("Case")
            )),
            inputs: Value::Object(inputs),
            tags: Some(tags),
            ..case.clone()
        }
    }
}

/// Spread of a metric under perturbation. All three are NaN (`null` in JSON) without perturbed values.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(
    feature = "wasm",
    derive(tsify::Tsify),
    tsify(hashmap_as_object, missing_as_null)
)]
pub struct RobustnessMetrics {
    pub variance_under_perturbation: f64,
    pub std_under_perturbation: f64,
    pub coefficient_of_variation: f64,
}

/// Robustness of one SUT's metric under one perturbation.
#[derive(Debug, Clone, PartialEq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(
    feature = "wasm",
    derive(tsify::Tsify),
    tsify(hashmap_as_object, missing_as_null)
)]
pub struct RobustnessAnalysisResult {
    pub sut: String,
    pub perturbation: String,
    pub metric: String,
    pub robustness: RobustnessMetrics,
    /// Mean over the unperturbed runs.
    pub baseline_value: f64,
    /// Number of perturbed runs.
    pub run_count: usize,
}

/// What was analysed.
#[derive(Debug, Clone, PartialEq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(
    feature = "wasm",
    derive(tsify::Tsify),
    tsify(hashmap_as_object, missing_as_null)
)]
pub struct RobustnessAnalysisSettings {
    pub perturbations: Vec<String>,
    pub metrics: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub intensity_levels: Option<Vec<f64>>,
    pub runs_per_level: f64,
}

/// Complete robustness analysis.
#[derive(Debug, Clone, PartialEq, Serialize, schemars::JsonSchema)]
#[cfg_attr(
    feature = "wasm",
    derive(tsify::Tsify),
    tsify(hashmap_as_object, missing_as_null)
)]
pub struct RobustnessAnalysisOutput {
    pub version: String,
    pub timestamp: String,
    pub results: Vec<RobustnessAnalysisResult>,
    pub config: RobustnessAnalysisSettings,
}
