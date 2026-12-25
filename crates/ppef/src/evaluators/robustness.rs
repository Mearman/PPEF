//! Analyses the variation of metrics under perturbations.

use std::collections::HashSet;

use indexmap::IndexMap;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::types::{
    EvaluationOutput, EvaluationSummary, Evaluator, EvaluatorError, OutputMetadata,
    ValidationResult, field, shaped, truthy,
};
use crate::executor::platform::Clock;
use crate::robustness::{
    RobustnessAnalysisOutput, RobustnessAnalysisResult, RobustnessAnalysisSettings,
    RobustnessMetrics,
};
use crate::types::EvaluationResult;

const VERSION: &str = "1.0.0";

/// Configuration of the robustness evaluator.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
#[cfg_attr(
    feature = "wasm",
    derive(tsify::Tsify),
    tsify(hashmap_as_object, missing_as_null)
)]
pub struct RobustnessEvaluatorConfig {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub options: Option<crate::json::JsonObject>,
    pub metrics: Vec<String>,
    /// Values of the run configuration key `perturbation` to analyse.
    pub perturbations: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub intensity_levels: Option<Vec<f64>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub runs_per_level: Option<f64>,
}

/// Sum in order from 0, as `reduce` does.
fn total(values: &[f64]) -> f64 {
    values.iter().fold(0.0, |sum, v| sum + v)
}

/// The spread of a metric over perturbed runs. A run without the metric makes it NaN; a recorded NaN is left out.
fn spread(runs: &[&EvaluationResult], metric: &str) -> RobustnessMetrics {
    let values: Vec<f64> = runs
        .iter()
        .filter_map(|r| match r.metrics.numeric.get(metric) {
            Some(value) if value.is_nan() => None,
            Some(value) => Some(*value),
            None => Some(f64::NAN),
        })
        .collect();
    if values.is_empty() {
        return RobustnessMetrics {
            variance_under_perturbation: f64::NAN,
            std_under_perturbation: f64::NAN,
            coefficient_of_variation: f64::NAN,
        };
    }
    let n = values.len() as f64;
    let mean = total(&values) / n;
    let squares: Vec<f64> = values.iter().map(|v| (v - mean) * (v - mean)).collect();
    let variance = total(&squares) / (n - 1.0);
    let std = variance.sqrt();
    RobustnessMetrics {
        variance_under_perturbation: variance,
        std_under_perturbation: std,
        coefficient_of_variation: if mean != 0.0 {
            std / mean.abs()
        } else {
            f64::NAN
        },
    }
}

fn perturbation_of(result: &EvaluationResult) -> Option<&Value> {
    result
        .run
        .config
        .as_ref()
        .and_then(|c| c.get("perturbation"))
}

fn analyse(
    results: &[EvaluationResult],
    config: &RobustnessEvaluatorConfig,
    clock: &dyn Clock,
) -> RobustnessAnalysisOutput {
    let mut by_sut: IndexMap<&str, Vec<&EvaluationResult>> = IndexMap::new();
    for result in results {
        by_sut.entry(&result.run.sut).or_default().push(result);
    }

    let mut analysed = Vec::new();
    for (sut, runs) in by_sut {
        for metric in &config.metrics {
            for perturbation in &config.perturbations {
                let perturbed: Vec<&EvaluationResult> = runs
                    .iter()
                    .copied()
                    .filter(|r| {
                        perturbation_of(r).and_then(Value::as_str) == Some(perturbation.as_str())
                    })
                    .collect();
                let unperturbed: Vec<f64> = runs
                    .iter()
                    .filter(|r| !truthy(perturbation_of(r)))
                    .map(|r| r.metrics.numeric.get(metric).copied().unwrap_or(f64::NAN))
                    .collect();
                analysed.push(RobustnessAnalysisResult {
                    sut: sut.to_owned(),
                    perturbation: perturbation.clone(),
                    metric: metric.clone(),
                    robustness: spread(&perturbed, metric),
                    // 0 / 0 is NaN without unperturbed runs
                    baseline_value: total(&unperturbed) / unperturbed.len() as f64,
                    run_count: perturbed.len(),
                });
            }
        }
    }

    RobustnessAnalysisOutput {
        version: VERSION.to_owned(),
        timestamp: clock.timestamp(),
        results: analysed,
        config: RobustnessAnalysisSettings {
            perturbations: config.perturbations.clone(),
            metrics: config.metrics.clone(),
            intensity_levels: config.intensity_levels.clone(),
            runs_per_level: config.runs_per_level.unwrap_or(1.0),
        },
    }
}

