//! TypeScript declarations. None of these types is ever built: each derive declares the shape of a value that JavaScript owns, so that the generated signatures can name it.
//!
//! `any` and `Promise` are markers whose names are all the derive reads.

#![allow(
    dead_code,
    non_camel_case_types,
    non_snake_case,
    clippy::type_complexity
)]

use std::collections::HashMap;
use std::marker::PhantomData;

use crate::claims::ClaimEvaluation;
use crate::evaluators::{EvaluationSummary, OutputMetadata, ValidationResult};
use crate::executor::{ExecutionProgress, PlannedRun};
use crate::types::{EvaluationCase, EvaluationResult, SutRegistration};
use tsify::Tsify;

pub struct any;

pub struct Promise<T>(PhantomData<T>);

/// A JSON value.
#[derive(Tsify)]
pub struct Value(any);

/// An object with arbitrary properties.
#[derive(Tsify)]
#[tsify(hashmap_as_object)]
pub struct JsonObject(HashMap<String, any>);

/// Named numbers.
#[derive(Tsify)]
#[tsify(hashmap_as_object)]
pub struct Numbers(HashMap<String, f64>);

/// Named strings.
#[derive(Tsify)]
#[tsify(hashmap_as_object)]
pub struct Texts(HashMap<String, String>);

/// Named values of one type.
#[derive(Tsify)]
#[tsify(hashmap_as_object)]
pub struct Table<T>(HashMap<String, T>);

/// A system under test, as its factory returns it.
#[derive(Tsify)]
pub struct Sut {
    #[tsify(optional)]
    id: Option<String>,
    #[tsify(optional)]
    config: Option<JsonObject>,
    /// Run the algorithm on the case's inputs, with the case's resource as `inputs.input`.
    run: fn(any) -> any,
}

/// Instantiates a system under test with its configuration.
#[derive(Tsify)]
pub struct SutFactory(fn(JsonObject) -> Sut);

/// A system under test with its registration.
#[derive(Tsify)]
pub struct SutDefinition {
    registration: SutRegistration,
    factory: SutFactory,
}

/// An evaluation case and the loaders of its data.
#[derive(Tsify)]
#[serde(rename_all = "camelCase")]
pub struct CaseDefinition {
    case: EvaluationCase,
    /// Load the primary resource, which may be any live object; called once per case.
    get_input: fn() -> Promise<any>,
    /// The algorithm's inputs.
    get_inputs: fn() -> any,
}

/// Derives named numbers from a subject's result.
#[derive(Tsify)]
pub struct MetricsExtractor(fn(any) -> Numbers);

/// Callbacks of an execution.
#[derive(Tsify)]
#[serde(rename_all = "camelCase")]
pub struct RunObserver {
    /// Called with each result of a run that did not fail, one at a time; a promise is awaited, and a throw marks the run failed.
    #[tsify(optional)]
    on_result: Option<fn(EvaluationResult) -> any>,
    #[tsify(optional)]
    on_progress: Option<fn(ExecutionProgress) -> any>,
}

/// The envelope of every evaluator's output.
#[derive(Tsify)]
pub struct EvaluationOutput {
    r#type: String,
    version: String,
    timestamp: String,
    data: any,
    #[tsify(optional)]
    metadata: Option<OutputMetadata>,
}

/// An evaluator: a built-in one, or one written in JavaScript.
#[derive(Tsify)]
#[serde(rename_all = "camelCase")]
pub struct Evaluator {
    r#type: String,
    validate_config: fn(any) -> ValidationResult,
    evaluate: fn(any, any) -> EvaluationOutput,
    summarize: fn(EvaluationOutput) -> EvaluationSummary,
}

/// Which results `ResultCollector.query` keeps; every given field must match.
#[derive(Tsify)]
#[serde(rename_all = "camelCase")]
pub struct ResultFilter {
    #[tsify(optional)]
    sut: Option<String>,
    #[tsify(optional)]
    sut_role: Option<String>,
    #[tsify(optional)]
    case_id: Option<String>,
    #[tsify(optional)]
    case_class: Option<String>,
    #[tsify(optional)]
    valid: Option<bool>,
    #[tsify(optional)]
    has_metric: Option<String>,
    #[tsify(optional)]
    predicate: Option<fn(EvaluationResult) -> bool>,
}

/// A column of a table.
#[derive(Tsify)]
pub struct ColumnSpec {
    key: String,
    header: String,
    /// `left`, `center` or `right`.
    align: String,
    #[tsify(optional)]
    format: Option<fn(any) -> String>,
    #[tsify(optional)]
    bold: Option<bool>,
    #[tsify(optional)]
    sortable: Option<bool>,
}

/// How to draw a table from aggregates.
#[derive(Tsify)]
#[serde(rename_all = "camelCase")]
pub struct TableRenderSpec {
    id: String,
    filename: String,
    label: String,
    /// May contain `{NAME}` placeholders.
    caption: String,
    columns: Vec<ColumnSpec>,
    extract_data: fn(any) -> Vec<JsonObject>,
    #[tsify(optional)]
    sort_data: Option<fn(JsonObject, JsonObject) -> f64>,
    #[tsify(optional)]
    caption_placeholders: Option<Table<fn(any) -> String>>,
}

/// The claims of a summary table.
#[derive(Tsify)]
pub struct ClaimEvaluations(Vec<ClaimEvaluation>);

/// A list of planned runs.
#[derive(Tsify)]
pub struct PlannedRuns(Vec<PlannedRun>);
