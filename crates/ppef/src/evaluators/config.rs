//! The strict schemas of the evaluator configurations, shared by the library, the CLI and the bindings.
//!
//! Each `parse_*` returns the normalised configuration: known keys in schema order, unknown keys rejected, stripped or kept as that schema does.

use serde_json::{Map, Value};

use super::schema::{Bound, ConfigError, Field, Refine, Schema, Unknown, Variant};

fn required(name: &'static str, schema: Schema) -> Field {
    Field {
        name,
        schema,
        optional: false,
    }
}

fn optional(name: &'static str, schema: Schema) -> Field {
    Field {
        name,
        schema,
        optional: true,
    }
}

fn text() -> Schema {
    Schema::String(0)
}

fn name() -> Schema {
    Schema::String(1)
}

fn any_number() -> Schema {
    Schema::Number {
        integer: false,
        bounds: Vec::new(),
    }
}

fn integer(bounds: Vec<Bound>) -> Schema {
    Schema::Number {
        integer: true,
        bounds,
    }
}

fn level() -> Schema {
    Schema::Number {
        integer: false,
        bounds: vec![Bound::Above(0.0), Bound::Below(1.0)],
    }
}

fn list(item: Schema, minimum: usize) -> Schema {
    Schema::Array {
        item: Box::new(item),
        minimum,
    }
}

fn record(value: Schema) -> Schema {
    Schema::Record(Box::new(value))
}

fn object(fields: Vec<Field>, unknown: Unknown) -> Schema {
    Schema::Object {
        fields,
        unknown,
        refine: None,
    }
}

/// The fields of every evaluator configuration, followed by `rest`.
fn configuration(rest: Vec<Field>, unknown: Unknown) -> Schema {
    let mut fields = vec![
        optional("name", text()),
        optional("description", text()),
        optional("options", record(Schema::Any)),
    ];
    fields.extend(rest);
    object(fields, unknown)
}

fn primitive() -> Schema {
    Schema::Union(vec![text(), any_number(), Schema::Boolean, Schema::Null])
}

fn scope_selection() -> [Field; 2] {
    [
        optional(
            "scopeConstraints",
            record(Schema::Union(vec![primitive(), list(primitive(), 0)])),
        ),
        optional(
            "parameterRanges",
            record(Schema::Tuple(vec![any_number(), any_number()])),
        ),
    ]
}

fn claim_base() -> Vec<Field> {
    vec![
        required("claimId", name()),
        required("description", name()),
        required(
            "scope",
            Schema::Enum(&["global", "caseClass", "parameterRange", "localStructure"]),
        ),
        optional("tags", list(text(), 0)),
        optional("citation", text()),
    ]
}

fn measured_claim() -> Vec<Field> {
    let mut setting = vec![
        required("settingId", name()),
        optional("sut", name()),
        optional("baseline", name()),
    ];
    setting.extend(scope_selection());
    let mut fields = claim_base();
    fields.extend(scope_selection());
    fields.extend([
        required("sut", name()),
        required("metric", name()),
        required("direction", Schema::Enum(&["greater", "less"])),
        optional("settings", list(object(setting, Unknown::Reject), 1)),
    ]);
    fields
}

fn evaluation_claim() -> Schema {
    let mut interval = measured_claim();
    interval.extend([
        optional("kind", Schema::Literal("interval")),
        optional("baseline", name()),
        optional("threshold", any_number()),
        optional("significanceLevel", level()),
        optional("secondarySignificanceLevel", level()),
        optional("family", name()),
        optional("pairing", Schema::Enum(&["paired", "independent"])),
        optional("pairingRationale", name()),
    ]);
    let mut point = measured_claim();
    point.extend([
        required("kind", Schema::Literal("point")),
        required("threshold", any_number()),
    ]);
    let documentation = object(
        vec![
            required(
                "outcome",
                Schema::Enum(&["satisfied", "violated", "inconclusive"]),
            ),
            required("comparison", name()),
            required("citations", list(name(), 1)),
        ],
        Unknown::Reject,
    );
    let mut documented = claim_base();
    documented.extend([
        required("kind", Schema::Literal("documented")),
        optional("documentation", documentation),
    ]);
    let variant = |tag, default, fields| Variant {
        tag,
        default,
        schema: object(fields, Unknown::Reject),
    };
    Schema::Discriminated {
        key: "kind",
        variants: vec![
            variant("interval", true, interval),
            variant("point", false, point),
            variant("documented", false, documented),
        ],
    }
}

fn claims_schema() -> Schema {
    configuration(
        vec![
            optional("$schema", text()),
            required("claims", list(evaluation_claim(), 1)),
            optional("significanceLevel", level()),
            optional("secondarySignificanceLevel", level()),
            optional("iterations", integer(vec![Bound::AtLeast(1.0)])),
            optional("seed", integer(Vec::new())),
            optional("minObservations", integer(vec![Bound::AtLeast(5.0)])),
        ],
        // A misspelt setting must not silently fall back to its default
        Unknown::Reject,
    )
}

/// Each criterion type requires its own block.
fn criterion_blocks(criterion: &Map<String, Value>) -> Vec<(&'static str, String)> {
    let kind = criterion.get("type").and_then(Value::as_str);
    [
        ("threshold", "threshold"),
        ("baseline", "baseline"),
        ("target-range", "targetRange"),
    ]
    .into_iter()
    .filter(|(required, block)| kind == Some(required) && !criterion.contains_key(*block))
    .map(|(required, block)| {
        let message = format!("Criterion type \"{required}\" requires the \"{block}\" field");
        (block, message)
    })
    .collect()
}

