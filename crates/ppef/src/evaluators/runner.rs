//! Validate an evaluator configuration and run the evaluator on results, for configuration files and the evaluators an experiment declares.

use serde_json::Value;

use super::claims::ClaimsEvaluator;
use super::config::{
    parse_claims_config, parse_exploratory_config, parse_metrics_config, parse_robustness_config,
};
use super::exploratory::ExploratoryEvaluator;
use super::metrics::MetricsEvaluator;
use super::robustness::RobustnessEvaluator;
use super::schema::ConfigError;
use super::types::{
    ContextMetadata, EvaluationContext, EvaluationOutput, EvaluationSummary, Evaluator,
    EvaluatorError, ValidationResult,
};
use crate::aggregation::AggregatedResult;
use crate::executor::platform::Clock;
use crate::types::EvaluationResult;

/// What an evaluator runs on.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct EvaluatorInput {
    pub aggregates: Vec<AggregatedResult>,
    pub raw_results: Option<Vec<EvaluationResult>>,
    /// Recorded as the output's input source.
    pub source: String,
}

#[derive(Debug, Clone, Copy)]
enum BuiltIn {
    Claims,
    Metrics,
    Exploratory,
    Robustness,
}

/// A configuration that passed validation, ready to run.
#[derive(Debug, Clone)]
pub struct PreparedEvaluator {
    pub warnings: Vec<String>,
    built_in: BuiltIn,
    /// The configuration as the schema normalised it.
    config: Value,
}

fn check(validation: ValidationResult) -> Result<Vec<String>, ConfigError> {
    if validation.valid {
        Ok(validation.warnings.unwrap_or_default())
    } else {
        Err(ConfigError::semantic(validation.errors.unwrap_or_default()))
    }
}

/// Validate the configuration of a built-in evaluator before anything is run: first strictly against its schema, then by the evaluator's own rules.
///
/// # Errors
/// [`EvaluatorError::UnsupportedType`] for a type that is not built in, and [`EvaluatorError::Config`] for an invalid configuration.
pub fn prepare_evaluator(
    evaluation_type: &str,
    raw_config: &Value,
) -> Result<PreparedEvaluator, EvaluatorError> {
    let (built_in, config, validation) = match evaluation_type {
        "claims" => {
            let config = parse_claims_config(raw_config)?;
            let validation = ClaimsEvaluator::validate_json(&config);
            (BuiltIn::Claims, config, validation)
        }
        "metrics" => {
            let config = parse_metrics_config(raw_config)?;
            let validation = MetricsEvaluator::validate_json(&config);
            (BuiltIn::Metrics, config, validation)
        }
        "exploratory" => {
            let config = parse_exploratory_config(raw_config)?;
            let validation = ExploratoryEvaluator::validate_json(&config);
            (BuiltIn::Exploratory, config, validation)
        }
        "robustness" => {
            let config = parse_robustness_config(raw_config)?;
            let validation = RobustnessEvaluator::validate_json(&config);
            (BuiltIn::Robustness, config, validation)
        }
        other => return Err(EvaluatorError::UnsupportedType(other.to_owned())),
    };
    Ok(PreparedEvaluator {
        warnings: check(validation)?,
        built_in,
        config,
    })
}

impl PreparedEvaluator {
    /// Run the evaluator and summarise its output.
    ///
    /// # Errors
    /// The evaluator's error, including when robustness has no raw results.
    pub fn run(
        &self,
        input: &EvaluatorInput,
        clock: &dyn Clock,
    ) -> Result<(EvaluationOutput<Value>, EvaluationSummary), EvaluatorError> {
        let context = || EvaluationContext {
            aggregates: input.aggregates.clone(),
            raw_results: input.raw_results.clone(),
            metadata: Some(ContextMetadata {
                source: Some(input.source.clone()),
            }),
        };
        let config = &self.config;
        let (evaluator, output): (&dyn Evaluator, _) = match self.built_in {
            BuiltIn::Claims => (
                &ClaimsEvaluator,
                ClaimsEvaluator.evaluate_echoing(config, &context(), clock)?,
            ),
            BuiltIn::Metrics => (
                &MetricsEvaluator,
                MetricsEvaluator.evaluate_echoing(config, &context(), clock)?,
            ),
            BuiltIn::Exploratory => (
                &ExploratoryEvaluator,
                ExploratoryEvaluator.evaluate_echoing(config, &context(), clock)?,
            ),
            BuiltIn::Robustness => {
                let results = input
                    .raw_results
                    .as_deref()
                    .filter(|results| !results.is_empty())
                    .ok_or(EvaluatorError::RobustnessNeedsRawResults)?;
                (
                    &RobustnessEvaluator,
                    RobustnessEvaluator.evaluate_echoing(config, results, clock)?,
                )
            }
        };
        let summary = evaluator.summarize(&output)?;
        Ok((output, summary))
    }
}
