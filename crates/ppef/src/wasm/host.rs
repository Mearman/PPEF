//! JavaScript subjects, cases, metrics extractors and callbacks, as the core sees them.

use std::rc::Rc;

use crate::executor::{ExecutionProgress, RunObserver};
use crate::host::{
    CaseDefinition, HostError, HostResult, HostValue, MetricsExtractor, Sut, SutDefinition,
};
use crate::types::{EvaluationCase, EvaluationResult, SutRegistration};
use futures::future::LocalBoxFuture;
use indexmap::IndexMap;
use js_sys::{Array, Function, Object};
use serde_json::{Map, Value};
use wasm_bindgen::prelude::*;

use crate::wasm::js;

/// A JavaScript value. Live objects cross the core untouched.
#[derive(Clone)]
pub(crate) struct JsHost(pub(crate) JsValue);

fn assign(sources: &[&JsValue]) -> JsValue {
    let target = Object::new();
    for source in sources.iter().filter(|source| source.is_object()) {
        Object::assign(&target, source.unchecked_ref());
    }
    target.into()
}

impl HostValue for JsHost {
    fn to_json(&self) -> Option<Value> {
        serde_json::from_str(&js::json_text(&self.0)?).ok()
    }

    fn from_json(value: &Value) -> Self {
        Self(js::to_js(value).unwrap_or(JsValue::UNDEFINED))
    }

    fn fill_expander(inputs: &Self, resource: &Self) -> Self {
        if inputs.0.is_object() && js::get(&inputs.0, "expander").is_null() {
            let filled = assign(&[&inputs.0]);
            js::set(&filled, "expander", &resource.0);
            Self(filled)
        } else {
            inputs.clone()
        }
    }

    fn combine(inputs: &Self, resource: &Self) -> Self {
        let combined = assign(&[&Self::fill_expander(inputs, resource).0]);
        js::set(&combined, "input", &resource.0);
        Self(combined)
    }
}

struct JsSut(JsValue);

impl Sut<JsHost> for JsSut {
    fn run(&self, inputs: JsHost) -> LocalBoxFuture<'_, HostResult<JsHost>> {
        Box::pin(async move {
            let returned = js::call(&self.0, "run", &[inputs.0])?;
            js::settle(returned).await.map(JsHost)
        })
    }
}

/// A subject whose factory is a JavaScript function.
pub(crate) struct JsSutDefinition {
    pub(crate) registration: SutRegistration,
    pub(crate) factory: Function,
}

impl JsSutDefinition {
    /// The `{ registration, factory }` object of JavaScript.
    pub(crate) fn read(definition: &JsValue) -> Result<Self, JsValue> {
        Ok(Self {
            registration: js::from_js(&js::get(definition, "registration"))?,
            factory: js::function(definition, "factory").map_err(js::error)?,
        })
    }

    /// The instance of the factory, called with the registered configuration overlaid with `overrides`.
    pub(crate) fn instance(&self, overrides: Option<&Map<String, Value>>) -> HostResult<JsValue> {
        let mut config = self.registration.config.clone();
        if let Some(overrides) = overrides {
            config.extend(overrides.clone());
        }
        let config = js::to_js(&config).map_err(js::host_error)?;
        self.factory
            .call1(&JsValue::UNDEFINED, &config)
            .map_err(js::host_error)
    }
}

impl SutDefinition<JsHost> for JsSutDefinition {
    fn registration(&self) -> &SutRegistration {
        &self.registration
    }

    fn create(&self, config: Option<&Map<String, Value>>) -> HostResult<Box<dyn Sut<JsHost>>> {
        Ok(Box::new(JsSut(self.instance(config)?)))
    }
}

/// A case whose loaders are JavaScript methods.
pub(crate) struct JsCaseDefinition {
    case: EvaluationCase,
    pub(crate) value: JsValue,
}

impl JsCaseDefinition {
    /// The `{ case, getInput, getInputs }` object of JavaScript.
    pub(crate) fn read(definition: &JsValue) -> Result<Self, JsValue> {
        let case = js::get(definition, "case");
        let complete = js::get(&case, "caseId").is_string()
            && js::get(definition, "getInput").is_function()
            && js::get(definition, "getInputs").is_function();
        if !complete {
            return Err(js::error(
                "a case definition needs case.caseId, getInput and getInputs",
            ));
        }
        Ok(Self {
            case: js::from_js(&case)?,
            value: definition.clone(),
        })
    }
}

impl CaseDefinition<JsHost> for JsCaseDefinition {
    fn case(&self) -> &EvaluationCase {
        &self.case
    }

    fn get_input(&self) -> LocalBoxFuture<'_, HostResult<JsHost>> {
        Box::pin(async move {
            let returned = js::call(&self.value, "getInput", &[])?;
            js::settle(returned).await.map(JsHost)
        })
    }

    fn get_inputs(&self) -> HostResult<JsHost> {
        js::call(&self.value, "getInputs", &[]).map(JsHost)
    }
}

/// A metrics extractor that is a JavaScript function.
pub(crate) struct JsMetrics(pub(crate) Function);

impl MetricsExtractor<JsHost> for JsMetrics {
    fn extract(&self, result: &JsHost) -> HostResult<IndexMap<String, f64>> {
        let returned = self
            .0
            .call1(&JsValue::UNDEFINED, &result.0)
            .map_err(js::host_error)?;
        if !returned.is_object() {
            return Err(HostError(
                "the metrics extractor did not return an object".to_owned(),
            ));
        }
        Object::entries(returned.unchecked_ref())
            .iter()
            .map(|entry| {
                let entry: Array = entry.unchecked_into();
                let name = entry.get(0).as_string().unwrap_or_default();
                match entry.get(1).as_f64() {
                    Some(value) => Ok((name, value)),
                    None => Err(HostError(format!("metric {name} is not a number"))),
                }
            })
            .collect()
    }
}

/// An observer object with optional `onResult` and `onProgress`.
pub(crate) struct JsObserver(pub(crate) JsValue);

impl RunObserver for JsObserver {
    fn on_result<'a>(&'a self, result: &'a EvaluationResult) -> LocalBoxFuture<'a, HostResult<()>> {
        Box::pin(async move {
            if !js::get(&self.0, "onResult").is_function() {
                return Ok(());
            }
            let result = js::to_js(result).map_err(js::host_error)?;
            js::settle(js::call(&self.0, "onResult", &[result])?).await?;
            Ok(())
        })
    }

    fn on_progress(&self, progress: &ExecutionProgress) {
        if js::get(&self.0, "onProgress").is_function()
            && let Ok(progress) = js::to_js(progress)
        {
            // A progress callback cannot fail a run.
            let _ = js::call(&self.0, "onProgress", &[progress]);
        }
    }
}

pub(crate) fn suts(
    definitions: Vec<impl Into<JsValue>>,
) -> Result<Vec<Rc<dyn SutDefinition<JsHost>>>, JsValue> {
    definitions
        .into_iter()
        .map(|definition| {
            let definition = JsSutDefinition::read(&definition.into())?;
            Ok(Rc::new(definition) as Rc<dyn SutDefinition<JsHost>>)
        })
        .collect()
}

pub(crate) fn cases(
    definitions: Vec<impl Into<JsValue>>,
) -> Result<Vec<Rc<dyn CaseDefinition<JsHost>>>, JsValue> {
    definitions
        .into_iter()
        .map(|definition| {
            let definition = JsCaseDefinition::read(&definition.into())?;
            Ok(Rc::new(definition) as Rc<dyn CaseDefinition<JsHost>>)
        })
        .collect()
}
