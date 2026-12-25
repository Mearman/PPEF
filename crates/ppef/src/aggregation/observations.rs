//! Observations: one value per SUT and case, the unit every claim and comparison is computed on.

use indexmap::IndexMap;
use serde_json::Value;

use crate::statistical::{ecmascript, mean};
use crate::types::EvaluationResult;

/// The value of a metric, from the top-level metrics first and then `metrics.numeric`; `None` when the result has no finite value of it.
pub fn metric_value(result: &EvaluationResult, metric: &str) -> Option<f64> {
    result
        .metrics
        .other
        .get(metric)
        .and_then(Value::as_f64)
        .or_else(|| result.metrics.numeric.get(metric).copied())
        .filter(|value| value.is_finite())
}

/// Mean of a metric per case over the runs of one SUT (repetitions of a case are one observation). A case with no finite value is absent.
pub fn values_by_case<'a>(
    runs: impl IntoIterator<Item = &'a EvaluationResult>,
    metric: &str,
) -> IndexMap<String, f64> {
    let mut collected: IndexMap<&str, Vec<f64>> = IndexMap::new();
    for result in runs {
        if let Some(value) = metric_value(result, metric) {
            collected
                .entry(&result.run.case_id)
                .or_default()
                .push(value);
        }
    }
    collected
        .into_iter()
        .map(|(case_id, mut values)| {
            ecmascript::sort_by(&mut values, |a, b| ecmascript::compare_numbers(*a, *b));
            (case_id.to_owned(), mean(&values))
        })
        .collect()
}

/// Values in case ID order, so that resampling does not depend on the order of the runs. `case_ids` selects the cases (all of them when `None`); IDs absent from `values` are skipped.
pub fn in_case_order(values: &IndexMap<String, f64>, case_ids: Option<&[&str]>) -> Vec<f64> {
    let mut ids: Vec<&str> = match case_ids {
        Some(ids) => ids.to_vec(),
        None => values.keys().map(String::as_str).collect(),
    };
    ids.sort_by(|a, b| ecmascript::compare_utf16(a, b));
    ids.iter()
        .filter_map(|id| values.get(*id).copied())
        .collect()
}
