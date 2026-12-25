//! The boundary between the core and the language that defines subjects, cases, metrics and evaluators.
//!
//! Values that cross it are opaque to the core (a `serde_json::Value` for Rust and data-only callers, a JavaScript or Python object in the bindings), so a case may hand a subject a live resource such as a graph with methods.
//! Futures are not required to be `Send`, because JavaScript values are not.

use futures::future::LocalBoxFuture;
use indexmap::IndexMap;
use serde_json::{Map, Value};

use crate::types::{EvaluationCase, SutRegistration};

/// An error raised by host code; only its message is recorded.
#[derive(Debug, Clone, thiserror::Error)]
#[error("{0}")]
pub struct HostError(pub String);

/// Result of a call into host code.
pub type HostResult<T> = Result<T, HostError>;

/// A value owned by the host language.
pub trait HostValue: Clone + 'static {
    /// The JSON view used for schema validation; `None` when the value has no JSON form.
    fn to_json(&self) -> Option<Value>;

    /// The host value for a JSON value.
    fn from_json(value: &Value) -> Self;

    /// `inputs`, with `resource` as its `expander` when it has an `expander` property that is null. This is what an input schema validates.
    fn fill_expander(inputs: &Self, resource: &Self) -> Self;

    /// The argument of `Sut::run`: a shallow copy of `inputs`, after [`HostValue::fill_expander`], with `input` set to `resource`.
    fn combine(inputs: &Self, resource: &Self) -> Self;
}

impl HostValue for Value {
    fn to_json(&self) -> Option<Value> {
        Some(self.clone())
    }

    fn from_json(value: &Value) -> Self {
        value.clone()
    }

    fn fill_expander(inputs: &Self, resource: &Self) -> Self {
        let mut filled = inputs.clone();
        if let Some(expander) = filled
            .get_mut("expander")
            .filter(|expander| expander.is_null())
        {
            *expander = resource.clone();
        }
        filled
    }

    fn combine(inputs: &Self, resource: &Self) -> Self {
        let mut combined: Map<String, Value> = Self::fill_expander(inputs, resource)
            .as_object()
            .cloned()
            .unwrap_or_default();
        combined.insert("input".to_owned(), resource.clone());
        Value::Object(combined)
    }
}

/// An instantiated system under test.
pub trait Sut<V: HostValue> {
    /// Run the algorithm on `inputs`.
    fn run(&self, inputs: V) -> LocalBoxFuture<'_, HostResult<V>>;
}

/// A system under test with its registration metadata.
pub trait SutDefinition<V: HostValue> {
    /// Registration metadata.
    fn registration(&self) -> &SutRegistration;

    /// Instantiate the system, with per-run configuration overrides.
    ///
    /// # Errors
    /// Returns the host factory's error.
    fn create(&self, config: Option<&Map<String, Value>>) -> HostResult<Box<dyn Sut<V>>>;
}

/// An evaluation case and the loaders of its data.
pub trait CaseDefinition<V: HostValue> {
    /// The case specification.
    fn case(&self) -> &EvaluationCase;

    /// Load the primary resource; the executor calls this once per case and caches it.
    fn get_input(&self) -> LocalBoxFuture<'_, HostResult<V>>;

    /// The algorithm-specific inputs.
    ///
    /// # Errors
    /// Returns the host function's error.
    fn get_inputs(&self) -> HostResult<V>;
}

/// Derives numeric metrics from a subject's result.
pub trait MetricsExtractor<V: HostValue> {
    /// The metrics of `result`, in the order they are recorded.
    ///
    /// # Errors
    /// Returns the host function's error.
    fn extract(&self, result: &V) -> HostResult<IndexMap<String, f64>>;
}
