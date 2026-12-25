//! The experiment configuration file: its schema, validation and typed form.

use indexmap::IndexSet;
use serde::Deserialize;
use serde_json::{Map, Value};

use super::host::CliHost;
use crate::evaluators::config::{
    evaluator_entry_schema, integer, list, name, object, optional, record, required, text,
};
use crate::evaluators::schema::{Bound, ConfigError, Schema, Unknown};
use crate::host::{HostError, HostResult, HostValue};
use crate::types::SutRole;

/// The `experiment` object of a configuration.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct ExperimentMeta {
    pub name: String,
    pub description: Option<String>,
    pub version: Option<String>,
}

/// The `registration` object of a subject.
#[derive(Debug, Clone, PartialEq, serde::Serialize, Deserialize)]
pub struct SutConfigRegistration {
    pub name: String,
    pub version: String,
    pub role: SutRole,
    #[serde(default)]
    pub tags: Vec<String>,
    pub description: Option<String>,
}

/// How a subject is run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SutKind {
    Module,
    Binary,
}

/// One entry of `suts`.
#[derive(Debug, Clone, PartialEq, serde::Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SutConfig {
    pub id: String,
    pub module: String,
    pub export_name: String,
    #[serde(default)]
    pub config: Map<String, Value>,
    #[serde(rename = "type")]
    pub kind: Option<SutKind>,
    pub binary_command: Option<String>,
    pub binary_args: Option<Vec<String>>,
    pub binary_input_format: Option<crate::executor::binary::IoFormat>,
    pub binary_output_format: Option<crate::executor::binary::IoFormat>,
    pub binary_timeout: Option<f64>,
    pub registration: SutConfigRegistration,
    pub output_schema: Option<Value>,
}

/// One entry of `cases`.
#[derive(Debug, Clone, PartialEq, serde::Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CaseConfig {
    pub id: String,
    pub module: String,
    pub export_name: String,
    pub input_schema: Option<Value>,
}

/// The `metricsExtractor` object.
#[derive(Debug, Clone, PartialEq, serde::Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MetricsExtractorConfig {
    pub module: String,
    pub export_name: String,
}

/// The parts of a validated configuration that have a fixed type.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExperimentConfig {
    pub experiment: ExperimentMeta,
    pub suts: Vec<SutConfig>,
    pub cases: Vec<CaseConfig>,
    pub metrics_extractor: MetricsExtractorConfig,
}

/// A configuration file that has been read, validated and located.
#[derive(Debug, Clone)]
pub struct LoadedConfig {
    pub config: ExperimentConfig,
    /// The file's JSON as written, which keeps keys the schema does not name, such as the executor's memory thresholds.
    pub raw: Value,
    /// The directory of the file, against which module paths are resolved.
    pub base_dir: String,
    pub config_path: String,
}

fn non_negative(minimum: f64) -> Schema {
    integer(vec![Bound::AtLeast(minimum)])
}

/// A JSON Schema given inline.
fn json_schema() -> Schema {
    record(Schema::Any)
}

fn closed(fields: Vec<crate::evaluators::schema::Field>) -> Schema {
    object(fields, Unknown::Strip)
}

fn duplicates(config: &Map<String, Value>) -> Vec<(&'static str, String)> {
    let mut found = Vec::new();
    for (key, noun) in [("suts", "SUT"), ("cases", "case")] {
        let mut seen = IndexSet::new();
        let ids = config
            .get(key)
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|entry| entry.get("id").and_then(Value::as_str));
        for id in ids {
            if !seen.insert(id) {
                found.push((key, format!("Duplicate {noun} ID: {id}")));
            }
        }
    }
    found
}

