//! A validator for the subset of Zod 4 the evaluator configuration schemas use: the same normalised output (keys in schema order, unknown keys stripped, rejected or kept) and the same issues in the same order.

use serde_json::{Map, Value, json};

use crate::statistical::ecmascript;

/// Largest integer a double carries exactly, the bound of an integer field.
const MAX_SAFE_INTEGER: f64 = 9_007_199_254_740_991.0;

/// One problem with a configuration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigIssue {
    /// Keys and indices from the root.
    pub path: Vec<String>,
    pub message: String,
}

/// An invalid evaluator configuration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigError {
    lines: Vec<String>,
    /// The schema issues; empty when the evaluator's own rules rejected a well-formed configuration.
    pub issues: Vec<ConfigIssue>,
}

impl ConfigError {
    pub(super) fn schema(issues: Vec<ConfigIssue>) -> Self {
        let lines = issues
            .iter()
            .map(|i| format!("{}: {}", i.path.join("."), i.message))
            .collect();
        Self { lines, issues }
    }

    pub(super) fn semantic(errors: Vec<String>) -> Self {
        Self {
            lines: errors,
            issues: Vec::new(),
        }
    }
}

impl std::fmt::Display for ConfigError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Evaluator configuration validation failed:")?;
        for line in &self.lines {
            write!(f, "\n  - {line}")?;
        }
        Ok(())
    }
}

impl std::error::Error for ConfigError {}

#[derive(Clone, Copy)]
pub(crate) enum Bound {
    AtLeast(f64),
    Above(f64),
    AtMost(f64),
    Below(f64),
}

/// What an object does with keys its shape does not name.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Unknown {
    Strip,
    Reject,
    Keep,
}

pub(crate) struct Field {
    pub name: &'static str,
    pub schema: Schema,
    pub optional: bool,
    /// Shown by editors; it has no effect on validation.
    pub description: &'static str,
}

impl Field {
    /// The same field with its description.
    pub(crate) fn doc(mut self, description: &'static str) -> Self {
        self.description = description;
        self
    }
}