fn metrics_schema() -> Schema {
    let operator = || Schema::Enum(&["gt", "gte", "lt", "lte", "eq"]);
    let threshold = object(
        vec![
            required("operator", operator()),
            required("value", any_number()),
        ],
        Unknown::Strip,
    );
    let baseline = object(
        vec![required("sut", name()), required("operator", operator())],
        Unknown::Strip,
    );
    let range = object(
        vec![
            optional("min", any_number()),
            optional("max", any_number()),
            optional("minInclusive", Schema::Boolean),
            optional("maxInclusive", Schema::Boolean),
        ],
        Unknown::Strip,
    );
    let scope = object(
        vec![optional(
            "caseClass",
            Schema::Union(vec![text(), list(text(), 0)]),
        )],
        Unknown::Strip,
    );
    let refine: Refine = criterion_blocks;
    let criterion = Schema::Object {
        fields: vec![
            required("criterionId", name()),
            required("description", name()),
            required(
                "type",
                Schema::Enum(&["threshold", "baseline", "target-range"]),
            ),
            required("metric", name()),
            required("sut", name()),
            optional("threshold", threshold),
            optional("baseline", baseline),
            optional("targetRange", range),
            optional("scopeConstraints", scope),
            optional("tags", list(text(), 0)),
        ],
        unknown: Unknown::Strip,
        refine: Some(refine),
    };
    configuration(
        vec![required("criteria", list(criterion, 1))],
        Unknown::Strip,
    )
}

fn robustness_schema() -> Schema {
    configuration(
        vec![
            required("metrics", list(name(), 1)),
            required("perturbations", list(name(), 1)),
            optional("intensityLevels", list(any_number(), 0)),
            optional("runsPerLevel", integer(vec![Bound::AtLeast(1.0)])),
        ],
        Unknown::Strip,
    )
}

fn exploratory_schema() -> Schema {
    configuration(
        vec![
            optional("metrics", list(name(), 0)),
            optional("suts", list(name(), 0)),
            optional(
                "metricDirections",
                record(Schema::Enum(&["higher-better", "lower-better"])),
            ),
            optional(
                "significanceLevel",
                Schema::Number {
                    integer: false,
                    bounds: vec![Bound::AtLeast(0.0), Bound::AtMost(1.0)],
                },
            ),
            optional("computeCorrelations", Schema::Boolean),
            optional("analyzeCaseClassEffects", Schema::Boolean),
        ],
        Unknown::Strip,
    )
}

fn custom_schema() -> Schema {
    configuration(vec![required("customType", name())], Unknown::Keep)
}

/// Parse a claims configuration. Unknown keys are rejected, so that a misspelt or unsupported field cannot silently change an outcome.
///
/// # Errors
/// Every issue with the configuration.
pub fn parse_claims_config(raw: &Value) -> Result<Value, ConfigError> {
    claims_schema().parse(raw)
}

/// Parse a metrics configuration.
///
/// # Errors
/// Every issue with the configuration.
pub fn parse_metrics_config(raw: &Value) -> Result<Value, ConfigError> {
    metrics_schema().parse(raw)
}

/// Parse a robustness configuration.
///
/// # Errors
/// Every issue with the configuration.
pub fn parse_robustness_config(raw: &Value) -> Result<Value, ConfigError> {
    robustness_schema().parse(raw)
}

/// Parse an exploratory configuration.
///
/// # Errors
/// Every issue with the configuration.
pub fn parse_exploratory_config(raw: &Value) -> Result<Value, ConfigError> {
    exploratory_schema().parse(raw)
}

/// Parse a custom evaluator's configuration, keeping its own properties.
///
/// # Errors
/// Every issue with the configuration.
pub fn parse_custom_config(raw: &Value) -> Result<Value, ConfigError> {
    custom_schema().parse(raw)
}

/// An entry of an experiment's `evaluators` array.
#[derive(Debug, Clone, PartialEq)]
pub struct EvaluatorEntry {
    /// `claims`, `metrics`, `robustness`, `exploratory` or `custom`.
    pub evaluation_type: String,
    /// The normalised configuration.
    pub config: Value,
}

/// Parse `{type, config}`, validating the configuration by the schema of its type.
///
/// # Errors
/// Every issue with the entry.
pub fn parse_evaluator_entry(raw: &Value) -> Result<EvaluatorEntry, ConfigError> {
    let entry = |tag: &'static str, config: Schema| Variant {
        tag,
        default: false,
        schema: object(
            vec![
                required("type", Schema::Literal(tag)),
                required("config", config),
            ],
            Unknown::Strip,
        ),
    };
    let schema = Schema::Discriminated {
        key: "type",
        variants: vec![
            entry("claims", claims_schema()),
            entry("metrics", metrics_schema()),
            entry("robustness", robustness_schema()),
            entry("exploratory", exploratory_schema()),
            entry("custom", custom_schema()),
        ],
    };
    let mut parsed = schema.parse(raw)?;
    Ok(EvaluatorEntry {
        evaluation_type: parsed["type"].as_str().unwrap_or_default().to_owned(),
        config: parsed["config"].take(),
    })
}
