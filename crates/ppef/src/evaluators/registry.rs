//! The evaluators available by type, built-in and custom.

use std::rc::Rc;

use indexmap::IndexMap;

use super::claims::ClaimsEvaluator;
use super::exploratory::ExploratoryEvaluator;
use super::metrics::MetricsEvaluator;
use super::robustness::RobustnessEvaluator;
use super::types::{Evaluator, EvaluatorError};

/// Evaluators keyed by [`Evaluator::evaluation_type`], in registration order. It is a value the caller owns, not process-wide state.
#[derive(Clone, Default)]
pub struct EvaluatorRegistry {
    evaluators: IndexMap<String, Rc<dyn Evaluator>>,
}

impl EvaluatorRegistry {
    /// An empty registry.
    pub fn new() -> Self {
        Self::default()
    }

    /// A registry holding the claims, robustness, metrics and exploratory evaluators.
    pub fn with_built_ins() -> Self {
        let mut registry = Self::new();
        registry.register_built_ins();
        registry
    }

    /// Register the four built-in evaluators, replacing any of the same types.
    pub fn register_built_ins(&mut self) {
        self.register(Rc::new(ClaimsEvaluator));
        self.register(Rc::new(RobustnessEvaluator));
        self.register(Rc::new(MetricsEvaluator));
        self.register(Rc::new(ExploratoryEvaluator));
    }

    /// Register an evaluator. Returns the one of the same type that it replaced, so that the caller can report it.
    pub fn register(&mut self, evaluator: Rc<dyn Evaluator>) -> Option<Rc<dyn Evaluator>> {
        self.evaluators
            .insert(evaluator.evaluation_type().to_owned(), evaluator)
    }

    /// The evaluator of a type.
    pub fn get(&self, evaluation_type: &str) -> Option<&Rc<dyn Evaluator>> {
        self.evaluators.get(evaluation_type)
    }

    /// The evaluator of a type, which must be registered.
    ///
    /// # Errors
    /// [`EvaluatorError::NotFound`].
    pub fn get_or_error(
        &self,
        evaluation_type: &str,
    ) -> Result<&Rc<dyn Evaluator>, EvaluatorError> {
        self.get(evaluation_type)
            .ok_or_else(|| EvaluatorError::NotFound(evaluation_type.to_owned()))
    }

    /// The registered types.
    pub fn types(&self) -> Vec<&str> {
        self.evaluators.keys().map(String::as_str).collect()
    }

    /// Whether a type is registered.
    pub fn has(&self, evaluation_type: &str) -> bool {
        self.evaluators.contains_key(evaluation_type)
    }

    /// Remove an evaluator; whether there was one.
    pub fn unregister(&mut self, evaluation_type: &str) -> bool {
        self.evaluators.shift_remove(evaluation_type).is_some()
    }

    /// Remove every evaluator.
    pub fn clear(&mut self) {
        self.evaluators.clear();
    }

    /// Number of registered evaluators.
    pub fn len(&self) -> usize {
        self.evaluators.len()
    }

    /// Whether nothing is registered.
    pub fn is_empty(&self) -> bool {
        self.evaluators.is_empty()
    }
}
