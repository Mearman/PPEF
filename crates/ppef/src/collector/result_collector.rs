//! The result collector.

use std::sync::Mutex;

use indexmap::IndexSet;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::statistical::ecmascript::property_order;
use crate::types::{EvaluationResult, ResultBatch, SutRole};

/// A custom criterion of a query.
pub type ResultPredicate = Box<dyn Fn(&EvaluationResult) -> bool>;

/// Criteria of a query. A criterion that is `None` or an empty string does not filter.
#[derive(Default)]
pub struct ResultFilter {
    pub sut: Option<String>,
    pub sut_role: Option<SutRole>,
    pub case_id: Option<String>,
    pub case_class: Option<String>,
    pub valid: Option<bool>,
    /// Keep results with this metric in `metrics.numeric`.
    pub has_metric: Option<String>,
    /// Keep results this returns true for.
    pub predicate: Option<ResultPredicate>,
}

/// How to aggregate collected results.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AggregationOptions {
    pub group_by_sut: Option<bool>,
    pub group_by_case_class: Option<bool>,
    pub metrics: Option<Vec<String>>,
}

/// One reason a result was rejected.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "wasm",
    derive(tsify::Tsify),
    tsify(hashmap_as_object, missing_as_null)
)]
pub struct ValidationError {
    pub field: String,
    pub message: String,
}

/// A result that could not be recorded.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CollectorError {
    #[error("Invalid result: {}", .0.iter().map(|e| format!("{}: {}", e.field, e.message)).collect::<Vec<_>>().join(", "))]
    InvalidResult(Vec<ValidationError>),
}

/// One run's value of a metric.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(
    feature = "wasm",
    derive(tsify::Tsify),
    tsify(hashmap_as_object, missing_as_null)
)]
pub struct MetricSample {
    pub run_id: String,
    pub value: f64,
}

/// Validating, queryable store of evaluation results, in recording order.
#[derive(Debug, Clone, Default)]
pub struct ResultCollector {
    results: Vec<EvaluationResult>,
}

/// The process-wide collector.
pub static RESULT_COLLECTOR: Mutex<ResultCollector> = Mutex::new(ResultCollector::new());

const SCHEMA_VERSION: &str = "1.0.0";

fn wanted(criterion: Option<&String>) -> Option<&str> {
    criterion
        .map(String::as_str)
        .filter(|text| !text.is_empty())
}

impl ResultCollector {
    /// An empty collector.
    pub const fn new() -> Self {
        Self {
            results: Vec::new(),
        }
    }

    /// Record one result.
    ///
    /// # Errors
    /// [`CollectorError::InvalidResult`] with every failure of [`Self::validate`].
    pub fn record(&mut self, result: EvaluationResult) -> Result<(), CollectorError> {
        let errors = self.validate(&result);
        if !errors.is_empty() {
            return Err(CollectorError::InvalidResult(errors));
        }
        self.results.push(result);
        Ok(())
    }

    /// Record results in order.
    ///
    /// # Errors
    /// Stops at the first invalid result; those before it stay recorded.
    pub fn record_batch(
        &mut self,
        results: impl IntoIterator<Item = EvaluationResult>,
    ) -> Result<(), CollectorError> {
        results
            .into_iter()
            .try_for_each(|result| self.record(result))
    }

    /// The reasons `result` cannot be recorded, empty when it can.
    pub fn validate(&self, result: &EvaluationResult) -> Vec<ValidationError> {
        let checks = [
            (result.run.run_id.is_empty(), "run.runId", "Missing run ID"),
            (
                result.run.sut.is_empty(),
                "run.sut",
                "Missing SUT identifier",
            ),
            (
                result.run.case_id.is_empty(),
                "run.caseId",
                "Missing case ID",
            ),
            (
                result.metrics.numeric.is_empty(),
                "metrics.numeric",
                "Missing numeric metrics",
            ),
            (
                result
                    .provenance
                    .runtime
                    .get("platform")
                    .is_some_and(String::is_empty),
                "provenance.runtime.platform",
                "Missing platform",
            ),
        ];
        checks
            .into_iter()
            .filter(|(failed, _, _)| *failed)
            .map(|(_, field, message)| ValidationError {
                field: field.to_owned(),
                message: message.to_owned(),
            })
            .collect()
    }

