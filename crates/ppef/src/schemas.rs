//! JSON Schema: validation of the inputs and outputs an experiment declares, and the schema of the files `ppef` itself reads and writes.

use jsonschema::error::{TypeKind, ValidationErrorKind};
use jsonschema::{ValidationError, Validator};
use schemars::{JsonSchema, generate::SchemaSettings};
use serde_json::{Map, Value, json};

use crate::aggregation::{AggregatedResult, AggregationOutput, SummaryStats};
use crate::claims::ClaimEvaluationSummary;
use crate::cli::{ResultFile, experiment_schema};
use crate::evaluators::config::{
    claims_schema, custom_schema, exploratory_schema, metrics_schema, robustness_schema,
};
use crate::evaluators::{ExploratoryEvaluationSummary, MetricsEvaluationSummary};
use crate::executor::{ExecutorConfig, SchemaCompiler, SchemaValidator};
use crate::host::{HostError, HostResult};
use crate::robustness::RobustnessAnalysisOutput;
use crate::types::{CorrectnessResult, EvaluationResult, Provenance, RunContext};

/// Compiles the JSON Schemas of an experiment (draft 2020-12 unless `$schema` says otherwise). Remote references are not fetched.
#[derive(Debug, Clone, Copy, Default)]
pub struct JsonSchemaCompiler;

struct Compiled {
    validator: Validator,
    schema: Value,
}

impl SchemaCompiler for JsonSchemaCompiler {
    fn compile(&self, schema: &Value) -> HostResult<Box<dyn SchemaValidator>> {
        let validator =
            jsonschema::validator_for(schema).map_err(|error| HostError(error.to_string()))?;
        Ok(Box::new(Compiled {
            validator,
            schema: schema.clone(),
        }))
    }
}

fn type_name(value: &Value) -> &'static str {
    match value {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    }
}

/// `1 key` or `several keys`, quoted.
fn unrecognised(keys: &[String]) -> String {
    let noun = if keys.len() == 1 { "key" } else { "keys" };
    let names: Vec<String> = keys.iter().map(|key| format!("\"{key}\"")).collect();
    format!("Unrecognized {noun}: {}", names.join(", "))
}

impl Compiled {
    /// The path and message of one violation, worded as 2.x worded it for the common keywords.
    fn describe(&self, error: &ValidationError<'_>) -> (Vec<String>, String) {
        let instance = error.instance();
        let mut path: Vec<String> = error
            .instance_path()
            .as_str()
            .split('/')
            .skip(1)
            .map(|part| part.replace("~1", "/").replace("~0", "~"))
            .collect();
        let expected = |kind: &str| {
            format!(
                "Invalid input: expected {kind}, received {}",
                type_name(instance)
            )
        };
        let message = match error.kind() {
            ValidationErrorKind::Type {
                kind: TypeKind::Single(kind),
            } => {
                let kind = kind.to_string();
                if kind == "integer" && instance.is_number() {
                    expected("int")
                } else if kind == "integer" {
                    expected("number")
                } else {
                    expected(&kind)
                }
            }
            ValidationErrorKind::Required { property } => {
                let name = property.as_str().unwrap_or_default();
                // 2.x reported a missing property at its own path, with the type it should have had.
                let kind = error
                    .schema_path()
                    .as_str()
                    .strip_suffix("/required")
                    .and_then(|at| self.schema.pointer(at))
                    .and_then(|owner| owner.get("properties")?.get(name)?.get("type")?.as_str());
                path.push(name.to_owned());
                let kind = match kind {
                    Some("integer") => "number",
                    Some(kind) => kind,
                    None => "a value",
                };
                format!("Invalid input: expected {kind}, received undefined")
            }
            ValidationErrorKind::Enum { options } => {
                let options: Vec<String> = options
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(Value::to_string)
                    .collect();
                format!("Invalid option: expected one of {}", options.join("|"))
            }
            ValidationErrorKind::Constant { expected_value } => {
                format!("Invalid input: expected {expected_value}")
            }
            ValidationErrorKind::Minimum { limit } => {
                format!("Too small: expected number to be >={limit}")
            }
            ValidationErrorKind::Maximum { limit } => {
                format!("Too big: expected number to be <={limit}")
            }
            ValidationErrorKind::ExclusiveMinimum { limit } => {
                format!("Too small: expected number to be >{limit}")
            }
            ValidationErrorKind::ExclusiveMaximum { limit } => {
                format!("Too big: expected number to be <{limit}")
            }
            ValidationErrorKind::MinLength { limit } => {
                format!("Too small: expected string to have >={limit} characters")
            }
            ValidationErrorKind::MaxLength { limit } => {
                format!("Too big: expected string to have <={limit} characters")
            }
            ValidationErrorKind::MinItems { limit } => {
                format!("Too small: expected array to have >={limit} items")
            }
            ValidationErrorKind::MaxItems { limit } => {
                format!("Too big: expected array to have <={limit} items")
            }
            ValidationErrorKind::AdditionalProperties { unexpected } => unrecognised(unexpected),
            _ => error.to_string(),
        };
        (path, message)
    }
}

