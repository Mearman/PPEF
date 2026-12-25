//! The strict schemas of the evaluator configurations, shared by the library, the CLI and the bindings.
//!
//! Each `parse_*` returns the normalised configuration: known keys in schema order, unknown keys rejected, stripped or kept as that schema does.

use serde_json::{Map, Value};

use super::schema::{Bound, ConfigError, Field, Refine, Schema, Unknown, Variant};

pub(crate) fn required(name: &'static str, schema: Schema) -> Field {
    Field {
        name,
        schema,
        optional: false,
        description: "",
    }
}

pub(crate) fn optional(name: &'static str, schema: Schema) -> Field {
    Field {
        name,
        schema,
        optional: true,
        description: "",
    }
}

pub(crate) fn text() -> Schema {
    Schema::String(0)
}

pub(crate) fn name() -> Schema {
    Schema::String(1)
}

pub(crate) fn any_number() -> Schema {
    Schema::Number {
        integer: false,
        bounds: Vec::new(),
    }
}

pub(crate) fn integer(bounds: Vec<Bound>) -> Schema {
    Schema::Number {
        integer: true,
        bounds,
    }
}

pub(crate) fn level() -> Schema {
    Schema::Number {
        integer: false,
        bounds: vec![Bound::Above(0.0), Bound::Below(1.0)],
    }
}

pub(crate) fn list(item: Schema, minimum: usize) -> Schema {
    Schema::Array {
        item: Box::new(item),
        minimum,
    }
}

pub(crate) fn record(value: Schema) -> Schema {
    Schema::Record(Box::new(value))
}

pub(crate) fn object(fields: Vec<Field>, unknown: Unknown) -> Schema {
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
        )
        .doc("Allowed values by key: caseClass, or a run configuration key"),
        optional(
            "parameterRanges",
            record(Schema::Tuple(vec![any_number(), any_number()])),
        )
        .doc("Inclusive [minimum, maximum] by run configuration key"),
    ]
}

fn claim_base() -> Vec<Field> {
    vec![
        required("claimId", name()).doc("Unique claim identifier"),
        required("description", name()),
        required(
            "scope",
            Schema::Enum(&["global", "caseClass", "parameterRange", "localStructure"]),
        )
        .doc("Scope of claim validity"),
        optional("tags", list(text(), 0)).doc("Tags for filtering"),
        optional("citation", text()).doc("Citation/reference for the claim"),
    ]
}

fn measured_claim() -> Vec<Field> {
    let mut setting = vec![
        required("settingId", name()).doc("Unique setting identifier"),
        optional("sut", name()),
        optional("baseline", name()).doc("Comparator; omit for an absolute claim"),
    ];
    setting.extend(scope_selection());
    let mut fields = claim_base();
    fields.extend(scope_selection());
    fields.extend([
        required("sut", name()),
        required("metric", name()).doc("Metric being assessed"),
        required("direction", Schema::Enum(&["greater", "less"])).doc("Asserted direction"),
        optional("settings", list(object(setting, Unknown::Reject), 1))
            .doc("Settings the claim is judged in"),
    ]);
    fields
}

