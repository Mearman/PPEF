//! The statistical procedures of the core.

use crate::statistical::{self, BootstrapOptions, StatisticalError};
use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;

use super::hints::Dict;
use super::value::write;

fn raised(error: StatisticalError) -> PyErr {
    PyValueError::new_err(error.to_string())
}

fn dict<T: serde::Serialize>(py: Python<'_>, value: &T) -> PyResult<Dict> {
    Ok(Dict(write(py, value)?.unbind()))
}

/// The arithmetic mean.
#[pyfunction]
pub fn mean(values: Vec<f64>) -> f64 {
    statistical::mean(&values)
}

/// The sample standard deviation.
#[pyfunction]
pub fn sample_std(values: Vec<f64>) -> f64 {
    statistical::sample_std(&values)
}

/// The Mann-Whitney U test of two independent samples.
#[pyfunction]
pub fn mann_whitney_u_test(
    py: Python<'_>,
    sample_a: Vec<f64>,
    sample_b: Vec<f64>,
) -> PyResult<Dict> {
    dict(py, &statistical::mann_whitney_u_test(&sample_a, &sample_b))
}

/// Cohen's d of two independent samples.
#[pyfunction]
pub fn cohens_d(sample_a: Vec<f64>, sample_b: Vec<f64>) -> f64 {
    statistical::cohens_d(&sample_a, &sample_b)
}

/// Cohen's d_z of paired differences, or `None` when it is undefined.
#[pyfunction]
pub fn cohens_dz(differences: Vec<f64>) -> Option<f64> {
    statistical::cohens_dz(&differences)
}

/// The 95% confidence interval of a sample's mean, as `lower` and `upper`.
#[pyfunction]
pub fn confidence_interval(py: Python<'_>, values: Vec<f64>) -> PyResult<Dict> {
    dict(
        py,
        &statistical::confidence_interval(&values).map_err(raised)?,
    )
}

/// The Wilcoxon signed-rank test of paired differences.
#[pyfunction]
pub fn wilcoxon_signed_rank(py: Python<'_>, differences: Vec<f64>) -> PyResult<Dict> {
    dict(py, &statistical::wilcoxon_signed_rank(&differences))
}

/// Benjamini-Hochberg adjusted p-values and the rejections at level `alpha`.
#[pyfunction]
pub fn benjamini_hochberg(py: Python<'_>, p_values: Vec<f64>, alpha: f64) -> PyResult<Dict> {
    dict(py, &statistical::benjamini_hochberg(&p_values, alpha))
}

fn options(iterations: Option<usize>, seed: Option<f64>, level: Option<f64>) -> BootstrapOptions {
    let defaults = BootstrapOptions::default();
    BootstrapOptions {
        iterations: iterations.unwrap_or(defaults.iterations),
        seed: seed.unwrap_or(defaults.seed),
        level: level.unwrap_or(defaults.level),
    }
}

/// The bias-corrected bootstrap interval of a mean.
#[pyfunction]
#[pyo3(signature = (values, *, iterations = None, seed = None, confidence_level = None))]
pub fn bootstrap_mean_interval(
    py: Python<'_>,
    values: Vec<f64>,
    iterations: Option<usize>,
    seed: Option<f64>,
    confidence_level: Option<f64>,
) -> PyResult<Dict> {
    let options = options(iterations, seed, confidence_level);
    dict(
        py,
        &statistical::bootstrap_mean_interval(&values, options).map_err(raised)?,
    )
}

/// The bias-corrected bootstrap interval of the difference of two independent samples' means.
#[pyfunction]
#[pyo3(signature = (sample_a, sample_b, *, iterations = None, seed = None, confidence_level = None))]
pub fn bootstrap_independent_difference_interval(
    py: Python<'_>,
    sample_a: Vec<f64>,
    sample_b: Vec<f64>,
    iterations: Option<usize>,
    seed: Option<f64>,
    confidence_level: Option<f64>,
) -> PyResult<Dict> {
    let options = options(iterations, seed, confidence_level);
    dict(
        py,
        &statistical::bootstrap_independent_difference_interval(&sample_a, &sample_b, options)
            .map_err(raised)?,
    )
}

/// The cumulative distribution function of the standard normal distribution.
#[pyfunction]
pub fn standard_normal_cdf(z: f64) -> f64 {
    statistical::standard_normal_cdf(z)
}

/// The quantile function of the standard normal distribution.
///
/// Raises `ValueError` unless `p` is strictly between 0 and 1.
#[pyfunction]
pub fn standard_normal_quantile(p: f64) -> PyResult<f64> {
    statistical::standard_normal_quantile(p).map_err(raised)
}

/// The normal approximation used by the Mann-Whitney U test.
#[pyfunction]
pub fn normal_cdf(z: f64) -> f64 {
    statistical::normal_cdf(z)
}

/// The seeded generator behind the bootstrap.
#[pyclass(module = "ppef")]
pub struct Random(statistical::Random);

#[pymethods]
impl Random {
    /// A generator for `seed`.
    #[new]
    fn new(seed: f64) -> Self {
        Self(statistical::create_random(seed))
    }

    /// The next 32-bit unsigned integer.
    fn next_u32(&mut self) -> u32 {
        self.0.next_u32()
    }
}