impl SchemaValidator for Compiled {
    fn validate(&self, value: &Value) -> Vec<String> {
        self.validator
            .iter_errors(value)
            .map(|error| {
                let (path, message) = self.describe(&error);
                if path.is_empty() {
                    format!("(root): {message}")
                } else {
                    format!("{}: {message}", path.join("."))
                }
            })
            .collect()
    }
}

/// The schema of a type as `ppef` writes it, with every reference inlined so that it stands alone under `$defs`.
fn output<T: JsonSchema>(title: &str) -> Value {
    let mut settings = SchemaSettings::draft2020_12().for_serialize();
    settings.inline_subschemas = true;
    settings.meta_schema = None;
    let mut schema = settings
        .into_generator()
        .into_root_schema_for::<T>()
        .to_value();
    without_absent_nulls(&mut schema);
    schema["title"] = json!(title);
    schema
}

fn titled(mut schema: Value, title: &str, description: &str) -> Value {
    schema["title"] = json!(title);
    schema["description"] = json!(description);
    schema
}

/// What editors show for each value of the enumerations.
const VALUE_DESCRIPTIONS: &[&[(&str, &str)]] = &[
    &[
        (
            "primary",
            "The system being evaluated; the novel algorithm or implementation",
        ),
        ("baseline", "A reference implementation for comparison"),
        ("oracle", "Ground truth provider; defines correct answers"),
    ],
    &[
        ("global", "Claim applies across all cases and conditions"),
        ("caseClass", "Claim applies within a specific case class"),
        ("parameterRange", "Claim applies within a parameter range"),
        (
            "localStructure",
            "Claim applies to local structural properties",
        ),
    ],
    &[
        ("higher-better", "Higher values indicate better performance"),
        ("lower-better", "Lower values indicate better performance"),
    ],
    &[
        ("gt", "Greater than"),
        ("gte", "Greater than or equal to"),
        ("lt", "Less than"),
        ("lte", "Less than or equal to"),
        ("eq", "Equal to"),
    ],
    &[
        (
            "threshold",
            "Compare a metric against a fixed threshold value",
        ),
        ("baseline", "Compare a metric against a baseline SUT"),
        (
            "target-range",
            "Check that a metric falls within a target range",
        ),
    ],
];

/// The strings an enumeration allows, however it is written.
fn enumerated(schema: &Value) -> Option<Vec<&str>> {
    if let Some(values) = schema.get("enum") {
        return values.as_array()?.iter().map(Value::as_str).collect();
    }
    if let Some(value) = schema.get("const") {
        return Some(vec![value.as_str()?]);
    }
    let choices = schema.get("oneOf")?.as_array()?;
    let values: Option<Vec<Vec<&str>>> = choices.iter().map(enumerated).collect();
    Some(values?.concat())
}