    /// The results matching every criterion of `filter`.
    pub fn query(&self, filter: &ResultFilter) -> Vec<&EvaluationResult> {
        self.results
            .iter()
            .filter(|result| {
                wanted(filter.sut.as_ref()).is_none_or(|sut| result.run.sut == sut)
                    && filter
                        .sut_role
                        .is_none_or(|role| result.run.sut_role == role)
                    && wanted(filter.case_id.as_ref()).is_none_or(|id| result.run.case_id == id)
                    && wanted(filter.case_class.as_ref())
                        .is_none_or(|class| result.run.case_class.as_deref() == Some(class))
                    && filter
                        .valid
                        .is_none_or(|valid| result.correctness.valid == valid)
                    && wanted(filter.has_metric.as_ref())
                        .is_none_or(|metric| result.metrics.numeric.contains_key(metric))
                    && filter.predicate.as_ref().is_none_or(|keep| keep(result))
            })
            .collect()
    }

    /// The results of one SUT.
    pub fn get_by_sut(&self, sut_id: &str) -> Vec<&EvaluationResult> {
        self.query(&ResultFilter {
            sut: Some(sut_id.to_owned()),
            ..ResultFilter::default()
        })
    }

    /// The results of one case class.
    pub fn get_by_case_class(&self, case_class: &str) -> Vec<&EvaluationResult> {
        self.query(&ResultFilter {
            case_class: Some(case_class.to_owned()),
            ..ResultFilter::default()
        })
    }

    /// SUT IDs, in order of first appearance.
    pub fn get_unique_suts(&self) -> Vec<String> {
        let suts: IndexSet<&String> = self.results.iter().map(|r| &r.run.sut).collect();
        suts.into_iter().cloned().collect()
    }

    /// Case classes, in order of first appearance.
    pub fn get_unique_case_classes(&self) -> Vec<String> {
        let classes: IndexSet<&String> = self
            .results
            .iter()
            .filter_map(|r| r.run.case_class.as_ref())
            .collect();
        classes.into_iter().cloned().collect()
    }

    /// Names in `metrics.numeric`, in order of first appearance.
    pub fn get_unique_metrics(&self) -> Vec<String> {
        let mut metrics = IndexSet::new();
        for result in &self.results {
            let names = property_order(result.metrics.numeric.keys().map(|name| (name, ())));
            metrics.extend(names.into_iter().map(|(name, ())| name.clone()));
        }
        metrics.into_iter().collect()
    }

    /// Every result.
    pub fn get_all(&self) -> &[EvaluationResult] {
        &self.results
    }

    /// Number of results.
    pub fn count(&self) -> usize {
        self.results.len()
    }

    /// Whether nothing is recorded.
    pub fn is_empty(&self) -> bool {
        self.results.is_empty()
    }

    /// Remove every result.
    pub fn clear(&mut self) {
        self.results.clear();
    }

    /// A copy of the results as a batch generated at `timestamp`, an ISO 8601 string such as [`crate::executor::platform::iso_timestamp`] gives. The core reads no clock, so that it also runs where there is none.
    pub fn serialize(
        &self,
        timestamp: String,
        metadata: Option<Map<String, Value>>,
    ) -> ResultBatch {
        ResultBatch {
            version: SCHEMA_VERSION.to_owned(),
            timestamp,
            results: self.results.clone(),
            metadata,
        }
    }

    /// Record the results of a batch, first clearing the collector unless `append`.
    ///
    /// # Errors
    /// As [`Self::record_batch`].
    pub fn load(&mut self, batch: ResultBatch, append: bool) -> Result<(), CollectorError> {
        if !append {
            self.clear();
        }
        self.record_batch(batch.results)
    }

    /// The value of a `metrics.numeric` metric in every result that has it.
    pub fn extract_metric(&self, metric_name: &str) -> Vec<MetricSample> {
        self.results
            .iter()
            .filter_map(|r| {
                r.metrics
                    .numeric
                    .get(metric_name)
                    .map(|value| MetricSample {
                        run_id: r.run.run_id.clone(),
                        value: *value,
                    })
            })
            .collect()
    }

    /// The values of a `metrics.numeric` metric over the results of one SUT.
    pub fn get_metric_values(&self, sut_id: &str, metric_name: &str) -> Vec<f64> {
        self.results
            .iter()
            .filter(|r| r.run.sut == sut_id)
            .filter_map(|r| r.metrics.numeric.get(metric_name).copied())
            .collect()
    }
}