fn evaluation_claim() -> Schema {
    let mut interval = measured_claim();
    interval.extend([
        optional("kind", Schema::Literal("interval")),
        optional("baseline", name()).doc("Comparator; omit for an absolute claim"),
        optional("threshold", any_number()).doc("Threshold on the difference, or on the value"),
        optional("significanceLevel", level()).doc("Primary level (default: 0.05)"),
        optional("secondarySignificanceLevel", level()).doc("Stricter level, reported"),
        optional("family", name()).doc("Benjamini-Hochberg family (default: metric)"),
        optional("pairing", Schema::Enum(&["paired", "independent"])).doc("Default: paired"),
        optional("pairingRationale", name()).doc("Why no pairing exists"),
    ]);
    let mut point = measured_claim();
    point.extend([
        required("kind", Schema::Literal("point")),
        required("threshold", any_number()).doc("Threshold on the difference, or on the value"),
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
        optional("documentation", documentation)
            .doc("Documented comparison with prior work; pending without one"),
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

pub(crate) fn claims_schema() -> Schema {
    configuration(
        vec![
            optional("$schema", text()).doc("JSON schema of the file, for editors"),
            required("claims", list(evaluation_claim(), 1)).doc("Claims to evaluate"),
            optional("significanceLevel", level()).doc("Primary level (default: 0.05)"),
            optional("secondarySignificanceLevel", level()).doc("Stricter level, reported"),
            optional("iterations", integer(vec![Bound::AtLeast(1.0)]))
                .doc("Bootstrap resamples (default: 10000)"),
            optional("seed", integer(Vec::new())).doc("Bootstrap seed (default: 42)"),
            optional("minObservations", integer(vec![Bound::AtLeast(5.0)]))
                .doc("Fewest observations that decide an interval claim (default: 5)"),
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

pub(crate) fn metrics_schema() -> Schema {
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
            required("criterionId", name()).doc("Unique criterion identifier"),
            required("description", name()),
            required(
                "type",
                Schema::Enum(&["threshold", "baseline", "target-range"]),
            ),
            required("metric", name()).doc("Metric being assessed"),
            required("sut", name()),
            optional("threshold", threshold).doc("Threshold on the difference, or on the value"),
            optional("baseline", baseline).doc("Comparator; omit for an absolute claim"),
            optional("targetRange", range).doc("Target range (required when type is target-range)"),
            optional("scopeConstraints", scope)
                .doc("Allowed values by key: caseClass, or a run configuration key"),
            optional("tags", list(text(), 0)).doc("Tags for filtering"),
        ],
        unknown: Unknown::Strip,
        refine: Some(refine),
    };
    configuration(
        vec![required("criteria", list(criterion, 1)).doc("Criteria to evaluate")],
        Unknown::Strip,
    )
}

pub(crate) fn robustness_schema() -> Schema {
    configuration(
        vec![
            required("metrics", list(name(), 1)),
            required("perturbations", list(name(), 1)).doc("Perturbations applied"),
            optional("intensityLevels", list(any_number(), 0)).doc("Intensity levels tested"),
            optional("runsPerLevel", integer(vec![Bound::AtLeast(1.0)]))
                .doc("Number of runs per perturbation level"),
        ],
        Unknown::Strip,
    )
}

pub(crate) fn exploratory_schema() -> Schema {
    configuration(
        vec![
            optional("metrics", list(name(), 0)),
            optional("suts", list(name(), 0)),
            optional(
                "metricDirections",
                record(Schema::Enum(&["higher-better", "lower-better"])),
            )
            .doc("Metric directions for ranking interpretation"),
            optional(
                "significanceLevel",
                Schema::Number {
                    integer: false,
                    bounds: vec![Bound::AtLeast(0.0), Bound::AtMost(1.0)],
                },
            )
            .doc("Primary level (default: 0.05)"),
            optional("computeCorrelations", Schema::Boolean)
                .doc("Whether to compute metric correlations"),
            optional("analyzeCaseClassEffects", Schema::Boolean)
                .doc("Whether to analyze case-class effects"),
        ],
        Unknown::Strip,
    )
}

pub(crate) fn custom_schema() -> Schema {
    configuration(
        vec![required("customType", name()).doc("Custom evaluator type name")],
        Unknown::Keep,
    )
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

/// The schema of one `{type, config}` entry of an experiment's `evaluators`.
pub(crate) fn evaluator_entry_schema() -> Schema {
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
    Schema::Discriminated {
        key: "type",
        variants: vec![
            entry("claims", claims_schema()),
            entry("metrics", metrics_schema()),
            entry("robustness", robustness_schema()),
            entry("exploratory", exploratory_schema()),
            entry("custom", custom_schema()),
        ],
    }
}

/// Parse `{type, config}`, validating the configuration by the schema of its type.
///
/// # Errors
/// Every issue with the entry.
pub fn parse_evaluator_entry(raw: &Value) -> Result<EvaluatorEntry, ConfigError> {
    let schema = evaluator_entry_schema();
    let mut parsed = schema.parse(raw)?;
    Ok(EvaluatorEntry {
        evaluation_type: parsed["type"].as_str().unwrap_or_default().to_owned(),
        config: parsed["config"].take(),
    })
}