/// Describe each known enumeration value by value, and drop the `null` of properties that are omitted rather than written empty.
fn finish(schema: &mut Value) {
    let known = enumerated(schema).and_then(|values| {
        VALUE_DESCRIPTIONS.iter().find(|table| {
            table.len() == values.len() && table.iter().all(|(value, _)| values.contains(value))
        })
    });
    if let (Some(table), Some(object)) = (known, schema.as_object_mut()) {
        object.shift_remove("enum");
        object.insert("type".to_owned(), json!("string"));
        let choices = table
            .iter()
            .map(|(value, description)| json!({"const": value, "description": description}))
            .collect();
        object.insert("oneOf".to_owned(), Value::Array(choices));
        return;
    }
    match schema {
        Value::Object(object) => object.values_mut().for_each(finish),
        Value::Array(items) => items.iter_mut().for_each(finish),
        _ => {}
    }
}

/// An optional property of an output is left out when it has no value, so it is never `null`.
fn without_absent_nulls(schema: &mut Value) {
    let required: Vec<String> = schema["required"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|name| name.as_str().map(str::to_owned))
        .collect();
    if let Some(properties) = schema.get_mut("properties").and_then(Value::as_object_mut) {
        for (name, property) in properties {
            if required.contains(name) {
                continue;
            }
            if let Some(types) = property.get_mut("type").and_then(Value::as_array_mut) {
                types.retain(|kind| kind != "null");
                if let [only] = types.as_slice() {
                    property["type"] = only.clone();
                }
            }
            if let Some(choices) = property.get_mut("anyOf").and_then(Value::as_array_mut) {
                choices.retain(|choice| choice != &json!({"type": "null"}));
            }
        }
    }
    match schema {
        Value::Object(object) => object.values_mut().for_each(without_absent_nulls),
        Value::Array(items) => items.iter_mut().for_each(without_absent_nulls),
        _ => {}
    }
}

/// The settings an experiment has when it does not state them.
fn add_defaults(properties: &mut Value) {
    let executor = ExecutorConfig::default();
    let settings = &mut properties["executor"]["properties"];
    settings["continueOnError"]["default"] = json!(executor.continue_on_error);
    settings["repetitions"]["default"] = json!(executor.repetitions);
    settings["seedBase"]["default"] = json!(executor.seed_base as i64);
    settings["timeoutMs"]["default"] = json!(executor.timeout_ms);
    settings["collectProvenance"]["default"] = json!(executor.collect_provenance);
    properties["output"]["properties"]["format"]["default"] = json!("json-pretty");
    properties["output"]["properties"]["aggregate"]["default"] = json!(true);
}

/// The largest value editors accept for each integer setting that would otherwise be unbounded; [`INTEGER_LIMIT`] for the rest.
const INTEGER_LIMITS: &[(&str, u64)] = &[
    ("repetitions", 10_000),
    ("timeoutMs", 86_400_000),
    ("concurrency", 256),
    ("binaryTimeout", 86_400_000),
    ("runsPerLevel", 10_000),
];
const INTEGER_LIMIT: u64 = i32::MAX as u64;

/// Give every integer setting bounds, as the published schema always has. The program itself does not apply them.
fn bound_integers(schema: &mut Value) {
    if let Some(properties) = schema.get_mut("properties").and_then(Value::as_object_mut) {
        for (name, property) in properties {
            if property["type"] == "integer" && property.get("maximum").is_none() {
                let limit = INTEGER_LIMITS
                    .iter()
                    .find(|(setting, _)| setting == name)
                    .map_or(INTEGER_LIMIT, |(_, limit)| *limit);
                property["maximum"] = json!(limit);
            }
            // The smallest integer a double carries exactly, for a setting that may be negative.
            if property["type"] == "integer" && property.get("minimum").is_none() {
                property["minimum"] = json!(-((1_i64 << 53) - 1));
            }
        }
    }
    match schema {
        Value::Object(object) => object.values_mut().for_each(bound_integers),
        Value::Array(items) => items.iter_mut().for_each(bound_integers),
        _ => {}
    }
}

