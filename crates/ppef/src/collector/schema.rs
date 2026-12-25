//! Validators of untyped data against the framework's schema.
//!
//! As in the TypeScript original, an array counts as an object with none of the named properties.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::statistical::ecmascript::property_order;

/// Outcome of a validation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "wasm",
    derive(tsify::Tsify),
    tsify(hashmap_as_object, missing_as_null)
)]
pub struct SchemaValidation {
    pub valid: bool,
    pub errors: Vec<String>,
}

impl SchemaValidation {
    fn of(errors: Vec<String>) -> Self {
        Self {
            valid: errors.is_empty(),
            errors,
        }
    }
}

fn object(value: Option<&Value>) -> Option<&Value> {
    value.filter(|v| v.is_object() || v.is_array())
}

fn non_empty_string(value: &Value, key: &str) -> bool {
    value
        .get(key)
        .and_then(Value::as_str)
        .is_some_and(|text| !text.is_empty())
}

fn boolean(value: &Value, key: &str) -> bool {
    value.get(key).is_some_and(Value::is_boolean)
}

fn role(value: &Value, key: &str) -> bool {
    matches!(
        value.get(key).and_then(Value::as_str),
        Some("primary" | "baseline" | "oracle")
    )
}

/// Validate an evaluation result.
///
/// `metrics.numeric: null`, on which the TypeScript original throws a `TypeError`, is reported as not an object.
pub fn validate_result(result: &Value) -> SchemaValidation {
    let Some(result) = object(Some(result)) else {
        return SchemaValidation::of(vec!["Result must be an object".to_owned()]);
    };
    let mut errors = Vec::new();
    let mut require = |ok: bool, message: &str| {
        if !ok {
            errors.push(message.to_owned());
        }
    };

    match object(result.get("run")) {
        None => require(false, "Missing or invalid run context"),
        Some(run) => {
            require(
                non_empty_string(run, "runId"),
                "run.runId must be a non-empty string",
            );
            require(
                non_empty_string(run, "sut"),
                "run.sut must be a non-empty string",
            );
            require(
                role(run, "sutRole"),
                "run.sutRole must be 'primary', 'baseline', or 'oracle'",
            );
            require(
                non_empty_string(run, "caseId"),
                "run.caseId must be a non-empty string",
            );
        }
    }

    match object(result.get("correctness")) {
        None => require(false, "Missing or invalid correctness assessment"),
        Some(correctness) => {
            require(
                boolean(correctness, "expectedExists"),
                "correctness.expectedExists must be a boolean",
            );
            require(
                boolean(correctness, "producedOutput"),
                "correctness.producedOutput must be a boolean",
            );
            require(
                boolean(correctness, "valid"),
                "correctness.valid must be a boolean",
            );
        }
    }

    match object(result.get("metrics")) {
        None => require(false, "Missing or invalid metrics"),
        Some(metrics) => match object(metrics.get("numeric")) {
            None => require(false, "metrics.numeric must be an object"),
            Some(numeric) => {
                let entries: Vec<(String, &Value)> = match numeric {
                    Value::Array(items) => items
                        .iter()
                        .enumerate()
                        .map(|(index, item)| (index.to_string(), item))
                        .collect(),
                    other => other
                        .as_object()
                        .into_iter()
                        .flatten()
                        .map(|(key, item)| (key.clone(), item))
                        .collect(),
                };
                for (key, value) in property_order(entries) {
                    require(
                        value.is_number(),
                        &format!("metrics.numeric.{key} must be a finite number"),
                    );
                }
            }
        },
    }

    match object(result.get("provenance")) {
        None => require(false, "Missing or invalid provenance"),
        Some(provenance) => require(
            provenance
                .get("runtime")
                .is_some_and(|r| r.is_object() || r.is_array() || r.is_null()),
            "provenance.runtime must be an object",
        ),
    }

    SchemaValidation::of(errors)
}

/// Validate an evaluation case.
pub fn validate_case(evaluation_case: &Value) -> SchemaValidation {
    let Some(case) = object(Some(evaluation_case)) else {
        return SchemaValidation::of(vec!["Case must be an object".to_owned()]);
    };
    let mut errors = Vec::new();
    if !non_empty_string(case, "caseId") {
        errors.push("caseId must be a non-empty string".to_owned());
    }
    if object(case.get("inputs")).is_none() {
        errors.push("inputs must be an object".to_owned());
    }
    SchemaValidation::of(errors)
}

/// Validate a SUT registration.
pub fn validate_sut_registration(registration: &Value) -> SchemaValidation {
    let Some(registration) = object(Some(registration)) else {
        return SchemaValidation::of(vec!["Registration must be an object".to_owned()]);
    };
    let mut errors = Vec::new();
    for key in ["id", "name", "version"] {
        if !non_empty_string(registration, key) {
            errors.push(format!("{key} must be a non-empty string"));
        }
    }
    if !role(registration, "role") {
        errors.push("role must be 'primary', 'baseline', or 'oracle'".to_owned());
    }
    if object(registration.get("config")).is_none() {
        errors.push("config must be an object".to_owned());
    }
    if !registration.get("tags").is_some_and(Value::is_array) {
        errors.push("tags must be an array".to_owned());
    }
    SchemaValidation::of(errors)
}
