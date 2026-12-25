//! Selection of the runs a claim covers. Per-case observations are those of [`crate::aggregation`].

use indexmap::IndexMap;
use serde_json::Value;

use crate::claims::ScopeSelection;
use crate::types::EvaluationResult;

/// Equality of `Array.prototype.includes` for values read from JSON: objects and arrays never match.
fn same_primitive(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(a), Value::Number(b)) => a.as_f64() == b.as_f64(),
        (Value::Array(_) | Value::Object(_), _) => false,
        _ => a == b,
    }
}

/// Whether every constraint and range of the selections holds for a run. A later selection overrides the keys it shares with an earlier one.
fn selected(result: &EvaluationResult, selections: &[&ScopeSelection]) -> bool {
    let constraints: IndexMap<&String, &Value> = selections
        .iter()
        .filter_map(|s| s.scope_constraints.as_ref())
        .flatten()
        .collect();
    let ranges: IndexMap<&String, &[f64; 2]> = selections
        .iter()
        .filter_map(|s| s.parameter_ranges.as_ref())
        .flatten()
        .collect();
    let config = |key: &str| result.run.config.as_ref().and_then(|c| c.get(key));

    let constrained = constraints.iter().all(|(key, allowed)| {
        let case_class;
        let actual = if key.as_str() == "caseClass" {
            case_class = result.run.case_class.clone().map(Value::String);
            case_class.as_ref()
        } else {
            config(key)
        };
        actual.is_some_and(|actual| match allowed {
            Value::Array(items) => items.iter().any(|item| same_primitive(item, actual)),
            single => same_primitive(single, actual),
        })
    });
    constrained
        && ranges.iter().all(|(key, [minimum, maximum])| {
            config(key)
                .and_then(Value::as_f64)
                .is_some_and(|actual| !(actual < *minimum || actual > *maximum))
        })
}

/// Whether a run falls within a scope selection.
pub fn in_scope(result: &EvaluationResult, selection: &ScopeSelection) -> bool {
    selected(result, &[selection])
}

/// The runs of `sut` within all of `selections`.
pub(super) fn runs_of<'a>(
    results: &'a [EvaluationResult],
    sut: &str,
    selections: &[&ScopeSelection],
) -> Vec<&'a EvaluationResult> {
    results
        .iter()
        .filter(|r| r.run.sut == sut && selected(r, selections))
        .collect()
}
