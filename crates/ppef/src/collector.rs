//! Collection, validation and querying of evaluation results.

mod result_collector;
mod schema;

pub use result_collector::{
    AggregationOptions, CollectorError, MetricSample, RESULT_COLLECTOR, ResultCollector,
    ResultFilter, ResultPredicate, ValidationError,
};
pub use schema::{SchemaValidation, validate_case, validate_result, validate_sut_registration};
