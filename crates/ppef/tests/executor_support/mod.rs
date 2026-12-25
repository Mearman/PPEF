//! Fakes shared by the executor, registry and checkpoint tests.
#![allow(dead_code)]

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};

use futures::future::LocalBoxFuture;
use indexmap::IndexMap;
use ppef::executor::memory::{MemoryProbe, MemoryUsage};
use ppef::executor::platform::{
    GitState, NullLogger, Platform, ProvenanceSource, SystemClock, ThreadTimer, Timer,
};
use ppef::executor::{SchemaCompiler, SchemaValidator};
use ppef::host::{CaseDefinition, HostError, HostResult, MetricsExtractor, Sut, SutDefinition};
use ppef::types::{EvaluationCase, SutRegistration};
use serde_json::{Map, Value};

/// The cases of a recorded fixture file for one function.
pub fn recorded(area: &str, function: &str) -> Vec<Value> {
    let path = format!(
        "{}/../../fixtures/recorded/{area}.json",
        env!("CARGO_MANIFEST_DIR")
    );
    let file: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let cases: Vec<Value> = file["cases"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|case| case["fn"] == function)
        .cloned()
        .collect();
    assert!(
        !cases.is_empty(),
        "no recorded cases for {function} in {area}"
    );
    cases
}

/// The JSON text `JSON.stringify` would give, which keeps key order and number format.
pub fn text(value: &impl serde::Serialize) -> String {
    ppef::json::to_string(value).unwrap()
}

pub fn scratch() -> PathBuf {
    static COUNT: AtomicUsize = AtomicUsize::new(0);
    let path = std::env::temp_dir().join(format!(
        "ppef-test-{}-{}",
        std::process::id(),
        COUNT.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&path).unwrap();
    path
}

pub struct NoGit;

impl ProvenanceSource for NoGit {
    fn runtime(&self) -> IndexMap<String, String> {
        IndexMap::from([("platform".to_owned(), "test".to_owned())])
    }

    fn git_state(&self) -> GitState {
        GitState::default()
    }
}

pub struct FixedMemory(pub f64);

impl MemoryProbe for FixedMemory {
    fn usage(&self) -> MemoryUsage {
        MemoryUsage {
            rss_bytes: self.0 * 1024.0 * 1024.0,
            ..MemoryUsage::default()
        }
    }
}

/// Enough of JSON Schema for the recorded cases, worded as Zod words it.
pub struct MiniSchemas;

struct MiniSchema(Value);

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

impl SchemaValidator for MiniSchema {
    fn validate(&self, value: &Value) -> Vec<String> {
        let Some(object) = value.as_object() else {
            return vec![format!(
                "(root): Invalid input: expected object, received {}",
                type_name(value)
            )];
        };
        let mut errors = Vec::new();
        let empty = Map::new();
        let properties = self.0["properties"].as_object().unwrap_or(&empty);
        for (name, property) in properties {
            let expected = property["type"].as_str().unwrap();
            match object.get(name) {
                Some(found) if type_name(found) != expected => {
                    errors.push(format!(
                        "{name}: Invalid input: expected {expected}, received {}",
                        type_name(found)
                    ));
                }
                None if self.0["required"]
                    .as_array()
                    .is_some_and(|required| required.iter().any(|one| one == name.as_str())) =>
                {
                    errors.push(format!(
                        "{name}: Invalid input: expected {expected}, received undefined"
                    ));
                }
                _ => {}
            }
        }
        if self.0["additionalProperties"] == false {
            for name in object.keys().filter(|name| !properties.contains_key(*name)) {
                errors.push(format!("(root): Unrecognized key: \"{name}\""));
            }
        }
        errors
    }
}

impl SchemaCompiler for MiniSchemas {
    fn compile(&self, schema: &Value) -> HostResult<Box<dyn SchemaValidator>> {
        Ok(Box::new(MiniSchema(schema.clone())))
    }
}

pub fn platform() -> Platform {
    Platform {
        clock: Rc::new(SystemClock),
        timer: Rc::new(ThreadTimer),
        provenance: Rc::new(NoGit),
        memory: Some(Rc::new(FixedMemory(100.0))),
        schemas: Some(Rc::new(MiniSchemas)),
        logger: Rc::new(NullLogger),
        memory_limit_mb: None,
    }
}

pub type Received = Rc<RefCell<Vec<Value>>>;

/// A subject whose behaviour is described by JSON: `kind`, `value`, `message` and `delay`.
pub struct FakeSut {
    pub registration: SutRegistration,
    pub behaviour: Value,
    pub received: Received,
}

struct FakeInstance {
    id: String,
    behaviour: Value,
    received: Received,
}

impl Sut<Value> for FakeInstance {
    fn run(&self, inputs: Value) -> LocalBoxFuture<'_, HostResult<Value>> {
        Box::pin(async move {
            self.received
                .borrow_mut()
                .push(serde_json::json!({"sut": self.id, "inputs": inputs}));
            if let Some(delay) = self.behaviour["delay"].as_u64() {
                ThreadTimer.sleep(delay).await;
            }
            match self.behaviour["kind"].as_str() {
                Some("throw") => Err(HostError(
                    self.behaviour["message"].as_str().unwrap().to_owned(),
                )),
                Some("panic") => panic!("kaboom"),
                _ => Ok(self.behaviour["value"].clone()),
            }
        })
    }
}