/// The schema of an experiment configuration file, from which both validation and `ppef.schema.json` come.
pub(crate) fn experiment_schema() -> Schema {
    let meta = closed(vec![
        required("name", name()).doc("Human-readable experiment name"),
        optional("description", text()).doc("Experiment description"),
        optional("version", text()).doc("Experiment version string"),
    ]);
    let schemas = closed(vec![
        optional("input", json_schema()).doc("Schema for case inputs"),
        optional("output", json_schema()).doc("Schema for SUT outputs"),
    ]);
    let executor = closed(vec![
        optional("continueOnError", Schema::Boolean)
            .doc("Continue execution if a single run fails"),
        optional("repetitions", non_negative(1.0)).doc("Number of repetitions per case"),
        optional("seedBase", non_negative(0.0)).doc("Random seed base"),
        optional("timeoutMs", non_negative(0.0))
            .doc("Timeout per run in milliseconds (0 = no timeout)"),
        optional("collectProvenance", Schema::Boolean)
            .doc("Whether to collect provenance information"),
        optional("concurrency", non_negative(1.0)).doc("Number of concurrent runs"),
    ]);
    let format = || Schema::Enum(&["json", "raw", "lines"]);
    let registration = closed(vec![
        required("name", name()).doc("Human-readable SUT name"),
        required("version", name()).doc("SUT version string"),
        required("role", Schema::Enum(&["primary", "baseline", "oracle"]))
            .doc("Role of the SUT in evaluation"),
        optional("tags", list(text(), 0)).doc("Searchable tags"),
        optional("description", text()).doc("Optional SUT description"),
    ]);
    let sut = closed(vec![
        required("id", name()).doc("Unique SUT identifier"),
        required("module", name()).doc("Path to module file (relative to config file)"),
        required("exportName", name()).doc("Name of the export to use as factory"),
        optional("config", record(Schema::Any)).doc("Optional configuration to pass to factory"),
        optional("type", Schema::Enum(&["module", "binary"]))
            .doc("SUT type: \"module\" (default) or \"binary\""),
        optional("binaryCommand", text()).doc("Command to execute (when type=\"binary\")"),
        optional("binaryArgs", list(text(), 0)).doc("Arguments to pass to binary command"),
        optional("binaryInputFormat", format()).doc("How to serialize inputs to stdin"),
        optional("binaryOutputFormat", format()).doc("How to deserialize stdout"),
        optional("binaryTimeout", non_negative(0.0))
            .doc("Binary SUT timeout per run in milliseconds"),
        required("registration", registration).doc("SUT registration metadata"),
        optional("outputSchema", json_schema())
            .doc("Per-SUT output schema (overrides schemas.output)"),
    ]);
    let case = closed(vec![
        required("id", name()).doc("Unique case identifier"),
        required("module", name()).doc("Path to module file (relative to config file)"),
        required("exportName", name()).doc("Name of the export to use as case factory"),
        optional("inputSchema", json_schema())
            .doc("Per-case input schema (overrides schemas.input)"),
    ]);
    let metrics = closed(vec![
        required("module", name()).doc("Path to module file (relative to config file)"),
        required("exportName", name()).doc("Name of the export to use as metrics extractor"),
    ]);
    let output = closed(vec![
        optional("path", text()).doc("Output directory path"),
        optional("format", Schema::Enum(&["json", "json-pretty"])).doc("Output format"),
        optional("aggregate", Schema::Boolean).doc("Whether to aggregate results"),
    ]);
    Schema::Object {
        fields: vec![
            required("experiment", meta).doc("Experiment metadata"),
            optional("schemas", schemas).doc("Optional JSON Schemas for input/output validation"),
            required("executor", executor).doc("Executor configuration"),
            required("suts", list(sut, 0)).doc("Systems Under Test to evaluate"),
            required("cases", list(case, 0)).doc("Test cases to run"),
            required("metricsExtractor", metrics).doc("Metrics extractor configuration"),
            required("output", output).doc("Output configuration"),
            optional("evaluators", list(evaluator_entry_schema(), 0))
                .doc("Evaluator configurations to run after experiment completion"),
        ],
        unknown: Unknown::Strip,
        refine: Some(duplicates),
    }
}

fn describe(error: &ConfigError) -> String {
    let lines: String = error
        .issues
        .iter()
        .map(|issue| {
            if issue.path.is_empty() {
                format!("\n  - {}", issue.message)
            } else {
                format!("\n  - {}: {}", issue.path.join("."), issue.message)
            }
        })
        .collect();
    format!("Configuration validation failed:{lines}")
}

/// Write each number that has no fraction as an integer, so that `3.0` reads into an integer field.
pub(super) fn integral(value: &Value) -> Value {
    match value {
        Value::Number(number) => match number.as_f64() {
            Some(float) if float.fract() == 0.0 && float.abs() < 9.0e15 => {
                Value::from(float as i64)
            }
            _ => value.clone(),
        },
        Value::Array(items) => Value::Array(items.iter().map(integral).collect()),
        Value::Object(map) => Value::Object(
            map.iter()
                .map(|(key, entry)| (key.clone(), integral(entry)))
                .collect(),
        ),
        other => other.clone(),
    }
}

/// Validate the JSON of a configuration file and give its typed form.
///
/// # Errors
/// `Configuration validation failed:` followed by one line per issue.
pub fn validate_config(raw: &Value) -> HostResult<ExperimentConfig> {
    experiment_schema()
        .parse(raw)
        .map_err(|error| HostError(describe(&error)))?;
    ExperimentConfig::deserialize(raw).map_err(|error| HostError(error.to_string()))
}

/// Read and validate the configuration file at `path`, writing its warnings to standard error.
///
/// # Errors
/// When the file cannot be read, is not JSON or is not a valid configuration.
pub async fn load_config<V: HostValue>(
    host: &dyn CliHost<V>,
    path: &str,
) -> HostResult<LoadedConfig> {
    let config_path = host.resolve(None, path);
    let content = host.file_system().read_file(&config_path).await?;
    let raw: Value =
        serde_json::from_str(&content).map_err(|error| HostError(error.to_string()))?;
    let config = validate_config(&raw)?;
    for (empty, noun) in [
        (config.suts.is_empty(), "SUTs"),
        (config.cases.is_empty(), "cases"),
    ] {
        if empty {
            host.err(&format!(
                "Warning: No {noun} configured - experiment will have nothing to execute"
            ));
        }
    }
    Ok(LoadedConfig {
        config,
        raw,
        base_dir: host.parent(&config_path),
        config_path,
    })
}
