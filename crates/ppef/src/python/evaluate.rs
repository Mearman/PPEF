//! The built-in evaluators, evaluators written in Python and the LaTeX renderer.

use crate::aggregation::{AggregatedResult, AggregationPipelineOptions, aggregate_results};
use crate::evaluators::{
    EvaluationOutput, EvaluationSummary, Evaluator, EvaluatorError, EvaluatorInput, OutputMetadata,
    ValidationResult, prepare_evaluator,
};
use crate::executor::platform::{Clock, SystemClock};
use crate::renderers::{ClaimRow, LatexRenderer, LatexRendererOptions, Renderer};
use crate::types::EvaluationResult;
use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;
use pyo3::types::PyDict;
use serde_json::Value;

use super::hints::{Any, Dict, Dicts};
use super::value::{from_json, host_error, read, to_json, write};

/// An object with `evaluation_type`, `version`, `validate_config`, `evaluate` and `summarize`.
struct Custom {
    object: Py<PyAny>,
    evaluation_type: String,
    version: String,
}

impl Custom {
    fn call(&self, method: &str, arguments: &[&Value]) -> Result<Value, EvaluatorError> {
        Python::attach(|py| {
            let fail = |error| EvaluatorError::Host(host_error(py, error));
            let arguments = arguments
                .iter()
                .map(|argument| from_json(py, argument))
                .collect::<PyResult<Vec<_>>>()
                .and_then(|arguments| pyo3::types::PyTuple::new(py, arguments))
                .map_err(fail)?;
            let returned = self
                .object
                .bind(py)
                .call_method1(method, arguments)
                .map_err(fail)?;
            to_json(&returned).ok_or_else(|| EvaluatorError::Shape {
                what: "result",
                message: format!("{method} of {} must return JSON data", self.evaluation_type),
            })
        })
    }
}

impl Evaluator for Custom {
    fn evaluation_type(&self) -> &str {
        &self.evaluation_type
    }

    fn validate_config(&self, config: &Value) -> ValidationResult {
        let errors = self.call("validate_config", &[config]).and_then(|errors| {
            serde_json::from_value::<Vec<String>>(errors).map_err(|error| EvaluatorError::Shape {
                what: "errors",
                message: error.to_string(),
            })
        });
        let errors = errors.unwrap_or_else(|error| vec![error.to_string()]);
        ValidationResult {
            valid: errors.is_empty(),
            errors: (!errors.is_empty()).then_some(errors),
            warnings: None,
        }
    }

    fn evaluate(
        &self,
        config: &Value,
        input: &Value,
        clock: &dyn Clock,
    ) -> Result<EvaluationOutput<Value>, EvaluatorError> {
        Ok(EvaluationOutput {
            evaluation_type: self.evaluation_type.clone(),
            version: self.version.clone(),
            timestamp: clock.timestamp(),
            data: self.call("evaluate", &[config, input])?,
            metadata: Some(OutputMetadata {
                input_source: None,
                config: Some(config.clone()),
            }),
        })
    }

    fn summarize(
        &self,
        output: &EvaluationOutput<Value>,
    ) -> Result<EvaluationSummary, EvaluatorError> {
        let shape = |error: serde_json::Error| EvaluatorError::Shape {
            what: "summary",
            message: error.to_string(),
        };
        let output = serde_json::to_value(output).map_err(shape)?;
        serde_json::from_value(self.call("summarize", &[&output])?).map_err(shape)
    }
}

fn custom(
    py: Python<'_>,
    object: Py<PyAny>,
    config: &Value,
    input: &EvaluatorInput,
) -> PyResult<(EvaluationOutput<Value>, EvaluationSummary, Vec<String>)> {
    let attribute = |name: &str| -> PyResult<String> { object.getattr(py, name)?.extract(py) };
    let evaluator = Custom {
        evaluation_type: attribute("evaluation_type")?,
        version: attribute("version")?,
        object,
    };
    let validation = evaluator.validate_config(config);
    if let Some(errors) = validation.errors {
        return Err(PyValueError::new_err(format!(
            "Invalid {} configuration: {}",
            evaluator.evaluation_type,
            errors.join("; ")
        )));
    }
    let context = serde_json::json!({
        "aggregates": input.aggregates,
        "rawResults": input.raw_results,
        "metadata": { "source": input.source },
    });
    let raised = |error: EvaluatorError| PyValueError::new_err(error.to_string());
    let output = evaluator
        .evaluate(config, &context, &SystemClock)
        .map_err(raised)?;
    let summary = evaluator.summarize(&output).map_err(raised)?;
    Ok((output, summary, Vec::new()))
}