/// An extra rule over a whole object, giving `(key, message)` issues.
pub(crate) type Refine = fn(&Map<String, Value>) -> Vec<(&'static str, String)>;

/// A choice of a discriminated union.
pub(crate) struct Variant {
    pub tag: &'static str,
    /// Whether an absent discriminator also chooses it.
    pub default: bool,
    pub schema: Schema,
}

pub(crate) enum Schema {
    /// A string of at least this many characters.
    String(usize),
    Number {
        integer: bool,
        bounds: Vec<Bound>,
    },
    Boolean,
    Null,
    Enum(&'static [&'static str]),
    Literal(&'static str),
    Any,
    Array {
        item: Box<Schema>,
        minimum: usize,
    },
    Tuple(Vec<Schema>),
    Record(Box<Schema>),
    Union(Vec<Schema>),
    Object {
        fields: Vec<Field>,
        unknown: Unknown,
        refine: Option<Refine>,
    },
    /// The variant is chosen by the string under `key`.
    Discriminated {
        key: &'static str,
        variants: Vec<Variant>,
    },
}

struct Found {
    issue: ConfigIssue,
    /// Whether later checks of the enclosing value are skipped.
    aborts: bool,
}

#[derive(Default)]
struct Context {
    path: Vec<String>,
    found: Vec<Found>,
}

impl Context {
    fn report(&mut self, message: impl Into<String>, aborts: bool) {
        self.found.push(Found {
            issue: ConfigIssue {
                path: self.path.clone(),
                message: message.into(),
            },
            aborts,
        });
    }

    fn expected(&mut self, expected: &str, value: Option<&Value>) {
        let received = match value {
            None => "undefined",
            Some(Value::Null) => "null",
            Some(Value::Bool(_)) => "boolean",
            Some(Value::Number(_)) => "number",
            Some(Value::String(_)) => "string",
            Some(Value::Array(_)) => "array",
            Some(Value::Object(_)) => "object",
        };
        self.report(
            format!("Invalid input: expected {expected}, received {received}"),
            true,
        );
    }

    fn at<T>(&mut self, key: impl Into<String>, check: impl FnOnce(&mut Self) -> T) -> T {
        self.path.push(key.into());
        let result = check(self);
        self.path.pop();
        result
    }
}

fn options(values: &[&str]) -> String {
    let quoted: Vec<String> = values.iter().map(|v| format!("\"{v}\"")).collect();
    format!("Invalid option: expected one of {}", quoted.join("|"))
}

fn number(value: f64, integer: bool, bounds: &[Bound], context: &mut Context) {
    let text = ecmascript::number_to_string;
    if integer {
        if value.fract() != 0.0 {
            context.report("Invalid input: expected int, received number", true);
            return;
        }
        if value > MAX_SAFE_INTEGER {
            let limit = text(MAX_SAFE_INTEGER);
            context.report(format!("Too big: expected int to be <={limit}"), false);
        } else if value < -MAX_SAFE_INTEGER {
            let limit = text(-MAX_SAFE_INTEGER);
            context.report(format!("Too small: expected int to be >={limit}"), false);
        }
    }
    for bound in bounds {
        let failure = match *bound {
            Bound::AtLeast(b) => (value < b).then_some(("Too small", ">=", b)),
            Bound::Above(b) => (value <= b).then_some(("Too small", ">", b)),
            Bound::AtMost(b) => (value > b).then_some(("Too big", "<=", b)),
            Bound::Below(b) => (value >= b).then_some(("Too big", "<", b)),
        };
        if let Some((size, operator, limit)) = failure {
            let limit = text(limit);
            context.report(
                format!("{size}: expected number to be {operator}{limit}"),
                false,
            );
        }
    }
}

/// Zod runs a minimum-length check on anything that has a length, so a string where an array is wanted (or the reverse) can be both of the wrong type and too short.
fn minimum_length(value: Option<&Value>, minimum: usize, context: &mut Context) {
    let (length, kind, unit) = match value {
        Some(Value::String(text)) => (text.encode_utf16().count(), "string", "characters"),
        Some(Value::Array(items)) => (items.len(), "array", "items"),
        _ => return,
    };
    if length < minimum {
        context.report(
            format!("Too small: expected {kind} to have >={minimum} {unit}"),
            false,
        );
    }
}

impl Schema {
    /// The normalised copy of `value`, or every issue with it.
    pub(crate) fn parse(&self, value: &Value) -> Result<Value, ConfigError> {
        let mut context = Context::default();
        let output = self.check(Some(value), &mut context);
        if context.found.is_empty() {
            Ok(output)
        } else {
            Err(ConfigError::schema(
                context.found.into_iter().map(|f| f.issue).collect(),
            ))
        }
    }

    /// Check a value (`None` when absent). The return value means something only when no issue was reported.
    fn check(&self, value: Option<&Value>, context: &mut Context) -> Value {
        let copy = || value.cloned().unwrap_or(Value::Null);
        match self {
            Self::String(minimum) => {
                if !matches!(value, Some(Value::String(_))) {
                    context.expected("string", value);
                }
                minimum_length(value, *minimum, context);
                copy()
            }
            Self::Number { integer, bounds } => {
                match value.and_then(Value::as_f64) {
                    Some(found) => number(found, *integer, bounds, context),
                    None => context.expected("number", value),
                }
                copy()
            }
            Self::Boolean => {
                if !matches!(value, Some(Value::Bool(_))) {
                    context.expected("boolean", value);
                }
                copy()
            }
            Self::Null => {
                if !matches!(value, Some(Value::Null)) {
                    context.expected("null", value);
                }
                copy()
            }
            Self::Enum(values) => {
                if !value
                    .and_then(Value::as_str)
                    .is_some_and(|v| values.contains(&v))
                {
                    context.report(options(values), true);
                }
                copy()
            }
            Self::Literal(literal) => {
                if value.and_then(Value::as_str) != Some(literal) {
                    context.report(format!("Invalid input: expected \"{literal}\""), true);
                }
                copy()
            }
            Self::Any => copy(),
            Self::Array { item, minimum } => match value {
                Some(Value::Array(items)) => {
                    let output = items
                        .iter()
                        .enumerate()
                        .map(|(index, entry)| {
                            context.at(index.to_string(), |c| item.check(Some(entry), c))
                        })
                        .collect();
                    minimum_length(value, *minimum, context);
                    Value::Array(output)
                }
                _ => {
                    context.expected("array", value);
                    minimum_length(value, *minimum, context);
                    Value::Null
                }
            },
            Self::Tuple(schemas) => {
                match value {
                    Some(Value::Array(items)) => {
                        let length = schemas.len();
                        // Zod stops at a short tuple, and reports a long one before checking its items.
                        if items.len() < length {
                            context.report(
                                format!("Too small: expected array to have >={length} items"),
                                false,
                            );
                        } else {
                            if items.len() > length {
                                context.report(
                                    format!("Too big: expected array to have <={length} items"),
                                    false,
                                );
                            }
                            for (index, (schema, entry)) in schemas.iter().zip(items).enumerate() {
                                context.at(index.to_string(), |c| schema.check(Some(entry), c));
                            }
                        }
                    }
                    _ => context.expected("tuple", value),
                }
                copy()
            }
            Self::Record(schema) => match value {
                Some(Value::Object(map)) => Value::Object(
                    ecmascript::property_order(map)
                        .into_iter()
                        .map(|(key, entry)| {
                            let entry = context.at(key.clone(), |c| schema.check(Some(entry), c));
                            (key.clone(), entry)
                        })
                        .collect(),
                ),
                _ => {
                    context.expected("record", value);
                    Value::Null
                }
            },
            Self::Union(choices) => {
                for schema in choices {
                    let mut attempt = Context::default();
                    let output = schema.check(value, &mut attempt);
                    if attempt.found.is_empty() {
                        return output;
                    }
                }
                context.report("Invalid input", true);
                Value::Null
            }
            Self::Object {
                fields,
                unknown,
                refine,
            } => {
                let Some(Value::Object(map)) = value else {
                    context.expected("object", value);
                    return Value::Null;
                };
                let before = context.found.len();
                let mut output = Map::new();
                for field in fields {
                    let entry = map.get(field.name);
                    if entry.is_none() && field.optional {
                        continue;
                    }
                    let parsed = context.at(field.name, |c| field.schema.check(entry, c));
                    output.insert(field.name.to_owned(), parsed);
                }
                let extra: Vec<(&String, &Value)> = ecmascript::property_order(map)
                    .into_iter()
                    .filter(|(key, _)| fields.iter().all(|f| f.name != key.as_str()))
                    .collect();
                match unknown {
                    Unknown::Strip => {}
                    Unknown::Keep => {
                        output.extend(extra.iter().map(|(k, v)| ((*k).clone(), (*v).clone())));
                    }
                    Unknown::Reject if extra.is_empty() => {}
                    Unknown::Reject => {
                        let names: Vec<String> =
                            extra.iter().map(|(k, _)| format!("\"{k}\"")).collect();
                        let noun = if names.len() == 1 { "key" } else { "keys" };
                        context.report(format!("Unrecognized {noun}: {}", names.join(", ")), false);
                    }
                }
                if let Some(refine) = refine
                    && !context.found[before..].iter().any(|f| f.aborts)
                {
                    for (key, message) in refine(map) {
                        context.at(key, |c| c.report(message, false));
                    }
                }
                Value::Object(
                    ecmascript::property_order(&output)
                        .into_iter()
                        .map(|(key, entry)| (key.clone(), entry.clone()))
                        .collect(),
                )
            }
            Self::Discriminated { key, variants } => {
                let Some(Value::Object(map)) = value else {
                    context.expected("object", value);
                    return Value::Null;
                };
                let tag = map.get(*key);
                let chosen = variants.iter().find(|variant| match tag {
                    Some(tag) => tag.as_str() == Some(variant.tag),
                    None => variant.default,
                });
                if let Some(variant) = chosen {
                    return variant.schema.check(value, context);
                }
                let names: Vec<String> = variants
                    .iter()
                    .flat_map(|variant| {
                        std::iter::once(variant.tag).chain(variant.default.then_some("undefined"))
                    })
                    .map(|name| format!("'{name}'"))
                    .collect();
                let message = format!(
                    "Invalid discriminator value. Expected {}",
                    names.join(" | ")
                );
                context.at(*key, |c| c.report(message, true));
                Value::Null
            }
        }
    }
}

/// The JSON Schema (draft 2020-12) that describes what [`Schema::parse`] accepts.
///
/// Objects that strip unknown keys are described as closed, so that an editor reports a key the program would ignore.
impl Schema {
    pub(crate) fn to_json_schema(&self) -> Value {
        match self {
            Self::String(0) => json!({"type": "string"}),
            Self::String(minimum) => json!({"type": "string", "minLength": minimum}),
            Self::Number { integer, bounds } => {
                let mut schema = json!({"type": if *integer { "integer" } else { "number" }});
                for bound in bounds {
                    let (key, limit) = match *bound {
                        Bound::AtLeast(limit) => ("minimum", limit),
                        Bound::Above(limit) => ("exclusiveMinimum", limit),
                        Bound::AtMost(limit) => ("maximum", limit),
                        Bound::Below(limit) => ("exclusiveMaximum", limit),
                    };
                    schema[key] = if *integer {
                        json!(limit as i64)
                    } else {
                        json!(limit)
                    };
                }
                schema
            }
            Self::Boolean => json!({"type": "boolean"}),
            Self::Null => json!({"type": "null"}),
            Self::Enum(values) => json!({"type": "string", "enum": values}),
            Self::Literal(literal) => json!({"type": "string", "const": literal}),
            Self::Any => json!({}),
            Self::Array { item, minimum } => {
                let mut schema = json!({"type": "array", "items": item.to_json_schema()});
                if *minimum > 0 {
                    schema["minItems"] = json!(minimum);
                }
                schema
            }
            Self::Tuple(items) => json!({
                "type": "array",
                "prefixItems": items.iter().map(Self::to_json_schema).collect::<Vec<_>>(),
                "minItems": items.len(),
                "maxItems": items.len(),
            }),
            Self::Record(value) => {
                json!({"type": "object", "additionalProperties": value.to_json_schema()})
            }
            Self::Union(choices) => {
                json!({"anyOf": choices.iter().map(Self::to_json_schema).collect::<Vec<_>>()})
            }
            Self::Object {
                fields,
                unknown,
                refine,
            } => {
                let mut properties = Map::new();
                for field in fields {
                    let mut property = field.schema.to_json_schema();
                    if !field.description.is_empty() {
                        property["description"] = json!(field.description);
                    }
                    properties.insert(field.name.to_owned(), property);
                }
                let required: Vec<&str> = fields
                    .iter()
                    .filter(|field| !field.optional)
                    .map(|field| field.name)
                    .collect();
                let mut schema = json!({"type": "object", "properties": properties});
                if !required.is_empty() {
                    schema["required"] = json!(required);
                }
                if *unknown != Unknown::Keep {
                    schema["additionalProperties"] = json!(false);
                }
                // The only rule JSON Schema can express is that a criterion type requires its block.
                if refine.is_some() && fields.iter().any(|field| field.name == "targetRange") {
                    schema["allOf"] = [
                        ("threshold", "threshold"),
                        ("baseline", "baseline"),
                        ("target-range", "targetRange"),
                    ]
                    .into_iter()
                    .map(|(kind, block)| {
                        json!({
                            "if": {"properties": {"type": {"const": kind}}, "required": ["type"]},
                            "then": {"required": [block]},
                        })
                    })
                    .collect();
                }
                schema
            }
            Self::Discriminated { variants, .. } => json!({
                "oneOf": variants
                    .iter()
                    .map(|variant| variant.schema.to_json_schema())
                    .collect::<Vec<_>>()
            }),
        }
    }
}
