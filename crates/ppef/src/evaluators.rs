//! Evaluators decide something about results: claims, metric criteria, robustness under perturbations and hypothesis-free exploration.
//!
//! Each built-in has a typed `evaluate_typed` on Rust structs and implements the object-safe [`Evaluator`] trait over JSON values, which is also what a host language implements for a custom evaluator. [`prepare_evaluator`] is the strictly validated route used for configuration files.

mod claims;
mod comparison;
pub(crate) mod config;
mod exploratory;
mod metrics;
mod observations;
mod registry;
mod robustness;
mod runner;
pub(crate) mod schema;
mod types;

pub use claims::{ClaimsEvaluator, ClaimsEvaluatorConfig, MINIMUM_OBSERVATIONS};
pub use comparison::{Comparison, Correctable, compare_observations, correct_families};
pub use config::{
    EvaluatorEntry, parse_claims_config, parse_custom_config, parse_evaluator_entry,
    parse_exploratory_config, parse_metrics_config, parse_robustness_config,
};
pub use exploratory::{
    CaseClassEffect, ExploratoryEvaluationSummary, ExploratoryEvaluator,
    ExploratoryEvaluatorConfig, ExploratoryTotals, MetricCorrelation, MetricDirection,
    PairwiseComparison, SutMetricRanking,
};
pub use metrics::{
    BaselineRule, CaseClassConstraint, ComparisonOperator, CriterionStatus, ExpectedOutcome,
    MetricsCriterion, MetricsCriterionResult, MetricsCriterionType, MetricsEvaluationSummary,
    MetricsEvaluator, MetricsEvaluatorConfig, MetricsSummaryTotals, ObservedMetric, TargetRange,
    ThresholdRule,
};
pub use observations::in_scope;
pub use registry::EvaluatorRegistry;
pub use robustness::{RobustnessEvaluator, RobustnessEvaluatorConfig};
pub use runner::{EvaluatorInput, PreparedEvaluator, prepare_evaluator};
pub use schema::{ConfigError, ConfigIssue};
pub use types::{
    ContextMetadata, EvaluationContext, EvaluationOutput, EvaluationSummary, Evaluator,
    EvaluatorError, OutputMetadata, ValidationResult,
};
