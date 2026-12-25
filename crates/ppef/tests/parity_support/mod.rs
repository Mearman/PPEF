//! Replay of the fixtures recorded from `ppef@2.0.3`.
//!
//! Numbers JSON cannot carry are tagged: `{"$num": "NaN" | "Infinity" | "-Infinity" | "-0"}`. A thrown error is `{"$error": message}`.

#![allow(dead_code)]

use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize)]
pub struct Case {
    #[serde(rename = "fn")]
    pub function: String,
    pub name: String,
    pub args: Value,
    pub expected: Value,
}

#[derive(Deserialize)]
struct Fixtures {
    cases: Vec<Case>,
}

fn read(path: &str) -> String {
    let full = format!("{}/../../{path}", env!("CARGO_MANIFEST_DIR"));
    std::fs::read_to_string(&full).unwrap_or_else(|error| panic!("{full}: {error}"))
}

/// A JSON file relative to the repository root.
pub fn document(path: &str) -> Value {
    serde_json::from_str(&read(path)).unwrap()
}

/// Run `actual` on every recorded case of `area` and report all mismatches.
pub fn replay(area: &str, actual: impl Fn(&Case) -> Value) {
    replay_with(area, |case| case.expected.clone(), actual);
}

/// [`replay`] with the recorded expectation passed through `expected` first.
pub fn replay_with(area: &str, expected: impl Fn(&Case) -> Value, actual: impl Fn(&Case) -> Value) {
    let fixtures: Fixtures =
        serde_json::from_str(&read(&format!("fixtures/recorded/{area}.json"))).unwrap();
    assert!(!fixtures.cases.is_empty(), "no {area} cases");
    let failures: Vec<String> = fixtures
        .cases
        .iter()
        .filter_map(|case| {
            let got = actual(case);
            let want = expected(case);
            (!same(&got, &want)).then(|| {
                format!(
                    "{} {}\n  expected {want}\n  actual   {got}",
                    case.function, case.name
                )
            })
        })
        .collect();
    assert!(
        failures.is_empty(),
        "{} of {} cases differ:\n{}",
        failures.len(),
        fixtures.cases.len(),
        failures
            .iter()
            .take(8)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    );
}

/// Structural equality with numbers compared as doubles.
pub fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(a), Value::Number(b)) => {
            a.as_f64().map(f64::to_bits) == b.as_f64().map(f64::to_bits)
        }
        (Value::Array(a), Value::Array(b)) => {
            a.len() == b.len() && a.iter().zip(b).all(|(a, b)| same(a, b))
        }
        (Value::Object(a), Value::Object(b)) => {
            a.len() == b.len()
                && a.iter()
                    .all(|(key, value)| b.get(key).is_some_and(|other| same(value, other)))
        }
        _ => a == b,
    }
}

pub fn num(value: f64) -> Value {
    if value.is_nan() {
        json!({"$num": "NaN"})
    } else if value.is_infinite() {
        json!({"$num": if value > 0.0 { "Infinity" } else { "-Infinity" }})
    } else if value == 0.0 && value.is_sign_negative() {
        json!({"$num": "-0"})
    } else {
        json!(value)
    }
}

pub fn nums(values: &[f64]) -> Value {
    values.iter().copied().map(num).collect()
}

pub fn decode(value: &Value) -> f64 {
    match value.get("$num").and_then(Value::as_str) {
        Some("NaN") => f64::NAN,
        Some("Infinity") => f64::INFINITY,
        Some("-Infinity") => f64::NEG_INFINITY,
        Some("-0") => -0.0,
        _ => value
            .as_f64()
            .unwrap_or_else(|| panic!("not a number: {value}")),
    }
}

pub fn decode_all(value: &Value) -> Vec<f64> {
    value.as_array().unwrap().iter().map(decode).collect()
}

pub fn error(message: impl ToString) -> Value {
    json!({"$error": message.to_string()})
}

pub fn text(value: &Value) -> &str {
    value
        .as_str()
        .unwrap_or_else(|| panic!("not a string: {value}"))
}

pub fn from<T: serde::de::DeserializeOwned>(value: &Value) -> T {
    serde_json::from_value(value.clone()).unwrap_or_else(|error| panic!("{error}: {value}"))
}
