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
use crate::executor::{SchemaCompiler, SchemaValidator};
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
    schema["title"] = json!(title);
    schema
}

fn titled(mut schema: Value, title: &str, description: &str) -> Value {
    schema["title"] = json!(title);
    schema["description"] = json!(description);
    schema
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
    Value::Object(schema)
}

/// [`ppef_schema`] as the text of the committed file.
pub fn ppef_schema_text() -> String {
    let mut text = crate::json::to_string_pretty(&ppef_schema(), "  ")
        .expect("a JSON value always serialises");
    text.push('\n');
    text
}