/// The content of `ppef.schema.json`: an experiment configuration at the root, and under `$defs` the standalone evaluator configurations and the output types.
pub fn ppef_schema() -> Value {
    let root = experiment_schema().to_json_schema();
    let example: Value = serde_json::from_str(include_str!("../data/example-experiment.json"))
        .expect("the embedded example is JSON");
    let mut schema = Map::new();
    schema.insert(
        "$schema".to_owned(),
        json!("https://json-schema.org/draft/2020-12/schema"),
    );
    schema.insert(
        "$id".to_owned(),
        json!(format!(
            "https://ppef.dev/schemas/v{}/ppef.schema.json",
            env!("CARGO_PKG_VERSION")
        )),
    );
    schema.insert("title".to_owned(), json!("ExperimentConfig"));
    schema.insert(
        "description".to_owned(),
        json!("PPEF experiment configuration"),
    );
    for key in ["type", "properties", "required", "additionalProperties"] {
        schema.insert(key.to_owned(), root[key].clone());
    }
    schema.insert("examples".to_owned(), json!([example]));

    let config = |schema: crate::evaluators::schema::Schema, name: &str, evaluator: &str| {
        titled(
            schema.to_json_schema(),
            name,
            &format!("Configuration for {evaluator}"),
        )
    };
    let definitions = [
        (
            "AggregatedResult",
            output::<AggregatedResult>("AggregatedResult"),
        ),
        (
            "AggregationOutput",
            output::<AggregationOutput>("AggregationOutput"),
        ),
        (
            "ClaimEvaluationSummary",
            output::<ClaimEvaluationSummary>("ClaimEvaluationSummary"),
        ),
        (
            "ClaimsEvaluatorConfig",
            config(
                claims_schema(),
                "ClaimsEvaluatorConfig",
                "the claims evaluator",
            ),
        ),
        (
            "CorrectnessResult",
            output::<CorrectnessResult>("CorrectnessResult"),
        ),
        (
            "CustomEvaluatorConfig",
            config(
                custom_schema(),
                "CustomEvaluatorConfig",
                "a custom evaluator",
            ),
        ),
        (
            "EvaluationResult",
            output::<EvaluationResult>("EvaluationResult"),
        ),
        (
            "ExploratoryEvaluationSummary",
            output::<ExploratoryEvaluationSummary>("ExploratoryEvaluationSummary"),
        ),
        (
            "ExploratoryEvaluatorConfig",
            config(
                exploratory_schema(),
                "ExploratoryEvaluatorConfig",
                "the exploratory evaluator",
            ),
        ),
        (
            "MetricsEvaluationSummary",
            output::<MetricsEvaluationSummary>("MetricsEvaluationSummary"),
        ),
        (
            "MetricsEvaluatorConfig",
            config(
                metrics_schema(),
                "MetricsEvaluatorConfig",
                "the metrics evaluator",
            ),
        ),
        ("Provenance", output::<Provenance>("Provenance")),
        ("ResultBatch", output::<ResultFile<'static>>("ResultBatch")),
        (
            "RobustnessAnalysisOutput",
            output::<RobustnessAnalysisOutput>("RobustnessAnalysisOutput"),
        ),
        (
            "RobustnessEvaluatorConfig",
            config(
                robustness_schema(),
                "RobustnessEvaluatorConfig",
                "the robustness evaluator",
            ),
        ),
        ("RunContext", output::<RunContext>("RunContext")),
        ("SummaryStats", output::<SummaryStats>("SummaryStats")),
    ];
    let definitions: Map<String, Value> = definitions
        .into_iter()
        .map(|(name, definition)| (name.to_owned(), definition))
        .collect();
    schema.insert("$defs".to_owned(), Value::Object(definitions));
    let mut schema = Value::Object(schema);
    add_defaults(&mut schema["properties"]);
    bound_integers(&mut schema);
    finish(&mut schema);
    schema
}

/// [`ppef_schema`] as the text of the committed file.
pub fn ppef_schema_text() -> String {
    let mut text = crate::json::to_string_pretty(&ppef_schema(), "  ")
        .expect("a JSON value always serialises");
    text.push('\n');
    text
}
