//! Case and metrics definitions that are plain JSON; the forms are described in the [module documentation](super).

use futures::future::LocalBoxFuture;
use indexmap::IndexMap;
use serde::Deserialize;
use serde_json::Value;

use super::host::ModuleRequest;
use crate::host::{CaseDefinition, HostError, HostResult, HostValue, MetricsExtractor};
use crate::types::EvaluationCase;

#[derive(Deserialize)]
struct CaseFile {
    case: EvaluationCase,
    #[serde(default)]
    input: Value,
    inputs: Option<Value>,
}

pub(super) struct DataCase {
    case: EvaluationCase,
    input: Value,
    inputs: Value,
}

impl<V: HostValue> CaseDefinition<V> for DataCase {
    fn case(&self) -> &EvaluationCase {
        &self.case
    }

    fn get_input(&self) -> LocalBoxFuture<'_, HostResult<V>> {
        Box::pin(async move { Ok(V::from_json(&self.input)) })
    }

    fn get_inputs(&self) -> HostResult<V> {
        Ok(V::from_json(&self.inputs))
    }
}

pub(super) struct DataMetrics(IndexMap<String, String>);

impl<V: HostValue> MetricsExtractor<V> for DataMetrics {
    fn extract(&self, result: &V) -> HostResult<IndexMap<String, f64>> {
        let result = result.to_json().unwrap_or(Value::Null);
        self.0
            .iter()
            .map(|(name, pointer)| {
                let value = result.pointer(pointer).and_then(Value::as_f64);
                let value = value.ok_or_else(|| {
                    HostError(format!(
                        "Metric \"{name}\": no number at \"{pointer}\" in the result"
                    ))
                })?;
                Ok((name.clone(), value))
            })
            .collect()
    }
}

/// The value under `request.export_name` in the JSON file `content`.
fn export<T: for<'de> Deserialize<'de>>(request: &ModuleRequest, content: &str) -> HostResult<T> {
    let invalid =
        |error: serde_json::Error| super::module_load_error(&request.module, &error.to_string());
    let mut file: IndexMap<String, Value> = serde_json::from_str(content).map_err(invalid)?;
    let value = file.shift_remove(&request.export_name).ok_or_else(|| {
        HostError(format!(
            "Export \"{}\" in {} does not exist",
            request.export_name, request.module
        ))
    })?;
    serde_json::from_value(value).map_err(|error| {
        HostError(format!(
            "Export \"{}\" in {} is not a valid definition: {error}",
            request.export_name, request.module
        ))
    })
}

pub(super) fn case(request: &ModuleRequest, content: &str) -> HostResult<DataCase> {
    let file: CaseFile = export(request, content)?;
    Ok(DataCase {
        inputs: file.inputs.unwrap_or_else(|| file.case.inputs.clone()),
        case: file.case,
        input: file.input,
    })
}

pub(super) fn metrics(request: &ModuleRequest, content: &str) -> HostResult<DataMetrics> {
    export(request, content).map(DataMetrics)
}