impl SutDefinition<Value> for FakeSut {
    fn registration(&self) -> &SutRegistration {
        &self.registration
    }

    fn create(&self, _config: Option<&Map<String, Value>>) -> HostResult<Box<dyn Sut<Value>>> {
        if self.behaviour["kind"] == "factoryThrow" {
            return Err(HostError(
                self.behaviour["message"].as_str().unwrap().to_owned(),
            ));
        }
        Ok(Box::new(FakeInstance {
            id: self.registration.id.clone(),
            behaviour: self.behaviour.clone(),
            received: Rc::clone(&self.received),
        }))
    }
}

pub struct FakeCase {
    pub case: EvaluationCase,
    pub resource: Value,
    pub inputs: Value,
    pub load_delay: Option<u64>,
    pub load_error: Option<String>,
}

impl CaseDefinition<Value> for FakeCase {
    fn case(&self) -> &EvaluationCase {
        &self.case
    }

    fn get_input(&self) -> LocalBoxFuture<'_, HostResult<Value>> {
        Box::pin(async move {
            if let Some(delay) = self.load_delay {
                ThreadTimer.sleep(delay).await;
            }
            match &self.load_error {
                Some(message) => Err(HostError(message.clone())),
                None => Ok(self.resource.clone()),
            }
        })
    }

    fn get_inputs(&self) -> HostResult<Value> {
        Ok(self.inputs.clone())
    }
}

/// The numeric fields of a result, or the error it asks for.
pub struct NumericFields;

impl MetricsExtractor<Value> for NumericFields {
    fn extract(&self, result: &Value) -> HostResult<IndexMap<String, f64>> {
        if let Some(message) = result["metricsError"].as_str() {
            return Err(HostError(message.to_owned()));
        }
        Ok(result
            .as_object()
            .map(|fields| {
                fields
                    .iter()
                    .filter_map(|(name, value)| Some((name.clone(), value.as_f64()?)))
                    .collect()
            })
            .unwrap_or_default())
    }
}

pub fn sut(id: &str, behaviour: Value) -> Rc<dyn SutDefinition<Value>> {
    let registration = serde_json::from_value(
        serde_json::json!({"id": id, "name": id, "version": "1.0.0", "role": "primary"}),
    )
    .unwrap();
    Rc::new(FakeSut {
        registration,
        behaviour,
        received: Received::default(),
    })
}

pub fn case(id: &str) -> Rc<dyn CaseDefinition<Value>> {
    Rc::new(FakeCase {
        case: EvaluationCase {
            case_id: id.to_owned(),
            ..EvaluationCase::default()
        },
        resource: Value::from(id),
        inputs: serde_json::json!({}),
        load_delay: None,
        load_error: None,
    })
}