#[derive(Deserialize)]
struct Analysed {
    sut: String,
}

#[derive(Deserialize)]
struct Settings {
    metrics: Vec<String>,
    perturbations: Vec<String>,
}

fn summary_counts<'a>(
    suts: impl Iterator<Item = &'a String>,
    total: usize,
    metrics: usize,
    perturbations: usize,
) -> EvaluationSummary {
    let suts: HashSet<&String> = suts.collect();
    EvaluationSummary {
        total,
        additional: Some(IndexMap::from([
            ("sutsAnalyzed".to_owned(), json!(suts.len())),
            ("metricsAnalyzed".to_owned(), json!(metrics)),
            ("perturbationsTested".to_owned(), json!(perturbations)),
        ])),
        ..EvaluationSummary::default()
    }
}

/// Analyses variance under perturbations.
#[derive(Debug, Clone, Copy, Default)]
pub struct RobustnessEvaluator;

impl RobustnessEvaluator {
    /// Validate a configuration in its JSON form, as written by a user.
    pub fn validate_json(config: &Value) -> ValidationResult {
        let mut errors = Vec::new();
        for key in ["metrics", "perturbations"] {
            match config.get(key).and_then(Value::as_array) {
                None => errors.push(format!("{key} must be an array")),
                Some(items) if items.is_empty() => errors.push(format!("{key} cannot be empty")),
                Some(_) => {}
            }
        }
        if let Some(levels) = config.get("intensityLevels") {
            match levels.as_array() {
                None => errors.push("intensityLevels must be an array".to_owned()),
                Some(levels) if !levels.iter().all(Value::is_number) => {
                    errors.push("intensityLevels must contain only numbers".to_owned());
                }
                Some(_) => {}
            }
        }
        if config.get("runsPerLevel").is_some_and(|v| !v.is_number()) {
            errors.push("runsPerLevel must be a number".to_owned());
        }
        ValidationResult::new(errors, Vec::new())
    }

    /// Validate a typed configuration.
    pub fn validate(&self, config: &RobustnessEvaluatorConfig) -> ValidationResult {
        Self::validate_json(&json!(config))
    }

    /// Analyse raw results, base and perturbed.
    pub fn evaluate_typed(
        &self,
        config: &RobustnessEvaluatorConfig,
        results: &[EvaluationResult],
        clock: &dyn Clock,
    ) -> EvaluationOutput<RobustnessAnalysisOutput> {
        let data = analyse(results, config, clock);
        let metadata = OutputMetadata {
            input_source: None,
            config: Some(json!(config)),
        };
        EvaluationOutput::new("robustness", VERSION, clock, data, metadata)
    }

    /// Summarise an output.
    pub fn summarize_typed(
        &self,
        output: &EvaluationOutput<RobustnessAnalysisOutput>,
    ) -> EvaluationSummary {
        let data = &output.data;
        summary_counts(
            data.results.iter().map(|r| &r.sut),
            data.results.len(),
            data.config.metrics.len(),
            data.config.perturbations.len(),
        )
    }

    /// [`Self::evaluate_typed`] with the configuration echoed as `raw` wrote it.
    pub(super) fn evaluate_echoing(
        &self,
        raw: &Value,
        results: &[EvaluationResult],
        clock: &dyn Clock,
    ) -> Result<EvaluationOutput<Value>, EvaluatorError> {
        let config = shaped("configuration", raw)?;
        let mut output = self.evaluate_typed(&config, results, clock).into_json()?;
        if let Some(metadata) = output.metadata.as_mut() {
            metadata.config = Some(raw.clone());
        }
        Ok(output)
    }
}

impl Evaluator for RobustnessEvaluator {
    fn evaluation_type(&self) -> &str {
        "robustness"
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
        let results: Vec<EvaluationResult> = shaped("input", input)?;
        self.evaluate_echoing(config, &results, clock)
    }

    fn summarize(
        &self,
        output: &EvaluationOutput<Value>,
    ) -> Result<EvaluationSummary, EvaluatorError> {
        let results: Vec<Analysed> = field(output, "results")?;
        let settings: Settings = field(output, "config")?;
        Ok(summary_counts(
            results.iter().map(|r| &r.sut),
            results.len(),
            settings.metrics.len(),
            settings.perturbations.len(),
        ))
    }
}