/// Run an evaluator and return `output`, `summary` and the configuration's `warnings`.
///
/// `evaluator` is `claims`, `metrics`, `exploratory` or `robustness`, or an object written in Python with the attributes `evaluation_type` and `version` and the methods `validate_config(config)`, returning a list of error messages, `evaluate(config, context)`, returning the output's data, and `summarize(output)`, returning a dictionary with `total` and optionally `passed`, `failed`, `inconclusive`, `passRate` and `additional`. The `context` has `aggregates`, `rawResults` and `metadata`.
///
/// Give `results`, the `results` of an experiment or results file, and optionally `aggregates`; without `aggregates` they are computed from `results` as `ppef run` computes them.
///
/// Raises `ValueError` for an invalid configuration or input.
#[pyfunction]
#[pyo3(signature = (evaluator, config, *, results = None, aggregates = None))]
pub fn evaluate(
    py: Python<'_>,
    evaluator: Any,
    config: Dict,
    results: Option<Dicts>,
    aggregates: Option<Dicts>,
) -> PyResult<Dict> {
    let config: Value = read(config.0.bind(py), "config")?;
    let results: Option<Vec<EvaluationResult>> = results
        .map(|held| read(held.0.bind(py), "results"))
        .transpose()?;
    let aggregates: Option<Vec<AggregatedResult>> = aggregates
        .map(|held| read(held.0.bind(py), "aggregates"))
        .transpose()?;
    let aggregates = match (aggregates, &results) {
        (Some(aggregates), _) => aggregates,
        (None, Some(results)) => aggregate_results(
            results,
            &AggregationPipelineOptions {
                group_by_case_class: true,
                compute_comparisons: true,
                ..AggregationPipelineOptions::default()
            },
        ),
        (None, None) => {
            return Err(PyValueError::new_err("give results or aggregates"));
        }
    };
    let input = EvaluatorInput {
        aggregates,
        raw_results: results,
        source: "python".to_owned(),
    };
    let (output, summary, warnings) = match evaluator.0.extract::<String>(py) {
        Ok(kind) => {
            let raised = |error: EvaluatorError| PyValueError::new_err(error.to_string());
            let prepared = prepare_evaluator(&kind, &config).map_err(raised)?;
            let (output, summary) = prepared.run(&input, &SystemClock).map_err(raised)?;
            (output, summary, prepared.warnings)
        }
        Err(_) => custom(py, evaluator.0, &config, &input)?,
    };
    let evaluation = PyDict::new(py);
    evaluation.set_item("output", write(py, &output)?)?;
    evaluation.set_item("summary", write(py, &summary)?)?;
    evaluation.set_item("warnings", warnings)?;
    Ok(Dict(evaluation.into_any().unbind()))
}

fn renderer(decimals: Option<usize>, booktabs: Option<bool>) -> LatexRenderer {
    let defaults = LatexRendererOptions::default();
    LatexRenderer::new(LatexRendererOptions {
        default_decimals: decimals.unwrap_or(defaults.default_decimals),
        booktabs: booktabs.unwrap_or(defaults.booktabs),
        ..defaults
    })
}

/// Render an evaluator's `output` as a LaTeX table, returning the document with its `format`.
///
/// Raises `ValueError` when the data does not have the shape of its `type`.
#[pyfunction]
#[pyo3(signature = (output, *, decimals = None, booktabs = None))]
pub fn render_latex(
    py: Python<'_>,
    output: Dict,
    decimals: Option<usize>,
    booktabs: Option<bool>,
) -> PyResult<Dict> {
    let output: Value = read(output.0.bind(py), "output")?;
    let rendered = renderer(decimals, booktabs)
        .render_evaluation(&output)
        .map_err(|error| PyValueError::new_err(error.to_string()))?;
    Ok(Dict(write(py, &rendered)?.unbind()))
}

/// Render a summary table of claim evaluations, each with `claim`, `status` and `evidence`.
#[pyfunction]
#[pyo3(signature = (evaluations, *, decimals = None, booktabs = None))]
pub fn render_claim_summary(
    py: Python<'_>,
    evaluations: Dicts,
    decimals: Option<usize>,
    booktabs: Option<bool>,
) -> PyResult<Dict> {
    let rows: Vec<ClaimRow> = read(evaluations.0.bind(py), "evaluations")?;
    let rendered = renderer(decimals, booktabs)
        .render_claim_summary(&rows)
        .map_err(|error| PyValueError::new_err(error.to_string()))?;
    Ok(Dict(write(py, &rendered)?.unbind()))
}
