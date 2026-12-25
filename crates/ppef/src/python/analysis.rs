//! Aggregation, validation and the published schema, over results in their JSON shape.

use crate::aggregation::{self, AggregationPipelineOptions};
use crate::collector;
use crate::renderers;
use crate::types::EvaluationResult;
use pyo3::prelude::*;
use pyo3::types::{PyDict, PyList};

use super::hints::{Any, Dict, Dicts};
use super::value::{read, to_json, write};

fn results(py: Python<'_>, held: &Dicts) -> PyResult<Vec<EvaluationResult>> {
    read(held.0.bind(py), "results")
}

/// Summarise results by subject, comparing the primary subject with the baselines.
#[pyfunction]
#[pyo3(signature = (results, *, group_by_case_class = false, compute_comparisons = false, primary_sut = None, baseline_suts = None))]
pub fn aggregate_results(
    py: Python<'_>,
    results: Dicts,
    group_by_case_class: bool,
    compute_comparisons: bool,
    primary_sut: Option<String>,
    baseline_suts: Option<Vec<String>>,
) -> PyResult<Dicts> {
    let options = AggregationPipelineOptions {
        group_by_case_class,
        compute_comparisons,
        primary_sut,
        baseline_suts,
        ..AggregationPipelineOptions::default()
    };
    let aggregates = aggregation::aggregate_results(&self::results(py, &results)?, &options);
    Ok(Dicts(write(py, &aggregates)?.unbind()))
}

/// The aggregates file for `aggregates` of `results`, stamped with the ISO 8601 `timestamp`.
#[pyfunction]
pub fn create_aggregation_output(
    py: Python<'_>,
    aggregates: Dicts,
    results: Dicts,
    timestamp: String,
) -> PyResult<Dict> {
    let aggregates = read(aggregates.0.bind(py), "aggregates")?;
    let output = aggregation::create_aggregation_output(
        aggregates,
        &self::results(py, &results)?,
        timestamp,
    );
    Ok(Dict(write(py, &output)?.unbind()))
}

/// The count, mean, median and spread of `values`.
#[pyfunction]
pub fn compute_summary_stats(py: Python<'_>, values: Vec<f64>) -> PyResult<Dict> {
    Ok(Dict(
        write(py, &aggregation::compute_summary_stats(&values))?.unbind(),
    ))
}

/// How many times faster the treatment is than the baseline.
#[pyfunction]
pub fn compute_speedup(baseline_time: f64, treatment_time: f64) -> f64 {
    aggregation::compute_speedup(baseline_time, treatment_time)
}

/// The largest speedup over `(baseline, treatment)` pairs.
#[pyfunction]
pub fn compute_max_speedup(pairs: Vec<(f64, f64)>) -> f64 {
    aggregation::compute_max_speedup(&pairs)
}

/// Compare a metric between a primary and a baseline subject's results, paired by case.
#[pyfunction]
pub fn compute_comparison(
    py: Python<'_>,
    primary_results: Dicts,
    baseline_results: Dicts,
    metric: &str,
) -> PyResult<Dict> {
    let primary = results(py, &primary_results)?;
    let baseline = results(py, &baseline_results)?;
    let comparison = aggregation::compute_comparison(&primary, &baseline, metric);
    Ok(Dict(write(py, &comparison)?.unbind()))
}

/// Rank results by a numeric metric, highest first unless `ascending`; each entry has `result`, `value` and `rank`.
#[pyfunction]
#[pyo3(signature = (results, metric, *, ascending = false))]
pub fn compute_rankings(
    py: Python<'_>,
    results: Dicts,
    metric: &str,
    ascending: bool,
) -> PyResult<Dicts> {
    let results = self::results(py, &results)?;
    let ranking = aggregation::compute_rankings(&results, metric, ascending);
    let entries = PyList::empty(py);
    for entry in ranking {
        let dict = PyDict::new(py);
        dict.set_item("result", write(py, entry.result)?)?;
        dict.set_item("value", entry.value)?;
        dict.set_item("rank", entry.rank)?;
        entries.append(dict)?;
    }
    Ok(Dicts(entries.into_any().unbind()))
}

/// `text` with LaTeX's special characters escaped.
#[pyfunction]
pub fn escape_latex(text: &str) -> String {
    renderers::escape_latex(text)
}

fn validation(py: Python<'_>, outcome: collector::SchemaValidation) -> PyResult<Dict> {
    Ok(Dict(write(py, &outcome)?.unbind()))
}

fn json(py: Python<'_>, held: Any) -> serde_json::Value {
    // Something with no JSON form is validated as `null`, which no schema accepts.
    to_json(held.0.bind(py)).unwrap_or(serde_json::Value::Null)
}

/// Check an evaluation result against its schema.
#[pyfunction]
pub fn validate_result(py: Python<'_>, result: Any) -> PyResult<Dict> {
    validation(py, collector::validate_result(&json(py, result)))
}

/// Check an evaluation case against its schema.
#[pyfunction]
pub fn validate_case(py: Python<'_>, evaluation_case: Any) -> PyResult<Dict> {
    validation(py, collector::validate_case(&json(py, evaluation_case)))
}

/// Check a subject registration against its schema.
#[pyfunction]
pub fn validate_sut_registration(py: Python<'_>, registration: Any) -> PyResult<Dict> {
    validation(
        py,
        collector::validate_sut_registration(&json(py, registration)),
    )
}

/// The JSON Schema of every input and output type, as published in `ppef.schema.json`.
#[pyfunction]
pub fn ppef_schema(py: Python<'_>) -> PyResult<Dict> {
    Ok(Dict(write(py, &crate::schemas::ppef_schema())?.unbind()))
}
